use std::time::Duration;

use js_sys::{Array, Uint8Array};
use leptos::prelude::set_timeout;
use leptos::wasm_bindgen::JsCast;
use web_sys::{Blob, BlobPropertyBag, HtmlAnchorElement, Url};

const REVOKE_DELAY_SECS: u64 = 30;

pub struct DownloadFile<'a> {
    pub name: &'a str,
    pub mime: &'a str,
    pub bytes: &'a [u8],
}

/// The caller releases the address with `Url::revoke_object_url` once nothing shows it.
pub fn create_object_url(bytes: &[u8], mime: &str) -> Result<String, String> {
    let parts = Array::new();
    parts.push(&Uint8Array::from(bytes));
    let options = BlobPropertyBag::new();
    options.set_type(mime);
    let blob = Blob::new_with_u8_array_sequence_and_options(&parts, &options)
        .map_err(|_| String::from("Không tạo được file để tải"))?;
    Url::create_object_url_with_blob(&blob).map_err(|_| String::from("Không tạo được liên kết tải"))
}

pub fn save_file(file: &DownloadFile) -> Result<(), String> {
    let url = create_object_url(file.bytes, file.mime)?;
    click_download_link(&url, file.name)?;
    set_timeout(
        move || {
            if Url::revoke_object_url(&url).is_err() {
                leptos::logging::warn!("Cannot release the download link {url}");
            }
        },
        Duration::from_secs(REVOKE_DELAY_SECS),
    );
    Ok(())
}

fn click_download_link(url: &str, name: &str) -> Result<(), String> {
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(|| String::from("Không mở được trang để tải file"))?;
    let link = document
        .create_element("a")
        .map_err(|_| String::from("Không tạo được liên kết tải"))?
        .dyn_into::<HtmlAnchorElement>()
        .map_err(|_| String::from("Không tạo được liên kết tải"))?;
    link.set_href(url);
    link.set_download(name);
    link.click();
    Ok(())
}
