use qrcode::QrCode;
use qrcode::render::svg;

use crate::error::{ApiError, ApiResult};

const QR_MIN_SIZE_PX: u32 = 240;
const SVG_START: &str = "<svg";

pub fn render_qr_svg(text: &str) -> ApiResult<String> {
    let code = QrCode::new(text.as_bytes()).map_err(ApiError::internal)?;
    let document = code
        .render::<svg::Color>()
        .min_dimensions(QR_MIN_SIZE_PX, QR_MIN_SIZE_PX)
        .build();
    let svg_at = document.find(SVG_START).unwrap_or_default();
    Ok(document[svg_at..].to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_qr_svg_has_no_xml_prolog() {
        let svg = render_qr_svg("https://192.168.1.15:8687/").unwrap();
        assert!(svg.starts_with("<svg xmlns="));
        assert!(svg.ends_with("</svg>"));
    }
}
