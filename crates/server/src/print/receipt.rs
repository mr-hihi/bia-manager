use bia_core::bill::{BillDraft, compute_bill, list_payment_rows};
use bia_core::catalog::{Catalog, ClubSettings};
use bia_core::ids::{Id, UtcMs};
use bia_core::money::{MONEY_UNIT, Vnd, format_vnd};
use bia_core::ops::{PayMethod, name_pay_method};
use bia_core::print::RECEIPT_ROOT_ID;
use bia_core::state::{Bill, Session, describe_bill_number};

use crate::store::sales::{PLAY_LINE_NAME, PLAY_LINE_UNIT};

const RETAIL_BUYER: &str = "Bán cho người tiêu dùng";
const DATE_FORMAT: &str = "%d/%m/%Y";
const RECEIPT_HEAD: &str = r#"<!doctype html>
<html lang="vi">
<head>
<meta charset="utf-8">
<title>Hóa đơn</title>
<style>
@page { size: 80mm auto; margin: 0; }
html, body { margin: 0; padding: 0; background: #fff; color: #000; }
body { font: 12px/1.35 system-ui, "Segoe UI", Arial, sans-serif; }
.receipt { box-sizing: border-box; width: 72mm; margin: 0 auto; padding: 3mm 0; }
.shop { text-align: center; }
.shop-name { font-size: 15px; font-weight: 700; }
h1 { margin: 3mm 0 2mm; font-size: 14px; text-align: center; }
.row { display: flex; justify-content: space-between; gap: 2mm; }
.row span:last-child { text-align: right; }
table { width: 100%; margin: 2mm 0; border-collapse: collapse; }
th, td { padding: 0.5mm 0; text-align: left; vertical-align: top; }
th { border-bottom: 1px solid #000; font-weight: 600; }
.num { text-align: right; white-space: nowrap; }
.totals { border-top: 1px dashed #000; padding-top: 1mm; }
.grand-total { margin-top: 1mm; font-size: 14px; font-weight: 700; }
.qr { margin-top: 3mm; text-align: center; }
.qr svg { display: block; width: 40mm; height: 40mm; margin: 0 auto; }
.thanks { margin-top: 3mm; text-align: center; }
</style>
</head>
"#;
const THANKS_HTML: &str = r#"<p class="thanks">Cảm ơn quý khách, hẹn gặp lại!</p>"#;
const QR_HINT: &str = "Quét mã để chuyển khoản";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiptKind {
    Final,
    Temp,
}

impl ReceiptKind {
    fn title(self) -> &'static str {
        match self {
            ReceiptKind::Final => "HÓA ĐƠN THANH TOÁN",
            ReceiptKind::Temp => "PHIẾU TẠM TÍNH",
        }
    }

    fn staff_label(self) -> &'static str {
        match self {
            ReceiptKind::Final => "Thu ngân",
            ReceiptKind::Temp => "Nhân viên",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiptData {
    pub kind: ReceiptKind,
    pub number: Option<String>,
    pub at: UtcMs,
    pub table_name: String,
    pub staff_name: String,
    pub draft: BillDraft,
    pub method: Option<PayMethod>,
}

impl ReceiptData {
    pub fn from_bill(bill: &Bill, catalog: &Catalog) -> ReceiptData {
        ReceiptData {
            kind: ReceiptKind::Final,
            number: Some(describe_bill_number(bill)),
            at: bill.paid_at,
            table_name: get_table_name(catalog, &bill.table_id),
            staff_name: get_staff_name(catalog, &bill.cashier_id),
            draft: bill.draft.clone(),
            method: Some(bill.method),
        }
    }

    pub fn from_session(session: &Session, catalog: &Catalog, at: UtcMs) -> ReceiptData {
        ReceiptData {
            kind: ReceiptKind::Temp,
            number: None,
            at,
            table_name: get_table_name(catalog, &session.table_id),
            staff_name: get_staff_name(catalog, &session.opened_by),
            draft: compute_bill(&session.bill_input(catalog, at)),
            method: None,
        }
    }
}

fn get_table_name(catalog: &Catalog, table_id: &Id) -> String {
    catalog
        .table(table_id)
        .map(|table| table.name.clone())
        .unwrap_or_default()
}

fn get_staff_name(catalog: &Catalog, staff_id: &Id) -> String {
    catalog
        .staff_brief(staff_id)
        .map(|staff| staff.name.clone())
        .unwrap_or_default()
}

pub fn render_receipt(club: &ClubSettings, receipt: &ReceiptData, qr_svg: Option<&str>) -> String {
    let body = [
        render_shop_header(club),
        format!("<h1>{}</h1>", receipt.kind.title()),
        render_facts(club, receipt),
        render_lines(&receipt.draft),
        render_totals(receipt),
        qr_svg.map(render_qr_block).unwrap_or_default(),
        String::from(THANKS_HTML),
    ]
    .concat();
    format!(
        "{RECEIPT_HEAD}<body><main id=\"{RECEIPT_ROOT_ID}\" class=\"receipt\">{body}</main></body></html>"
    )
}

fn render_shop_header(club: &ClubSettings) -> String {
    let labelled_lines = [
        ("", club.address.as_str()),
        ("Hotline: ", club.hotline.as_str()),
        ("MST: ", club.tax_code.as_str()),
        ("Mã địa điểm: ", club.location_code.as_str()),
    ];
    let lines: String = labelled_lines
        .iter()
        .filter(|(_, value)| !value.trim().is_empty())
        .map(|(label, value)| format!("<div>{label}{}</div>", escape_html(value)))
        .collect();
    format!(
        "<header class=\"shop\"><div class=\"shop-name\">{}</div>{lines}</header>",
        escape_html(&club.name)
    )
}

fn render_facts(club: &ClubSettings, receipt: &ReceiptData) -> String {
    let clock = club.clock();
    let at = format!(
        "{} {}",
        clock.local_date(receipt.at).format(DATE_FORMAT),
        clock.local_hm(receipt.at)
    );
    let mut facts = Vec::new();
    if let Some(number) = &receipt.number {
        facts.push(("Số HĐ", number.clone()));
    }
    facts.push(("Thời gian", at));
    facts.push(("Bàn", receipt.table_name.clone()));
    if !receipt.staff_name.is_empty() {
        facts.push((receipt.kind.staff_label(), receipt.staff_name.clone()));
    }
    if receipt.kind == ReceiptKind::Final {
        facts.push(("Người mua", String::from(RETAIL_BUYER)));
    }
    facts
        .iter()
        .map(|(label, value)| render_row(label, value))
        .collect()
}

fn render_lines(draft: &BillDraft) -> String {
    let play_rows = draft.play_lines.iter().map(|play| {
        render_line_row(
            PLAY_LINE_NAME,
            &format!("{} {PLAY_LINE_UNIT}", play.minutes),
            "",
            play.amount,
        )
    });
    let item_rows = draft.item_lines.iter().map(|item| {
        render_line_row(
            &item.name,
            &item.qty.to_string(),
            &format_vnd(item.unit_price),
            item.amount,
        )
    });
    let rows: String = play_rows.chain(item_rows).collect();
    format!(
        "<table class=\"lines\"><thead><tr><th>Tên</th><th class=\"num\">SL</th>\
         <th class=\"num\">Đ.giá</th><th class=\"num\">T.tiền</th></tr></thead>\
         <tbody>{rows}</tbody></table>"
    )
}

fn render_line_row(name: &str, qty: &str, unit_price: &str, amount: Vnd) -> String {
    format!(
        "<tr><td>{}</td><td class=\"num\">{}</td><td class=\"num\">{unit_price}</td>\
         <td class=\"num\">{}</td></tr>",
        escape_html(name),
        escape_html(qty),
        format_vnd(amount)
    )
}

fn render_totals(receipt: &ReceiptData) -> String {
    let draft = &receipt.draft;
    let mut rows = list_payment_rows(draft);
    if draft.rounding != 0 {
        rows.push(("Làm tròn", draft.rounding));
    }
    let amounts: String = rows
        .iter()
        .map(|(label, amount)| render_row(label, &format_vnd(*amount)))
        .collect();
    let method = receipt
        .method
        .map(|method| render_row("Thanh toán", &capitalize_first(name_pay_method(method))))
        .unwrap_or_default();
    format!(
        "<section class=\"totals\">{amounts}<div class=\"row grand-total\"><span>Tổng cộng</span>\
         <span>{}{MONEY_UNIT}</span></div>{method}</section>",
        format_vnd(draft.total)
    )
}

fn capitalize_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn render_qr_block(qr_svg: &str) -> String {
    format!("<div class=\"qr\">{qr_svg}<div>{QR_HINT}</div></div>")
}

fn render_row(label: &str, value: &str) -> String {
    format!(
        "<div class=\"row\"><span>{}</span><span>{}</span></div>",
        escape_html(label),
        escape_html(value)
    )
}

fn escape_html(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            other => escaped.push(other),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use bia_core::state::SalesState;
    use bia_core::testkit::{self, ids, local_time, sample_catalog};

    use super::*;

    const SESSION: &str = "sess-a";

    fn table_with_water() -> SalesState {
        let catalog = sample_catalog();
        testkit::state_after(vec![
            testkit::open_table(&catalog, SESSION, ids::TABLE_1, local_time(14, 0)),
            testkit::add_items(&catalog, SESSION, &[(ids::WATER, 2)], local_time(14, 5)),
        ])
    }

    fn paid_bill(bill_no: Option<i64>) -> Bill {
        let mut state = table_with_water();
        let payment = testkit::pay_cash(&state, &sample_catalog(), SESSION, local_time(15, 1));
        let env = testkit::env("dev-a", 3, ids::CASHIER, payment);
        state.apply(&env, &sample_catalog()).unwrap();
        let mut bill = state.bills.into_values().next().unwrap();
        bill.bill_no = bill_no;
        bill
    }

    fn shop() -> ClubSettings {
        ClubSettings {
            name: String::from("Bi-a <Mẫu> & Club"),
            address: String::from("1 Đường Mẫu"),
            hotline: String::from("0900000000"),
            tax_code: String::from("0101234567"),
            ..ClubSettings::default()
        }
    }

    fn bill_receipt_html(bill_no: Option<i64>, qr_svg: Option<&str>) -> String {
        let receipt = ReceiptData::from_bill(&paid_bill(bill_no), &sample_catalog());
        render_receipt(&shop(), &receipt, qr_svg)
    }

    fn temp_receipt() -> ReceiptData {
        let state = table_with_water();
        ReceiptData::from_session(
            &state.sessions[&Id::from(SESSION)],
            &sample_catalog(),
            local_time(14, 30),
        )
    }

    fn temp_receipt_parts() -> (ReceiptKind, Option<String>, String, Option<PayMethod>, Vnd) {
        let receipt = temp_receipt();
        (
            receipt.kind,
            receipt.number,
            receipt.staff_name,
            receipt.method,
            receipt.draft.total,
        )
    }

    #[test]
    fn a_bill_receipt_takes_the_number_table_cashier_and_draft_of_the_bill() {
        let bill = paid_bill(Some(12));
        assert_eq!(
            ReceiptData::from_bill(&bill, &sample_catalog()),
            ReceiptData {
                kind: ReceiptKind::Final,
                number: Some(String::from("12")),
                at: local_time(15, 1),
                table_name: String::from("Bàn 1"),
                staff_name: String::from("Thu ngân 1"),
                draft: bill.draft.clone(),
                method: Some(PayMethod::Cash),
            }
        );
    }

    #[test]
    fn a_temp_receipt_prices_the_session_at_the_print_time_without_a_number() {
        assert_eq!(
            temp_receipt_parts(),
            (
                ReceiptKind::Temp,
                None,
                String::from("Thu ngân 1"),
                None,
                48_000
            )
        );
    }

    #[test]
    fn the_receipt_html_names_the_shop_escaped_and_groups_amounts_with_dots() {
        let html = bill_receipt_html(Some(12), None);
        assert!(html.contains("Bi-a &lt;Mẫu&gt; &amp; Club"));
        assert!(html.contains("<span>Số HĐ</span><span>12</span>"));
        assert!(html.contains("<span>Tổng cộng</span><span>76.000đ</span>"));
        assert!(
            html.contains(
                "<td>Nước suối</td><td class=\"num\">2</td><td class=\"num\">10.000</td>"
            )
        );
        assert!(html.contains("<span>Người mua</span><span>Bán cho người tiêu dùng</span>"));
        assert!(html.contains("<span>Thời gian</span><span>12/12/2026 15:01</span>"));
    }

    #[test]
    fn the_receipt_html_is_rooted_where_the_print_station_looks_and_sized_for_k80() {
        let html = bill_receipt_html(Some(12), None);
        assert!(html.contains("<main id=\"receipt\" class=\"receipt\">"));
        assert!(html.contains("@page { size: 80mm auto; margin: 0; }"));
        assert!(html.contains("HÓA ĐƠN THANH TOÁN"));
    }

    #[test]
    fn the_receipt_prints_the_payment_method_with_a_capital_first_letter() {
        let html = bill_receipt_html(Some(12), None);
        assert!(html.contains("<span>Thanh toán</span><span>Tiền mặt</span>"));
        assert_eq!(
            [PayMethod::Cash, PayMethod::Transfer]
                .map(|method| capitalize_first(name_pay_method(method))),
            ["Tiền mặt", "Chuyển khoản"]
        );
    }

    #[test]
    fn a_bill_without_an_official_number_shows_its_provisional_code() {
        assert!(bill_receipt_html(None, None).contains("<span>Số HĐ</span><span>ev-a-3</span>"));
    }

    #[test]
    fn the_receipt_has_a_qr_only_when_one_is_given() {
        assert!(!bill_receipt_html(Some(12), None).contains("class=\"qr\""));
        assert!(
            bill_receipt_html(Some(12), Some("<svg>qr</svg>")).contains(
                "<div class=\"qr\"><svg>qr</svg><div>Quét mã để chuyển khoản</div></div>"
            )
        );
    }

    #[test]
    fn a_temp_receipt_has_its_own_title_and_no_buyer() {
        let html = render_receipt(&shop(), &temp_receipt(), None);
        assert!(html.contains("PHIẾU TẠM TÍNH"));
        assert!(html.contains("<span>Nhân viên</span><span>Thu ngân 1</span>"));
        assert!(!html.contains("Người mua"));
        assert!(!html.contains("Số HĐ"));
    }

    #[test]
    fn empty_shop_details_are_left_out() {
        let html = render_receipt(&ClubSettings::default(), &temp_receipt(), None);
        assert!(!html.contains("MST: "));
        assert!(!html.contains("Hotline: "));
    }
}
