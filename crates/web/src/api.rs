use std::fmt;
use std::time::Duration;

use bia_core::auth::Me;
use bia_core::sync::paths;
use gloo_net::http::{Request, RequestBuilder};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use web_sys::{AbortController, AbortSignal, File};

use crate::storage::{self, StorageFull, keys};

// A phone that drops the club Wi-Fi for mobile data leaves requests to the LAN IP hanging
// instead of failing, so every request is aborted after this long and reported as offline.
pub const REQUEST_TIMEOUT_MS: u32 = 5_000;
const USER_PROMPT_TIMEOUT_MS: u32 = 120_000;
const FILE_UPLOAD_TIMEOUT_MS: u32 = 60_000;
const DATA_TRANSFER_TIMEOUT_MS: u32 = 300_000;
const PROGRAM_DOWNLOAD_TIMEOUT_MS: u32 = 600_000;
const STATUS_UNAUTHORIZED: u16 = 401;

pub mod client_codes {
    pub const INVALID_REQUEST: &str = "invalid_request";
    pub const INVALID_RESPONSE: &str = "invalid_response";
    pub const UNEXPECTED_STATUS: &str = "unexpected_status";
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApiError {
    Network,
    Http {
        status: u16,
        code: String,
        message: String,
    },
}

impl fmt::Display for ApiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ApiError::Network => formatter.write_str("Không kết nối được máy chủ"),
            ApiError::Http { message, .. } => formatter.write_str(message),
        }
    }
}

impl std::error::Error for ApiError {}

impl ApiError {
    pub fn is_unauthorized(&self) -> bool {
        matches!(self, ApiError::Http { status, .. } if *status == STATUS_UNAUTHORIZED)
    }
}

#[derive(Deserialize)]
struct ErrorBody {
    code: String,
    message: String,
}

fn parse_http_error(status: u16, body: &str) -> ApiError {
    match serde_json::from_str::<ErrorBody>(body) {
        Ok(error) => ApiError::Http {
            status,
            code: error.code,
            message: error.message,
        },
        Err(_) => ApiError::Http {
            status,
            code: client_codes::UNEXPECTED_STATUS.to_owned(),
            message: format!("Máy chủ trả lỗi {status}"),
        },
    }
}

fn parse_success_body<T: DeserializeOwned>(status: u16, body: &str) -> Result<T, ApiError> {
    let json = if body.is_empty() { "null" } else { body };
    serde_json::from_str(json).map_err(|error| {
        leptos::logging::warn!("Unreadable response body (status {status}): {error}");
        ApiError::Http {
            status,
            code: client_codes::INVALID_RESPONSE.to_owned(),
            message: "Phản hồi của máy chủ không đọc được".to_owned(),
        }
    })
}

#[derive(Clone, Copy)]
pub struct ApiClient {
    token: Signal<Option<String>>,
}

impl ApiClient {
    pub fn new(token: Signal<Option<String>>) -> ApiClient {
        ApiClient { token }
    }

    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        self.get_with_timeout(path, REQUEST_TIMEOUT_MS).await
    }

    pub async fn get_with_timeout<T: DeserializeOwned>(
        &self,
        path: &str,
        timeout_ms: u32,
    ) -> Result<T, ApiError> {
        self.send_json(Request::get(path), None, timeout_ms).await
    }

    pub async fn get_bytes(&self, path: &str) -> Result<Vec<u8>, ApiError> {
        self.get_bytes_with_timeout(path, REQUEST_TIMEOUT_MS).await
    }

    pub async fn get_data_file(&self, path: &str) -> Result<Vec<u8>, ApiError> {
        self.get_bytes_with_timeout(path, DATA_TRANSFER_TIMEOUT_MS)
            .await
    }

    async fn get_bytes_with_timeout(
        &self,
        path: &str,
        timeout_ms: u32,
    ) -> Result<Vec<u8>, ApiError> {
        let response = self
            .send_with_timeout(Request::get(path), None, timeout_ms)
            .await?;
        if !response.is_ok {
            return Err(parse_http_error(response.status, &response.text()));
        }
        Ok(response.body)
    }

    pub async fn post<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, ApiError> {
        let json = serialize_body(body)?;
        self.send_json(Request::post(path), Some(json), REQUEST_TIMEOUT_MS)
            .await
    }

    pub async fn post_awaiting_prompt<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, ApiError> {
        let json = serialize_body(body)?;
        self.send_json(Request::post(path), Some(json), USER_PROMPT_TIMEOUT_MS)
            .await
    }

    pub async fn post_awaiting_download<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, ApiError> {
        let json = serialize_body(body)?;
        self.send_json(Request::post(path), Some(json), PROGRAM_DOWNLOAD_TIMEOUT_MS)
            .await
    }

    pub async fn put<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, ApiError> {
        let json = serialize_body(body)?;
        self.send_json(Request::put(path), Some(json), REQUEST_TIMEOUT_MS)
            .await
    }

    pub async fn put_awaiting_copy<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, ApiError> {
        let json = serialize_body(body)?;
        self.send_json(Request::put(path), Some(json), DATA_TRANSFER_TIMEOUT_MS)
            .await
    }

    pub async fn put_file<T: DeserializeOwned>(
        &self,
        path: &str,
        file: File,
    ) -> Result<T, ApiError> {
        self.send_body(
            Request::put(path),
            Some(RequestBody::File(file)),
            FILE_UPLOAD_TIMEOUT_MS,
        )
        .await
    }

    pub async fn put_data_file<T: DeserializeOwned>(
        &self,
        path: &str,
        file: File,
    ) -> Result<T, ApiError> {
        self.send_body(
            Request::put(path),
            Some(RequestBody::File(file)),
            DATA_TRANSFER_TIMEOUT_MS,
        )
        .await
    }

    pub async fn delete<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        self.send_json(Request::delete(path), None, REQUEST_TIMEOUT_MS)
            .await
    }

    async fn send_json<T: DeserializeOwned>(
        &self,
        builder: RequestBuilder,
        json_body: Option<String>,
        timeout_ms: u32,
    ) -> Result<T, ApiError> {
        self.send_body(builder, json_body.map(RequestBody::Json), timeout_ms)
            .await
    }

    async fn send_body<T: DeserializeOwned>(
        &self,
        builder: RequestBuilder,
        body: Option<RequestBody>,
        timeout_ms: u32,
    ) -> Result<T, ApiError> {
        let response = self.send_with_timeout(builder, body, timeout_ms).await?;
        let body = response.text();
        if !response.is_ok {
            return Err(parse_http_error(response.status, &body));
        }
        parse_success_body(response.status, &body)
    }

    async fn send_with_timeout(
        &self,
        builder: RequestBuilder,
        body: Option<RequestBody>,
        timeout_ms: u32,
    ) -> Result<RawResponse, ApiError> {
        send_with_token(self.token.get_untracked(), builder, body, timeout_ms).await
    }
}

async fn send_with_token(
    token: Option<String>,
    builder: RequestBuilder,
    body: Option<RequestBody>,
    timeout_ms: u32,
) -> Result<RawResponse, ApiError> {
    let controller = AbortController::new().map_err(|_| ApiError::Network)?;
    let abort_handle = {
        let controller = controller.clone();
        set_timeout_with_handle(
            move || controller.abort(),
            Duration::from_millis(u64::from(timeout_ms)),
        )
    };
    let result = send(token, builder, body, &controller.signal()).await;
    if let Ok(handle) = abort_handle {
        handle.clear();
    }
    result
}

fn build_bearer_header(token: &str) -> String {
    format!("Bearer {token}")
}

async fn send(
    token: Option<String>,
    builder: RequestBuilder,
    body: Option<RequestBody>,
    abort_signal: &AbortSignal,
) -> Result<RawResponse, ApiError> {
    let builder = builder.abort_signal(Some(abort_signal));
    let builder = match token {
        Some(token) => builder.header("Authorization", &build_bearer_header(&token)),
        None => builder,
    };
    let request = match body {
        Some(RequestBody::File(file)) => builder.body(file),
        Some(RequestBody::Json(json)) => builder
            .header("Content-Type", "application/json")
            .body(json),
        None => builder.build(),
    }
    .map_err(|_| ApiError::Network)?;
    let response = request.send().await.map_err(|_| ApiError::Network)?;
    let body = response.binary().await.map_err(|_| ApiError::Network)?;
    Ok(RawResponse {
        status: response.status(),
        is_ok: response.ok(),
        body,
    })
}

async fn end_session(token: String) -> Result<(), ApiError> {
    let json = serialize_body(&())?;
    let response = send_with_token(
        Some(token),
        Request::post(paths::AUTH_LOGOUT),
        Some(RequestBody::Json(json)),
        REQUEST_TIMEOUT_MS,
    )
    .await?;
    if response.is_ok {
        Ok(())
    } else {
        Err(parse_http_error(response.status, &response.text()))
    }
}

enum RequestBody {
    Json(String),
    File(File),
}

struct RawResponse {
    status: u16,
    is_ok: bool,
    body: Vec<u8>,
}

impl RawResponse {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

fn serialize_body<B: Serialize>(body: &B) -> Result<String, ApiError> {
    serde_json::to_string(body).map_err(|error| {
        leptos::logging::error!("Cannot serialize request body: {error}");
        ApiError::Http {
            status: 0,
            code: client_codes::INVALID_REQUEST.to_owned(),
            message: "Dữ liệu gửi đi không hợp lệ".to_owned(),
        }
    })
}

#[derive(Serialize, Deserialize)]
struct StoredAuth {
    token: String,
    me: Me,
}

#[derive(Clone, Copy)]
pub struct AuthCtx {
    pub token: RwSignal<Option<String>>,
    pub me: RwSignal<Option<Me>>,
}

impl AuthCtx {
    pub fn can(&self, code: &str) -> bool {
        self.me
            .with(|me| me.as_ref().is_some_and(|me| me.perms.has(code)))
    }

    pub fn set_session(&self, token: String, me: Me) -> Result<(), StorageFull> {
        let saved = storage::save(
            keys::AUTH,
            &StoredAuth {
                token: token.clone(),
                me: me.clone(),
            },
        );
        self.token.set(Some(token));
        self.me.set(Some(me));
        saved
    }

    pub fn clear(&self) {
        storage::remove(keys::AUTH);
        self.token.set(None);
        self.me.set(None);
    }

    pub fn sign_out(&self) {
        let Some(token) = self.token.get_untracked() else {
            return;
        };
        self.clear();
        spawn_local(async move {
            if let Err(error) = end_session(token).await {
                leptos::logging::warn!("Cannot end the session on the server: {error}");
            }
        });
    }
}

pub fn provide_auth() {
    let (token, me) = match storage::load::<StoredAuth>(keys::AUTH) {
        Some(stored) => (Some(stored.token), Some(stored.me)),
        None => (None, None),
    };
    provide_context(AuthCtx {
        token: RwSignal::new(token),
        me: RwSignal::new(me),
    });
}

pub fn use_auth() -> AuthCtx {
    expect_context::<AuthCtx>()
}

pub fn use_api() -> ApiClient {
    ApiClient::new(use_auth().token.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn http_error(status: u16) -> ApiError {
        parse_http_error(status, r#"{"code":"unauthorized","message":"Hết phiên"}"#)
    }

    #[test]
    fn a_response_body_reads_back_as_the_text_it_was_sent_as() {
        let response = RawResponse {
            status: 400,
            is_ok: false,
            body: r#"{"code":"x","message":"Kỳ thuế không hợp lệ"}"#.as_bytes().to_vec(),
        };
        assert_eq!(
            parse_http_error(response.status, &response.text()),
            ApiError::Http {
                status: 400,
                code: String::from("x"),
                message: String::from("Kỳ thuế không hợp lệ"),
            }
        );
    }

    #[test]
    fn the_bearer_header_carries_the_token_it_is_given() {
        assert_eq!(build_bearer_header("abc.def"), "Bearer abc.def");
    }

    #[test]
    fn an_answer_with_status_401_is_unauthorized() {
        assert!(http_error(401).is_unauthorized());
    }

    #[test]
    fn other_statuses_and_a_lost_connection_are_not_unauthorized() {
        assert_eq!(
            [http_error(403), http_error(429), ApiError::Network]
                .map(|error| error.is_unauthorized()),
            [false, false, false]
        );
    }
}
