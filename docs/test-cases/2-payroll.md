# 2. Payroll — test cases

Shared data: director "Chủ quán"; cashiers "An" and "Bình" (role Thu Ngân); manager "Dũng" (role Quản lý, holds `NHANVIEN.LUONG`). "Last month" is the calendar month before the one the test runs in. A payroll line holds `staff_id`, `staff_name`, `minutes`, `pay`, `adjustment`, `adjustment_note`, `total`, `has_rate` and `unresolved_count`.

## Hourly rate

### TC-PAY-01: Set an hourly rate
- **App:** Counter PC, page "Bảng lương"
- **Precondition:** An has no rate
- **Steps:**
  1. As the manager, set 25.000đ / giờ for An from day 1 of last month
  2. Set 26.000đ / giờ for An from the same day
- **Expected:**
  - API: `POST /api/payroll/rates` answers 200 both times
  - API: `GET /api/payroll/rates` lists 1 rate of An: 26000 from day 1 of last month
  - "Nhật ký" holds `PAY_RATE_CHANGE` ("Đổi đơn giá giờ")

### TC-PAY-02: A raise in the middle of the month
- **App:** Counter PC, page "Bảng lương"
- **Precondition:** An worked 480 minutes on day 10 and 480 minutes on day 20 of last month
- **Steps:**
  1. Set 25.000đ / giờ from day 1 and 30.000đ / giờ from day 20
  2. Open last month
- **Expected:**
  - An: 960 minutes, pay 440.000đ (8 h × 25.000 + 8 h × 30.000)

### TC-PAY-03: Rates that are refused
- **App:** Counter PC, page "Bảng lương"
- **Precondition:** An has no rate
- **Steps:**
  1. Set a rate of 0, then 10.000.001, then a rate for a staff id that does not exist
- **Expected:**
  - API: the first two answer 400 `invalid_input`, the third 404 `not_found`; no rate is recorded

## Monthly pay

### TC-PAY-04: Hours × rate, rounded to 1.000đ
- **App:** Counter PC, page "Bảng lương"
- **Precondition:** 25.000đ / giờ for An and Bình; last month An worked 190 minutes, Bình 455 minutes
- **Steps:**
  1. As the manager, open last month
- **Expected:**
  - API: `GET /api/payroll?month=YYYY-MM` answers 200
  - An: 3 giờ 10 phút, pay 79.000đ (79.166đ rounded down)
  - Bình: 7 giờ 35 phút, pay 190.000đ (189.583đ rounded up)

### TC-PAY-05: Staff without a rate
- **App:** Counter PC, page "Bảng lương"
- **Precondition:** An worked 480 minutes last month and has no rate
- **Steps:**
  1. Open last month
- **Expected:**
  - An: 480 minutes, "Chưa có đơn giá", pay 0đ

### TC-PAY-06: Rows without a leaving time are not paid
- **App:** Counter PC, page "Bảng lương"
- **Precondition:** 25.000đ / giờ for An; last month An has 1 row of 480 minutes and 1 row "Quên chấm về"
- **Steps:**
  1. Open last month
- **Expected:**
  - An: 480 minutes, pay 200.000đ, 1 row to fix (`unresolved_count` 1)

### TC-PAY-07: A shift over the end of the month
- **App:** Counter PC, page "Bảng lương"
- **Precondition:** 25.000đ / giờ for An; An worked from 20:00 on the last day of the month before last to 02:00 on day 1 of last month
- **Steps:**
  1. Open the month before last, then last month
- **Expected:**
  - The month before last holds An with 360 minutes, pay 150.000đ
  - Last month holds 0 minutes of An

### TC-PAY-08: Payroll needs "Xem / sửa lương"
- **App:** Counter PC
- **Precondition:** Thu Ngân does not hold `NHANVIEN.LUONG`
- **Steps:**
  1. As An, request the payroll, the rates, a new rate, an adjustment, the closing, the reopening and the export
- **Expected:**
  - API: all seven answer 403 `forbidden`; the menu has no "Bảng lương"

## Bonus or deduction

### TC-PAY-09: Add and deduct with a note
- **App:** Counter PC, page "Bảng lương"
- **Precondition:** 25.000đ / giờ for An and Bình; each worked 480 minutes last month
- **Steps:**
  1. Set +100.000đ "Thưởng" for An and -50.000đ "Tạm ứng" for Bình
  2. Set +120.000đ "Thưởng lễ" for An
- **Expected:**
  - API: `PUT /api/payroll/adjustments` answers 200
  - An: pay 200.000đ, adjustment 120.000đ "Thưởng lễ", total 320.000đ
  - Bình: total 150.000đ

### TC-PAY-10: An adjustment needs a note
- **App:** Counter PC, page "Bảng lương"
- **Precondition:** An worked 480 minutes last month
- **Steps:**
  1. Set +100.000đ for An with a blank note, then with a note of 301 characters
- **Expected:**
  - API: both answer 400 `invalid_input`; An's adjustment stays 0đ

## Payroll Excel export

### TC-PAY-11: Export a month
- **App:** Counter PC, page "Bảng lương"
- **Precondition:** 25.000đ / giờ for An; An worked 480 minutes last month
- **Steps:**
  1. As the manager, open last month and click "Xuất Excel"
- **Expected:**
  - API: `GET /api/payroll/export?month=YYYY-MM` answers 200 with an `.xlsx` file holding An

## Close the month

### TC-PAY-12: Close last month
- **App:** Counter PC, page "Bảng lương"
- **Precondition:** 25.000đ / giờ for An; An worked 480 minutes last month
- **Steps:**
  1. As the manager, open last month, click "Chốt lương" and confirm
- **Expected:**
  - API: `POST /api/payroll/close` answers 200; the month shows "Đã chốt" with pay 200.000đ
  - "Nhật ký" holds `PAYROLL_CLOSE` ("Chốt lương")

### TC-PAY-13: A closed month refuses changes
- **App:** Counter PC, pages "Bảng lương" and "Giờ công"
- **Precondition:** Last month is closed; An has a row in it
- **Steps:**
  1. Correct An's row of last month
  2. Set a rate for An from day 1 of last month
  3. Set an adjustment for An in last month
  4. Close last month again
- **Expected:**
  - API: all four answer 409 `month_closed`; pay and hours of last month are unchanged

### TC-PAY-14: Rows to fix block the closing
- **App:** Counter PC, page "Bảng lương"
- **Precondition:** Bình has a row "Quên chấm về" last month
- **Steps:**
  1. Click "Chốt lương" for last month
- **Expected:**
  - API: 409 `unresolved_attendance`; the message names Bình; the month stays open

### TC-PAY-15: Only a finished month can be closed
- **App:** Counter PC, page "Bảng lương"
- **Precondition:** none
- **Steps:**
  1. Close the current month
- **Expected:**
  - API: 400 `invalid_input`; the month stays open

## Reopen the month

### TC-PAY-16: Reopen, fix, close again
- **App:** Counter PC, page "Bảng lương"
- **Precondition:** 25.000đ / giờ for An; last month is closed with 480 minutes of An
- **Steps:**
  1. Click "Mở lại" for last month and confirm
  2. Correct An's row to 420 minutes, reason "Về sớm"
  3. Close last month again
- **Expected:**
  - API: `POST /api/payroll/reopen` answers 200; the month is open again
  - After step 3 the month is "Đã chốt": 420 minutes, pay 175.000đ
  - "Nhật ký" holds `PAYROLL_REOPEN` ("Mở lại lương")
