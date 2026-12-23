use std::cmp::Ordering;

use bia_core::catalog::{Catalog, PriceBand, PriceBandForm, TableType};
use bia_core::clock::{format_minute_of_day, parse_minute_of_day};
use bia_core::ids::Id;
use bia_core::money::{MONEY_UNIT, Vnd, format_vnd};
use bia_core::perm;
use bia_core::sync::{fill_path_id, paths};
use leptos::ev::SubmitEvent;
use leptos::prelude::*;

use crate::api::use_api;
use crate::components::admin_form::{
    DeleteRequest, EditorFooter, EditorState, EntityPaths, RUNNING_SESSION_PRICE_NOTE, RowActions,
    SaveRequest, delete_entity, parse_whole_vnd, save_entity,
};
use crate::sync::use_sync;
use crate::ui::{
    ChoiceSelect, ConfirmDialog, Field, RequirePerm, Sheet, build_choice_options, pick_chosen_id,
    use_toast,
};

const BAND_PATHS: EntityPaths = EntityPaths {
    collection: paths::ADMIN_PRICE_BANDS,
    item: paths::ADMIN_PRICE_BAND,
};
const DAYS_PER_WEEK: usize = 7;
const DAY_LABELS: [&str; DAYS_PER_WEEK] = ["T2", "T3", "T4", "T5", "T6", "T7", "CN"];
const PRICE_LABEL: &str = "Giá mỗi phút";
const TYPE_MISSING: &str = "Vui lòng chọn loại bàn";
const START_INVALID: &str = "Giờ bắt đầu không hợp lệ";
const END_INVALID: &str = "Giờ kết thúc không hợp lệ";
const NO_DAY_CHOSEN: &str = "Chọn ít nhất một ngày áp dụng";
const BAND_NOTES: &str = "Khung cả ngày: đặt giờ bắt đầu bằng giờ kết thúc. Khung qua đêm: giờ kết thúc nhỏ hơn giờ bắt đầu, ngày áp dụng tính theo ngày bắt đầu. Giờ nào không có khung thì tính giá mặc định của bàn.";

#[derive(Clone, Debug, PartialEq, Eq)]
struct BandGroup {
    table_type: TableType,
    bands: Vec<PriceBand>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BandFields {
    type_key: String,
    start: String,
    end: String,
    price: String,
    days: [bool; DAYS_PER_WEEK],
}

impl BandFields {
    fn blank(type_key: String) -> BandFields {
        BandFields {
            type_key,
            start: String::new(),
            end: String::new(),
            price: String::new(),
            days: [true; DAYS_PER_WEEK],
        }
    }

    fn of_band(band: &PriceBand) -> BandFields {
        BandFields {
            type_key: band.table_type_id.to_string(),
            start: format_minute_of_day(band.start_min),
            end: format_minute_of_day(band.end_min),
            price: band.price_per_minute.to_string(),
            days: days_to_flags(band.days),
        }
    }
}

fn days_to_flags(days: u8) -> [bool; DAYS_PER_WEEK] {
    std::array::from_fn(|index| days & (1 << index) != 0)
}

fn flags_to_days(flags: &[bool; DAYS_PER_WEEK]) -> u8 {
    flags
        .iter()
        .enumerate()
        .filter(|(_, is_on)| **is_on)
        .fold(0, |days, (index, _)| days | (1 << index))
}

fn fields_to_form(fields: &BandFields) -> Result<PriceBandForm, String> {
    let days = flags_to_days(&fields.days);
    let table_type_id = pick_chosen_id(&fields.type_key).ok_or_else(|| TYPE_MISSING.to_owned())?;
    let start_min = parse_minute_of_day(&fields.start).ok_or_else(|| START_INVALID.to_owned())?;
    let end_min = parse_minute_of_day(&fields.end).ok_or_else(|| END_INVALID.to_owned())?;
    let price_per_minute = parse_whole_vnd(PRICE_LABEL, &fields.price)?;
    if days == 0 {
        return Err(NO_DAY_CHOSEN.to_owned());
    }
    Ok(PriceBandForm {
        table_type_id,
        start_min,
        end_min,
        price_per_minute,
        days,
    })
}

fn describe_span(start_min: u16, end_min: u16) -> String {
    let start = format_minute_of_day(start_min);
    let end = format_minute_of_day(end_min);
    match start_min.cmp(&end_min) {
        Ordering::Equal => String::from("Cả ngày"),
        Ordering::Less => format!("{start} – {end}"),
        Ordering::Greater => format!("{start} – {end} (qua đêm)"),
    }
}

fn describe_band_span(band: &PriceBand) -> String {
    describe_span(band.start_min, band.end_min)
}

fn describe_band_days(days: u8) -> String {
    if days == PriceBand::EVERY_DAY {
        return String::from("Cả tuần");
    }
    DAY_LABELS
        .iter()
        .zip(days_to_flags(days))
        .filter(|(_, is_on)| *is_on)
        .map(|(label, _)| *label)
        .collect::<Vec<_>>()
        .join(", ")
}

fn describe_band_price(price: Vnd) -> String {
    format!("{} {MONEY_UNIT} mỗi phút", format_vnd(price))
}

fn describe_delete_question(band: &PriceBand) -> String {
    format!(
        "Xóa khung giờ giá {}?\n{}",
        describe_band_span(band),
        describe_band_price(band.price_per_minute)
    )
}

fn build_band_groups(catalog: &Catalog) -> Vec<BandGroup> {
    let mut types: Vec<&TableType> = catalog.table_types.iter().collect();
    types.sort_by_key(|table_type| table_type.sort);
    types
        .into_iter()
        .map(|table_type| {
            let mut bands: Vec<PriceBand> = catalog
                .price_bands
                .iter()
                .filter(|band| band.table_type_id == table_type.id)
                .cloned()
                .collect();
            bands.sort_by_key(|band| (band.start_min, band.end_min));
            BandGroup {
                table_type: table_type.clone(),
                bands,
            }
        })
        .collect()
}

#[component]
pub fn PriceBandsPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::CAIDAT_GIAGIO>
            <PriceBands />
        </RequirePerm>
    }
}

#[component]
fn PriceBands() -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let sync = use_sync();
    let groups = Memo::new(move |_| sync.catalog.with(build_band_groups));
    let selected = RwSignal::new(None::<PriceBand>);
    let preset_type_key = RwSignal::new(String::new());
    let is_create_open = RwSignal::new(false);
    let is_edit_open = RwSignal::new(false);
    let is_delete_open = RwSignal::new(false);
    let delete_message = Signal::derive(move || {
        selected.with(|band| {
            band.as_ref()
                .map(describe_delete_question)
                .unwrap_or_default()
        })
    });
    let confirm_delete = Callback::new(move |()| {
        let Some(band) = selected.get_untracked() else {
            return;
        };
        delete_entity(DeleteRequest {
            api,
            toast,
            path: fill_path_id(BAND_PATHS.item, &band.id),
            done_message: format!("Đã xóa khung giờ giá {}", describe_band_span(&band)),
        });
    });
    let open_create = Callback::new(move |table_type_id: Id| {
        preset_type_key.set(table_type_id.to_string());
        is_create_open.set(true);
    });
    let open_edit = Callback::new(move |band: PriceBand| {
        selected.set(Some(band));
        is_edit_open.set(true);
    });
    let open_delete = Callback::new(move |band: PriceBand| {
        selected.set(Some(band));
        is_delete_open.set(true);
    });
    view! {
        <section class="price-bands-page">
            <header class="page-header">
                <h1>"Khung giờ giá"</h1>
            </header>
            <p class="settings-hint">{BAND_NOTES}</p>
            <p class="settings-hint">{RUNNING_SESSION_PRICE_NOTE}</p>
            {move || {
                let groups = groups.get();
                if groups.is_empty() {
                    return view! {
                        <p class="empty-state">"Chưa có loại bàn nào, hãy thêm loại bàn trước"</p>
                    }
                        .into_any();
                }
                groups
                    .into_iter()
                    .map(|group| {
                        view! { <BandGroupSection group open_create open_edit open_delete /> }
                    })
                    .collect_view()
                    .into_any()
            }}
            <Sheet open=is_create_open title="Thêm khung giờ giá">
                <BandEditor
                    open=is_create_open
                    editing=Signal::stored(None::<PriceBand>)
                    preset_type_key
                />
            </Sheet>
            <Sheet open=is_edit_open title="Sửa khung giờ giá">
                <BandEditor
                    open=is_edit_open
                    editing=selected
                    preset_type_key=RwSignal::new(String::new())
                />
            </Sheet>
            <ConfirmDialog open=is_delete_open message=delete_message on_confirm=confirm_delete />
        </section>
    }
}

#[component]
fn BandGroupSection(
    group: BandGroup,
    open_create: Callback<Id>,
    open_edit: Callback<PriceBand>,
    open_delete: Callback<PriceBand>,
) -> impl IntoView {
    let BandGroup { table_type, bands } = group;
    let type_id = table_type.id;
    let rows = if bands.is_empty() {
        view! { <p class="empty-state">"Chưa có khung giờ, bàn tính giá mặc định"</p> }.into_any()
    } else {
        let rows = bands
            .into_iter()
            .map(|band| view! { <BandRow band open_edit open_delete /> })
            .collect_view();
        view! { <ul class="band-list">{rows}</ul> }.into_any()
    };
    view! {
        <section class="card band-group">
            <div class="section-toolbar">
                <h2 class="section-title">{table_type.name}</h2>
                <button
                    type="button"
                    class="button button-primary"
                    on:click=move |_| open_create.run(type_id.clone())
                >
                    "Thêm khung giờ"
                </button>
            </div>
            {rows}
        </section>
    }
}

#[component]
fn BandRow(
    band: PriceBand,
    open_edit: Callback<PriceBand>,
    open_delete: Callback<PriceBand>,
) -> impl IntoView {
    let span = describe_band_span(&band);
    let meta = format!(
        "{} • {}",
        describe_band_price(band.price_per_minute),
        describe_band_days(band.days)
    );
    let edit_target = band.clone();
    let delete_target = band;
    view! {
        <li class="band-row">
            <div class="entity-main">
                <span class="entity-name">{span}</span>
                <span class="entity-meta">{meta}</span>
            </div>
            <RowActions
                on_edit=Callback::new(move |()| open_edit.run(edit_target.clone()))
                on_delete=Callback::new(move |()| open_delete.run(delete_target.clone()))
            />
        </li>
    }
}

#[derive(Clone, Copy)]
struct BandInputs {
    type_key: RwSignal<String>,
    start: RwSignal<String>,
    end: RwSignal<String>,
    price: RwSignal<String>,
    days: [RwSignal<bool>; DAYS_PER_WEEK],
}

impl BandInputs {
    fn new() -> BandInputs {
        BandInputs {
            type_key: RwSignal::new(String::new()),
            start: RwSignal::new(String::new()),
            end: RwSignal::new(String::new()),
            price: RwSignal::new(String::new()),
            days: std::array::from_fn(|_| RwSignal::new(true)),
        }
    }

    fn show(&self, fields: BandFields) {
        self.type_key.set(fields.type_key);
        self.start.set(fields.start);
        self.end.set(fields.end);
        self.price.set(fields.price);
        for (input, is_on) in self.days.iter().zip(fields.days) {
            input.set(is_on);
        }
    }

    fn read(&self) -> BandFields {
        BandFields {
            type_key: self.type_key.get_untracked(),
            start: self.start.get_untracked(),
            end: self.end.get_untracked(),
            price: self.price.get_untracked(),
            days: self.days.map(|input| input.get_untracked()),
        }
    }

    fn select_every_day(&self) {
        for input in self.days {
            input.set(true);
        }
    }
}

#[component]
fn BandEditor(
    open: RwSignal<bool>,
    #[prop(into)] editing: Signal<Option<PriceBand>>,
    preset_type_key: RwSignal<String>,
) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let sync = use_sync();
    let editor = EditorState::new(open);
    let inputs = BandInputs::new();
    let type_options = Signal::derive(move || {
        sync.catalog.with(|catalog| {
            build_choice_options(
                catalog
                    .table_types
                    .iter()
                    .map(|table_type| (&table_type.id, table_type.name.as_str())),
            )
        })
    });
    Effect::new(move |_| {
        if open.get() {
            let fields = editing.get_untracked().map_or_else(
                || BandFields::blank(preset_type_key.get_untracked()),
                |band| BandFields::of_band(&band),
            );
            inputs.show(fields);
            editor.error_message.set(None);
        }
    });
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let form = match fields_to_form(&inputs.read()) {
            Ok(form) => form,
            Err(problem) => return editor.reject(problem),
        };
        let saved_message = format!(
            "Đã lưu khung giờ giá {}",
            describe_span(form.start_min, form.end_min)
        );
        save_entity(
            editor,
            SaveRequest {
                api,
                toast,
                paths: BAND_PATHS,
                editing_id: editing.get_untracked().map(|band| band.id),
                saved_message,
                form,
            },
        );
    };
    let day_boxes = DAY_LABELS
        .into_iter()
        .zip(inputs.days)
        .map(|(label, is_on)| {
            view! {
                <label class="day-chip">
                    <input type="checkbox" name=label bind:checked=is_on />
                    <span>{label}</span>
                </label>
            }
        })
        .collect_view();
    view! {
        <form novalidate on:submit=submit>
            <Field label="Loại bàn">
                <ChoiceSelect
                    selected=inputs.type_key
                    name="type"
                    all_label="Chọn loại bàn"
                    options=type_options
                />
            </Field>
            <div class="form-grid">
                <Field label="Từ giờ">
                    <input type="time" name="start" bind:value=inputs.start />
                </Field>
                <Field label="Đến giờ">
                    <input type="time" name="end" bind:value=inputs.end />
                </Field>
            </div>
            <Field label=PRICE_LABEL>
                <input type="text" inputmode="numeric" name="price" bind:value=inputs.price />
            </Field>
            <fieldset class="day-picker">
                <legend>"Ngày áp dụng"</legend>
                <div class="day-chips">{day_boxes}</div>
                <button
                    type="button"
                    class="button button-ghost"
                    on:click=move |_| inputs.select_every_day()
                >
                    "Chọn cả tuần"
                </button>
            </fieldset>
            <EditorFooter editor submit_label="Lưu khung giờ" />
        </form>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn band(start_min: u16, end_min: u16, days: u8) -> PriceBand {
        PriceBand {
            id: Id::from("b-1"),
            table_type_id: Id::from("pool"),
            start_min,
            end_min,
            price_per_minute: 1_200,
            days,
        }
    }

    fn filled_fields() -> BandFields {
        BandFields {
            type_key: String::from("pool"),
            start: String::from("08:00"),
            end: String::from("12:30"),
            price: String::from("1.200"),
            days: [true, true, true, true, true, false, false],
        }
    }

    fn problem_with(change: fn(&mut BandFields)) -> String {
        let mut fields = filled_fields();
        change(&mut fields);
        fields_to_form(&fields).unwrap_err()
    }

    #[test]
    fn the_span_says_all_day_overnight_or_the_plain_range() {
        assert_eq!(
            [
                describe_band_span(&band(480, 480, 127)),
                describe_band_span(&band(480, 720, 127)),
                describe_band_span(&band(1_320, 360, 127)),
            ],
            ["Cả ngày", "08:00 – 12:00", "22:00 – 06:00 (qua đêm)"]
        );
    }

    #[test]
    fn the_days_read_as_a_whole_week_or_the_chosen_weekdays() {
        assert_eq!(
            [
                describe_band_days(PriceBand::EVERY_DAY),
                describe_band_days(0b001_1111),
                describe_band_days(0b110_0000),
                describe_band_days(0b000_0001),
            ],
            ["Cả tuần", "T2, T3, T4, T5, T6", "T7, CN", "T2"]
        );
    }

    #[test]
    fn day_flags_and_the_stored_bitmask_convert_both_ways() {
        let flags = [true, false, true, false, false, false, true];
        assert_eq!(
            (flags_to_days(&flags), days_to_flags(0b100_0101)),
            (0b100_0101, flags)
        );
    }

    #[test]
    fn a_complete_form_turns_into_a_request_with_minutes_and_a_bitmask() {
        assert_eq!(
            fields_to_form(&filled_fields()),
            Ok(PriceBandForm {
                table_type_id: Id::from("pool"),
                start_min: 480,
                end_min: 750,
                price_per_minute: 1_200,
                days: 0b001_1111,
            })
        );
    }

    #[test]
    fn a_form_with_a_bad_field_says_which() {
        assert_eq!(
            [
                problem_with(|fields| fields.type_key = String::new()),
                problem_with(|fields| fields.start = String::new()),
                problem_with(|fields| fields.end = String::from("25:00")),
                problem_with(|fields| fields.price = String::from("abc")),
                problem_with(|fields| fields.days = [false; DAYS_PER_WEEK]),
            ],
            [
                "Vui lòng chọn loại bàn",
                "Giờ bắt đầu không hợp lệ",
                "Giờ kết thúc không hợp lệ",
                "Giá mỗi phút không hợp lệ",
                "Chọn ít nhất một ngày áp dụng",
            ]
        );
    }

    #[test]
    fn an_existing_band_fills_the_form_back_in() {
        let fields = BandFields::of_band(&band(1_320, 360, 0b100_0001));
        assert_eq!(
            fields,
            BandFields {
                type_key: String::from("pool"),
                start: String::from("22:00"),
                end: String::from("06:00"),
                price: String::from("1200"),
                days: [true, false, false, false, false, false, true],
            }
        );
    }

    #[test]
    fn bands_group_by_type_in_type_order_and_start_time_order() {
        let catalog = Catalog {
            table_types: vec![
                TableType {
                    id: Id::from("carom"),
                    name: String::from("Carom"),
                    sort: 2,
                },
                TableType {
                    id: Id::from("pool"),
                    name: String::from("Pool"),
                    sort: 1,
                },
            ],
            price_bands: vec![
                PriceBand {
                    id: Id::from("b-late"),
                    ..band(1_080, 1_320, 127)
                },
                PriceBand {
                    id: Id::from("b-early"),
                    ..band(480, 720, 127)
                },
                PriceBand {
                    id: Id::from("b-carom"),
                    table_type_id: Id::from("carom"),
                    ..band(0, 0, 127)
                },
            ],
            ..Catalog::default()
        };
        let shown: Vec<(String, Vec<String>)> = build_band_groups(&catalog)
            .into_iter()
            .map(|group| {
                (
                    group.table_type.name,
                    group
                        .bands
                        .into_iter()
                        .map(|band| band.id.to_string())
                        .collect(),
                )
            })
            .collect();
        assert_eq!(
            shown,
            vec![
                (
                    String::from("Pool"),
                    vec![String::from("b-early"), String::from("b-late")]
                ),
                (String::from("Carom"), vec![String::from("b-carom")]),
            ]
        );
    }
}
