# 3. Sales — test cases

Shared data: director "Chủ quán"; cashier "An" (role Thu Ngân); waiter "Chi" (role Phục vụ, with every `BANHANG` permission unticked for these cases). "Bàn 1" and "Bàn 2" are of type "Bàn lỗ" at 950đ a minute outside 08:00 – 12:00, "Bàn trà" is of type "Bàn Trà - Nước". Products: "Nước tăng lực" 40.000đ (group Nước Ngọt), "Bánh quy" 30.000đ (group Đồ Ăn).

A sale is an operation sent to `POST /api/sync/push`; its answer gives each operation a `status` (`applied`, `flagged`, `duplicate`, `rejected`) and a `reason`. An order line holds `product_id`, `name`, `qty`, `unit_price`, `added_at` and `note`. "Counter PC" means a window 1024 px wide or more, "phone" a narrower one.

| State of a table | Label | Card color | Buttons in use |
|---|---|---|---|
| free | Trống | white | Bật, Giỏ hàng |
| running | Đang chơi | blue | Tạm dừng, Tắt, Giỏ hàng |
| paused | Tạm dừng | purple | Bật, Tắt, Giỏ hàng |
| awaiting payment | Chờ thanh toán | red | Bật, Giỏ hàng |

## Table cards

### TC-SAL-01: The card of each state
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** 1 table in each of the four states; the running one has ordered 2 Nước tăng lực
- **Steps:**
  1. Open "Bán hàng"
- **Expected:**
  - Each card shows the table name, the label and the color of its state, and the played time as `hh:mm` (`00:00` for the free table)
  - The three tables with guests also show "Tiền giờ", "Tiền đồ" and "Tạm tính"; the running one carries "Có đồ"
  - The menu on the left keeps its colors
- **Run:** manual — layout of the page

### TC-SAL-02: The amounts of a card are those of the payment panel
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** Bàn 1 was turned on at 14:00 and ordered 2 Nước tăng lực and 1 Bánh quy
- **Steps:**
  1. Look at the card of Bàn 1 at 15:12
- **Expected:**
  - "Tiền giờ" 69.000đ (72 minutes × 950đ = 68.400đ, rounded up to 1.000đ), "Tiền đồ" 110.000đ, "Tạm tính" 179.000đ

### TC-SAL-03: A table with two sessions
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** Two phones turned on Bàn 1 while they were offline, then synced
- **Steps:**
  1. Look at the card of Bàn 1
- **Expected:**
  - The card shows "⚠ 2 phiên" and the amounts of both sessions added up
- **Run:** manual — layout of the page

### TC-SAL-04: Cards on a phone
- **App:** Phone, page "Bán hàng"
- **Precondition:** 1 table in each of the four states
- **Steps:**
  1. Open "Bán hàng" on a phone 390 px wide
- **Expected:**
  - The cards stand in 2 columns without scrolling sideways; each shows "Tạm tính" only, and only the buttons in use
- **Run:** manual — layout of the page

### TC-SAL-42: The empty area of a card opens the detail page
- **App:** Counter PC, then a phone, page "Bán hàng"
- **Precondition:** 1 table in each of the four states
- **Steps:**
  1. Press each card beside its buttons: on the name, the played time and the empty area
  2. Open the panel of a table with "Giỏ hàng", then press the card of another table beside its buttons
  3. Press "Bật", "Tạm dừng" and "Tắt" on a card
- **Expected:**
  - Every press of steps 1 and 2 opens the detail page of the table that was pressed, not the panel
  - Step 3 changes the state of the table and the page stays on "Bán hàng"
- **Run:** manual — layout of the page

## Status filter

### TC-SAL-05: Filter the tables by state
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** 10 tables: 3 running, 1 paused, 1 awaiting payment, 5 free
- **Steps:**
  1. Read the filter, then press "Đang chơi"
  2. Turn one of the shown tables off
- **Expected:**
  - The filter reads "Tất cả 10", "Đang chơi 3", "Tạm dừng 1", "Chờ thanh toán 1", "Trống 5"; after step 1 only the 3 running tables show
  - After step 2 that table leaves the list and the counts read "Đang chơi 2", "Chờ thanh toán 2"
- **Run:** manual — layout of the page

### TC-SAL-06: State and table type together
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** Bàn trà and Bàn 1 are running
- **Steps:**
  1. Press "Bàn Trà - Nước", then "Đang chơi", then "Trống"
- **Expected:**
  - After "Đang chơi" only Bàn trà shows; after "Trống" the page shows "Không có bàn nào"
- **Run:** manual — layout of the page

## Table buttons

### TC-SAL-07: Turn a free table on from its card
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** Bàn 1 is free
- **Steps:**
  1. As An, press "Bật" on the card of Bàn 1
- **Expected:**
  - API: `open_table` is `applied`; Bàn 1 has 1 session with status `running`, opened by An

### TC-SAL-08: Pause and continue
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** Bàn 1 has been running for 30 minutes
- **Steps:**
  1. Press "Tạm dừng" on the card, wait 10 minutes, press "Bật"
- **Expected:**
  - After "Tạm dừng" the status is `paused`; after "Bật" it is `running` with a second time line
  - The 10 minutes in between are not played time

### TC-SAL-09: Turn off, then on again
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** Bàn 1 has been running for 30 minutes
- **Steps:**
  1. Press "Tắt" on the card, then "Bật"
- **Expected:**
  - After "Tắt" the status is `awaiting_payment`; after "Bật" it is `running` in the same session

### TC-SAL-10: The buttons follow the state
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** 1 table in each of the four states
- **Steps:**
  1. Look at the four buttons of each card
- **Expected:**
  - Every card shows all four buttons; those of the table at the top of this file are in use, the others are dimmed and do nothing
  - "Bật", "Tạm dừng" and "Tắt" act at once and the page stays on "Bán hàng"
- **Run:** manual — layout of the page

### TC-SAL-11: A table held for a booking
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** Bàn 1 is held for "Khách Lan" from 10 minutes from now
- **Steps:**
  1. Press "Bật" on the card of Bàn 1
- **Expected:**
  - The same question as on the detail page asks whether the guest of the booking has arrived; the table starts only after an answer
- **Run:** manual — dialog of the page

### TC-SAL-12: Staff without the permission are refused by the server
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** Bàn 1 is free
- **Steps:**
  1. As Chi, turn Bàn 1 on
- **Expected:**
  - API: `open_table` is `rejected` with the reason `missing permission BANHANG.MOBAN`; Bàn 1 has no session

### TC-SAL-13: The app says why an action was refused
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** Thu Ngân does not hold `BANHANG.TAMDUNG`; Bàn 1 is running
- **Steps:**
  1. As An, press "Tạm dừng" on the card of Bàn 1
- **Expected:**
  - The button is there and in use; the card goes back to "Đang chơi" and a message says "Bạn không có quyền thực hiện thao tác này"
- **Run:** manual — message of the page

## Order panel

### TC-SAL-14: Open and leave the panel
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** Bàn 1 is running and has ordered 2 Nước tăng lực and 1 Bánh quy
- **Steps:**
  1. Open "Bán hàng"
  2. Press "Giỏ hàng" on the card of Bàn 1
  3. Press "Chi tiết & thanh toán"
- **Expected:**
  - After step 1 no panel shows
  - Step 2 opens the panel on the right, headed "Bàn 1", with its state, played time, amount and "Đã gọi: Nước tăng lực ×2, Bánh quy ×1"
  - Step 3 opens the detail page of Bàn 1
- **Run:** manual — layout of the page

### TC-SAL-15: The tables beside the open panel
- **App:** Counter PC, 1920 × 1080, page "Bán hàng"
- **Precondition:** 10 tables
- **Steps:**
  1. Open the panel of Bàn 1
- **Expected:**
  - The panel takes 65 % of the window and holds no list of tables
  - All 10 tables stay visible on the left, each with its state, time, "Tạm tính" and all four buttons; Bàn 1 is outlined
  - "Tạm dừng" and "Tắt" of any table work while the panel is open
- **Run:** manual — layout of the page

### TC-SAL-16: The panel on a laptop
- **App:** Counter PC, 1366 × 768, page "Bán hàng"
- **Precondition:** 10 tables
- **Steps:**
  1. Open the panel of Bàn 1, press "☰", then close the panel
- **Expected:**
  - The menu on the left folds when the panel opens and all 10 tables keep their four buttons; "☰" shows the menu again
  - After closing, the menu is as it was before the panel opened
- **Run:** manual — layout of the page

### TC-SAL-17: The panel on a phone
- **App:** Phone, page "Bán hàng"
- **Precondition:** Bàn 1 is running
- **Steps:**
  1. Press "Giỏ hàng" on the card of Bàn 1
  2. Pick 3 items, press "Xem & ghi chú"
- **Expected:**
  - The panel fills the screen with 3 columns of products and a bar "Món đã chọn (3)"
  - Step 2 opens the picked items with their quantities and notes
- **Run:** manual — layout of the page

### TC-SAL-18: Items go to the session that was chosen
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** Bàn 1 has two sessions, opened by two phones while offline
- **Steps:**
  1. Open the panel of Bàn 1, choose the second session and add 1 Nước tăng lực
- **Expected:**
  - API: the Nước tăng lực is on the second session only

### TC-SAL-41: The panel asks for the session
- **App:** Counter PC, then a phone, page "Bán hàng"
- **Precondition:** Bàn 1 has two sessions, opened by two phones while offline
- **Steps:**
  1. Open the panel of Bàn 1 and try to pick a product, then choose "Phiên 2"
- **Expected:**
  - The panel shows "Phiên 1 · hh:mm" and "Phiên 2 · hh:mm" and says to choose one; no product can be picked before that
  - After choosing, the amount and "Đã gọi" are those of "Phiên 2"
- **Run:** manual — layout of the page

## Switching tables

### TC-SAL-19: Switch beside the open panel
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** The panel of Bàn 1 is open; Bàn 2 is running
- **Steps:**
  1. Press "Giỏ hàng" on the card of Bàn 2
- **Expected:**
  - The panel stays open and is headed "Bàn 2" with the data of Bàn 2; the outline moves to Bàn 2; the search and the product group stay as they were
- **Run:** manual — layout of the page

### TC-SAL-20: Previous and next table on a phone
- **App:** Phone, page "Bán hàng"
- **Precondition:** Bàn 2, Bàn 4 and Bàn 7 have guests, the others are free; the panel of Bàn 4 is open
- **Steps:**
  1. Press "›" twice, then "‹"
- **Expected:**
  - The panel goes to Bàn 7, then around to Bàn 2, then back to Bàn 7; free tables are skipped
  - With only 1 table with guests both arrows are dimmed
- **Run:** manual — layout of the page

### TC-SAL-21: Choose any table on a phone
- **App:** Phone, page "Bán hàng"
- **Precondition:** The panel of Bàn 4 is open
- **Steps:**
  1. Press "Bàn 4 ▾", then "Bàn 7"
- **Expected:**
  - "Chọn bàn" lists every table with its state color, time and "Tạm tính", Bàn 4 outlined; choosing Bàn 7 closes the list and shows Bàn 7
- **Run:** manual — layout of the page

### TC-SAL-22: Each table keeps its own picked items
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** Bàn 1 and Bàn 2 are running
- **Steps:**
  1. Pick 2 Nước tăng lực for Bàn 1, switch to Bàn 2, pick 1 Bánh quy, switch back to Bàn 1
- **Expected:**
  - Bàn 2 starts with nothing picked; back on Bàn 1 the 2 Nước tăng lực are still picked
  - The card of Bàn 2 carries the number 1 of its items not added yet
- **Run:** manual — layout of the page

## Product picking

### TC-SAL-23: Find a product
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** The panel of a running table is open
- **Steps:**
  1. Type "tra thai", clear it, press the group "Nước Ngọt", then type "xyz"
- **Expected:**
  - "tra thai" finds "Trà thái"; the group shows only its products on sale; "xyz" shows "Không tìm thấy món nào"
- **Run:** manual — layout of the page

### TC-SAL-24: Change the quantity on a product
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** The panel of a running table is open, nothing is picked
- **Steps:**
  1. Press "+" twice and "−" once on Nước tăng lực, press the picture of Nước tăng lực, then "−" until 0
- **Expected:**
  - The quantity goes 2, 1, 2, 0 on the product and under "Món đã chọn" alike; at 0 the product leaves "Món đã chọn" and "−" does nothing
- **Run:** manual — layout of the page

## Selected items

### TC-SAL-25: Add the picked items to the table
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** Bàn 1 is running
- **Steps:**
  1. As An, pick 2 Nước tăng lực and 1 Bánh quy and press "Thêm 3 món vào Bàn 1 · 110.000đ"
- **Expected:**
  - API: `add_items` is `applied`; the session holds Nước tăng lực × 2 at 40.000đ and Bánh quy × 1 at 30.000đ, ordered by An

### TC-SAL-26: The panel stays open after adding
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** The panel of Bàn 1 is open with 3 items picked
- **Steps:**
  1. Press "Thêm 3 món vào Bàn 1 · …"
- **Expected:**
  - A message says "Đã thêm 3 món vào Bàn 1"; the panel stays on Bàn 1 with nothing picked; "Đã gọi" and "Tạm tính" hold the new items
  - "Thêm vào bàn" is dimmed until something is picked; "Hủy" now reads "Đóng"
- **Run:** manual — layout of the page

### TC-SAL-27: "Hủy" drops every item not added yet
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** 2 items are picked for Bàn 1 and 1 for Bàn 2, none added
- **Steps:**
  1. Press "Hủy", then open the panels of Bàn 1 and Bàn 2 again
- **Expected:**
  - The panel closes; both tables have nothing picked and no number on their cards; nothing was ordered
- **Run:** manual — layout of the page

### TC-SAL-28: "Xóa tất cả" clears only the table shown
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** 2 items are picked for Bàn 1 and 1 for Bàn 2; the panel shows Bàn 1
- **Steps:**
  1. Press "Xóa tất cả"
- **Expected:**
  - Bàn 1 has nothing picked, the panel stays open, Bàn 2 keeps its item
- **Run:** manual — layout of the page

### TC-SAL-29: Items added while the phone is offline
- **App:** Phone, page "Bán hàng"
- **Precondition:** Bàn 1 is running; the phone loses the counter PC
- **Steps:**
  1. Add 2 Nước tăng lực to Bàn 1 at a moment, reconnect 20 minutes later; the phone sends the same operation twice
- **Expected:**
  - API: the first answer is `applied`, the second `duplicate`
  - The session holds Nước tăng lực × 2 once, with `added_at` = the moment it was added on the phone

### TC-SAL-30: The table was paid on another device meanwhile
- **App:** Counter PC and a phone, page "Bán hàng"
- **Precondition:** Bàn 1 is running; its bill is paid on the counter PC while the phone picks items
- **Steps:**
  1. On the phone, add 1 Nước tăng lực to that session
- **Expected:**
  - API: `add_items` is `flagged` with `line_after_payment`; the session is `awaiting_payment` again with the Nước tăng lực not billed yet

## Free table

### TC-SAL-31: Turn the table on inside the panel
- **App:** Counter PC, then a phone, page "Bán hàng"
- **Precondition:** Bàn 1 is free
- **Steps:**
  1. Press "Giỏ hàng" of Bàn 1, press "+" on a product, then "Bật bàn", then "+" again
- **Expected:**
  - The panel shows "Trống", "Bật bàn" and dimmed products; the first "+" does nothing
  - After "Bật bàn" the panel stays open, the state is "Đang chơi" and products can be picked
- **Run:** manual — layout of the page

### TC-SAL-32: No items without a session
- **App:** Phone, page "Bán hàng"
- **Precondition:** Bàn 1 is free
- **Steps:**
  1. Send items for a session that does not exist
- **Expected:**
  - API: `add_items` is `rejected` with the reason `unknown session`; Bàn 1 stays free

## Kitchen note

### TC-SAL-33: A note goes with its item
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** Bàn 1 is running
- **Steps:**
  1. Pick 2 Nước tăng lực with the note "  Ít đá  " and 1 Bánh quy without a note, and add them
- **Expected:**
  - API: the line of Nước tăng lực holds the note "Ít đá", without the blanks around it; that of Bánh quy holds an empty note

### TC-SAL-34: Notes on the detail page
- **App:** Counter PC, then a phone, detail page of a table
- **Precondition:** Bàn 1 has Nước tăng lực with the note "Ít đá" and Bánh quy without a note
- **Steps:**
  1. Open the detail page of Bàn 1
- **Expected:**
  - "Dịch vụ đang dùng" shows "Ghi chú: Ít đá" under Nước tăng lực and nothing under Bánh quy
- **Run:** manual — layout of the page

### TC-SAL-35: The longest note
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** Bàn 1 is running
- **Steps:**
  1. Add 1 Nước tăng lực with a note of 100 characters with Vietnamese marks, then 1 Bánh quy with 101
- **Expected:**
  - API: the first is `applied` with the whole note; the second is `rejected` and adds no item

### TC-SAL-36: A phone that still runs the version without notes
- **App:** Phone, page "Bán hàng"
- **Precondition:** Bàn 1 is running
- **Steps:**
  1. Add 1 Nước tăng lực with an operation that has no `note`
- **Expected:**
  - API: `add_items` is `applied`; the line holds an empty note

### TC-SAL-37: Notes are not printed
- **App:** Counter PC
- **Precondition:** Bàn 1 has Nước tăng lực with the note "Ít đá"
- **Steps:**
  1. Print the temporary bill, pay, print the bill
- **Expected:**
  - Both `GET /print/session/{id}` and `GET /print/bill/{id}` hold "Nước tăng lực" and not "Ít đá"

## Special price

### TC-SAL-38: Order at the special price
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** The director set "Giá đặc biệt" 35.000đ for Nước tăng lực; Bàn 1 is running
- **Steps:**
  1. As An, press "Giá đặc biệt", pick 2 Nước tăng lực, add them and pay the bill
- **Expected:**
  - API: `GET /api/catalog` gives Nước tăng lực `special_price` 35000; the line holds `unit_price` 35000
  - The bill holds "Tiền đồ" 70.000đ

### TC-SAL-39: Switch between the two prices
- **App:** Counter PC, then a phone, page "Bán hàng"
- **Precondition:** Nước tăng lực has the special price 35.000đ, Bánh quy has none
- **Steps:**
  1. Pick 1 Nước tăng lực and 1 Bánh quy, press "Giá đặc biệt", then "Giá chung"
- **Expected:**
  - At "Giá đặc biệt" Nước tăng lực shows and counts 35.000đ, Bánh quy keeps 30.000đ, the button reads 65.000đ
  - Back at "Giá chung" the button reads 70.000đ
  - Items already added to the table keep their price
- **Run:** manual — layout of the page

### TC-SAL-40: The panel opens at the common price
- **App:** Counter PC, page "Bán hàng"
- **Precondition:** The panel of Bàn 1 is at "Giá đặc biệt"
- **Steps:**
  1. Switch to Bàn 2, then close the panel and open that of Bàn 1 again
- **Expected:**
  - Bàn 2 is at "Giá chung"; Bàn 1 opened again is at "Giá chung"
- **Run:** manual — layout of the page

## Bank accounts

The club may have any number of accounts. Each has a limit: it takes the bills up to that total, and the account without a limit takes every larger one. Two accounts never share a limit. In these cases the accounts have the same made-up number and holder and differ by their bank.

### TC-SAL-43: Add, change and delete an account
- **App:** Counter PC, page "Tài khoản ngân hàng"
- **Precondition:** The club has no account; An lacks the permission `CAIDAT.THONGTIN`
- **Steps:**
  1. As the director, add Vietcombank without a limit, then Techcombank up to 200.000đ
  2. Add MB up to 200.000đ, then change Techcombank to no limit, then add MB up to 0đ
  3. Change Techcombank to 500.000đ, save it once more without a change, then delete Vietcombank
  4. As An, read the accounts, tick "In QR trên mọi hóa đơn", add, change and delete an account
- **Expected:**
  - API: after step 1 `GET /api/settings/bank` lists Techcombank, then Vietcombank
  - Step 2: the first two answer 409 "Đã có tài khoản cho mức tiền này", the third 400 "Mức tiền phải lớn hơn 0"; the list stays
  - Step 3: only Techcombank up to 500.000đ is left
  - "Nhật ký" holds 4 rows with the bank and the number: 2 for the accounts added, 1 for the new limit "đến 200.000 đ → đến 500.000 đ", 1 for the account deleted
  - Step 4: every answer is 403 and nothing changes

### TC-SAL-46: The page of the accounts
- **App:** Counter PC, then a phone, page "Tài khoản ngân hàng"
- **Precondition:** The club has no account
- **Steps:**
  1. Open the page, then add with "Thêm tài khoản" an account up to 200.000đ, one up to 1.000.000đ and one with "Dùng cho hóa đơn đến (đ)" left empty
  2. Press "Sửa" on a card, then "Xóa" on another and answer the question
  3. Tick "In QR trên mọi hóa đơn (cả tiền mặt và phiếu tạm tính)", then open the page again
- **Expected:**
  - Without an account the page says "Chưa có tài khoản, hóa đơn sẽ không có mã QR"
  - Each card shows the bank, the number and the holder, and the bills it takes: "Hóa đơn đến 200.000đ", "Trên 200.000đ đến 1.000.000đ", "Trên 1.000.000đ"; a single account shows "Mọi hóa đơn"
  - "Sửa" opens the form with the saved values; "Xóa" asks "Xóa tài khoản {bank} {number}?" first; the cards follow each change without opening the page again
  - The tick is saved at once and is still there in step 3
- **Run:** manual — layout of the page

## Transfer QR

The total of the bill picks the account. The QR holds the bank, the number, the total and the note "HD {bill number}"; on a temporary bill the note is the name of the table.

### TC-SAL-44: The QR pays into the account of the total
- **App:** Counter PC, bills paid by "Chuyển khoản"
- **Precondition:** Techcombank takes bills up to 200.000đ, MB up to 1.000.000đ, Vietcombank has no limit
- **Steps:**
  1. Pay bills of 200.000đ, 230.000đ, 1.000.000đ and 1.030.000đ and print each
- **Expected:**
  - `GET /print/bill/{id}` holds the QR of Techcombank, MB, MB and Vietcombank in that order, each with the total of its bill

### TC-SAL-45: A bill above every limit
- **App:** Counter PC, a bill paid by "Chuyển khoản"
- **Precondition:** Techcombank takes bills up to 200.000đ, MB up to 1.000.000đ; no account is without a limit
- **Steps:**
  1. Pay a bill of 1.030.000đ and print it
  2. Delete both accounts and print the bill again
- **Expected:**
  - Step 1: the bill holds the QR of MB, the account with the highest limit
  - Step 2: the bill holds no QR

### TC-SAL-47: The QR on every bill
- **App:** Counter PC, page "Tài khoản ngân hàng", then bills
- **Precondition:** Vietcombank has no limit; "In QR trên mọi hóa đơn" is not ticked
- **Steps:**
  1. Print the temporary bill of Bàn 1, pay it by "Tiền mặt" and print the bill
  2. As the director, tick "In QR trên mọi hóa đơn", then do the same with a second session
- **Expected:**
  - Step 1: neither page holds a QR
  - Step 2: both pages hold the QR of Vietcombank with their total; "Nhật ký" holds "Bật in QR trên mọi hóa đơn" once
