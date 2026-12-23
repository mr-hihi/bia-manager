use std::env;
use std::io;

const ICON_PATH: &str = "assets/icon.ico";
const PRODUCT_NAME: &str = "Quan ly Bi-a";

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON_PATH}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return Ok(());
    }
    let version = env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon(ICON_PATH)
        .set("FileDescription", PRODUCT_NAME)
        .set("ProductName", PRODUCT_NAME)
        .set("ProductVersion", &version);
    resource.compile()
}
