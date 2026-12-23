use std::io::Cursor;

use bia_core::catalog::{PHOTO_TOO_LARGE, PHOTO_WRONG_TYPE};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, ImageResult, Limits, RgbImage};

use crate::error::{ApiError, ApiResult};

const LONGEST_SIDE: u32 = 480;
const JPEG_QUALITY: u8 = 82;
const MAX_DECODED_BYTES: u64 = 256 * 1024 * 1024;
const OPAQUE: u32 = 255;

pub fn too_large() -> ApiError {
    ApiError::invalid_input(PHOTO_TOO_LARGE)
}

/// Turns an uploaded JPG, PNG or WebP picture into the small JPEG the app shows.
pub fn shrink_to_jpeg(uploaded: &[u8]) -> ApiResult<Vec<u8>> {
    let picture = decode(uploaded).ok_or_else(|| ApiError::invalid_input(PHOTO_WRONG_TYPE))?;
    let small = if picture.width().max(picture.height()) > LONGEST_SIDE {
        picture.resize(LONGEST_SIDE, LONGEST_SIDE, FilterType::Triangle)
    } else {
        picture
    };
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY)
        .encode_image(&lay_on_white(&small))
        .map_err(ApiError::internal)?;
    Ok(jpeg)
}

fn decode(uploaded: &[u8]) -> Option<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(uploaded))
        .with_guessed_format()
        .ok()?;
    let is_accepted = matches!(
        reader.format()?,
        ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP
    );
    if !is_accepted {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_DECODED_BYTES);
    reader.limits(limits);
    decode_upright(reader)
        .inspect_err(|error| tracing::warn!("Cannot read an uploaded product photo: {error}"))
        .ok()
}

// A phone stores a portrait photo lying down plus an orientation tag, which the JPEG written
// here does not carry, so the pixels are turned instead.
fn decode_upright(reader: ImageReader<Cursor<&[u8]>>) -> ImageResult<DynamicImage> {
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    Ok(picture)
}

fn lay_on_white(picture: &DynamicImage) -> RgbImage {
    let pixels = picture.to_rgba8();
    RgbImage::from_fn(pixels.width(), pixels.height(), |x, y| {
        let [red, green, blue, alpha] = pixels.get_pixel(x, y).0;
        let alpha = u32::from(alpha);
        image::Rgb([red, green, blue].map(|channel| {
            let mixed = (u32::from(channel) * alpha + OPAQUE * (OPAQUE - alpha)) / OPAQUE;
            u8::try_from(mixed).unwrap_or(u8::MAX)
        }))
    })
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};

    use super::*;

    fn png_of(width: u32, height: u32, color: [u8; 4]) -> Vec<u8> {
        let mut png = Cursor::new(Vec::new());
        RgbaImage::from_pixel(width, height, Rgba(color))
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        png.into_inner()
    }

    fn shrunk(uploaded: &[u8]) -> RgbImage {
        let jpeg = shrink_to_jpeg(uploaded).unwrap();
        image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg)
            .unwrap()
            .to_rgb8()
    }

    #[test]
    fn only_a_picture_longer_than_the_limit_is_shrunk() {
        let red = [255, 0, 0, 255];
        assert_eq!(
            [(600, 1_200), (480, 100), (10, 20)]
                .map(|(width, height)| shrunk(&png_of(width, height, red)).dimensions()),
            [(240, 480), (480, 100), (10, 20)]
        );
    }

    #[test]
    fn the_clear_parts_of_a_picture_turn_white() {
        let corner = shrunk(&png_of(16, 16, [0, 0, 0, 0])).get_pixel(0, 0).0;
        assert!(corner.iter().all(|channel| *channel > 250), "{corner:?}");
    }

    #[test]
    fn a_broken_picture_is_refused_with_the_accepted_types() {
        let mut broken = png_of(16, 16, [0, 0, 0, 255]);
        broken.truncate(40);
        assert_eq!(
            shrink_to_jpeg(&broken).map_err(|error| error.message),
            Err(String::from(PHOTO_WRONG_TYPE))
        );
    }
}
