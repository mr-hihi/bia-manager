# Hướng dẫn sử dụng Quản lý Bi-a

Tài liệu dành cho giám đốc và nhân viên (thu ngân, phục vụ) của quán bi-a. Tài liệu chỉ nói về các chức năng cơ bản, theo đúng thứ tự một ngày làm việc: cài đặt, đăng nhập, kết nối điện thoại, bán hàng, thanh toán, báo cáo và các cài đặt cần thiết.

## Ai dùng gì

Quản lý Bi-a là một chương trình chạy trên **máy tính ở quầy**. Điện thoại của nhân viên không cần cài ứng dụng nào: chỉ cần quét mã QR là mở được, miễn là điện thoại và máy tính dùng **cùng một Wi-Fi** của quán.

| Thiết bị | Ai dùng | Dùng để làm gì |
|---|---|---|
| Máy tính ở quầy | Giám đốc, thu ngân | Cài đặt, tạo tài khoản, cấp quyền, bán hàng, xem báo cáo, in hóa đơn, giao ca, chấm công, tính lương |
| Điện thoại | Thu ngân, phục vụ, giám đốc | Bật bàn, thêm đồ, thanh toán ngay tại bàn; vẫn bán được khi máy tính mất điện |

Menu nằm bên trái màn hình (trên điện thoại là thanh dưới cùng với các mục hay dùng). Mỗi người chỉ thấy những mục mà giám đốc đã cho phép.

## Mục lục

1. [Cài đặt và mở app trên máy tính](#muc-1)
2. [Tạo tài khoản giám đốc, đăng nhập, đăng xuất](#muc-2)
3. [Kết nối điện thoại](#muc-3)
4. [Bán hàng: bàn và món](#muc-4)
5. [Thanh toán và in hóa đơn](#muc-5)
6. [Khi máy tính mất điện hoặc mất mạng](#muc-6)
7. [Hóa đơn](#muc-7)
8. [Giao ca, chấm công và lương](#muc-8)
9. [Đặt bàn](#muc-9)
10. [Báo cáo](#muc-10)
11. [Thuế](#muc-11)
12. [Kho cơ bản](#muc-12)
13. [Cài đặt cơ bản](#muc-13)
14. [Câu hỏi thường gặp](#cau-hoi-thuong-gap)

## 1. Cài đặt và mở app trên máy tính

Dùng cho máy tính Windows 10 hoặc 11 ở quầy. Chương trình là một tệp duy nhất tên `bia-manager.exe`, không cần chạy bộ cài đặt.

1. Chép tệp `bia-manager.exe` vào một thư mục cố định trên máy tính, ví dụ `C:\BiaManager`.
2. Bấm đúp vào tệp để chạy.
3. Một cửa sổ tên **Quản lý Bi-a** hiện ra với trang **Đăng nhập**. Chương trình đã chạy; dữ liệu của quán được lưu trong thư mục `C:\Users\<tên người dùng>\AppData\Local\BiaManager`.
4. Nếu lỡ chạy tệp lần nữa khi chương trình đang chạy, app không mở thêm bản thứ hai mà chỉ mở lại cửa sổ.

![Cửa sổ Quản lý Bi-a trên Windows. Hộp thoại phía trên là cảnh báo tường lửa của Windows (bản tiếng Anh), xuất hiện ở lần chạy đầu tiên](images/01-cua-so-app-windows.png)

### Lần đầu chạy: cảnh báo tường lửa của Windows

Ở lần chạy đầu tiên Windows hỏi có cho chương trình nhận kết nối hay không ("Do you want to allow public and private networks to access this app?").

1. Bấm **Allow** (Cho phép). Nếu không cho phép, điện thoại sẽ không vào được app.
2. Nếu đã lỡ đóng hộp thoại hoặc bấm Cancel, vào **Cài đặt > Hệ thống** trên máy tính. Sẽ có khung cảnh báo màu vàng: "Windows đang chặn điện thoại kết nối vào máy tính này…".
3. Bấm nút **Cho điện thoại kết nối**.
4. Windows hiện hộp thoại xin quyền quản trị trên màn hình máy tính: chọn **Có (Yes)**. Khung cảnh báo biến mất là xong.

![Trang Hệ thống với cảnh báo màu vàng và nút "Cho điện thoại kết nối"](images/01-nut-cho-dien-thoai-ket-noi.png)

### Tự khởi động cùng Windows

1. Vào **Cài đặt > Hệ thống**.
2. Tích ô **Tự chạy khi bật máy**. Màn hình báo "Đã bật tự chạy khi bật máy".
3. Từ lần sau, bật máy và đăng nhập Windows là chương trình tự chạy. Windows có thể chạy chương trình chậm khoảng 2 phút sau khi đăng nhập.

> **Lưu ý:** hãy chạy tay một lần và bấm **Allow** ở hộp thoại tường lửa trước, rồi mới bật tự khởi động. Khi chương trình tự chạy lúc bật máy, Windows không hỏi gì mà có thể tự chặn kết nối của điện thoại. Nếu bị chặn, dùng nút **Cho điện thoại kết nối** như ở trên.

Máy Mac cũng chạy được theo cách tương tự: chương trình mở trang app bằng trình duyệt mặc định.

## 2. Tạo tài khoản giám đốc, đăng nhập, đăng xuất

### Lần đầu sử dụng

Khi quán chưa có tài khoản nào, app tự mở trang **Tạo tài khoản giám đốc**.

1. Nhập **Họ tên**, **Tài khoản** (tên để đăng nhập) và **Mật khẩu** (ít nhất 6 ký tự).
2. Nhập lại mật khẩu ở ô **Nhập lại mật khẩu**. Hai lần phải giống nhau, nếu không app báo "Hai lần nhập mật khẩu không khớp".
3. Bấm **Tạo tài khoản**. App đăng nhập luôn và mở **Trang chủ**.

Chỉ tạo được tài khoản giám đốc một lần. Các nhân viên khác do giám đốc thêm trong **Cài đặt > Tài khoản** (xem mục 13).

![Trang Tạo tài khoản giám đốc (hình chụp lúc hai mật khẩu nhập chưa khớp nên có dòng báo lỗi màu đỏ)](images/02-tao-tai-khoan-giam-doc.png)

### Đăng nhập và đăng xuất

1. Mở app (máy tính hoặc điện thoại). Nếu chưa đăng nhập, app tự hiện trang **Đăng nhập**.
2. Nhập **Tài khoản** và **Mật khẩu**, bấm **Đăng nhập**. App không cho trình duyệt nhớ tài khoản và mật khẩu, và phím Enter không gửi: phải bấm nút.
3. Sai tài khoản hoặc mật khẩu thì app báo "Sai tài khoản hoặc mật khẩu". Nhập sai 5 lần liên tiếp, app khóa đăng nhập 1 phút.
4. Khi xong việc, bấm **Đăng xuất** ở góc trên bên phải. Dùng chung máy thì luôn đăng xuất để người sau không dùng nhầm tài khoản của bạn. Hết giờ làm thì giao ca, kết thúc ngày hoặc bấm **Ra về** trong trang **Chấm công** (mục 8), vì **Đăng xuất** không chấm giờ về.
5. Sang ngày mới, app yêu cầu mọi người đăng nhập lại. Người đang trong ca qua nửa đêm thì không bị đăng xuất.

![Trang Đăng nhập (hình chụp lúc nhập sai mật khẩu)](images/02-dang-nhap.png)

## 3. Kết nối điện thoại

Mỗi điện thoại chỉ cần làm một lần. Mục đích là để điện thoại tin tưởng máy tính của quán, nhờ đó app vẫn mở được cả khi máy tính tắt.

Trên **máy tính**:

1. Đăng nhập bằng tài khoản giám đốc, vào **Cài đặt > Kết nối điện thoại**.
2. Trang có hai mã QR: **1. Cài chứng chỉ - làm một lần trên mỗi điện thoại** và **2. Mở ứng dụng**. Bên dưới mã thứ nhất có dãy **Mã vân tay SHA-256 của chứng chỉ**.

![Trang Kết nối điện thoại với hai mã QR và mã vân tay](images/03-ket-noi-dien-thoai-qr.png)

Trên **điện thoại** (đang bắt cùng Wi-Fi với máy tính):

1. Dùng camera quét mã QR số 1 và mở đường dẫn hiện ra. Trang **Kết nối điện thoại với máy tính quán** mở ra.
2. **So vân tay trước khi cài:** xem mã vân tay (SHA-256) của chứng chỉ trên điện thoại và so với dãy mã trên màn hình máy tính. Chỉ cần khác một ký tự thì đừng cài, hãy báo giám đốc.
   - iPhone: ở màn cài hồ sơ bấm **Thêm chi tiết**, chọn chứng chỉ, xem dòng **Dấu vân tay** (SHA-256).
   - Android: sau khi cài, vào Cài đặt > Bảo mật > Mã hóa và thông tin xác thực > Thông tin xác thực đáng tin cậy > Người dùng, chọn chứng chỉ để xem vân tay. Nếu khác thì bấm **Xóa**.
3. Cài chứng chỉ:
   - iPhone: dùng Safari, bấm **Tải chứng chỉ**, bấm **Cho phép**. Mở Cài đặt, chọn **Đã tải về hồ sơ**, bấm Cài đặt rồi nhập mật mã máy. Sau đó vào Cài đặt > Cài đặt chung > Giới thiệu > Cài đặt tin cậy chứng nhận và bật chứng chỉ **Quan ly Bi-a Local CA**.
   - Android: bấm **Tải chứng chỉ**. Mở Cài đặt > Bảo mật > Mã hóa và thông tin xác thực > Cài đặt chứng chỉ > Chứng chỉ CA > **Vẫn cài đặt**, rồi chọn tệp vừa tải.
4. Quay lại màn hình máy tính, dùng camera quét mã QR số 2 (**Mở ứng dụng**), đăng nhập bằng tài khoản của bạn.
5. **Quan trọng:** hãy mở app một lần khi máy tính đang bật và có mạng. Lúc đó điện thoại lưu sẵn app vào bộ nhớ nên về sau mở được cả khi máy tính tắt.

Nếu địa chỉ IP của máy tính đổi, trang **Kết nối điện thoại** hiện dòng cảnh báo màu vàng "IP máy tính đã đổi - quét lại QR". Khi đó quét lại QR. Để khỏi phải quét lại, nhờ người kỹ thuật đặt IP cố định cho máy tính trên router.

## 4. Bán hàng: bàn và món

Vào **Bán hàng** (ở menu bên trái, hoặc thanh dưới cùng trên điện thoại). Trang **Danh sách bàn** hiện mỗi bàn là một thẻ. Màu thẻ cho biết trạng thái:

| Màu | Trạng thái | Ý nghĩa |
|---|---|---|
| Trắng | Trống | Bàn chưa có khách |
| Xanh dương | Đang chơi | Đang tính giờ; thẻ hiện đồng hồ, **Tiền giờ**, **Tiền đồ** và **Tạm tính** (điện thoại chỉ hiện **Tạm tính**) |
| Tím | Tạm dừng | Đồng hồ đứng, không tính thêm tiền giờ |
| Đỏ | Chờ thanh toán | Đã tắt bàn, chờ khách trả tiền |

Dòng nút **Tất cả**, **Bàn lỗ**, **Bàn Trà - Nước**… phía trên giúp lọc bàn theo loại. Dòng nút **Đang chơi**, **Tạm dừng**, **Chờ thanh toán**, **Trống** lọc theo trạng thái và cho biết số bàn của từng trạng thái. Hai cách lọc dùng cùng lúc được.

Trên mỗi thẻ có bốn nút: **Bật**, **Tạm dừng**, **Tắt** và **Giỏ hàng**. Nút không dùng được ở trạng thái hiện tại thì mờ đi (trên điện thoại thì ẩn). Bấm **Bật**, **Tạm dừng**, **Tắt** là có tác dụng ngay, không phải mở trang của bàn. Thao tác bị máy chủ từ chối thì app báo lý do, ví dụ "Bạn không có quyền thực hiện thao tác này".

Bấm vào chỗ khác trên thẻ (tên bàn, đồng hồ hoặc khoảng trống) là mở trang chi tiết bàn đó để thanh toán. Chỉ nút **Giỏ hàng** mới mở khung chọn món.

![Sơ đồ bàn: tất cả bàn đang trống](images/04-ban-hang-so-do-ban.png)

### Bật bàn

1. Bấm nút **Bật** trên thẻ bàn trống. Bàn chuyển sang **Đang chơi** và bắt đầu tính tiền giờ theo từng phút.
2. Nếu bàn đang giữ cho khách đặt trước, app hỏi khách đã tới chưa; trả lời xong bàn mới chạy.
3. Nếu app báo "Bàn chưa có bảng giá, chưa bật được", nhờ giám đốc khai báo giá cho bàn (mục 13).

### Chọn món nhanh

1. Ở trang **Danh sách bàn**, bấm nút **Giỏ hàng** trên thẻ bàn. Khung chọn món mở ra: trên máy tính nằm bên phải, trên điện thoại chiếm cả màn hình. Bàn còn trống thì bấm **Bật bàn** trước.
2. Tìm món bằng ô **Tìm món** hoặc chọn nhóm món, rồi bấm vào ảnh món hoặc dấu **+**. Dấu **−** để bớt.
3. Cần dặn bếp hay quầy bar thì gõ vào ô **Ghi chú** của món (tối đa 100 ký tự). Trên điện thoại, bấm **Xem & ghi chú** để thấy ô này. Ghi chú hiện ở trang chi tiết bàn, không in ra hóa đơn.
4. Bấm **Giá đặc biệt** nếu bán theo giá đặc biệt. Giá này áp dụng cho mọi món đang chọn của bàn; món chưa có giá đặc biệt giữ giá chung.
5. Bấm **Thêm … món vào Bàn …**. Khung vẫn mở để chọn tiếp.

Đổi bàn mà không cần đóng khung: trên máy tính bấm nút **Giỏ hàng** trên thẻ của bàn kia ở bên trái; trên điện thoại bấm **‹** **›** để sang bàn đang có khách, hoặc bấm tên bàn để chọn bàn bất kỳ. Món đang chọn của mỗi bàn được giữ riêng, số màu cam trên thẻ là số món chưa thêm vào bàn.

> **Lưu ý:** bấm **Hủy** hoặc **✕**, hoặc mở trang chi tiết bàn (kể cả khi bấm vào chỗ trống trên thẻ), sẽ bỏ hết món đã chọn mà chưa thêm của **mọi** bàn.

Muốn thanh toán, chuyển bàn hay trả món, bấm **Chi tiết & thanh toán** (điện thoại: **Thanh toán**).

### Thêm món ở trang chi tiết bàn

1. Trong bàn đang chơi, bấm **Thêm đồ**.
2. Gõ tên món vào ô **Tìm món** (gõ không dấu cũng tìm ra, ví dụ "tra chanh" ra "trà chanh"), hoặc chọn nhóm món.
3. Bấm vào món để cho vào **Giỏ hàng**. Dùng **Thêm một** / **Bớt một** để đổi số lượng, **Xóa tất cả** để làm lại.
4. Bấm **Thêm sản phẩm** (có ghi số món). Màn hình báo "Đã thêm 3 món" và các món hiện trong khung **Dịch vụ đang dùng**.

![Chi tiết một bàn đang chơi: các nút Tắt, Tạm dừng, Thêm đồ, Chuyển bàn, danh sách dịch vụ và khung Thanh toán](images/04-ban-hang-chi-tiet-ban.png)

### Trả món

Khi khách trả lại món đã gọi: bấm biểu tượng mũi tên cong màu cam (nút "trả") ở cuối dòng món, xác nhận câu hỏi "Trả 1 … ?". Số lượng và tiền giảm đi tương ứng. Nút này chỉ có khi quán bật tính năng "Cho trả đồ đã gọi" và bạn có quyền trả đồ.

### Tạm dừng và tiếp tục

Khách nghỉ giữa chừng: bấm **Tạm dừng** (bàn chuyển màu tím, đồng hồ đứng). Khi khách chơi tiếp, bấm **Tiếp tục**.

### Chuyển bàn

1. Bấm **Chuyển bàn**.
2. Chọn bàn trống muốn chuyển sang. Tiền giờ trước đó được giữ, thời gian sau tính theo giá của bàn mới.
3. App báo "Đã chuyển sang …".

### Tắt bàn

1. Khi khách chơi xong, bấm **Tắt**. Đồng hồ dừng, bàn chuyển sang **Chờ thanh toán**.
2. Nếu khách muốn chơi tiếp, bấm **Bật** để chạy lại.
3. Muốn tính tiền, làm tiếp theo mục 5.

> **Lưu ý:** biểu tượng bút chì ở dòng **Tiền giờ** dùng để sửa giờ bắt đầu, dấu X đỏ dùng để xóa dòng tiền giờ. Hai nút này chỉ hiện với người được phân quyền.

## 5. Thanh toán và in hóa đơn

Thanh toán nằm ngay trong trang chi tiết bàn, khung **Thanh toán** bên phải. Khung hiện **Tiền giờ**, **Tiền đồ**, **Giảm giờ**, **Giảm đồ** và **Tổng tiền**.

### Giảm giá và chọn khách

1. Bấm vào dòng **Khuyến mãi & khách hàng** để mở rộng.
2. **Khách hàng:** gõ tên, mã thẻ hoặc số điện thoại để tìm khách quen và chọn. Khách có thẻ được giảm giờ, giảm đồ theo mức đã khai báo. Bấm **Bỏ khách** để gỡ.
3. **Chương trình khuyến mãi:** chọn một chương trình trong danh sách (mặc định **Không áp dụng**).
4. **Giảm giá thủ công:** ở **Giảm giờ** hoặc **Giảm đồ**, chọn **Giảm theo %** hoặc **Giảm số tiền**, nhập số, nhập **Lý do giảm giá** (bắt buộc), rồi bấm **Áp dụng giảm giá**. Bấm **Bỏ giảm giá** để hủy.
5. Tổng tiền tự cập nhật.

![Khung thanh toán sau khi chọn khách quen: giảm giờ, giảm đồ theo thẻ khách](images/05-thanh-toan-khach-giam-gia.png)

### Thanh toán

1. Bấm **TT Tiền Mặt** (khách trả tiền mặt) hoặc **TT Chuyển Khoản** (khách chuyển khoản).
2. App hỏi lại "Xác nhận thanh toán tiền mặt? Tổng tiền: …". Kiểm tra số tiền rồi bấm OK.
3. Màn hình báo "Đã thanh toán · HĐ #…" và quay về danh sách bàn. Bàn trở lại **Trống**. Ngay phía trên danh sách có dòng xanh "Vừa thanh toán Bàn … · HĐ #…" với nút **In lại** và **Đóng**.

### In hóa đơn và phiếu tạm tính

- Hóa đơn in ra **máy in của máy tính ở quầy** (máy in mặc định của Windows), kể cả khi thanh toán từ điện thoại.
- Trên máy tính ở quầy, tích ô **Máy này in hóa đơn** ở thanh trên cùng, **chỉ ở một máy tính duy nhất**. Ô này không hiện trên điện thoại.
- Muốn in lại: bấm **In lại** ở dòng "Vừa thanh toán…", hoặc mở hóa đơn trong mục **Doanh thu** (mục 7). App báo "Đã gửi lệnh in tới máy tính".
- Ô **Không in hóa đơn** trong khung thanh toán: tích khi khách không lấy hóa đơn. Ô này chỉ hiện với người được phép.
- Nút **In tạm tính** (trong chi tiết bàn) in phiếu "PHIẾU TẠM TÍNH" để khách xem trước số tiền, chưa phải hóa đơn. Nút chỉ hiện khi giám đốc bật "Cho in phiếu tạm tính" ở **Cài đặt > Thông tin quán**.

### Mã QR chuyển khoản

Khi khách chuyển khoản, hóa đơn in kèm mã QR "Quét mã để chuyển khoản" để khách quét là ra đúng số tiền. Quán khai được nhiều tài khoản ngân hàng, mỗi tài khoản nhận hóa đơn đến một mức tiền; app chọn tài khoản theo tổng tiền của hóa đơn. Giám đốc khai báo:

1. Vào **Cài đặt > Tài khoản ngân hàng**, bấm **Thêm tài khoản**.
2. Chọn **Ngân hàng** (hoặc "Ngân hàng khác (nhập mã BIN)" rồi nhập mã BIN 6 số và tên ngân hàng), nhập **Số tài khoản** và **Chủ tài khoản**.
3. Ở ô **Dùng cho hóa đơn đến (đ)**, nhập mức cao nhất mà tài khoản này nhận. Để trống nghĩa là tài khoản nhận mọi số tiền lớn hơn các mức khác.
4. Bấm **Lưu tài khoản**. Muốn đổi hay bỏ tài khoản thì bấm **Sửa** hoặc **Xóa** trên thẻ của nó. Hai tài khoản không được trùng mức tiền.
5. Tích ô **In QR trên mọi hóa đơn (cả tiền mặt và phiếu tạm tính)** nếu muốn cả hóa đơn tiền mặt và phiếu tạm tính cũng có mã QR. Ô này lưu ngay khi tích.

Ví dụ hai mức: tài khoản thứ nhất để mức 200.000đ, tài khoản thứ hai để mức 1.000.000đ. Hóa đơn đến 200.000đ dùng tài khoản thứ nhất, trên 200.000đ đến 1.000.000đ dùng tài khoản thứ hai. Hóa đơn trên 1.000.000đ dùng tài khoản để trống mức; không có tài khoản nào để trống thì dùng tài khoản có mức cao nhất, ở đây là tài khoản thứ hai. Chưa có tài khoản nào thì hóa đơn không in mã QR.

![Trang Tài khoản ngân hàng ở bản trước, khi chỉ khai được một tài khoản (số tài khoản trong hình là số mẫu)](images/05-tai-khoan-ngan-hang.png)

## 6. Khi máy tính mất điện hoặc mất mạng

Điện thoại đã kết nối đúng như mục 3 thì vẫn bán hàng được khi không nói chuyện được với máy tính.

1. Khi mất kết nối, phía trên màn hình điện thoại hiện dải đỏ **Mất kết nối máy chủ · N thao tác chờ gửi**. Số N tăng lên sau mỗi thao tác bạn làm.
2. Cứ làm việc bình thường: bật bàn, thêm đồ, tắt bàn, thanh toán, thêm lượt đặt bàn. Điện thoại lưu các thao tác lại trên máy.
3. Hóa đơn làm lúc mất kết nối mang số tạm, dạng "HĐ tạm #…", và dòng "chờ máy chủ cấp số chính thức". Nút **In lại** tạm thời bị khóa.
4. Khi máy tính có điện và mạng trở lại, **điện thoại tự gửi** các thao tác về. Không cần bấm gì: dải đỏ biến mất, số N về 0 và hóa đơn nhận số chính thức.
5. Hóa đơn thanh toán lúc mất kết nối được in ở máy tính sau khi đồng bộ, **nếu đồng bộ trong vòng 10 phút** sau khi thanh toán. Đồng bộ muộn hơn thì không tự in, hãy dùng **In lại**.

![Điện thoại mất kết nối: dải đỏ "Mất kết nối máy chủ · 3 thao tác chờ gửi" mà vẫn thao tác bàn bình thường](images/06-mat-ket-noi-banner.png)

Cần biết thêm:

- Điện thoại chưa từng mở app khi máy tính còn bật thì không mở được app lúc máy tính tắt (xem bước 5 của mục 3).
- Các trang báo cáo và kho cần kết nối với máy tính. Khi mất kết nối chúng báo "Cần kết nối máy tính để xem báo cáo".
- Nếu dải thông báo ghi "Có thao tác chờ gửi quá 24 giờ - mở app khi có Wi-Fi", hãy mang điện thoại về chỗ có Wi-Fi của quán và mở app để gửi.
- Nếu app báo "Giờ điện thoại lệch … phút so với máy tính", hãy bật giờ tự động trong cài đặt điện thoại.

## 7. Hóa đơn

Hóa đơn nằm ở mục **Doanh thu** (nhóm **Vận hành**).

1. Chọn kỳ: **Hôm nay**, **Tháng**, **Quý** hoặc **Khoảng** (tự chọn "Từ giờ" - "Đến giờ").
2. Lọc thêm theo **Số hóa đơn**, **Nhân viên**, **Khuyến mãi**, **Bàn**, **Trạng thái** (ví dụ chỉ xem hóa đơn **Đã hủy**).
3. Danh sách hiện cột **STT**, **Ngày TT**, **Tên Bàn**, **Tiền Giờ**, **Tiền Đồ**, **Giảm**, **Thành Tiền**… Dòng cuối bảng là **Tổng** của các hóa đơn đã thanh toán. Mỗi trang 50 hóa đơn, dùng **Trang trước** / **Trang sau** để chuyển trang.

![Danh sách hóa đơn với các bộ lọc](images/07-hoa-don-danh-sach.png)

### Xem chi tiết và in lại

Bấm số ở cột **STT**. Hộp **Chi tiết hóa đơn #…** hiện ngày thanh toán, bàn, thu ngân, khách, khuyến mãi, phương thức, từng dòng tiền giờ và món. Bấm **In lại** để in lại hóa đơn.

![Chi tiết một hóa đơn với ba nút In lại, Mở lại, Hủy hóa đơn](images/07-hoa-don-chi-tiet.png)

### Hủy hóa đơn

1. Mở hóa đơn, bấm **Hủy hóa đơn**.
2. App hỏi "Hủy hóa đơn #…?" và yêu cầu nhập **lý do hủy** (bắt buộc, nếu để trống app báo "Vui lòng nhập lý do").
3. Hóa đơn bị hủy hiện chữ **Đã hủy** màu đỏ, dòng bị gạch ngang, **không tính vào doanh thu** nhưng vẫn được lưu lại cùng lý do. Việc hủy được ghi vào **Cài đặt > Nhật ký**.

### Mở lại hóa đơn

Khi thanh toán nhầm: mở hóa đơn, bấm **Mở lại** rồi xác nhận. Hóa đơn cũ bị hủy, bàn quay lại trạng thái **Chờ thanh toán** để bạn sửa và thanh toán lại. App báo "Đã mở lại bàn của hóa đơn #…".

Hủy, mở lại và in lại chỉ dùng được với người có quyền tương ứng. Thu ngân thông thường có thể chỉ thấy mục **Giao ca** mà không thấy **Doanh thu**.

## 8. Giao ca, chấm công và lương

App tự ghi giờ vào, giờ về của nhân viên, đối chiếu tiền trong két mỗi lần giao ca và tính lương từ giờ công. Các việc trong mục này cần máy tính ở quầy đang bật; nếu không, điện thoại báo "Cần máy tính ở quầy đang bật".

### Giờ vào và giờ về

- **Giờ vào:** app tự chấm khi nhân viên đăng nhập lần đầu trong ngày, trên máy tính hay điện thoại đều tính. Đăng nhập lại trong lúc đang làm thì giữ giờ vào đầu tiên. Phục vụ còn chấm được ngay tại quầy (xem mục dưới).
- **Giờ về:** app chấm khi giao ca, khi kết thúc ngày, hoặc khi bấm **Ra về** trong trang **Chấm công** hay trang **Phục vụ**.
- Người đang giữ két thấy nút **Giao ca** thay cho **Ra về**: phải giao ca hoặc kết thúc ngày.
- Đã ra về mà quay lại làm trong ngày thì vào **Chấm công**, bấm **Vào ca**.
- **Đăng xuất** không chấm giờ về.
- Quá 16 tiếng chưa chấm về thì dòng đó thành **Quên chấm về** và chưa được tính lương cho tới khi quản lý sửa lại.

Chỉ người có quyền **Chấm công** mới được chấm giờ. Theo mặc định đó là các vai trò **Thu Ngân**, **Phục vụ** và **Lễ tân**; giám đốc không bao giờ bị chấm công.

Trang **Chấm công** cho biết bạn đang làm từ mấy giờ, hay chưa vào ca, và liệt kê giờ công của riêng bạn. Nhân viên không bán hàng đăng nhập xong là vào thẳng trang này. Khi về, bấm **Ra về**; riêng người đang giữ két phải **Giao ca** trước.

### Phục vụ chấm công tại quầy

Phục vụ không cần dùng điện thoại: đến máy tính ở quầy chấm công, thu ngân vẫn giữ đăng nhập của mình.

- **Ai mở được trang:** người có quyền **Chốt ca / thanh toán ca**, trừ tài khoản có vai trò **Phục vụ**.
- **Danh sách:** các tài khoản vai trò **Phục vụ** đang hoạt động và có quyền **Chấm công**.

1. Thu ngân mở **Phục vụ** (nhóm **Vận hành**, ngay sau **Chấm công**).
2. Phục vụ bấm vào thẻ có tên mình. Thẻ ghi **Đang làm từ** mấy giờ, hoặc **Chưa vào ca**.
3. Phục vụ nhập mật khẩu của mình vào ô **Mật khẩu**, rồi bấm **Vào ca** khi đến hoặc **Ra về** khi về. App báo tên kèm "Đã chấm giờ vào" và giờ vào, hoặc "Đã chấm giờ về" và thời gian đã làm.
4. Sai mật khẩu thì app báo "Mật khẩu của phục vụ không đúng"; sai 5 lần liên tiếp thì khóa 1 phút.

### Giao ca cho người sau

1. Người đang giữ két vào **Giao ca**. Khung đầu trang hiện **Tiền đầu ca**, **Tiền mặt bán được**, **Tiền mặt phải có** và **Chuyển khoản theo máy**.
2. Chọn người ở ô **Chọn người nhận ca**.
3. Đếm két và nhập vào ô **Tiền mặt**.
4. Có thể ghi thêm ở ô **Chú thích**. Bấm Enter để xuống dòng; ô tự cao lên cho thấy hết chữ.
5. Người nhận ca tự nhập mật khẩu của mình vào ô **Mật khẩu người nhận ca**.
6. Bấm **Giao ca**. App chấm giờ về cho người giao, giờ vào cho người nhận, rồi chuyển máy sang tài khoản người nhận.

Số tiền mặt vừa bàn giao là **Tiền đầu ca** của ca sau.

### Kết thúc ngày làm việc

1. Vào **Giao ca**, đếm két, nhập **Tiền mặt** và ghi **Chú thích** nếu cần. Không cần chọn người nhận và mật khẩu.
2. Bấm **Kết thúc ngày làm việc**. App nhắc nếu còn bàn đang chơi và liệt kê những người chưa ra về.
3. Nhập **Tiền để lại két**. Đây là tiền đầu ca của ngày hôm sau, không được lớn hơn số tiền mặt đếm được.
4. Bấm **Xác nhận kết thúc ngày**. App chấm giờ về cho tất cả những người còn đang làm và đăng xuất bạn khỏi máy.

Người có quyền xem doanh thu thấy thêm danh sách **Các ca đã chốt** ở cuối trang, lọc theo **Hôm nay**, **Tháng**, **Quý**, **Khoảng**. Cột **Chênh tiền mặt** trong danh sách cho biết ca đó khớp, thiếu hay thừa bao nhiêu.

### Xem và sửa giờ công

Nhân viên xem giờ công của mình trong trang **Chấm công**. Quản lý và giám đốc vào **Giờ công** để xem của mọi người, lọc theo thời gian và nhân viên, và tải về bằng nút **Xuất Excel**.

Để sửa một dòng, bấm **Sửa**, chỉnh **Giờ vào**, **Giờ về**, nhập **Lý do** rồi bấm **Lưu**. Dòng đó chuyển thành **Đã sửa**. Dòng **Đang làm** chưa sửa được, và giờ công của tháng đã chốt lương thì phải mở lại tháng trước.

### Bảng lương

Chỉ người có quyền **Xem / sửa lương** thấy trang này.

1. Đặt đơn giá: vào **Bảng lương**, bấm **Đặt đơn giá**, chọn nhân viên, nhập **Đơn giá mỗi giờ** và **Áp dụng từ ngày**. Giờ công trước ngày đó giữ đơn giá cũ.
2. Chọn **Tháng** để xem giờ công, tiền lương và số thực nhận của từng người. Tiền lương tính theo từng phút và làm tròn đến 1.000đ.
3. Bấm **Thưởng / trừ** ở dòng của nhân viên để cộng thêm, hoặc nhập số có dấu trừ để trừ bớt. Phải có ghi chú.
4. Hết tháng, bấm **Chốt lương**. Giờ công, đơn giá và thưởng / trừ của tháng đó bị khóa. Còn người **Quên chấm về** hoặc **Đang làm** thì app chưa cho chốt và nêu tên người đó.
5. Cần sửa sau khi chốt thì bấm **Mở lại**. Bấm **Xuất Excel** để tải bảng lương.

## 9. Đặt bàn

### Danh sách đặt bàn

Vào **Đặt bàn**. Dòng đầu trang cho biết có bao nhiêu lượt **chờ duyệt**, **đang giữ bàn**, **lượt gần đây**. Ba nhóm **Chờ duyệt**, **Đang giữ** và **Gần đây** nằm ngay bên dưới.

1. Bấm **Thêm lượt** để nhập đặt bàn mới: **Tên khách**, **Số điện thoại**, **Số người**, **Bàn**, **Bắt đầu**, **Kết thúc** (để trống thì app tính theo thời lượng mặc định) và **Ghi chú**. Các ô có dấu sao là bắt buộc. Bấm **Lưu lượt đặt**.
2. Lượt thêm bằng nút **Thêm lượt** được **giữ bàn** ngay và nằm ở nhóm **Đang giữ**. Với lượt đang ở **Chờ duyệt** (nếu có), bấm **Duyệt** để giữ bàn hoặc **Từ chối**.
3. Khi khách đến, bấm **Khách tới** trên thẻ đặt bàn để đánh dấu khách đã tới (lượt chuyển sang **Gần đây** với nhãn **Đã tới**). Việc bật bàn tính giờ làm ở màn Bán hàng, xem đoạn dưới.
4. Khách đổi giờ hoặc đổi bàn: bấm **Dời**. Khách hủy: bấm **Hủy** và nhập lý do.
5. Lượt quá giờ giữ bàn có nhãn đỏ **Quá giờ giữ**. Lượt trùng giờ với lượt khác có dòng cam "Trùng giờ với lượt khác, cần kiểm tra lại".

Nếu bàn đang được giữ cho khách đặt trước mà bạn bấm **Bật** ở màn Bán hàng, app hỏi "Bàn đang giữ cho … lúc …. Khách đã tới?" với ba lựa chọn: **Đã tới** (bật bàn cho khách đã đặt, lượt đặt chuyển sang đã tới), **Mở cho khách khác** (vẫn bật bàn, lượt đặt vẫn được giữ) hoặc **Thôi** (không làm gì). Cách này là cách nhanh nhất khi khách đặt bàn tới: bấm **Đã tới** là bàn bắt đầu tính giờ.

![Danh sách đặt bàn: nhóm "Đang giữ" với các nút Khách tới, Dời, Hủy](images/09-dat-ban-danh-sach.png)

### Lịch đặt bàn

Vào **Lịch đặt bàn** để xem toàn bộ lượt đặt theo giờ. Mỗi hàng là một bàn, mỗi khối màu là một lượt đặt: xanh lá là đang giữ, cam là chờ duyệt, xanh dương là khách đã tới. Dùng **← Hôm trước**, **Hôm sau →** hoặc chọn ngày để đổi ngày. Một ngày được tính theo giờ bắt đầu ngày kinh doanh của quán (trong hình là từ 06:00 đến 06:00 hôm sau). Dòng "N lượt chưa xếp bàn" cho biết các lượt chưa có bàn.

Giám đốc chỉnh thời gian giữ bàn, thời lượng mặc định, tự duyệt… ở **Cài đặt > Cài đặt đặt bàn**.

![Lịch đặt bàn theo giờ trong ngày](images/09-lich-dat-ban.png)

## 10. Báo cáo

Dành cho giám đốc và người được cấp quyền xem báo cáo. Các trang này cần kết nối với máy tính.

### Trang chủ

Mục **Trang chủ** là bảng nhanh của hôm nay:

- **Dự kiến:** tiền thực nhận cộng tiền tạm tính của các bàn chưa thanh toán.
- Tiếp theo, đúng thứ tự: **Doanh thu**, **Tiền giờ**, **Tiền đồ**, **Giảm giờ**, **Giảm đồ**, **Mua đồ**, **Thực nhận**. Mỗi thẻ so với hôm qua.
- **Thực nhận** là tiền khách đã trả và chưa trừ Mua đồ (thẻ ghi "Chưa trừ Mua đồ").
- **Đang chơi:** số bàn đang chơi trên tổng số bàn.
- **Số hóa đơn:** cũng so với hôm qua.

Kéo xuống là biểu đồ **7 ngày gần nhất**, **Hóa đơn gần nhất**, **Món bán chạy** và **Trả đồ hôm nay**. Nếu có hóa đơn thu về 0 đồng, đầu trang hiện dòng vàng "Có … hóa đơn thu về 0 đ cần kiểm tra" kèm nút **Xem hóa đơn**.

![Trang chủ với các thẻ số liệu và cảnh báo hóa đơn 0 đồng (hình chụp bản trước, thứ tự thẻ nay đã đổi)](images/10-trang-chu.png)

### Báo cáo doanh thu

Vào **Quản lý > Báo cáo doanh thu**. Chọn kỳ **Tuần**, **Tháng** hoặc **Quý**, dùng hai nút mũi tên trái và phải để xem kỳ trước hoặc kỳ sau (nút mũi tên phải bị tắt khi đang ở kỳ hiện tại), bấm **Tải lại** để cập nhật. Trang gồm:

- Các thẻ so với kỳ trước, đúng thứ tự: **Doanh thu**, **Tiền giờ**, **Tiền đồ**, **Giảm giờ**, **Giảm đồ**, **Mua đồ**, **Thực nhận** (chưa trừ Mua đồ), **Số hóa đơn**.
- Biểu đồ **Doanh thu theo ngày**.
- **Bảng doanh thu theo ngày**, mỗi ngày một dòng với 9 cột: **STT**, **Ngày Bắt Đầu**, **Ngày Kết Thúc**, **Tiền Giờ**, **Tiền Đồ**, **Giảm Giá Game**, **Giảm Giá Đồ**, **Mua Đồ**, **Thực Thu**. Dòng cuối **Tổng cộng** là tổng Thực Thu của kỳ.
- Các bảng **Theo loại bàn**, **Theo danh mục**, **Khuyến mãi**.

**Thực Thu** là tiền khách đã trả (đã làm tròn) trừ **Mua Đồ**, tức tiền các phiếu nhập hàng trong ngày, nên có thể là số âm. Một ngày tính từ giờ bắt đầu ngày kinh doanh của quán đến trước giờ đó hôm sau. Bấm **Xuất Excel** để tải bảng của đúng kỳ đang xem (tệp dạng `doanh-thu-2026-12-01_2026-12-31.xlsx`); app báo "Đã tải file Excel".

![Báo cáo doanh thu theo tuần (hình chụp bản trước, chưa có thẻ Mua đồ và bảng theo ngày)](images/10-bao-cao-doanh-thu.png)

### KPI nhân viên và trả đồ

- **KPI nhân viên:** thống kê món mà từng nhân viên gọi cho khách, lọc theo kỳ, **Người gọi món**, **Danh mục**, **Khu vực**, **Món**. Có hai thẻ **Tổng số món** và **Tổng tiền đồ**.
- **Trả đồ:** danh sách các lượt trả món (giờ trả, bàn, tên món…), lọc theo kỳ, **Nhân viên**, **Danh mục**, **Khu vực**.

![Trang Trả đồ trên điện thoại](images/10-tra-do.png)

## 11. Thuế

Dành cho giám đốc. Trang **Thuế** tổng hợp số liệu để đối chiếu và nhập vào eTax hoặc dịch vụ công; đây không phải là tờ khai nộp thẳng. Số liệu và các điểm "chưa kiểm" cần được kế toán hoặc cơ quan thuế xác nhận.

### Xem thuế và xuất Excel

1. Vào **Quản lý > Thuế**.
2. Chọn cách xem: **Tháng**, **Quý**, **6 tháng** hoặc **Năm**. Chọn quý hoặc tháng cụ thể và nhập **Năm** (ví dụ 2026). Nếu để trống năm, app báo "Chọn năm và kỳ hợp lệ để xem thuế".
3. Trang hiện **Doanh thu kỳ**, **Lũy kế từ đầu năm**, **Hóa đơn hủy** (không tính vào doanh thu), bảng doanh thu theo ngày chia theo nhóm (**Hàng hóa**, **Dịch vụ - bi-a**, **Ăn uống tại bàn**, **Khác**) và phần **Thuế phải nộp** (**GTGT phải nộp**, **TNCN còn nộp**…).
4. Bấm **Xuất Excel**. App tải về tệp dạng `thue-2026-quy-4.xlsx` và báo "Đã tải file Excel".

![Trang Thuế theo quý, có nút Xuất Excel](images/11-thue-bao-cao.png)

### Cài đặt hồ sơ thuế

1. Vào **Cài đặt > Cài đặt thuế**.
2. Khai báo tỷ lệ GTGT và TNCN theo nhóm ngành nghề, **Ngưỡng doanh thu năm (đ)**, **Nhánh khai thuế** (**Tự động theo doanh thu**, **Luôn dưới ngưỡng** hoặc **Luôn trên ngưỡng**), mức trừ doanh thu tính TNCN mỗi năm và các mục **Giảm thuế** (**Giảm TNCN (%)**, **Các năm được giảm TNCN**, **Giảm GTGT (%)**, **Giảm GTGT đến hết ngày**).
3. Bấm **Lưu**. App báo "Đã lưu cài đặt thuế".
4. Mã số thuế và địa điểm kinh doanh in trên tờ khai nhập ở **Cài đặt > Thông tin quán**.
5. **Cài đặt > Nhóm thuế món** cho phép chọn nhóm thuế cho từng món, hoặc chọn một danh mục rồi bấm **Áp cho cả danh mục**.

![Cài đặt thuế sau khi lưu](images/11-cai-dat-thue.png)

## 12. Kho cơ bản

Các mục kho nằm trong nhóm **Quản lý**: **Nhập hàng**, **Xuất kho**, **Nhà cung cấp**, **Tồn kho**, **Kiểm kho**.

### Nhập hàng

1. Vào **Nhập hàng**. Chọn kỳ (**Hôm nay**, **Tháng**, **Quý**, **Khoảng**), có thể lọc theo **Nhà cung cấp** và **Kho**.
2. Bấm **Nhập hàng** để mở phiếu mới. Chọn **Kho** (bắt buộc) và nhà cung cấp (không bắt buộc), thêm từng mặt hàng: gõ tên món để tìm, nhập số lượng và giá nhập. Tích **Đã trả tiền** nếu đã thanh toán cho nhà cung cấp.
3. Bấm **Lưu phiếu**. App báo "Đã lưu phiếu nhập" và phiếu hiện trong danh sách với mã dạng `PN-20261221-007`.
4. Sửa hoặc xóa phiếu nhập sai ở dòng của phiếu đó. Phiếu xóa đi không còn tính vào tồn kho.
5. **Xuất kho** hoạt động tương tự (phiếu xuất có mã dạng `PX-…`), dùng khi lấy hàng ra khỏi kho không qua bán hàng, ví dụ hàng hỏng. **Nhà cung cấp** là nơi thêm tên, số điện thoại, địa chỉ nhà cung cấp.

![Trang Nhập hàng](images/12-nhap-hang.png)

### Tồn kho

Vào **Tồn kho** để xem mỗi mặt hàng còn bao nhiêu: các cột **Đầu kỳ**, **Nhập**, **Bán**, **Xuất**, **Điều chỉnh**, **Tồn cuối** và **Giá trị**. Dòng màu đỏ là mặt hàng tồn âm (thường do chưa nhập hàng vào kho nhưng đã bán). Dấu ⚠ cạnh giá trị nghĩa là mặt hàng thiếu lịch sử nhập, nên giá trị chỉ là ước tính theo giá nhập gần nhất.

### Kiểm kho

Dùng khi đếm hàng thực tế để chỉnh tồn kho cho khớp.

1. Vào **Kiểm kho**, bấm **Tạo phiếu kiểm kho**. Phiếu mới ở trạng thái **Nháp**.
2. Bấm **Mở** ở dòng phiếu. Với mỗi mặt hàng đã đếm, nhập số vào ô **Số đếm**. Mặt hàng chưa đếm cứ để trống. Cột **Lệch** cho biết thiếu hay thừa so với **Tồn hệ thống**.
3. Bấm **Lưu số đếm**. Có thể đếm dở, lưu rồi đếm tiếp sau.
4. Đếm xong, bấm **Áp dụng**, xác nhận. Tồn kho của những mặt hàng đã đếm được chỉnh đúng bằng số đếm và phiếu chuyển sang **Đã áp dụng**. Nếu đếm nhầm thì bấm **Hủy phiếu**, tồn kho giữ nguyên.

![Phiếu kiểm kho đang nháp: nhập số đếm cho từng mặt hàng](images/12-kiem-kho.png)

## 13. Cài đặt cơ bản

Chỉ giám đốc (hoặc người được cấp quyền) thấy nhóm **Cài đặt** trong menu.

### Nhân viên và phân quyền

**Thêm nhân viên**

1. Vào **Cài đặt > Tài khoản**, bấm **Thêm nhân viên**.
2. Nhập **Họ tên**, **Tài khoản đăng nhập**, **Mật khẩu** (từ 6 ký tự) và chọn **Vai trò**, rồi bấm **Lưu**.
3. Trên mỗi dòng nhân viên có các nút **Sửa**, **Đổi mật khẩu** (người đó bị đăng xuất khỏi mọi thiết bị) và **Khóa** (nhân viên nghỉ việc: không đăng nhập được nữa; bấm **Mở khóa** để cho dùng lại).

![Danh sách tài khoản nhân viên](images/13-tai-khoan-nhan-vien.png)

**Phân quyền**

Quyền quyết định mỗi người thấy mục nào và làm được việc gì. Vai trò có sẵn gồm **Giám đốc**, **Quản lý**, **Thu Ngân**, **Phục vụ**, **Lễ tân**. Giám đốc luôn có đủ mọi quyền.

1. Vào **Cài đặt > Phân quyền**. Có hai tab:
   - **Nhân viên:** đổi vai trò của một người, hoặc bấm **Quyền riêng** để thêm hay bớt quyền cho riêng người đó.
   - **Vai trò:** chọn một vai trò, tích hoặc bỏ tích các quyền, rồi bấm **Lưu quyền của vai trò**. Các quyền nhạy cảm có nhãn đỏ **Nguy hiểm**.
2. Người dùng thiếu quyền vào trang nào đó sẽ thấy "Bạn không có quyền xem trang này".
3. Quyền **Chấm công** quyết định vai trò nào được app chấm giờ vào, giờ về. Thu Ngân, Phục vụ và Lễ tân được tích sẵn; bỏ tích nếu không muốn chấm công vai trò đó.
4. Muốn ẩn một mục khỏi menu của một vai trò (hoặc của riêng một người), bỏ tích quyền của mục đó: **Đặt bàn** và **Lịch đặt bàn** theo quyền **Đặt bàn: xem yêu cầu và lịch đặt bàn** (nhóm **ĐẶT BÀN**); **Xuất kho** theo quyền **Xuất kho: xem**, **Nhà cung cấp** theo quyền **Quản lý nhà cung cấp** (nhóm **HÀNG HÓA (kho)**).

> **Quyền có sẵn của nhân viên:** **Thu Ngân**, **Phục vụ** và **Lễ tân** có cùng một bộ quyền: bán hàng, xem tồn kho, tạo phiếu kiểm kho, giao ca và chấm công. Riêng **giảm giá thủ công**, **đổi giờ bắt đầu** và **thanh toán không in hóa đơn** chỉ Thu Ngân có. Muốn hạn chế vai trò nào, vào **Phân quyền > Vai trò**, bỏ tích các quyền đó trong nhóm **BÁN HÀNG (bàn, thanh toán)** rồi bấm **Lưu quyền của vai trò**.

![Danh sách quyền của một vai trò, nhóm Nhân viên và Hệ thống](images/13-phan-quyen-vai-tro.png)

### Bàn, khung giá, món

- **Loại bàn:** nhóm bàn (ví dụ Bàn lỗ, Bàn Trà - Nước). Bấm **Thêm loại bàn**, đặt tên; **Sửa**, **Xóa** (loại còn bàn đang dùng thì không xóa được).
- **Bàn:** bấm **Thêm bàn**, nhập tên bàn, chọn loại bàn và giá mặc định mỗi phút. Bàn đang chơi giữ giá cũ cho tới khi tắt.
- **Khung giá giờ:** cho mỗi loại bàn, bấm **Thêm khung giờ** để đặt giá khác nhau theo giờ trong ngày và ngày trong tuần (khung qua đêm như 22:00 - 06:00 cũng được). Bàn không nằm trong khung nào tính theo giá mặc định.
- **Thực đơn:** danh sách món, có ô tìm theo tên. Bấm **Thêm món** để thêm; **Sửa** để đổi giá, danh mục, khu vực in, và **Chọn ảnh** / **Xóa ảnh** của món (file JPG, PNG hoặc WebP, tối đa 5 MB); **Xóa** sẽ ẩn món chứ không xóa dữ liệu bán hàng cũ. **Danh mục & đơn vị** quản lý nhóm món và đơn vị tính.
- **Khuyến mãi:** tạo các chương trình giảm giá để chọn ở bước thanh toán (mục 5).
- **Thông tin quán:** tên quán, địa chỉ, hotline, mã số thuế, giờ bắt đầu ngày kinh doanh, VAT, phí dịch vụ và các công tắc như "Cho in phiếu tạm tính", "Cho trả đồ đã gọi", "Cho giảm giá tiền giờ".

Mọi thay đổi ở các mục này hiện ngay trên điện thoại đang kết nối, không cần tải lại.

### Trang Hệ thống: sao lưu và tự khởi động

Vào **Cài đặt > Hệ thống** (có trên máy tính của giám đốc):

- **Phiên bản**, **Thư mục dữ liệu** (nơi chứa dữ liệu quán) và **Địa chỉ IP máy tính** (dùng khi kết nối điện thoại).
- Ô **Tự chạy khi bật máy** (xem mục 1).
- **Bản sao lưu dữ liệu:** mỗi ngày chương trình tự sao lưu dữ liệu thành một tệp `bia-<ngày>.db` trong thư mục dữ liệu, giữ 14 bản mới nhất. Bảng liệt kê tên tệp, dung lượng và giờ sao lưu. Nếu chưa có bản nào, trang ghi "Chưa có bản sao lưu nào - chương trình sao lưu mỗi ngày".
- **Xuất / nhập toàn bộ dữ liệu** (chỉ giám đốc): **Xuất dữ liệu** tải về một tệp `.db` chứa toàn bộ dữ liệu quán. **Nhập dữ liệu từ file** thay toàn bộ dữ liệu hiện tại bằng tệp đó; dữ liệu cũ được giữ một bản trong thư mục `backups`, và mọi người phải đăng nhập lại bằng tài khoản có trong tệp. Tệp có cả tài khoản và lương nên hãy cất ở nơi an toàn.
- **Kiểm tra bản mới** (chỉ giám đốc, trên máy tính Windows): mỗi lần mở trang này, chương trình tự hỏi GitHub xem có bản mới không rồi ghi "Có bản mới: <số phiên bản>" hoặc "Đang dùng bản mới nhất rồi". Bấm nút để kiểm tra lại. Máy tính cần có Internet.
- **Cập nhật phần mềm** (chỉ giám đốc, trên máy tính Windows): nút chỉ bấm được khi có bản mới. Bấm nút rồi chọn **Xác nhận** để tải bản mới về thay bản đang dùng. Chương trình tự khởi động lại và trang tự tải lại, dữ liệu được giữ nguyên. Đừng tắt máy khi đang tải.
- Khung cảnh báo vàng và nút **Cho điện thoại kết nối** nếu Windows đang chặn điện thoại (mục 1).

![Trang Hệ thống sau khi tường lửa đã được mở](images/13-he-thong.png)

### Đổi nơi lưu dữ liệu

Chỉ giám đốc làm được. Dùng khi muốn chuyển dữ liệu quán sang ổ đĩa khác, ví dụ từ ổ C sang ổ D.

1. Vào **Cài đặt > Hệ thống**, tìm khung **Nơi lưu dữ liệu**.
2. Nhập đường dẫn đầy đủ vào ô **Thư mục mới**, ví dụ `D:\BiaManager`. Thư mục phải mới hoặc đang trống; chưa có thì chương trình tự tạo.
3. Bấm **Chuyển dữ liệu**, đọc câu hỏi rồi chọn **Xác nhận**. Đừng tắt máy tính hoặc rút ổ đĩa khi đang chuyển.
4. Khi xong, dòng **Thư mục dữ liệu** ở đầu trang đổi sang thư mục mới. Không cần đăng nhập lại, điện thoại vẫn dùng bình thường.

Lưu ý:

- Chỉ chọn ổ đĩa gắn vào máy tính ở quầy. Không dùng ổ mạng hay thư mục Google Drive, OneDrive vì dễ làm hỏng dữ liệu.
- Bản dữ liệu cũ vẫn nằm trong thư mục cũ, mục `backups`, tên bắt đầu bằng `truoc-khi-chuyen-`.
- Nếu ổ đĩa chứa dữ liệu bị rút ra, chương trình không mở và báo "Không tìm thấy dữ liệu của quán". Cắm lại ổ đĩa rồi mở lại chương trình.

## Câu hỏi thường gặp

**Điện thoại không vào được app?**
1. Kiểm tra điện thoại và máy tính có dùng **cùng một Wi-Fi** của quán không. Không dùng 4G.
2. Kiểm tra tường lửa: trên máy tính vào **Cài đặt > Hệ thống**. Nếu có khung vàng "Windows đang chặn điện thoại kết nối…", bấm **Cho điện thoại kết nối** và chọn **Có**.
3. Nếu trang **Kết nối điện thoại** báo IP đã đổi, quét lại mã QR.
4. Điện thoại chưa cài chứng chỉ thì làm lại mục 3.
5. Chương trình trên máy tính phải đang chạy. Nếu máy tính vừa khởi động lại, đợi một lúc hoặc chạy lại `bia-manager.exe`.

**Mất điện thì sao? Dữ liệu có mất không?**
Dữ liệu lưu trên máy tính nên không mất khi tắt điện. Điện thoại vẫn bán hàng và tự gửi dữ liệu về khi máy tính bật lại (mục 6). Chương trình còn tự sao lưu mỗi ngày.

**Đang mất kết nối mà điện thoại không thấy báo cáo?**
Bình thường: báo cáo và kho cần kết nối máy tính. Màn Bán hàng và Đặt bàn vẫn dùng được.

**Quên mật khẩu của nhân viên?**
Giám đốc vào **Cài đặt > Tài khoản**, bấm **Đổi mật khẩu** ở dòng người đó.

**Đăng nhập báo phải "thử lại sau 1 phút"?**
Đã nhập sai mật khẩu quá nhiều lần liên tiếp (5 lần). Chờ 1 phút rồi thử lại.

**Thanh toán xong không in ra hóa đơn?**
Kiểm tra trên máy tính ở quầy đã tích ô **Máy này in hóa đơn** chưa, máy in có bật và là máy in mặc định của Windows không. Nếu thanh toán xong rồi mới sửa, bấm **In lại**. Hóa đơn làm lúc mất kết nối chỉ tự in khi đồng bộ trong 10 phút (mục 6).

**Nhân viên thấy "Bạn không có quyền xem trang này"?**
Tài khoản đó chưa được cấp quyền. Giám đốc cấp ở **Cài đặt > Phân quyền** (mục 13).

**Thanh toán nhầm hoặc nhập sai hóa đơn?**
Mở hóa đơn trong **Doanh thu** rồi **Hủy hóa đơn** (có lý do) hoặc **Mở lại** để thanh toán lại (mục 7).
