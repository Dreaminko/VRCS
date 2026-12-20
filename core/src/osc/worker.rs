use std::collections::VecDeque;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use tokio::net::UdpSocket;
use tokio::sync::{mpsc, watch};

use crate::db::Database;
use crate::domain_events::DomainEventHub;
use crate::models::now_iso8601;

use super::echo::RecentSentTracker;
use super::persistence::{
    AutomaticMessageFormatting, AutomaticMessageOutcome, AutomaticMessageRecord,
    record_automatic_message,
};
use super::reducer::{
    OscConfigState, OscEffect, OscEvent, OscSendOutcome, OscSendRequest, OscWorkerInput,
    OscWorkerState, PendingMessage, next_tick_deadline, reduce_osc_event,
};
use super::transport::send_chatbox;
use super::{ManualSendError, OscRuntimeStatus};

enum SendExecution {
    Completed(OscSendOutcome, Instant),
    ConfigChanged(OscConfigState),
    ConfigClosed,
}

async fn execute_send(
    socket: &Result<UdpSocket, std::io::Error>,
    config_rx: &mut watch::Receiver<OscConfigState>,
    request: &OscSendRequest,
) -> SendExecution {
    let result = match socket {
        Ok(socket) if request.is_manual() => {
            send_chatbox(socket, request.port, &request.rendered_text).await
        }
        Ok(socket) => {
            tokio::select! {
                biased;
                changed = config_rx.changed() => {
                    return if changed.is_err() {
                        SendExecution::ConfigClosed
                    } else {
                        SendExecution::ConfigChanged(config_rx.borrow().clone())
                    };
                }
                result = send_chatbox(socket, request.port, &request.rendered_text) => result,
            }
        }
        Err(error) => Err(error.to_string()),
    };
    let completed_at = Instant::now();
    let outcome = match result {
        Ok(()) => OscSendOutcome::Sent {
            sent_at: now_iso8601(),
        },
        Err(error) => OscSendOutcome::Failed(error),
    };
    SendExecution::Completed(outcome, completed_at)
}

async fn execute_osc_effect(
    effect: OscEffect,
    status: &Arc<Mutex<OscRuntimeStatus>>,
    db: Option<&Arc<Mutex<Database>>>,
    events: &DomainEventHub,
) {
    match effect {
        OscEffect::DiscardPending(message) => drop(message),
        OscEffect::DiscardResponder(responder) => drop(responder),
        OscEffect::RejectPending {
            message,
            code,
            detail,
        } => fail_pending(message, code, detail),
        OscEffect::RecordDrop => {
            status.lock().expect("OSC status lock").dropped_messages += 1;
        }
        OscEffect::Send(_) => unreachable!("send effects are executed by the worker"),
        OscEffect::FinalizeSend {
            mut request,
            outcome,
        } => {
            let responder = request.message.responder.take();
            let (outcome_status, error_detail, sent_at) = match &outcome {
                OscSendOutcome::Sent { sent_at } => ("sent", None, Some(sent_at.clone())),
                OscSendOutcome::Failed(error) => ("failed", Some(error.as_str()), None),
            };
            {
                let mut runtime = status.lock().expect("OSC status lock");
                match &outcome {
                    OscSendOutcome::Sent { sent_at } => {
                        runtime.status = "ready".into();
                        runtime.last_error = None;
                        runtime.last_sent_at = Some(sent_at.clone());
                    }
                    OscSendOutcome::Failed(error) => {
                        runtime.status = "error".into();
                        runtime.last_error = Some(error.clone());
                    }
                }
            }
            if !request.is_continuation {
                record_automatic_message(AutomaticMessageRecord {
                    db,
                    events,
                    message: &request.message,
                    rendered_text: &request.history_text,
                    outcome: AutomaticMessageOutcome {
                        status: outcome_status,
                        error_detail,
                        sent_at,
                    },
                    formatting: AutomaticMessageFormatting {
                        preserve_original_text: request.preserve_original_text,
                        message_format: request.message_format,
                        custom_format: request.custom_format.as_deref(),
                        truncated: request.truncated,
                        translation_strategy: &request.translation_strategy,
                    },
                })
                .await;
            }
            if let Some(responder) = responder {
                let reply = match outcome {
                    OscSendOutcome::Sent { sent_at } => Ok(sent_at),
                    OscSendOutcome::Failed(error) => Err(ManualSendError {
                        code: "osc.send_failed",
                        detail: error,
                    }),
                };
                let _ = responder.send(reply);
            }
        }
    }
}

pub(super) async fn run_worker(
    mut receiver: mpsc::Receiver<OscEvent>,
    mut config_rx: watch::Receiver<OscConfigState>,
    status: Arc<Mutex<OscRuntimeStatus>>,
    db: Option<Arc<Mutex<Database>>>,
    events: DomainEventHub,
    recent_sent: RecentSentTracker,
) {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await;
    let mut state = OscWorkerState::new(config_rx.borrow().clone());

    'worker: loop {
        let tick_sleep = async {
            match next_tick_deadline(&state) {
                Some(deadline) => {
                    let delay = deadline.saturating_duration_since(Instant::now());
                    if !delay.is_zero() {
                        tokio::time::sleep(delay).await;
                    }
                }
                None => std::future::pending::<()>().await,
            }
        };
        let input = tokio::select! {
            biased;
            changed = config_rx.changed() => {
                if changed.is_err() {
                    break;
                }
                OscWorkerInput::ConfigChanged(config_rx.borrow().clone())
            }
            event = receiver.recv() => {
                let Some(event) = event else { break };
                let generated_message_id = matches!(event, OscEvent::Test { .. } | OscEvent::Manual { .. })
                    .then(|| format!("chatbox-{}", uuid::Uuid::new_v4()));
                OscWorkerInput::Event {
                    event: Box::new(event),
                    now: Instant::now(),
                    generated_message_id,
                }
            }
            _ = tick_sleep => OscWorkerInput::Tick(Instant::now()),
        };
        let mut effects = VecDeque::from(reduce_osc_event(&mut state, input));
        while let Some(effect) = effects.pop_front() {
            let OscEffect::Send(request) = effect else {
                execute_osc_effect(effect, &status, db.as_ref(), &events).await;
                continue;
            };
            let recorded_echo = socket
                .is_ok()
                .then(|| recent_sent.record(&request.rendered_text, Instant::now()))
                .flatten();
            match execute_send(&socket, &mut config_rx, &request).await {
                SendExecution::Completed(outcome, completed_at) => {
                    if matches!(outcome, OscSendOutcome::Failed(_))
                        && let Some(id) = recorded_echo
                    {
                        recent_sent.remove(id);
                    }
                    effects.extend(reduce_osc_event(
                        &mut state,
                        OscWorkerInput::SendCompleted {
                            request: Box::new(request),
                            outcome,
                            completed_at,
                        },
                    ))
                }
                SendExecution::ConfigChanged(next) => effects.extend(reduce_osc_event(
                    &mut state,
                    OscWorkerInput::SendCancelledByConfig(next),
                )),
                SendExecution::ConfigClosed => break 'worker,
            }
        }
    }
}

fn fail_pending(message: PendingMessage, code: &'static str, detail: &'static str) {
    if let Some(responder) = message.responder {
        let _ = responder.send(Err(ManualSendError {
            code,
            detail: detail.into(),
        }));
    }
}
