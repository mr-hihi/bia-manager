use bia_core::bill::TAX_GROUP_COUNT;
use bia_core::catalog::{MAX_PERCENT, TaxGroup};
use bia_core::money::{Vnd, format_vnd};
use bia_core::perm;
use bia_core::sync::paths;
use bia_core::tax::profile::{
    BASIS_POINTS_PER_PERCENT, Branch, DEFAULT_RATES, GroupRate, MAX_BASIS_POINTS, TaxProfile,
};
use chrono::NaiveDate;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::use_api;
use crate::components::admin_form::parse_whole_vnd;
use crate::components::load_state::render_load_state;
use crate::pages::club::parse_percent;
use crate::ui::{ChipOption, Chips, DataTable, Field, RequirePerm, ToastKind, use_toast};

const DATE_INPUT_FORMAT: &str = "%Y-%m-%d";
const FRACTION_DIGITS: usize = 2;
const TENTH_BASIS_POINTS: u32 = 10;
const THRESHOLD_LABEL: &str = "Ngưỡng doanh thu";
const DEDUCTION_CAP_LABEL: &str = "Mức trừ TNCN mỗi năm";
const PIT_REDUCTION_LABEL: &str = "Mức giảm TNCN";
const VAT_REDUCTION_LABEL: &str = "Mức giảm GTGT";
const REDUCTION_DATE_INVALID: &str = "Ngày hết hạn giảm GTGT không hợp lệ";
const RATE_HEADERS: [&str; 3] = ["Nhóm", "GTGT (%)", "TNCN (%)"];
const BRANCH_AUTO_KEY: &str = "auto";
const BRANCH_UP_TO_KEY: &str = "up_to_1b";
const BRANCH_OVER_KEY: &str = "over_1b";
const CLUB_HINT: &str =
    "Mã số thuế và địa điểm kinh doanh in trên tờ khai được sửa ở trang Thông tin quán.";
const UNVERIFIED_NOTES: [&str; 13] = [
    "Bi-a thuộc nhóm TNCN 2 %: suy từ tờ khai dùng chung một dòng nhóm cho GTGT và TNCN, chưa thấy văn bản 2026 ghi rõ.",
    "Đồ uống đóng chai, lon phục vụ tại bàn tính dịch vụ ăn uống (3 %) hay bán lẻ hàng hóa (1 %): chưa có văn bản chính thức.",
    "Mẫu 01/CNKD: mã chỉ tiêu của cột \"Doanh thu được trừ\" chưa rõ vì mẫu tự mâu thuẫn ([14] theo ghi chú, [16] theo thứ tự cột).",
    "Mẫu 01/CNKD còn hiệu lực sau 01/7/2026: chưa đọc điều khoản của Thông tư 89.",
    "Hai file mẫu .docx lấy từ LuatVietnam, chưa đối chiếu bản Công báo.",
    "Nội dung bắt buộc của hóa đơn máy tính tiền theo Nghị định 254/2026 chưa đọc điều tương ứng.",
    "Hộ ≤ 1 tỷ thông báo doanh thu năm 2026 một hay hai lần (31/7/2026 và 31/01/2027): chưa đọc điều khoản gốc.",
    "Giảm 20 % GTGT và câu ghi trên hóa đơn: chỉ có nguồn MISA, chưa rõ có gia hạn sang 2027.",
    "Giảm 30 % TNCN (NQ 43/2026/QH16, NĐ 398/2026): chỉ qua báo, chưa rõ khai trên dòng [19] của 01/CNKD hay mẫu riêng.",
    "Cách trừ 1 tỷ theo quý (lũy kế từ quý I tới khi đủ): suy từ mẫu và eTax, chưa thấy điều khoản ghi rõ.",
    "Làm tròn đến đồng: đề xuất, chưa có quy định.",
    "Nộp 01/CNKD bằng file XML từ HTKK hay Excel: không có nguồn, hiện chỉ nhập trên dịch vụ công và eTax Mobile.",
    "Doanh thu năm thực tế của quán chưa biết nên chưa rõ quán thuộc nhánh ≤ 1 tỷ hay > 1 tỷ.",
];

fn format_percent_bp(basis_points: u32) -> String {
    let whole = basis_points / BASIS_POINTS_PER_PERCENT;
    let fraction = basis_points % BASIS_POINTS_PER_PERCENT;
    match fraction {
        0 => whole.to_string(),
        tenths if tenths % TENTH_BASIS_POINTS == 0 => {
            format!("{whole},{}", tenths / TENTH_BASIS_POINTS)
        }
        hundredths => format!("{whole},{hundredths:02}"),
    }
}

fn parse_percent_bp(label: &str, text: &str) -> Result<u32, String> {
    let not_a_percent = || format!("{label} phải là số phần trăm từ 0 đến {MAX_PERCENT}");
    let normalized = text.trim().replace(',', ".");
    let (whole_text, fraction_text) = normalized
        .split_once('.')
        .unwrap_or((normalized.as_str(), ""));
    let is_digits = |part: &str| part.chars().all(|letter| letter.is_ascii_digit());
    if whole_text.is_empty() || !is_digits(whole_text) || !is_digits(fraction_text) {
        return Err(not_a_percent());
    }
    if fraction_text.len() > FRACTION_DIGITS {
        return Err(format!(
            "{label} chỉ nhập tối đa {FRACTION_DIGITS} chữ số thập phân"
        ));
    }
    let whole: u32 = whole_text.parse().map_err(|_| not_a_percent())?;
    let fraction: u32 = format!("{fraction_text:0<width$}", width = FRACTION_DIGITS)
        .parse()
        .map_err(|_| not_a_percent())?;
    if whole > MAX_PERCENT {
        return Err(not_a_percent());
    }
    let basis_points = whole * BASIS_POINTS_PER_PERCENT + fraction;
    (basis_points <= MAX_BASIS_POINTS)
        .then_some(basis_points)
        .ok_or_else(not_a_percent)
}

fn format_years(years: &[i32]) -> String {
    years
        .iter()
        .map(i32::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

fn parse_years(text: &str) -> Result<Vec<i32>, String> {
    text.split(|letter: char| letter == ',' || letter == ';' || letter.is_whitespace())
        .filter(|part| !part.is_empty())
        .map(|part| {
            part.parse::<i32>()
                .map_err(|_| format!("Năm được giảm TNCN \"{part}\" không hợp lệ"))
        })
        .collect()
}

fn format_date_input(date: Option<NaiveDate>) -> String {
    date.map(|day| day.format(DATE_INPUT_FORMAT).to_string())
        .unwrap_or_default()
}

fn parse_date_input(text: &str) -> Result<Option<NaiveDate>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    NaiveDate::parse_from_str(text, DATE_INPUT_FORMAT)
        .map(Some)
        .map_err(|_| REDUCTION_DATE_INVALID.to_owned())
}

fn format_branch_key(branch: Branch) -> &'static str {
    match branch {
        Branch::Auto => BRANCH_AUTO_KEY,
        Branch::UpTo1B => BRANCH_UP_TO_KEY,
        Branch::Over1B => BRANCH_OVER_KEY,
    }
}

fn parse_branch_key(key: &str) -> Branch {
    match key {
        BRANCH_UP_TO_KEY => Branch::UpTo1B,
        BRANCH_OVER_KEY => Branch::Over1B,
        _ => Branch::Auto,
    }
}

fn build_branch_options() -> Vec<ChipOption> {
    [
        (BRANCH_AUTO_KEY, "Tự động theo doanh thu"),
        (BRANCH_UP_TO_KEY, "Luôn dưới ngưỡng"),
        (BRANCH_OVER_KEY, "Luôn trên ngưỡng"),
    ]
    .into_iter()
    .map(|(key, label)| ChipOption {
        key: key.to_owned(),
        label: label.to_owned(),
        count: None,
    })
    .collect()
}

fn describe_rate_label(tax: &str, group: TaxGroup) -> String {
    format!("Tỷ lệ {tax} của nhóm {}", group.label())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProfileText {
    threshold: String,
    deduction_cap: String,
    vat_rates: [String; TAX_GROUP_COUNT],
    pit_rates: [String; TAX_GROUP_COUNT],
    pit_reduction_pct: String,
    pit_reduction_years: String,
    vat_reduction_pct: String,
    vat_reduction_until: String,
    branch_key: String,
}

impl ProfileText {
    fn of_profile(profile: &TaxProfile) -> ProfileText {
        ProfileText {
            threshold: format_vnd(profile.threshold),
            deduction_cap: format_vnd(profile.pit_deduction_cap),
            vat_rates: profile.rates.map(|rate| format_percent_bp(rate.vat_bp)),
            pit_rates: profile.rates.map(|rate| format_percent_bp(rate.pit_bp)),
            pit_reduction_pct: profile.pit_reduction_pct.to_string(),
            pit_reduction_years: format_years(&profile.pit_reduction_years),
            vat_reduction_pct: profile.vat_reduction_pct.to_string(),
            vat_reduction_until: format_date_input(profile.vat_reduction_until),
            branch_key: format_branch_key(profile.branch).to_owned(),
        }
    }
}

fn read_rates(text: &ProfileText) -> Result<[GroupRate; TAX_GROUP_COUNT], String> {
    let mut rates = DEFAULT_RATES;
    for group in TaxGroup::ALL {
        let index = group.index();
        rates[index] = GroupRate {
            vat_bp: parse_percent_bp(&describe_rate_label("GTGT", group), &text.vat_rates[index])?,
            pit_bp: parse_percent_bp(&describe_rate_label("TNCN", group), &text.pit_rates[index])?,
        };
    }
    Ok(rates)
}

fn read_profile(text: &ProfileText) -> Result<TaxProfile, String> {
    let threshold: Vnd = parse_whole_vnd(THRESHOLD_LABEL, &text.threshold)?;
    Ok(TaxProfile {
        threshold,
        pit_deduction_cap: parse_whole_vnd(DEDUCTION_CAP_LABEL, &text.deduction_cap)?,
        rates: read_rates(text)?,
        pit_reduction_pct: parse_percent(&text.pit_reduction_pct, PIT_REDUCTION_LABEL)?,
        pit_reduction_years: parse_years(&text.pit_reduction_years)?,
        vat_reduction_pct: parse_percent(&text.vat_reduction_pct, VAT_REDUCTION_LABEL)?,
        vat_reduction_until: parse_date_input(&text.vat_reduction_until)?,
        branch: parse_branch_key(&text.branch_key),
    })
}

#[derive(Clone, Copy)]
struct ProfileFields {
    threshold: RwSignal<String>,
    deduction_cap: RwSignal<String>,
    vat_rates: [RwSignal<String>; TAX_GROUP_COUNT],
    pit_rates: [RwSignal<String>; TAX_GROUP_COUNT],
    pit_reduction_pct: RwSignal<String>,
    pit_reduction_years: RwSignal<String>,
    vat_reduction_pct: RwSignal<String>,
    vat_reduction_until: RwSignal<String>,
    branch_key: RwSignal<String>,
}

impl ProfileFields {
    fn new(text: &ProfileText) -> ProfileFields {
        ProfileFields {
            threshold: RwSignal::new(text.threshold.clone()),
            deduction_cap: RwSignal::new(text.deduction_cap.clone()),
            vat_rates: text.vat_rates.clone().map(RwSignal::new),
            pit_rates: text.pit_rates.clone().map(RwSignal::new),
            pit_reduction_pct: RwSignal::new(text.pit_reduction_pct.clone()),
            pit_reduction_years: RwSignal::new(text.pit_reduction_years.clone()),
            vat_reduction_pct: RwSignal::new(text.vat_reduction_pct.clone()),
            vat_reduction_until: RwSignal::new(text.vat_reduction_until.clone()),
            branch_key: RwSignal::new(text.branch_key.clone()),
        }
    }

    fn read(&self) -> ProfileText {
        ProfileText {
            threshold: self.threshold.get_untracked(),
            deduction_cap: self.deduction_cap.get_untracked(),
            vat_rates: self.vat_rates.map(|rate| rate.get_untracked()),
            pit_rates: self.pit_rates.map(|rate| rate.get_untracked()),
            pit_reduction_pct: self.pit_reduction_pct.get_untracked(),
            pit_reduction_years: self.pit_reduction_years.get_untracked(),
            vat_reduction_pct: self.vat_reduction_pct.get_untracked(),
            vat_reduction_until: self.vat_reduction_until.get_untracked(),
            branch_key: self.branch_key.get_untracked(),
        }
    }

    fn show(&self, text: &ProfileText) {
        self.threshold.set(text.threshold.clone());
        self.deduction_cap.set(text.deduction_cap.clone());
        for (signal, value) in self.vat_rates.iter().zip(&text.vat_rates) {
            signal.set(value.clone());
        }
        for (signal, value) in self.pit_rates.iter().zip(&text.pit_rates) {
            signal.set(value.clone());
        }
        self.pit_reduction_pct.set(text.pit_reduction_pct.clone());
        self.pit_reduction_years
            .set(text.pit_reduction_years.clone());
        self.vat_reduction_pct.set(text.vat_reduction_pct.clone());
        self.vat_reduction_until
            .set(text.vat_reduction_until.clone());
        self.branch_key.set(text.branch_key.clone());
    }
}

#[component]
pub fn TaxSettingsPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::CAIDAT_THUE>
            <TaxSettingsLoader />
        </RequirePerm>
    }
}

#[component]
fn TaxSettingsLoader() -> impl IntoView {
    let api = use_api();
    let profile =
        LocalResource::new(move || async move { api.get::<TaxProfile>(paths::TAX_PROFILE).await });
    view! {
        <section class="tax-settings-page">
            <header class="page-header">
                <h1>"Cài đặt thuế"</h1>
            </header>
            {move || {
                render_load_state(
                    profile.get(),
                    "Không tải được cài đặt thuế",
                    |profile| view! { <TaxSettingsForm profile /> }.into_any(),
                )
            }}
            <UnverifiedNotes />
        </section>
    }
}

#[component]
fn TaxSettingsForm(profile: TaxProfile) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let fields = ProfileFields::new(&ProfileText::of_profile(&profile));
    let error_message = RwSignal::new(None::<String>);
    let is_saving = RwSignal::new(false);
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let request = match read_profile(&fields.read()) {
            Ok(request) => request,
            Err(problem) => {
                error_message.set(Some(problem));
                return;
            }
        };
        is_saving.set(true);
        error_message.set(None);
        spawn_local(async move {
            match api.put::<_, TaxProfile>(paths::TAX_PROFILE, &request).await {
                Ok(saved) => {
                    fields.show(&ProfileText::of_profile(&saved));
                    toast.show(String::from("Đã lưu cài đặt thuế"), ToastKind::Success);
                }
                Err(error) => error_message.set(Some(error.to_string())),
            }
            is_saving.set(false);
        });
    };
    let rate_rows = TaxGroup::ALL
        .into_iter()
        .map(|group| {
            let index = group.index();
            let vat_rate = fields.vat_rates[index];
            let pit_rate = fields.pit_rates[index];
            view! {
                <tr>
                    <td>{group.label()}</td>
                    <td>
                        <input
                            type="text"
                            inputmode="decimal"
                            name=format!("vat_rate_{index}")
                            bind:value=vat_rate
                        />
                    </td>
                    <td>
                        <input
                            type="text"
                            inputmode="decimal"
                            name=format!("pit_rate_{index}")
                            bind:value=pit_rate
                        />
                    </td>
                </tr>
            }
        })
        .collect_view();
    view! {
        <form class="card settings-form tax-settings-form" novalidate on:submit=submit>
            <p class="settings-hint">{CLUB_HINT}</p>
            <div class="form-grid">
                <Field label="Ngưỡng doanh thu năm (đ)">
                    <input
                        type="text"
                        name="threshold"
                        inputmode="numeric"
                        bind:value=fields.threshold
                    />
                </Field>
                <Field label="Mức trừ doanh thu tính TNCN mỗi năm (đ)">
                    <input
                        type="text"
                        name="pit_deduction_cap"
                        inputmode="numeric"
                        bind:value=fields.deduction_cap
                    />
                </Field>
            </div>
            <h2>"Nhánh khai thuế"</h2>
            <Chips options=build_branch_options() selected=fields.branch_key />
            <h2>"Tỷ lệ theo nhóm ngành nghề"</h2>
            <DataTable headers=RATE_HEADERS.to_vec()>{rate_rows}</DataTable>
            <h2>"Giảm thuế"</h2>
            <div class="form-grid">
                <Field label="Giảm TNCN (%)">
                    <input
                        type="number"
                        name="pit_reduction_pct"
                        min="0"
                        max="100"
                        step="1"
                        bind:value=fields.pit_reduction_pct
                    />
                </Field>
                <Field label="Các năm được giảm TNCN">
                    <input
                        type="text"
                        name="pit_reduction_years"
                        placeholder="2026, 2027"
                        bind:value=fields.pit_reduction_years
                    />
                </Field>
                <Field label="Giảm GTGT (%)">
                    <input
                        type="number"
                        name="vat_reduction_pct"
                        min="0"
                        max="100"
                        step="1"
                        bind:value=fields.vat_reduction_pct
                    />
                </Field>
                <Field label="Giảm GTGT đến hết ngày">
                    <input
                        type="date"
                        name="vat_reduction_until"
                        bind:value=fields.vat_reduction_until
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

#[component]
fn UnverifiedNotes() -> impl IntoView {
    let notes = UNVERIFIED_NOTES
        .into_iter()
        .map(|note| view! { <li>{note}</li> })
        .collect_view();
    view! {
        <section class="card unverified-notes">
            <h2>"Các điểm chưa kiểm"</h2>
            <p class="settings-hint">
                "Số liệu thuế là bảng đối chiếu để nhập vào eTax hoặc dịch vụ công; các điểm sau chưa kiểm được từ văn bản gốc."
            </p>
            <ol>{notes}</ol>
        </section>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edited_text(change: fn(&mut ProfileText)) -> ProfileText {
        let mut text = ProfileText::of_profile(&TaxProfile::default());
        change(&mut text);
        text
    }

    #[test]
    fn a_percent_shows_in_whole_tenths_or_hundredths() {
        assert_eq!(
            [0, 50, 100, 150, 5, 1_000, 10_000].map(format_percent_bp),
            ["0", "0,5", "1", "1,5", "0,05", "10", "100"]
        );
    }

    #[test]
    fn a_percent_reads_with_a_comma_or_a_dot_up_to_two_decimals() {
        assert_eq!(
            ["0,5", "1.5", " 2 ", "0,05", "100", "0,", "3,10"]
                .map(|text| parse_percent_bp("Tỷ lệ", text)),
            [Ok(50), Ok(150), Ok(200), Ok(5), Ok(10_000), Ok(0), Ok(310)]
        );
    }

    #[test]
    fn a_bad_percent_names_the_field() {
        assert_eq!(
            ["", "abc", "-1", "101", "100,01", ",5", "1,2,3"]
                .map(|text| parse_percent_bp("Tỷ lệ GTGT", text)),
            [(); 7].map(|()| Err(String::from("Tỷ lệ GTGT phải là số phần trăm từ 0 đến 100")))
        );
        assert_eq!(
            parse_percent_bp("Tỷ lệ GTGT", "1,234"),
            Err(String::from(
                "Tỷ lệ GTGT chỉ nhập tối đa 2 chữ số thập phân"
            ))
        );
    }

    #[test]
    fn the_reduction_years_read_back_as_the_text_they_were_shown_as() {
        assert_eq!(
            (
                format_years(&[2026, 2027]),
                parse_years("2026, 2027"),
                parse_years(" 2028;2029  2030 "),
                parse_years(""),
                parse_years("2026, abc"),
            ),
            (
                String::from("2026, 2027"),
                Ok(vec![2026, 2027]),
                Ok(vec![2028, 2029, 2030]),
                Ok(Vec::<i32>::new()),
                Err(String::from("Năm được giảm TNCN \"abc\" không hợp lệ")),
            )
        );
    }

    #[test]
    fn the_last_reduction_day_reads_from_a_date_input_and_may_stay_empty() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 31);
        assert_eq!(
            (
                format_date_input(day),
                format_date_input(None),
                parse_date_input("2026-12-31"),
                parse_date_input("  "),
                parse_date_input("31/12/2026"),
            ),
            (
                String::from("2026-12-31"),
                String::new(),
                Ok(day),
                Ok(None),
                Err(String::from("Ngày hết hạn giảm GTGT không hợp lệ")),
            )
        );
    }

    #[test]
    fn a_branch_key_reads_back_the_branch_it_names_and_an_unknown_one_is_auto() {
        assert_eq!(
            [Branch::Auto, Branch::UpTo1B, Branch::Over1B]
                .map(|branch| parse_branch_key(format_branch_key(branch))),
            [Branch::Auto, Branch::UpTo1B, Branch::Over1B]
        );
        assert_eq!(parse_branch_key("other"), Branch::Auto);
    }

    #[test]
    fn the_default_profile_reads_back_from_its_own_text() {
        let profile = TaxProfile::default();
        let text = ProfileText::of_profile(&profile);
        assert_eq!(
            (
                text.threshold.as_str(),
                text.vat_rates.clone(),
                text.pit_rates.clone(),
                text.pit_reduction_years.as_str(),
                text.vat_reduction_until.as_str(),
                read_profile(&text),
            ),
            (
                "1.000.000.000",
                ["1", "5", "3", "2"].map(String::from),
                ["0,5", "2", "1,5", "1"].map(String::from),
                "2026, 2027",
                "2026-12-31",
                Ok(profile),
            )
        );
    }

    #[test]
    fn an_edited_text_becomes_the_profile_it_describes() {
        let text = edited_text(|text| {
            text.threshold = String::from("1.500.000.000");
            text.pit_rates[TaxGroup::Service.index()] = String::from("2,5");
            text.vat_reduction_until = String::new();
            text.branch_key = String::from("over_1b");
        });
        let profile = read_profile(&text).unwrap();
        assert_eq!(
            (
                profile.threshold,
                profile.rate_of(TaxGroup::Service).pit_bp,
                profile.vat_reduction_until,
                profile.branch,
            ),
            (1_500_000_000, 250, None, Branch::Over1B)
        );
    }

    #[test]
    fn a_bad_field_stops_the_save_with_its_own_message() {
        let problems = [
            edited_text(|text| text.threshold = String::new()),
            edited_text(|text| text.vat_rates[TaxGroup::Other.index()] = String::from("x")),
            edited_text(|text| text.pit_rates[TaxGroup::Goods.index()] = String::from("101")),
            edited_text(|text| text.pit_reduction_pct = String::from("150")),
            edited_text(|text| text.vat_reduction_until = String::from("tomorrow")),
        ]
        .map(|text| read_profile(&text).unwrap_err());
        assert_eq!(
            problems,
            [
                "Vui lòng nhập ngưỡng doanh thu",
                "Tỷ lệ GTGT của nhóm Khác phải là số phần trăm từ 0 đến 100",
                "Tỷ lệ TNCN của nhóm Hàng hóa phải là số phần trăm từ 0 đến 100",
                "Mức giảm TNCN phải là số từ 0 đến 100",
                "Ngày hết hạn giảm GTGT không hợp lệ",
            ]
        );
    }
}
