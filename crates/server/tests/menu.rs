//! Scripted tests of `docs/test-cases/4-menu.md`: one module per feature, one test per test case,
//! joined by the test case ID.

mod common;

use axum::http::header::CONTENT_TYPE;
use axum::http::{Method, StatusCode};
use bia_core::ids::Id;
use bia_core::sync::{fill_path_id, paths};
use common::club::{CASHIER_ROLE, Club, Download, MANAGER_ROLE, Member, day_before_today, text};
use serde_json::Value;

const ADMIN_PHOTO: &str = "/api/admin/products/{id}/photo";
const PHOTO: &str = "/api/products/{id}/photo";
const RED_PNG: &[u8] = include_bytes!("photos/red.png");
const BLUE_PNG: &[u8] = include_bytes!("photos/blue.png");
const RED_JPG: &[u8] = include_bytes!("photos/red.jpg");
const RED_WEBP: &[u8] = include_bytes!("photos/red.webp");
const PNG_MIME: &str = "image/png";
const JPEG_MIME: &str = "image/jpeg";
const MAX_PHOTO_BYTES: usize = 5 * 1024 * 1024;
const WRONG_TYPE: &str = "Ảnh món phải là file JPG, PNG hoặc WebP";
const TOO_LARGE: &str = "Ảnh món tối đa 5 MB";

struct Menu {
    club: Club,
    manager: Member,
    an: Member,
    drink: Id,
}

impl Menu {
    async fn open() -> Menu {
        let club = Club::open().await;
        let manager = club.hire_and_sign_in("dung", "Dũng", MANAGER_ROLE).await;
        let an = club.hire_and_sign_in("an", "An", CASHIER_ROLE).await;
        let drink = club
            .state
            .catalog
            .read()
            .await
            .products
            .iter()
            .find(|product| product.name == "Nước tăng lực")
            .map(|product| product.id.clone())
            .unwrap();
        Menu {
            club,
            manager,
            an,
            drink,
        }
    }

    async fn open_with_a_photo() -> Menu {
        let menu = Menu::open().await;
        let (status, body) = menu.send_photo(PNG_MIME, RED_PNG.to_vec()).await;
        assert_eq!(status, StatusCode::OK, "the photo answered {body}");
        menu
    }

    async fn send_photo(&self, mime: &str, bytes: Vec<u8>) -> (StatusCode, Value) {
        let path = fill_path_id(ADMIN_PHOTO, &self.drink);
        self.club
            .upload(&path, &self.manager.token, mime, bytes)
            .await
    }

    async fn remove_photo(&self) -> StatusCode {
        let path = fill_path_id(ADMIN_PHOTO, &self.drink);
        self.club
            .send(Method::DELETE, &path, &self.manager.token, None)
            .await
            .0
    }

    async fn photo(&self) -> Download {
        let path = fill_path_id(PHOTO, &self.drink);
        self.club.download(&path, &self.an.token).await
    }

    async fn catalog(&self) -> Value {
        self.club.get(paths::CATALOG).await
    }

    async fn drink(&self) -> Value {
        self.catalog().await["products"]
            .as_array()
            .unwrap()
            .iter()
            .find(|product| product["id"] == self.drink.as_str())
            .cloned()
            .unwrap()
    }

    /// The `photo` text of the drink; panics when the catalog says it has none.
    async fn photo_key(&self) -> String {
        text(&self.drink().await["photo"])
    }

    async fn count_edits(&self) -> i64 {
        self.club.count_audits("DATA_EDIT").await
    }
}

fn mime_of(photo: &Download) -> &str {
    photo.headers[CONTENT_TYPE].to_str().unwrap()
}

fn error_of(reply: &(StatusCode, Value)) -> (StatusCode, &str, &str) {
    (
        reply.0,
        reply.1["code"].as_str().unwrap_or_default(),
        reply.1["message"].as_str().unwrap_or_default(),
    )
}

/// Width and height read from the start-of-frame segment of a JPEG file.
fn size_of_jpeg(bytes: &[u8]) -> (u16, u16) {
    let read_u16 = |at: usize| u16::from_be_bytes([bytes[at], bytes[at + 1]]);
    let mut at = 2;
    loop {
        let marker = bytes[at + 1];
        let is_start_of_frame =
            (0xC0..=0xCF).contains(&marker) && ![0xC4, 0xC8, 0xCC].contains(&marker);
        if is_start_of_frame {
            return (read_u16(at + 7), read_u16(at + 5));
        }
        at += 2 + usize::from(read_u16(at + 2));
    }
}

mod png_file {
    const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    const CHUNK_FRAME_BYTES: usize = 12;
    const STORED_BLOCK_BYTES: usize = 65_535;

    /// A gray picture whose pixels are stored without compression.
    pub fn draw(width: u32, height: u32) -> Vec<u8> {
        with_padding(width, height, None)
    }

    pub fn draw_of_size(total_bytes: usize) -> Vec<u8> {
        let plain_bytes = draw(8, 8).len();
        with_padding(8, 8, Some(total_bytes - plain_bytes - CHUNK_FRAME_BYTES))
    }

    fn with_padding(width: u32, height: u32, padding: Option<usize>) -> Vec<u8> {
        let mut header = Vec::new();
        header.extend(width.to_be_bytes());
        header.extend(height.to_be_bytes());
        header.extend([8, 0, 0, 0, 0]);
        let row: Vec<u8> = std::iter::once(0)
            .chain(std::iter::repeat_n(0x80, width as usize))
            .collect();
        let mut file = SIGNATURE.to_vec();
        push_chunk(&mut file, b"IHDR", &header);
        if let Some(padding) = padding {
            push_chunk(&mut file, b"paDd", &vec![0; padding]);
        }
        push_chunk(
            &mut file,
            b"IDAT",
            &store_zlib(&row.repeat(height as usize)),
        );
        push_chunk(&mut file, b"IEND", &[]);
        file
    }

    fn push_chunk(file: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        file.extend((data.len() as u32).to_be_bytes());
        let checked_from = file.len();
        file.extend(kind);
        file.extend(data);
        let checksum = crc32(&file[checked_from..]);
        file.extend(checksum.to_be_bytes());
    }

    fn store_zlib(data: &[u8]) -> Vec<u8> {
        let mut stream = vec![0x78, 0x01];
        let mut blocks = data.chunks(STORED_BLOCK_BYTES).peekable();
        while let Some(block) = blocks.next() {
            let length = block.len() as u16;
            stream.push(u8::from(blocks.peek().is_none()));
            stream.extend(length.to_le_bytes());
            stream.extend((!length).to_le_bytes());
            stream.extend(block);
        }
        stream.extend(adler32(data).to_be_bytes());
        stream
    }

    fn crc32(data: &[u8]) -> u32 {
        !data.iter().fold(u32::MAX, |crc, byte| {
            (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
                (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg())
            })
        })
    }

    fn adler32(data: &[u8]) -> u32 {
        let (low, high) = data.iter().fold((1_u32, 0_u32), |(low, high), byte| {
            let low = (low + u32::from(*byte)) % 65_521;
            (low, (high + low) % 65_521)
        });
        (high << 16) | low
    }
}

mod photo_upload {
    use super::*;

    #[tokio::test]
    async fn tc_mnu_01_add_a_photo_to_a_product() {
        let menu = Menu::open().await;
        let edits_before = menu.count_edits().await;
        assert_eq!(menu.drink().await["photo"], Value::Null);
        let (status, body) = menu.send_photo(PNG_MIME, RED_PNG.to_vec()).await;
        let photo = menu.photo().await;
        assert_eq!(status, StatusCode::OK, "the photo answered {body}");
        assert!(!menu.photo_key().await.is_empty());
        assert_eq!((photo.status, mime_of(&photo)), (StatusCode::OK, JPEG_MIME));
        assert_eq!(menu.count_edits().await, edits_before + 1);
    }

    #[tokio::test]
    async fn tc_mnu_02_jpg_and_webp_pictures() {
        let menu = Menu::open().await;
        for (mime, bytes) in [(JPEG_MIME, RED_JPG), ("image/webp", RED_WEBP)] {
            let (status, body) = menu.send_photo(mime, bytes.to_vec()).await;
            let photo = menu.photo().await;
            assert_eq!(status, StatusCode::OK, "{mime} answered {body}");
            assert_eq!((photo.status, mime_of(&photo)), (StatusCode::OK, JPEG_MIME));
        }
    }

    #[tokio::test]
    async fn tc_mnu_03_a_large_picture_is_shrunk() {
        let menu = Menu::open().await;
        let (status, body) = menu
            .send_photo(PNG_MIME, png_file::draw(1_600, 1_200))
            .await;
        assert_eq!(status, StatusCode::OK, "the photo answered {body}");
        assert_eq!(size_of_jpeg(&menu.photo().await.bytes), (480, 360));
    }

    #[tokio::test]
    async fn tc_mnu_04_files_that_are_refused() {
        let menu = Menu::open_with_a_photo().await;
        let key_before = menu.photo_key().await;
        let refused = [
            (PNG_MIME, b"not a picture".to_vec()),
            ("image/gif", b"GIF89a\x01\x00\x01\x00\x00\x00\x00;".to_vec()),
            (PNG_MIME, Vec::new()),
        ];
        for (mime, bytes) in refused {
            let reply = menu.send_photo(mime, bytes).await;
            assert_eq!(
                error_of(&reply),
                (StatusCode::BAD_REQUEST, "invalid_input", WRONG_TYPE)
            );
        }
        assert_eq!(menu.photo_key().await, key_before);
    }

    #[tokio::test]
    async fn tc_mnu_05_the_size_limit() {
        let menu = Menu::open().await;
        let over = menu
            .send_photo(PNG_MIME, png_file::draw_of_size(MAX_PHOTO_BYTES + 1))
            .await;
        assert_eq!(
            error_of(&over),
            (StatusCode::BAD_REQUEST, "invalid_input", TOO_LARGE)
        );
        assert_eq!(menu.drink().await["photo"], Value::Null);
        let largest = png_file::draw_of_size(MAX_PHOTO_BYTES);
        assert_eq!(largest.len(), MAX_PHOTO_BYTES);
        let (status, body) = menu.send_photo(PNG_MIME, largest).await;
        assert_eq!(status, StatusCode::OK, "the largest photo answered {body}");
    }

    #[tokio::test]
    async fn tc_mnu_06_who_may_change_a_photo() {
        let menu = Menu::open_with_a_photo().await;
        let admin_path = fill_path_id(ADMIN_PHOTO, &menu.drink);
        let sent = menu
            .club
            .upload(&admin_path, &menu.an.token, PNG_MIME, BLUE_PNG.to_vec())
            .await;
        let removed = menu
            .club
            .send(Method::DELETE, &admin_path, &menu.an.token, None)
            .await;
        let signed_out = menu
            .club
            .download(&fill_path_id(PHOTO, &menu.drink), "")
            .await;
        for reply in [&sent, &removed] {
            assert_eq!(
                (reply.0, &reply.1["code"]),
                (StatusCode::FORBIDDEN, &Value::from("forbidden"))
            );
        }
        assert_eq!(menu.photo().await.status, StatusCode::OK);
        assert_eq!(signed_out.status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn tc_mnu_07_a_product_that_does_not_exist() {
        let menu = Menu {
            drink: Id::from("prod-404"),
            ..Menu::open().await
        };
        let sent = menu.send_photo(PNG_MIME, RED_PNG.to_vec()).await;
        let removed = menu
            .club
            .send(
                Method::DELETE,
                &fill_path_id(ADMIN_PHOTO, &menu.drink),
                &menu.manager.token,
                None,
            )
            .await;
        let opened = menu
            .club
            .send(
                Method::GET,
                &fill_path_id(PHOTO, &menu.drink),
                &menu.an.token,
                None,
            )
            .await;
        for reply in [sent, removed, opened] {
            assert_eq!(
                (reply.0, &reply.1["code"]),
                (StatusCode::NOT_FOUND, &Value::from("not_found"))
            );
        }
    }

    #[tokio::test]
    async fn tc_mnu_08_editing_the_product_keeps_its_photo() {
        let menu = Menu::open_with_a_photo().await;
        let key_before = menu.photo_key().await;
        let mut form = menu.drink().await;
        form["price"] = Value::from(45_000);
        let (status, body) = menu
            .club
            .send(
                Method::PUT,
                &fill_path_id(paths::ADMIN_PRODUCT, &menu.drink),
                &menu.manager.token,
                Some(form),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "the edit answered {body}");
        assert_eq!(menu.drink().await["price"], 45_000);
        assert_eq!(menu.photo_key().await, key_before);
    }

    #[tokio::test]
    async fn tc_mnu_09_the_daily_backup_holds_the_photos() {
        let menu = Menu::open_with_a_photo().await;
        let photo = menu.photo().await.bytes;
        let folder = tempfile::tempdir().unwrap();
        let backup = bia_server::backup::backup_if_due(
            &menu.club.state.db,
            folder.path(),
            day_before_today(0),
        )
        .await
        .unwrap()
        .unwrap();
        let sample = &photo[..photo.len().min(64)];
        let stored = std::fs::read(backup).unwrap();
        assert!(
            stored.windows(sample.len()).any(|bytes| bytes == sample),
            "the backup file does not hold the photo"
        );
    }
}

mod photo_replacement {
    use super::*;

    #[tokio::test]
    async fn tc_mnu_10_a_new_photo_replaces_the_old_one() {
        let menu = Menu::open_with_a_photo().await;
        let (old_key, old_photo) = (menu.photo_key().await, menu.photo().await.bytes);
        let (status, body) = menu.send_photo(PNG_MIME, BLUE_PNG.to_vec()).await;
        assert_eq!(status, StatusCode::OK, "the new photo answered {body}");
        assert_ne!(menu.photo_key().await, old_key);
        assert_ne!(menu.photo().await.bytes, old_photo);
    }
}

mod photo_removal {
    use super::*;

    #[tokio::test]
    async fn tc_mnu_11_remove_a_photo() {
        let menu = Menu::open_with_a_photo().await;
        let edits_before = menu.count_edits().await;
        assert_eq!(menu.remove_photo().await, StatusCode::NO_CONTENT);
        assert_eq!(menu.drink().await["photo"], Value::Null);
        assert_eq!(menu.photo().await.status, StatusCode::NOT_FOUND);
        assert_eq!(menu.count_edits().await, edits_before + 1);
    }

    #[tokio::test]
    async fn tc_mnu_12_removing_when_there_is_no_photo() {
        let menu = Menu::open().await;
        let before = (
            menu.count_edits().await,
            menu.catalog().await["version"].clone(),
        );
        assert_eq!(menu.remove_photo().await, StatusCode::NO_CONTENT);
        let after = (
            menu.count_edits().await,
            menu.catalog().await["version"].clone(),
        );
        assert_eq!(after, before);
    }
}

mod order_panel_photo {
    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_mnu_13_photos_in_the_order_panel() {}

    #[test]
    #[ignore = "manual: needs a phone and a stopped server"]
    fn tc_mnu_14_photos_while_the_counter_pc_is_off() {}
}

mod menu_page_photo {
    #[test]
    #[ignore = "manual: layout of the page"]
    fn tc_mnu_15_photos_on_the_menu_page() {}
}
