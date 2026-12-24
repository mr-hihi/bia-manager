# Test cases

1 file per domain of the [business docs](business.md); each group is a feature of the domain's map. Every test case has 1 scripted test, joined by its ID (`TC-SHA-01` ↔ `tc_sha_01_…`).

| # | Domain | Test cases | Test script |
|---|---|---|---|
| 1 | Giao ca & chấm công (Shift handover & attendance) | [1-shift-attendance](test-cases/1-shift-attendance.md) | `crates/server/tests/shift_attendance.rs` |
| 2 | Tính lương (Payroll) | [2-payroll](test-cases/2-payroll.md) | `crates/server/tests/payroll.rs` |
| 3 | Bán hàng (Sales) | [3-sales](test-cases/3-sales.md) | `crates/server/tests/sales.rs` |
| 4 | Thực đơn (Menu) | [4-menu](test-cases/4-menu.md) | `crates/server/tests/menu.rs` |
| 5 | Báo cáo doanh thu (Revenue report) | [5-revenue-report](test-cases/5-revenue-report.md) | `crates/server/tests/revenue_report.rs` |

Run 1 script: `cargo test -p bia-server --test shift_attendance`. Run 1 test case: add its ID, `cargo test -p bia-server --test shift_attendance tc_sha_19`.
