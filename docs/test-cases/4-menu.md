# 4. Menu — test cases

Shared data: director "Chủ quán"; manager "Dũng" (role Quản lý, holds `THUCDON.SANPHAM.SUA`); cashier "An" (role Thu Ngân, does not hold it); product "Nước tăng lực" (40.000đ, group Nước Ngọt), which starts without a photo.

A product of `GET /api/catalog` holds `photo`: `null` without a photo, otherwise a text that changes with every new photo. The photo itself is sent and served as the raw picture file:

| Request | Permission | Answer |
|---|---|---|
| `PUT /api/admin/products/{id}/photo` | `THUCDON.SANPHAM.SUA` | 200 with the product |
| `DELETE /api/admin/products/{id}/photo` | `THUCDON.SANPHAM.SUA` | 204 |
| `GET /api/products/{id}/photo` | any signed-in staff | 200 with a JPEG picture |

## Photo upload

### TC-MNU-01: Add a photo to a product
- **App:** Counter PC, page "Thực đơn"
- **Precondition:** Nước tăng lực has no photo
- **Steps:**
  1. As the manager, open "Sửa món" of Nước tăng lực, press "Chọn ảnh" and pick a PNG picture
- **Expected:**
  - API: `PUT /api/admin/products/{id}/photo` answers 200; the `photo` of the product is no longer `null`
  - API: `GET /api/products/{id}/photo` answers 200 with an `image/jpeg` picture
  - "Nhật ký" holds 1 more `DATA_EDIT` ("Đổi ảnh món Nước tăng lực")

### TC-MNU-02: JPG and WebP pictures
- **App:** Counter PC, page "Thực đơn"
- **Precondition:** none
- **Steps:**
  1. As the manager, send a JPG picture for Nước tăng lực, then a WebP picture
- **Expected:**
  - API: both answer 200, and the photo is served as `image/jpeg` after each one

### TC-MNU-03: A large picture is shrunk
- **App:** Counter PC, page "Thực đơn"
- **Precondition:** none
- **Steps:**
  1. As the manager, send a PNG picture of 1600 × 1200 for Nước tăng lực
- **Expected:**
  - The photo served is 480 × 360: the longer side is at most 480, the proportions are kept

### TC-MNU-04: Files that are refused
- **App:** Counter PC, page "Thực đơn"
- **Precondition:** Nước tăng lực has a photo
- **Steps:**
  1. As the manager, send a text file named as a PNG, a GIF picture and an empty file
- **Expected:**
  - API: all three answer 400 `invalid_input` with "Ảnh món phải là file JPG, PNG hoặc WebP"
  - The photo of Nước tăng lực is unchanged

### TC-MNU-05: The size limit
- **App:** Counter PC, page "Thực đơn"
- **Precondition:** Nước tăng lực has no photo
- **Steps:**
  1. As the manager, send a PNG file of 5 MB + 1 byte, then one of exactly 5 MB (5.242.880 bytes)
- **Expected:**
  - API: the first answers 400 `invalid_input` with "Ảnh món tối đa 5 MB" and Nước tăng lực still has no photo
  - API: the second answers 200

### TC-MNU-06: Who may change a photo
- **App:** Counter PC, then a phone
- **Precondition:** Nước tăng lực has a photo
- **Steps:**
  1. As An, send a new photo, remove the photo and open the photo
  2. Open the photo without signing in
- **Expected:**
  - API: sending and removing answer 403 `forbidden`; opening answers 200
  - API: without signing in, opening answers 401

### TC-MNU-07: A product that does not exist
- **App:** Counter PC, page "Thực đơn"
- **Precondition:** none
- **Steps:**
  1. As the manager, send, remove and open the photo of an unknown product id
- **Expected:**
  - API: all three answer 404 `not_found`

### TC-MNU-08: Editing the product keeps its photo
- **App:** Counter PC, page "Thực đơn"
- **Precondition:** Nước tăng lực has a photo
- **Steps:**
  1. As the manager, change the price of Nước tăng lực to 45.000đ and save
- **Expected:**
  - The price is 45.000đ and the `photo` of Nước tăng lực is unchanged

### TC-MNU-09: The daily backup holds the photos
- **App:** Counter PC
- **Precondition:** Nước tăng lực has a photo
- **Steps:**
  1. Let the daily backup run
- **Expected:**
  - The backup file contains the photo of Nước tăng lực

## Photo replacement

### TC-MNU-10: A new photo replaces the old one
- **App:** Counter PC, page "Thực đơn"
- **Precondition:** Nước tăng lực has a red photo
- **Steps:**
  1. As the manager, send a blue photo for Nước tăng lực
- **Expected:**
  - The `photo` of Nước tăng lực in `GET /api/catalog` is different from before
  - API: `GET /api/products/{id}/photo` serves a different picture

## Photo removal

### TC-MNU-11: Remove a photo
- **App:** Counter PC, page "Thực đơn"
- **Precondition:** Nước tăng lực has a photo
- **Steps:**
  1. As the manager, press "Xóa ảnh" in "Sửa món" of Nước tăng lực
- **Expected:**
  - API: `DELETE /api/admin/products/{id}/photo` answers 204; the `photo` of Nước tăng lực is `null`
  - API: `GET /api/products/{id}/photo` answers 404
  - "Nhật ký" holds 1 more `DATA_EDIT` ("Xóa ảnh món Nước tăng lực")

### TC-MNU-12: Removing when there is no photo
- **App:** Counter PC, page "Thực đơn"
- **Precondition:** Nước tăng lực has no photo
- **Steps:**
  1. As the manager, remove the photo of Nước tăng lực
- **Expected:**
  - API: answers 204; "Nhật ký" and the `version` of `GET /api/catalog` do not change

## Order panel photo

### TC-MNU-13: Photos in the order panel
- **App:** Counter PC, then a phone, page "Bán hàng"
- **Precondition:** Nước tăng lực has a photo, Bánh quy has none
- **Steps:**
  1. Open the order panel of a playing table
- **Expected:**
  - Nước tăng lực shows its photo above its name; Bánh quy shows the generic cup icon in the same place and size
  - A photo changed on the counter PC shows on the phone without signing in again
- **Run:** manual — layout of the page

### TC-MNU-14: Photos while the counter PC is off
- **App:** Phone, page "Bán hàng"
- **Precondition:** The phone has shown the photo of Nước tăng lực before; another product got its photo after that; the counter PC is off
- **Steps:**
  1. Open the order panel of a playing table
- **Expected:**
  - Nước tăng lực still shows its photo; the other product shows the generic icon; both can be ordered
- **Run:** manual — needs a phone and a stopped server

## Menu page photo

### TC-MNU-15: Photos on the menu page
- **App:** Counter PC, page "Thực đơn"
- **Precondition:** Nước tăng lực has a photo, Bánh quy has none
- **Steps:**
  1. Open "Thực đơn", then "Sửa món" of Nước tăng lực and of Bánh quy
- **Expected:**
  - The list shows a small photo beside Nước tăng lực and the generic icon beside Bánh quy
  - "Sửa món" of Nước tăng lực shows its photo, "Chọn ảnh" and "Xóa ảnh"; that of Bánh quy shows only "Chọn ảnh"
- **Run:** manual — layout of the page
