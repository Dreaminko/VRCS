use std::convert::Infallible;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::Stream;
use serde_json::{Value, json};
use tokio::sync::mpsc;

const SSE_KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(15);

pub(super) struct AbortOnDrop(pub(super) tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(super) struct SseTaskStream {
    rx: mpsc::Receiver<Result<Event, Infallible>>,
    _task: AbortOnDrop,
}

impl Stream for SseTaskStream {
    type Item = Result<Event, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.rx.poll_recv(cx)
    }
}

pub(super) fn sse_event(name: &str, value: &impl serde::Serialize) -> Result<Event, Infallible> {
    let data = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_owned());
    Ok(Event::default().event(name).data(data))
}

pub(super) fn sse_error_event(
    code: &str,
    message: &str,
    params: Value,
) -> Result<Event, Infallible> {
    sse_event(
        "error",
        &json!({
            "code": code,
            "message": message,
            "params": params,
        }),
    )
}

pub(super) fn sse_response(
    rx: mpsc::Receiver<Result<Event, Infallible>>,
    handle: tokio::task::JoinHandle<()>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    Sse::new(SseTaskStream {
        rx,
        _task: AbortOnDrop(handle),
    })
    .keep_alive(KeepAlive::new().interval(SSE_KEEP_ALIVE_INTERVAL))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use axum::body::to_bytes;
    use axum::response::IntoResponse;
    use serde::Serialize;
    use serde_json::{Value, json};
    use tokio::sync::{mpsc, oneshot};

    use super::{AbortOnDrop, SseTaskStream, sse_error_event, sse_event, sse_response};

    struct NotifyOnDrop(Option<oneshot::Sender<()>>);

    impl Drop for NotifyOnDrop {
        fn drop(&mut self) {
            if let Some(tx) = self.0.take() {
                let _ = tx.send(());
            }
        }
    }

    struct FailingSerialize;

    impl Serialize for FailingSerialize {
        fn serialize<S>(&self, _serializer: S) -> Result<S::Ok, S::Error>
        where
            S: serde::Serializer,
        {
            Err(serde::ser::Error::custom("cannot serialize"))
        }
    }

    #[tokio::test]
    async fn sse_task_stream_aborts_background_task_on_drop() {
        let (_tx, rx) = mpsc::channel(1);
        let (started_tx, started_rx) = oneshot::channel();
        let (dropped_tx, dropped_rx) = oneshot::channel();

        let handle = tokio::spawn(async move {
            let _guard = NotifyOnDrop(Some(dropped_tx));
            let _ = started_tx.send(());
            std::future::pending::<()>().await;
        });

        started_rx.await.unwrap();
        let stream = SseTaskStream {
            rx,
            _task: AbortOnDrop(handle),
        };
        drop(stream);

        tokio::time::timeout(Duration::from_secs(1), dropped_rx)
            .await
            .expect("background task should abort promptly when stream is dropped")
            .unwrap();
    }

    #[tokio::test]
    async fn sse_event_and_error_event_serialize_expected_frames() {
        let (tx, rx) = mpsc::channel(4);
        let handle = tokio::spawn(async move {
            tx.send(sse_event("stage", &json!({ "stage": "planning" })))
                .await
                .unwrap();
            tx.send(sse_event("fallback", &FailingSerialize))
                .await
                .unwrap();
            tx.send(sse_error_event(
                "command_ai.failed",
                "Upstream failed",
                json!({ "retryable": true }),
            ))
            .await
            .unwrap();
        });

        let response = sse_response(rx, handle).into_response();
        assert_eq!(
            response.headers().get(axum::http::header::CONTENT_TYPE),
            Some(&axum::http::HeaderValue::from_static("text/event-stream"))
        );

        let body = String::from_utf8(
            to_bytes(response.into_body(), 1024 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();

        let frames: Vec<(String, Value)> = body
            .split("\n\n")
            .filter(|block| !block.trim().is_empty())
            .map(|block| {
                let mut event = String::new();
                let mut data = String::new();
                for line in block.lines() {
                    if let Some(rest) = line.strip_prefix("event: ") {
                        event = rest.to_owned();
                    } else if let Some(rest) = line.strip_prefix("data: ") {
                        data = rest.to_owned();
                    }
                }
                (event, serde_json::from_str(&data).unwrap())
            })
            .collect();

        assert_eq!(
            frames,
            vec![
                ("stage".to_owned(), json!({ "stage": "planning" })),
                ("fallback".to_owned(), json!({})),
                (
                    "error".to_owned(),
                    json!({
                        "code": "command_ai.failed",
                        "message": "Upstream failed",
                        "params": { "retryable": true },
                    }),
                ),
            ]
        );
    }
}
