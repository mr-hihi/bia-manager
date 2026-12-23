use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::extract::connect_info::MockConnectInfo;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, HOST};
use axum::http::{Method, Request, StatusCode};
use bia_core::catalog::ClubSettings;
use bia_core::ids::Id;
use bia_core::perm;
use bia_core::sync::paths;
use bia_core::system::SystemInfo;
use bia_core::testkit::ids;
use bia_server::app::test_support::{LAN_IP, open_state_with_token};
use bia_server::app::{AppState, open_state, router};
use bia_server::backup;
use bia_server::config::Config;
use bia_server::data_dir;
use bia_server::store::catalog;
use rusqlite::Connection;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

const SHOP_CONFIG: &str = "shop-config.json";

struct Pc {
    first_dir: TempDir,
    other_disk: TempDir,
    per_user_root: TempDir,
    state: AppState,
    token: String,
}

impl Pc {
    async fn open(staff_id: &'static str) -> Pc {
        let (first_dir, state, token) = open_state_with_token(staff_id).await;
        let per_user_root = tempfile::tempdir().unwrap();
        let mut pc = Pc {
            first_dir,
            other_disk: tempfile::tempdir().unwrap(),
            per_user_root,
            state,
            token,
        };
        pc.set_per_user_dir(Some(pc.per_user_root.path().join("BiaManager")));
        pc.rename_club("Quán trước khi chuyển").await;
        pc
    }

    fn set_per_user_dir(&mut self, per_user_dir: Option<PathBuf>) {
        self.state.cfg = Arc::new(Config {
            per_user_dir,
            ..(*self.state.cfg).clone()
        });
    }

    fn new_dir(&self) -> PathBuf {
        self.other_disk.path().join("Dữ liệu quán")
    }

    async fn rename_club(&self, name: &'static str) {
        self.state
            .db
            .call(move |conn| {
                catalog::save_club(
                    conn,
                    &ClubSettings {
                        name: name.to_owned(),
                        ..ClubSettings::default()
                    },
                )
            })
            .await
            .unwrap();
    }

    async fn send(&self, method: Method, path: &str, body: &Value) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(HOST, "localhost")
            .header(AUTHORIZATION, format!("Bearer {}", self.token))
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let app = router(self.state.clone())
            .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
        let response = app.oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }

    async fn move_to(&self, dir: &Path) -> (StatusCode, Value) {
        let body = json!({ "path": dir.to_str().unwrap() });
        self.send(Method::PUT, paths::SYSTEM_DATA_DIR, &body).await
    }

    async fn info(&self) -> SystemInfo {
        let (status, body) = self
            .send(Method::GET, paths::SYSTEM_INFO, &Value::Null)
            .await;
        assert_eq!(status, StatusCode::OK);
        serde_json::from_value(body).unwrap()
    }

    fn find_choice(&self) -> Option<PathBuf> {
        data_dir::find_choice(self.state.cfg.per_user_dir.as_ref().unwrap()).unwrap()
    }

    fn set_aside_databases(&self) -> Vec<PathBuf> {
        list_files(&self.first_dir.path().join("backups"))
            .into_iter()
            .filter(|path| {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                name.starts_with("truoc-khi-chuyen-")
            })
            .collect()
    }
}

fn list_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries.map(|entry| entry.unwrap().path()).collect()
}

fn club_name_in(database: &Path) -> String {
    let conn = Connection::open(database).unwrap();
    catalog::find_club(&conn).unwrap().name
}

#[tokio::test]
async fn the_data_goes_on_in_the_new_folder_without_a_new_sign_in() {
    let pc = Pc::open(ids::DIRECTOR).await;
    let (status, body) = pc.move_to(&pc.new_dir()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["path"], pc.new_dir().to_str().unwrap());

    pc.rename_club("Quán sau khi chuyển").await;

    assert_eq!(pc.info().await.data_dir, pc.new_dir().to_str().unwrap());
    assert_eq!(
        club_name_in(&pc.new_dir().join("bia.db")),
        "Quán sau khi chuyển"
    );
}

#[tokio::test]
async fn the_next_start_opens_the_new_folder() {
    let pc = Pc::open(ids::DIRECTOR).await;
    pc.move_to(&pc.new_dir()).await;
    pc.rename_club("Quán sau khi chuyển").await;

    let chosen = pc.find_choice().unwrap();
    let cfg = Config {
        data_dir: chosen,
        ..(*pc.state.cfg).clone()
    };
    assert!(data_dir::check_chosen(&cfg).is_ok());
    let restarted = open_state(cfg, &[LAN_IP]).await.unwrap();

    assert_eq!(
        restarted.catalog.read().await.club.name,
        "Quán sau khi chuyển"
    );
    let ca_of = |state: &AppState| state.lan.current().tls.clone().unwrap().ca.cert_der.clone();
    assert_eq!(ca_of(&restarted), ca_of(&pc.state));
}

#[tokio::test]
async fn the_backups_and_the_shop_file_come_along_and_new_backups_go_to_the_new_folder() {
    let pc = Pc::open(ids::DIRECTOR).await;
    let old_backups = pc.first_dir.path().join("backups");
    fs::create_dir_all(&old_backups).unwrap();
    fs::write(old_backups.join("bia-20261201.db"), "old backup").unwrap();
    fs::write(pc.first_dir.path().join(SHOP_CONFIG), "{}").unwrap();

    pc.move_to(&pc.new_dir()).await;
    backup::run_maintenance(&pc.state).await;

    assert!(pc.new_dir().join(SHOP_CONFIG).is_file());
    let backups = pc.info().await.backups;
    assert_eq!(backups.len(), 2);
    assert_eq!(backups[1].name, "bia-20261201.db");
    assert!(
        pc.new_dir()
            .join("backups")
            .join(&backups[0].name)
            .is_file()
    );
}

#[tokio::test]
async fn the_old_folder_keeps_the_data_under_a_name_the_program_never_opens() {
    let pc = Pc::open(ids::DIRECTOR).await;
    pc.move_to(&pc.new_dir()).await;
    let kept = pc.set_aside_databases();
    assert_eq!(kept.len(), 1);
    assert_eq!(club_name_in(&kept[0]), "Quán trước khi chuyển");
    let left: Vec<_> = list_files(pc.first_dir.path())
        .into_iter()
        .filter(|path| path.to_string_lossy().contains("bia.db"))
        .collect();
    assert_eq!(left, Vec::<PathBuf>::new());
}

#[tokio::test]
async fn the_data_kept_in_the_old_folder_can_be_imported_when_the_new_disk_breaks() {
    let pc = Pc::open(ids::DIRECTOR).await;
    pc.move_to(&pc.new_dir()).await;
    let kept = fs::read(&pc.set_aside_databases()[0]).unwrap();
    let new_pc = Pc::open(ids::DIRECTOR).await;
    new_pc.rename_club("Máy mới").await;
    let request = Request::builder()
        .method(Method::PUT)
        .uri(paths::DATA_IMPORT)
        .header(HOST, "localhost")
        .header(AUTHORIZATION, format!("Bearer {}", new_pc.token))
        .body(Body::from(kept))
        .unwrap();
    let app = router(new_pc.state.clone())
        .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
    let status = app.oneshot(request).await.unwrap().status();
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        new_pc.state.catalog.read().await.club.name,
        "Quán trước khi chuyển"
    );
}

#[tokio::test]
async fn the_data_can_always_move_back_to_the_per_user_folder() {
    let pc = Pc::open(ids::DIRECTOR).await;
    let per_user_dir = pc.state.cfg.per_user_dir.clone().unwrap();
    pc.move_to(&per_user_dir).await;
    pc.move_to(&pc.new_dir()).await;
    pc.rename_club("Quán sau khi chuyển").await;
    let (status, body) = pc.move_to(&per_user_dir).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        club_name_in(&per_user_dir.join("bia.db")),
        "Quán sau khi chuyển"
    );
    assert_eq!(pc.find_choice(), Some(per_user_dir));
}

#[cfg(unix)]
#[tokio::test]
async fn the_new_folder_is_closed_to_the_other_accounts_of_the_pc() {
    use std::os::unix::fs::PermissionsExt;

    let pc = Pc::open(ids::DIRECTOR).await;
    fs::create_dir_all(pc.new_dir()).unwrap();
    fs::set_permissions(pc.new_dir(), fs::Permissions::from_mode(0o777)).unwrap();
    let (status, body) = pc.move_to(&pc.new_dir()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mode = fs::metadata(pc.new_dir()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_in_the_place_of_the_new_folder_is_not_followed() {
    let pc = Pc::open(ids::DIRECTOR).await;
    let elsewhere = pc.other_disk.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, pc.new_dir()).unwrap();
    let (status, _) = pc.move_to(&pc.new_dir()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(list_files(&elsewhere), Vec::<PathBuf>::new());
}

#[tokio::test]
async fn a_failed_move_back_keeps_what_the_per_user_folder_held() {
    let pc = Pc::open(ids::DIRECTOR).await;
    let per_user_dir = pc.state.cfg.per_user_dir.clone().unwrap();
    let backups = per_user_dir.join("backups");
    fs::create_dir_all(&backups).unwrap();
    fs::write(backups.join("bia-20261201.db"), "earlier backup").unwrap();
    // A folder in the place of the choice file makes the last step of the move fail.
    fs::create_dir(pc.per_user_root.path().join("BiaManager-data-dir.txt")).unwrap();
    let (status, _) = pc.move_to(&per_user_dir).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(list_files(&per_user_dir), std::slice::from_ref(&backups));
    assert_eq!(list_files(&backups), [backups.join("bia-20261201.db")]);
}

#[tokio::test]
async fn each_move_is_in_the_activity_log() {
    let pc = Pc::open(ids::DIRECTOR).await;
    pc.move_to(&pc.new_dir()).await;
    let (actor, description): (String, String) = pc
        .state
        .db
        .call(|conn| {
            Ok(conn.query_row(
                "SELECT actor_id, description FROM audit_log WHERE record_id = 'data_dir'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(actor, ids::DIRECTOR);
    assert!(description.contains(pc.new_dir().to_str().unwrap()));
}

#[tokio::test]
async fn a_folder_that_cannot_hold_the_data_changes_nothing() {
    let pc = Pc::open(ids::DIRECTOR).await;
    let taken = pc.other_disk.path().join("taken");
    fs::create_dir(&taken).unwrap();
    fs::write(taken.join("bia.db"), "another club").unwrap();
    let file = pc.other_disk.path().join("file.txt");
    fs::write(&file, "not a folder").unwrap();
    for dir in [
        PathBuf::from("BiaManager"),
        PathBuf::from(r"\\nas\club"),
        pc.first_dir.path().to_owned(),
        pc.first_dir.path().join("inside/deeper"),
        taken.clone(),
        file.join("below-a-file"),
        pc.other_disk.path().to_owned(),
    ] {
        let (status, body) = pc.move_to(&dir).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{}: {body}", dir.display());
    }
    assert_eq!(pc.find_choice(), None);
    assert_eq!(&*pc.state.data_dir.current(), pc.first_dir.path());
    assert_eq!(fs::read(taken.join("bia.db")).unwrap(), b"another club");
    assert!(pc.first_dir.path().join("bia.db").is_file());
}

#[tokio::test]
async fn a_move_whose_choice_cannot_be_saved_is_undone_and_can_be_tried_again() {
    let mut pc = Pc::open(ids::DIRECTOR).await;
    let not_there_yet = pc.other_disk.path().join("per-user");
    pc.set_per_user_dir(Some(not_there_yet.join("BiaManager")));
    let (failed, _) = pc.move_to(&pc.new_dir()).await;
    let is_anything_left = pc.new_dir().exists();
    pc.rename_club("Quán vẫn ở chỗ cũ").await;
    let old_name = club_name_in(&pc.first_dir.path().join("bia.db"));
    fs::create_dir(&not_there_yet).unwrap();
    let (retried, body) = pc.move_to(&pc.new_dir()).await;
    assert_eq!(failed, StatusCode::BAD_REQUEST);
    assert!(!is_anything_left);
    assert_eq!(old_name, "Quán vẫn ở chỗ cũ");
    assert_eq!(retried, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn a_program_started_with_a_data_folder_argument_keeps_that_folder() {
    let mut pc = Pc::open(ids::DIRECTOR).await;
    let can_move_before = pc.info().await.can_move_data;
    pc.set_per_user_dir(None);
    let (status, _) = pc.move_to(&pc.new_dir()).await;
    assert!(can_move_before);
    assert!(!pc.info().await.can_move_data);
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(!pc.new_dir().exists());
}

#[tokio::test]
async fn the_club_settings_permission_alone_cannot_move_the_data() {
    let pc = Pc::open(ids::CASHIER).await;
    pc.state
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
    let (status, _) = pc.move_to(&pc.new_dir()).await;
    assert!(!pc.info().await.can_move_data);
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(!pc.new_dir().exists());
}
