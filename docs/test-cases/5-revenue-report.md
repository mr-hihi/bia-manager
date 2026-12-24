# 5. Revenue report — test cases

Shared data: director "Chủ quán"; manager "Dũng" (role Quản lý, holds `DOANHTHU.XEM`); cashier "An" (role Thu Ngân, does not hold it). "Bàn 1" is of type "Bàn lỗ" at 950đ a minute outside 08:00 – 12:00; product "Nước tăng lực" 40.000đ.

A report covers a week (Monday to Sunday), a month or a quarter; `offset` 0 is the current period, -1 the one before. A business day runs from 08:00 to 07:59 of the next calendar day. A bill belongs to the business day it was paid in, a purchase to the business day it was recorded in.

| Request | Permission | Answer |
|---|---|---|
| `GET /api/reports/revenue?kind=&offset=` | `DOANHTHU.XEM` | 200 with the report; `by_day` holds 1 row per business day of the period, also for a day without sales |
| `GET /api/reports/revenue/export?kind=&offset=` | `DOANHTHU.XEM` | 200 with an `.xlsx` file of the same rows |

| Column | Field of `by_day` | Figure |
|---|---|---|
| Tiền Giờ | `game` | play money of the paid bills, before discounts |
| Tiền Đồ | `product` | item money of the paid bills, before discounts |
| Giảm Giá Game | `discount_game` | discounts on the play money |
| Giảm Giá Đồ | `discount_product` | discounts on the item money |
| Mua Đồ | `purchases` | total of the purchase documents that are not deleted |
| Thực Thu | `received` − `purchases` | what the guests paid (rounding, service fee and VAT included) less Mua Đồ; negative when the club bought for more than it took in |

A cancelled bill is in no figure.

## Figure cards

### TC-REV-06: The cards of the period
- **App:** Counter PC, pages "Báo cáo doanh thu", "Trang chủ"
- **Precondition:** Today 2 Nước tăng lực were sold for 80.000đ and a purchase of 50.000đ was recorded; Bàn 1 is running
- **Steps:**
  1. As the manager, open the report of this week
  2. Open "Trang chủ"
- **Expected:**
  - Step 1 shows exactly 8 cards in this order: "Doanh thu", "Tiền giờ", "Tiền đồ", "Giảm giờ", "Giảm đồ", "Mua đồ", "Thực nhận", "Số hóa đơn", each compared with "kỳ trước"
  - "Thực nhận" is what the guests paid, 80.000đ, not less the 50.000đ of "Mua đồ", and carries the line "Chưa trừ Mua đồ"
  - Step 2 shows "Dự kiến", then the first 7 cards of step 1 in the same order compared with "hôm qua", then "Đang chơi" and "Số hóa đơn"; "Dự kiến" and "Đang chơi" are not compared
- **Run:** manual — layout of the page

## Daily table

### TC-REV-01: The figures of one day
- **App:** Counter PC, page "Báo cáo doanh thu"
- **Precondition:** Yesterday Bàn 1 played from 14:00 to 15:00, ordered 2 Nước tăng lực, and was paid at 15:00 with a discount of 7.000đ on the play and 10.000đ on the items
- **Steps:**
  1. As the manager, open the report of the week that holds yesterday
- **Expected:**
  - API: `GET /api/reports/revenue?kind=week` answers 200 with 7 rows in `by_day`, Monday first
  - The row of yesterday: Tiền Giờ 57.000đ, Tiền Đồ 80.000đ, Giảm Giá Game 7.000đ, Giảm Giá Đồ 10.000đ, Mua Đồ 0đ, Thực Thu 120.000đ
  - The row of the day before yesterday holds 0đ in every column

### TC-REV-02: Purchases of the day
- **App:** Counter PC, pages "Nhập hàng", "Báo cáo doanh thu"
- **Precondition:** Today 2 Nước tăng lực were sold for 80.000đ
- **Steps:**
  1. As the manager, record a purchase of 10 Nước tăng lực at 5.000đ and one of 10 at 9.000đ
  2. As the director, delete the second purchase
  3. As the manager, open the report of this week
- **Expected:**
  - The row of today: Mua Đồ 50.000đ, Thực Thu 30.000đ

### TC-REV-03: A bill paid before 08:00
- **App:** Counter PC, page "Báo cáo doanh thu"
- **Precondition:** Yesterday a bill of 1 Nước tăng lực was paid at 07:59 and a bill of 2 Nước tăng lực at 08:00
- **Steps:**
  1. As the manager, open the report of the week that holds yesterday, and the week before when yesterday was a Monday
- **Expected:**
  - The row of the day before yesterday: Tiền Đồ 40.000đ; the row of yesterday: Tiền Đồ 80.000đ

### TC-REV-07: The daily table and its export button
- **App:** Counter PC, pages "Báo cáo doanh thu", "Trang chủ"
- **Precondition:** Today 2 Nước tăng lực were sold for 80.000đ and a purchase of 50.000đ was recorded
- **Steps:**
  1. As the manager, open the report of this week and click "Xuất Excel"
  2. Click "◀", then "Tháng", and click "Xuất Excel" after each
  3. Open "Trang chủ"
- **Expected:**
  - Below the chart, "Bảng doanh thu theo ngày" shows the title "Báo Cáo Doanh Thu Từ 08:00:00 (Monday) đến 07:59:00 (next Monday)", the button "Xuất Excel" and a table of 9 columns: STT, Ngày Bắt Đầu, Ngày Kết Thúc, Tiền Giờ, Tiền Đồ, Giảm Giá Game, Giảm Giá Đồ, Mua Đồ, Thực Thu
  - The table holds 1 row per day, numbered from 1, with its first and last minute as in TC-REV-04 and its money as "80.000"; the row of today holds 0, 80.000, 0, 0, 50.000, 30.000
  - The last row is empty but for "Tổng cộng" under Mua Đồ and 30.000 under Thực Thu; below the table stands "Thực Thu là tiền khách đã trả, đã làm tròn, trừ Mua Đồ"
  - The chart has no "Xem bảng số liệu"
  - After each click of step 2 the title, the rows and the name of the saved file are those of the period on screen; the cells of a file are those of the table
  - The chart of the last 7 days on "Trang chủ" still opens its table with "Xem bảng số liệu"
- **Run:** manual — layout of the page

## Revenue Excel export

### TC-REV-04: Download the period
- **App:** Counter PC, page "Báo cáo doanh thu"
- **Precondition:** Today 2 Nước tăng lực were sold for 80.000đ and a purchase of 50.000đ was recorded
- **Steps:**
  1. As the manager, download the file of this week, this month and this quarter
- **Expected:**
  - API: all three answer 200 with an Excel file named after the first and last day, such as `doanh-thu-2026-03-01_2026-03-31.xlsx`
  - Row 1 of the week file: "Báo Cáo Doanh Thu Từ 08:00:00 (Monday) đến 07:59:00 (next Monday)", dates as `dd/mm/yyyy`
  - Row 2: STT, Ngày Bắt Đầu, Ngày Kết Thúc, Tiền Giờ, Tiền Đồ, Giảm Giá Game, Giảm Giá Đồ, Mua Đồ, Thực Thu
  - Then 1 row per day, numbered from 1, its first and last minute written as "01/03/2026 8:00:00 SA" and "02/03/2026 7:59:00 SA", its money as numbers; the row of today holds 0, 80000, 0, 0, 50000, 30000
  - The last row holds "Tổng cộng" under Mua Đồ and 30000 under Thực Thu

### TC-REV-05: Requests that are refused
- **App:** Counter PC, page "Báo cáo doanh thu"
- **Precondition:** none
- **Steps:**
  1. As An, open the report of this week and download its file
  2. As the manager, open the report and download the file of a day, then of a year
- **Expected:**
  - API: both requests of An answer 403 `forbidden`
  - API: all four of the manager answer 400 `invalid_input` with "Kỳ báo cáo phải là tuần, tháng hoặc quý"
