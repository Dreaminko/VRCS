use axum::extract::Path;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

const INDEX_HTML: &str = include_str!(concat!(env!("OUT_DIR"), "/lan_display_web/index.html"));
const APP_CSS: &str = include_str!(concat!(env!("OUT_DIR"), "/lan_display_web/app.css"));
const APP_JS: &str = include_str!(concat!(env!("OUT_DIR"), "/lan_display_web/app.js"));
const MANIFEST_JSON: &str = include_str!(concat!(
    env!("OUT_DIR"),
    "/lan_display_web/manifest.webmanifest"
));
const ICON_SVG: &str = include_str!(concat!(env!("OUT_DIR"), "/lan_display_web/icon.svg"));

const CSP_HEADER: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self' ws:; img-src 'self' data:; media-src 'self' data:; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

pub(super) async fn index_html() -> Response {
    let mut response = (StatusCode::OK, INDEX_HTML).into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP_HEADER),
    );
    response
}

pub(super) async fn static_asset(Path(file): Path<String>) -> Response {
    let (body, content_type) = match file.as_str() {
        "app.css" => (APP_CSS, "text/css; charset=utf-8"),
        "app.js" => (APP_JS, "application/javascript; charset=utf-8"),
        "manifest.webmanifest" => (MANIFEST_JSON, "application/manifest+json; charset=utf-8"),
        "icon.svg" => (ICON_SVG, "image/svg+xml"),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    let mut response = (StatusCode::OK, body).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}
