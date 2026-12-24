use std::net::SocketAddr;

use axum::extract::{ConnectInfo, Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use bia_core::ids::Id;
use bia_core::money::Vnd;
use bia_core::perm;
use bia_core::print::{BankAccount, BankAccountForm, BankSettings, ReceiptQr};
use bia_core::sync::paths;
use rusqlite::Connection;

use super::admin_edit::{AdminCaller, Change, describe_amount, describe_edit, find_or_not_found};
use crate::app::AppState;
use crate::auth::CurrentStaff;
use crate::error::{ApiError, ApiResult, codes};
use crate::store::audit::{actions, tables};
use crate::store::catalog::meta_keys;
use crate::store::print;

const BIN_DIGITS: usize = 6;
const MAX_ACCOUNT_NO_CHARS: usize = 19;
const MAX_ACCOUNT_NAME_CHARS: usize = 50;
const MAX_BANK_NAME_CHARS: usize = 100;
const ACCOUNT_LABEL: &str = "tài khoản ngân hàng";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            paths::BANK_SETTINGS,
            get(get_bank_settings).put(put_receipt_qr),
        )
        .route(paths::BANK_ACCOUNTS, post(post_bank_account))
        .route(
            paths::BANK_ACCOUNT,
            put(put_bank_account).delete(delete_bank_account),
        )
}

async fn get_bank_settings(
    actor: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<BankSettings>> {
    actor.require(perm::CAIDAT_THONGTIN)?;
    let settings = state
        .db
        .call(|conn| print::find_bank_settings(conn))
        .await?;
    Ok(Json(settings))
}

async fn put_receipt_qr(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(choice): Json<ReceiptQr>,
) -> ApiResult<Json<ReceiptQr>> {
    actor.require(perm::CAIDAT_THONGTIN)?;
    let caller = AdminCaller::new(&actor, client);
    state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            if print::find_receipt_qr(&tx)? != choice.qr_on_receipt {
                print::save_receipt_qr(&tx, choice.qr_on_receipt)?;
                let verb = if choice.qr_on_receipt {
                    "Bật"
                } else {
                    "Tắt"
                };
                caller.record(
                    &tx,
                    Change {
                        action: actions::DATA_EDIT,
                        table_name: tables::TRANSFER_ACCOUNTS,
                        record_id: String::from(meta_keys::QR_ON_RECEIPT),
                        description: format!("{verb} in QR trên mọi hóa đơn"),
                    },
                )?;
            }
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(Json(choice))
}

async fn post_bank_account(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(form): Json<BankAccountForm>,
) -> ApiResult<(StatusCode, Json<BankAccount>)> {
    actor.require(perm::CAIDAT_THONGTIN)?;
    let account = normalize_bank_account(form)?.into_account(Id::new_v7());
    let caller = AdminCaller::new(&actor, client);
    let saved = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            require_free_limit(&tx, &account)?;
            print::save_bank_account(&tx, &account)?;
            caller.record(
                &tx,
                Change {
                    action: actions::DATA_ADD,
                    table_name: tables::TRANSFER_ACCOUNTS,
                    record_id: account.id.to_string(),
                    description: format!(
                        "Thêm {ACCOUNT_LABEL} {}, {}, mức {}",
                        name_account(&account),
                        account.account_name,
                        describe_limit(account.max_amount)
                    ),
                },
            )?;
            tx.commit()?;
            Ok(account)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(saved)))
}

async fn put_bank_account(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(account_id): Path<Id>,
    Json(form): Json<BankAccountForm>,
) -> ApiResult<Json<BankAccount>> {
    actor.require(perm::CAIDAT_THONGTIN)?;
    let form = normalize_bank_account(form)?;
    let caller = AdminCaller::new(&actor, client);
    let saved = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let current =
                find_or_not_found(print::find_bank_account(&tx, &account_id)?, ACCOUNT_LABEL)?;
            let updated = form.into_account(current.id.clone());
            if updated != current {
                require_free_limit(&tx, &updated)?;
                print::save_bank_account(&tx, &updated)?;
                caller.record(
                    &tx,
                    Change {
                        action: actions::DATA_EDIT,
                        table_name: tables::TRANSFER_ACCOUNTS,
                        record_id: updated.id.to_string(),
                        description: describe_account_change(&current, &updated),
                    },
                )?;
            }
            tx.commit()?;
            Ok(updated)
        })
        .await?;
    Ok(Json(saved))
}

async fn delete_bank_account(
    actor: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Path(account_id): Path<Id>,
) -> ApiResult<StatusCode> {
    actor.require(perm::CAIDAT_THONGTIN)?;
    let caller = AdminCaller::new(&actor, client);
    state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let current =
                find_or_not_found(print::find_bank_account(&tx, &account_id)?, ACCOUNT_LABEL)?;
            print::delete_bank_account(&tx, &current.id)?;
            caller.record(
                &tx,
                Change {
                    action: actions::DATA_DELETE,
                    table_name: tables::TRANSFER_ACCOUNTS,
                    record_id: current.id.to_string(),
                    description: format!("Xóa {ACCOUNT_LABEL} {}", name_account(&current)),
                },
            )?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

fn normalize_bank_account(form: BankAccountForm) -> ApiResult<BankAccountForm> {
    let bank_bin = form.bank_bin.trim().to_owned();
    let is_bin_valid =
        bank_bin.len() == BIN_DIGITS && bank_bin.bytes().all(|byte| byte.is_ascii_digit());
    if !is_bin_valid {
        return Err(ApiError::invalid_input(
            "Mã BIN ngân hàng gồm đúng 6 chữ số",
        ));
    }
    let bank_name = form.bank_name.trim().to_owned();
    if bank_name.is_empty() || bank_name.chars().count() > MAX_BANK_NAME_CHARS {
        return Err(ApiError::invalid_input(
            "Vui lòng chọn hoặc nhập tên ngân hàng",
        ));
    }
    let account_no: String = form.account_no.split_whitespace().collect();
    let is_account_no_valid = !account_no.is_empty()
        && account_no.len() <= MAX_ACCOUNT_NO_CHARS
        && account_no.bytes().all(|byte| byte.is_ascii_alphanumeric());
    if !is_account_no_valid {
        return Err(ApiError::invalid_input(
            "Số tài khoản chỉ gồm chữ và số, tối đa 19 ký tự",
        ));
    }
    let account_name = form.account_name.trim().to_owned();
    if account_name.is_empty() || account_name.chars().count() > MAX_ACCOUNT_NAME_CHARS {
        return Err(ApiError::invalid_input(
            "Vui lòng nhập tên chủ tài khoản, tối đa 50 ký tự",
        ));
    }
    if form.max_amount.is_some_and(|amount| amount <= 0) {
        return Err(ApiError::invalid_input("Mức tiền phải lớn hơn 0"));
    }
    Ok(BankAccountForm {
        bank_bin,
        bank_name,
        account_no,
        account_name,
        max_amount: form.max_amount,
    })
}

fn require_free_limit(conn: &Connection, account: &BankAccount) -> ApiResult<()> {
    let is_taken = print::find_bank_accounts(conn)?
        .iter()
        .any(|other| other.id != account.id && other.max_amount == account.max_amount);
    if is_taken {
        return Err(ApiError::conflict(
            codes::BANK_LIMIT_TAKEN,
            "Đã có tài khoản cho mức tiền này",
        ));
    }
    Ok(())
}

fn name_account(account: &BankAccount) -> String {
    format!("{} {}", account.bank_name, account.account_no)
}

fn describe_limit(max_amount: Option<Vnd>) -> String {
    max_amount.map_or_else(
        || String::from("không giới hạn"),
        |amount| format!("đến {}", describe_amount(amount)),
    )
}

fn describe_account_change(current: &BankAccount, updated: &BankAccount) -> String {
    let bank = |account: &BankAccount| format!("{} ({})", account.bank_name, account.bank_bin);
    describe_edit(
        ACCOUNT_LABEL,
        &name_account(current),
        vec![
            (
                bank(current) != bank(updated),
                format!("ngân hàng {} → {}", bank(current), bank(updated)),
            ),
            (
                current.account_no != updated.account_no,
                format!(
                    "số tài khoản {} → {}",
                    current.account_no, updated.account_no
                ),
            ),
            (
                current.account_name != updated.account_name,
                format!(
                    "chủ tài khoản {} → {}",
                    current.account_name, updated.account_name
                ),
            ),
            (
                current.max_amount != updated.max_amount,
                format!(
                    "mức {} → {}",
                    describe_limit(current.max_amount),
                    describe_limit(updated.max_amount)
                ),
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::extract::connect_info::MockConnectInfo;
    use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, HOST};
    use axum::http::{Method, Request};
    use bia_core::sync::fill_path_id;
    use bia_core::testkit::ids;
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use super::*;
    use crate::app::router;
    use crate::app::test_support::open_state_with_token;

    fn typed_account() -> BankAccountForm {
        BankAccountForm {
            bank_bin: String::from(" 970436 "),
            bank_name: String::from("Vietcombank "),
            account_no: String::from("0011 0012 34567"),
            account_name: String::from(" NGUYEN VAN A"),
            max_amount: Some(200_000),
        }
    }

    fn tidied_account() -> BankAccountForm {
        BankAccountForm {
            bank_bin: String::from("970436"),
            bank_name: String::from("Vietcombank"),
            account_no: String::from("0011001234567"),
            account_name: String::from("NGUYEN VAN A"),
            max_amount: Some(200_000),
        }
    }

    async fn send(
        state: &AppState,
        token: &str,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(HOST, "localhost:8686")
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .header(CONTENT_TYPE, "application/json")
            .body(body.map_or_else(Body::empty, |json| Body::from(json.to_string())))
            .unwrap();
        let response = router(state.clone())
            .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))))
            .oneshot(request)
            .await
            .unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap_or_default())
    }

    fn problem_of(form: BankAccountForm) -> Option<String> {
        normalize_bank_account(form)
            .err()
            .map(|error| error.message)
    }

    #[tokio::test]
    async fn the_director_adds_a_bank_account_and_reads_it_back_tidied() {
        let (_dir, state, token) = open_state_with_token(ids::DIRECTOR).await;
        let read = || send(&state, &token, Method::GET, paths::BANK_SETTINGS, None);
        assert_eq!(
            read().await,
            (
                StatusCode::OK,
                json!({ "accounts": [], "qr_on_receipt": false })
            )
        );
        let (status, added) = send(
            &state,
            &token,
            Method::POST,
            paths::BANK_ACCOUNTS,
            Some(json!(typed_account())),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let stored: BankAccount = serde_json::from_value(added.clone()).unwrap();
        assert_eq!(stored, tidied_account().into_account(stored.id.clone()));
        assert_eq!(
            read().await.1,
            json!({ "accounts": [added], "qr_on_receipt": false })
        );
    }

    #[tokio::test]
    async fn the_bank_accounts_need_the_club_settings_permission() {
        let (_dir, state, token) = open_state_with_token(ids::CASHIER).await;
        let account_path = fill_path_id(paths::BANK_ACCOUNT, &Id::from("bank-1"));
        let form = Some(json!(tidied_account()));
        for (method, path, body) in [
            (Method::GET, paths::BANK_SETTINGS, None),
            (
                Method::PUT,
                paths::BANK_SETTINGS,
                Some(json!({ "qr_on_receipt": true })),
            ),
            (Method::POST, paths::BANK_ACCOUNTS, form.clone()),
            (Method::PUT, account_path.as_str(), form),
            (Method::DELETE, account_path.as_str(), None),
        ] {
            let (status, _) = send(&state, &token, method.clone(), path, body).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}");
        }
    }

    #[test]
    fn a_bin_must_be_six_digits() {
        assert_eq!(
            ["97043", "97043a", "9704361"].map(|bank_bin| problem_of(BankAccountForm {
                bank_bin: String::from(bank_bin),
                ..tidied_account()
            })),
            [(); 3].map(|()| Some(String::from("Mã BIN ngân hàng gồm đúng 6 chữ số")))
        );
    }

    #[test]
    fn an_account_number_is_letters_and_digits_up_to_19() {
        assert_eq!(
            ["", "0011-0012", "12345678901234567890"].map(|account_no| problem_of(
                BankAccountForm {
                    account_no: String::from(account_no),
                    ..tidied_account()
                }
            )),
            [(); 3].map(|()| Some(String::from(
                "Số tài khoản chỉ gồm chữ và số, tối đa 19 ký tự"
            )))
        );
    }

    #[test]
    fn the_bank_and_holder_names_are_required() {
        assert_eq!(
            [
                problem_of(BankAccountForm {
                    bank_name: String::from("  "),
                    ..tidied_account()
                }),
                problem_of(BankAccountForm {
                    account_name: String::new(),
                    ..tidied_account()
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

    #[test]
    fn a_limit_is_more_than_zero_or_left_out() {
        assert_eq!(
            [Some(0), Some(-1), Some(1), None].map(|max_amount| problem_of(BankAccountForm {
                max_amount,
                ..tidied_account()
            })),
            [
                Some(String::from("Mức tiền phải lớn hơn 0")),
                Some(String::from("Mức tiền phải lớn hơn 0")),
                None,
                None,
            ]
        );
    }

    #[test]
    fn an_edit_is_described_by_what_changed_under_the_old_name() {
        let current = tidied_account().into_account(Id::from("bank-1"));
        let moved = BankAccount {
            bank_bin: String::from("970422"),
            bank_name: String::from("MB"),
            account_no: String::from("9988776655"),
            ..current.clone()
        };
        let renamed_without_limit = BankAccount {
            account_name: String::from("NGUYEN VAN B"),
            max_amount: None,
            ..current.clone()
        };
        assert_eq!(
            [moved, renamed_without_limit]
                .map(|updated| describe_account_change(&current, &updated)),
            [
                "Sửa tài khoản ngân hàng Vietcombank 0011001234567: \
                 ngân hàng Vietcombank (970436) → MB (970422); \
                 số tài khoản 0011001234567 → 9988776655",
                "Sửa tài khoản ngân hàng Vietcombank 0011001234567: \
                 chủ tài khoản NGUYEN VAN A → NGUYEN VAN B; \
                 mức đến 200.000 đ → không giới hạn",
            ]
        );
    }
}
