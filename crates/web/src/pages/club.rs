use bia_core::catalog::ClubSettings;
use bia_core::clock::{format_minute_of_day, parse_minute_of_day};
use bia_core::perm;
use bia_core::sync::paths;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::use_api;
use crate::components::admin_form::Switch;
use crate::shell::{Banner, BannerKind};
use crate::ui::{Field, RequirePerm, ToastKind, use_toast};

const MAX_PERCENT: u32 = 100;
const NAME_MISSING: &str = "Vui lòng nhập tên quán";
const DAY_START_INVALID: &str = "Vui lòng nhập giờ bắt đầu ngày kinh doanh";

pub(crate) fn parse_percent(text: &str, label: &str) -> Result<u32, String> {
    text.trim()
        .parse::<u32>()
        .ok()
        .filter(|percent| *percent <= MAX_PERCENT)
        .ok_or_else(|| format!("{label} phải là số từ 0 đến {MAX_PERCENT}"))
}

#[derive(Clone, Copy)]
struct ClubFields {
    name: RwSignal<String>,
    hotline: RwSignal<String>,
    address: RwSignal<String>,
    tax_code: RwSignal<String>,
    location_code: RwSignal<String>,
    location_name: RwSignal<String>,
    day_start: RwSignal<String>,
    vat_game_pct: RwSignal<String>,
    vat_product_pct: RwSignal<String>,
    fee_game_pct: RwSignal<String>,
    fee_product_pct: RwSignal<String>,
    round_play_line_up_1000: RwSignal<bool>,
    total_not_rounded: RwSignal<bool>,
    merge_discounts: RwSignal<bool>,
    allow_discount_game: RwSignal<bool>,
    allow_discount_product: RwSignal<bool>,
    allow_print_temp: RwSignal<bool>,
    return_product_enabled: RwSignal<bool>,
}

impl ClubFields {
    fn new(club: &ClubSettings) -> ClubFields {
        ClubFields {
            name: RwSignal::new(club.name.clone()),
            hotline: RwSignal::new(club.hotline.clone()),
            address: RwSignal::new(club.address.clone()),
            tax_code: RwSignal::new(club.tax_code.clone()),
            location_code: RwSignal::new(club.location_code.clone()),
            location_name: RwSignal::new(club.location_name.clone()),
            day_start: RwSignal::new(format_minute_of_day(club.business_day_start_min)),
            vat_game_pct: RwSignal::new(club.vat_game_pct.to_string()),
            vat_product_pct: RwSignal::new(club.vat_product_pct.to_string()),
            fee_game_pct: RwSignal::new(club.fee_game_pct.to_string()),
            fee_product_pct: RwSignal::new(club.fee_product_pct.to_string()),
            round_play_line_up_1000: RwSignal::new(club.round_play_line_up_1000),
            total_not_rounded: RwSignal::new(club.total_not_rounded),
            merge_discounts: RwSignal::new(club.merge_discounts),
            allow_discount_game: RwSignal::new(club.allow_discount_game),
            allow_discount_product: RwSignal::new(club.allow_discount_product),
            allow_print_temp: RwSignal::new(club.allow_print_temp),
            return_product_enabled: RwSignal::new(club.return_product_enabled),
        }
    }

    fn read(&self, saved: &ClubSettings) -> Result<ClubSettings, String> {
        let name = self.name.get_untracked();
        if name.trim().is_empty() {
            return Err(NAME_MISSING.to_owned());
        }
        let business_day_start_min = parse_minute_of_day(&self.day_start.get_untracked())
            .ok_or_else(|| DAY_START_INVALID.to_owned())?;
        Ok(ClubSettings {
            name,
            hotline: self.hotline.get_untracked(),
            address: self.address.get_untracked(),
            tax_code: self.tax_code.get_untracked(),
            location_code: self.location_code.get_untracked(),
            location_name: self.location_name.get_untracked(),
            business_day_start_min,
            vat_game_pct: parse_percent(&self.vat_game_pct.get_untracked(), "VAT giờ")?,
            vat_product_pct: parse_percent(&self.vat_product_pct.get_untracked(), "VAT đồ")?,
            fee_game_pct: parse_percent(&self.fee_game_pct.get_untracked(), "Phí dịch vụ giờ")?,
            fee_product_pct: parse_percent(
                &self.fee_product_pct.get_untracked(),
                "Phí dịch vụ đồ",
            )?,
            round_play_line_up_1000: self.round_play_line_up_1000.get_untracked(),
            total_not_rounded: self.total_not_rounded.get_untracked(),
            merge_discounts: self.merge_discounts.get_untracked(),
            allow_discount_game: self.allow_discount_game.get_untracked(),
            allow_discount_product: self.allow_discount_product.get_untracked(),
            allow_print_temp: self.allow_print_temp.get_untracked(),
            return_product_enabled: self.return_product_enabled.get_untracked(),
            ..saved.clone()
        })
    }

    fn show(&self, club: &ClubSettings) {
        self.name.set(club.name.clone());
        self.hotline.set(club.hotline.clone());
        self.address.set(club.address.clone());
        self.tax_code.set(club.tax_code.clone());
        self.location_code.set(club.location_code.clone());
        self.location_name.set(club.location_name.clone());
        self.day_start
            .set(format_minute_of_day(club.business_day_start_min));
        self.vat_game_pct.set(club.vat_game_pct.to_string());
        self.vat_product_pct.set(club.vat_product_pct.to_string());
        self.fee_game_pct.set(club.fee_game_pct.to_string());
        self.fee_product_pct.set(club.fee_product_pct.to_string());
    }
}

#[component]
pub fn ClubPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::CAIDAT_THONGTIN>
            <ClubSettingsLoader />
        </RequirePerm>
    }
}

#[component]
fn ClubSettingsLoader() -> impl IntoView {
    let api = use_api();
    let club =
        LocalResource::new(move || async move { api.get::<ClubSettings>(paths::ADMIN_CLUB).await });
    view! {
        <section class="club-page">
            <header class="page-header">
                <h1>"Thông tin quán"</h1>
            </header>
            {move || match club.get() {
                None => view! { <p class="empty-state">"Đang tải…"</p> }.into_any(),
                Some(Err(error)) => {
                    let message = Some((
                        format!("Không tải được thông tin quán: {error}"),
                        BannerKind::Error,
                    ));
                    view! { <Banner message=Signal::stored(message) /> }.into_any()
                }
                Some(Ok(club)) => view! { <ClubForm club /> }.into_any(),
            }}
        </section>
    }
}

#[component]
fn ClubForm(club: ClubSettings) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let fields = ClubFields::new(&club);
    let saved = RwSignal::new(club);
    let error_message = RwSignal::new(None::<String>);
    let is_saving = RwSignal::new(false);
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let request = match saved.with_untracked(|saved| fields.read(saved)) {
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
                .put::<_, ClubSettings>(paths::ADMIN_CLUB, &request)
                .await
            {
                Ok(club) => {
                    fields.show(&club);
                    saved.set(club);
                    toast.show(String::from("Đã lưu thông tin quán"), ToastKind::Success);
                }
                Err(error) => error_message.set(Some(error.to_string())),
            }
            is_saving.set(false);
        });
    };
    view! {
        <form class="card settings-form club-form" novalidate on:submit=submit>
            <div class="form-grid">
                <Field label="Tên quán *">
                    <input type="text" name="name" required bind:value=fields.name />
                </Field>
                <Field label="Hotline">
                    <input type="tel" name="hotline" bind:value=fields.hotline />
                </Field>
                <Field label="Địa chỉ">
                    <input type="text" name="address" bind:value=fields.address />
                </Field>
                <Field label="Mã số thuế">
                    <input type="text" name="tax_code" inputmode="numeric" bind:value=fields.tax_code />
                </Field>
                <Field label="Mã địa điểm kinh doanh">
                    <input type="text" name="location_code" bind:value=fields.location_code />
                </Field>
                <Field label="Tên địa điểm kinh doanh">
                    <input type="text" name="location_name" bind:value=fields.location_name />
                </Field>
                <Field label="Giờ bắt đầu ngày kinh doanh">
                    <input type="time" name="day_start" required bind:value=fields.day_start />
                </Field>
                <Field label="VAT tiền giờ (%)">
                    <PercentInput name="vat_game_pct" value=fields.vat_game_pct />
                </Field>
                <Field label="VAT đồ ăn uống (%)">
                    <PercentInput name="vat_product_pct" value=fields.vat_product_pct />
                </Field>
                <Field label="Phí dịch vụ tiền giờ (%)">
                    <PercentInput name="fee_game_pct" value=fields.fee_game_pct />
                </Field>
                <Field label="Phí dịch vụ đồ ăn uống (%)">
                    <PercentInput name="fee_product_pct" value=fields.fee_product_pct />
                </Field>
            </div>
            <Switch
                label="Làm tròn dòng tiền giờ lên 1.000đ"
                name="round_play_line_up_1000"
                checked=fields.round_play_line_up_1000
            />
            <Switch
                label="Không làm tròn tổng hóa đơn"
                name="total_not_rounded"
                checked=fields.total_not_rounded
            />
            <Switch
                label="Cộng dồn các loại giảm giá"
                name="merge_discounts"
                checked=fields.merge_discounts
            />
            <Switch
                label="Cho giảm giá tiền giờ"
                name="allow_discount_game"
                checked=fields.allow_discount_game
            />
            <Switch
                label="Cho giảm giá đồ ăn uống"
                name="allow_discount_product"
                checked=fields.allow_discount_product
            />
            <Switch
                label="Cho in phiếu tạm tính"
                name="allow_print_temp"
                checked=fields.allow_print_temp
            />
            <Switch
                label="Cho trả đồ đã gọi"
                name="return_product_enabled"
                checked=fields.return_product_enabled
            />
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

#[component]
fn PercentInput(name: &'static str, value: RwSignal<String>) -> impl IntoView {
    view! { <input type="number" name=name min="0" max="100" step="1" required bind:value=value /> }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_percent_is_a_whole_number_from_0_to_100() {
        assert_eq!(
            [" 0", "8", "100"].map(|text| parse_percent(text, "VAT giờ")),
            [Ok(0), Ok(8), Ok(100)]
        );
    }

    #[test]
    fn a_bad_percent_names_the_field() {
        assert_eq!(
            ["", "-1", "101", "8,5", "abc"].map(|text| parse_percent(text, "VAT đồ")),
            [(); 5].map(|()| Err(String::from("VAT đồ phải là số từ 0 đến 100")))
        );
    }
}
