use std::fs;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use axum::routing::{get, post};
use axum::{Json, Router, middleware};
use axum_server::Handle;
use axum_server::tls_rustls::RustlsConfig;
use bia_core::catalog::Catalog;
use bia_core::state::{HOT_WINDOW_HOURS, SalesState};
use bia_core::sync::{HealthReply, paths};
use tokio::sync::{Mutex, RwLock};
use tokio::time::{Instant, sleep};
use tower_http::trace::TraceLayer;

use crate::auth::LoginLimiter;
use crate::config::{Config, LanMode};
use crate::data_dir::LiveDataDir;
use crate::db::Db;
use crate::error::{ApiError, ApiResult};
use crate::events::{self, EventHub};
use crate::hostguard::{HttpsRedirect, host_guard, redirect_lan_to_https};
use crate::lan::{self, LanView, LiveLan};
use crate::software_update::{self, Updater};
use crate::tls::{self, ServerTls};
use crate::{assets, backup, clock, inventory, launcher, logging, net, routes, seed, store, sync};

pub(crate) const DB_FILE_NAME: &str = "bia.db";
pub(crate) const LOG_DIR_NAME: &str = "logs";
const SHUTDOWN_GRACE: Duration = Duration::from_secs(5);
const PORT_RELEASE_TIMEOUT: Duration = Duration::from_secs(10);
const PORT_RETRY_INTERVAL: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AfterStop {
    Exit,
    StartNewVersion,
}

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub catalog: Arc<RwLock<Catalog>>,
    pub sales: Arc<Mutex<SalesState>>,
    pub events: EventHub,
    pub cfg: Arc<Config>,
    pub data_dir: LiveDataDir,
    pub lan: LiveLan,
    pub login_limiter: LoginLimiter,
    pub updater: Updater,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route(paths::HEALTH, get(health))
        .route(paths::CATALOG, get(sync::catalog))
        .route(paths::EVENTS, get(events::stream_events))
        .route(paths::PUSH, post(sync::push))
        .route(paths::PULL, get(sync::pull))
        .route(paths::SNAPSHOT, get(sync::snapshot))
        .route(paths::SYNC_ISSUES, get(sync::list_issues))
        .merge(routes::api_routes())
        .fallback(assets::serve_asset)
        .layer(middleware::from_fn_with_state(
            state.lan.clone(),
            host_guard,
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

pub fn http_router(state: AppState) -> Router {
    let redirect = HttpsRedirect {
        lan: state.lan.clone(),
        https_port: state.cfg.https_port,
    };
    let lan_mode = state.cfg.lan_mode;
    let app = router(state);
    match lan_mode {
        LanMode::Https => app.layer(middleware::from_fn_with_state(
            redirect,
            redirect_lan_to_https,
        )),
        LanMode::Http => app,
    }
}

async fn health() -> Json<HealthReply> {
    Json(HealthReply {
        ok: true,
        server_now: clock::now(),
    })
}

// Hyper drops the handler of a client that hangs up, yet a `Db::call` already queued still commits:
// work that commits and then changes `AppState` runs in its own task so the two cannot part.
pub async fn run_to_completion<T: Send + 'static>(
    work: impl Future<Output = ApiResult<T>> + Send + 'static,
) -> ApiResult<T> {
    tokio::spawn(work).await.map_err(ApiError::internal)?
}

pub async fn run(cfg: Config) -> anyhow::Result<()> {
    let log_dir = cfg.data_dir.join(LOG_DIR_NAME);
    fs::create_dir_all(&log_dir)
        .with_context(|| format!("Cannot create the data folder {}", cfg.data_dir.display()))?;
    let _log_guard = logging::init(&log_dir)?;
    let http_port = cfg.http_port;
    let result = match serve_app(cfg).await {
        Ok(AfterStop::Exit) => Ok(()),
        Ok(AfterStop::StartNewVersion) => start_new_version(http_port).await,
        Err(error) => Err(error),
    };
    if let Err(error) = &result {
        tracing::error!("The program stops with an error: {error:#}");
    }
    result
}

async fn start_new_version(http_port: u16) -> anyhow::Result<()> {
    let exe = std::env::current_exe().context("Cannot find the program file")?;
    let args = software_update::restart_args(std::env::args_os().skip(1));
    tokio::task::spawn_blocking(move || software_update::start_or_roll_back(&exe, &args, http_port))
        .await?
        .context("Cannot start the program again after the update")
}

async fn serve_app(cfg: Config) -> anyhow::Result<AfterStop> {
    tracing::info!("Data folder {}", cfg.data_dir.display());
    let lan_ips = net::lan_ipv4();
    let state = open_state(cfg, &lan_ips).await?;
    if seed::seed_on_first_start(&state).await? {
        tracing::info!("Loaded the shop configuration on first start");
    }
    if inventory::ensure_opening_on_start(&state).await? {
        tracing::info!("Recorded the opening stock");
    }
    let http_listener = bind_port_once_free(state.cfg.http_port).await?;
    let https = match state.lan.current().tls.clone() {
        Some(tls) => Some((
            bind_port_once_free(state.cfg.https_port).await?,
            rustls_config(&tls).await?,
        )),
        None => None,
    };
    log_addresses(&state.cfg, &lan_ips);
    if state.cfg.open_browser
        && let Err(error) = launcher::open_ui(&state.cfg)
    {
        tracing::warn!("Cannot open the app window: {error}");
    }
    let handle = Handle::new();
    let stopping = tokio::spawn(stop_when_asked(
        handle.clone(),
        state.events.clone(),
        state.updater.clone(),
    ));
    tokio::spawn(lan::watch_lan(
        state.clone(),
        https.as_ref().map(|(_, rustls)| rustls.clone()),
    ));
    tokio::spawn(backup::run_daily_maintenance(state.clone()));
    let http = serve_http(state.clone(), http_listener, handle.clone());
    match https {
        Some((listener, rustls)) => {
            tokio::try_join!(http, serve_https(state, listener, handle, rustls)).map(drop)
        }
        None => http.await,
    }?;
    tracing::info!("Server stopped");
    Ok(stopping.await?)
}

pub async fn serve_http(
    state: AppState,
    listener: TcpListener,
    handle: Handle<SocketAddr>,
) -> anyhow::Result<()> {
    axum_server::from_tcp(listener)?
        .handle(handle)
        .serve(http_router(state).into_make_service_with_connect_info::<SocketAddr>())
        .await
        .context("The HTTP server stopped with an error")
}

pub async fn rustls_config(tls: &ServerTls) -> anyhow::Result<RustlsConfig> {
    RustlsConfig::from_pem(
        tls.leaf.cert_pem.clone().into_bytes(),
        tls.leaf.key_pem.clone().into_bytes(),
    )
    .await
    .context("Cannot load the server certificate")
}

pub async fn serve_https(
    state: AppState,
    listener: TcpListener,
    handle: Handle<SocketAddr>,
    rustls: RustlsConfig,
) -> anyhow::Result<()> {
    axum_server::from_tcp_rustls(listener, rustls)?
        .handle(handle)
        .serve(router(state).into_make_service_with_connect_info::<SocketAddr>())
        .await
        .context("The HTTPS server stopped with an error")
}

pub(crate) fn bind_port(port: u16) -> anyhow::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))
        .with_context(|| format!("Cannot listen on port {port}"))
}

// After an update the sockets of the version that just stopped can hold the port for a moment.
async fn bind_port_once_free(port: u16) -> anyhow::Result<TcpListener> {
    let deadline = Instant::now() + PORT_RELEASE_TIMEOUT;
    loop {
        match bind_port(port) {
            Err(_) if Instant::now() < deadline => sleep(PORT_RETRY_INTERVAL).await,
            bound => return bound,
        }
    }
}

async fn stop_when_asked(
    handle: Handle<SocketAddr>,
    events: EventHub,
    updater: Updater,
) -> AfterStop {
    let after_stop = tokio::select! {
        () = shutdown_signal() => AfterStop::Exit,
        () = updater.wait_for_restart_request() => AfterStop::StartNewVersion,
    };
    events.close();
    handle.graceful_shutdown(Some(SHUTDOWN_GRACE));
    after_stop
}

pub async fn open_state(cfg: Config, lan_ips: &[Ipv4Addr]) -> anyhow::Result<AppState> {
    let tls = open_tls(&cfg, lan_ips)?;
    let db = Db::open(&cfg.data_dir.join(DB_FILE_NAME))?;
    let catalog = db.call(|conn| store::catalog::load(conn)).await?;
    let hot_since = clock::now().minus_hours(HOT_WINDOW_HOURS);
    let sales = db
        .call(move |conn| store::sales::load_hot(conn, hot_since))
        .await?;
    tracing::info!(
        "Loaded {} open or recent sessions and {} bills",
        sales.sessions.len(),
        sales.bills.len()
    );
    Ok(AppState {
        db,
        catalog: Arc::new(RwLock::new(catalog)),
        sales: Arc::new(Mutex::new(sales)),
        events: EventHub::default(),
        data_dir: LiveDataDir::new(cfg.data_dir.clone()),
        cfg: Arc::new(cfg),
        lan: LiveLan::new(LanView::new(lan_ips.to_vec(), tls)),
        login_limiter: LoginLimiter::default(),
        updater: Updater::default(),
    })
}

fn open_tls(cfg: &Config, lan_ips: &[Ipv4Addr]) -> anyhow::Result<Option<Arc<ServerTls>>> {
    if cfg.lan_mode == LanMode::Http {
        return Ok(None);
    }
    let server_tls = tls::ensure_server_tls(&cfg.data_dir.join(tls::TLS_DIR_NAME), lan_ips)?;
    if server_tls.leaf.ip_changed {
        tracing::warn!("The LAN IP changed since the last start; phones must scan the new QR code");
    }
    Ok(Some(Arc::new(server_tls)))
}

pub(crate) fn log_addresses(cfg: &Config, lan_ips: &[Ipv4Addr]) {
    tracing::info!("Listening on http://localhost:{}", cfg.http_port);
    for ip in lan_ips {
        let hostname = ip.to_string();
        tracing::info!("Reachable on the LAN at {}", cfg.app_url(&hostname));
        if let Some(setup_url) = cfg.setup_url(&hostname) {
            tracing::info!("Phones install the certificate from {setup_url}");
        }
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::error!("Cannot listen for Ctrl-C: {error}");
            std::future::pending::<()>().await;
        }
    };
    tokio::select! {
        () = ctrl_c => {}
        () = terminate_signal() => {}
    }
    tracing::info!("Shutting down");
}

#[cfg(unix)]
async fn terminate_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    match signal(SignalKind::terminate()) {
        Ok(mut terminate) => {
            terminate.recv().await;
        }
        Err(error) => {
            tracing::error!("Cannot listen for SIGTERM: {error}");
            std::future::pending::<()>().await;
        }
    }
}

#[cfg(not(unix))]
async fn terminate_signal() {
    std::future::pending::<()>().await;
}

#[cfg(any(test, feature = "testkit"))]
pub mod test_support {
    use std::net::{Ipv4Addr, SocketAddr};

    use axum::body::{Body, to_bytes};
    use axum::extract::connect_info::MockConnectInfo;
    use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, HOST};
    use axum::http::{Method, Request, StatusCode};
    use serde_json::Value;
    use tempfile::TempDir;
    use tower::ServiceExt;

    use bia_core::ids::Id;
    use bia_core::testkit::sample_catalog;

    use super::{AppState, open_state, router};
    use crate::config::{Config, LanMode};
    use crate::seed::seed_on_first_start;
    use crate::store::staff;
    use crate::store::test_db::seed_staff;

    pub const LAN_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 15);

    pub async fn open_test_state() -> (TempDir, AppState) {
        open_test_state_with_lan_mode(LanMode::Https).await
    }

    pub async fn open_test_state_with_lan_mode(lan_mode: LanMode) -> (TempDir, AppState) {
        let dir = tempfile::tempdir().unwrap();
        let cfg = Config {
            data_dir: dir.path().to_path_buf(),
            per_user_dir: Some(dir.path().join("BiaManager")),
            http_port: 8686,
            https_port: 8687,
            lan_mode,
            open_browser: false,
        };
        let state = open_state(cfg, &[LAN_IP]).await.unwrap();
        (dir, state)
    }

    pub async fn open_seeded_state() -> (TempDir, AppState) {
        let (dir, state) = open_test_state().await;
        seed_on_first_start(&state).await.unwrap();
        (dir, state)
    }

    pub async fn open_state_with_token(staff_id: &'static str) -> (TempDir, AppState, String) {
        open_state_with_token_in(LanMode::Https, staff_id).await
    }

    pub async fn open_state_with_token_in(
        lan_mode: LanMode,
        staff_id: &'static str,
    ) -> (TempDir, AppState, String) {
        let (dir, state) = open_test_state_with_lan_mode(lan_mode).await;
        let token = state
            .db
            .call(move |conn| {
                seed_staff(conn, &sample_catalog());
                let tx = conn.transaction()?;
                let token = staff::issue_token(&tx, &Id::from(staff_id), None, 30)?;
                tx.commit()?;
                Ok(token)
            })
            .await
            .unwrap();
        (dir, state, token)
    }

    pub async fn send(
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
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::header::HOST;
    use axum::http::{Request, StatusCode};
    use std::time::Duration;

    use bia_core::ids::UtcMs;
    use serde_json::Value;
    use tokio::sync::oneshot;
    use tokio::time::timeout;
    use tower::ServiceExt;

    use axum::http::Uri;
    use axum::http::header::{CONTENT_TYPE, LOCATION};

    use super::test_support::{open_test_state, open_test_state_with_lan_mode};
    use super::*;
    use crate::error::codes;

    const LAN_HOST: &str = "192.168.1.15:8686";
    const MOVED_LAN_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 40);
    const MOVED_LAN_HOST: &str = "192.168.1.40:8686";

    struct HttpReply {
        status: StatusCode,
        location: Option<String>,
        content_type: Option<String>,
        body: Vec<u8>,
    }

    async fn send_http_get(lan_mode: LanMode, path: &str, host: &str) -> HttpReply {
        let (_dir, state) = open_test_state_with_lan_mode(lan_mode).await;
        let request = Request::builder()
            .uri(path)
            .header(HOST, host)
            .body(Body::empty())
            .unwrap();
        let response = http_router(state).oneshot(request).await.unwrap();
        let header_text = |name| {
            response
                .headers()
                .get(name)
                .and_then(|value: &axum::http::HeaderValue| value.to_str().ok())
                .map(str::to_owned)
        };
        let (status, location, content_type) = (
            response.status(),
            header_text(LOCATION),
            header_text(CONTENT_TYPE),
        );
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        HttpReply {
            status,
            location,
            content_type,
            body: body.to_vec(),
        }
    }

    async fn index_html() -> Vec<u8> {
        let response = assets::serve_asset(Uri::from_static("/")).await;
        to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec()
    }

    fn is_ca_der(body: &[u8]) -> bool {
        x509_parser::parse_x509_certificate(body).is_ok_and(|(_, cert)| {
            cert.basic_constraints()
                .ok()
                .flatten()
                .is_some_and(|constraints| constraints.value.ca)
        })
    }

    fn text_of(body: &[u8]) -> String {
        String::from_utf8_lossy(body).into_owned()
    }

    async fn send_get(path: &str, host: &str) -> (StatusCode, Vec<u8>) {
        let (_dir, state) = open_test_state().await;
        let request = Request::builder()
            .uri(path)
            .header(HOST, host)
            .body(Body::empty())
            .unwrap();
        let response = router(state).oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, body.to_vec())
    }

    async fn status_of(app: &Router, path: &str, host: &str) -> (StatusCode, Option<String>) {
        let request = Request::builder()
            .uri(path)
            .header(HOST, host)
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let location = response
            .headers()
            .get(LOCATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        (response.status(), location)
    }

    fn move_the_lan_ip(state: &AppState) {
        let tls = state.lan.current().tls.clone();
        state.lan.replace(LanView::new(vec![MOVED_LAN_IP], tls));
    }

    async fn router_replies_before_and_after_the_lan_ip_moves()
    -> ((StatusCode, Option<String>), (StatusCode, Option<String>)) {
        let (_dir, state) = open_test_state().await;
        let app = router(state.clone());
        let before = status_of(&app, "/api/health", MOVED_LAN_HOST).await;
        move_the_lan_ip(&state);
        (before, status_of(&app, "/api/health", MOVED_LAN_HOST).await)
    }

    async fn http_router_replies_before_and_after_the_lan_ip_moves()
    -> ((StatusCode, Option<String>), (StatusCode, Option<String>)) {
        let (_dir, state) = open_test_state().await;
        let app = http_router(state.clone());
        let before = status_of(&app, "/sales", MOVED_LAN_HOST).await;
        move_the_lan_ip(&state);
        (before, status_of(&app, "/sales", MOVED_LAN_HOST).await)
    }

    async fn opened_state_parts() -> (bool, Catalog, Vec<String>) {
        let (dir, state) = open_test_state().await;
        let catalog = state.catalog.read().await.clone();
        let hosts = state.lan.current().hosts.clone();
        (dir.path().join(DB_FILE_NAME).is_file(), catalog, hosts)
    }

    async fn health_reply(host: &str) -> (StatusCode, Value) {
        let (status, body) = send_get("/api/health", host).await;
        (status, serde_json::from_slice(&body).unwrap())
    }

    async fn health_between_two_clock_reads() -> (UtcMs, Value, UtcMs) {
        let before = clock::now();
        let (_, reply) = health_reply("127.0.0.1:8686").await;
        (before, reply, clock::now())
    }

    async fn value_of_work_whose_caller_was_dropped() -> i32 {
        let (release, released) = oneshot::channel::<()>();
        let (finish, finished) = oneshot::channel();
        let mut caller = Box::pin(run_to_completion(async move {
            released.await.ok();
            finish.send(42).ok();
            Ok(())
        }));
        let caller_result = timeout(Duration::from_millis(20), &mut caller).await;
        assert!(caller_result.is_err());
        drop(caller);
        release.send(()).unwrap();
        finished.await.unwrap()
    }

    async fn error_code_of_work_that_panics() -> &'static str {
        run_to_completion::<()>(async { panic!("probe panic") })
            .await
            .unwrap_err()
            .code
    }

    #[tokio::test]
    async fn health_answers_ok_with_the_server_time() {
        let (before, reply, after) = health_between_two_clock_reads().await;
        assert_eq!(reply["ok"], Value::Bool(true));
        assert!(
            reply["server_now"]
                .as_i64()
                .is_some_and(|now| before.0 <= now && now <= after.0)
        );
    }

    #[tokio::test]
    async fn health_answers_on_a_lan_ip_host() {
        assert_eq!(health_reply("192.168.1.15:8686").await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn the_router_rejects_an_unknown_host() {
        assert_eq!(
            send_get("/api/health", "evil.example:8686").await.0,
            StatusCode::MISDIRECTED_REQUEST
        );
    }

    #[tokio::test]
    async fn the_router_accepts_a_new_lan_host_once_the_lan_ip_moves() {
        let (before, after) = router_replies_before_and_after_the_lan_ip_moves().await;
        assert_eq!(before.0, StatusCode::MISDIRECTED_REQUEST);
        assert_eq!(after.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn the_http_router_redirects_a_new_lan_host_once_the_lan_ip_moves() {
        let (before, after) = http_router_replies_before_and_after_the_lan_ip_moves().await;
        assert_eq!(before.0, StatusCode::MISDIRECTED_REQUEST);
        assert_eq!(
            after,
            (
                StatusCode::FOUND,
                Some(String::from("https://192.168.1.40:8687/sales"))
            )
        );
    }

    #[tokio::test]
    async fn the_router_falls_back_to_the_web_app() {
        assert_eq!(send_get("/sales", "localhost:8686").await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn a_lan_phone_on_http_is_sent_to_https_in_https_mode() {
        let reply = send_http_get(LanMode::Https, "/sales", LAN_HOST).await;
        assert_eq!(
            (reply.status, reply.location.as_deref()),
            (StatusCode::FOUND, Some("https://192.168.1.15:8687/sales"))
        );
    }

    #[tokio::test]
    async fn a_lan_phone_downloads_the_ca_certificate_over_http() {
        let reply = send_http_get(LanMode::Https, "/ca.crt", LAN_HOST).await;
        assert_eq!(
            (reply.status, reply.content_type.as_deref()),
            (StatusCode::OK, Some("application/x-x509-ca-cert"))
        );
        assert!(is_ca_der(&reply.body));
    }

    #[tokio::test]
    async fn a_lan_phone_gets_the_setup_page_over_http_linking_the_https_app() {
        let reply = send_http_get(LanMode::Https, "/setup", LAN_HOST).await;
        let page = text_of(&reply.body);
        assert_eq!(
            (reply.status, reply.content_type.as_deref()),
            (StatusCode::OK, Some("text/html; charset=utf-8"))
        );
        assert!(page.contains("href=\"https://192.168.1.15:8687/\""));
        assert!(page.contains("href=\"/ca.crt\""));
        assert!(page.contains("SHA-256"));
        assert!(page.contains("Kết nối điện thoại"));
        assert!(!page.contains("{{app_url}}"));
    }

    #[tokio::test]
    async fn the_pc_on_loopback_gets_the_web_app_over_http_in_https_mode() {
        let reply = send_http_get(LanMode::Https, "/sales", "localhost:8686").await;
        assert_eq!((reply.status, reply.location), (StatusCode::OK, None));
        assert_eq!(reply.body, index_html().await);
    }

    #[tokio::test]
    async fn http_mode_serves_the_web_app_to_a_lan_phone() {
        let reply = send_http_get(LanMode::Http, "/sales", LAN_HOST).await;
        assert_eq!((reply.status, reply.location), (StatusCode::OK, None));
        assert_eq!(reply.body, index_html().await);
    }

    #[tokio::test]
    async fn http_mode_has_no_certificate_to_download() {
        assert_eq!(
            send_http_get(LanMode::Http, "/ca.crt", LAN_HOST)
                .await
                .status,
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn work_run_to_completion_finishes_after_its_caller_is_dropped() {
        assert_eq!(value_of_work_whose_caller_was_dropped().await, 42);
    }

    #[tokio::test]
    async fn work_that_panics_answers_an_internal_error() {
        assert_eq!(error_code_of_work_that_panics().await, codes::INTERNAL);
    }

    async fn after_stop_of_a_requested_restart() -> AfterStop {
        let updater = Updater::default();
        updater.request_restart();
        stop_when_asked(Handle::new(), EventHub::default(), updater).await
    }

    async fn is_port_bound_after_its_holder_leaves() -> bool {
        let holder = bind_port(0).unwrap();
        let port = holder.local_addr().unwrap().port();
        let binding = tokio::spawn(bind_port_once_free(port));
        sleep(Duration::from_millis(50)).await;
        drop(holder);
        binding.await.unwrap().is_ok()
    }

    #[tokio::test]
    async fn a_requested_restart_stops_the_server_to_start_the_new_version() {
        assert_eq!(
            after_stop_of_a_requested_restart().await,
            AfterStop::StartNewVersion
        );
    }

    #[tokio::test]
    async fn a_port_still_held_by_the_previous_version_is_waited_for() {
        assert!(is_port_bound_after_its_holder_leaves().await);
    }

    #[tokio::test]
    async fn open_state_creates_the_database_and_loads_an_empty_catalog() {
        assert_eq!(
            opened_state_parts().await,
            (
                true,
                Catalog::default(),
                vec![
                    String::from("localhost"),
                    String::from("127.0.0.1"),
                    String::from("[::1]"),
                    String::from("192.168.1.15"),
                ]
            )
        );
    }
}
