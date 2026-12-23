use bia_core::clock::LocalClock;
use bia_core::inventory::{
    DocFilter, DocInput, DocKind, DocLine, DocLineInput, DocList, MAX_DOC_NOTE_CHARS, StockDoc,
    Supplier, Warehouse, describe_qty,
};
use bia_core::money::format_money;
use bia_core::perm;
use bia_core::sync::{fill_path_id, paths};
use chrono::NaiveDate;
use leptos::ev::SubmitEvent;
use leptos::prelude::*;

use crate::api::{use_api, use_auth};
use crate::components::admin_form::{
    DeleteRequest, EditorFooter, EditorState, EntityPaths, RowActions, SaveRequest, Switch,
    delete_entity_then, save_entity_then,
};
use crate::components::doc_lines::DocLinesEditor;
use crate::components::load_state::{
    OFFLINE_INVENTORY_TEXT, OnlineOnly, ServerOnlyNote, derive_is_server_unreachable,
    render_online_state,
};
use crate::components::period_filter::{PeriodChoice, PeriodFilter, PeriodInput};
use crate::components::report_cards::ReloadBar;
use crate::components::report_filters::NO_DAYS_TEXT;
use crate::sync::use_sync;
use crate::ui::{
    ChipOption, ChoiceSelect, ConfirmDialog, DataTable, Field, Sheet, pick_chosen_id, use_toast,
};

const MAX_SUMMARY_LINES: usize = 3;
const NO_SUPPLIER_TEXT: &str = "—";
const WAREHOUSE_MISSING: &str = "Vui lòng chọn kho";
const PURCHASE_HEADERS: [&str; 9] = [
    "Mã phiếu",
    "Thời gian",
    "Nhà cung cấp",
    "Kho",
    "Mặt hàng",
    "Tổng tiền",
    "Thanh toán",
    "Người tạo",
    "",
];
const STOCK_OUT_HEADERS: [&str; 7] = [
    "Mã phiếu",
    "Thời gian",
    "Kho",
    "Mặt hàng",
    "Ghi chú",
    "Người tạo",
    "",
];

#[derive(Clone, Copy)]
pub struct DocTexts {
    pub kind: DocKind,
    pub heading: &'static str,
    pub create_label: &'static str,
    pub edit_title: &'static str,
    pub count_label: &'static str,
    pub empty_text: &'static str,
    pub paths: EntityPaths,
    pub add_perm: &'static str,
    pub edit_perm: &'static str,
    pub remove_perm: &'static str,
}

impl DocTexts {
    fn has_money(&self) -> bool {
        self.kind == DocKind::Purchase
    }

    fn headers(&self) -> Vec<&'static str> {
        if self.has_money() {
            PURCHASE_HEADERS.to_vec()
        } else {
            STOCK_OUT_HEADERS.to_vec()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DocFields {
    pub supplier: String,
    pub warehouse: String,
    pub note: String,
    pub paid: bool,
    pub lines: Vec<DocLineInput>,
}

pub fn fields_of_doc(doc: &StockDoc) -> DocFields {
    DocFields {
        supplier: doc
            .supplier_id
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default(),
        warehouse: doc.warehouse.to_string(),
        note: doc.note.clone(),
        paid: doc.paid,
        lines: doc
            .lines
            .iter()
            .map(|line| DocLineInput {
                product_id: line.product_id.clone(),
                unit: line.unit.clone(),
                qty: line.qty,
                price: line.price,
            })
            .collect(),
    }
}

pub fn fields_to_input(kind: DocKind, fields: &DocFields) -> Result<DocInput, String> {
    let warehouse = fields
        .warehouse
        .parse::<i32>()
        .map_err(|_| WAREHOUSE_MISSING.to_owned())?;
    let is_purchase = kind == DocKind::Purchase;
    let input = DocInput {
        warehouse,
        supplier_id: pick_chosen_id(&fields.supplier).filter(|_| is_purchase),
        note: fields.note.trim().to_owned(),
        paid: is_purchase && fields.paid,
        lines: fields.lines.clone(),
    };
    match input.describe_problem() {
        Some(problem) => Err(problem),
        None => Ok(input),
    }
}

pub fn build_doc_filter(
    days: (NaiveDate, NaiveDate),
    supplier: &str,
    warehouse: &str,
) -> DocFilter {
    DocFilter {
        from: days.0,
        to: days.1,
        supplier: pick_chosen_id(supplier),
        warehouse: warehouse.parse().ok(),
    }
}

pub fn summarize_doc_lines(lines: &[DocLine]) -> String {
    let shown = lines
        .iter()
        .take(MAX_SUMMARY_LINES)
        .map(|line| format!("{} × {}", line.name, describe_qty(line.qty)))
        .collect::<Vec<_>>()
        .join(", ");
    match lines.len().saturating_sub(MAX_SUMMARY_LINES) {
        0 => shown,
        more => format!("{shown}, +{more} món"),
    }
}

fn describe_warehouse(warehouses: &[Warehouse], id: i32) -> String {
    warehouses
        .iter()
        .find(|warehouse| warehouse.id == id)
        .map_or_else(|| format!("Kho {id}"), |warehouse| warehouse.name.clone())
}

pub fn describe_doc_totals(texts: &DocTexts, list: &DocList) -> String {
    let count = format!("{} {}", list.count, texts.count_label);
    if texts.has_money() {
        return format!("{count} | Tổng {}", format_money(list.total));
    }
    count
}

pub fn describe_doc_cells(
    texts: &DocTexts,
    doc: &StockDoc,
    warehouses: &[Warehouse],
    clock: &LocalClock,
) -> Vec<String> {
    let time = clock.describe_date_time(doc.at);
    let warehouse = describe_warehouse(warehouses, doc.warehouse);
    let lines = summarize_doc_lines(&doc.lines);
    if texts.has_money() {
        let payment = if doc.paid {
            "Đã trả"
        } else {
            "Chưa trả"
        };
        return vec![
            doc.code.clone(),
            time,
            doc.supplier_name
                .clone()
                .unwrap_or_else(|| NO_SUPPLIER_TEXT.to_owned()),
            warehouse,
            lines,
            format_money(doc.total),
            payment.to_owned(),
            doc.created_by.clone(),
        ];
    }
    vec![
        doc.code.clone(),
        time,
        warehouse,
        lines,
        doc.note.clone(),
        doc.created_by.clone(),
    ]
}

fn describe_delete_question(kind: DocKind, doc: &StockDoc) -> String {
    format!(
        "Xóa phiếu {} {}?\nPhiếu sẽ không còn trong danh sách và không được tính vào tồn kho.",
        kind.label(),
        doc.code
    )
}

#[component]
pub fn StockDocsPage(texts: DocTexts) -> impl IntoView {
    view! {
        <section class="stock-docs-page">
            <header class="page-header">
                <h1>{texts.heading}</h1>
            </header>
            <OnlineOnly text=OFFLINE_INVENTORY_TEXT>
                <StockDocsView texts />
            </OnlineOnly>
        </section>
    }
}

#[component]
fn StockDocsView(texts: DocTexts) -> impl IntoView {
    let api = use_api();
    let auth = use_auth();
    let sync = use_sync();
    let toast = use_toast();
    let period = PeriodInput::new(PeriodChoice::Today);
    let supplier = RwSignal::new(String::new());
    let warehouse = RwSignal::new(String::new());
    let filter = Memo::new(move |_| {
        let clock = sync.catalog.with(|catalog| catalog.clock());
        let days = period.read_business_days(&clock, sync.now())?;
        Some(build_doc_filter(days, &supplier.get(), &warehouse.get()))
    });
    let warehouses = LocalResource::new(move || async move {
        api.get::<Vec<Warehouse>>(paths::INVENTORY_WAREHOUSES).await
    });
    let suppliers = LocalResource::new(move || async move {
        if texts.has_money() {
            api.get::<Vec<Supplier>>(paths::INVENTORY_SUPPLIERS).await
        } else {
            Ok(Vec::new())
        }
    });
    let docs = LocalResource::new(move || {
        let path = filter
            .get()
            .map(|filter| format!("{}{}", texts.paths.collection, filter.to_query()));
        async move {
            match path {
                Some(path) => api.get::<DocList>(&path).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let reload = Callback::new(move |()| docs.refetch());
    let is_unreachable = derive_is_server_unreachable(docs);
    let warehouse_list =
        Signal::derive(move || warehouses.get().and_then(Result::ok).unwrap_or_default());
    let warehouse_options = Signal::derive(move || {
        warehouse_list
            .get()
            .into_iter()
            .map(|warehouse| ChipOption {
                key: warehouse.id.to_string(),
                label: warehouse.name,
                count: None,
            })
            .collect::<Vec<_>>()
    });
    let supplier_options = Signal::derive(move || {
        suppliers
            .get()
            .and_then(Result::ok)
            .unwrap_or_default()
            .into_iter()
            .map(|supplier| ChipOption {
                key: supplier.id.to_string(),
                label: supplier.name,
                count: None,
            })
            .collect::<Vec<_>>()
    });
    let selected = RwSignal::new(None::<StockDoc>);
    let is_create_open = RwSignal::new(false);
    let is_edit_open = RwSignal::new(false);
    let is_delete_open = RwSignal::new(false);
    let delete_message = Signal::derive(move || {
        selected.with(|doc| {
            doc.as_ref()
                .map(|doc| describe_delete_question(texts.kind, doc))
                .unwrap_or_default()
        })
    });
    let confirm_delete = Callback::new(move |()| {
        let Some(doc) = selected.get_untracked() else {
            return;
        };
        delete_entity_then(
            DeleteRequest {
                api,
                toast,
                path: fill_path_id(texts.paths.item, &doc.id),
                done_message: format!("Đã xóa phiếu {} {}", texts.kind.label(), doc.code),
            },
            move || reload.run(()),
        );
    });
    let open_edit = Callback::new(move |doc: StockDoc| {
        selected.set(Some(doc));
        is_edit_open.set(true);
    });
    let open_delete = Callback::new(move |doc: StockDoc| {
        selected.set(Some(doc));
        is_delete_open.set(true);
    });
    view! {
        <PeriodFilter input=period />
        <div class="form-grid">
            {texts
                .has_money()
                .then(|| {
                    view! {
                        <Field label="Nhà cung cấp">
                            <ChoiceSelect
                                selected=supplier
                                name="supplier"
                                all_label="Tất cả nhà cung cấp"
                                options=supplier_options
                            />
                        </Field>
                    }
                })}
            <Field label="Kho">
                <ChoiceSelect
                    selected=warehouse
                    name="warehouse"
                    all_label="Tất cả kho"
                    options=warehouse_options
                />
            </Field>
        </div>
        <div class="section-toolbar">
            <Show when=move || auth.can(texts.add_perm)>
                <button
                    type="button"
                    class="button button-primary"
                    disabled=move || is_unreachable.get()
                    on:click=move |_| is_create_open.set(true)
                >
                    {texts.create_label}
                </button>
            </Show>
            <ServerOnlyNote is_unreachable />
        </div>
        <ReloadBar on_reload=reload />
        {move || {
            render_online_state(
                OFFLINE_INVENTORY_TEXT,
                docs.get(),
                "Không tải được danh sách phiếu",
                |loaded| match loaded {
                    Some(list) => {
                        view! {
                            <DocTable
                                texts
                                list
                                warehouses=warehouse_list
                                open_edit
                                open_delete
                            />
                        }
                            .into_any()
                    }
                    None => view! { <p class="empty-state">{NO_DAYS_TEXT}</p> }.into_any(),
                },
            )
        }}
        <Sheet open=is_create_open title=texts.create_label>
            <DocEditor
                texts
                open=is_create_open
                editing=Signal::stored(None)
                suppliers=supplier_options
                warehouses=warehouse_options
                on_saved=reload
            />
        </Sheet>
        <Sheet open=is_edit_open title=texts.edit_title>
            <DocEditor
                texts
                open=is_edit_open
                editing=selected
                suppliers=supplier_options
                warehouses=warehouse_options
                on_saved=reload
            />
        </Sheet>
        <ConfirmDialog open=is_delete_open message=delete_message on_confirm=confirm_delete />
    }
}

#[component]
fn DocTable(
    texts: DocTexts,
    list: DocList,
    warehouses: Signal<Vec<Warehouse>>,
    open_edit: Callback<StockDoc>,
    open_delete: Callback<StockDoc>,
) -> impl IntoView {
    let sync = use_sync();
    let auth = use_auth();
    let clock = sync.catalog.with_untracked(|catalog| catalog.clock());
    let summary = describe_doc_totals(&texts, &list);
    let can_edit = Signal::derive(move || auth.can(texts.edit_perm));
    let can_remove = Signal::derive(move || auth.can(texts.remove_perm));
    let is_empty = list.rows.is_empty();
    let docs = list.rows;
    let rows = move || {
        let names = warehouses.get();
        docs.iter()
            .map(|doc| {
                let cells = describe_doc_cells(&texts, doc, &names, &clock)
                    .into_iter()
                    .map(|cell| view! { <td>{cell}</td> })
                    .collect_view();
                let edit_doc = doc.clone();
                let delete_doc = doc.clone();
                view! {
                    <tr>
                        {cells} <td>
                            <RowActions
                                on_edit=Callback::new(move |()| open_edit.run(edit_doc.clone()))
                                on_delete=Callback::new(move |()| {
                                    open_delete.run(delete_doc.clone())
                                })
                                can_edit
                                can_delete=can_remove
                            />
                        </td>
                    </tr>
                }
            })
            .collect_view()
    };
    view! {
        <p class="report-summary">{summary}</p>
        {if is_empty {
            view! { <p class="empty-state">{texts.empty_text}</p> }.into_any()
        } else {
            view! { <DataTable headers=texts.headers()>{rows}</DataTable> }.into_any()
        }}
    }
}

#[component]
fn DocEditor(
    texts: DocTexts,
    open: RwSignal<bool>,
    #[prop(into)] editing: Signal<Option<StockDoc>>,
    #[prop(into)] suppliers: Signal<Vec<ChipOption>>,
    #[prop(into)] warehouses: Signal<Vec<ChipOption>>,
    on_saved: Callback<()>,
) -> impl IntoView {
    let api = use_api();
    let toast = use_toast();
    let editor = EditorState::new(open);
    let supplier = RwSignal::new(String::new());
    let warehouse = RwSignal::new(String::new());
    let note = RwSignal::new(String::new());
    let paid = RwSignal::new(false);
    let lines = RwSignal::new(Vec::<DocLineInput>::new());
    Effect::new(move |_| {
        if open.get() {
            let fields = editing
                .get_untracked()
                .map(|doc| fields_of_doc(&doc))
                .unwrap_or_default();
            supplier.set(fields.supplier);
            warehouse.set(fields.warehouse);
            note.set(fields.note);
            paid.set(fields.paid);
            lines.set(fields.lines);
            editor.error_message.set(None);
        }
    });
    let submit = move |event: SubmitEvent| {
        event.prevent_default();
        let fields = DocFields {
            supplier: supplier.get_untracked(),
            warehouse: warehouse.get_untracked(),
            note: note.get_untracked(),
            paid: paid.get_untracked(),
            lines: lines.get_untracked(),
        };
        let input = match fields_to_input(texts.kind, &fields) {
            Ok(input) => input,
            Err(problem) => return editor.reject(problem),
        };
        save_entity_then(
            editor,
            SaveRequest {
                api,
                toast,
                paths: texts.paths,
                editing_id: editing.get_untracked().map(|doc| doc.id),
                saved_message: format!("Đã lưu phiếu {}", texts.kind.label()),
                form: input,
            },
            move || on_saved.run(()),
        );
    };
    view! {
        <form novalidate on:submit=submit>
            {texts
                .has_money()
                .then(|| {
                    view! {
                        <Field label="Nhà cung cấp">
                            <ChoiceSelect
                                selected=supplier
                                name="supplier"
                                all_label="Không chọn nhà cung cấp"
                                options=suppliers
                            />
                        </Field>
                    }
                })}
            <Field label="Kho*">
                <ChoiceSelect
                    selected=warehouse
                    name="warehouse"
                    all_label="Chọn kho"
                    options=warehouses
                />
            </Field>
            <DocLinesEditor lines with_price=texts.has_money() />
            <Field label="Ghi chú">
                <input
                    type="text"
                    name="note"
                    maxlength=MAX_DOC_NOTE_CHARS
                    bind:value=note
                />
            </Field>
            {texts
                .has_money()
                .then(|| view! { <Switch label="Đã trả tiền" name="paid" checked=paid /> })}
            <EditorFooter editor submit_label="Lưu phiếu" />
        </form>
    }
}

pub const PURCHASE_TEXTS: DocTexts = DocTexts {
    kind: DocKind::Purchase,
    heading: "Nhập hàng",
    create_label: "Nhập hàng",
    edit_title: "Sửa phiếu nhập",
    count_label: "đơn nhập",
    empty_text: "Chưa có phiếu nhập nào trong khoảng này",
    paths: EntityPaths {
        collection: paths::INVENTORY_PURCHASES,
        item: paths::INVENTORY_PURCHASE,
    },
    add_perm: perm::HANGHOA_NHAPKHO_THEM,
    edit_perm: perm::HANGHOA_NHAPKHO_SUA,
    remove_perm: perm::HANGHOA_NHAPKHO_XOA,
};

pub const STOCK_OUT_TEXTS: DocTexts = DocTexts {
    kind: DocKind::Out,
    heading: "Xuất kho",
    create_label: "Xuất kho",
    edit_title: "Sửa phiếu xuất",
    count_label: "đơn xuất",
    empty_text: "Chưa có phiếu xuất nào trong khoảng này",
    paths: EntityPaths {
        collection: paths::INVENTORY_STOCK_OUTS,
        item: paths::INVENTORY_STOCK_OUT,
    },
    add_perm: perm::HANGHOA_XUATKHO_THEM,
    edit_perm: perm::HANGHOA_XUATKHO_SUA,
    remove_perm: perm::HANGHOA_XUATKHO_XOA,
};

#[cfg(test)]
mod tests {
    use bia_core::ids::Id;
    use bia_core::testkit::local_time;

    use super::*;

    fn doc_line(name: &str, qty: f64, price: i64) -> DocLine {
        DocLine {
            product_id: Id::from("prd-1"),
            name: name.to_owned(),
            unit: String::from("Chai"),
            qty,
            price,
            amount: (qty * price as f64) as i64,
        }
    }

    fn doc(kind: DocKind, lines: Vec<DocLine>) -> StockDoc {
        StockDoc {
            id: Id::from("doc-1"),
            code: String::from("PN-20261212-001"),
            kind,
            warehouse: 1,
            supplier_id: Some(Id::from("sup-1")),
            supplier_name: Some(String::from("Cô Lan")),
            at: local_time(14, 20),
            business_day: NaiveDate::from_ymd_opt(2026, 12, 12).unwrap(),
            note: String::from("giao sáng"),
            paid: true,
            total: 370_000,
            created_by: String::from("Chủ quán"),
            lines,
        }
    }

    fn warehouses() -> Vec<Warehouse> {
        vec![
            Warehouse {
                id: 0,
                name: String::from("Kho Bar"),
            },
            Warehouse {
                id: 1,
                name: String::from("Kho Bếp"),
            },
        ]
    }

    fn input_line(qty: f64) -> DocLineInput {
        DocLineInput {
            product_id: Id::from("prd-1"),
            unit: String::from("Chai"),
            qty,
            price: 5_000,
        }
    }

    #[test]
    fn a_purchase_row_reads_each_column_in_the_header_order() {
        let cells = describe_doc_cells(
            &PURCHASE_TEXTS,
            &doc(
                DocKind::Purchase,
                vec![
                    doc_line("Nước suối", 24.0, 5_000),
                    doc_line("Cà phê", 2.5, 1),
                ],
            ),
            &warehouses(),
            &LocalClock::default(),
        );
        assert_eq!(
            cells,
            [
                "PN-20261212-001",
                "12/12/2026 14:20",
                "Cô Lan",
                "Kho Bếp",
                "Nước suối × 24, Cà phê × 2,5",
                "370.000 đ",
                "Đã trả",
                "Chủ quán"
            ]
            .map(str::to_owned)
        );
        assert_eq!(cells.len() + 1, PURCHASE_HEADERS.len());
    }

    #[test]
    fn a_stock_out_row_has_the_note_and_no_money() {
        let cells = describe_doc_cells(
            &STOCK_OUT_TEXTS,
            &doc(DocKind::Out, vec![doc_line("Nước suối", 3.0, 0)]),
            &warehouses(),
            &LocalClock::default(),
        );
        assert_eq!(
            cells,
            [
                "PN-20261212-001",
                "12/12/2026 14:20",
                "Kho Bếp",
                "Nước suối × 3",
                "giao sáng",
                "Chủ quán"
            ]
            .map(str::to_owned)
        );
        assert_eq!(cells.len() + 1, STOCK_OUT_HEADERS.len());
    }

    #[test]
    fn a_purchase_without_supplier_and_unpaid_reads_a_dash_and_not_paid() {
        let bare = StockDoc {
            supplier_name: None,
            paid: false,
            warehouse: 7,
            ..doc(DocKind::Purchase, Vec::new())
        };
        let cells = describe_doc_cells(
            &PURCHASE_TEXTS,
            &bare,
            &warehouses(),
            &LocalClock::default(),
        );
        assert_eq!(
            (cells[2].as_str(), cells[3].as_str(), cells[6].as_str()),
            ("—", "Kho 7", "Chưa trả")
        );
    }

    #[test]
    fn the_lines_summary_shows_three_lines_and_counts_the_rest() {
        let lines: Vec<DocLine> = (1..=5)
            .map(|number| doc_line(&format!("Món {number}"), f64::from(number), 1))
            .collect();
        assert_eq!(
            summarize_doc_lines(&lines),
            "Món 1 × 1, Món 2 × 2, Món 3 × 3, +2 món"
        );
        assert_eq!(summarize_doc_lines(&lines[..1]), "Món 1 × 1");
        assert_eq!(summarize_doc_lines(&[]), "");
    }

    #[test]
    fn the_totals_line_counts_the_documents_and_adds_the_money_for_purchases_only() {
        let list = DocList {
            rows: Vec::new(),
            count: 3,
            total: 1_250_000,
        };
        assert_eq!(
            describe_doc_totals(&PURCHASE_TEXTS, &list),
            "3 đơn nhập | Tổng 1.250.000 đ"
        );
        assert_eq!(describe_doc_totals(&STOCK_OUT_TEXTS, &list), "3 đơn xuất");
    }

    #[test]
    fn the_filter_takes_the_days_and_only_the_supplier_and_warehouse_that_are_chosen() {
        let day = |day| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        assert_eq!(
            build_doc_filter((day(1), day(12)), "sup-1", "1"),
            DocFilter {
                from: day(1),
                to: day(12),
                supplier: Some(Id::from("sup-1")),
                warehouse: Some(1),
            }
        );
        assert_eq!(
            build_doc_filter((day(1), day(12)), "", ""),
            DocFilter {
                from: day(1),
                to: day(12),
                supplier: None,
                warehouse: None,
            }
        );
    }

    #[test]
    fn a_purchase_form_needs_a_warehouse_and_a_line_and_keeps_the_supplier() {
        let fields = DocFields {
            supplier: String::from("sup-1"),
            warehouse: String::from("0"),
            note: String::from("  giao sáng "),
            paid: true,
            lines: vec![input_line(2.5)],
        };
        assert_eq!(
            fields_to_input(DocKind::Purchase, &fields),
            Ok(DocInput {
                warehouse: 0,
                supplier_id: Some(Id::from("sup-1")),
                note: String::from("giao sáng"),
                paid: true,
                lines: vec![input_line(2.5)],
            })
        );
        assert_eq!(
            fields_to_input(
                DocKind::Purchase,
                &DocFields {
                    warehouse: String::new(),
                    ..fields.clone()
                }
            ),
            Err(String::from("Vui lòng chọn kho"))
        );
        assert_eq!(
            fields_to_input(
                DocKind::Purchase,
                &DocFields {
                    lines: Vec::new(),
                    ..fields.clone()
                }
            ),
            Err(String::from("Vui lòng thêm ít nhất một dòng hàng"))
        );
        assert_eq!(
            fields_to_input(
                DocKind::Purchase,
                &DocFields {
                    lines: vec![input_line(0.0)],
                    ..fields
                }
            ),
            Err(String::from(
                "Số lượng phải lớn hơn 0 và không quá 1.000.000"
            ))
        );
    }

    #[test]
    fn a_stock_out_form_drops_the_supplier_and_the_paid_flag() {
        let fields = DocFields {
            supplier: String::from("sup-1"),
            warehouse: String::from("1"),
            note: String::new(),
            paid: true,
            lines: vec![input_line(1.0)],
        };
        let input = fields_to_input(DocKind::Out, &fields).unwrap();
        assert_eq!((input.supplier_id, input.paid), (None, false));
    }

    #[test]
    fn the_fields_of_a_document_read_back_into_the_same_input() {
        let found = doc(DocKind::Purchase, vec![doc_line("Nước suối", 24.0, 5_000)]);
        assert_eq!(
            fields_to_input(DocKind::Purchase, &fields_of_doc(&found)),
            Ok(DocInput {
                warehouse: 1,
                supplier_id: Some(Id::from("sup-1")),
                note: String::from("giao sáng"),
                paid: true,
                lines: vec![DocLineInput {
                    product_id: Id::from("prd-1"),
                    unit: String::from("Chai"),
                    qty: 24.0,
                    price: 5_000,
                }],
            })
        );
    }

    #[test]
    fn the_delete_question_names_the_kind_and_the_code() {
        assert_eq!(
            describe_delete_question(DocKind::Out, &doc(DocKind::Out, Vec::new())),
            "Xóa phiếu xuất PN-20261212-001?\nPhiếu sẽ không còn trong danh sách và không được tính vào tồn kho."
        );
    }

    #[test]
    fn the_two_kinds_are_guarded_by_their_own_permission_codes() {
        assert_eq!(
            [PURCHASE_TEXTS, STOCK_OUT_TEXTS].map(|texts| (
                texts.add_perm,
                texts.edit_perm,
                texts.remove_perm
            )),
            [
                (
                    "HANGHOA.NHAPKHO.THEM",
                    "HANGHOA.NHAPKHO.SUA",
                    "HANGHOA.NHAPKHO.XOA"
                ),
                (
                    "HANGHOA.XUATKHO.THEM",
                    "HANGHOA.XUATKHO.SUA",
                    "HANGHOA.XUATKHO.XOA"
                ),
            ]
        );
    }
}
