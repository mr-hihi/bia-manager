use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use argon2::Argon2;
use argon2::password_hash::{self, PasswordHasher, PasswordVerifier};
use axum::extract::{FromRequestParts, Query};
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use bia_core::ids::{Id, UtcMs};
use bia_core::perm::PermSet;
use serde::Deserialize;

use crate::app::AppState;
use crate::error::{ApiError, ApiResult, codes};
use crate::store::staff;

const BEARER_PREFIX: &str = "Bearer ";
const LOGIN_FAILURE_LIMIT: usize = 5;
const LOGIN_FAILURE_WINDOW_MS: i64 = 60_000;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LoginKey {
    account: String,
    ip: IpAddr,
}

impl LoginKey {
    pub fn new(account: &str, ip: IpAddr) -> LoginKey {
        LoginKey {
            account: account.to_lowercase(),
            ip,
        }
    }
}

#[derive(Clone, Default)]
pub struct LoginLimiter {
    failures_by_key: Arc<Mutex<HashMap<LoginKey, Vec<UtcMs>>>>,
}

impl LoginLimiter {
    pub fn is_blocked(&self, key: &LoginKey, now: UtcMs) -> bool {
        self.lock_failures().get(key).is_some_and(|failed_at| {
            failed_at
                .iter()
                .filter(|at| is_within_window(**at, now))
                .count()
                >= LOGIN_FAILURE_LIMIT
        })
    }

    pub fn record_failure(&self, key: LoginKey, now: UtcMs) {
        let mut failures_by_key = self.lock_failures();
        failures_by_key.retain(|_, failed_at| {
            failed_at.retain(|at| is_within_window(*at, now));
            !failed_at.is_empty()
        });
        failures_by_key.entry(key).or_default().push(now);
    }

    pub fn clear(&self, key: &LoginKey) {
        self.lock_failures().remove(key);
    }

    fn lock_failures(&self) -> MutexGuard<'_, HashMap<LoginKey, Vec<UtcMs>>> {
        self.failures_by_key
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

fn is_within_window(at: UtcMs, now: UtcMs) -> bool {
    now.0.saturating_sub(at.0) < LOGIN_FAILURE_WINDOW_MS
}

pub async fn hash_password(password: String) -> ApiResult<String> {
    run_blocking(move || {
        Argon2::default()
            .hash_password(password.as_bytes())
            .map(|hash| hash.to_string())
            .map_err(ApiError::internal)
    })
    .await
}

pub async fn verify_password(password: String, password_hash: String) -> ApiResult<bool> {
    run_blocking(move || {
        match Argon2::default().verify_password(password.as_bytes(), password_hash.as_str()) {
            Ok(()) => Ok(true),
            Err(password_hash::Error::PasswordInvalid) => Ok(false),
            Err(error) => Err(ApiError::internal(error)),
        }
    })
    .await
}

async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(ApiError::internal)?
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentStaff {
    pub id: Id,
    pub name: String,
    pub perms: PermSet,
    pub token_hash: String,
}

impl CurrentStaff {
    pub fn require(&self, code: &str) -> ApiResult<()> {
        if self.perms.has(code) {
            Ok(())
        } else {
            Err(ApiError::forbidden(code))
        }
    }

    pub fn require_any(&self, codes: &[&str]) -> ApiResult<()> {
        if codes.iter().any(|code| self.perms.has(code)) {
            Ok(())
        } else {
            Err(ApiError::forbidden(&codes.join(" | ")))
        }
    }
}

#[derive(Deserialize)]
struct TokenQuery {
    token: Option<String>,
}

impl FromRequestParts<AppState> for CurrentStaff {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<CurrentStaff, ApiError> {
        let token = find_request_token(parts).ok_or_else(session_expired)?;
        let token_hash = staff::hash_token(&token);
        let clock = state.catalog.read().await.clock();
        let found = state
            .db
            .call(move |conn| staff::find_by_token(conn, &token, &clock))
            .await?;
        let (brief, perms) = found.ok_or_else(session_expired)?;
        Ok(CurrentStaff {
            id: brief.id,
            name: brief.name,
            perms,
            token_hash,
        })
    }
}

fn find_request_token(parts: &Parts) -> Option<String> {
    let bearer = parts
        .headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix(BEARER_PREFIX))
        .map(str::to_owned);
    bearer.or_else(|| {
        Query::<TokenQuery>::try_from_uri(&parts.uri)
            .ok()
            .and_then(|Query(query)| query.token)
    })
}

pub fn session_expired() -> ApiError {
    ApiError::unauthorized(
        codes::UNAUTHORIZED,
        "Phiên đăng nhập đã hết hạn, vui lòng đăng nhập lại",
    )
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::{Body, to_bytes};
    use axum::http::header::HOST;
    use axum::http::{Request, StatusCode};
    use axum::routing::get;
    use bia_core::perm;
    use bia_core::testkit::{ids, sample_catalog};
    use serde_json::Value;
    use tower::ServiceExt;

    use super::*;
    use crate::app::test_support::open_state_with_token;

    async fn staff_name(staff: CurrentStaff) -> String {
        staff.name
    }

    async fn send_who(request: impl FnOnce(&str) -> Request<Body>) -> (StatusCode, Value) {
        let (_dir, state, token) = open_state_with_token(ids::CASHIER).await;
        let app = Router::new()
            .route("/who", get(staff_name))
            .with_state(state);
        let response = app.oneshot(request(&token)).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let value = serde_json::from_slice(&body)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).into_owned()));
        (status, value)
    }

    fn request_to(uri: &str, authorization: Option<String>) -> Request<Body> {
        let builder = Request::builder().uri(uri).header(HOST, "localhost");
        let builder = match authorization {
            Some(value) => builder.header(AUTHORIZATION, value),
            None => builder,
        };
        builder.body(Body::empty()).unwrap()
    }

    fn cashier(perms: PermSet) -> CurrentStaff {
        CurrentStaff {
            id: Id::from(ids::CASHIER),
            name: String::from("Thu ngân 1"),
            perms,
            token_hash: String::new(),
        }
    }

    fn cashier_role_perms() -> PermSet {
        let catalog = sample_catalog();
        PermSet::from_role(&catalog.roles[1], &[], &[])
    }

    const PHONE_IP: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(192, 168, 1, 20));
    const OTHER_IP: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(192, 168, 1, 21));
    const START: UtcMs = UtcMs(1_000_000);

    fn limiter_after_failures(account: &str, count: i64, every_ms: i64) -> LoginLimiter {
        let limiter = LoginLimiter::default();
        for index in 0..count {
            limiter.record_failure(
                LoginKey::new(account, PHONE_IP),
                UtcMs(START.0 + index * every_ms),
            );
        }
        limiter
    }

    fn is_blocked_at(limiter: &LoginLimiter, account: &str, ip: IpAddr, now: UtcMs) -> bool {
        limiter.is_blocked(&LoginKey::new(account, ip), now)
    }

    fn is_blocked_after_clearing() -> bool {
        let limiter = limiter_after_failures("chuquan", 5, 1_000);
        limiter.clear(&LoginKey::new("chuquan", PHONE_IP));
        is_blocked_at(&limiter, "chuquan", PHONE_IP, UtcMs(START.0 + 5_000))
    }

    async fn verify_against_a_fresh_hash(password: &str, attempt: &str) -> ApiResult<bool> {
        let password_hash = hash_password(password.to_owned()).await?;
        verify_password(attempt.to_owned(), password_hash).await
    }

    async fn two_hashes_of(password: &str) -> (String, String) {
        (
            hash_password(password.to_owned()).await.unwrap(),
            hash_password(password.to_owned()).await.unwrap(),
        )
    }

    #[test]
    fn four_failures_within_a_minute_do_not_block() {
        let limiter = limiter_after_failures("chuquan", 4, 1_000);
        assert!(!is_blocked_at(
            &limiter,
            "chuquan",
            PHONE_IP,
            UtcMs(START.0 + 4_000)
        ));
    }

    #[test]
    fn five_failures_within_a_minute_block_the_same_account_and_ip() {
        let limiter = limiter_after_failures("chuquan", 5, 1_000);
        assert!(is_blocked_at(
            &limiter,
            "chuquan",
            PHONE_IP,
            UtcMs(START.0 + 5_000)
        ));
        assert!(is_blocked_at(
            &limiter,
            "ChuQuan",
            PHONE_IP,
            UtcMs(START.0 + 5_000)
        ));
    }

    #[test]
    fn the_block_is_per_account_and_ip() {
        let limiter = limiter_after_failures("chuquan", 5, 1_000);
        assert!(!is_blocked_at(
            &limiter,
            "chuquan",
            OTHER_IP,
            UtcMs(START.0 + 5_000)
        ));
        assert!(!is_blocked_at(
            &limiter,
            "thungan",
            PHONE_IP,
            UtcMs(START.0 + 5_000)
        ));
    }

    #[test]
    fn failures_older_than_a_minute_stop_counting() {
        let limiter = limiter_after_failures("chuquan", 5, 1_000);
        assert!(is_blocked_at(
            &limiter,
            "chuquan",
            PHONE_IP,
            UtcMs(START.0 + 59_999)
        ));
        assert!(!is_blocked_at(
            &limiter,
            "chuquan",
            PHONE_IP,
            UtcMs(START.0 + 60_000)
        ));
    }

    #[test]
    fn five_failures_spread_over_more_than_a_minute_do_not_block() {
        let limiter = limiter_after_failures("chuquan", 5, 15_000);
        assert!(!is_blocked_at(
            &limiter,
            "chuquan",
            PHONE_IP,
            UtcMs(START.0 + 60_000)
        ));
    }

    #[test]
    fn clear_lifts_the_block() {
        assert!(!is_blocked_after_clearing());
    }

    #[tokio::test]
    async fn the_password_that_was_hashed_verifies_and_another_does_not() {
        assert_eq!(
            verify_against_a_fresh_hash("viet1234", "viet1234").await,
            Ok(true)
        );
        assert_eq!(
            verify_against_a_fresh_hash("viet1234", "viet12345").await,
            Ok(false)
        );
    }

    #[tokio::test]
    async fn every_hash_has_its_own_salt_and_is_argon2id() {
        let (first, second) = two_hashes_of("viet1234").await;
        assert_ne!(first, second);
        assert!(first.starts_with("$argon2id$"));
    }

    #[tokio::test]
    async fn a_stored_hash_that_is_not_a_phc_string_is_an_internal_error() {
        assert_eq!(
            verify_password(String::from("viet1234"), String::from("not-a-hash"))
                .await
                .map_err(|error| error.code),
            Err(codes::INTERNAL)
        );
    }

    #[tokio::test]
    async fn a_bearer_token_identifies_the_staff() {
        assert_eq!(
            send_who(|token| request_to("/who", Some(format!("Bearer {token}")))).await,
            (StatusCode::OK, Value::String(String::from("Thu ngân 1")))
        );
    }

    #[tokio::test]
    async fn a_token_in_the_query_identifies_the_staff() {
        assert_eq!(
            send_who(|token| request_to(&format!("/who?after=3&token={token}"), None)).await,
            (StatusCode::OK, Value::String(String::from("Thu ngân 1")))
        );
    }

    #[tokio::test]
    async fn a_missing_or_unknown_token_is_unauthorized() {
        for request in [
            request_to("/who", None),
            request_to("/who", Some(String::from("Bearer nope"))),
            request_to("/who?token=nope", None),
        ] {
            let (status, body) = send_who(|_| request).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
            assert_eq!(body["code"], Value::from(codes::UNAUTHORIZED));
        }
    }

    #[test]
    fn require_passes_with_the_permission_and_refuses_without() {
        let staff = cashier(cashier_role_perms());
        assert_eq!(staff.require(perm::BANHANG_MOBAN), Ok(()));
        assert_eq!(
            staff
                .require(perm::BANHANG_THANHTOAN_CK)
                .map_err(|error| (error.status, error.code)),
            Err((StatusCode::FORBIDDEN, codes::FORBIDDEN))
        );
    }

    #[test]
    fn require_any_passes_with_one_of_the_permissions_and_names_them_all_when_refused() {
        let staff = cashier(cashier_role_perms());
        assert_eq!(
            staff.require_any(&[perm::NHANVIEN_XEM, perm::BANHANG_MOBAN]),
            Ok(())
        );
        let refused = staff
            .require_any(&[perm::NHANVIEN_XEM, perm::CAIDAT_PHANQUYEN])
            .unwrap_err();
        assert_eq!(
            (refused.status, refused.message),
            (
                StatusCode::FORBIDDEN,
                String::from(
                    "Bạn không có quyền thực hiện thao tác này (NHANVIEN.XEM | CAIDAT.PHANQUYEN)"
                )
            )
        );
    }
}
