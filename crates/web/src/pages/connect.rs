use bia_core::perm;
use bia_core::sync::{ConnectInfo, paths};
use leptos::prelude::*;

use crate::api::use_api;
use crate::shell::{Banner, BannerKind, BannerMessage};
use crate::ui::RequirePerm;

#[derive(Clone, Debug, PartialEq, Eq)]
struct ConnectStep {
    title: &'static str,
    hint: &'static str,
    url: String,
    qr_svg: String,
    fingerprint: Option<String>,
}

fn list_connect_steps(info: &ConnectInfo) -> Vec<ConnectStep> {
    let open_app = |title| ConnectStep {
        title,
        hint: "Quét bằng camera điện thoại, mở liên kết rồi đăng nhập",
        url: info.app_url.clone(),
        qr_svg: info.app_qr_svg.clone(),
        fingerprint: None,
    };
    match (&info.setup_url, &info.setup_qr_svg) {
        (Some(setup_url), Some(setup_qr_svg)) => vec![
            ConnectStep {
                title: "1. Cài chứng chỉ — làm một lần trên mỗi điện thoại",
                hint: "Quét bằng camera điện thoại, làm theo trang hướng dẫn; trước khi cài, so mã vân tay SHA-256 trên điện thoại với dãy dưới đây — khác thì không cài",
                url: setup_url.clone(),
                qr_svg: setup_qr_svg.clone(),
                fingerprint: info.ca_fingerprint.clone(),
            },
            open_app("2. Mở ứng dụng"),
        ],
        _ => vec![open_app("Mở ứng dụng")],
    }
}

fn describe_missing_lan_ip(ips: &[String]) -> BannerMessage {
    ips.is_empty().then(|| {
        (
            String::from(
                "Máy tính chưa có IP mạng LAN nên điện thoại chưa kết nối được — kiểm tra Wi-Fi hoặc dây mạng rồi mở lại ứng dụng trên máy tính",
            ),
            BannerKind::Warning,
        )
    })
}

fn describe_ip_change(is_ip_changed: bool) -> BannerMessage {
    is_ip_changed.then(|| {
        (
            String::from(
                "IP máy tính đã đổi — quét lại QR; nên đặt IP cố định cho máy tính trên router",
            ),
            BannerKind::Warning,
        )
    })
}

#[component]
pub fn ConnectPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::CAIDAT_THONGTIN>
            <ConnectPhones />
        </RequirePerm>
    }
}

#[component]
fn ConnectPhones() -> impl IntoView {
    let api = use_api();
    let connect_info =
        LocalResource::new(
            move || async move { api.get::<ConnectInfo>(paths::CONNECT_INFO).await },
        );
    view! {
        <section class="connect-page">
            <header class="page-header">
                <h1>"Kết nối điện thoại"</h1>
            </header>
            {move || match connect_info.get() {
                None => view! { <p class="empty-state">"Đang tải…"</p> }.into_any(),
                Some(Err(error)) => {
                    let message = Some((
                        format!("Không tải được thông tin kết nối: {error}"),
                        BannerKind::Error,
                    ));
                    view! { <Banner message=Signal::stored(message) /> }.into_any()
                }
                Some(Ok(info)) => view! { <ConnectSteps info /> }.into_any(),
            }}
        </section>
    }
}

#[component]
fn ConnectSteps(info: ConnectInfo) -> impl IntoView {
    let missing_lan_ip = describe_missing_lan_ip(&info.ips);
    let ip_change = describe_ip_change(info.ip_changed);
    let cards = list_connect_steps(&info)
        .into_iter()
        .map(|step| {
            let fingerprint = step.fingerprint.map(|fingerprint| {
                view! {
                    <p class="connect-fingerprint-label">"Mã vân tay SHA-256 của chứng chỉ"</p>
                    <p class="connect-fingerprint">{fingerprint}</p>
                }
            });
            view! {
                <article class="card connect-card">
                    <h2 class="section-title">{step.title}</h2>
                    <div class="connect-qr" inner_html=step.qr_svg></div>
                    <p class="connect-url">{step.url}</p>
                    <p class="connect-hint">{step.hint}</p>
                    {fingerprint}
                </article>
            }
        })
        .collect_view();
    view! {
        <Banner message=Signal::stored(missing_lan_ip) />
        <Banner message=Signal::stored(ip_change) />
        <div class="connect-steps">{cards}</div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FINGERPRINT: &str = "BA:78:16:BF";

    fn connect_info(setup_url: Option<&str>) -> ConnectInfo {
        ConnectInfo {
            app_url: String::from("https://192.168.1.15:8687/"),
            setup_url: setup_url.map(str::to_owned),
            app_qr_svg: String::from("<svg>app</svg>"),
            setup_qr_svg: setup_url.map(|_| String::from("<svg>setup</svg>")),
            ips: vec![String::from("192.168.1.15")],
            ip_changed: false,
            ca_fingerprint: setup_url.map(|_| String::from(FINGERPRINT)),
        }
    }

    fn step_parts(info: &ConnectInfo) -> Vec<(&'static str, String, String, Option<String>)> {
        list_connect_steps(info)
            .into_iter()
            .map(|step| (step.title, step.url, step.qr_svg, step.fingerprint))
            .collect()
    }

    #[test]
    fn https_mode_shows_the_certificate_step_before_opening_the_app() {
        assert_eq!(
            step_parts(&connect_info(Some("http://192.168.1.15:8686/setup"))),
            vec![
                (
                    "1. Cài chứng chỉ — làm một lần trên mỗi điện thoại",
                    String::from("http://192.168.1.15:8686/setup"),
                    String::from("<svg>setup</svg>"),
                    Some(String::from(FINGERPRINT))
                ),
                (
                    "2. Mở ứng dụng",
                    String::from("https://192.168.1.15:8687/"),
                    String::from("<svg>app</svg>"),
                    None
                ),
            ]
        );
    }

    #[test]
    fn http_mode_only_shows_how_to_open_the_app() {
        assert_eq!(
            step_parts(&connect_info(None)),
            vec![(
                "Mở ứng dụng",
                String::from("https://192.168.1.15:8687/"),
                String::from("<svg>app</svg>"),
                None
            )]
        );
    }

    #[test]
    fn a_pc_without_a_lan_ip_or_with_a_new_ip_is_warned() {
        assert_eq!(
            [
                describe_missing_lan_ip(&[]).map(|(_, kind)| kind),
                describe_missing_lan_ip(&[String::from("192.168.1.15")]).map(|(_, kind)| kind),
            ],
            [Some(BannerKind::Warning), None]
        );
        assert_eq!(
            [true, false].map(describe_ip_change),
            [
                Some((
                    String::from(
                        "IP máy tính đã đổi — quét lại QR; nên đặt IP cố định cho máy tính trên router"
                    ),
                    BannerKind::Warning
                )),
                None
            ]
        );
    }
}
