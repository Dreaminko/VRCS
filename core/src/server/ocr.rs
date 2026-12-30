use std::convert::Infallible;
use std::io::Cursor;
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::sse::{Event, Sse};
use base64::Engine;
use futures_util::Stream;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::sse::{sse_error_event, sse_event, sse_response};
use super::{ApiResult, AppState, api_error};

pub(super) const MAX_IMAGE_BODY_BYTES: usize = 16 * 1024 * 1024;

pub(super) async fn runtime_status(
    State(state): State<Arc<AppState>>,
) -> Json<crate::ocr::OcrExecutionStatus> {
    Json(state.config.local_ocr.execution_status())
}

pub(super) async fn model_status(
    State(state): State<Arc<AppState>>,
) -> ApiResult<Json<crate::ocr::ModelStatus>> {
    state
        .config
        .local_ocr
        .model_status()
        .await
        .map(Json)
        .map_err(|error| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "ocr.model_status_failed",
                error,
            )
        })
}

fn ocr_model_error(code: &'static str, error: String) -> (StatusCode, Json<Value>) {
    let status = if error.contains("being downloaded or verified") {
        StatusCode::CONFLICT
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    api_error(status, code, error)
}

pub(super) async fn model_download(
    State(state): State<Arc<AppState>>,
) -> ApiResult<(StatusCode, Json<crate::ocr::ModelStatus>)> {
    state
        .config
        .local_ocr
        .download_models()
        .map(|status| (StatusCode::ACCEPTED, Json(status)))
        .map_err(|error| ocr_model_error("ocr.model_download_failed", error))
}

pub(super) async fn model_delete(
    State(state): State<Arc<AppState>>,
) -> ApiResult<Json<crate::ocr::ModelStatus>> {
    state
        .config
        .local_ocr
        .delete_models()
        .await
        .map(Json)
        .map_err(|error| ocr_model_error("ocr.model_delete_failed", error))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OcrRecognizeInput {
    image_base64: String,
}

fn decode_png_rgba(bytes: &[u8]) -> Result<crate::ocr::OcrImage, String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|error| format!("Invalid PNG image: {error}"))?;
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or(0)];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|error| format!("Failed to decode PNG frame: {error}"))?;
    let raw = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => raw.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for &[r, g, b] in raw.as_chunks::<3>().0 {
                out.extend_from_slice(&[r, g, b, 255]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for &g in raw {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for &[g, a] in raw.as_chunks::<2>().0 {
                out.extend_from_slice(&[g, g, g, a]);
            }
            out
        }
        png::ColorType::Indexed => {
            return Err("Unsupported indexed PNG color format after expansion".into());
        }
    };
    Ok(crate::ocr::OcrImage {
        data: crate::ocr::OcrImageData::Rgba(rgba),
        width: info.width,
        height: info.height,
    })
}

pub(super) async fn recognize(
    State(state): State<Arc<AppState>>,
    Json(input): Json<OcrRecognizeInput>,
) -> ApiResult<Json<Value>> {
    let bytes = crate::base64_standard()
        .decode(input.image_base64.trim())
        .map_err(|error| {
            api_error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "ocr.invalid_image",
                format!("Invalid base64 image payload: {error}"),
            )
        })?;
    let image = tokio::task::spawn_blocking(move || decode_png_rgba(&bytes))
        .await
        .map_err(|error| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "ocr.decode_failed",
                error.to_string(),
            )
        })?
        .map_err(|error| api_error(StatusCode::UNPROCESSABLE_ENTITY, "ocr.invalid_image", error))?;

    let service = crate::ocr::VrOcrService::with_llm_client(
        Arc::clone(&state.config.config),
        Arc::clone(&state.content.translation_service),
        Arc::clone(&state.config.local_ocr),
        state.content.llm.clone(),
    )
    .with_config_changed(state.config.subscribe_committed());
    let scan_config = service
        .configuration()
        .map_err(|error| api_error(StatusCode::CONFLICT, "ocr.unavailable", error))?;
    let timeout = Duration::from_secs(u64::from(scan_config.ocr().timeout_seconds).clamp(5, 180));
    let deadline = tokio::time::Instant::now() + timeout;
    let result = service
        .process_scan([image], &scan_config, 1, deadline, |_| {}, |_| {})
        .await
        .map_err(|error| api_error(StatusCode::UNPROCESSABLE_ENTITY, "ocr.scan_failed", error))?;
    Ok(Json(json!({
        "summary": result.summary,
        "blocks": result.blocks[0],
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct VisionAskInput {
    image_base64: String,
    question: String,
}

pub(super) async fn vision_ask_stream(
    State(state): State<Arc<AppState>>,
    Json(input): Json<VisionAskInput>,
) -> ApiResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    let bytes = crate::base64_standard()
        .decode(input.image_base64.trim())
        .map_err(|error| {
            api_error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "vision.invalid_image",
                format!("Invalid base64 image payload: {error}"),
            )
        })?;
    let service = crate::vision::VisionService::new(
        crate::vision::VisionDeps {
            config: Arc::clone(&state.config.config),
            question_microphone: Arc::clone(&state.config.question_microphone),
            qwen_runtime: Arc::clone(&state.capture.qwen_runtime),
            model_manager: Arc::clone(&state.capture.model_manager),
            shutdown: state.integrations.shutdown.clone(),
        },
        state.content.llm.clone(),
    );
    let question = input.question;
    let (tx, rx) = mpsc::channel(32);
    let partial_tx = tx.clone();
    let handle = tokio::spawn(async move {
        let on_progress = move |partial: &str| {
            let _ = partial_tx.try_send(sse_event("partial", &json!({ "answer": partial })));
        };
        let final_event = match service
            .answer_text_with_progress(
                crate::vision::VisionMode::Desktop,
                question,
                bytes,
                Some(&on_progress as &crate::llm::LlmProgress),
            )
            .await
        {
            Ok(ans) => sse_event(
                "done",
                &json!({ "question": ans.question, "answer": ans.answer }),
            ),
            Err(error) => sse_error_event("vision.failed", &error, json!({})),
        };
        let _ = tx.send(final_event).await;
    });
    Ok(sse_response(rx, handle))
}
