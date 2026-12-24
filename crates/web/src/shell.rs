use bia_core::auth::Me;
use bia_core::ids::UtcMs;
use bia_core::perm;
use leptos::prelude::*;
use leptos_router::hooks::use_location;

use crate::api::{AuthCtx, use_auth};
use crate::app::routes;
use crate::app_update::{self, use_app_update};
use crate::print_station::PrintStation;
use crate::storage::{self, QUOTA_BYTES};
use crate::sync::{use_sync, use_ticking_now};
use crate::ui::ToastHost;

pub const APP_NAME: &str = "Quản lý Bi-a";
const MOBILE_NAV_LIMIT: usize = 7;
const MAX_CLOCK_SKEW_MS: i64 = 2 * 60 * 1000;
const MS_PER_MINUTE: i64 = 60 * 1000;
const STORAGE_WARNING_PERCENT: usize = 80;
const STALE_PENDING_HOURS: u32 = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NavGroup {
    Operate,
    Manage,
    Settings,
}

impl NavGroup {
    pub const ALL: [NavGroup; 3] = [NavGroup::Operate, NavGroup::Manage, NavGroup::Settings];

    pub fn label(self) -> &'static str {
        match self {
            NavGroup::Operate => "Vận hành",
            NavGroup::Manage => "Quản lý",
            NavGroup::Settings => "Cài đặt",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavItem {
    pub group: NavGroup,
    pub label: &'static str,
    pub href: &'static str,
    pub perm: Option<&'static str>,
    pub mobile: bool,
}

pub const NAV: &[NavItem] = &[
    NavItem {
        group: NavGroup::Operate,
        label: "Trang chủ",
        href: routes::ROOT,
        perm: Some(perm::DOANHTHU_XEM),
        mobile: true,
    },
    NavItem {
        group: NavGroup::Operate,
        label: "Bán hàng",
        href: routes::SALES,
        perm: Some(perm::BANHANG_XEM),
        mobile: true,
    },
    NavItem {
        group: NavGroup::Operate,
        label: "Đặt bàn",
        href: routes::BOOKINGS,
        perm: Some(perm::BANHANG_DATBAN_XEM),
        mobile: true,
    },
    NavItem {
        group: NavGroup::Operate,
        label: "Lịch đặt bàn",
        href: routes::BOOKINGS_CALENDAR,
        perm: Some(perm::BANHANG_DATBAN_XEM),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Operate,
        label: "Doanh thu",
        href: routes::BILLS,
        perm: Some(perm::DOANHTHU_XEM),
        mobile: true,
    },
    NavItem {
        group: NavGroup::Operate,
        label: "Giao ca",
        href: routes::SHIFTS,
        perm: Some(perm::BANHANG_CHOTCA),
        mobile: true,
    },
    NavItem {
        group: NavGroup::Operate,
        label: "Chấm công",
        href: routes::CLOCK,
        perm: Some(perm::NHANVIEN_CHAMCONG),
        mobile: true,
    },
    NavItem {
        group: NavGroup::Operate,
        label: "Phục vụ",
        href: routes::WAITERS,
        perm: Some(perm::BANHANG_CHOTCA),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Operate,
        label: "Giờ công",
        href: routes::ATTENDANCE,
        perm: Some(perm::NHANVIEN_GIOCONG_XEM),
        mobile: true,
    },
    NavItem {
        group: NavGroup::Manage,
        label: "Báo cáo doanh thu",
        href: routes::REPORTS_REVENUE,
        perm: Some(perm::DOANHTHU_XEM),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Manage,
        label: "KPI nhân viên",
        href: routes::REPORTS_KPI,
        perm: Some(perm::DOANHTHU_XEM),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Manage,
        label: "Bảng lương",
        href: routes::PAYROLL,
        perm: Some(perm::NHANVIEN_LUONG),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Manage,
        label: "Trả đồ",
        href: routes::REPORTS_RETURNS,
        perm: Some(perm::DOANHTHU_XEM),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Manage,
        label: "Thuế",
        href: routes::TAX,
        perm: Some(perm::DOANHTHU_XEM),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Manage,
        label: "Khách hàng",
        href: routes::CUSTOMERS,
        perm: Some(perm::KHACHHANG_XEM),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Manage,
        label: "Thực đơn",
        href: routes::SETTINGS_PRODUCTS,
        perm: Some(perm::THUCDON_SANPHAM_XEM),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Manage,
        label: "Danh mục & đơn vị",
        href: routes::SETTINGS_MENU_GROUPS,
        perm: Some(perm::THUCDON_DANHMUC),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Manage,
        label: "Nhập hàng",
        href: routes::INVENTORY_PURCHASES,
        perm: Some(perm::HANGHOA_NHAPKHO_XEM),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Manage,
        label: "Xuất kho",
        href: routes::INVENTORY_STOCK_OUTS,
        perm: Some(perm::HANGHOA_XUATKHO_XEM),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Manage,
        label: "Nhà cung cấp",
        href: routes::INVENTORY_SUPPLIERS,
        perm: Some(perm::HANGHOA_NHACUNGCAP),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Manage,
        label: "Tồn kho",
        href: routes::INVENTORY_STOCK,
        perm: Some(perm::HANGHOA_KIEMKHO_XEM),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Manage,
        label: "Kiểm kho",
        href: routes::INVENTORY_STOCKTAKES,
        perm: Some(perm::HANGHOA_KIEMKHO_XEM),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Settings,
        label: "Thông tin quán",
        href: routes::SETTINGS_CLUB,
        perm: Some(perm::CAIDAT_THONGTIN),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Settings,
        label: "Cài đặt đặt bàn",
        href: routes::BOOKINGS_SETTINGS,
        perm: Some(perm::BANHANG_DATBAN_CAIDAT),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Settings,
        label: "Cài đặt thuế",
        href: routes::SETTINGS_TAX,
        perm: Some(perm::CAIDAT_THUE),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Settings,
        label: "Nhóm thuế món",
        href: routes::SETTINGS_TAX_GROUPS,
        perm: Some(perm::THUCDON_SANPHAM_SUA),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Settings,
        label: "Loại bàn",
        href: routes::SETTINGS_TABLE_TYPES,
        perm: Some(perm::CAIDAT_LOAIBAN),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Settings,
        label: "Bàn",
        href: routes::SETTINGS_TABLES,
        perm: Some(perm::CAIDAT_BAN),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Settings,
        label: "Khung giờ giá",
        href: routes::SETTINGS_PRICE_BANDS,
        perm: Some(perm::CAIDAT_GIAGIO),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Settings,
        label: "Khuyến mãi",
        href: routes::SETTINGS_PROMOTIONS,
        perm: Some(perm::CAIDAT_GIAMGIA),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Settings,
        label: "Bảo trì nỉ",
        href: routes::SETTINGS_MAINTENANCE,
        perm: Some(perm::CAIDAT_BAN),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Settings,
        label: "Tài khoản",
        href: routes::SETTINGS_STAFF,
        perm: Some(perm::NHANVIEN_XEM),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Settings,
        label: "Phân quyền",
        href: routes::SETTINGS_ROLES,
        perm: Some(perm::CAIDAT_PHANQUYEN),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Settings,
        label: "Kết nối điện thoại",
        href: routes::CONNECT,
        perm: Some(perm::CAIDAT_THONGTIN),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Settings,
        label: "Tài khoản ngân hàng",
        href: routes::SETTINGS_BANK,
        perm: Some(perm::CAIDAT_THONGTIN),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Settings,
        label: "Hệ thống",
        href: routes::SETTINGS_SYSTEM,
        perm: Some(perm::CAIDAT_THONGTIN),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Settings,
        label: "Nhật ký",
        href: routes::AUDIT,
        perm: Some(perm::HETHONG_LOG_XEM),
        mobile: false,
    },
    NavItem {
        group: NavGroup::Settings,
        label: "Đồng bộ",
        href: routes::SYNC,
        perm: Some(perm::HETHONG_LOG_XEM),
        mobile: false,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BannerKind {
    Info,
    Warning,
    Error,
}

impl BannerKind {
    fn class_name(self) -> &'static str {
        match self {
            BannerKind::Info => "banner banner-info",
            BannerKind::Warning => "banner banner-warning",
            BannerKind::Error => "banner banner-error",
        }
    }
}

fn filter_nav_by_perms(auth: &AuthCtx) -> Vec<NavItem> {
    auth.me.with(|me| {
        NAV.iter()
            .filter(|item| me.as_ref().is_some_and(|me| is_nav_item_for(item, me)))
            .copied()
            .collect()
    })
}

/// The director's role holds every permission and is still never clocked; the waiter role may close
/// a shift and is still refused by the page where the counter clocks the waiters.
fn is_nav_item_for(item: &NavItem, me: &Me) -> bool {
    item.perm.is_none_or(|code| me.perms.has(code))
        && (item.href != routes::CLOCK || me.is_clocked)
        && (item.href != routes::WAITERS || !me.is_waiter)
}

fn is_path_under(path: &str, href: &str) -> bool {
    path == href
        || path
            .strip_prefix(href)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn match_nav_item(path: &str) -> Option<NavItem> {
    NAV.iter()
        .filter(|item| is_path_under(path, item.href))
        .max_by_key(|item| item.href.len())
        .copied()
}

/// Page-driven changes to the frame around every page.
#[derive(Clone, Copy)]
pub struct ShellLayout {
    pub is_nav_collapsed: RwSignal<bool>,
    pub is_order_panel_open: RwSignal<bool>,
}

pub fn provide_shell_layout() {
    provide_context(ShellLayout {
        is_nav_collapsed: RwSignal::new(false),
        is_order_panel_open: RwSignal::new(false),
    });
}

pub fn use_shell_layout() -> ShellLayout {
    expect_context::<ShellLayout>()
}

#[component]
pub fn Shell(children: Children) -> impl IntoView {
    let auth = use_auth();
    let location = use_location();
    let current_item = Memo::new(move |_| location.pathname.with(|path| match_nav_item(path)));
    let visible_items = Memo::new(move |_| filter_nav_by_perms(&auth));
    let ShellLayout {
        is_nav_collapsed,
        is_order_panel_open,
    } = use_shell_layout();
    let is_signed_out = move || auth.me.with(Option::is_none);

    view! {
        <div
            class="app"
            class:is-nav-collapsed=move || is_nav_collapsed.get()
            class:has-order-panel=move || is_order_panel_open.get()
            class:is-signed-out=is_signed_out
        >
            <TopBar is_nav_collapsed />
            <aside class="sidebar" aria-label="Menu chính">
                <SideNav visible_items current_item />
            </aside>
            <div class="main">
                <Breadcrumb current_item />
                <Show when=move || !is_signed_out()>
                    <SyncBanners />
                </Show>
                <main class="content">{children()}</main>
            </div>
            <BottomNav visible_items current_item />
            <ToastHost />
        </div>
    }
}

#[component]
fn TopBar(is_nav_collapsed: RwSignal<bool>) -> impl IntoView {
    let auth = use_auth();
    let staff = move || {
        auth.me.get().map(|me| {
            view! {
                <span class="topbar-staff">
                    <span class="topbar-staff-name">{me.name}</span>
                    <span class="topbar-staff-role">{me.role}</span>
                </span>
                <button type="button" class="button button-ghost" on:click=move |_| auth.sign_out()>
                    "Đăng xuất"
                </button>
            }
        })
    };
    view! {
        <header class="topbar">
            <button
                type="button"
                class="icon-button nav-toggle"
                aria-label=move || {
                    if is_nav_collapsed.get() { "Mở rộng menu" } else { "Thu gọn menu" }
                }
                aria-expanded=move || (!is_nav_collapsed.get()).to_string()
                on:click=move |_| is_nav_collapsed.update(|is_collapsed| *is_collapsed = !*is_collapsed)
            >
                "☰"
            </button>
            <span class="topbar-brand">{APP_NAME}</span>
            <span class="topbar-spacer"></span>
            <Show when=move || auth.me.with(Option::is_some)>
                <PrintStation />
            </Show>
            {staff}
        </header>
    }
}

#[component]
fn SideNav(
    visible_items: Memo<Vec<NavItem>>,
    current_item: Memo<Option<NavItem>>,
) -> impl IntoView {
    move || {
        let items = visible_items.get();
        NavGroup::ALL
            .into_iter()
            .filter(|group| items.iter().any(|item| item.group == *group))
            .map(|group| {
                let links = items
                    .iter()
                    .filter(|item| item.group == group)
                    .map(|item| view! { <NavLink item=*item current_item /> })
                    .collect_view();
                view! {
                    <div class="nav-group">
                        <div class="nav-group-title">{group.label().to_uppercase()}</div>
                        {links}
                    </div>
                }
            })
            .collect_view()
    }
}

#[component]
fn BottomNav(
    visible_items: Memo<Vec<NavItem>>,
    current_item: Memo<Option<NavItem>>,
) -> impl IntoView {
    view! {
        <nav class="bottom-nav" aria-label="Menu nhanh">
            {move || {
                visible_items
                    .get()
                    .into_iter()
                    .filter(|item| item.mobile)
                    .take(MOBILE_NAV_LIMIT)
                    .map(|item| view! { <NavLink item current_item /> })
                    .collect_view()
            }}
        </nav>
    }
}

#[component]
fn NavLink(item: NavItem, current_item: Memo<Option<NavItem>>) -> impl IntoView {
    let is_current = move || current_item.get() == Some(item);
    view! {
        <a
            class="nav-link"
            class:is-current=is_current
            href=item.href
            aria-current=move || is_current().then_some("page")
        >
            {item.label}
        </a>
    }
}

#[component]
fn Breadcrumb(current_item: Memo<Option<NavItem>>) -> impl IntoView {
    move || {
        current_item.get().map(|item| {
            view! {
                <nav class="breadcrumb" aria-label="Vị trí">
                    <span class="breadcrumb-group">{item.group.label()}</span>
                    <span class="breadcrumb-separator" aria-hidden="true">"/"</span>
                    <span class="breadcrumb-current" aria-current="page">{item.label}</span>
                </nav>
            }
        })
    }
}

pub type BannerMessage = Option<(String, BannerKind)>;

#[component]
pub fn Banner(
    #[prop(into)] message: Signal<BannerMessage>,
    #[prop(optional)] children: Option<ChildrenFn>,
) -> impl IntoView {
    move || {
        message.get().map(|(text, kind)| {
            let action = children.as_ref().map(|children| children());
            view! {
                <div class=kind.class_name() role="status">
                    <span>{text}</span>
                    {action}
                </div>
            }
        })
    }
}

#[component]
fn SyncBanners() -> impl IntoView {
    let sync = use_sync();
    let update = use_app_update();
    let now = use_ticking_now();
    let used_bytes = Memo::new(move |_| {
        sync.pending.track();
        sync.last_sync.track();
        storage::usage_bytes()
    });
    view! {
        <Banner message=Signal::derive(move || {
            describe_connection(sync.is_offline.get(), sync.is_sync_slow.get(), sync.pending.get())
        }) />
        <Banner message=Signal::derive(move || describe_clock_skew(sync.server_offset_ms.get())) />
        <Banner message=Signal::derive(move || describe_storage_use(used_bytes.get())) />
        <Banner message=Signal::derive(move || {
            describe_stale_pending(sync.oldest_pending_at.get(), now.get())
        }) />
        <Banner message=Signal::derive(move || describe_app_update(update.is_ready.get()))>
            <button type="button" class="button button-ghost" on:click=|_| app_update::reload_page()>
                "Tải lại"
            </button>
        </Banner>
    }
}

fn describe_app_update(is_ready: bool) -> BannerMessage {
    is_ready.then(|| {
        (
            String::from("Có phiên bản mới của ứng dụng"),
            BannerKind::Info,
        )
    })
}

fn describe_connection(is_offline: bool, is_sync_slow: bool, pending: usize) -> BannerMessage {
    if is_offline {
        return Some((
            format!("Mất kết nối máy chủ · {pending} thao tác chờ gửi"),
            BannerKind::Error,
        ));
    }
    is_sync_slow.then(|| (String::from("Đang đồng bộ…"), BannerKind::Info))
}

fn describe_clock_skew(server_offset_ms: i64) -> BannerMessage {
    let skew_ms = server_offset_ms.abs();
    (skew_ms > MAX_CLOCK_SKEW_MS).then(|| {
        let minutes = (skew_ms + MS_PER_MINUTE / 2) / MS_PER_MINUTE;
        (
            format!("Giờ điện thoại lệch {minutes} phút so với máy tính"),
            BannerKind::Warning,
        )
    })
}

fn describe_storage_use(used_bytes: usize) -> BannerMessage {
    let is_nearly_full = used_bytes * 100 > QUOTA_BYTES * STORAGE_WARNING_PERCENT;
    is_nearly_full.then(|| {
        (
            String::from("Bộ nhớ trình duyệt sắp đầy"),
            BannerKind::Warning,
        )
    })
}

fn describe_stale_pending(oldest_pending_at: Option<UtcMs>, now: UtcMs) -> BannerMessage {
    let is_stale =
        oldest_pending_at.is_some_and(|oldest| oldest < now.minus_hours(STALE_PENDING_HOURS));
    is_stale.then(|| {
        (
            String::from("Có thao tác chờ gửi quá 24 giờ — mở app khi có Wi-Fi"),
            BannerKind::Warning,
        )
    })
}

#[cfg(test)]
mod tests {
    use bia_core::testkit::me_with;

    use super::*;

    const HOUR_MS: i64 = 60 * MS_PER_MINUTE;

    fn now() -> UtcMs {
        let since_epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap();
        UtcMs(since_epoch.as_millis() as i64)
    }

    fn nav_labels_for(me: &Me) -> Vec<&'static str> {
        NAV.iter()
            .filter(|item| is_nav_item_for(item, me))
            .map(|item| item.label)
            .collect()
    }

    #[test]
    fn the_clock_page_is_offered_to_staff_who_are_clocked_and_not_to_the_director() {
        let held = [perm::NHANVIEN_CHAMCONG, perm::NHANVIEN_GIOCONG_XEM];
        assert_eq!(
            [
                nav_labels_for(&me_with(&held[..1], true)),
                nav_labels_for(&me_with(&held, false)),
                nav_labels_for(&me_with(&[], false)),
            ],
            [vec!["Chấm công"], vec!["Giờ công"], Vec::new()]
        );
    }

    #[test]
    fn the_waiter_page_is_offered_to_whoever_closes_a_shift_except_the_waiters() {
        let cashier = me_with(&[perm::BANHANG_CHOTCA], true);
        let waiter = Me {
            is_waiter: true,
            ..me_with(&[perm::BANHANG_CHOTCA], true)
        };
        assert_eq!(
            [
                nav_labels_for(&cashier),
                nav_labels_for(&waiter),
                nav_labels_for(&me_with(&[perm::NHANVIEN_CHAMCONG], true)),
            ],
            [
                vec!["Giao ca", "Phục vụ"],
                vec!["Giao ca"],
                vec!["Chấm công"]
            ]
        );
    }

    #[test]
    fn the_phone_menu_has_room_for_every_page_marked_for_it() {
        assert_eq!(
            NAV.iter().filter(|item| item.mobile).count(),
            MOBILE_NAV_LIMIT
        );
    }

    fn texts(messages: &[BannerMessage]) -> Vec<Option<(&str, BannerKind)>> {
        messages
            .iter()
            .map(|message| message.as_ref().map(|(text, kind)| (text.as_str(), *kind)))
            .collect()
    }

    fn connection_banners() -> Vec<BannerMessage> {
        vec![
            describe_connection(true, true, 3),
            describe_connection(false, true, 3),
            describe_connection(false, false, 3),
        ]
    }

    fn clock_skew_banners() -> Vec<BannerMessage> {
        [
            0,
            MAX_CLOCK_SKEW_MS,
            -MAX_CLOCK_SKEW_MS - 1,
            7 * MS_PER_MINUTE + 40_000,
        ]
        .map(describe_clock_skew)
        .to_vec()
    }

    fn storage_banners() -> Vec<BannerMessage> {
        let threshold = QUOTA_BYTES * STORAGE_WARNING_PERCENT / 100;
        [threshold, threshold + 1]
            .map(describe_storage_use)
            .to_vec()
    }

    fn stale_pending_banners() -> Vec<BannerMessage> {
        let now = now();
        let day_ago = UtcMs(now.0 - 24 * HOUR_MS);
        [None, Some(day_ago), Some(UtcMs(day_ago.0 - 1))]
            .map(|oldest| describe_stale_pending(oldest, now))
            .to_vec()
    }

    #[test]
    fn offline_shows_the_pending_count_and_a_long_sync_shows_progress() {
        assert_eq!(
            texts(&connection_banners()),
            vec![
                Some((
                    "Mất kết nối máy chủ · 3 thao tác chờ gửi",
                    BannerKind::Error
                )),
                Some(("Đang đồng bộ…", BannerKind::Info)),
                None,
            ]
        );
    }

    #[test]
    fn a_phone_clock_off_by_more_than_two_minutes_is_warned_in_rounded_minutes() {
        assert_eq!(
            texts(&clock_skew_banners()),
            vec![
                None,
                None,
                Some((
                    "Giờ điện thoại lệch 2 phút so với máy tính",
                    BannerKind::Warning
                )),
                Some((
                    "Giờ điện thoại lệch 8 phút so với máy tính",
                    BannerKind::Warning
                )),
            ]
        );
    }

    #[test]
    fn storage_past_eighty_percent_of_the_quota_is_warned() {
        assert_eq!(
            texts(&storage_banners()),
            vec![
                None,
                Some(("Bộ nhớ trình duyệt sắp đầy", BannerKind::Warning)),
            ]
        );
    }

    #[test]
    fn an_op_pending_for_more_than_a_day_is_warned() {
        assert_eq!(
            texts(&stale_pending_banners()),
            vec![
                None,
                None,
                Some((
                    "Có thao tác chờ gửi quá 24 giờ — mở app khi có Wi-Fi",
                    BannerKind::Warning
                )),
            ]
        );
    }
}
