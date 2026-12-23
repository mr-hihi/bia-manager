use std::net::Ipv4Addr;

use axum::extract::{Request, State};
use axum::http::header::{HOST, LOCATION};
use axum::http::uri::PathAndQuery;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use bia_core::sync::{LOOPBACK_HOSTS, paths};

use crate::error::{ApiError, codes};
use crate::lan::LiveLan;

const LAN_HTTP_PATHS: [&str; 3] = [paths::SETUP_PAGE, paths::CA_CERT, paths::HEALTH];

#[derive(Clone)]
pub struct HttpsRedirect {
    pub lan: LiveLan,
    pub https_port: u16,
}

pub async fn redirect_lan_to_https(
    State(redirect): State<HttpsRedirect>,
    request: Request,
    next: Next,
) -> Response {
    match build_https_location(&redirect, &request) {
        Some(location) => (StatusCode::FOUND, [(LOCATION, location)]).into_response(),
        None => next.run(request).await,
    }
}

fn build_https_location(redirect: &HttpsRedirect, request: &Request) -> Option<String> {
    let hostname = hostname_of(request_host(request)?);
    let view = redirect.lan.current();
    let is_lan_host =
        !is_allowed_host(&LOOPBACK_HOSTS, hostname) && is_allowed_host(&view.hosts, hostname);
    if !is_lan_host || LAN_HTTP_PATHS.contains(&request.uri().path()) {
        return None;
    }
    let path = request
        .uri()
        .path_and_query()
        .map_or("/", PathAndQuery::as_str);
    Some(format!("https://{hostname}:{}{path}", redirect.https_port))
}

pub fn allowed_hosts(ips: &[Ipv4Addr]) -> Vec<String> {
    LOOPBACK_HOSTS
        .iter()
        .map(|host| (*host).to_owned())
        .chain(ips.iter().map(Ipv4Addr::to_string))
        .collect()
}

pub async fn host_guard(State(lan): State<LiveLan>, request: Request, next: Next) -> Response {
    let view = lan.current();
    let is_allowed = request_host(&request).is_some_and(|host| is_allowed_host(&view.hosts, host));
    if is_allowed {
        return next.run(request).await;
    }
    tracing::warn!(
        host = ?request_host(&request),
        "Rejected a request with an unknown Host header"
    );
    unknown_host_error().into_response()
}

fn request_host(request: &Request) -> Option<&str> {
    get_request_host(request.headers(), request.uri())
}

pub fn get_request_host<'a>(headers: &'a HeaderMap, uri: &'a Uri) -> Option<&'a str> {
    headers
        .get(HOST)
        .and_then(|value| value.to_str().ok())
        .or_else(|| uri.authority().map(|authority| authority.as_str()))
}

fn is_allowed_host(hosts: &[impl AsRef<str>], host: &str) -> bool {
    let hostname = hostname_of(host);
    hosts
        .iter()
        .any(|allowed| allowed.as_ref().eq_ignore_ascii_case(hostname))
}

pub fn hostname_of(host: &str) -> &str {
    if host.starts_with('[') {
        return host.find(']').map_or(host, |end| &host[..=end]);
    }
    host.split_once(':').map_or(host, |(hostname, _)| hostname)
}

fn unknown_host_error() -> ApiError {
    ApiError {
        status: StatusCode::MISDIRECTED_REQUEST,
        code: codes::UNKNOWN_HOST,
        message: String::from("Địa chỉ truy cập không hợp lệ, hãy mở app bằng mã QR trên máy tính"),
    }
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::Body;
    use axum::middleware::from_fn_with_state;
    use axum::routing::get;
    use tower::ServiceExt;

    use super::*;
    use crate::lan::LanView;

    const LAN_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 15);

    fn live_lan() -> LiveLan {
        LiveLan::new(LanView::new(vec![LAN_IP], None))
    }

    fn guarded_router() -> Router {
        Router::new()
            .route("/", get(|| async { "ok" }))
            .layer(from_fn_with_state(live_lan(), host_guard))
    }

    async fn status_for_host(host: Option<&str>) -> StatusCode {
        let mut request = Request::builder().uri("/");
        if let Some(host) = host {
            request = request.header(HOST, host);
        }
        guarded_router()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status()
    }

    async fn statuses_for_hosts(hosts: &[&str]) -> Vec<StatusCode> {
        let mut statuses = Vec::new();
        for host in hosts {
            statuses.push(status_for_host(Some(host)).await);
        }
        statuses
    }

    fn redirecting_router() -> Router {
        Router::new()
            .route("/", get(|| async { "ok" }))
            .route("/{*path}", get(|| async { "ok" }))
            .layer(from_fn_with_state(
                HttpsRedirect {
                    lan: live_lan(),
                    https_port: 8687,
                },
                redirect_lan_to_https,
            ))
    }

    async fn redirect_of(host: &str, uri: &str) -> (StatusCode, Option<String>) {
        let request = Request::builder()
            .uri(uri)
            .header(HOST, host)
            .body(Body::empty())
            .unwrap();
        let response = redirecting_router().oneshot(request).await.unwrap();
        let location = response
            .headers()
            .get(LOCATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        (response.status(), location)
    }

    async fn redirects_of(host: &str, uris: &[&str]) -> Vec<(StatusCode, Option<String>)> {
        let mut redirects = Vec::new();
        for uri in uris {
            redirects.push(redirect_of(host, uri).await);
        }
        redirects
    }

    #[tokio::test]
    async fn a_lan_host_is_sent_to_the_same_path_and_query_over_https() {
        assert_eq!(
            redirect_of("192.168.1.15:8686", "/sales?table=3").await,
            (
                StatusCode::FOUND,
                Some(String::from("https://192.168.1.15:8687/sales?table=3"))
            )
        );
        assert_eq!(
            redirect_of("192.168.1.15", "/").await,
            (
                StatusCode::FOUND,
                Some(String::from("https://192.168.1.15:8687/"))
            )
        );
    }

    #[tokio::test]
    async fn a_lan_host_reaches_the_setup_page_the_ca_and_health_over_http() {
        assert_eq!(
            redirects_of("192.168.1.15:8686", &["/setup", "/ca.crt", "/api/health"]).await,
            vec![(StatusCode::OK, None); 3]
        );
    }

    #[tokio::test]
    async fn loopback_and_unknown_hosts_are_not_redirected() {
        assert_eq!(
            [
                redirect_of("localhost:8686", "/sales").await,
                redirect_of("127.0.0.1:8686", "/sales").await,
                redirect_of("evil.example:8686", "/sales").await,
            ],
            [
                (StatusCode::OK, None),
                (StatusCode::OK, None),
                (StatusCode::OK, None)
            ]
        );
    }

    #[test]
    fn allowed_hosts_are_the_loopback_names_then_the_lan_ips() {
        assert_eq!(
            allowed_hosts(&[LAN_IP, Ipv4Addr::new(10, 0, 0, 5)]),
            vec![
                "localhost",
                "127.0.0.1",
                "[::1]",
                "192.168.1.15",
                "10.0.0.5"
            ]
        );
    }

    #[test]
    fn hostname_of_strips_any_port() {
        assert_eq!(
            [
                "127.0.0.1:8686",
                "[::1]:8686",
                "[::1]",
                "localhost",
                "192.168.1.15:8687"
            ]
            .map(hostname_of),
            ["127.0.0.1", "[::1]", "[::1]", "localhost", "192.168.1.15"]
        );
    }

    #[tokio::test]
    async fn an_unknown_host_is_rejected_with_421() {
        assert_eq!(
            status_for_host(Some("evil.example")).await,
            StatusCode::MISDIRECTED_REQUEST
        );
    }

    #[tokio::test]
    async fn a_rebinding_name_on_the_right_port_is_rejected() {
        assert_eq!(
            status_for_host(Some("evil.example:8686")).await,
            StatusCode::MISDIRECTED_REQUEST
        );
    }

    #[tokio::test]
    async fn a_request_without_host_is_rejected() {
        assert_eq!(status_for_host(None).await, StatusCode::MISDIRECTED_REQUEST);
    }

    #[tokio::test]
    async fn loopback_and_lan_hosts_with_any_port_pass() {
        assert_eq!(
            statuses_for_hosts(&[
                "127.0.0.1:8686",
                "localhost",
                "LOCALHOST:8686",
                "[::1]:8686",
                "192.168.1.15:8687",
            ])
            .await,
            vec![StatusCode::OK; 5]
        );
    }
}
