use bia_core::booking::BookingSettings;
use bia_core::perm;
use bia_core::sync::paths;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::{ApiError, use_api};
use crate::components::admin_form::{Switch, parse_whole_vnd};
use crate::components::booking_settings::use_booking_settings;
use crate::components::load_state::render_load_state;
use crate::sync::use_sync;
use crate::ui::{Field, RequirePerm, ToastKind, use_toast};

const OFFLINE_TEXT: &str = "Cần kết nối máy tính để xem và đổi cài đặt đặt bàn";
const HOLD_LABEL: &str = "Thời gian giữ bàn";
const MAX_DAYS_LABEL: &str = "Số ngày đặt trước";
const MIN_LEAD_LABEL: &str = "Thời gian đặt trước tối thiểu";
const CANCEL_BEFORE_LABEL: &str = "Thời gian được hủy trước giờ chơi";
const MAX_PENDING_LABEL: &str = "Số lượt chờ duyệt";
const DEFAULT_LENGTH_LABEL: &str = "Thời lượng mặc định";
const AUTO_MINUTES_LABEL: &str = "Thời gian tự duyệt";
const AUTO_PERCENT_LABEL: &str = "Tỷ lệ bàn được tự duyệt";
const WARN_LABEL: &str = "Thời gian cảnh báo trước giờ đặt";

#[derive(Clone, Debug, PartialEq, Eq)]
struct SettingsText {
    enabled: bool,
    hold_minutes: String,
    max_days_ahead: String,
    min_lead_minutes: String,
    cancel_before_minutes: String,
    max_pending: String,
    default_minutes: String,
    auto_approve: bool,
    auto_minutes: String,
    auto_max_percent: String,
    warn_minutes: String,
}

impl SettingsText {
    fn of_settings(settings: &BookingSettings) -> SettingsText {
        SettingsText {
            enabled: settings.enabled,
            hold_minutes: settings.hold_minutes.to_string(),
            max_days_ahead: settings.max_days_ahead.to_string(),
            min_lead_minutes: settings.min_lead_minutes.to_string(),
            cancel_before_minutes: settings.cancel_before_minutes.to_string(),
            max_pending: settings.max_pending.to_string(),
            default_minutes: settings.default_minutes.to_string(),
            auto_approve: settings.auto_approve,
            auto_minutes: settings.auto_minutes.to_string(),
            auto_max_percent: settings.auto_max_percent.to_string(),
            warn_minutes: settings.warn_minutes.to_string(),
        }
    }
}

fn read_count(label: &str, text: &str) -> Result<u32, String> {
    let value = parse_whole_vnd(label, text)?;
    u32::try_from(value).map_err(|_| format!("{label} quá lớn"))
}

fn read_settings(text: &SettingsText) -> Result<BookingSettings, String> {
    let settings = BookingSettings {
        enabled: text.enabled,
        hold_minutes: read_count(HOLD_LABEL, &text.hold_minutes)?,
        max_days_ahead: read_count(MAX_DAYS_LABEL, &text.max_days_ahead)?,
        min_lead_minutes: read_count(MIN_LEAD_LABEL, &text.min_lead_minutes)?,
        cancel_before_minutes: read_count(CANCEL_BEFORE_LABEL, &text.cancel_before_minutes)?,
        max_pending: read_count(MAX_PENDING_LABEL, &text.max_pending)?,
        default_minutes: read_count(DEFAULT_LENGTH_LABEL, &text.default_minutes)?,
        auto_approve: text.auto_approve,
        auto_minutes: read_count(AUTO_MINUTES_LABEL, &text.auto_minutes)?,
        auto_max_percent: read_count(AUTO_PERCENT_LABEL, &text.auto_max_percent)?,
        warn_minutes: read_count(WARN_LABEL, &text.warn_minutes)?,
    };
    match settings.describe_problem() {
        Some(problem) => Err(problem),
        None => Ok(settings),
    }
}

#[derive(Clone, Copy)]
struct SettingsFields {
    enabled: RwSignal<bool>,
    hold_minutes: RwSignal<String>,
    max_days_ahead: RwSignal<String>,
    min_lead_minutes: RwSignal<String>,
    cancel_before_minutes: RwSignal<String>,
    max_pending: RwSignal<String>,
    default_minutes: RwSignal<String>,
    auto_approve: RwSignal<bool>,
    auto_minutes: RwSignal<String>,
    auto_max_percent: RwSignal<String>,
    warn_minutes: RwSignal<String>,
}

impl SettingsFields {
    fn new(text: &SettingsText) -> SettingsFields {
        SettingsFields {
            enabled: RwSignal::new(text.enabled),
            hold_minutes: RwSignal::new(text.hold_minutes.clone()),
            max_days_ahead: RwSignal::new(text.max_days_ahead.clone()),
            min_lead_minutes: RwSignal::new(text.min_lead_minutes.clone()),
            cancel_before_minutes: RwSignal::new(text.cancel_before_minutes.clone()),
            max_pending: RwSignal::new(text.max_pending.clone()),
            default_minutes: RwSignal::new(text.default_minutes.clone()),
            auto_approve: RwSignal::new(text.auto_approve),
            auto_minutes: RwSignal::new(text.auto_minutes.clone()),
            auto_max_percent: RwSignal::new(text.auto_max_percent.clone()),
            warn_minutes: RwSignal::new(text.warn_minutes.clone()),
        }
    }

    fn read(&self) -> SettingsText {
        SettingsText {
            enabled: self.enabled.get_untracked(),
            hold_minutes: self.hold_minutes.get_untracked(),
            max_days_ahead: self.max_days_ahead.get_untracked(),
            min_lead_minutes: self.min_lead_minutes.get_untracked(),
            cancel_before_minutes: self.cancel_before_minutes.get_untracked(),
            max_pending: self.max_pending.get_untracked(),
            default_minutes: self.default_minutes.get_untracked(),
            auto_approve: self.auto_approve.get_untracked(),
            auto_minutes: self.auto_minutes.get_untracked(),
            auto_max_percent: self.auto_max_percent.get_untracked(),
            warn_minutes: self.warn_minutes.get_untracked(),
        }
    }

    fn show(&self, text: &SettingsText) {
        self.enabled.set(text.enabled);
        self.hold_minutes.set(text.hold_minutes.clone());
        self.max_days_ahead.set(text.max_days_ahead.clone());
        self.min_lead_minutes.set(text.min_lead_minutes.clone());
        self.cancel_before_minutes
            .set(text.cancel_before_minutes.clone());
        self.max_pending.set(text.max_pending.clone());
        self.default_minutes.set(text.default_minutes.clone());
        self.auto_approve.set(text.auto_approve);
        self.auto_minutes.set(text.auto_minutes.clone());
        self.auto_max_percent.set(text.auto_max_percent.clone());
        self.warn_minutes.set(text.warn_minutes.clone());
    }
}

fn render_settings_state(state: Option<Result<BookingSettings, ApiError>>) -> AnyView {
    match state {
        Some(Err(ApiError::Network)) => {
            view! { <p class="empty-state">{OFFLINE_TEXT}</p> }.into_any()
        }
        other => render_load_state(
            other,
            "Không tải được cài đặt đặt bàn",
            |settings| view! { <BookingSettingsForm settings /> }.into_any(),
        ),
    }
}

#[component]
pub fn BookingSettingsPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::BANHANG_DATBAN_CAIDAT>
            <BookingSettingsLoader />
        </RequirePerm>
    }
}

#[component]
fn BookingSettingsLoader() -> impl IntoView {
    let api = use_api();
    let sync = use_sync();
    let settings = LocalResource::new(move || {
        let is_online = sync.online.get();
        async move {
            if !is_online {
                return Err(ApiError::Network);
            }
            api.get::<BookingSettings>(paths::BOOKING_SETTINGS).await
        }
    });
    view! {
        <section class="booking-settings-page">
            <header class="page-header">
                <h1>"Cài đặt đặt bàn"</h1>
            </header>
            {move || render_settings_state(settings.get())}
        </section>
    }
}

#[component]
fn BookingSettingsForm(settings: BookingSettings) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let cache = use_booking_settings();
    let fields = SettingsFields::new(&SettingsText::of_settings(&settings));
    let error_message = RwSignal::new(None::<String>);
    let is_saving = RwSignal::new(false);
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let request = match read_settings(&fields.read()) {
            Ok(request) => request,
            Err(problem) => {
                error_message.set(Some(problem));
                return;
            }
        };
        is_saving.set(true);
        error_message.set(None);
        spawn_local(async move {
            match api
                .put::<_, BookingSettings>(paths::BOOKING_SETTINGS, &request)
                .await
            {
                Ok(saved) => {
                    fields.show(&SettingsText::of_settings(&saved));
                    cache.replace(saved);
                    toast.show(String::from("Đã lưu cài đặt đặt bàn"), ToastKind::Success);
                }
                Err(error) => error_message.set(Some(error.to_string())),
            }
            is_saving.set(false);
        });
    };
    view! {
        <form class="card settings-form club-form" novalidate on:submit=submit>
            <Switch label="Cho phép đặt bàn" name="enabled" checked=fields.enabled />
            <div class="form-grid">
                <Field label="Giữ bàn sau giờ hẹn (phút)">
                    <input
                        type="number"
                        name="hold_minutes"
                        min="0"
                        step="1"
                        bind:value=fields.hold_minutes
                    />
                </Field>
                <Field label="Thời lượng mặc định của một lượt (phút)">
                    <input
                        type="number"
                        name="default_minutes"
                        min="1"
                        step="1"
                        bind:value=fields.default_minutes
                    />
                </Field>
                <Field label="Cho đặt trước tối đa (ngày)">
                    <input
                        type="number"
                        name="max_days_ahead"
                        min="0"
                        step="1"
                        bind:value=fields.max_days_ahead
                    />
                </Field>
                <Field label="Đặt trước tối thiểu (phút)">
                    <input
                        type="number"
                        name="min_lead_minutes"
                        min="0"
                        step="1"
                        bind:value=fields.min_lead_minutes
                    />
                </Field>
                <Field label="Được hủy trước giờ chơi (phút)">
                    <input
                        type="number"
                        name="cancel_before_minutes"
                        min="0"
                        step="1"
                        bind:value=fields.cancel_before_minutes
                    />
                </Field>
                <Field label="Số lượt chờ duyệt tối đa của một khách">
                    <input
                        type="number"
                        name="max_pending"
                        min="0"
                        step="1"
                        bind:value=fields.max_pending
                    />
                </Field>
                <Field label="Cảnh báo trước giờ đặt (phút)">
                    <input
                        type="number"
                        name="warn_minutes"
                        min="0"
                        step="1"
                        bind:value=fields.warn_minutes
                    />
                </Field>
            </div>
            <h2>"Tự động duyệt"</h2>
            <Switch label="Tự động duyệt lượt đặt" name="auto_approve" checked=fields.auto_approve />
            <div class="form-grid">
                <Field label="Tự duyệt sau (phút)">
                    <input
                        type="number"
                        name="auto_minutes"
                        min="0"
                        step="1"
                        bind:value=fields.auto_minutes
                    />
                </Field>
                <Field label="Chỉ tự duyệt khi bàn đã đặt dưới (%)">
                    <input
                        type="number"
                        name="auto_max_percent"
                        min="0"
                        max="100"
                        step="1"
                        bind:value=fields.auto_max_percent
                    />
                </Field>
            </div>
            {move || {
                error_message
                    .get()
                    .map(|message| view! { <p class="form-error" role="alert">{message}</p> })
            }}
            <button type="submit" class="button button-primary" disabled=move || is_saving.get()>
                "Lưu"
            </button>
        </form>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edited_text(change: fn(&mut SettingsText)) -> SettingsText {
        let mut text = SettingsText::of_settings(&BookingSettings::default());
        change(&mut text);
        text
    }

    #[test]
    fn the_default_settings_read_back_from_their_own_text() {
        let settings = BookingSettings::default();
        assert_eq!(
            read_settings(&SettingsText::of_settings(&settings)),
            Ok(settings)
        );
    }

    #[test]
    fn an_edited_text_becomes_the_settings_it_describes() {
        let text = edited_text(|text| {
            text.enabled = true;
            text.hold_minutes = String::from(" 20 ");
            text.auto_approve = true;
            text.auto_max_percent = String::from("60");
        });
        let settings = read_settings(&text).unwrap();
        assert_eq!(
            (
                settings.enabled,
                settings.hold_minutes,
                settings.auto_approve,
                settings.auto_max_percent,
                settings.max_days_ahead
            ),
            (true, 20, true, 60, 7)
        );
    }

    #[test]
    fn a_bad_field_stops_the_save_with_its_own_message() {
        let problems = [
            edited_text(|text| text.hold_minutes = String::new()),
            edited_text(|text| text.max_pending = String::from("-1")),
            edited_text(|text| text.warn_minutes = String::from("soon")),
            edited_text(|text| text.max_days_ahead = String::from("99999999999")),
            edited_text(|text| text.hold_minutes = String::from("10081")),
            edited_text(|text| text.default_minutes = String::from("0")),
            edited_text(|text| text.max_days_ahead = String::from("366")),
            edited_text(|text| text.auto_max_percent = String::from("101")),
        ]
        .map(|text| read_settings(&text).unwrap_err());
        assert_eq!(
            problems,
            [
                "Vui lòng nhập thời gian giữ bàn",
                "Số lượt chờ duyệt không được âm",
                "Thời gian cảnh báo trước giờ đặt không hợp lệ",
                "Số ngày đặt trước quá lớn",
                "Thời gian giữ bàn tối đa 10080 phút",
                "Thời lượng mặc định phải từ 1 đến 10080 phút",
                "Số ngày đặt trước tối đa 365 ngày",
                "Tỷ lệ bàn được tự duyệt phải từ 0 đến 100 %",
            ]
        );
    }
}
