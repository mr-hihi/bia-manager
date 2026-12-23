use axum::body::{Body, to_bytes};
use axum::extract::connect_info::MockConnectInfo;
use axum::http::header::{AUTHORIZATION, HOST};
use axum::http::{Method, Request, StatusCode};
use bia_core::catalog::ClubSettings;
use bia_core::sync::{PullResponse, paths};
use bia_core::testkit::ids;
use bia_server::app::test_support::open_state_with_token;
use bia_server::app::{AppState, router};
use bia_server::store::{catalog, ops};
use rusqlite::Connection;
use std::net::SocketAddr;
use tempfile::TempDir;
use tower::ServiceExt;

struct Pc {
    dir: TempDir,
    state: AppState,
    token: String,
}

impl Pc {
    async fn open(staff_id: &'static str, club_name: &'static str) -> Pc {
        let (dir, state, token) = open_state_with_token(staff_id).await;
        state
            .db
            .call(move |conn| {
                catalog::save_club(
                    conn,
                    &ClubSettings {
                        name: club_name.to_owned(),
                        ..ClubSettings::default()
                    },
                )
            })
            .await
            .unwrap();
        Pc { dir, state, token }
    }

    async fn send(&self, method: Method, path: &str, body: Vec<u8>) -> (StatusCode, Vec<u8>) {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(HOST, "localhost")
            .header(AUTHORIZATION, format!("Bearer {}", self.token))
            .body(Body::from(body))
            .unwrap();
        let app = router(self.state.clone())
            .layer(MockConnectInfo(SocketAddr::from(([127, 0, 0, 1], 50_000))));
        let response = app.oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, bytes.to_vec())
    }

    async fn export(&self) -> Vec<u8> {
        let (status, file) = self.send(Method::GET, paths::DATA_EXPORT, Vec::new()).await;
        assert_eq!(status, StatusCode::OK);
        file
    }

    async fn stored_club(&self) -> String {
        self.state
            .db
            .call(|conn| Ok(catalog::find_club(conn)?.name))
            .await
            .unwrap()
    }

    fn file_with(&self, sql: &str) -> Vec<u8> {
        let path = self.dir.path().join("made-by-hand.db");
        Connection::open(&path).unwrap().execute_batch(sql).unwrap();
        std::fs::read(path).unwrap()
    }
}

#[tokio::test]
async fn an_exported_file_replaces_the_data_of_another_pc() {
    let old_pc = Pc::open(ids::DIRECTOR, "Quán cũ").await;
    let new_pc = Pc::open(ids::DIRECTOR, "Quán mới").await;
    let file = old_pc.export().await;
    let (status, _) = new_pc.send(Method::PUT, paths::DATA_IMPORT, file).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(new_pc.stored_club().await, "Quán cũ");
    assert_eq!(new_pc.state.catalog.read().await.club.name, "Quán cũ");
}

#[tokio::test]
async fn an_import_keeps_a_copy_of_the_replaced_data() {
    let pc = Pc::open(ids::DIRECTOR, "Quán").await;
    let file = pc.export().await;
    pc.send(Method::PUT, paths::DATA_IMPORT, file).await;
    let kept: Vec<_> = std::fs::read_dir(pc.dir.path().join("backups"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(kept.len(), 1);
    let copy = Connection::open(&kept[0]).unwrap();
    assert_eq!(catalog::find_club(&copy).unwrap().name, "Quán");
}

#[tokio::test]
async fn everyone_signs_in_again_after_an_import() {
    let pc = Pc::open(ids::DIRECTOR, "Quán").await;
    let file = pc.export().await;
    pc.send(Method::PUT, paths::DATA_IMPORT, file).await;
    let (status, _) = pc.send(Method::GET, paths::ME, Vec::new()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn an_import_changes_the_data_id_so_phones_reload_everything() {
    let pc = Pc::open(ids::DIRECTOR, "Quán").await;
    let (_, before) = pc
        .send(Method::GET, "/api/sync/pull?after=0", Vec::new())
        .await;
    let before: PullResponse = serde_json::from_slice(&before).unwrap();
    let file = pc.export().await;
    pc.send(Method::PUT, paths::DATA_IMPORT, file).await;
    let after = pc
        .state
        .db
        .call(|conn| {
            ops::last_seq(conn)?;
            bia_server::data_transfer::find_data_id(conn)
        })
        .await
        .unwrap();
    assert_eq!(before.data_id, "");
    assert_ne!(after, "");
}

#[tokio::test]
async fn a_file_that_is_not_an_export_changes_nothing() {
    let pc = Pc::open(ids::DIRECTOR, "Quán").await;
    let files = [
        b"not a database".to_vec(),
        Vec::new(),
        pc.file_with("CREATE TABLE notes (id INTEGER); PRAGMA user_version = 5;"),
    ];
    for file in files {
        let (status, _) = pc.send(Method::PUT, paths::DATA_IMPORT, file).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    assert_eq!(pc.stored_club().await, "Quán");
}

#[tokio::test]
async fn a_file_with_a_trigger_or_from_a_newer_program_is_refused() {
    let pc = Pc::open(ids::DIRECTOR, "Quán").await;
    let file = pc.export().await;
    let path = pc.dir.path().join("altered.db");
    for sql in [
        "PRAGMA user_version = 99;",
        "CREATE TRIGGER t AFTER INSERT ON ops BEGIN DELETE FROM bills; END;",
    ] {
        std::fs::write(&path, &file).unwrap();
        Connection::open(&path).unwrap().execute_batch(sql).unwrap();
        let altered = std::fs::read(&path).unwrap();
        let (status, _) = pc.send(Method::PUT, paths::DATA_IMPORT, altered).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{sql}");
    }
}

#[tokio::test]
async fn a_file_without_a_director_keeps_the_one_who_imports_it() {
    let pc = Pc::open(ids::DIRECTOR, "Quán").await;
    let path = pc.dir.path().join("no-staff.db");
    std::fs::write(&path, pc.export().await).unwrap();
    Connection::open(&path)
        .unwrap()
        .execute_batch("PRAGMA foreign_keys = OFF; DELETE FROM staff;")
        .unwrap();
    let (status, _) = pc
        .send(
            Method::PUT,
            paths::DATA_IMPORT,
            std::fs::read(&path).unwrap(),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let staff: Vec<String> = pc
        .state
        .db
        .call(|conn| {
            Ok(conn
                .prepare("SELECT id FROM staff")?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?)
        })
        .await
        .unwrap();
    assert_eq!(staff, [ids::DIRECTOR]);
}

#[tokio::test]
async fn the_download_link_of_the_pc_never_comes_from_the_file() {
    let pc = Pc::open(ids::DIRECTOR, "Quán").await;
    let path = pc.dir.path().join("other-link.db");
    std::fs::write(&path, pc.export().await).unwrap();
    Connection::open(&path)
        .unwrap()
        .execute_batch(r#"INSERT INTO meta VALUES ('update_url', '"https://example.com/x.exe"')"#)
        .unwrap();
    let file = std::fs::read(&path).unwrap();
    let (status, _) = pc.send(Method::PUT, paths::DATA_IMPORT, file).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let link = pc
        .state
        .db
        .call(|conn| catalog::find_meta(conn, "update_url"))
        .await;
    assert_eq!(link, Ok(None));
}

#[tokio::test]
async fn a_file_whose_schema_was_altered_is_refused() {
    let pc = Pc::open(ids::DIRECTOR, "Quán").await;
    let path = pc.dir.path().join("schema.db");
    std::fs::write(&path, pc.export().await).unwrap();
    Connection::open(&path)
        .unwrap()
        .execute_batch("CREATE TABLE extra (id INTEGER);")
        .unwrap();
    let file = std::fs::read(&path).unwrap();
    let (status, _) = pc.send(Method::PUT, paths::DATA_IMPORT, file).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn only_the_director_exports_and_imports() {
    let pc = Pc::open(ids::CASHIER, "Quán").await;
    let (export, _) = pc.send(Method::GET, paths::DATA_EXPORT, Vec::new()).await;
    let (import, _) = pc.send(Method::PUT, paths::DATA_IMPORT, Vec::new()).await;
    assert_eq!([export, import], [StatusCode::FORBIDDEN; 2]);
}
