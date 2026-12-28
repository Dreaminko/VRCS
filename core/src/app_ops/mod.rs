//! Transport-neutral application operations shared by HTTP and MCP adapters.

pub(crate) mod capture;
pub(crate) mod chatbox;
pub(crate) mod conversations;
pub(crate) mod health;
pub(crate) mod language_session;
pub(crate) mod osc;
pub(crate) mod search;
pub(crate) mod settings;
pub(crate) mod translation;

use serde_json::{Value, json};

use crate::error::AppError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AppOpErrorKind {
    UnprocessableEntity,
    Conflict,
    ServiceUnavailable,
    GatewayTimeout,
    Internal,
}

#[derive(Debug, Clone)]
pub(crate) struct AppOpError {
    pub(crate) kind: AppOpErrorKind,
    pub(crate) code: String,
    pub(crate) params: Value,
    pub(crate) detail: String,
}

pub(crate) type AppOpResult<T> = Result<T, AppOpError>;

impl AppOpError {
    pub(crate) fn new(
        kind: AppOpErrorKind,
        code: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self::with_params(kind, code, json!({}), detail)
    }

    pub(crate) fn unprocessable(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::new(AppOpErrorKind::UnprocessableEntity, code, detail)
    }

    pub(crate) fn conflict(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::new(AppOpErrorKind::Conflict, code, detail)
    }

    pub(crate) fn unavailable(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::new(AppOpErrorKind::ServiceUnavailable, code, detail)
    }

    pub(crate) fn internal(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::new(AppOpErrorKind::Internal, code, detail)
    }

    pub(crate) fn with_params(
        kind: AppOpErrorKind,
        code: impl Into<String>,
        params: Value,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            code: code.into(),
            params,
            detail: detail.into(),
        }
    }

    pub(crate) fn from_domain(error: AppError, code: &'static str) -> Self {
        let (kind, detail) = match &error {
            AppError::Validation(_) => (AppOpErrorKind::UnprocessableEntity, error.to_string()),
            AppError::Conflict(_) => (AppOpErrorKind::Conflict, error.to_string()),
            AppError::Unavailable(_) => (AppOpErrorKind::ServiceUnavailable, error.to_string()),
            AppError::Storage(_) => {
                tracing::error!(code, %error, "Internal storage domain error");
                (
                    AppOpErrorKind::Internal,
                    "A storage error occurred".to_owned(),
                )
            }
            AppError::Internal(_) => {
                tracing::error!(code, %error, "Internal domain error");
                (
                    AppOpErrorKind::Internal,
                    "An internal error occurred".to_owned(),
                )
            }
        };
        Self::new(kind, code, detail)
    }
}
