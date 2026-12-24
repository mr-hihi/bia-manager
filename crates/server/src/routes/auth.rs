use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use bia_core::attendance::WayIn;
use bia_core::auth::{AuthState, LoginReply, LoginRequest, MIN_PASSWORD_CHARS, Me, SetupRequest};
use bia_core::ids::Id;
use bia_core::sync::paths;
use rusqlite::Transaction;

use crate::app::{AppState, run_to_completion};
use crate::attendance::TimeClock;
use crate::auth::{self, CurrentStaff, LoginKey};
use crate::clock;
use crate::error::{ApiError, ApiResult, codes};
use crate::store::audit::{self, AuditEntry, actions, tables};
use crate::store::catalog;
use crate::store::staff::{self, NewStaff, StaffLogin};

const TOKEN_DAYS: i64 = 90;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(paths::AUTH_STATE, get(auth_state))
        .route(paths::AUTH_SETUP, post(setup))
        .route(paths::AUTH_LOGIN, post(login))
        .route(paths::AUTH_LOGOUT, post(logout))
        .route(paths::ME, get(me))
}

async fn auth_state(State(state): State<AppState>) -> ApiResult<Json<AuthState>> {
    let has_staff = state.db.call(|conn| staff::has_any(conn)).await?;
    Ok(Json(AuthState {
        needs_setup: !has_staff,
    }))
}

async fn setup(
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(request): Json<SetupRequest>,
) -> ApiResult<Json<LoginReply>> {
    let director = validate_setup(request)?;
    run_to_completion(create_director(state, director, client.ip()))
        .await
        .map(Json)
}

async fn login(
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(request): Json<LoginRequest>,
) -> ApiResult<Json<LoginReply>> {
    run_to_completion(sign_in(state, request, client.ip()))
        .await
        .map(Json)
}

async fn logout(
    current_staff: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
) -> ApiResult<StatusCode> {
    let entry = AuditEntry {
        actor_id: Some(current_staff.id.clone()),
        action: actions::LOGOUT,
        table_name: tables::STAFF,
        record_id: current_staff.id.to_string(),
        description: format!("Đăng xuất {}", current_staff.name),
        source: client.ip().to_string(),
    };
    state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            staff::delete_token(&tx, &current_staff.token_hash)?;
            audit::record(&tx, &entry)?;
            tx.commit()?;
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}

async fn me(current_staff: CurrentStaff, State(state): State<AppState>) -> ApiResult<Json<Me>> {
    let staff_id = current_staff.id;
    let found = state
        .db
        .call(move |conn| staff::find_me(conn, &staff_id))
        .await?;
    found.map(Json).ok_or_else(auth::session_expired)
}

struct NewDirector {
    name: String,
    account: String,
    password: String,
}

fn validate_setup(request: SetupRequest) -> ApiResult<NewDirector> {
    let name = request.name.trim();
    if name.is_empty() {
        return Err(invalid_input("Vui lòng nhập họ tên"));
    }
    let account = request.account.trim();
    if account.is_empty() {
        return Err(invalid_input("Vui lòng nhập tài khoản"));
    }
    if request.password.chars().count() < MIN_PASSWORD_CHARS {
        return Err(invalid_input(format!(
            "Mật khẩu phải có ít nhất {MIN_PASSWORD_CHARS} ký tự"
        )));
    }
    Ok(NewDirector {
        name: name.to_owned(),
        account: account.to_owned(),
        password: request.password,
    })
}

async fn create_director(
    state: AppState,
    director: NewDirector,
    client_ip: IpAddr,
) -> ApiResult<LoginReply> {
    if state.db.call(|conn| staff::has_any(conn)).await? {
        return Err(already_set_up());
    }
    let new_staff = NewStaff {
        role_id: get_director_role_id(&state).await?,
        password_hash: auth::hash_password(director.password).await?,
        account: director.account,
        name: director.name,
    };
    let (reply, reloaded_catalog) = state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            if staff::has_any(&tx)? {
                return Err(already_set_up());
            }
            let staff_id = staff::create(&tx, &new_staff)?;
            audit::record(
                &tx,
                &AuditEntry {
                    actor_id: Some(staff_id.clone()),
                    action: actions::DATA_ADD,
                    table_name: tables::STAFF,
                    record_id: staff_id.to_string(),
                    description: format!("Tạo tài khoản giám đốc {}", new_staff.account),
                    source: client_ip.to_string(),
                },
            )?;
            let reply = issue_session(&tx, &staff_id, None)?;
            catalog::bump_version(&tx)?;
            tx.commit()?;
            Ok((reply, catalog::load(conn)?))
        })
        .await?;
    *state.catalog.write().await = reloaded_catalog;
    Ok(reply)
}

async fn get_director_role_id(state: &AppState) -> ApiResult<Id> {
    state
        .catalog
        .read()
        .await
        .roles
        .iter()
        .find(|role| role.is_director)
        .map(|role| role.id.clone())
        .ok_or_else(|| ApiError::internal("The catalog has no director role"))
}

async fn sign_in(
    state: AppState,
    request: LoginRequest,
    client_ip: IpAddr,
) -> ApiResult<LoginReply> {
    let account = request.account.trim().to_owned();
    let key = LoginKey::new(&account, client_ip);
    refuse_while_blocked(&state, &key)?;
    let Some(login) = find_verified_login(&state, &account, request.password).await? else {
        state.login_limiter.record_failure(key, clock::now());
        let description = format!("Sai tài khoản hoặc mật khẩu: {account}");
        record_login_failure(&state, account, description, client_ip).await?;
        return Err(ApiError::unauthorized(
            codes::INVALID_LOGIN,
            "Sai tài khoản hoặc mật khẩu",
        ));
    };
    if !login.active {
        let description = format!("Tài khoản đã bị khóa: {account}");
        record_login_failure(&state, account, description, client_ip).await?;
        return Err(ApiError::unauthorized(
            codes::ACCOUNT_LOCKED,
            "Tài khoản đã bị khóa",
        ));
    }
    state.login_limiter.clear(&key);
    open_session(&state, login.id, request.device_id, client_ip).await
}

async fn find_verified_login(
    state: &AppState,
    account: &str,
    password: String,
) -> ApiResult<Option<StaffLogin>> {
    let lookup_account = account.to_owned();
    let found = state
        .db
        .call(move |conn| staff::find_by_account(conn, &lookup_account))
        .await?;
    let Some(login) = found else {
        return Ok(None);
    };
    let is_password_right = auth::verify_password(password, login.password_hash.clone()).await?;
    Ok(is_password_right.then_some(login))
}

/// The password of a staff member other than the one signed in, typed on this device.
pub(super) struct StaffPassword {
    pub account: String,
    pub password: String,
    pub password_hash: String,
    pub wrong_message: &'static str,
    pub wrong_audit: String,
}

/// Counts wrong passwords with the ones of the login page. A wrong one answers 400: the web app
/// drops the session of the signed-in staff member on a 401.
pub(super) async fn check_staff_password(
    state: &AppState,
    check: StaffPassword,
    client_ip: IpAddr,
) -> ApiResult<()> {
    let key = LoginKey::new(&check.account, client_ip);
    refuse_while_blocked(state, &key)?;
    if !auth::verify_password(check.password, check.password_hash).await? {
        state.login_limiter.record_failure(key, clock::now());
        record_login_failure(state, check.account, check.wrong_audit, client_ip).await?;
        return Err(invalid_input(check.wrong_message));
    }
    state.login_limiter.clear(&key);
    Ok(())
}

fn refuse_while_blocked(state: &AppState, key: &LoginKey) -> ApiResult<()> {
    if state.login_limiter.is_blocked(key, clock::now()) {
        return Err(ApiError::too_many(
            "Sai mật khẩu quá nhiều lần, vui lòng thử lại sau 1 phút",
        ));
    }
    Ok(())
}

async fn record_login_failure(
    state: &AppState,
    account: String,
    description: String,
    client_ip: IpAddr,
) -> ApiResult<()> {
    let entry = AuditEntry {
        actor_id: None,
        action: actions::LOGIN_FAIL,
        table_name: tables::STAFF,
        record_id: account,
        description,
        source: client_ip.to_string(),
    };
    state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            audit::record(&tx, &entry)?;
            tx.commit()?;
            Ok(())
        })
        .await
}

async fn open_session(
    state: &AppState,
    staff_id: Id,
    device_id: Id,
    client_ip: IpAddr,
) -> ApiResult<LoginReply> {
    state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            let source = client_ip.to_string();
            let reply = issue_session(&tx, &staff_id, Some(&device_id))?;
            audit::record(
                &tx,
                &AuditEntry {
                    actor_id: Some(staff_id.clone()),
                    action: actions::LOGIN,
                    table_name: tables::STAFF,
                    record_id: staff_id.to_string(),
                    description: format!("Đăng nhập {}", reply.me.name),
                    source: source.clone(),
                },
            )?;
            TimeClock {
                tx: &tx,
                actor_id: &staff_id,
                source: &source,
                now: clock::now(),
            }
            .clock_in(&reply.me, WayIn::Login)?;
            tx.commit()?;
            Ok(reply)
        })
        .await
}

pub(super) fn issue_session(
    tx: &Transaction,
    staff_id: &Id,
    device_id: Option<&Id>,
) -> ApiResult<LoginReply> {
    let token = staff::issue_token(tx, staff_id, device_id, TOKEN_DAYS)?;
    let me = staff::find_me(tx, staff_id)?
        .ok_or_else(|| ApiError::internal(format!("Staff {staff_id} cannot sign in")))?;
    Ok(LoginReply { token, me })
}

fn invalid_input(message: impl Into<String>) -> ApiError {
    ApiError::bad_request(codes::INVALID_INPUT, message)
}

fn already_set_up() -> ApiError {
    ApiError::conflict(
        codes::ALREADY_SET_UP,
        "Quán đã có tài khoản giám đốc, vui lòng đăng nhập",
    )
}
