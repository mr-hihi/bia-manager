use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use bia_core::perm;
use bia_core::print::BankAccount;
use bia_core::sync::paths;

use crate::app::AppState;
use crate::auth::CurrentStaff;
use crate::error::{ApiError, ApiResult, codes};
use crate::store::print;

const BIN_DIGITS: usize = 6;
const MAX_ACCOUNT_NO_CHARS: usize = 19;
const MAX_ACCOUNT_NAME_CHARS: usize = 50;
const MAX_BANK_NAME_CHARS: usize = 100;

pub fn routes() -> Router<AppState> {
    Router::new().route(
        paths::BANK_SETTINGS,
        get(get_bank_settings).put(put_bank_settings),
    )
}

async fn get_bank_settings(
    staff: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<Option<BankAccount>>> {
    staff.require(perm::CAIDAT_THONGTIN)?;
    let account = state.db.call(|conn| print::find_bank_account(conn)).await?;
    Ok(Json(account))
}

async fn put_bank_settings(
    staff: CurrentStaff,
    State(state): State<AppState>,
    Json(account): Json<BankAccount>,
) -> ApiResult<Json<BankAccount>> {
    staff.require(perm::CAIDAT_THONGTIN)?;
    let account = normalize_bank_account(account)?;
    let saved = account.clone();
    state
        .db
        .call(move |conn| print::save_bank_account(conn, &saved))
        .await?;
    tracing::info!(staff = %staff.id, bin = %account.bank_bin, "Saved the club bank account");
    Ok(Json(account))
}

fn normalize_bank_account(account: BankAccount) -> ApiResult<BankAccount> {
    let bank_bin = account.bank_bin.trim().to_owned();
    let is_bin_valid =
        bank_bin.len() == BIN_DIGITS && bank_bin.bytes().all(|byte| byte.is_ascii_digit());
    if !is_bin_valid {
        return Err(invalid_input("Mã BIN ngân hàng gồm đúng 6 chữ số"));
    }
    let bank_name = account.bank_name.trim().to_owned();
    if bank_name.is_empty() || bank_name.chars().count() > MAX_BANK_NAME_CHARS {
        return Err(invalid_input("Vui lòng chọn hoặc nhập tên ngân hàng"));
    }
    let account_no: String = account.account_no.split_whitespace().collect();
    let is_account_no_valid = !account_no.is_empty()
        && account_no.len() <= MAX_ACCOUNT_NO_CHARS
        && account_no.bytes().all(|byte| byte.is_ascii_alphanumeric());
    if !is_account_no_valid {
        return Err(invalid_input(
            "Số tài khoản chỉ gồm chữ và số, tối đa 19 ký tự",
        ));
    }
    let account_name = account.account_name.trim().to_owned();
    if account_name.is_empty() || account_name.chars().count() > MAX_ACCOUNT_NAME_CHARS {
        return Err(invalid_input(
            "Vui lòng nhập tên chủ tài khoản, tối đa 50 ký tự",
        ));
    }
    Ok(BankAccount {
        bank_bin,
        bank_name,
        account_no,
        account_name,
        qr_on_receipt: account.qr_on_receipt,
    })
}

fn invalid_input(message: &str) -> ApiError {
    ApiError::bad_request(codes::INVALID_INPUT, message)
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, HOST};
    use axum::http::{Method, Request, StatusCode};
    use bia_core::testkit::ids;
    use tower::ServiceExt;

    use super::*;
    use crate::app::router;
    use crate::app::test_support::open_state_with_token;

    fn typed_account() -> BankAccount {
        BankAccount {
            bank_bin: String::from(" 970436 "),
            bank_name: String::from("Vietcombank "),
            account_no: String::from("0011 0012 34567"),
            account_name: String::from(" NGUYEN VAN A"),
            qr_on_receipt: true,
        }
    }

    fn stored_account() -> BankAccount {
        BankAccount {
            bank_bin: String::from("970436"),
            bank_name: String::from("Vietcombank"),
            account_no: String::from("0011001234567"),
            account_name: String::from("NGUYEN VAN A"),
            qr_on_receipt: true,
        }
    }

    fn request(method: Method, token: &str, body: Option<&BankAccount>) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(paths::BANK_SETTINGS)
            .header(HOST, "localhost:8686")
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .header(CONTENT_TYPE, "application/json")
            .body(body.map_or_else(Body::empty, |account| {
                Body::from(serde_json::to_vec(account).unwrap())
            }))
            .unwrap()
    }

    async fn send(state: &AppState, request: Request<Body>) -> (StatusCode, serde_json::Value) {
        let response = router(state.clone()).oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap_or_default())
    }

    async fn director_saves_then_reads() -> [(StatusCode, serde_json::Value); 3] {
        let (_dir, state, token) = open_state_with_token(ids::DIRECTOR).await;
        [
            send(&state, request(Method::GET, &token, None)).await,
            send(&state, request(Method::PUT, &token, Some(&typed_account()))).await,
            send(&state, request(Method::GET, &token, None)).await,
        ]
    }

    async fn cashier_statuses() -> [StatusCode; 2] {
        let (_dir, state, token) = open_state_with_token(ids::CASHIER).await;
        [
            send(&state, request(Method::GET, &token, None)).await.0,
            send(
                &state,
                request(Method::PUT, &token, Some(&stored_account())),
            )
            .await
            .0,
        ]
    }

    fn problem_of(account: BankAccount) -> Option<String> {
        normalize_bank_account(account)
            .err()
            .map(|error| error.message)
    }

    #[tokio::test]
    async fn the_director_sets_the_bank_account_and_reads_it_back_tidied() {
        let stored = serde_json::to_value(stored_account()).unwrap();
        assert_eq!(
            director_saves_then_reads().await,
            [
                (StatusCode::OK, serde_json::Value::Null),
                (StatusCode::OK, stored.clone()),
                (StatusCode::OK, stored),
            ]
        );
    }

    #[tokio::test]
    async fn the_bank_account_needs_the_club_settings_permission() {
        assert_eq!(cashier_statuses().await, [StatusCode::FORBIDDEN; 2]);
    }

    #[test]
    fn a_bin_must_be_six_digits() {
        assert_eq!(
            ["97043", "97043a", "9704361"].map(|bank_bin| problem_of(BankAccount {
                bank_bin: String::from(bank_bin),
                ..stored_account()
            })),
            [(); 3].map(|()| Some(String::from("Mã BIN ngân hàng gồm đúng 6 chữ số")))
        );
    }

    #[test]
    fn an_account_number_is_letters_and_digits_up_to_19() {
        assert_eq!(
            ["", "0011-0012", "12345678901234567890"].map(|account_no| problem_of(BankAccount {
                account_no: String::from(account_no),
                ..stored_account()
            })),
            [(); 3].map(|()| Some(String::from(
                "Số tài khoản chỉ gồm chữ và số, tối đa 19 ký tự"
            )))
        );
    }

    #[test]
    fn the_bank_and_holder_names_are_required() {
        assert_eq!(
            [
                problem_of(BankAccount {
                    bank_name: String::from("  "),
                    ..stored_account()
                }),
                problem_of(BankAccount {
                    account_name: String::new(),
                    ..stored_account()
                }),
            ],
            [
                Some(String::from("Vui lòng chọn hoặc nhập tên ngân hàng")),
                Some(String::from(
                    "Vui lòng nhập tên chủ tài khoản, tối đa 50 ký tự"
                )),
            ]
        );
    }
}
