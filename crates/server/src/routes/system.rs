use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use axum::extract::{ConnectInfo, State};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use bia_core::perm;
use bia_core::sync::paths;
use bia_core::system::{Autostart, FirewallState, SoftwareUpdate, SystemInfo, UpdateSource};

use super::admin_edit::{AdminCaller, Change};
use super::data_transfer::{is_director, require_director};
use crate::app::{AppState, run_to_completion};
use crate::auth::CurrentStaff;
use crate::error::{ApiError, ApiResult, codes};
use crate::software_update::{self, UpdateError};
use crate::store::audit::{actions, tables};
use crate::store::catalog::{self, meta_keys};
use crate::store::to_json_column;
use crate::{autostart, backup, firewall};

const CAN_UPDATE: bool = cfg!(windows);
const HTTPS_PREFIX: &str = "https://";
const MAX_UPDATE_URL_CHARS: usize = 500;
const NO_UPDATE_URL: &str =
    "Chưa có link tải bản mới: nhập link rồi bấm Lưu link trước khi cập nhật";

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(paths::SYSTEM_INFO, get(get_system_info))
        .route(paths::SYSTEM_AUTOSTART, put(put_autostart))
        .route(paths::SYSTEM_FIREWALL, post(post_firewall_allow))
        .route(paths::SYSTEM_UPDATE, post(post_update))
        .route(paths::SYSTEM_UPDATE_SOURCE, put(put_update_source))
}

async fn get_system_info(
    staff: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<SystemInfo>> {
    staff.require(perm::CAIDAT_THONGTIN)?;
    let backup_dir = state.cfg.data_dir.join(backup::BACKUP_DIR_NAME);
    let (backups, autostart, firewall, is_update_rolled_back) = run_blocking(move || {
        Ok((
            backup::list_backups(&backup_dir)?,
            find_autostart(),
            find_firewall(),
            software_update::is_rolled_back(&std::env::current_exe()?),
        ))
    })
    .await?;
    let is_director = is_director(&state, &staff).await?;
    let update_url = if is_director {
        find_update_url(&state).await?
    } else {
        String::new()
    };
    Ok(Json(SystemInfo {
        version: String::from(env!("CARGO_PKG_VERSION")),
        data_dir: state.cfg.data_dir.display().to_string(),
        ips: state
            .lan
            .current()
            .ips
            .iter()
            .map(Ipv4Addr::to_string)
            .collect(),
        autostart,
        firewall,
        can_update: CAN_UPDATE && is_director,
        is_update_rolled_back,
        update_url,
        can_transfer_data: is_director,
        backups,
    }))
}

async fn put_autostart(
    staff: CurrentStaff,
    Json(request): Json<Autostart>,
) -> ApiResult<Json<Autostart>> {
    staff.require(perm::CAIDAT_THONGTIN)?;
    let enabled = run_blocking(move || change_autostart(request.enabled)).await?;
    tracing::info!(staff = %staff.id, enabled, "Changed the start with the PC setting");
    Ok(Json(Autostart { enabled }))
}

async fn post_firewall_allow(
    staff: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<FirewallState>> {
    staff.require(perm::CAIDAT_THONGTIN)?;
    let ports = [state.cfg.http_port, state.cfg.https_port];
    let firewall = run_blocking(move || {
        let exe = std::env::current_exe()?;
        firewall::open_for_phones(&exe, &ports)
    })
    .await?;
    tracing::info!(staff = %staff.id, ?firewall, "Opened the Windows firewall for the phones");
    Ok(Json(firewall))
}

async fn post_update(
    staff: CurrentStaff,
    State(state): State<AppState>,
) -> ApiResult<Json<SoftwareUpdate>> {
    require_director(&state, &staff).await?;
    if !CAN_UPDATE {
        return Err(describe_io_error(io::Error::from(
            io::ErrorKind::Unsupported,
        )));
    }
    let url = find_update_url(&state).await?;
    if url.is_empty() {
        return Err(ApiError::bad_request(codes::UPDATE_FAILED, NO_UPDATE_URL));
    }
    tracing::info!(staff = %staff.id, "Updating the program");
    let exe = std::env::current_exe().map_err(ApiError::internal)?;
    run_to_completion(update_program(state, exe, url))
        .await
        .map(Json)
}

// The link decides which program the counter PC runs, so no permission a role can be given opens it.
async fn put_update_source(
    staff: CurrentStaff,
    State(state): State<AppState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    Json(request): Json<UpdateSource>,
) -> ApiResult<Json<UpdateSource>> {
    require_director(&state, &staff).await?;
    let source = UpdateSource {
        url: normalize_update_url(&request.url)?,
    };
    let json = to_json_column(&source.url)?;
    let caller = AdminCaller::new(&staff, client);
    state
        .db
        .call(move |conn| {
            let tx = conn.transaction()?;
            catalog::save_meta(&tx, meta_keys::UPDATE_URL, &json)?;
            caller.record(
                &tx,
                Change {
                    action: actions::DATA_EDIT,
                    table_name: tables::CLUB,
                    record_id: String::from(meta_keys::UPDATE_URL),
                    description: String::from("Đổi link tải bản mới"),
                },
            )?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    tracing::info!(staff = %staff.id, "Saved the download link of the program");
    Ok(Json(source))
}

async fn find_update_url(state: &AppState) -> ApiResult<String> {
    let json = state
        .db
        .call(|conn| catalog::find_meta(conn, meta_keys::UPDATE_URL))
        .await?;
    json.map_or_else(
        || Ok(String::new()),
        |json| serde_json::from_str(&json).map_err(ApiError::internal),
    )
}

fn normalize_update_url(url: &str) -> ApiResult<String> {
    let url = url.trim();
    let is_valid = url.is_empty()
        || (url.len() > HTTPS_PREFIX.len()
            && url.starts_with(HTTPS_PREFIX)
            && url.chars().count() <= MAX_UPDATE_URL_CHARS
            && !url.contains(char::is_whitespace));
    if !is_valid {
        return Err(ApiError::bad_request(
            codes::INVALID_INPUT,
            "Link tải phải bắt đầu bằng https://, không có dấu cách, tối đa 500 ký tự",
        ));
    }
    Ok(url.to_owned())
}

async fn update_program(state: AppState, exe: PathBuf, url: String) -> ApiResult<SoftwareUpdate> {
    if !state.updater.try_begin() {
        return Err(ApiError::conflict(
            codes::UPDATE_RUNNING,
            "Đang cập nhật phần mềm rồi, vui lòng chờ",
        ));
    }
    let update =
        tokio::task::spawn_blocking(move || software_update::install_latest(&exe, &url)).await;
    let update = match update {
        Ok(update) => update.map_err(describe_update_error),
        Err(error) => Err(ApiError::internal(error)),
    };
    match update {
        Ok(SoftwareUpdate::Restarting) => state.updater.request_restart(),
        Ok(SoftwareUpdate::AlreadyLatest) | Err(_) => state.updater.finish(),
    }
    update
}

fn describe_update_error(error: UpdateError) -> ApiError {
    tracing::error!("Cannot update the program: {error}");
    let message = match error {
        UpdateError::Download(_) => {
            "Không tải được bản mới: kiểm tra mạng Internet của máy tính và link tải rồi thử lại"
        }
        UpdateError::NotTheProgram => {
            "Tệp tải về không phải chương trình Quản lý Bi-a nên không cài, bản đang chạy vẫn giữ nguyên"
        }
        UpdateError::Replace(_) => {
            "Không thay được tệp chương trình: kiểm tra quyền ghi vào thư mục chứa chương trình và dung lượng ổ đĩa"
        }
    };
    ApiError::bad_request(codes::UPDATE_FAILED, message)
}

fn find_firewall() -> Option<FirewallState> {
    let result = std::env::current_exe().and_then(|exe| firewall::check(&exe));
    match result {
        Ok(firewall) => Some(firewall),
        Err(error) if error.kind() == io::ErrorKind::Unsupported => None,
        Err(error) => {
            tracing::warn!("Cannot read the Windows firewall rules: {error}");
            None
        }
    }
}

fn find_autostart() -> Option<bool> {
    match autostart::is_enabled() {
        Ok(enabled) => Some(enabled),
        Err(error) if error.kind() == io::ErrorKind::Unsupported => None,
        Err(error) => {
            tracing::warn!("Cannot read the start with the PC setting: {error}");
            None
        }
    }
}

fn change_autostart(enabled: bool) -> io::Result<bool> {
    if enabled {
        autostart::enable(&std::env::current_exe()?)?;
    } else {
        autostart::disable()?;
    }
    autostart::is_enabled()
}

async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(ApiError::internal)?
        .map_err(describe_io_error)
}

fn describe_io_error(error: io::Error) -> ApiError {
    match error.kind() {
        io::ErrorKind::Unsupported => ApiError::bad_request(
            codes::INVALID_INPUT,
            "Hệ điều hành này không hỗ trợ chức năng này",
        ),
        io::ErrorKind::PermissionDenied => ApiError::bad_request(
            codes::INVALID_INPUT,
            "Chưa được cấp quyền quản trị: bấm Có (Yes) ở hộp thoại Windows trên màn hình máy tính rồi thử lại",
        ),
        _ => ApiError::internal(error),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::Duration;

    use axum::body::{Body, to_bytes};
    use axum::extract::connect_info::MockConnectInfo;
    use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, HOST};
    use axum::http::{Method, Request, StatusCode};
    use bia_core::ids::Id;
    use bia_core::testkit::ids;
    use tokio::time::timeout;
    use tower::ServiceExt;

    use super::*;
    use crate::app::router;
    use crate::app::test_support::{open_state_with_token, open_test_state};
    use crate::software_update::test_support::{serve_file, windows_program};

    const BACKUP_NAMES: [&str; 2] = ["bia-20261218.db", "bia-20261219.db"];

    fn request(method: Method, path: &str, token: &str, body: &'static str) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(path)
            .header(HOST, "localhost:8686")
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(body))
            .unwrap()
    }

    async fn send(state: &AppState, request: Request<Body>) -> (StatusCode, serde_json::Value) {
        let app = router(state.clone())
            .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
        let response = app.oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap_or_default())
    }

    async fn director_info_with_two_backups() -> (StatusCode, SystemInfo, String) {
        let (dir, state, token) = open_state_with_token(ids::DIRECTOR).await;
        let backup_dir = dir.path().join(backup::BACKUP_DIR_NAME);
        fs::create_dir_all(&backup_dir).unwrap();
        for name in BACKUP_NAMES {
            fs::write(backup_dir.join(name), name).unwrap();
        }
        let (status, body) =
            send(&state, request(Method::GET, paths::SYSTEM_INFO, &token, "")).await;
        (
            status,
            serde_json::from_value(body).unwrap(),
            dir.path().display().to_string(),
        )
    }

    async fn cashier_statuses() -> [StatusCode; 5] {
        let (_dir, state, token) = open_state_with_token(ids::CASHIER).await;
        [
            send(&state, request(Method::GET, paths::SYSTEM_INFO, &token, ""))
                .await
                .0,
            send(
                &state,
                request(
                    Method::PUT,
                    paths::SYSTEM_AUTOSTART,
                    &token,
                    r#"{"enabled":false}"#,
                ),
            )
            .await
            .0,
            send(
                &state,
                request(Method::POST, paths::SYSTEM_FIREWALL, &token, ""),
            )
            .await
            .0,
            send(
                &state,
                request(Method::POST, paths::SYSTEM_UPDATE, &token, ""),
            )
            .await
            .0,
            send(
                &state,
                request(
                    Method::PUT,
                    paths::SYSTEM_UPDATE_SOURCE,
                    &token,
                    r#"{"url":""}"#,
                ),
            )
            .await
            .0,
        ]
    }

    #[tokio::test]
    async fn the_director_reads_the_version_folder_addresses_and_newest_backups_first() {
        let (status, info, dir) = director_info_with_two_backups().await;
        assert_eq!(
            (
                status,
                info.version,
                info.data_dir,
                info.ips,
                info.backups
                    .iter()
                    .map(|backup| backup.name.as_str())
                    .collect::<Vec<_>>(),
            ),
            (
                StatusCode::OK,
                String::from(env!("CARGO_PKG_VERSION")),
                dir,
                vec![String::from("192.168.1.15")],
                vec!["bia-20261219.db", "bia-20261218.db"],
            )
        );
    }

    #[tokio::test]
    async fn the_start_with_the_pc_setting_is_known_only_where_the_os_has_one() {
        let (_, info, _) = director_info_with_two_backups().await;
        assert_eq!(
            info.autostart.is_some(),
            cfg!(any(windows, target_os = "macos"))
        );
    }

    #[tokio::test]
    async fn the_firewall_state_is_known_only_on_windows() {
        let (_, info, _) = director_info_with_two_backups().await;
        assert_eq!(info.firewall.is_some(), cfg!(windows));
    }

    #[cfg(not(windows))]
    #[tokio::test]
    async fn letting_phones_in_is_refused_where_there_is_no_windows_firewall() {
        let (_dir, state, token) = open_state_with_token(ids::DIRECTOR).await;
        let (status, body) = send(
            &state,
            request(Method::POST, paths::SYSTEM_FIREWALL, &token, ""),
        )
        .await;
        assert_eq!(
            (status, body["code"].as_str().map(str::to_owned)),
            (
                StatusCode::BAD_REQUEST,
                Some(String::from(codes::INVALID_INPUT))
            )
        );
    }

    #[tokio::test]
    async fn the_update_is_offered_only_on_windows() {
        let (_, info, _) = director_info_with_two_backups().await;
        assert_eq!(info.can_update, cfg!(windows));
    }

    #[cfg(not(windows))]
    #[tokio::test]
    async fn updating_is_refused_where_the_program_is_not_the_windows_one() {
        let (_dir, state, token) = open_state_with_token(ids::DIRECTOR).await;
        let (status, body) = send(
            &state,
            request(Method::POST, paths::SYSTEM_UPDATE, &token, ""),
        )
        .await;
        assert_eq!(
            (status, body["code"].as_str()),
            (StatusCode::BAD_REQUEST, Some(codes::INVALID_INPUT))
        );
    }

    #[tokio::test]
    async fn the_download_link_is_empty_until_the_director_saves_one() {
        let (_dir, state, token) = open_state_with_token(ids::DIRECTOR).await;
        let before = find_update_url(&state).await;
        let (status, saved) = send(
            &state,
            request(
                Method::PUT,
                paths::SYSTEM_UPDATE_SOURCE,
                &token,
                r#"{"url":" https://example.com/bia-manager.exe "}"#,
            ),
        )
        .await;
        let (_, info) = send(&state, request(Method::GET, paths::SYSTEM_INFO, &token, "")).await;
        assert_eq!(before, Ok(String::new()));
        assert_eq!(status, StatusCode::OK);
        assert_eq!(saved["url"], "https://example.com/bia-manager.exe");
        assert_eq!(info["update_url"], saved["url"]);
    }

    #[tokio::test]
    async fn the_club_settings_permission_alone_cannot_change_the_program() {
        let (_dir, state, token) = open_state_with_token(ids::CASHIER).await;
        state
            .db
            .call(|conn| {
                let tx = conn.transaction()?;
                let codes = [String::from(perm::CAIDAT_THONGTIN)];
                catalog::update_role_codes(&tx, &Id::from(ids::CASHIER_ROLE), &codes)?;
                tx.commit()?;
                Ok(())
            })
            .await
            .unwrap();
        let info = send(&state, request(Method::GET, paths::SYSTEM_INFO, &token, "")).await;
        let source = request(
            Method::PUT,
            paths::SYSTEM_UPDATE_SOURCE,
            &token,
            r#"{"url":"https://example.com/other.exe"}"#,
        );
        let update = request(Method::POST, paths::SYSTEM_UPDATE, &token, "");
        assert_eq!(info.0, StatusCode::OK);
        assert_eq!(info.1["can_update"], false);
        assert_eq!(send(&state, source).await.0, StatusCode::FORBIDDEN);
        assert_eq!(send(&state, update).await.0, StatusCode::FORBIDDEN);
        assert_eq!(find_update_url(&state).await, Ok(String::new()));
    }

    #[test]
    fn a_download_link_is_https_without_blanks_or_empty_to_clear_it() {
        assert_eq!(normalize_update_url("  "), Ok(String::new()));
        for url in [
            "http://example.com/a.exe",
            "https://",
            "https://a b",
            "a.exe",
        ] {
            assert!(normalize_update_url(url).is_err(), "{url}");
        }
    }

    async fn update_from(reply: Vec<u8>, state: &AppState) -> ApiResult<SoftwareUpdate> {
        let exe = state.cfg.data_dir.join("bia-manager.exe");
        fs::write(&exe, windows_program("running")).unwrap();
        update_program(state.clone(), exe, serve_file(reply)).await
    }

    async fn is_restart_requested(state: &AppState) -> bool {
        timeout(
            Duration::from_millis(50),
            state.updater.wait_for_restart_request(),
        )
        .await
        .is_ok()
    }

    #[tokio::test]
    async fn an_installed_version_asks_for_a_restart_and_refuses_a_second_update() {
        let (_dir, state) = open_test_state().await;
        let first = update_from(windows_program("next"), &state).await;
        let second = update_from(windows_program("next"), &state).await;
        assert_eq!(first, Ok(SoftwareUpdate::Restarting));
        assert_eq!(second.unwrap_err().code, codes::UPDATE_RUNNING);
        assert!(is_restart_requested(&state).await);
    }

    #[tokio::test]
    async fn the_version_already_running_asks_for_no_restart() {
        let (_dir, state) = open_test_state().await;
        assert_eq!(
            update_from(windows_program("running"), &state).await,
            Ok(SoftwareUpdate::AlreadyLatest)
        );
        assert!(!is_restart_requested(&state).await);
    }

    #[tokio::test]
    async fn a_failed_update_asks_for_no_restart_and_can_be_tried_again() {
        let (_dir, state) = open_test_state().await;
        let failed = update_from(b"<html>quota exceeded</html>".to_vec(), &state).await;
        assert_eq!(failed.unwrap_err().code, codes::UPDATE_FAILED);
        assert!(!is_restart_requested(&state).await);
        assert_eq!(
            update_from(windows_program("next"), &state).await,
            Ok(SoftwareUpdate::Restarting)
        );
    }

    #[tokio::test]
    async fn the_system_endpoints_need_the_club_settings_permission() {
        assert_eq!(cashier_statuses().await, [StatusCode::FORBIDDEN; 5]);
    }

    #[test]
    fn an_unsupported_os_or_a_declined_prompt_is_a_bad_request_and_other_failures_internal() {
        assert_eq!(
            [
                describe_io_error(io::Error::from(io::ErrorKind::Unsupported)).status,
                describe_io_error(io::Error::from(io::ErrorKind::PermissionDenied)).status,
                describe_io_error(io::Error::other("reg.exe failed")).status,
            ],
            [
                StatusCode::BAD_REQUEST,
                StatusCode::BAD_REQUEST,
                StatusCode::INTERNAL_SERVER_ERROR
            ]
        );
    }
}
