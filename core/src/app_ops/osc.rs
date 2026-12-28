use crate::runtime::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct UnitextError {
    pub(crate) code: &'static str,
    pub(crate) detail: &'static str,
}

impl UnitextError {
    pub(crate) fn from_code(code: &'static str) -> Self {
        let detail = match code {
            "unitext.disabled" => "UniText prop output is disabled",
            "unitext.not_detected" => "UniText avatar parameters have not been detected yet",
            _ => "UniText command queue is full",
        };
        Self { code, detail }
    }
}

pub(crate) fn clear_unitext(state: &AppState) -> Result<(), UnitextError> {
    state
        .integrations
        .unitext
        .clear()
        .map_err(UnitextError::from_code)
}
