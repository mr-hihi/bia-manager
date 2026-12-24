use std::fmt::Display;

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

pub mod codes {
    pub const FORBIDDEN: &str = "forbidden";
    pub const NOT_FOUND: &str = "not_found";
    pub const TOO_MANY_REQUESTS: &str = "too_many_requests";
    pub const INTERNAL: &str = "internal";
    pub const UNKNOWN_HOST: &str = "unknown_host";
    pub const UNAUTHORIZED: &str = "unauthorized";
    pub const INVALID_OP: &str = "invalid_op";
    pub const BATCH_TOO_LARGE: &str = "batch_too_large";
    pub const INVALID_INPUT: &str = "invalid_input";
    pub const ALREADY_SET_UP: &str = "already_set_up";
    pub const INVALID_LOGIN: &str = "invalid_login";
    pub const ACCOUNT_LOCKED: &str = "account_locked";
    pub const PRINT_TEMP_DISABLED: &str = "print_temp_disabled";
    pub const ACCOUNT_TAKEN: &str = "account_taken";
    pub const LAST_DIRECTOR: &str = "last_director";
    pub const CARD_CODE_TAKEN: &str = "card_code_taken";
    pub const BANK_LIMIT_TAKEN: &str = "bank_limit_taken";
    pub const IN_USE: &str = "in_use";
    pub const BILL_CANCELLED: &str = "bill_cancelled";
    pub const BILL_CHANGE_REFUSED: &str = "bill_change_refused";
    pub const STOCKTAKE_CLOSED: &str = "stocktake_closed";
    pub const DRAWER_HOLDER: &str = "drawer_holder";
    pub const NOT_WORKING: &str = "not_working";
    pub const STILL_WORKING: &str = "still_working";
    pub const MONTH_CLOSED: &str = "month_closed";
    pub const MONTH_NOT_CLOSED: &str = "month_not_closed";
    pub const UNRESOLVED_ATTENDANCE: &str = "unresolved_attendance";
    pub const UPDATE_RUNNING: &str = "update_running";
    pub const UPDATE_FAILED: &str = "update_failed";
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{status} {code}: {message}")]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
}

pub type ApiResult<T> = Result<T, ApiError>;

#[derive(Serialize)]
struct ErrorBody<'a> {
    code: &'a str,
    message: &'a str,
}

impl ApiError {
    pub fn bad_request(code: &'static str, message: impl Into<String>) -> ApiError {
        ApiError::new(StatusCode::BAD_REQUEST, code, message)
    }

    pub fn invalid_input(message: impl Into<String>) -> ApiError {
        ApiError::bad_request(codes::INVALID_INPUT, message)
    }

    pub fn unauthorized(code: &'static str, message: impl Into<String>) -> ApiError {
        ApiError::new(StatusCode::UNAUTHORIZED, code, message)
    }

    pub fn forbidden(perm_code: &str) -> ApiError {
        ApiError::new(
            StatusCode::FORBIDDEN,
            codes::FORBIDDEN,
            format!("Bạn không có quyền thực hiện thao tác này ({perm_code})"),
        )
    }

    pub fn forbidden_because(reason: impl Into<String>) -> ApiError {
        ApiError::new(StatusCode::FORBIDDEN, codes::FORBIDDEN, reason)
    }

    pub fn not_found(message: impl Into<String>) -> ApiError {
        ApiError::new(StatusCode::NOT_FOUND, codes::NOT_FOUND, message)
    }

    pub fn conflict(code: &'static str, message: impl Into<String>) -> ApiError {
        ApiError::new(StatusCode::CONFLICT, code, message)
    }

    pub fn too_many(message: impl Into<String>) -> ApiError {
        ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            codes::TOO_MANY_REQUESTS,
            message,
        )
    }

    pub fn internal(error: impl Display) -> ApiError {
        tracing::error!("Internal server error: {error}");
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            codes::INTERNAL,
            "Máy chủ gặp lỗi, vui lòng thử lại",
        )
    }

    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> ApiError {
        ApiError {
            status,
            code,
            message: message.into(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = ErrorBody {
            code: self.code,
            message: &self.message,
        };
        (self.status, Json(body)).into_response()
    }
}

impl From<rusqlite::Error> for ApiError {
    fn from(error: rusqlite::Error) -> ApiError {
        ApiError::internal(error)
    }
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use axum::http::header::CONTENT_TYPE;
    use serde_json::{Value, json};

    use super::*;

    async fn response_parts(error: ApiError) -> (StatusCode, String, Value) {
        let response = error.into_response();
        let status = response.status();
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (
            status,
            content_type,
            serde_json::from_slice(&bytes).unwrap(),
        )
    }

    fn sqlite_error() -> ApiError {
        ApiError::from(rusqlite::Error::QueryReturnedNoRows)
    }

    #[tokio::test]
    async fn an_api_error_responds_with_its_status_and_a_code_message_json_body() {
        assert_eq!(
            response_parts(ApiError::conflict("table_busy", "Bàn đang mở")).await,
            (
                StatusCode::CONFLICT,
                String::from("application/json"),
                json!({ "code": "table_busy", "message": "Bàn đang mở" })
            )
        );
    }

    #[test]
    fn each_constructor_sets_its_status_and_code() {
        assert_eq!(
            [
                ApiError::bad_request("bad_input", "x"),
                ApiError::invalid_input("x"),
                ApiError::unauthorized("no_token", "x"),
                ApiError::forbidden("BANHANG.MOBAN"),
                ApiError::not_found("x"),
                ApiError::too_many("x"),
                ApiError::internal("disk full"),
            ]
            .map(|error| (error.status, error.code)),
            [
                (StatusCode::BAD_REQUEST, "bad_input"),
                (StatusCode::BAD_REQUEST, codes::INVALID_INPUT),
                (StatusCode::UNAUTHORIZED, "no_token"),
                (StatusCode::FORBIDDEN, codes::FORBIDDEN),
                (StatusCode::NOT_FOUND, codes::NOT_FOUND),
                (StatusCode::TOO_MANY_REQUESTS, codes::TOO_MANY_REQUESTS),
                (StatusCode::INTERNAL_SERVER_ERROR, codes::INTERNAL),
            ]
        );
    }

    #[test]
    fn forbidden_names_the_missing_permission() {
        assert_eq!(
            ApiError::forbidden("BANHANG.MOBAN").message,
            "Bạn không có quyền thực hiện thao tác này (BANHANG.MOBAN)"
        );
    }

    #[test]
    fn forbidden_because_keeps_the_reason_as_the_message() {
        let error = ApiError::forbidden_because("Chỉ giám đốc mới được làm việc này");
        assert_eq!(
            (error.status, error.code, error.message.as_str()),
            (
                StatusCode::FORBIDDEN,
                codes::FORBIDDEN,
                "Chỉ giám đốc mới được làm việc này"
            )
        );
    }

    #[test]
    fn internal_hides_the_cause_from_the_client() {
        assert_eq!(
            ApiError::internal("disk I/O error at /secret/path").message,
            "Máy chủ gặp lỗi, vui lòng thử lại"
        );
    }

    #[test]
    fn a_sqlite_error_becomes_an_internal_error() {
        assert_eq!(
            (sqlite_error().status, sqlite_error().code),
            (StatusCode::INTERNAL_SERVER_ERROR, codes::INTERNAL)
        );
    }
}
