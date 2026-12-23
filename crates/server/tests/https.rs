use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::sync::Arc;

use axum_server::Handle;
use axum_server::tls_rustls::RustlsConfig;
use bia_server::app::test_support::{LAN_IP, open_seeded_state};
use bia_server::app::{AppState, rustls_config, serve_https};
use bia_server::lan::apply_lan_ips;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, RootCertStore};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

struct HttpsServer {
    _dir: TempDir,
    addr: SocketAddr,
    ca_der: Vec<u8>,
    state: AppState,
    rustls: RustlsConfig,
}

struct HttpsReply {
    status_line: String,
    body: String,
}

async fn start_https_server() -> HttpsServer {
    let (dir, state) = open_seeded_state().await;
    let tls = state.lan.current().tls.clone().unwrap();
    let rustls = rustls_config(&tls).await.unwrap();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(serve_https(
        state.clone(),
        listener,
        Handle::new(),
        rustls.clone(),
    ));
    HttpsServer {
        _dir: dir,
        addr,
        ca_der: tls.ca.cert_der.clone(),
        state,
        rustls,
    }
}

// The server is built on ring because aws-lc-rs needs NASM for the Windows build.
#[allow(deprecated)]
fn client_trusting(ca_der: &[u8]) -> TlsConnector {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from(ca_der.to_vec())).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    TlsConnector::from(Arc::new(config))
}

async fn connect_over_https(
    server: &HttpsServer,
    server_ip: Ipv4Addr,
) -> std::io::Result<tokio_rustls::client::TlsStream<TcpStream>> {
    let stream = TcpStream::connect(server.addr).await.unwrap();
    let server_name = ServerName::IpAddress(server_ip.into());
    client_trusting(&server.ca_der)
        .connect(server_name, stream)
        .await
}

async fn send_over_https(server: &HttpsServer, server_ip: Ipv4Addr, request: String) -> HttpsReply {
    let mut tls = connect_over_https(server, server_ip).await.unwrap();
    tls.write_all(request.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    tls.read_to_end(&mut response).await.ok();
    let text = String::from_utf8_lossy(&response).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    HttpsReply {
        status_line: head.lines().next().unwrap_or_default().to_owned(),
        body: body.to_owned(),
    }
}

async fn set_up_director_over_https() -> (HttpsReply, Value) {
    let server = start_https_server().await;
    let body =
        json!({ "name": "Chủ quán", "account": "chuquan", "password": "viet1234" }).to_string();
    let request = format!(
        "POST /api/auth/setup HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        server.addr.port(),
        body.len()
    );
    let reply = send_over_https(&server, Ipv4Addr::LOCALHOST, request).await;
    let json = serde_json::from_str(&reply.body).unwrap_or(Value::Null);
    (reply, json)
}

async fn get_over_https(path: &str, host: &str, server_ip: Ipv4Addr) -> HttpsReply {
    let server = start_https_server().await;
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    send_over_https(&server, server_ip, request).await
}

#[tokio::test]
async fn director_setup_over_https_knows_the_client_address_and_answers_a_token() {
    let (reply, json) = set_up_director_over_https().await;
    assert_eq!(reply.status_line, "HTTP/1.1 200 OK");
    assert!(
        json["token"]
            .as_str()
            .is_some_and(|token| !token.is_empty())
    );
}

#[tokio::test]
async fn the_https_listener_serves_the_web_app_to_a_lan_host_without_redirect() {
    let reply = get_over_https("/sales", "192.168.1.15:8687", Ipv4Addr::LOCALHOST).await;
    assert_eq!(reply.status_line, "HTTP/1.1 200 OK");
    assert!(reply.body.starts_with("<!doctype html>"));
}

#[tokio::test]
async fn a_client_trusting_the_ca_reaches_the_server_by_its_lan_ip() {
    let reply = get_over_https("/api/health", "192.168.1.15:8687", LAN_IP).await;
    assert_eq!(reply.status_line, "HTTP/1.1 200 OK");
}

#[tokio::test]
async fn a_new_lan_ip_gets_a_certificate_without_restarting_the_server() {
    let server = start_https_server().await;
    let moved_ip = Ipv4Addr::new(192, 168, 1, 40);
    let before = connect_over_https(&server, moved_ip).await.is_ok();
    let changed = apply_lan_ips(&server.state, Some(&server.rustls), vec![moved_ip])
        .await
        .unwrap();
    let after = connect_over_https(&server, moved_ip).await.is_ok();
    assert_eq!((before, changed, after), (false, true, true));
}
