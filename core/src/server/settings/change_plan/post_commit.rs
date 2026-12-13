use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::config::AppConfig;
use crate::credentials;
use crate::db::conversations::publish_latest_catalog;

use super::super::super::{SettingsContext, capture, db_call};

pub(super) struct PostCommitUpdates {
    storage_quota_changed: bool,
    vrcx_changed: bool,
    vr_overlay_changed: bool,
    vision_changed: bool,
    local_inference_changed: bool,
    local_translation_changed: bool,
    ocr_device_changed: bool,
}

impl PostCommitUpdates {
    pub(super) fn between(current: &AppConfig, candidate: &AppConfig) -> Self {
        Self {
            storage_quota_changed: candidate.storage.subtitle_history_max_bytes
                != current.storage.subtitle_history_max_bytes,
            vrcx_changed: candidate.vrcx != current.vrcx,
            vr_overlay_changed: candidate.vr_overlay != current.vr_overlay
                || !candidate.ocr.same_runtime_settings(&current.ocr),
            local_inference_changed: candidate.local_inference != current.local_inference,
            local_translation_changed: candidate.local_translation != current.local_translation,
            ocr_device_changed: candidate.ocr.device != current.ocr.device
                || candidate.ocr.gpu_device != current.ocr.gpu_device,
            vision_changed: candidate.vision != current.vision
                || candidate.features != current.features
                || current.vision.profile_id.as_ref().is_some_and(|id| {
                    current
                        .asr
                        .api_profiles
                        .iter()
                        .find(|profile| &profile.id == id)
                        != candidate
                            .asr
                            .api_profiles
                            .iter()
                            .find(|profile| &profile.id == id)
                }),
        }
    }

    pub(super) async fn apply(
        &self,
        state: &SettingsContext,
        candidate: &AppConfig,
        effective_candidate: &AppConfig,
    ) {
        let glossary_refresh_ids = state
            .content
            .glossary
            .set_config_async(effective_candidate.glossary.clone())
            .await;
        state
            .config
            .config_changed
            .send_modify(|revision| *revision = revision.wrapping_add(1));
        state
            .config
            .download_sources
            .set_preference(candidate.storage.model_download_source);
        state
            .config
            .gpu_catalog
            .set_global_preference(&candidate.local_inference.gpu_preference);
        state
            .capture
            .qwen_runtime
            .set_keep_loaded(candidate.asr.managed_qwen.keep_loaded);
        if self.local_translation_changed {
            state
                .content
                .plamo_runtime
                .set_config(candidate.local_translation.clone());
        }
        if (self.local_translation_changed || self.local_inference_changed)
            && let Err(error) = state.content.plamo_runtime.stop().await
        {
            tracing::warn!(%error, "Failed to stop local PLaMo runtime after GPU setting update");
        }
        if self.local_inference_changed
            && let Err(error) = state.content.local_llama_runtime.stop().await
        {
            tracing::warn!(%error, "Failed to stop local llama runtime after GPU setting update");
        }
        state.config.features_tx.send_if_modified(|features| {
            if *features == candidate.features {
                return false;
            }
            *features = candidate.features.clone();
            true
        });
        if self.vision_changed {
            state
                .config
                .vision_config_tx
                .send_replace(crate::config::apply_feature_gates(candidate).vision);
        }
        if !candidate.features.ocr {
            state.config.local_ocr.cancel_download().await;
        }
        state
            .config
            .local_ocr
            .set_keep_loaded(effective_candidate.ocr.keep_loaded);
        if !effective_candidate.features.ocr
            || !effective_candidate.ocr.master_enabled
            || (!effective_candidate.ocr.enabled && !effective_candidate.ocr.desktop_enabled)
            || (effective_candidate.ocr.use_vision_model
                && !(effective_candidate.ocr.enabled
                    && effective_candidate.ocr.display_mode
                        == crate::config::VrOcrDisplayMode::Stereo))
            || self.ocr_device_changed
            || self.local_inference_changed
        {
            state.config.local_ocr.unload_engine();
        }

        if self.storage_quota_changed {
            apply_storage_quota(state, candidate.storage.subtitle_history_max_bytes).await;
        }
        state.integrations.osc.update_config(
            if state.capture.capture_requested.load(Ordering::SeqCst) {
                effective_candidate.osc.clone()
            } else {
                crate::config::apply_feature_gates(candidate).osc
            },
        );
        state.integrations.unitext.update_config(
            effective_candidate.unitext.clone(),
            effective_candidate.vrchat_player_id.clone(),
        );
        state.integrations.vrchat_mute_sync.update_enabled(
            effective_candidate.osc.mute_sync_enabled
                || effective_candidate.unitext.mute_sync_enabled,
        );
        if self.vrcx_changed {
            let token = credentials::blocking(credentials::read_vrcx_token)
                .await
                .unwrap_or_else(|error| {
                    tracing::warn!(%error, "VRCX-0 token could not be read after settings update");
                    None
                });
            state
                .integrations
                .vrcx
                .reconfigure(effective_candidate.vrcx.clone(), token)
                .await;
        }
        refresh_glossaries(state, glossary_refresh_ids);
        if self.vr_overlay_changed {
            state.integrations.vr_overlay_config_tx.send_replace((
                effective_candidate.vr_overlay.clone(),
                effective_candidate.ocr.clone(),
            ));
        }
        if capture::has_audio_sources(effective_candidate)
            && crate::providers::requires_local_vad(&effective_candidate.asr.backend)
            && !state.capture.vad_preparer.is_ready()
        {
            let vad_preparer = state.capture.vad_preparer.clone();
            tokio::spawn(async move {
                if let Err(error) = vad_preparer.ensure_prepared().await {
                    tracing::warn!(%error, "Silero VAD model unavailable; energy fallback remains active");
                }
            });
        }
    }
}

async fn apply_storage_quota(state: &SettingsContext, max_bytes: u64) {
    let conversation_catalog = state.content.conversation_catalog_tx.clone();
    let db_read = Arc::clone(&state.content.db_read);
    let write_db = Arc::clone(&state.content.db);
    if let Err(error) = db_call(Arc::clone(&write_db), move |db| {
        if db.set_subtitle_history_max_bytes(max_bytes)? {
            publish_latest_catalog(db, &conversation_catalog);
        }
        Ok(())
    })
    .await
    {
        tracing::warn!(%error, "subtitle history storage quota could not be enforced immediately");
    }
    if !Arc::ptr_eq(&write_db, &db_read) {
        let _ = db_call(db_read, move |db| {
            db.set_read_only_quota(max_bytes);
            Ok(())
        })
        .await;
    }
}

fn refresh_glossaries(state: &SettingsContext, glossary_refresh_ids: Vec<String>) {
    if glossary_refresh_ids.is_empty() {
        return;
    }
    let glossary = Arc::clone(&state.content.glossary);
    let mut features = state.config.features_tx.subscribe();
    let mut shutdown = state.integrations.shutdown.clone();
    let task_state = state.clone();
    let handle = tokio::spawn(async move {
        let mut refreshed = false;
        for id in glossary_refresh_ids {
            let result = tokio::select! {
                biased;
                _ = shutdown.changed() => return,
                _ = features.wait_for(|features| !features.glossary) => return,
                result = glossary.refresh(&id) => result,
            };
            match result {
                Ok(updated) => refreshed |= updated,
                Err(error) => {
                    tracing::warn!(subscription_id = %id, code = error.code, detail = %error.detail, "glossary subscription refresh failed");
                }
            }
        }
        if refreshed
            && !*shutdown.borrow()
            && let Err((_, body)) = capture::reload_glossary_asr_context(&task_state).await
        {
            tracing::warn!(detail = ?body, "ASR glossary context could not be reloaded");
        }
    });
    state.content.glossary.replace_refresh_task(handle);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_profile_metadata_changes_notify_vision() {
        let mut current = AppConfig::default();
        current.vision.profile_id = Some("images".into());
        current.asr.api_profiles.push(crate::config::ApiProfile {
            id: "images".into(),
            name: "Images".into(),
            ..Default::default()
        });
        let mut candidate = current.clone();
        candidate.asr.api_profiles[0].name = "Renamed images".into();
        assert_eq!(candidate.vision, current.vision);
        assert!(PostCommitUpdates::between(&current, &candidate).vision_changed);

        candidate = current.clone();
        candidate.asr.api_profiles.clear();
        assert!(PostCommitUpdates::between(&current, &candidate).vision_changed);

        candidate = current.clone();
        candidate.asr.api_profiles.push(crate::config::ApiProfile {
            id: "unrelated".into(),
            name: "Other service".into(),
            ..Default::default()
        });
        assert!(!PostCommitUpdates::between(&current, &candidate).vision_changed);
    }

    #[test]
    fn only_changed_runtime_notifications_are_marked() {
        let current = AppConfig::default();
        let mut candidate = current.clone();
        candidate.storage.subtitle_history_max_bytes += 1;
        candidate.vrcx.enabled.toggle();

        let updates = PostCommitUpdates::between(&current, &candidate);

        assert!(updates.storage_quota_changed);
        assert!(updates.vrcx_changed);
        assert!(!updates.vr_overlay_changed);
        assert!(!updates.vision_changed);

        let mut ocr_keep_loaded = current.clone();
        ocr_keep_loaded.ocr.keep_loaded = true;
        let ocr_updates = PostCommitUpdates::between(&current, &ocr_keep_loaded);
        assert!(!ocr_updates.vr_overlay_changed);
        assert!(!ocr_updates.ocr_device_changed);
    }
}
