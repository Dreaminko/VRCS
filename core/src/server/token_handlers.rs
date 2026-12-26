use std::future::Future;
use std::pin::Pin;

use axum::Json;
use axum::http::StatusCode;
use serde::Deserialize;

use crate::config::AppConfig;
use crate::credentials;

use super::{ApiResult, SettingsContext, api_error};

#[derive(Deserialize)]
pub(super) struct TokenInput {
    token: String,
}

pub(super) type ReloadFuture<'a> = Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;

#[derive(Clone, Copy)]
pub(super) struct RollbackTokenSpec {
    pub(super) status: fn() -> Result<credentials::CredentialStatus, String>,
    pub(super) read_stored_for_use: fn() -> Result<Option<String>, String>,
    pub(super) write: fn(&str) -> Result<(), String>,
    pub(super) delete: fn() -> Result<(), String>,
    pub(super) error_prefix: &'static str,
    pub(super) env_var: &'static str,
    pub(super) lock_capture_control: bool,
    pub(super) delete_requires_token: fn(&AppConfig) -> bool,
    pub(super) delete_blocked_detail: &'static str,
    pub(super) reload_if_active:
        for<'a> fn(&'a SettingsContext, &'a AppConfig, String) -> ReloadFuture<'a>,
}

fn error_code_or(error: &str, prefix: &str, suffix: &str) -> String {
    credentials::error_reason_code(error)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{prefix}.{suffix}"))
}

pub(super) async fn token_status(
    spec: RollbackTokenSpec,
) -> ApiResult<Json<credentials::CredentialStatus>> {
    credentials::blocking(spec.status)
        .await
        .map(Json)
        .map_err(|error| {
            let code = error_code_or(&error, spec.error_prefix, "token_status_failed");
            api_error(StatusCode::INTERNAL_SERVER_ERROR, code, error)
        })
}

pub(super) async fn token_write(
    spec: RollbackTokenSpec,
    state: SettingsContext,
    input: TokenInput,
) -> ApiResult<Json<credentials::CredentialStatus>> {
    credentials::finish_mutation(async move {
        let _config_control = state.config.config_control.lock().await;
        // Restarting the MCP server cancels its running tool calls; wait out a capture change.
        let _capture_control = if spec.lock_capture_control {
            Some(state.capture.capture_control.lock().await)
        } else {
            None
        };
        let current = credentials::blocking(spec.status).await.map_err(|error| {
            let code = error_code_or(&error, spec.error_prefix, "token_status_failed");
            api_error(StatusCode::INTERNAL_SERVER_ERROR, code, error)
        })?;
        if current.environment_override {
            return Err(api_error(
                StatusCode::CONFLICT,
                format!("{}.token_environment_override", spec.error_prefix),
                format!("{} overrides stored credentials", spec.env_var),
            ));
        }
        let previous = credentials::blocking(spec.read_stored_for_use)
            .await
            .map_err(|error| {
                let code = error_code_or(&error, spec.error_prefix, "token_status_failed");
                api_error(StatusCode::INTERNAL_SERVER_ERROR, code, error)
            })?;
        let token = input.token.trim().to_string();
        let stored_token = token.clone();
        let write = spec.write;
        credentials::blocking(move || write(&stored_token))
            .await
            .map_err(|error| {
                let code = error_code_or(&error, spec.error_prefix, "token_invalid");
                api_error(StatusCode::UNPROCESSABLE_ENTITY, code, error)
            })?;

        let config =
            crate::config::apply_feature_gates(&state.config.config.read().expect("config lock"));
        if let Err(error) = (spec.reload_if_active)(&state, &config, token).await {
            if let Err(recovery) = restore_token(spec, previous).await {
                return Err(api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "settings.rollback_failed",
                    format!("{error}; token rollback failed: {recovery}"),
                ));
            }
            return Err(api_error(
                StatusCode::CONFLICT,
                format!("{}.token_reload_failed", spec.error_prefix),
                error,
            ));
        }
        token_status(spec).await
    })
    .await
    .map_err(|error| {
        api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "credentials.task_failed",
            error,
        )
    })?
}

pub(super) async fn token_delete(
    spec: RollbackTokenSpec,
    state: SettingsContext,
) -> ApiResult<Json<credentials::CredentialStatus>> {
    credentials::finish_mutation(async move {
        let _config_control = state.config.config_control.lock().await;
        let token_required = {
            let config = state.config.config.read().expect("config lock");
            (spec.delete_requires_token)(&config)
        };
        if token_required {
            return Err(api_error(
                StatusCode::CONFLICT,
                format!("{}.token_required", spec.error_prefix),
                spec.delete_blocked_detail,
            ));
        }
        let current = credentials::blocking(spec.status).await.map_err(|error| {
            let code = error_code_or(&error, spec.error_prefix, "token_status_failed");
            api_error(StatusCode::INTERNAL_SERVER_ERROR, code, error)
        })?;
        if current.environment_override {
            return Err(api_error(
                StatusCode::CONFLICT,
                format!("{}.token_environment_override", spec.error_prefix),
                format!("{} overrides stored credentials", spec.env_var),
            ));
        }
        credentials::blocking(spec.delete).await.map_err(|error| {
            let code = error_code_or(&error, spec.error_prefix, "token_delete_failed");
            api_error(StatusCode::INTERNAL_SERVER_ERROR, code, error)
        })?;
        token_status(spec).await
    })
    .await
    .map_err(|error| {
        api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "credentials.task_failed",
            error,
        )
    })?
}

async fn restore_token(spec: RollbackTokenSpec, previous: Option<String>) -> Result<(), String> {
    let write = spec.write;
    let delete = spec.delete;
    credentials::blocking(move || match previous {
        Some(token) => write(&token),
        None => delete(),
    })
    .await
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, OnceLock};
    use std::time::Duration;

    use axum::http::StatusCode;
    use tokio::sync::Mutex as AsyncMutex;

    use super::*;
    use crate::config::AppConfig;
    use crate::credentials::CredentialStatus;

    #[derive(Default)]
    struct MockStore {
        stored: Option<String>,
        environment_override: bool,
        fail_write_after: Option<usize>,
        write_calls: usize,
        fail_delete: Option<String>,
        delete_calls: usize,
        reload_error: Option<String>,
        reloaded_tokens: Vec<String>,
    }

    fn mock_store() -> &'static Mutex<MockStore> {
        static STORE: OnceLock<Mutex<MockStore>> = OnceLock::new();
        STORE.get_or_init(|| Mutex::new(MockStore::default()))
    }

    fn test_serial_lock() -> &'static AsyncMutex<()> {
        static LOCK: OnceLock<AsyncMutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| AsyncMutex::new(()))
    }

    fn reset_store(store: MockStore) {
        *mock_store().lock().expect("mock store lock") = store;
    }

    fn mock_status() -> Result<CredentialStatus, String> {
        let store = mock_store().lock().expect("mock store lock");
        let stored_configured = store.stored.is_some();
        Ok(CredentialStatus {
            configured: store.environment_override || stored_configured,
            stored_configured,
            environment_override: store.environment_override,
            source: if store.environment_override {
                Some("environment")
            } else if stored_configured {
                Some("keyring")
            } else {
                None
            },
            storage_available: true,
            reason_code: None,
        })
    }

    fn mock_read_stored() -> Result<Option<String>, String> {
        Ok(mock_store().lock().expect("mock store lock").stored.clone())
    }

    fn mock_write(value: &str) -> Result<(), String> {
        let mut store = mock_store().lock().expect("mock store lock");
        store.write_calls += 1;
        if let Some(limit) = store.fail_write_after
            && store.write_calls > limit
        {
            return Err("credentials.locked: keyring is locked".into());
        }
        if value.trim().is_empty() {
            return Err("token length is invalid".into());
        }
        store.stored = Some(value.to_owned());
        Ok(())
    }

    fn mock_delete() -> Result<(), String> {
        let mut store = mock_store().lock().expect("mock store lock");
        store.delete_calls += 1;
        if let Some(error) = store.fail_delete.clone() {
            return Err(error);
        }
        store.stored = None;
        Ok(())
    }

    fn mock_reload<'a>(
        _state: &'a SettingsContext,
        _config: &'a AppConfig,
        token: String,
    ) -> ReloadFuture<'a> {
        Box::pin(async move {
            let mut store = mock_store().lock().expect("mock store lock");
            store.reloaded_tokens.push(token);
            if let Some(error) = store.reload_error.clone() {
                return Err(error);
            }
            Ok(())
        })
    }

    fn mock_spec(lock_capture_control: bool) -> RollbackTokenSpec {
        RollbackTokenSpec {
            status: mock_status,
            read_stored_for_use: mock_read_stored,
            write: mock_write,
            delete: mock_delete,
            error_prefix: "test_srv",
            env_var: "VRCS_TEST_TOKEN",
            lock_capture_control,
            delete_requires_token: |config| config.features.mcp && config.mcp.enabled,
            delete_blocked_detail: "Disable test server before deleting its token",
            reload_if_active: mock_reload,
        }
    }

    async fn test_handle() -> (tempfile::TempDir, crate::CoreHandle, SettingsContext) {
        let directory = tempfile::tempdir().unwrap();
        let config_path = directory.path().join("config.json");
        let handle = crate::start(crate::CoreOptions {
            config_path,
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("token-handlers-test".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        let ctx = SettingsContext::from_app(&handle.state);
        (directory, handle, ctx)
    }

    #[test]
    fn integration_specs_preserve_lock_and_delete_guard_rules() {
        const {
            assert!(!super::super::external::TOKEN_SPEC.lock_capture_control);
            assert!(super::super::mcp::TOKEN_SPEC.lock_capture_control);
            assert!(!super::super::lan::TOKEN_SPEC.lock_capture_control);
        }

        let mut config = AppConfig::default();
        config.features.external_api = true;
        config.external_api.enabled = true;
        config.external_api.require_token = false;
        assert!(!(super::super::external::TOKEN_SPEC.delete_requires_token)(
            &config
        ));
        config.external_api.require_token = true;
        assert!((super::super::external::TOKEN_SPEC.delete_requires_token)(
            &config
        ));
        config.features.external_api = false;
        assert!(!(super::super::external::TOKEN_SPEC.delete_requires_token)(
            &config
        ));

        config.features.mcp = true;
        config.mcp.enabled = true;
        config.mcp.require_token = false;
        assert!(!(super::super::mcp::TOKEN_SPEC.delete_requires_token)(
            &config
        ));
        config.mcp.require_token = true;
        assert!((super::super::mcp::TOKEN_SPEC.delete_requires_token)(
            &config
        ));
        config.features.mcp = false;
        assert!(!(super::super::mcp::TOKEN_SPEC.delete_requires_token)(
            &config
        ));

        config.features.lan_server = true;
        config.lan_server.enabled = false;
        assert!(!(super::super::lan::TOKEN_SPEC.delete_requires_token)(
            &config
        ));
        config.lan_server.enabled = true;
        assert!((super::super::lan::TOKEN_SPEC.delete_requires_token)(
            &config
        ));
        config.features.lan_server = false;
        assert!(!(super::super::lan::TOKEN_SPEC.delete_requires_token)(
            &config
        ));
    }

    #[tokio::test]
    async fn environment_override_blocks_write_and_delete() {
        let _guard = test_serial_lock().lock().await;
        let (_dir, handle, ctx) = test_handle().await;
        reset_store(MockStore {
            environment_override: true,
            ..Default::default()
        });
        let spec = mock_spec(false);

        let (status, body) = token_write(
            spec,
            ctx.clone(),
            TokenInput {
                token: "new-secret".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["code"], "test_srv.token_environment_override");
        assert_eq!(
            body["detail"],
            "VRCS_TEST_TOKEN overrides stored credentials"
        );

        let (status, body) = token_delete(spec, ctx).await.unwrap_err();
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["code"], "test_srv.token_environment_override");
        assert_eq!(
            body["detail"],
            "VRCS_TEST_TOKEN overrides stored credentials"
        );

        {
            let store = mock_store().lock().expect("mock store lock");
            assert_eq!(store.write_calls, 0);
            assert_eq!(store.delete_calls, 0);
            assert!(store.reloaded_tokens.is_empty());
        }

        handle.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn delete_guard_blocks_when_required_and_allows_when_disabled() {
        let _guard = test_serial_lock().lock().await;
        let (_dir, handle, ctx) = test_handle().await;
        reset_store(MockStore {
            stored: Some("existing-token".into()),
            ..Default::default()
        });
        let spec = mock_spec(false);

        {
            let mut config = ctx.config.config.write().expect("config lock");
            config.features.mcp = true;
            config.mcp.enabled = true;
        }
        let (status, body) = token_delete(spec, ctx.clone()).await.unwrap_err();
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["code"], "test_srv.token_required");
        assert_eq!(
            body["detail"],
            "Disable test server before deleting its token"
        );
        assert_eq!(
            mock_store().lock().expect("mock store lock").delete_calls,
            0
        );

        {
            let mut config = ctx.config.config.write().expect("config lock");
            config.mcp.enabled = false;
        }
        let Json(status) = token_delete(spec, ctx).await.unwrap();
        assert!(!status.configured);
        assert!(!status.stored_configured);
        assert_eq!(
            mock_store().lock().expect("mock store lock").delete_calls,
            1
        );

        handle.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn reload_failure_restores_previous_token_or_deletes_new_token() {
        let _guard = test_serial_lock().lock().await;
        let (_dir, handle, ctx) = test_handle().await;
        let spec = mock_spec(false);

        // Case 1: previous token existed -> restored on reload failure
        reset_store(MockStore {
            stored: Some("old-token".into()),
            reload_error: Some("port busy".into()),
            ..Default::default()
        });
        let (status, body) = token_write(
            spec,
            ctx.clone(),
            TokenInput {
                token: "  new-token  ".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["code"], "test_srv.token_reload_failed");
        assert_eq!(body["detail"], "port busy");
        {
            let store = mock_store().lock().expect("mock store lock");
            assert_eq!(store.stored.as_deref(), Some("old-token"));
            assert_eq!(store.reloaded_tokens, vec!["new-token"]);
        }

        // Case 2: no previous token -> deleted on reload failure
        reset_store(MockStore {
            stored: None,
            reload_error: Some("bind failed".into()),
            ..Default::default()
        });
        let (status, body) = token_write(
            spec,
            ctx.clone(),
            TokenInput {
                token: "fresh-token".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["code"], "test_srv.token_reload_failed");
        assert_eq!(body["detail"], "bind failed");
        {
            let store = mock_store().lock().expect("mock store lock");
            assert_eq!(store.stored, None);
            assert_eq!(store.delete_calls, 1);
        }

        // Case 3: reload fails AND rollback fails -> 500 settings.rollback_failed
        reset_store(MockStore {
            stored: Some("old-token".into()),
            fail_write_after: Some(1),
            reload_error: Some("bind failed".into()),
            ..Default::default()
        });
        let (status, body) = token_write(
            spec,
            ctx,
            TokenInput {
                token: "another-token".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body["code"], "settings.rollback_failed");
        assert_eq!(
            body["detail"],
            "bind failed; token rollback failed: credentials.locked: keyring is locked"
        );

        handle.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn capture_control_lock_is_acquired_only_when_configured() {
        let _guard = test_serial_lock().lock().await;
        let (_dir, handle, ctx) = test_handle().await;
        reset_store(MockStore::default());

        let capture_guard = ctx.capture.capture_control.lock().await;

        // Non-MCP spec does not wait on capture_control.
        let non_mcp_result = tokio::time::timeout(
            Duration::from_millis(200),
            token_write(
                mock_spec(false),
                ctx.clone(),
                TokenInput {
                    token: "non-mcp-token".into(),
                },
            ),
        )
        .await
        .expect("non-MCP token_write must not block on capture_control")
        .unwrap();
        assert!(non_mcp_result.0.configured);

        // MCP spec must wait on capture_control until released.
        let mcp_ctx = ctx.clone();
        let mcp_task = tokio::spawn(async move {
            token_write(
                mock_spec(true),
                mcp_ctx,
                TokenInput {
                    token: "mcp-token".into(),
                },
            )
            .await
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(
            !mcp_task.is_finished(),
            "MCP token_write must wait for capture_control"
        );

        drop(capture_guard);
        let mcp_result = tokio::time::timeout(Duration::from_secs(2), mcp_task)
            .await
            .expect("MCP token_write should finish once capture_control is released")
            .unwrap()
            .unwrap();
        assert!(mcp_result.0.configured);
        assert_eq!(
            mock_store()
                .lock()
                .expect("mock store lock")
                .stored
                .as_deref(),
            Some("mcp-token")
        );

        handle.shutdown().await.unwrap();
    }
}
