use std::borrow::Cow;

use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderValue, Uri};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;

use crate::error::ApiError;

const INDEX_HTML: &str = "index.html";
const SERVICE_WORKER: &str = "sw.js";
const API_PATH: &str = "/api";
const SERVICE_WORKER_ALLOWED: &str = "service-worker-allowed";

#[derive(RustEmbed)]
#[folder = "../web/dist/"]
struct WebAssets;

pub async fn serve_asset(uri: Uri) -> Response {
    let path = uri.path();
    if is_api_path(path) {
        return ApiError::not_found(format!("Không tìm thấy {path}")).into_response();
    }
    let asset_path = path.trim_start_matches('/');
    if !asset_path.is_empty()
        && let Some(file) = WebAssets::get(asset_path)
    {
        return file_response(asset_path, file.data);
    }
    match WebAssets::get(INDEX_HTML) {
        Some(file) => file_response(INDEX_HTML, file.data),
        None => ApiError::not_found("Bản build chưa có giao diện web").into_response(),
    }
}

fn is_api_path(path: &str) -> bool {
    path.strip_prefix(API_PATH)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn file_response(asset_path: &str, data: Cow<'static, [u8]>) -> Response {
    let mime = mime_guess::from_path(asset_path).first_or_octet_stream();
    let mut response = data.into_response();
    let headers = response.headers_mut();
    if let Ok(content_type) = HeaderValue::from_str(mime.as_ref()) {
        headers.insert(CONTENT_TYPE, content_type);
    }
    if asset_path == INDEX_HTML || asset_path == SERVICE_WORKER {
        headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    }
    if asset_path == SERVICE_WORKER {
        headers.insert(SERVICE_WORKER_ALLOWED, HeaderValue::from_static("/"));
    }
    response
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use axum::http::StatusCode;
    use serde_json::{Value, json};

    use super::*;

    struct Served {
        status: StatusCode,
        content_type: Option<String>,
        cache_control: Option<String>,
        worker_scope: Option<String>,
        body: Vec<u8>,
    }

    async fn serve(path: &str) -> Served {
        let response = serve_asset(path.parse().unwrap()).await;
        let header_text = |name| {
            response
                .headers()
                .get(name)
                .and_then(|value: &HeaderValue| value.to_str().ok())
                .map(str::to_owned)
        };
        let status = response.status();
        let content_type = header_text(CONTENT_TYPE);
        let cache_control = header_text(CACHE_CONTROL);
        let worker_scope = response
            .headers()
            .get(SERVICE_WORKER_ALLOWED)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec();
        Served {
            status,
            content_type,
            cache_control,
            worker_scope,
            body,
        }
    }

    fn index_html() -> Vec<u8> {
        WebAssets::get(INDEX_HTML).unwrap().data.into_owned()
    }

    fn wasm_asset_path() -> String {
        format!(
            "/{}",
            WebAssets::iter()
                .find(|name| name.ends_with(".wasm"))
                .unwrap()
        )
    }

    fn json_of(body: &[u8]) -> Value {
        serde_json::from_slice(body).unwrap()
    }

    #[tokio::test]
    async fn the_root_serves_index_html_uncached() {
        let served = serve("/").await;
        assert_eq!(
            (
                served.status,
                served.content_type.as_deref(),
                served.cache_control.as_deref()
            ),
            (StatusCode::OK, Some("text/html"), Some("no-cache"))
        );
        assert_eq!(served.body, index_html());
    }

    #[tokio::test]
    async fn an_unknown_app_route_falls_back_to_index_html() {
        let served = serve("/sales/table-12").await;
        assert_eq!(
            (served.status, served.cache_control.as_deref()),
            (StatusCode::OK, Some("no-cache"))
        );
        assert_eq!(served.body, index_html());
    }

    #[tokio::test]
    async fn an_embedded_file_is_served_with_its_mime_type_and_no_cache_header() {
        let served = serve(&wasm_asset_path()).await;
        assert_eq!(
            (
                served.status,
                served.content_type.as_deref(),
                served.cache_control
            ),
            (StatusCode::OK, Some("application/wasm"), None)
        );
    }

    #[tokio::test]
    async fn the_service_worker_is_served_uncached_for_the_whole_site() {
        let served = serve("/sw.js").await;
        assert_eq!(
            (
                served.status,
                served.content_type.as_deref(),
                served.cache_control.as_deref(),
                served.worker_scope.as_deref()
            ),
            (
                StatusCode::OK,
                Some("text/javascript"),
                Some("no-cache"),
                Some("/")
            )
        );
        assert!(String::from_utf8_lossy(&served.body).contains("bm-shell-v1"));
    }

    #[tokio::test]
    async fn index_html_registers_the_service_worker() {
        assert!(String::from_utf8_lossy(&index_html()).contains("register(\"/sw.js\")"));
    }

    #[tokio::test]
    async fn an_unknown_api_path_is_a_json_404() {
        let served = serve("/api/x").await;
        assert_eq!(served.status, StatusCode::NOT_FOUND);
        assert_eq!(
            json_of(&served.body),
            json!({ "code": "not_found", "message": "Không tìm thấy /api/x" })
        );
    }

    #[test]
    fn api_paths_are_the_api_prefix_and_below_only() {
        assert_eq!(
            ["/api", "/api/", "/api/health", "/apiary", "/sales/api"].map(is_api_path),
            [true, true, true, false, false]
        );
    }
}
