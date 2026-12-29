use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use jiff::civil::Weekday;
use serde_json::json;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::app_ops::AppOpResult;
use crate::app_ops::language_session::{
    set_runtime_osc_enabled, set_runtime_unitext_enabled, switch_active_language_session,
};
use crate::config::{GlossaryConfig, GlossarySource, TranslationTargetConfig};
use crate::conversation_catalog::publish_catalog;
use crate::db::db_call;
use crate::error::AppResult;
use crate::language_session::ActiveLanguageSession;
use crate::models::now_iso8601;
use crate::runtime::{AppState, VrOverlayVisibilityOverride};

use super::eval::{
    ActionExecutor, ActionOutcome, EmittedNotification, evaluate_conditions, render_template,
    run_definition,
};
use super::types::{
    AutomationContext, AutomationContextOverrides, AutomationListSnapshot, AutomationRule,
    AutomationRunRecord, AutomationUndoInfo, AutomationUndoSnapshot, Block, RunStatus, TriggerType,
    UnitextAction, VrOverlayTarget, parse_osc_value,
};

pub(crate) struct AutomationRuntime {
    paused: AtomicBool,
    cooldowns: Mutex<HashMap<String, Instant>>,
    condition_states: Mutex<HashMap<String, bool>>,
    last_undo: Mutex<Option<AutomationUndoSnapshot>>,
    trigger_gen: watch::Sender<u64>,
    last_world_name: Mutex<Option<String>>,
    world_entered_at: Mutex<Option<Instant>>,
    last_world_duration_secs: Mutex<u64>,
    last_detected_language: Mutex<Option<String>>,
}

impl Default for AutomationRuntime {
    fn default() -> Self {
        let (trigger_gen, _) = watch::channel(0);
        Self {
            paused: AtomicBool::new(false),
            cooldowns: Mutex::new(HashMap::new()),
            condition_states: Mutex::new(HashMap::new()),
            last_undo: Mutex::new(None),
            trigger_gen,
            last_world_name: Mutex::new(None),
            world_entered_at: Mutex::new(None),
            last_world_duration_secs: Mutex::new(0),
            last_detected_language: Mutex::new(None),
        }
    }
}

impl AutomationRuntime {
    pub(crate) fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub(crate) fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    pub(crate) fn undo_info(&self) -> Option<AutomationUndoInfo> {
        self.last_undo
            .lock()
            .expect("automation undo lock")
            .as_ref()
            .map(|snap| AutomationUndoInfo {
                automation_name: snap.automation_name.clone(),
                created_at: snap.created_at.clone(),
            })
    }

    pub(crate) fn bump_trigger_generation(&self) -> (u64, watch::Receiver<u64>) {
        let mut next = 0;
        self.trigger_gen.send_modify(|value| {
            *value = value.wrapping_add(1);
            next = *value;
        });
        (next, self.trigger_gen.subscribe())
    }

    fn check_and_record_cooldown(&self, rule_id: &str, cooldown_ms: u64) -> bool {
        if cooldown_ms == 0 {
            return true;
        }
        let now = Instant::now();
        let mut guard = self.cooldowns.lock().expect("automation cooldown lock");
        if let Some(last) = guard.get(rule_id)
            && now.saturating_duration_since(*last) < Duration::from_millis(cooldown_ms)
        {
            return false;
        }
        guard.insert(rule_id.to_owned(), now);
        true
    }
}

fn weekday_key(day: Weekday) -> &'static str {
    match day {
        Weekday::Monday => "mon",
        Weekday::Tuesday => "tue",
        Weekday::Wednesday => "wed",
        Weekday::Thursday => "thu",
        Weekday::Friday => "fri",
        Weekday::Saturday => "sat",
        Weekday::Sunday => "sun",
    }
}

pub(crate) fn live_context(
    state: &AppState,
    trigger_type: TriggerType,
    previous_world_name: Option<String>,
) -> AutomationContext {
    let room = state.content.room_context.snapshot();
    let log = state.capture.vrchat_log.snapshot();
    let mute = state.integrations.vrchat_mute_sync.status();
    let capture_running = state.capture.capture_requested.load(Ordering::SeqCst);
    let osc_enabled = state.integrations.osc.is_enabled();
    let unitext_enabled = state.integrations.unitext.is_enabled();
    let vr_overlay = state.config.effective_vr_overlay_config();
    let global = state.config.config.read().expect("config lock").clone();
    let session = state
        .config
        .language_session
        .read()
        .expect("language session lock")
        .clone();
    let (active_preset_id, language_session_kind) = match &session {
        ActiveLanguageSession::Global => (None, "global".to_owned()),
        ActiveLanguageSession::Preset { preset_id, .. } => {
            (Some(preset_id.clone()), "preset".to_owned())
        }
        ActiveLanguageSession::Override { .. } => (None, "override".to_owned()),
    };
    let translation_mode = session.resolve(&global).translation.mode;
    let prev = previous_world_name.or_else(|| {
        state
            .integrations
            .automation
            .last_world_name
            .lock()
            .expect("automation last world lock")
            .clone()
    });
    let world_duration_seconds = if trigger_type == TriggerType::VrchatWorldLeft {
        *state
            .integrations
            .automation
            .last_world_duration_secs
            .lock()
            .expect("automation duration lock")
    } else {
        state
            .integrations
            .automation
            .world_entered_at
            .lock()
            .expect("automation entered lock")
            .map(|t| t.elapsed().as_secs())
            .unwrap_or(0)
    };
    let last_detected_language = state
        .integrations
        .automation
        .last_detected_language
        .lock()
        .expect("automation last language lock")
        .clone();
    let active_member_count = room.members.iter().filter(|m| m.active).count();
    let member_names = room.member_names(128);
    let now = jiff::ZonedDateTime::now();
    AutomationContext {
        trigger_type,
        world_name: room.world_name,
        previous_world_name: prev,
        world_region: log.world_region,
        instance_access: log.instance_access,
        member_names,
        muted: mute.muted,
        member_count: room.members.len(),
        active_member_count,
        world_duration_seconds,
        vrchat_running: log.process.is_some(),
        capture_running,
        osc_enabled,
        unitext_enabled,
        vr_overlay_headset_visible: vr_overlay.headset.enabled,
        vr_overlay_wrist_visible: vr_overlay.wrist.enabled,
        active_preset_id,
        language_session_kind,
        translation_mode,
        last_detected_language,
        current_hour: u32::from(now.hour().cast_unsigned()),
        day_of_week: weekday_key(now.weekday()).to_owned(),
    }
}

struct LiveExecutor {
    state: Arc<AppState>,
    dry_run: bool,
    undo_language: Mutex<Option<ActiveLanguageSession>>,
    undo_osc: Mutex<Option<bool>>,
    undo_unitext: Mutex<Option<bool>>,
    undo_capture: Mutex<Option<bool>>,
    undo_glossary: Mutex<Option<GlossaryConfig>>,
    undo_vr_overlay: Mutex<Option<VrOverlayVisibilityOverride>>,
}

impl LiveExecutor {
    fn new(state: Arc<AppState>, dry_run: bool) -> Self {
        Self {
            state,
            dry_run,
            undo_language: Mutex::new(None),
            undo_osc: Mutex::new(None),
            undo_unitext: Mutex::new(None),
            undo_capture: Mutex::new(None),
            undo_glossary: Mutex::new(None),
            undo_vr_overlay: Mutex::new(None),
        }
    }

    fn take_undo(&self, automation_name: String) -> Option<AutomationUndoSnapshot> {
        let previous_language_session = self.undo_language.lock().unwrap().take();
        let previous_osc_enabled = self.undo_osc.lock().unwrap().take();
        let previous_unitext_enabled = self.undo_unitext.lock().unwrap().take();
        let previous_capture_running = self.undo_capture.lock().unwrap().take();
        let previous_glossary_config = self.undo_glossary.lock().unwrap().take();
        let previous_vr_overlay = self.undo_vr_overlay.lock().unwrap().take();
        if previous_language_session.is_none()
            && previous_osc_enabled.is_none()
            && previous_unitext_enabled.is_none()
            && previous_capture_running.is_none()
            && previous_glossary_config.is_none()
            && previous_vr_overlay.is_none()
        {
            return None;
        }
        Some(AutomationUndoSnapshot {
            automation_name,
            previous_language_session,
            previous_osc_enabled,
            previous_unitext_enabled,
            previous_capture_running,
            previous_glossary_config,
            previous_vr_overlay,
            created_at: now_iso8601(),
        })
    }
}

impl ActionExecutor for LiveExecutor {
    fn execute<'a>(
        &'a self,
        block: &'a Block,
        ctx: &'a AutomationContext,
    ) -> Pin<Box<dyn Future<Output = Result<ActionOutcome, String>> + Send + 'a>> {
        Box::pin(async move {
            match block {
                Block::ApplyLanguagePreset { preset_id, .. } => {
                    let global = self
                        .state
                        .config
                        .config
                        .read()
                        .expect("config lock")
                        .clone();
                    let preset = global
                        .language_presets
                        .iter()
                        .find(|p| p.id == *preset_id)
                        .ok_or_else(|| format!("Language preset `{preset_id}` not found"))?;
                    let preset_name = preset.name.clone();
                    if self.dry_run {
                        return Ok(ActionOutcome {
                            detail: format!("Apply language preset: {preset_name}"),
                            mutated_runtime: true,
                            notification: None,
                        });
                    }
                    let next = crate::language_session::select_session(
                        crate::language_session::CaptureStartInput {
                            language_preset_id: Some(preset_id.clone()),
                            language_override: None,
                        },
                        &global,
                    )?;
                    let previous = switch_active_language_session(&self.state, next)
                        .await
                        .map_err(|err| err.detail)?;
                    let mut undo = self.undo_language.lock().unwrap();
                    if undo.is_none() {
                        *undo = Some(previous);
                    }
                    Ok(ActionOutcome {
                        detail: format!("Applied language preset: {preset_name}"),
                        mutated_runtime: true,
                        notification: None,
                    })
                }
                Block::SetLanguageOverride {
                    speaker_recognition_languages,
                    microphone_recognition_languages,
                    translation_mode,
                    speaker_target_language,
                    microphone_target_language,
                    osc_translation_strategy,
                    ..
                } => {
                    let global = self
                        .state
                        .config
                        .config
                        .read()
                        .expect("config lock")
                        .clone();
                    let current = self
                        .state
                        .config
                        .language_session
                        .read()
                        .expect("language session lock")
                        .resolve(&global);
                    let mut runtime = current;
                    if let Some(langs) = speaker_recognition_languages {
                        runtime.speaker_recognition_languages = langs.clone();
                    }
                    if let Some(langs) = microphone_recognition_languages {
                        runtime.microphone_recognition_languages = langs.clone();
                    }
                    if let Some(mode) = translation_mode {
                        runtime.translation.mode = mode.clone();
                    }
                    if let Some(target) = speaker_target_language {
                        if let Some(first) = runtime.translation.speaker_targets.first_mut() {
                            first.target_language = target.clone();
                        } else {
                            runtime
                                .translation
                                .speaker_targets
                                .push(TranslationTargetConfig::new(target.clone()));
                        }
                    }
                    if let Some(target) = microphone_target_language {
                        if let Some(first) = runtime.translation.microphone_targets.first_mut() {
                            first.target_language = target.clone();
                        } else {
                            runtime
                                .translation
                                .microphone_targets
                                .push(TranslationTargetConfig::new(target.clone()));
                        }
                    }
                    if let Some(strategy) = osc_translation_strategy {
                        runtime.osc_translation_strategy = strategy.clone();
                    }

                    let summary = format!(
                        "mode={}, speaker_target={}, mic_target={}",
                        runtime.translation.mode,
                        runtime
                            .translation
                            .speaker_targets
                            .first()
                            .map(|t| t.target_language.as_str())
                            .unwrap_or("-"),
                        runtime
                            .translation
                            .microphone_targets
                            .first()
                            .map(|t| t.target_language.as_str())
                            .unwrap_or("-")
                    );
                    if self.dry_run {
                        return Ok(ActionOutcome {
                            detail: format!("Override language session ({summary})"),
                            mutated_runtime: true,
                            notification: None,
                        });
                    }
                    let next = ActiveLanguageSession::Override { snapshot: runtime };
                    let previous = switch_active_language_session(&self.state, next)
                        .await
                        .map_err(|err| err.detail)?;
                    let mut undo = self.undo_language.lock().unwrap();
                    if undo.is_none() {
                        *undo = Some(previous);
                    }
                    Ok(ActionOutcome {
                        detail: format!("Updated language session ({summary})"),
                        mutated_runtime: true,
                        notification: None,
                    })
                }
                Block::ResetLanguageGlobal { .. } => {
                    if self.dry_run {
                        return Ok(ActionOutcome {
                            detail: "Reset language session to global defaults".into(),
                            mutated_runtime: true,
                            notification: None,
                        });
                    }
                    let previous =
                        switch_active_language_session(&self.state, ActiveLanguageSession::Global)
                            .await
                            .map_err(|err| err.detail)?;
                    let mut undo = self.undo_language.lock().unwrap();
                    if undo.is_none() {
                        *undo = Some(previous);
                    }
                    Ok(ActionOutcome {
                        detail: "Reset language session to global defaults".into(),
                        mutated_runtime: true,
                        notification: None,
                    })
                }
                Block::SetOscEnabled { enabled, .. } => {
                    if self.dry_run {
                        return Ok(ActionOutcome {
                            detail: format!("Set OSC output enabled = {enabled}"),
                            mutated_runtime: true,
                            notification: None,
                        });
                    }
                    let previous = set_runtime_osc_enabled(&self.state, *enabled);
                    let mut undo = self.undo_osc.lock().unwrap();
                    if undo.is_none() {
                        *undo = Some(previous);
                    }
                    Ok(ActionOutcome {
                        detail: format!("Set OSC output enabled = {enabled}"),
                        mutated_runtime: true,
                        notification: None,
                    })
                }
                Block::SendChatbox { text, .. } => {
                    let rendered = crate::chatbox::compact_text(&render_template(text, ctx));
                    if rendered.is_empty() {
                        return Ok(ActionOutcome {
                            detail: "Skipped empty Chatbox message".into(),
                            mutated_runtime: false,
                            notification: None,
                        });
                    }
                    let chunk: String = rendered.chars().take(144).collect();
                    if self.dry_run {
                        return Ok(ActionOutcome {
                            detail: format!("Send Chatbox: {chunk}"),
                            mutated_runtime: false,
                            notification: None,
                        });
                    }
                    self.state
                        .integrations
                        .osc
                        .send_manual(vec![chunk.clone()])
                        .await
                        .map_err(|err| err.detail)?;
                    Ok(ActionOutcome {
                        detail: format!("Sent Chatbox: {chunk}"),
                        mutated_runtime: false,
                        notification: None,
                    })
                }
                Block::SetCaptureRunning { running, .. } => {
                    if self.dry_run {
                        return Ok(ActionOutcome {
                            detail: if *running {
                                "Start live capture".into()
                            } else {
                                "Stop live capture".into()
                            },
                            mutated_runtime: true,
                            notification: None,
                        });
                    }
                    let previous = self.state.capture.capture_requested.load(Ordering::SeqCst);
                    if previous != *running {
                        if *running {
                            let input = capture_input_from_active_session(&self.state);
                            crate::app_ops::capture::start_capture(&self.state, input)
                                .await
                                .map_err(|err| err.detail)?;
                        } else {
                            crate::app_ops::capture::stop_capture(&self.state).await;
                        }
                        let mut undo = self.undo_capture.lock().unwrap();
                        if undo.is_none() {
                            *undo = Some(previous);
                        }
                    }
                    Ok(ActionOutcome {
                        detail: if *running {
                            "Started live capture".into()
                        } else {
                            "Stopped live capture".into()
                        },
                        mutated_runtime: previous != *running,
                        notification: None,
                    })
                }
                Block::CreateConversation { title_template, .. } => {
                    let title = render_template(title_template, ctx).trim().to_owned();
                    if self.dry_run {
                        return Ok(ActionOutcome {
                            detail: if title.is_empty() {
                                "Create new conversation".into()
                            } else {
                                format!("Create new conversation: {title}")
                            },
                            mutated_runtime: false,
                            notification: None,
                        });
                    }
                    let catalog = crate::app_ops::conversations::archive_active_conversation(
                        Arc::clone(&self.state),
                    )
                    .await
                    .map_err(|err| err.to_string())?;
                    if !title.is_empty()
                        && let Some(active) = catalog.conversations.iter().find(|c| c.active)
                    {
                        let active_id = active.id.clone();
                        let title_for_db = title.clone();
                        let sender = self.state.content.conversation_catalog_tx.clone();
                        db_call(Arc::clone(&self.state.content.db), move |db| {
                            if let Some(updated) =
                                db.update_conversation(&active_id, Some(Some(&title_for_db)), None)?
                            {
                                publish_catalog(&sender, &updated);
                            }
                            Ok(())
                        })
                        .await
                        .map_err(|err| err.to_string())?;
                    }
                    Ok(ActionOutcome {
                        detail: if title.is_empty() {
                            "Created new conversation".into()
                        } else {
                            format!("Created conversation: {title}")
                        },
                        mutated_runtime: false,
                        notification: None,
                    })
                }
                Block::SetUnitext { action, .. } => {
                    let label = match action {
                        UnitextAction::Enable => "Enable UniText",
                        UnitextAction::Disable => "Disable UniText",
                        UnitextAction::Clear => "Clear UniText display",
                    };
                    if self.dry_run {
                        return Ok(ActionOutcome {
                            detail: label.into(),
                            mutated_runtime: !matches!(action, UnitextAction::Clear),
                            notification: None,
                        });
                    }
                    match action {
                        UnitextAction::Clear => {
                            self.state
                                .integrations
                                .unitext
                                .clear()
                                .map_err(|code| format!("Failed to clear UniText ({code})"))?;
                            Ok(ActionOutcome {
                                detail: "Cleared UniText display".into(),
                                mutated_runtime: false,
                                notification: None,
                            })
                        }
                        UnitextAction::Enable | UnitextAction::Disable => {
                            let enabled = matches!(action, UnitextAction::Enable);
                            let previous = set_runtime_unitext_enabled(&self.state, enabled);
                            let mut undo = self.undo_unitext.lock().unwrap();
                            if undo.is_none() {
                                *undo = Some(previous);
                            }
                            Ok(ActionOutcome {
                                detail: format!("Set UniText enabled = {enabled}"),
                                mutated_runtime: true,
                                notification: None,
                            })
                        }
                    }
                }
                Block::SetGlossarySourceEnabled {
                    source_id, enabled, ..
                } => {
                    let mut next_cfg = current_runtime_glossary_config(&self.state);
                    let mut matched_name = None;
                    for source in &mut next_cfg.sources {
                        match source {
                            GlossarySource::Local {
                                id,
                                name,
                                enabled: flag,
                            } => {
                                if id == source_id {
                                    matched_name = Some(name.clone());
                                    *flag = *enabled;
                                }
                            }
                            GlossarySource::Subscription {
                                id,
                                url,
                                display_name,
                                enabled: flag,
                            } => {
                                if id == source_id {
                                    matched_name = Some(
                                        display_name
                                            .clone()
                                            .filter(|s| !s.trim().is_empty())
                                            .unwrap_or_else(|| url.clone()),
                                    );
                                    *flag = *enabled;
                                }
                            }
                        }
                    }
                    let Some(name) = matched_name else {
                        return Err(format!("Glossary source `{source_id}` not found"));
                    };
                    if self.dry_run {
                        return Ok(ActionOutcome {
                            detail: format!("Set glossary `{name}` enabled = {enabled}"),
                            mutated_runtime: true,
                            notification: None,
                        });
                    }
                    let previous_cfg = current_runtime_glossary_config(&self.state);
                    self.state.content.glossary.set_config_async(next_cfg).await;
                    let mut undo = self.undo_glossary.lock().unwrap();
                    if undo.is_none() {
                        *undo = Some(previous_cfg);
                    }
                    Ok(ActionOutcome {
                        detail: format!("Set glossary `{name}` enabled = {enabled}"),
                        mutated_runtime: true,
                        notification: None,
                    })
                }
                Block::SendOscParameter {
                    parameter,
                    value_type,
                    value,
                    ..
                } => {
                    let trimmed = parameter.trim();
                    let addr = if trimmed.starts_with('/') {
                        trimmed.to_owned()
                    } else {
                        format!("/avatar/parameters/{trimmed}")
                    };
                    let arg = parse_osc_value(*value_type, value)?;
                    if self.dry_run {
                        return Ok(ActionOutcome {
                            detail: format!("Send OSC {addr} = {value}"),
                            mutated_runtime: false,
                            notification: None,
                        });
                    }
                    let port = self
                        .state
                        .config
                        .config
                        .read()
                        .expect("config lock")
                        .osc
                        .port;
                    crate::osc::send_osc_value(port, addr.clone(), arg).await?;
                    Ok(ActionOutcome {
                        detail: format!("Sent OSC {addr} = {value}"),
                        mutated_runtime: false,
                        notification: None,
                    })
                }
                Block::SetVrOverlayVisible {
                    target, visible, ..
                } => {
                    let target_name = match target {
                        VrOverlayTarget::Headset => "headset",
                        VrOverlayTarget::Wrist => "wrist",
                        VrOverlayTarget::Both => "headset & wrist",
                    };
                    if self.dry_run {
                        return Ok(ActionOutcome {
                            detail: format!("Set VR overlay ({target_name}) visible = {visible}"),
                            mutated_runtime: true,
                            notification: None,
                        });
                    }
                    let previous_override = *self.state.config.vr_overlay_override_tx.borrow();
                    let mut next_override = previous_override;
                    match target {
                        VrOverlayTarget::Headset => next_override.headset_enabled = Some(*visible),
                        VrOverlayTarget::Wrist => next_override.wrist_enabled = Some(*visible),
                        VrOverlayTarget::Both => {
                            next_override.headset_enabled = Some(*visible);
                            next_override.wrist_enabled = Some(*visible);
                        }
                    }
                    self.state
                        .config
                        .vr_overlay_override_tx
                        .send_if_modified(|current| {
                            if *current == next_override {
                                return false;
                            }
                            *current = next_override;
                            true
                        });
                    let mut undo = self.undo_vr_overlay.lock().unwrap();
                    if undo.is_none() {
                        *undo = Some(previous_override);
                    }
                    Ok(ActionOutcome {
                        detail: format!("Set VR overlay ({target_name}) visible = {visible}"),
                        mutated_runtime: true,
                        notification: None,
                    })
                }
                Block::Notify {
                    title,
                    message,
                    tone,
                    channel,
                    ..
                } => {
                    let rendered_title = render_template(title, ctx);
                    let trimmed_title = rendered_title.trim();
                    let title_opt = (!trimmed_title.is_empty()).then(|| trimmed_title.to_owned());
                    let rendered_message = render_template(message, ctx);
                    let detail = match &title_opt {
                        Some(t) if !rendered_message.trim().is_empty() => {
                            format!("{t}: {rendered_message}")
                        }
                        Some(t) => t.clone(),
                        None => rendered_message.clone(),
                    };
                    Ok(ActionOutcome {
                        detail,
                        mutated_runtime: false,
                        notification: Some(EmittedNotification {
                            title: title_opt,
                            message: rendered_message,
                            tone: *tone,
                            channel: *channel,
                        }),
                    })
                }
                _ => Ok(ActionOutcome {
                    detail: String::new(),
                    mutated_runtime: false,
                    notification: None,
                }),
            }
        })
    }
}

pub(crate) async fn execute_rule(
    state: &Arc<AppState>,
    rule: &AutomationRule,
    ctx: AutomationContext,
    dry_run: bool,
    match_all_flows: bool,
    stale_rx: Option<watch::Receiver<u64>>,
    expected_gen: u64,
) -> (AutomationRunRecord, bool) {
    execute_rule_scoped(
        state,
        rule,
        ctx,
        dry_run,
        match_all_flows,
        None,
        stale_rx,
        expected_gen,
    )
    .await
}

pub(crate) async fn dry_run_rule(
    state: &Arc<AppState>,
    rule: &AutomationRule,
    overrides: AutomationContextOverrides,
) -> AutomationRunRecord {
    let match_all_flows = overrides
        .all_flows
        .unwrap_or(overrides.trigger_type.is_none());
    let effective_trigger = overrides
        .trigger_type
        .unwrap_or_else(|| rule.definition.primary_trigger_type());
    let base = live_context(
        state,
        effective_trigger,
        overrides.previous_world_name.clone(),
    );
    let ctx = overrides.apply_to(base, effective_trigger);
    let (record, _) = execute_rule(state, rule, ctx, true, match_all_flows, None, 0).await;
    record
}

pub(crate) async fn list_automations_snapshot(
    state: &AppState,
) -> AppResult<AutomationListSnapshot> {
    let automations = state
        .content
        .db_read_call(|db| db.list_automations())
        .await?;
    let context = live_context(state, TriggerType::Manual, None);
    let paused = state.integrations.automation.is_paused();
    let undo = state.integrations.automation.undo_info();
    Ok(AutomationListSnapshot {
        automations,
        paused,
        undo,
        context,
    })
}

#[allow(clippy::too_many_arguments)]
async fn execute_rule_scoped(
    state: &Arc<AppState>,
    rule: &AutomationRule,
    ctx: AutomationContext,
    dry_run: bool,
    match_all_flows: bool,
    only_flow_id: Option<&str>,
    stale_rx: Option<watch::Receiver<u64>>,
    expected_gen: u64,
) -> (AutomationRunRecord, bool) {
    let started_at = now_iso8601();
    let executor = LiveExecutor::new(Arc::clone(state), dry_run);
    let outcome = run_definition(
        &rule.definition,
        &ctx,
        dry_run,
        match_all_flows,
        only_flow_id,
        &executor,
        stale_rx,
        expected_gen,
    )
    .await;
    let finished_at = now_iso8601();

    let undo_available = if !dry_run {
        if let Some(undo) = executor.take_undo(rule.name.clone()) {
            *state
                .integrations
                .automation
                .last_undo
                .lock()
                .expect("automation undo lock") = Some(undo);
            true
        } else {
            false
        }
    } else {
        false
    };

    let record = AutomationRunRecord {
        id: uuid::Uuid::new_v4().to_string(),
        automation_id: rule.id.clone(),
        trigger_type: ctx.trigger_type,
        status: outcome.status,
        dry_run,
        context: ctx,
        trace: outcome.trace,
        error: outcome.error,
        started_at,
        finished_at,
    };

    if !dry_run {
        let record_for_db = record.clone();
        if let Err(err) = db_call(Arc::clone(&state.content.db), move |db| {
            db.record_automation_run(&record_for_db)
        })
        .await
        {
            tracing::warn!(%err, automation_id = %rule.id, "Failed to persist automation run");
        }

        if outcome.mutated_runtime
            || !outcome.notifications.is_empty()
            || record.status == RunStatus::Failed
            || (outcome.executed_any && record.status == RunStatus::Succeeded)
        {
            let notifications: Vec<_> = outcome
                .notifications
                .into_iter()
                .map(|item| {
                    json!({
                        "title": item.title,
                        "message": item.message,
                        "tone": item.tone,
                        "channel": item.channel,
                    })
                })
                .collect();
            state.integrations.domain_events.automation_executed(json!({
                "automation_id": rule.id,
                "automation_name": rule.name,
                "status": record.status,
                "trigger_type": record.trigger_type,
                "undo_available": undo_available,
                "mutated_runtime": outcome.mutated_runtime,
                "executed_any": outcome.executed_any,
                "notify_on_success": rule.definition.notify_on_success,
                "notifications": notifications,
                "error": record.error,
                "finished_at": record.finished_at,
            }));
        }
    }

    (record, outcome.stop_matching)
}

pub(crate) async fn undo_last(state: &AppState) -> AppOpResult<Option<String>> {
    let snapshot = state
        .integrations
        .automation
        .last_undo
        .lock()
        .expect("automation undo lock")
        .take();
    let Some(snapshot) = snapshot else {
        return Ok(None);
    };
    if let Some(previous_session) = snapshot.previous_language_session {
        switch_active_language_session(state, previous_session).await?;
    }
    if let Some(previous_osc) = snapshot.previous_osc_enabled {
        set_runtime_osc_enabled(state, previous_osc);
    }
    if let Some(previous_unitext) = snapshot.previous_unitext_enabled {
        set_runtime_unitext_enabled(state, previous_unitext);
    }
    if let Some(previous_capture) = snapshot.previous_capture_running {
        if previous_capture {
            let input = capture_input_from_active_session(state);
            let _ = crate::app_ops::capture::start_capture(state, input).await;
        } else {
            crate::app_ops::capture::stop_capture(state).await;
        }
    }
    if let Some(previous_glossary) = snapshot.previous_glossary_config {
        state
            .content
            .glossary
            .set_config_async(previous_glossary)
            .await;
    }
    if let Some(previous_override) = snapshot.previous_vr_overlay {
        state
            .config
            .vr_overlay_override_tx
            .send_if_modified(|current| {
                if *current == previous_override {
                    return false;
                }
                *current = previous_override;
                true
            });
    }
    Ok(Some(snapshot.automation_name))
}

fn capture_input_from_active_session(
    state: &AppState,
) -> crate::language_session::CaptureStartInput {
    match &*state
        .config
        .language_session
        .read()
        .expect("language session lock")
    {
        ActiveLanguageSession::Global => crate::language_session::CaptureStartInput::default(),
        ActiveLanguageSession::Preset { preset_id, .. } => {
            crate::language_session::CaptureStartInput {
                language_preset_id: Some(preset_id.clone()),
                language_override: None,
            }
        }
        ActiveLanguageSession::Override { snapshot } => {
            crate::language_session::CaptureStartInput {
                language_preset_id: None,
                language_override: Some(crate::language_session::LanguageOverrideInput {
                    speaker_recognition_languages: snapshot.speaker_recognition_languages.clone(),
                    microphone_recognition_languages: snapshot
                        .microphone_recognition_languages
                        .clone(),
                    translation_mode: snapshot.translation.mode.clone(),
                    speaker_targets: snapshot.translation.speaker_targets.clone(),
                    microphone_targets: snapshot.translation.microphone_targets.clone(),
                    osc_translation_strategy: snapshot.osc_translation_strategy.clone(),
                }),
            }
        }
    }
}

fn current_runtime_glossary_config(state: &AppState) -> GlossaryConfig {
    let global = state.config.config.read().expect("config lock").clone();
    let mut cfg = crate::config::apply_feature_gates(&global).glossary;
    let live_enabled: HashMap<String, bool> = state
        .content
        .glossary
        .statuses()
        .into_iter()
        .map(|s| (s.id, s.enabled))
        .collect();
    for source in &mut cfg.sources {
        match source {
            GlossarySource::Local { id, enabled, .. }
            | GlossarySource::Subscription { id, enabled, .. } => {
                if let Some(&is_enabled) = live_enabled.get(id) {
                    *enabled = is_enabled;
                }
            }
        }
    }
    cfg
}

async fn dispatch_trigger(
    state: &Arc<AppState>,
    trigger_type: TriggerType,
    previous_world_name: Option<String>,
) {
    if state.integrations.automation.is_paused() {
        return;
    }
    let enabled = state
        .config
        .config
        .read()
        .expect("config lock")
        .features
        .automation;
    if !enabled {
        return;
    }
    let trigger_key = trigger_type.as_str().to_owned();
    let rules = match state
        .content
        .db_read_call(move |db| db.list_enabled_automations_by_trigger(&trigger_key))
        .await
    {
        Ok(rules) => rules,
        Err(err) => {
            tracing::warn!(%err, "Failed to load automation rules for trigger");
            return;
        }
    };
    if rules.is_empty() {
        return;
    }

    let (generation, stale_rx) = state.integrations.automation.bump_trigger_generation();
    let ctx = live_context(state, trigger_type, previous_world_name);

    for rule in rules {
        let cooldown_ms = rule
            .definition
            .effective_flows()
            .into_iter()
            .filter(|flow| !flow.disabled && flow.trigger.trigger_type == trigger_type)
            .map(|flow| flow.trigger.cooldown_ms)
            .min()
            .unwrap_or(rule.definition.trigger.cooldown_ms);
        let cooldown_key = format!("{}:{}", rule.id, trigger_type.as_str());
        if !state
            .integrations
            .automation
            .check_and_record_cooldown(&cooldown_key, cooldown_ms)
        {
            continue;
        }
        let (_record, stop_matching) = execute_rule(
            state,
            &rule,
            ctx.clone(),
            false,
            false,
            Some(stale_rx.clone()),
            generation,
        )
        .await;
        if stop_matching {
            break;
        }
    }
}

async fn evaluate_condition_triggers(state: &Arc<AppState>, fire_edges: bool) {
    if state.integrations.automation.is_paused() {
        return;
    }
    let enabled = state
        .config
        .config
        .read()
        .expect("config lock")
        .features
        .automation;
    if !enabled {
        return;
    }
    let trigger_key = TriggerType::ConditionMatched.as_str().to_owned();
    let rules = match state
        .content
        .db_read_call(move |db| db.list_enabled_automations_by_trigger(&trigger_key))
        .await
    {
        Ok(rules) => rules,
        Err(err) => {
            tracing::warn!(%err, "Failed to load condition-triggered automations");
            return;
        }
    };
    if rules.is_empty() {
        state
            .integrations
            .automation
            .condition_states
            .lock()
            .expect("automation condition states lock")
            .clear();
        return;
    }

    let ctx = live_context(state, TriggerType::ConditionMatched, None);
    let mut live_keys = std::collections::HashSet::new();
    let mut to_fire: Vec<(AutomationRule, String, u64)> = Vec::new();

    {
        let mut states = state
            .integrations
            .automation
            .condition_states
            .lock()
            .expect("automation condition states lock");

        for rule in &rules {
            for flow in rule.definition.effective_flows() {
                if flow.disabled
                    || flow.trigger.trigger_type != TriggerType::ConditionMatched
                    || flow.trigger.conditions.is_empty()
                {
                    continue;
                }
                let key = format!("{}:{}", rule.id, flow.id);
                live_keys.insert(key.clone());
                let matched =
                    evaluate_conditions(flow.trigger.combinator, &flow.trigger.conditions, &ctx)
                        .unwrap_or(false);
                let prev = states.insert(key, matched);
                if fire_edges && prev == Some(false) && matched {
                    to_fire.push((rule.clone(), flow.id, flow.trigger.cooldown_ms));
                }
            }
        }
        states.retain(|k, _| live_keys.contains(k));
    }

    if to_fire.is_empty() {
        return;
    }

    let (generation, stale_rx) = state.integrations.automation.bump_trigger_generation();
    for (rule, flow_id, cooldown_ms) in to_fire {
        let cooldown_key = format!("{}:{flow_id}", rule.id);
        if !state
            .integrations
            .automation
            .check_and_record_cooldown(&cooldown_key, cooldown_ms)
        {
            continue;
        }
        let (_record, stop_matching) = execute_rule_scoped(
            state,
            &rule,
            ctx.clone(),
            false,
            false,
            Some(&flow_id),
            Some(stale_rx.clone()),
            generation,
        )
        .await;
        if stop_matching {
            break;
        }
    }
}

pub(crate) fn spawn_automation_engine(
    state: Arc<AppState>,
    mut shutdown: watch::Receiver<bool>,
) -> JoinHandle<()> {
    let mut room_rx = state.content.room_context.subscribe();
    let mut log_rx = state.capture.vrchat_log.subscribe();
    let mut mute_rx = state.integrations.vrchat_mute_sync.subscribe();
    let mut capture_rx = state.capture.subscribe_capture_requested();
    let mut committed_rx = state.config.subscribe_committed();
    let mut overlay_override_rx = state.config.subscribe_vr_overlay_override();
    let mut lifecycle_rx = state.content.subtitle_output.subscribe();

    tokio::spawn(async move {
        let initial_room = room_rx.borrow_and_update().clone();
        let _ = log_rx.borrow_and_update();
        let _ = capture_rx.borrow_and_update();
        let _ = committed_rx.borrow_and_update();
        let _ = overlay_override_rx.borrow_and_update();
        let mut last_scope_id = initial_room.scope_id;
        let mut last_world_name = initial_room.world_name;
        let mut last_muted = mute_rx.borrow_and_update().muted;
        if last_scope_id.is_some() {
            *state
                .integrations
                .automation
                .world_entered_at
                .lock()
                .expect("automation entered lock") = Some(Instant::now());
        }
        evaluate_condition_triggers(&state, false).await;

        let mut tick = tokio::time::interval(Duration::from_secs(5));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        tick.tick().await;

        loop {
            tokio::select! {
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        break;
                    }
                }
                changed = room_rx.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    let next = room_rx.borrow_and_update().clone();
                    let scope_changed = next.scope_id != last_scope_id;
                    let name_appeared = next.scope_id.is_some()
                        && next.world_name.is_some()
                        && next.world_name != last_world_name;

                    if scope_changed && next.scope_id.is_none() && last_scope_id.is_some() {
                        let prev_world = last_world_name.clone();
                        let elapsed = state
                            .integrations
                            .automation
                            .world_entered_at
                            .lock()
                            .expect("automation entered lock")
                            .take()
                            .map(|t| t.elapsed().as_secs())
                            .unwrap_or(0);
                        *state
                            .integrations
                            .automation
                            .last_world_duration_secs
                            .lock()
                            .expect("automation duration lock") = elapsed;
                        *state
                            .integrations
                            .automation
                            .last_world_name
                            .lock()
                            .expect("automation last world lock") = prev_world.clone();
                        last_scope_id = None;
                        last_world_name = None;
                        dispatch_trigger(&state, TriggerType::VrchatWorldLeft, prev_world).await;
                    } else if (scope_changed && next.scope_id.is_some() && next.world_name.is_some())
                        || name_appeared
                    {
                        let prev_world = last_world_name.clone();
                        *state
                            .integrations
                            .automation
                            .world_entered_at
                            .lock()
                            .expect("automation entered lock") = Some(Instant::now());
                        *state
                            .integrations
                            .automation
                            .last_world_duration_secs
                            .lock()
                            .expect("automation duration lock") = 0;
                        *state
                            .integrations
                            .automation
                            .last_world_name
                            .lock()
                            .expect("automation last world lock") = prev_world.clone();
                        last_scope_id = next.scope_id;
                        last_world_name = next.world_name;
                        dispatch_trigger(&state, TriggerType::VrchatWorldEntered, prev_world).await;
                    } else {
                        last_scope_id = next.scope_id;
                        if next.world_name.is_some() {
                            last_world_name = next.world_name;
                        }
                    }
                    evaluate_condition_triggers(&state, true).await;
                }
                changed = log_rx.changed() => {
                    if changed.is_ok() {
                        let _ = log_rx.borrow_and_update();
                        evaluate_condition_triggers(&state, true).await;
                    }
                }
                changed = mute_rx.changed() => {
                    if changed.is_err() {
                        break;
                    }
                    let next_muted = mute_rx.borrow_and_update().muted;
                    if let (Some(prev), Some(curr)) = (last_muted, next_muted)
                        && prev != curr
                    {
                        last_muted = next_muted;
                        dispatch_trigger(&state, TriggerType::VrchatMuteChanged, None).await;
                    } else if next_muted.is_some() {
                        last_muted = next_muted;
                    }
                    evaluate_condition_triggers(&state, true).await;
                }
                changed = capture_rx.changed() => {
                    if changed.is_ok() {
                        let _ = capture_rx.borrow_and_update();
                        evaluate_condition_triggers(&state, true).await;
                    }
                }
                changed = committed_rx.changed() => {
                    if changed.is_ok() {
                        let _ = committed_rx.borrow_and_update();
                        evaluate_condition_triggers(&state, true).await;
                    }
                }
                changed = overlay_override_rx.changed() => {
                    if changed.is_ok() {
                        let _ = overlay_override_rx.borrow_and_update();
                        evaluate_condition_triggers(&state, true).await;
                    }
                }
                event = lifecycle_rx.recv() => {
                    match event {
                        Ok(ev) => {
                            if let crate::domain_events::SubtitleLifecycleEvent::Final {
                                subtitle,
                                from_asr: true,
                                ..
                            } = ev.as_ref()
                                && let Some(lang) = subtitle.language.as_deref()
                            {
                                let trimmed = lang.trim();
                                if !trimmed.is_empty() {
                                    *state
                                        .integrations
                                        .automation
                                        .last_detected_language
                                        .lock()
                                        .expect("automation last language lock") = Some(trimmed.to_owned());
                                    evaluate_condition_triggers(&state, true).await;
                                }
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    }
                }
                _ = tick.tick() => {
                    evaluate_condition_triggers(&state, true).await;
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekday_key_maps_all_seven_days() {
        assert_eq!(weekday_key(Weekday::Monday), "mon");
        assert_eq!(weekday_key(Weekday::Tuesday), "tue");
        assert_eq!(weekday_key(Weekday::Wednesday), "wed");
        assert_eq!(weekday_key(Weekday::Thursday), "thu");
        assert_eq!(weekday_key(Weekday::Friday), "fri");
        assert_eq!(weekday_key(Weekday::Saturday), "sat");
        assert_eq!(weekday_key(Weekday::Sunday), "sun");
    }

    #[tokio::test]
    async fn vr_overlay_override_survives_settings_commit_and_undo_restores_persisted_state() {
        let dir = tempfile::tempdir().unwrap();
        let handle = crate::start(crate::CoreOptions {
            config_path: dir.path().join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("automation-overlay-override".into()),
            vad_model_path: Some(dir.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();

        let state = Arc::clone(&handle.state);
        let initial_headset = state.config.effective_vr_overlay_config().headset.enabled;
        let toggled_headset = !initial_headset;

        let rule = AutomationRule {
            id: "rule-hide-headset".into(),
            name: "Toggle headset overlay".into(),
            icon: String::new(),
            color: String::new(),
            enabled: true,
            sort_order: 0,
            definition: crate::models::automation::AutomationDefinition {
                format_version: crate::models::automation::AUTOMATION_FORMAT_VERSION,
                trigger: crate::models::automation::TriggerConfig {
                    trigger_type: TriggerType::Manual,
                    cooldown_ms: 0,
                    stop_propagation_on_match: false,
                    combinator: crate::models::automation::ConditionCombinator::All,
                    conditions: Vec::new(),
                },
                blocks: vec![Block::SetVrOverlayVisible {
                    id: "block-1".into(),
                    target: VrOverlayTarget::Headset,
                    visible: toggled_headset,
                    disabled: false,
                }],
                flows: None,
                notify_on_success: false,
            },
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        };

        let ctx = live_context(&state, TriggerType::Manual, None);
        assert_eq!(ctx.vr_overlay_headset_visible, initial_headset);

        let (record, _) = execute_rule(&state, &rule, ctx, false, false, None, 0).await;
        assert_eq!(record.status, RunStatus::Succeeded);
        assert_eq!(
            *state.config.vr_overlay_override_tx.borrow(),
            VrOverlayVisibilityOverride {
                headset_enabled: Some(toggled_headset),
                wrist_enabled: None,
            }
        );
        assert_eq!(
            state.config.effective_vr_overlay_config().headset.enabled,
            toggled_headset
        );
        assert_eq!(
            live_context(&state, TriggerType::Manual, None).vr_overlay_headset_visible,
            toggled_headset
        );

        // Commit a settings update that modifies persisted vr_overlay settings.
        let updated = {
            let mut cfg = state.config.config.write().unwrap();
            cfg.vr_overlay.enabled = true;
            cfg.vr_overlay.wrist.max_entries = 5;
            cfg.vr_overlay.headset.enabled = initial_headset;
            cfg.clone()
        };
        state.config.publish_committed(updated);

        // Active override must survive the settings commit while newer persisted fields apply.
        let effective_after_commit = state.config.effective_vr_overlay_config();
        assert_eq!(effective_after_commit.headset.enabled, toggled_headset);
        assert!(effective_after_commit.enabled);
        assert_eq!(effective_after_commit.wrist.max_entries, 5);

        // Undoing the automation clears only the override without overwriting newer persisted settings.
        let undone = undo_last(&state).await.unwrap();
        assert_eq!(undone.as_deref(), Some("Toggle headset overlay"));
        assert_eq!(
            *state.config.vr_overlay_override_tx.borrow(),
            VrOverlayVisibilityOverride::default()
        );
        let effective_after_undo = state.config.effective_vr_overlay_config();
        assert_eq!(effective_after_undo.headset.enabled, initial_headset);
        assert!(effective_after_undo.enabled);
        assert_eq!(effective_after_undo.wrist.max_entries, 5);

        handle.shutdown().await.unwrap();
    }
}
