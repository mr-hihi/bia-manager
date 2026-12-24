# 1. Shift handover & attendance — test cases

Shared data: director "Chủ quán"; cashiers "An" and "Bình" (role Thu Ngân); waiter "Chi" (role Phục vụ, with every `BANHANG` permission unticked for these cases, so Chi neither sells nor holds the drawer); manager "Dũng" (role Quản lý). Times are relative to the moment the test runs. An attendance row holds `staff_id`, `staff_name`, `day`, `clock_in_at`, `clock_out_at`, `minutes`, `way_in` (`login` / `handover` / `start` / `counter`), `way_out` (`handover` / `end_day` / `leave`), `status` and `reason`. `minutes` counts from the minute of the clock-in to the minute of the leaving time, seconds left out, so it always equals the difference between the two times on the screen.

| `status` | Label |
|---|---|
| `working` | Đang làm |
| `left` | Đã về |
| `forgotten` | Quên chấm về |
| `corrected` | Đã sửa |

## Automatic clock-in

### TC-SHA-01: Login opens an attendance row
- **App:** Counter PC, page "Đăng nhập"
- **Precondition:** An has no open attendance row; the role holds "Chấm công" (`NHANVIEN.CHAMCONG`)
- **Steps:**
  1. Log in as An
- **Expected:**
  - API: `POST /api/auth/login` answers 200
  - "Giờ công" shows 1 row of An, "Đang làm", way in "login", no leaving time, no total
  - "Nhật ký" holds `CLOCK_IN` ("Chấm giờ vào")

### TC-SHA-02: Login again while working keeps the first clock-in
- **App:** Counter PC, then a phone
- **Precondition:** An clocked in 2 hours ago on the counter PC
- **Steps:**
  1. Log in as An on a phone
- **Expected:**
  - An still has exactly 1 row, with the clock-in of 2 hours ago

### TC-SHA-03: Login after leaving starts a second row
- **App:** Counter PC
- **Precondition:** An handed the shift over to Bình
- **Steps:**
  1. Log in as An again
- **Expected:**
  - An has 2 rows: 1 "Đã về" and 1 "Đang làm"

### TC-SHA-04: Turn attendance on for a role
- **App:** Counter PC, page "Phân quyền"
- **Precondition:** "Chấm công" is unticked for the role Phục vụ
- **Steps:**
  1. Log in as Chi
  2. As the director, tick "Chấm công" for Phục vụ and save
  3. Log in as Chi again
- **Expected:**
  - After step 1 Chi has no row
  - After step 3 Chi has 1 row "Đang làm"

### TC-SHA-05: The director is never clocked in
- **App:** Counter PC
- **Precondition:** The director's role holds every permission
- **Steps:**
  1. Log in as the director
  2. Request the clock state and "Vào ca"
- **Expected:**
  - No attendance row of the director exists; the menu has no "Chấm công"
  - API: both requests of step 2 answer 403 `forbidden`

### TC-SHA-06: A session of an earlier day needs a new login
- **App:** Counter PC
- **Precondition:** Bình logged in 24 hours ago and has no open row
- **Steps:**
  1. Open the app with the stored session
  2. Log in as Bình
- **Expected:**
  - API: `GET /api/me` answers 401 with the code `unauthorized`; the page "Đăng nhập" opens
  - After step 2 Bình has a new row "Đang làm"

### TC-SHA-07: A shift running past midnight keeps its session
- **App:** Counter PC
- **Precondition:** An logged in on an earlier day and the open row is 15 hours old
- **Steps:**
  1. Keep using the app with the stored session
- **Expected:**
  - API: `GET /api/me` answers 200

### TC-SHA-08: Default roles of the attendance permissions
- **App:** Counter PC, page "Phân quyền"
- **Precondition:** A club on its first start
- **Steps:**
  1. Open the roles
- **Expected:**
  - Thu Ngân holds "Chấm công" (`NHANVIEN.CHAMCONG`), not "Xem giờ công" nor "Sửa giờ công"
  - Quản lý holds "Xem giờ công" (`NHANVIEN.GIOCONG.XEM`) and "Sửa giờ công" (`NHANVIEN.GIOCONG.SUA`), not "Chấm công"
  - Phục vụ and Lễ tân hold "Chấm công", neither of the other two
  - Thu Ngân, Phục vụ and Lễ tân hold selling (`BANHANG.*` without "Xóa game" and without the bookings), "Kiểm kho: xem", "Kiểm kho: tạo phiếu" and "Chấm công"; Phục vụ and Lễ tân do not hold "Giảm giá thủ công", "Đổi giờ bắt đầu" and "Thanh toán không in"; the menu of Thu Ngân and Lễ tân shows only "Bán hàng", "Giao ca", "Chấm công", "Phục vụ", "Tồn kho" and "Kiểm kho", the menu of Phục vụ the same without "Phục vụ"

### TC-SHA-09: A running club receives the permissions on upgrade
- **App:** Counter PC, page "Phân quyền"
- **Precondition:** A data folder created by a version without attendance
- **Steps:**
  1. Start the new version on that data folder and open the roles
- **Expected:**
  - The three permissions are listed and ticked as in TC-SHA-08; every other tick is unchanged
- **Run:** manual — needs a data folder of an older version

### TC-SHA-45: A manager without "Chấm công" still manages the cashiers
- **App:** Counter PC, pages "Tài khoản" and "Phân quyền"
- **Precondition:** Thu Ngân holds "Chấm công", Quản lý does not
- **Steps:**
  1. As the manager, add a cashier, rename them, then turn "Chấm công" off for Phục vụ and on again
- **Expected:**
  - API: all four are accepted; any other permission the manager does not hold still blocks the same actions

### TC-SHA-52: The browser neither keeps nor fills the login
- **App:** Counter PC, pages "Đăng nhập", "Tài khoản" and "Giao ca"
- **Precondition:** The browser holds no saved password of the app
- **Steps:**
  1. Log in as An, log out, then open the app again
  2. Log in as An, close the app and open it again on the same day
  3. Look at the password fields of "Tài khoản" and "Giao ca"
- **Expected:**
  - The browser does not offer to save the password; after step 1 "Tài khoản" and "Mật khẩu" of "Đăng nhập" are empty
  - After step 2 the app still works as An, with no new login
  - Every password field is declared as a one-time code and every login name as not to be filled; none is declared as a user name or a password to save
- **Run:** manual — password manager of the browser

## Clock page

### TC-SHA-46: The page shows since when the staff member is working
- **App:** Phone, page "Chấm công"
- **Precondition:** Chi clocked in 2 hours ago and does not hold the drawer
- **Steps:**
  1. Open "Chấm công"
  2. Click "Ra về" and confirm
- **Expected:**
  - API: `GET /api/attendance/now` answers `working_since` = Chi's clock-in and `is_drawer_holder` false; the page shows "Đang làm từ HH:MM" and the button "Ra về"
  - After step 2 `working_since` is null; the page shows "Chưa vào ca" and the button "Vào ca" without a reload

### TC-SHA-47: "Vào ca" starts a second row on the same day
- **App:** Phone, page "Chấm công"
- **Precondition:** Chi clicked "Ra về" and is still logged in
- **Steps:**
  1. Click "Vào ca"
- **Expected:**
  - API: `POST /api/attendance/clock-in` answers 200
  - Chi has 2 rows: 1 "Đã về" and 1 "Đang làm", way in "start" ("Vào ca")
  - "Nhật ký" holds `CLOCK_IN` ("Chấm giờ vào")

### TC-SHA-48: "Vào ca" while working keeps the first clock-in
- **App:** Phone, page "Chấm công" still showing "Chưa vào ca"
- **Precondition:** Chi clocked in 2 hours ago on another device
- **Steps:**
  1. Click "Vào ca"
- **Expected:**
  - API: 200 with the row of 2 hours ago; Chi has exactly 1 row

### TC-SHA-49: The drawer holder is sent to "Giao ca"
- **App:** Counter PC, page "Chấm công"
- **Precondition:** An clocked in first today, Bình second; both hold "Chốt ca / thanh toán ca"
- **Steps:**
  1. Open "Chấm công" as An, then as Bình
- **Expected:**
  - API: `is_drawer_holder` is true for An, false for Bình
  - An sees "Bạn đang giữ két" and the button "Giao ca", which opens the page "Giao ca", and no "Ra về"; Bình sees "Ra về"

### TC-SHA-50: Staff who do not sell start on "Chấm công"
- **App:** Phone
- **Precondition:** Phục vụ does not hold `BANHANG.XEM`, Thu Ngân does
- **Steps:**
  1. Log in as Chi, then as An
- **Expected:**
  - Chi lands on "Chấm công", "Đang làm từ …"; An lands on "Bán hàng"
- **Run:** manual — where the web app goes after a login

## Waiters at the counter

Waiters clock in and out on the counter PC, page "Phục vụ", with their own password, while the cashier stays logged in. The page needs "Chốt ca / thanh toán ca" (`BANHANG.CHOTCA`) and refuses every account of the role Phục vụ.

### TC-SHA-53: The list holds the active waiters who are clocked
- **App:** Counter PC, page "Phục vụ"
- **Precondition:** Accounts of the role Phục vụ: Chi, clocked in 2 hours ago on a phone; Đông and Lan, not working; Khoa, locked; Mai, "Chấm công" turned off for the account. Hoa has the role Lễ tân
- **Steps:**
  1. As An, open "Phục vụ"
  2. Request "Vào ca" for Khoa, for Mai and for An, each with the right password
- **Expected:**
  - API: `GET /api/waiters` answers Chi with `working_since` = the clock-in of 2 hours ago, then Đông and Lan with `working_since` null, in the order of the names; nobody else
  - API: each request of step 2 answers 400 `invalid_input`, "Tài khoản này không chấm công ở mục Phục vụ"

### TC-SHA-54: A waiter clocks in and out on the counter PC
- **App:** Counter PC, page "Phục vụ"
- **Precondition:** An is logged in; Chi has no open row
- **Steps:**
  1. As An, choose Chi, type Chi's password, click "Vào ca"
  2. 5 hours later, request "Vào ca" for Chi again
  3. Choose Chi, type Chi's password, click "Ra về"
  4. Request "Ra về" for Chi again
- **Expected:**
  - API: `POST /api/waiters/{id}/clock-in` answers 200 with Chi's row "Đang làm", way in "counter" ("Mục Phục vụ"); step 2 answers 200 with the same row and the first clock-in
  - API: `POST /api/waiters/{id}/clock-out` answers 200; Chi has exactly 1 row, "Đã về", way out "leave", 300 minutes
  - API: step 4 answers 409 `not_working`
  - "Nhật ký" holds 1 `CLOCK_IN` and 1 `CLOCK_OUT`, both in Chi's name; An's session still answers 200

### TC-SHA-55: A wrong waiter password clocks nobody
- **App:** Counter PC, page "Phục vụ"
- **Precondition:** An is logged in; Chi has no open row
- **Steps:**
  1. As An, request "Vào ca" for Chi with a wrong password 5 times
  2. Request "Vào ca", then "Ra về", for Chi with the right password
- **Expected:**
  - API: each try of step 1 answers 400 `invalid_input`, "Mật khẩu của phục vụ không đúng"
  - API: both requests of step 2 answer 429 `too_many_requests`, for 1 minute
  - Chi has no row; "Nhật ký" holds 5 `LOGIN_FAIL`; An is still logged in

### TC-SHA-56: A waiter clocked in at the counter does not hold the drawer
- **App:** Counter PC, page "Phục vụ"
- **Precondition:** The role Phục vụ holds "Chốt ca / thanh toán ca"; Chi clocked in on this page 5 hours ago, An logged in after that
- **Steps:**
  1. As An, open "Chấm công"
  2. On "Phục vụ", click "Ra về" for Chi
  3. Clock Chi in again, hand the shift over to Chi, log in as An and click "Ra về" for Chi
- **Expected:**
  - API: step 1 answers `is_drawer_holder` true for An
  - API: step 2 answers 200; Chi is "Đã về"
  - API: step 3 answers 409 `drawer_holder`, since Chi received the shift; Chi stays "Đang làm"

### TC-SHA-57: Who may open "Phục vụ"
- **App:** Counter PC, then a phone
- **Precondition:** The role Lễ tân does not hold "Chốt ca / thanh toán ca", the role Phục vụ does; Chi has no open row
- **Steps:**
  1. As Hoa (role Lễ tân), then as Lan (role Phục vụ), request the list, and "Vào ca" and "Ra về" for Chi with Chi's right password
- **Expected:**
  - API: all six answer 403 `forbidden`; the message to Lan is "Tài khoản Phục vụ không mở được mục này, hãy nhờ thu ngân mở giúp"
  - Chi has no row

### TC-SHA-58: Clock a waiter in and out on the page "Phục vụ"
- **App:** Counter PC, page "Phục vụ"
- **Precondition:** An is logged in; Chi has no open row; the role Phục vụ holds "Chốt ca / thanh toán ca" and Lan has that role
- **Steps:**
  1. As An, open "Phục vụ" from the menu and click Chi's card
  2. Click "Vào ca" with an empty password, then with a wrong one
  3. Type Chi's password and click "Vào ca"
  4. Click Chi's card again, type Chi's password and click "Ra về"
  5. Log in as Lan, look at the menu, then open `/waiters` directly
- **Expected:**
  - Every waiter is one card with the name and "Đang làm từ HH:MM" or "Chưa vào ca"; with no waiter the page shows "Chưa có tài khoản nào có vai trò Phục vụ và quyền Chấm công"
  - Step 1 opens a dialog titled with Chi's name, with an empty password field and the one button "Vào ca"
  - Step 2 shows "Vui lòng nhập mật khẩu", then "Mật khẩu của phục vụ không đúng" in the dialog; the password field is empty after each try and each time the dialog opens
  - Step 3 shows "Chi · Đã chấm giờ vào · HH:MM" and closes the dialog; Chi's card reads "Đang làm từ HH:MM" without a reload
  - Step 4 offers only "Ra về" and shows "Chi · Đã chấm giờ về · …"; the card reads "Chưa vào ca" again; the app still works as An
  - Step 5: the menu has no "Phục vụ"; the page shows "Tài khoản Phục vụ không mở được mục này, hãy nhờ thu ngân mở giúp" and no waiter
- **Run:** manual — layout of the page

## Leave work

### TC-SHA-10: A waiter clocks out with "Ra về"
- **App:** Phone, page "Chấm công"
- **Precondition:** Chi clocked in 5 hours ago
- **Steps:**
  1. Click "Ra về" and confirm
- **Expected:**
  - API: `POST /api/attendance/clock-out` answers 200
  - Chi's row is "Đã về", way out "leave", 300 minutes
  - "Nhật ký" holds `CLOCK_OUT` ("Chấm giờ về")

### TC-SHA-11: The drawer holder cannot use "Ra về"
- **App:** Counter PC, page "Chấm công" opened before An held the drawer
- **Precondition:** An clocked in first today, Bình second; both hold "Chốt ca / thanh toán ca"
- **Steps:**
  1. As An, click "Ra về"
  2. As Bình, click "Ra về"
- **Expected:**
  - API: step 1 answers 409 `drawer_holder`, "Bạn đang giữ két, hãy giao ca hoặc kết thúc ngày làm việc"; An stays "Đang làm"
  - Step 2 answers 200; Bình is "Đã về"

### TC-SHA-12: "Đăng xuất" does not clock out
- **App:** Counter PC
- **Precondition:** An is "Đang làm"
- **Steps:**
  1. Click "Đăng xuất"
- **Expected:**
  - API: `POST /api/auth/logout` answers 204; An's row is still "Đang làm"

## Forgotten clock-out

### TC-SHA-13: A row open over 16 hours is marked "Quên chấm về"
- **App:** Counter PC, page "Giờ công"
- **Precondition:** An's open row is 15 h 59 min old, Bình's is 16 h 01 min old
- **Steps:**
  1. Open "Giờ công" as the manager
- **Expected:**
  - An is "Đang làm"
  - Bình is "Quên chấm về", without a leaving time and without minutes

### TC-SHA-14: Login after a forgotten row opens a new one
- **App:** Counter PC
- **Precondition:** An has a row "Quên chấm về"
- **Steps:**
  1. Log in as An
- **Expected:**
  - The old row stays "Quên chấm về"; a second row is "Đang làm"

## Shift cash count

### TC-SHA-15: The cash handed over is the opening cash of the next shift
- **App:** Counter PC, page "Giao ca"
- **Precondition:** An handed over 1.640.000đ to Bình; a cash bill was paid after that
- **Steps:**
  1. As Bình, open "Giao ca"
  2. Count "Tiền đầu ca" + the cash bill and end the working day
- **Expected:**
  - API: `GET /api/shifts/preview` answers `opening_cash` 1640000 and `expected_cash` = 1640000 + the bill
  - The shift is recorded with `lost` 0 and `excess` 0 ("Khớp")

### TC-SHA-16: The shift records the transfers of the machine only
- **App:** Counter PC, page "Giao ca"
- **Precondition:** 1 bill paid by transfer in the open shift
- **Steps:**
  1. End the working day
- **Expected:**
  - The shift holds `computed_transfer` = the bill, `counted_transfer` null, `transfer_lost` 0, `transfer_excess` 0

### TC-SHA-17: Cancelled and late bills in the count
- **App:** Counter PC, page "Giao ca"
- **Precondition:** A cash bill was paid 3 hours ago and An handed over; a phone then syncs a cash bill paid 1 hour before the handover
- **Steps:**
  1. Open "Giao ca"
  2. Cancel the synced bill, open "Giao ca" again
- **Expected:**
  - After step 1 the open shift counts the synced bill: `cash` = its total, `late_bill_count` 1
  - After step 2 `cash` is 0 and `bill_count` 0

### TC-SHA-18: Amounts and note out of range are refused
- **App:** Counter PC, page "Giao ca"
- **Precondition:** An is "Đang làm"
- **Steps:**
  1. End the working day with "Tiền mặt" -1, then 10.000.000.001, then a note of 301 characters
- **Expected:**
  - API: each answers 400 `invalid_input`; no shift is recorded

## Shift handover

### TC-SHA-19: Hand the shift over
- **App:** Counter PC, page "Giao ca"
- **Precondition:** An clocked in 8 hours ago; Bình has not clocked in
- **Steps:**
  1. As An, choose "Bình" in "Chọn người nhận ca", fill "Tiền mặt" 1.640.000, "Chú thích" "đổi 1tr5", Bình's password
  2. Click "Giao ca"
- **Expected:**
  - API: `POST /api/shifts/handover` answers 200 with the shift (`kind` `handover`, receiver "Bình", note "đổi 1tr5") and Bình's session
  - An's row is "Đã về", way out "handover", 480 minutes
  - Bình's row is "Đang làm", way in "handover", clock-in = An's leaving time
  - An's session on this device answers 401; the PC works as Bình
  - "Nhật ký" holds `SHIFT_CLOSE` ("Chốt ca / giao ca")

### TC-SHA-20: A receiver already working keeps the first clock-in
- **App:** Counter PC, page "Giao ca"
- **Precondition:** An is "Đang làm"; Bình clocked in 2 hours ago
- **Steps:**
  1. As An, hand the shift over to Bình
- **Expected:**
  - Bình has exactly 1 row, clock-in 2 hours ago, "Đang làm"

### TC-SHA-21: A wrong receiver password changes nothing
- **App:** Counter PC, page "Giao ca"
- **Precondition:** An is "Đang làm"
- **Steps:**
  1. As An, hand over to Bình with a wrong password
- **Expected:**
  - API: 400 `invalid_input`, "Mật khẩu người nhận ca không đúng"
  - No shift is recorded; An is still "Đang làm" and still logged in; Bình has no row

### TC-SHA-22: Five wrong receiver passwords block for 1 minute
- **App:** Counter PC, page "Giao ca"
- **Precondition:** An is "Đang làm"
- **Steps:**
  1. Hand over to Bình with a wrong password 5 times
  2. Hand over to Bình with the right password
- **Expected:**
  - API: step 2 answers 429 `too_many_requests`; no shift is recorded

### TC-SHA-23: Who can receive a shift
- **App:** Counter PC, page "Giao ca"
- **Precondition:** Bình's account is locked; Chi's role does not hold "Chốt ca / thanh toán ca"
- **Steps:**
  1. As An, open "Chọn người nhận ca"
  2. Send a handover to An, to Bình, to Chi
- **Expected:**
  - API: `GET /api/shifts/receivers` lists Dũng and none of An, Bình, Chi
  - API: each handover of step 2 answers 400 `invalid_input`; no shift is recorded

### TC-SHA-24: A receiver without "Chấm công" gets no attendance row
- **App:** Counter PC, page "Giao ca"
- **Precondition:** An is "Đang làm"; Dũng's role does not hold "Chấm công"
- **Steps:**
  1. As An, hand the shift over to Dũng
- **Expected:**
  - API: 200; An is "Đã về"; Dũng has no row

### TC-SHA-25: The shift needs "Chốt ca / thanh toán ca"
- **App:** Phone
- **Precondition:** Chi's role does not hold `BANHANG.CHOTCA`
- **Steps:**
  1. As Chi, request the preview, the receivers, a handover and the end of the day
- **Expected:**
  - API: all four answer 403 `forbidden`; the menu has no "Giao ca"

### TC-SHA-26: The handover dialog
- **App:** Counter PC, page "Giao ca"
- **Precondition:** An is "Đang làm"
- **Steps:**
  1. Open "Giao ca"
  2. Type a "Tiền mặt" below "Tiền mặt phải có"
  3. Type a "Chú thích" of 300 characters with a line break made by Enter
  4. Click "Kết thúc ngày làm việc", close the confirmation, then hand the shift over to Bình
  5. As the director, open the list "Các ca đã chốt"
- **Expected:**
  - The dialog shows exactly the fields "Chọn người nhận ca", "Tiền mặt", "Chú thích", "Mật khẩu người nhận ca" with a show / hide button, and the buttons "Kết thúc ngày làm việc" and "Giao ca"; the facts above them include "Tiền mặt phải có" and "Chuyển khoản theo máy"
  - Neither the dialog, the confirmation of step 4 nor the message "Đã giao ca cho Bình" says "Thiếu", "Thừa" or "Khớp"
  - The field "Chú thích" is as wide as the other fields, wraps the text at its edge and grows until every line shows without scrolling
  - The list shows the whole note with its line break, wrapped inside its column; "Chênh tiền mặt" shows "Thiếu …"; "Chuyển khoản thấy" and "Chênh chuyển khoản" show "—"
- **Run:** manual — layout of the page

### TC-SHA-27: No handover while the counter PC is off
- **App:** Phone
- **Precondition:** The phone has opened the app before; the counter PC is off
- **Steps:**
  1. Sell on the phone, then try "Giao ca", "Kết thúc ngày làm việc", "Ra về" and "Vào ca"
  2. Turn the counter PC on again without reloading the phone
- **Expected:**
  - Selling works; each of the four of step 1 shows "Cần máy tính ở quầy đang bật" and changes nothing
  - After step 2 "Chấm công" and "Giao ca" show their buttons again by themselves
- **Run:** manual — needs a phone and a stopped server

### TC-SHA-51: Enter does nothing
- **App:** Counter PC, page "Giao ca"
- **Precondition:** An is "Đang làm"; every field of the handover form is filled with accepted values
- **Steps:**
  1. Press Enter in "Mật khẩu người nhận ca", then move to the button "Giao ca" with Tab and press Enter
  2. Click "Giao ca"
- **Expected:**
  - After step 1 no shift is recorded, no message shows and the fields keep their values
  - Step 2 records the shift
- **Run:** manual — keyboard of the page

## End of working day

### TC-SHA-28: End the day for everyone still working
- **App:** Counter PC, page "Giao ca"
- **Precondition:** An (drawer holder) clocked in 8 hours ago, Bình 3 hours ago
- **Steps:**
  1. As An, click "Kết thúc ngày làm việc"; the confirmation lists Bình as still working
  2. Confirm
- **Expected:**
  - API: the preview lists An and Bình in `working_staff`; `POST /api/shifts/end-day` answers 200 with `kind` `end_day` and no receiver
  - Both rows are "Đã về", way out "end_day", same leaving time, 480 and 180 minutes
  - An's session on this device answers 401; the page "Đăng nhập" opens

### TC-SHA-29: The cash left in the drawer opens the next day
- **App:** Counter PC, page "Giao ca"
- **Precondition:** An is "Đang làm"
- **Steps:**
  1. End the day with "Tiền mặt" 2.000.000 and "Tiền để lại két" 500.000
  2. Open "Giao ca" again
- **Expected:**
  - API: the preview answers `opening_cash` 500000

### TC-SHA-30: The cash left cannot exceed the cash counted
- **App:** Counter PC, page "Giao ca"
- **Precondition:** An is "Đang làm"
- **Steps:**
  1. End the day with "Tiền mặt" 500.000 and "Tiền để lại két" 500.001
- **Expected:**
  - API: 400 `invalid_input`; no shift is recorded; An is still "Đang làm"

### TC-SHA-31: Running tables warn but do not block
- **App:** Counter PC, page "Giao ca"
- **Precondition:** 1 table is playing
- **Steps:**
  1. As An, click "Kết thúc ngày làm việc", read the warning "Còn 1 bàn đang chơi", confirm
- **Expected:**
  - API: the preview answers `open_table_count` 1; the end of the day answers 200

### TC-SHA-32: A forgotten row stays forgotten
- **App:** Counter PC, page "Giao ca"
- **Precondition:** Bình has a row "Quên chấm về"; An is "Đang làm"
- **Steps:**
  1. As An, end the working day
- **Expected:**
  - An is "Đã về"; Bình is still "Quên chấm về"

## Shift history

### TC-SHA-33: The closed shifts
- **App:** Counter PC, page "Giao ca", list "Các ca đã chốt"
- **Precondition:** An handed over to Bình, then Bình ended the day
- **Steps:**
  1. As the director, open the list
- **Expected:**
  - 2 lines, newest first: "Kết thúc ngày" by Bình without a receiver, "Giao ca" by An with the receiver Bình

### TC-SHA-34: The history needs "Doanh thu"
- **App:** Counter PC, page "Giao ca"
- **Precondition:** The role Thu Ngân does not hold `DOANHTHU.XEM`
- **Steps:**
  1. As An, request the closed shifts
- **Expected:**
  - API: `GET /api/shifts` answers 403; the page shows no "Các ca đã chốt"

## Own attendance

### TC-SHA-35: Staff see only their own hours
- **App:** Phone, page "Chấm công", list "Giờ công của bạn"
- **Precondition:** An and Bình both have a row
- **Steps:**
  1. As An, open "Chấm công"
- **Expected:**
  - API: `GET /api/attendance/mine` answers An's rows only and `total_minutes`; nothing about pay

### TC-SHA-36: Own attendance needs "Chấm công"
- **App:** Phone
- **Precondition:** "Chấm công" is unticked for Chi's role
- **Steps:**
  1. As Chi, request the own attendance, the clock state, "Vào ca" and "Ra về"
- **Expected:**
  - API: all four answer 403; the menu has neither "Chấm công" nor "Giờ công"

## All staff attendance

### TC-SHA-37: Filter by period and staff
- **App:** Counter PC, page "Giờ công"
- **Precondition:** An worked 480 minutes 10 days ago and 300 minutes 5 days ago; Bình worked 240 minutes 5 days ago
- **Steps:**
  1. As the manager, open the last 7 days
  2. Choose An in the staff filter
- **Expected:**
  - After step 1: 2 rows, total 540 minutes ("9 giờ")
  - After step 2: 1 row, total 300 minutes ("5 giờ")

### TC-SHA-38: The working day is the calendar day of the clock-in
- **App:** Counter PC, page "Giờ công"
- **Precondition:** An worked from 07:50 to 12:00 and from 17:00 to 01:00 of the next day, 5 days ago
- **Steps:**
  1. As the manager, open "Giờ công"
- **Expected:**
  - Both rows carry the day of 5 days ago, with 250 and 480 minutes

### TC-SHA-39: All staff attendance needs "Xem giờ công"
- **App:** Counter PC
- **Precondition:** Thu Ngân does not hold `NHANVIEN.GIOCONG.XEM`, Quản lý does
- **Steps:**
  1. Request `GET /api/attendance` as An, then as Dũng
- **Expected:**
  - API: 403 for An, 200 for Dũng

## Attendance correction

### TC-SHA-40: Correct a row
- **App:** Counter PC, page "Giờ công"
- **Precondition:** An has a row of 480 minutes 5 days ago
- **Steps:**
  1. As the manager, click "Sửa", set the leaving time 30 minutes earlier, reason "Về sớm", save
- **Expected:**
  - API: `PUT /api/attendance/{id}` answers 200; the row is "Đã sửa", 450 minutes, reason "Về sớm"
  - "Nhật ký" holds `ATTENDANCE_EDIT` ("Sửa giờ công")

### TC-SHA-41: Fix a forgotten clock-out
- **App:** Counter PC, page "Giờ công"
- **Precondition:** An's row, opened 20 hours ago at 32 seconds past the minute, is "Quên chấm về"
- **Steps:**
  1. As the manager, keep the clock-in, set the leaving time 8 hours after the clock-in on the screen, reason "Quên bấm", save
- **Expected:**
  - The row is "Đã sửa", 480 minutes ("8 giờ")

### TC-SHA-42: Corrections that are refused
- **App:** Counter PC, page "Giờ công"
- **Precondition:** An has 2 closed rows on different days; Bình is "Đang làm"
- **Steps:**
  1. Correct An's older row with: a leaving time equal to the clock-in · a leaving time in the future · times inside An's other row · a blank reason
  2. Correct Bình's row
- **Expected:**
  - API: each try of step 1 answers 400 `invalid_input`; the row is unchanged
  - API: step 2 answers 409 `still_working`

### TC-SHA-43: A correction needs "Sửa giờ công"
- **App:** Counter PC
- **Precondition:** Thu Ngân does not hold `NHANVIEN.GIOCONG.SUA`
- **Steps:**
  1. As Bình, correct An's row
- **Expected:**
  - API: 403; the row is unchanged

## Attendance Excel export

### TC-SHA-44: Export the filtered hours
- **App:** Counter PC, page "Giờ công"
- **Precondition:** An and Bình each have a closed row
- **Steps:**
  1. As the manager, choose An and click "Xuất Excel"
  2. As An, request the same export
- **Expected:**
  - API: `GET /api/attendance/export` answers 200 with an `.xlsx` file holding An and not Bình
  - Step 2 answers 403
