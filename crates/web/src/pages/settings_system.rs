use std::time::Duration;

use bia_core::clock::LocalClock;
use bia_core::ids::UtcMs;
use bia_core::perm;
use bia_core::sync::{HealthReply, paths};
use bia_core::system::{
    Autostart, BackupEntry, FirewallState, LatestVersion, SoftwareUpdate, SystemInfo,
};
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{ApiClient, ApiError, use_api};
use crate::app_update::reload_page;
use crate::components::data_dir::DataDirControl;
use crate::components::data_transfer::DataTransfer;
use crate::shell::{Banner, BannerKind};
use crate::sync::use_sync;
use crate::ui::{ConfirmDialog, RequirePerm, ToastKind, render_table, use_toast};

// Windows takes about 4 seconds to list its firewall rules, more on a slow or busy PC.
const SYSTEM_INFO_TIMEOUT_MS: u32 = 30_000;
// Longer than the 10 seconds the server waits for GitHub.
const VERSION_CHECK_TIMEOUT_MS: u32 = 15_000;
const NO_LAN_IP_TEXT: &str = "Chưa có IP mạng LAN";
const BACKUP_HEADERS: [&str; 3] = ["Tệp sao lưu", "Dung lượng", "Lúc sao lưu"];
const NO_BACKUPS_TEXT: &str = "Chưa có bản sao lưu nào — chương trình sao lưu mỗi ngày";
const BYTES_PER_KB: u64 = 1024;
const BYTES_PER_MB: u64 = BYTES_PER_KB * BYTES_PER_KB;
const FIREWALL_BLOCKED_TEXT: &str = "Windows đang chặn điện thoại kết nối vào máy tính này. Bấm nút bên cạnh rồi chọn Có (Yes) ở hộp thoại Windows trên màn hình máy tính.";
const FIREWALL_MISSING_TEXT: &str = "Windows chưa cho phép điện thoại kết nối vào máy tính này. Bấm nút bên cạnh rồi chọn Có (Yes) ở hộp thoại Windows trên màn hình máy tính.";
const FIREWALL_BUTTON_TEXT: &str = "Cho điện thoại kết nối";
const FIREWALL_OPENED_TEXT: &str = "Đã cho phép điện thoại kết nối vào máy tính";
const FIREWALL_STILL_CLOSED_TEXT: &str =
    "Đã chạy xong nhưng Windows vẫn chưa cho phép điện thoại kết nối";
const UPDATE_BUTTON_TEXT: &str = "Cập nhật phần mềm";
const UPDATE_QUESTION: &str = "Tải bản mới về thay bản đang dùng? Chương trình sẽ tự khởi động lại, máy tính và điện thoại mất kết nối trong giây lát. Dữ liệu được giữ nguyên.";
const UPDATE_DOWNLOADING_TEXT: &str = "Đang tải bản mới, có thể mất vài phút. Đừng tắt máy tính.";
const UPDATE_RESTARTING_TEXT: &str =
    "Đã cài bản mới, đang khởi động lại chương trình. Trang này sẽ tự tải lại.";
const UPDATE_NOT_BACK_TEXT: &str = "Chương trình chưa chạy lại sau khi cập nhật. Hãy mở lại chương trình trên máy tính rồi tải lại trang này.";
const UPDATE_ROLLED_BACK_TEXT: &str = "Bản mới tải về không chạy được nên chương trình đã quay về bản cũ. Dữ liệu không bị ảnh hưởng.";
const CHECK_VERSION_BUTTON_TEXT: &str = "Kiểm tra bản mới";
const CHECKING_VERSION_TEXT: &str = "Đang kiểm tra bản mới…";
const ALREADY_LATEST_TEXT: &str = "Đang dùng bản mới nhất rồi";
const RESTART_CHECK_INTERVAL: Duration = Duration::from_secs(2);
const RESTART_CHECKS: u32 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UpdateStep {
    Idle,
    RolledBack,
    Downloading,
    Restarting,
    NotBack,
}

impl UpdateStep {
    fn is_busy(self) -> bool {
        matches!(self, UpdateStep::Downloading | UpdateStep::Restarting)
    }
}

fn describe_update_step(step: UpdateStep) -> Option<(&'static str, BannerKind)> {
    match step {
        UpdateStep::Idle => None,
        UpdateStep::RolledBack => Some((UPDATE_ROLLED_BACK_TEXT, BannerKind::Warning)),
        UpdateStep::Downloading => Some((UPDATE_DOWNLOADING_TEXT, BannerKind::Info)),
        UpdateStep::Restarting => Some((UPDATE_RESTARTING_TEXT, BannerKind::Info)),
        UpdateStep::NotBack => Some((UPDATE_NOT_BACK_TEXT, BannerKind::Error)),
    }
}

type VersionCheck = Result<LatestVersion, ApiError>;

fn describe_latest(check: Option<&VersionCheck>) -> String {
    match check {
        None => String::from(CHECKING_VERSION_TEXT),
        Some(Ok(latest)) if latest.is_newer => format!("Có bản mới: {}", latest.version),
        Some(Ok(_)) => String::from(ALREADY_LATEST_TEXT),
        Some(Err(error)) => format!("Không kiểm tra được bản mới: {error}"),
    }
}

fn offers_newer_version(check: &Option<VersionCheck>) -> bool {
    matches!(check, Some(Ok(latest)) if latest.is_newer)
}

fn describe_firewall(state: FirewallState) -> Option<&'static str> {
    match state {
        FirewallState::Open => None,
        FirewallState::Blocked => Some(FIREWALL_BLOCKED_TEXT),
        FirewallState::Missing => Some(FIREWALL_MISSING_TEXT),
    }
}

fn describe_ips(ips: &[String]) -> String {
    if ips.is_empty() {
        return NO_LAN_IP_TEXT.to_owned();
    }
    ips.join(", ")
}

fn format_size(bytes: u64) -> String {
    if bytes < BYTES_PER_KB {
        return format!("{bytes} B");
    }
    if bytes < BYTES_PER_MB {
        return format!("{} KB", bytes.div_ceil(BYTES_PER_KB));
    }
    let megabytes = format!("{:.1}", bytes as f64 / BYTES_PER_MB as f64);
    format!("{} MB", megabytes.replace('.', ","))
}

fn format_backup_time(clock: &LocalClock, at: UtcMs) -> String {
    format!(
        "{} {}",
        clock.local_date(at).format("%d/%m/%Y"),
        clock.local_hm(at)
    )
}

fn list_backup_rows(backups: &[BackupEntry], clock: &LocalClock) -> Vec<Vec<String>> {
    backups
        .iter()
        .map(|backup| {
            vec![
                backup.name.clone(),
                format_size(backup.size),
                format_backup_time(clock, backup.at),
            ]
        })
        .collect()
}

#[component]
pub fn SystemSettingsPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::CAIDAT_THONGTIN>
            <SystemSettings />
        </RequirePerm>
    }
}

#[component]
fn SystemSettings() -> impl IntoView {
    let api = use_api();
    let info = LocalResource::new(move || async move {
        api.get_with_timeout::<SystemInfo>(paths::SYSTEM_INFO, SYSTEM_INFO_TIMEOUT_MS)
            .await
    });
    view! {
        <section class="system-page">
            <header class="page-header">
                <h1>"Hệ thống"</h1>
            </header>
            {move || match info.get() {
                None => view! { <p class="empty-state">"Đang tải…"</p> }.into_any(),
                Some(Err(error)) => {
                    let message = Some((
                        format!("Không tải được thông tin hệ thống: {error}"),
                        BannerKind::Error,
                    ));
                    view! { <Banner message=Signal::stored(message) /> }.into_any()
                }
                Some(Ok(info)) => view! { <SystemDetails info /> }.into_any(),
            }}
        </section>
    }
}

#[component]
fn SystemDetails(info: SystemInfo) -> impl IntoView {
    let sync = use_sync();
    let data_dir = RwSignal::new(info.data_dir);
    let backup_rows = sync
        .catalog
        .with_untracked(|catalog| list_backup_rows(&info.backups, &catalog.clock()));
    let autostart = info
        .autostart
        .map(|enabled| view! { <AutostartToggle enabled /> });
    let firewall = info
        .firewall
        .map(|state| view! { <FirewallNotice state /> });
    let update = info
        .can_update
        .then(|| view! { <UpdateControl is_rolled_back=info.is_update_rolled_back /> });
    view! {
        <article class="card">
            <dl class="system-facts">
                <dt>"Phiên bản"</dt>
                <dd>{info.version}</dd>
                <dt>"Thư mục dữ liệu"</dt>
                <dd>{move || data_dir.get()}</dd>
                <dt>"Địa chỉ IP máy tính"</dt>
                <dd>{describe_ips(&info.ips)}</dd>
            </dl>
            {autostart}
            {firewall}
            {update}
        </article>
        <h2 class="section-title">"Bản sao lưu dữ liệu"</h2>
        {render_table(&BACKUP_HEADERS, backup_rows, NO_BACKUPS_TEXT)}
        {info.can_move_data.then(|| view! { <DataDirControl data_dir /> })}
        {info.can_transfer_data.then(|| view! { <DataTransfer /> })}
    }
}

#[component]
fn FirewallNotice(state: FirewallState) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let current = RwSignal::new(state);
    let is_saving = RwSignal::new(false);
    let warning = Signal::derive(move || {
        describe_firewall(current.get()).map(|text| (text.to_owned(), BannerKind::Warning))
    });
    let allow = move |_| {
        is_saving.set(true);
        spawn_local(async move {
            match api
                .post_awaiting_prompt::<_, FirewallState>(paths::SYSTEM_FIREWALL, &())
                .await
            {
                Ok(next) => {
                    current.set(next);
                    let (text, kind) = if next.lets_phones_in() {
                        (FIREWALL_OPENED_TEXT, ToastKind::Success)
                    } else {
                        (FIREWALL_STILL_CLOSED_TEXT, ToastKind::Error)
                    };
                    toast.show(String::from(text), kind);
                }
                Err(error) => toast.show(
                    format!("Không mở được kết nối cho điện thoại: {error}"),
                    ToastKind::Error,
                ),
            }
            is_saving.set(false);
        });
    };
    view! {
        <Banner message=warning>
            <button
                type="button"
                class="button button-primary"
                disabled=move || is_saving.get()
                on:click=allow
            >
                {FIREWALL_BUTTON_TEXT}
            </button>
        </Banner>
    }
}

fn reload_once_restarted(api: ApiClient, step: RwSignal<UpdateStep>, checks_left: u32) {
    if checks_left == 0 {
        step.set(UpdateStep::NotBack);
        return;
    }
    set_timeout(
        move || {
            spawn_local(async move {
                match api.get::<HealthReply>(paths::HEALTH).await {
                    Ok(_) => reload_page(),
                    Err(_) => reload_once_restarted(api, step, checks_left - 1),
                }
            });
        },
        RESTART_CHECK_INTERVAL,
    );
}

fn check_latest_version(api: ApiClient, latest: RwSignal<Option<VersionCheck>>) {
    latest.set(None);
    spawn_local(async move {
        let check = api
            .get_with_timeout(paths::SYSTEM_LATEST_VERSION, VERSION_CHECK_TIMEOUT_MS)
            .await;
        latest.set(Some(check));
    });
}

#[component]
fn UpdateControl(is_rolled_back: bool) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let step = RwSignal::new(if is_rolled_back {
        UpdateStep::RolledBack
    } else {
        UpdateStep::Idle
    });
    let is_confirm_open = RwSignal::new(false);
    let latest = RwSignal::new(None);
    check_latest_version(api, latest);
    let progress = Signal::derive(move || {
        describe_update_step(step.get()).map(|(text, kind)| (text.to_owned(), kind))
    });
    let update = Callback::new(move |()| {
        step.set(UpdateStep::Downloading);
        spawn_local(async move {
            match api
                .post_awaiting_download::<_, SoftwareUpdate>(paths::SYSTEM_UPDATE, &())
                .await
            {
                Ok(SoftwareUpdate::Restarting) => {
                    step.set(UpdateStep::Restarting);
                    reload_once_restarted(api, step, RESTART_CHECKS);
                }
                Ok(SoftwareUpdate::AlreadyLatest) => {
                    step.set(UpdateStep::Idle);
                    toast.show(String::from(ALREADY_LATEST_TEXT), ToastKind::Success);
                }
                Err(error) => {
                    step.set(UpdateStep::Idle);
                    toast.show(
                        format!("Không cập nhật được phần mềm: {error}"),
                        ToastKind::Error,
                    );
                }
            }
        });
    });
    view! {
        <div class="system-update">
            <Banner message=progress />
            <p role="status">{move || latest.with(|latest| describe_latest(latest.as_ref()))}</p>
            <div class="system-update-actions">
                <button
                    type="button"
                    class="button"
                    disabled=move || step.get().is_busy() || latest.with(Option::is_none)
                    on:click=move |_| check_latest_version(api, latest)
                >
                    {CHECK_VERSION_BUTTON_TEXT}
                </button>
                <button
                    type="button"
                    class="button button-primary"
                    disabled=move || step.get().is_busy() || !latest.with(offers_newer_version)
                    on:click=move |_| is_confirm_open.set(true)
                >
                    {UPDATE_BUTTON_TEXT}
                </button>
            </div>
        </div>
        <ConfirmDialog
            open=is_confirm_open
            message=Signal::stored(UPDATE_QUESTION.to_owned())
            on_confirm=update
        />
    }
}

#[component]
fn AutostartToggle(enabled: bool) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let is_enabled = RwSignal::new(enabled);
    let is_saving = RwSignal::new(false);
    let change = move |event: leptos::ev::Event| {
        let wanted = event_target_checked(&event);
        is_enabled.set(wanted);
        is_saving.set(true);
        spawn_local(async move {
            let request = Autostart { enabled: wanted };
            match api
                .put::<_, Autostart>(paths::SYSTEM_AUTOSTART, &request)
                .await
            {
                Ok(saved) => {
                    is_enabled.set(saved.enabled);
                    toast.show(
                        String::from(if saved.enabled {
                            "Đã bật tự chạy khi bật máy"
                        } else {
                            "Đã tắt tự chạy khi bật máy"
                        }),
                        ToastKind::Success,
                    );
                }
                Err(error) => {
                    is_enabled.set(!wanted);
                    toast.show(
                        format!("Không đổi được cài đặt tự chạy: {error}"),
                        ToastKind::Error,
                    );
                }
            }
            is_saving.set(false);
        });
    };
    view! {
        <label class="checkbox-field">
            <input
                type="checkbox"
                name="autostart"
                prop:checked=move || is_enabled.get()
                disabled=move || is_saving.get()
                on:change=change
            />
            <span>"Tự chạy khi bật máy"</span>
        </label>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIETNAM_NOON_UTC_MS: i64 = 5 * 60 * 60 * 1000;

    fn backup(name: &str, size: u64, at: i64) -> BackupEntry {
        BackupEntry {
            name: name.to_owned(),
            size,
            at: UtcMs(at),
        }
    }

    #[test]
    fn ips_are_listed_or_the_missing_lan_is_said() {
        assert_eq!(
            [
                describe_ips(&[String::from("192.168.1.15"), String::from("10.0.0.4")]),
                describe_ips(&[]),
            ],
            [
                String::from("192.168.1.15, 10.0.0.4"),
                String::from(NO_LAN_IP_TEXT)
            ]
        );
    }

    #[test]
    fn only_a_blocked_or_missing_firewall_rule_gives_a_warning() {
        assert_eq!(
            [
                FirewallState::Open,
                FirewallState::Blocked,
                FirewallState::Missing
            ]
            .map(describe_firewall),
            [
                None,
                Some(FIREWALL_BLOCKED_TEXT),
                Some(FIREWALL_MISSING_TEXT)
            ]
        );
    }

    #[test]
    fn the_update_button_is_blocked_only_while_downloading_or_restarting() {
        assert_eq!(
            [
                UpdateStep::Idle,
                UpdateStep::RolledBack,
                UpdateStep::Downloading,
                UpdateStep::Restarting,
                UpdateStep::NotBack,
            ]
            .map(|step| (step.is_busy(), describe_update_step(step))),
            [
                (false, None),
                (false, Some((UPDATE_ROLLED_BACK_TEXT, BannerKind::Warning))),
                (true, Some((UPDATE_DOWNLOADING_TEXT, BannerKind::Info))),
                (true, Some((UPDATE_RESTARTING_TEXT, BannerKind::Info))),
                (false, Some((UPDATE_NOT_BACK_TEXT, BannerKind::Error))),
            ]
        );
    }

    #[test]
    fn the_update_is_offered_only_when_the_check_finds_a_newer_version() {
        let found = |version: &str, is_newer| {
            Some(Ok(LatestVersion {
                version: version.to_owned(),
                is_newer,
            }))
        };
        let failed = Some(Err(ApiError::Network));
        assert_eq!(
            [None, found("0.3.0", true), found("0.2.0", false), failed].map(|check| (
                describe_latest(check.as_ref()),
                offers_newer_version(&check)
            )),
            [
                (String::from(CHECKING_VERSION_TEXT), false),
                (String::from("Có bản mới: 0.3.0"), true),
                (String::from(ALREADY_LATEST_TEXT), false),
                (
                    String::from("Không kiểm tra được bản mới: Không kết nối được máy chủ"),
                    false
                ),
            ]
        );
    }

    #[test]
    fn sizes_read_in_bytes_kilobytes_or_megabytes() {
        assert_eq!(
            [0, 1023, 1024, 1025, 1_048_575, 1_572_864, 5_242_880].map(format_size),
            [
                "0 B", "1023 B", "1 KB", "2 KB", "1024 KB", "1,5 MB", "5,0 MB"
            ]
        );
    }

    #[test]
    fn a_backup_row_names_the_file_its_size_and_the_club_time() {
        assert_eq!(
            list_backup_rows(
                &[backup("bia-20261219.db", 2048, VIETNAM_NOON_UTC_MS)],
                &LocalClock::default()
            ),
            vec![vec![
                String::from("bia-20261219.db"),
                String::from("2 KB"),
                String::from("01/01/1970 12:00"),
            ]]
        );
    }
}
