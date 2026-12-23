use bia_core::catalog::Catalog;
use bia_core::clock::LocalClock;
use bia_core::ids::{Id, UtcMs};
use bia_core::ops::{Op, OpEnvelope};
use bia_core::outbox::Outbox;
use bia_core::perm;
use bia_core::state::{Flag, SalesState};
use bia_core::sync::{OpStatus, SyncIssue, paths};
use leptos::prelude::*;

use crate::api::use_api;
use crate::components::rejection::describe_rejection;
use crate::shell::{Banner, BannerKind, BannerMessage};
use crate::storage::{self, keys};
use crate::sync::{load_outbox, use_sync};
use crate::ui::{RequirePerm, render_table};

const NO_VALUE: &str = "—";
const PENDING_HEADERS: [&str; 4] = ["Giờ", "Bàn", "Thao tác", "Nhân viên"];
const ISSUE_HEADERS: [&str; 6] = ["Giờ", "Máy", "Bàn", "Thao tác", "Nhân viên", "Lý do"];

#[derive(Clone, Debug, PartialEq, Eq)]
struct IssueRow {
    at: String,
    device: String,
    table: String,
    action: &'static str,
    staff: String,
    reason: String,
}

impl IssueRow {
    fn to_pending_cells(&self) -> Vec<String> {
        vec![
            self.at.clone(),
            self.table.clone(),
            self.action.to_owned(),
            self.staff.clone(),
        ]
    }

    fn to_issue_cells(&self) -> Vec<String> {
        vec![
            self.at.clone(),
            self.device.clone(),
            self.table.clone(),
            self.action.to_owned(),
            self.staff.clone(),
            self.reason.clone(),
        ]
    }
}

struct RowContext<'a> {
    catalog: &'a Catalog,
    view: &'a SalesState,
    clock: LocalClock,
}

impl RowContext<'_> {
    fn env_to_row(&self, env: &OpEnvelope) -> IssueRow {
        IssueRow {
            at: format_local_time(&self.clock, env.client_ts),
            device: env.device_id.short().to_owned(),
            table: self.get_table_name(&env.op),
            action: describe_op_kind(&env.op),
            staff: self.get_staff_name(&env.actor_id),
            reason: String::new(),
        }
    }

    fn issue_to_row(&self, issue: &SyncIssue) -> IssueRow {
        IssueRow {
            device: issue
                .device_label
                .clone()
                .unwrap_or_else(|| issue.env.device_id.short().to_owned()),
            staff: issue
                .actor_name
                .clone()
                .unwrap_or_else(|| issue.env.actor_id.to_string()),
            reason: describe_issue_reason(issue.status, issue.reason.as_deref()),
            ..self.env_to_row(&issue.env)
        }
    }

    fn get_table_name(&self, op: &Op) -> String {
        let table_id = match op {
            Op::OpenTable(open) => Some(&open.table_id),
            Op::BookingCreate(create) => create.table_id.as_ref(),
            _ => op
                .session_id()
                .and_then(|session_id| self.view.sessions.get(session_id))
                .map(|session| &session.table_id)
                .or_else(|| {
                    op.booking_id()
                        .and_then(|booking_id| self.view.bookings.get(booking_id))
                        .and_then(|booking| booking.table_id.as_ref())
                }),
        };
        table_id
            .and_then(|table_id| self.catalog.table(table_id))
            .map_or_else(|| NO_VALUE.to_owned(), |table| table.name.clone())
    }

    fn get_staff_name(&self, staff_id: &Id) -> String {
        self.catalog
            .staff
            .iter()
            .find(|staff| &staff.id == staff_id)
            .map_or_else(|| staff_id.to_string(), |staff| staff.name.clone())
    }
}

fn format_local_time(clock: &LocalClock, at: UtcMs) -> String {
    format!(
        "{} {}",
        clock.local_date(at).format("%d/%m"),
        clock.local_hm(at)
    )
}

fn describe_op_kind(op: &Op) -> &'static str {
    match op {
        Op::OpenTable(_) => "Bật bàn",
        Op::StopTable(_) => "Tắt bàn",
        Op::ResumeTable(_) => "Bật lại bàn",
        Op::AddItems(_) => "Thêm đồ",
        Op::ReturnItem(_) => "Trả đồ",
        Op::PayBill(_) => "Thanh toán",
        Op::PauseTable(_) => "Tạm dừng bàn",
        Op::TransferTable(_) => "Chuyển bàn",
        Op::ChangeStart(_) => "Đổi giờ bắt đầu",
        Op::DeleteSegment(_) => "Xóa dòng giờ",
        Op::SetDiscounts(_) => "Đặt giảm giá",
        Op::BillCancelled(_) => "Hủy hóa đơn",
        Op::BillReopened(_) => "Mở lại hóa đơn",
        Op::BookingCreate(_) => "Tạo lượt đặt bàn",
        Op::BookingApprove(_) => "Duyệt đặt bàn",
        Op::BookingReject(_) => "Từ chối đặt bàn",
        Op::BookingReschedule(_) => "Dời lượt đặt bàn",
        Op::BookingArrive(_) => "Khách đặt bàn đã tới",
        Op::BookingCancel(_) => "Hủy đặt bàn",
    }
}

fn describe_flag(flag: Flag) -> &'static str {
    match flag {
        Flag::TableHasOtherSession => "Bàn đang có phiên khác",
        Flag::LineAfterPayment => "Thêm đồ sau khi đã thanh toán",
        Flag::DoublePayment => "Thanh toán hai lần",
        Flag::DuplicateStop => "Tắt bàn hai lần",
        Flag::DuplicateResume => "Bật lại bàn hai lần",
        Flag::DuplicateReturn => "Trả đồ hai lần",
        Flag::BookingConflict => "Đặt bàn trùng giờ hoặc lượt đã đổi trạng thái",
    }
}

fn describe_flag_names(names: &str) -> String {
    names
        .split(", ")
        .map(|name| {
            serde_json::from_value::<Flag>(serde_json::Value::from(name))
                .map_or_else(|_| name.to_owned(), |flag| describe_flag(flag).to_owned())
        })
        .collect::<Vec<String>>()
        .join(" · ")
}

fn describe_issue_reason(status: OpStatus, reason: Option<&str>) -> String {
    let reason = reason.unwrap_or_default();
    match status {
        OpStatus::Flagged => format!("Gắn cờ: {}", describe_flag_names(reason)),
        OpStatus::Rejected => format!("Bị từ chối: {}", describe_rejection(reason)),
        OpStatus::Applied | OpStatus::Duplicate => reason.to_owned(),
    }
}

fn describe_set_aside(set_aside_count: usize) -> BannerMessage {
    (set_aside_count > 0).then(|| {
        (
            format!(
                "Có {set_aside_count} hàng đợi cũ không đọc được, đã cất riêng trong trình duyệt (khóa {}.unreadable.*)",
                keys::OUTBOX
            ),
            BannerKind::Warning,
        )
    })
}

fn list_device_rows(outbox: &Outbox, context: &RowContext) -> (Vec<IssueRow>, Vec<IssueRow>) {
    let pending = outbox
        .pending
        .iter()
        .map(|env| context.env_to_row(env))
        .collect();
    let rejected = outbox
        .rejected
        .iter()
        .rev()
        .map(|rejected| IssueRow {
            reason: describe_issue_reason(OpStatus::Rejected, rejected.reason.as_deref()),
            ..context.env_to_row(&rejected.env)
        })
        .collect();
    (pending, rejected)
}

#[component]
pub fn SyncIssuesPage() -> impl IntoView {
    view! {
        <RequirePerm code=perm::HETHONG_LOG_XEM>
            <SyncIssues />
        </RequirePerm>
    }
}

#[component]
fn SyncIssues() -> impl IntoView {
    let sync = use_sync();
    let api = use_api();
    let device_rows = Memo::new(move |_| {
        sync.view.track();
        let outbox = load_outbox();
        sync.catalog.with(|catalog| {
            sync.view.with(|view| {
                let context = RowContext {
                    catalog,
                    view,
                    clock: catalog.clock(),
                };
                list_device_rows(&outbox, &context)
            })
        })
    });
    let set_aside_count = Memo::new(move |_| {
        sync.pending.track();
        storage::count_set_aside(keys::OUTBOX)
    });
    let server_issues =
        LocalResource::new(
            move || async move { api.get::<Vec<SyncIssue>>(paths::SYNC_ISSUES).await },
        );
    let server_rows = move || {
        let fetched = server_issues.get()?;
        Some(fetched.map(|issues| {
            sync.catalog.with(|catalog| {
                sync.view.with(|view| {
                    let context = RowContext {
                        catalog,
                        view,
                        clock: catalog.clock(),
                    };
                    issues
                        .iter()
                        .map(|issue| context.issue_to_row(issue))
                        .collect::<Vec<IssueRow>>()
                })
            })
        }))
    };
    view! {
        <section class="sync-page">
            <header class="page-header">
                <h1>"Đồng bộ"</h1>
                <button type="button" class="button" on:click=move |_| server_issues.refetch()>
                    "Tải lại"
                </button>
            </header>
            <h2 class="section-title">
                {move || format!("Thao tác chờ gửi trên máy này ({})", sync.pending.get())}
            </h2>
            {move || {
                device_rows
                    .with(|(pending, _)| {
                        render_table(
                            &PENDING_HEADERS,
                            pending.iter().map(IssueRow::to_pending_cells).collect(),
                            "Không có thao tác nào chờ gửi",
                        )
                    })
            }}
            <h2 class="section-title">"Thao tác máy chủ từ chối trên máy này"</h2>
            {move || {
                device_rows
                    .with(|(_, rejected)| {
                        render_table(
                            &ISSUE_HEADERS,
                            rejected.iter().map(IssueRow::to_issue_cells).collect(),
                            "Không có thao tác nào bị từ chối",
                        )
                    })
            }}
            <Banner message=Signal::derive(move || describe_set_aside(set_aside_count.get())) />
            <h2 class="section-title">"Vấn đề đồng bộ trên máy chủ"</h2>
            {move || match server_rows() {
                None => view! { <p class="empty-state">"Đang tải…"</p> }.into_any(),
                Some(Err(error)) => {
                    let message = Some((
                        format!("Không tải được danh sách từ máy chủ: {error}"),
                        BannerKind::Error,
                    ));
                    view! { <Banner message=Signal::stored(message) /> }.into_any()
                }
                Some(Ok(rows)) => {
                    render_table(
                        &ISSUE_HEADERS,
                        rows.iter().map(IssueRow::to_issue_cells).collect(),
                        "Không có vấn đề nào",
                    )
                }
            }}
        </section>
    }
}

#[cfg(test)]
mod tests {
    use bia_core::outbox::RejectedOp;
    use bia_core::testkit::{self, ids, local_time, sample_catalog};

    use bia_core::state::OpError;
    use bia_core::sync::reasons;

    use super::*;

    const DEVICE: &str = "0193b2c4-7a1e-7c3f-9d2a-5e6f7a8b9c0d";

    fn open_env() -> OpEnvelope {
        testkit::env(
            DEVICE,
            1,
            ids::CASHIER,
            testkit::open_table(&sample_catalog(), "sess-a", ids::TABLE_1, local_time(14, 5)),
        )
    }

    fn water_env() -> OpEnvelope {
        testkit::env(
            DEVICE,
            2,
            ids::CASHIER,
            testkit::add_items(
                &sample_catalog(),
                "sess-a",
                &[(ids::WATER, 1)],
                local_time(14, 20),
            ),
        )
    }

    fn rows_of_a_device_with_one_pending_and_one_rejected_op() -> (Vec<IssueRow>, Vec<IssueRow>) {
        let catalog = sample_catalog();
        let view = testkit::state_after(vec![open_env().op]);
        let mut outbox = Outbox::new(Id::from(DEVICE));
        outbox.pending.push(water_env());
        outbox.rejected.push(RejectedOp {
            env: open_env(),
            reason: Some(format!("{} BANHANG.MOBAN", reasons::MISSING_PERMISSION)),
        });
        let context = RowContext {
            catalog: &catalog,
            view: &view,
            clock: catalog.clock(),
        };
        list_device_rows(&outbox, &context)
    }

    fn server_issue_row(device_label: Option<&str>, actor_name: Option<&str>) -> IssueRow {
        let catalog = sample_catalog();
        let view = SalesState::default();
        let context = RowContext {
            catalog: &catalog,
            view: &view,
            clock: catalog.clock(),
        };
        context.issue_to_row(&SyncIssue {
            seq: 7,
            env: open_env(),
            status: OpStatus::Flagged,
            reason: Some(String::from("table_has_other_session")),
            actor_name: actor_name.map(str::to_owned),
            device_label: device_label.map(str::to_owned),
        })
    }

    fn rejection_texts() -> Vec<String> {
        [
            format!("{} staff-404", reasons::UNKNOWN_STAFF),
            format!(
                "{}: unknown variant `teleport_table`",
                reasons::UNREADABLE_OP
            ),
            OpError::UnknownLine.to_string(),
            OpError::AlreadyBilled.to_string(),
            String::from("something new"),
        ]
        .iter()
        .map(|reason| describe_issue_reason(OpStatus::Rejected, Some(reason)))
        .collect()
    }

    #[test]
    fn a_pending_op_shows_its_time_table_action_and_staff() {
        let (pending, _) = rows_of_a_device_with_one_pending_and_one_rejected_op();
        assert_eq!(
            pending,
            vec![IssueRow {
                at: String::from("12/12 14:20"),
                device: String::from("9c0d"),
                table: String::from("Bàn 1"),
                action: "Thêm đồ",
                staff: String::from("Thu ngân 1"),
                reason: String::new(),
            }]
        );
    }

    #[test]
    fn a_rejected_op_on_this_device_shows_its_reason_in_vietnamese() {
        let (_, rejected) = rows_of_a_device_with_one_pending_and_one_rejected_op();
        assert_eq!(
            rejected
                .iter()
                .map(|row| (row.action, row.reason.as_str()))
                .collect::<Vec<_>>(),
            vec![("Bật bàn", "Bị từ chối: Thiếu quyền BANHANG.MOBAN")]
        );
    }

    #[test]
    fn a_server_issue_names_the_device_label_and_staff_or_falls_back_to_their_ids() {
        assert_eq!(
            server_issue_row(Some("Quầy"), Some("Chủ quán")),
            IssueRow {
                at: String::from("12/12 14:05"),
                device: String::from("Quầy"),
                table: String::from("Bàn 1"),
                action: "Bật bàn",
                staff: String::from("Chủ quán"),
                reason: String::from("Gắn cờ: Bàn đang có phiên khác"),
            }
        );
        assert_eq!(
            [server_issue_row(None, None)].map(|row| (row.device, row.staff)),
            [(String::from("9c0d"), String::from(ids::CASHIER))]
        );
    }

    #[test]
    fn each_rejection_reason_reads_in_vietnamese_and_an_unknown_one_stays_as_sent() {
        assert_eq!(
            rejection_texts(),
            vec![
                String::from("Bị từ chối: Nhân viên không tồn tại hoặc đã bị khóa"),
                String::from(
                    "Bị từ chối: Máy chủ không đọc được thao tác (ứng dụng trên máy này đã cũ?)"
                ),
                String::from("Bị từ chối: Không tìm thấy dòng đồ"),
                String::from("Bị từ chối: Lượt giờ đã tính tiền"),
                String::from("Bị từ chối: something new"),
            ]
        );
    }

    #[test]
    fn several_flags_are_listed_in_vietnamese() {
        assert_eq!(
            describe_issue_reason(
                OpStatus::Flagged,
                Some("line_after_payment, double_payment")
            ),
            "Gắn cờ: Thêm đồ sau khi đã thanh toán · Thanh toán hai lần"
        );
    }
}
