// Copyright (c) 2026 BytePCM contributors
// SPDX-License-Identifier: AGPL-3.0-only

//! Safe decoding and JPEG thumbnail transcoding for embedded cover images.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{
    guess_format, DynamicImage, ExtendedColorType, ImageFormat, ImageReader, Limits, RgbImage,
};
use lofty::file::TaggedFile;
use lofty::picture::PictureType;

use crate::tags_in_priority_order;

/// Maximum raw embedded image size accepted before decoding (8 MiB).
pub(crate) const MAX_COVER_INPUT_BYTES: usize = 8 * 1024 * 1024;

/// Maximum input image width or height accepted (pixels).
pub(crate) const MAX_COVER_DIMENSION: u32 = 8192;

/// Maximum input pixel count accepted (16 megapixels).
pub(crate) const MAX_COVER_PIXELS: u64 = 16 * 1024 * 1024;

/// Maximum memory allocation allowed inside image decoders (64 MiB).
pub(crate) const MAX_COVER_ALLOC_BYTES: u64 = 64 * 1024 * 1024;

/// Maximum width or height of the output JPEG cover thumbnail.
pub(crate) const MAX_COVER_OUTPUT_DIMENSION: u32 = 640;

/// Maximum encoded JPEG size kept in memory (1 MiB).
pub(crate) const MAX_COVER_OUTPUT_BYTES: usize = 1024 * 1024;

const JPEG_QUALITY: u8 = 82;

/// Extracts and transcodes an embedded front cover image (falling back to `Other`
/// when no `CoverFront` entry exists) into a safe JPEG `<= 640px`.
pub(crate) fn extract_cover(tagged: &TaggedFile) -> Option<Vec<u8>> {
    let tags = tags_in_priority_order(tagged);
    let mut saw_front = false;

    for tag in &tags {
        for pic in tag.pictures() {
            if pic.pic_type() == PictureType::CoverFront {
                saw_front = true;
                if let Some(jpeg) = transcode_cover(pic.data()) {
                    return Some(jpeg);
                }
            }
        }
    }

    if saw_front {
        return None;
    }

    for tag in &tags {
        for pic in tag.pictures() {
            if pic.pic_type() == PictureType::Other {
                if let Some(jpeg) = transcode_cover(pic.data()) {
                    return Some(jpeg);
                }
            }
        }
    }

    None
}

/// Validates raw image bytes by magic header, enforces dimension/allocation limits,
/// resizes to fit within `640x640`, flattens alpha onto white, and encodes a clean JPEG.
pub(crate) fn transcode_cover(data: &[u8]) -> Option<Vec<u8>> {
    if data.is_empty() || data.len() > MAX_COVER_INPUT_BYTES {
        return None;
    }

    let format = guess_format(data).ok()?;
    if !allowed_format(format) {
        return None;
    }

    let limits = decode_limits();

    // Check header dimensions before allocating full pixel buffers.
    let mut header_reader = ImageReader::with_format(Cursor::new(data), format);
    header_reader.limits(limits.clone());
    let (width, height) = header_reader.into_dimensions().ok()?;
    if !dimensions_allowed(width, height) {
        return None;
    }

    let mut reader = ImageReader::with_format(Cursor::new(data), format);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    if !dimensions_allowed(decoded.width(), decoded.height()) {
        return None;
    }

    let resized = if decoded.width() > MAX_COVER_OUTPUT_DIMENSION
        || decoded.height() > MAX_COVER_OUTPUT_DIMENSION
    {
        decoded.resize(
            MAX_COVER_OUTPUT_DIMENSION,
            MAX_COVER_OUTPUT_DIMENSION,
            FilterType::Lanczos3,
        )
    } else {
        decoded
    };

    let rgb = flatten_to_rgb(resized);
    if rgb.width() == 0
        || rgb.height() == 0
        || rgb.width() > MAX_COVER_OUTPUT_DIMENSION
        || rgb.height() > MAX_COVER_OUTPUT_DIMENSION
    {
        return None;
    }

    let mut out = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY);
    encoder
        .encode(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            ExtendedColorType::Rgb8,
        )
        .ok()?;

    if out.is_empty() || out.len() > MAX_COVER_OUTPUT_BYTES || !out.starts_with(&[0xFF, 0xD8, 0xFF])
    {
        return None;
    }

    Some(out)
}

fn allowed_format(format: ImageFormat) -> bool {
    matches!(
        format,
        ImageFormat::Png
            | ImageFormat::Jpeg
            | ImageFormat::Gif
            | ImageFormat::WebP
            | ImageFormat::Bmp
    )
}

fn decode_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_COVER_DIMENSION);
    limits.max_image_height = Some(MAX_COVER_DIMENSION);
    limits.max_alloc = Some(MAX_COVER_ALLOC_BYTES);
    limits
}

fn dimensions_allowed(width: u32, height: u32) -> bool {
    width > 0
        && height > 0
        && width <= MAX_COVER_DIMENSION
        && height <= MAX_COVER_DIMENSION
        && u64::from(width) * u64::from(height) <= MAX_COVER_PIXELS
}

fn flatten_to_rgb(img: DynamicImage) -> RgbImage {
    match img {
        DynamicImage::ImageRgb8(rgb) => rgb,
        DynamicImage::ImageLuma8(_)
        | DynamicImage::ImageRgb16(_)
        | DynamicImage::ImageRgb32F(_) => img.to_rgb8(),
        other => {
            let rgba = other.to_rgba8();
            let (width, height) = rgba.dimensions();
            let mut rgb = RgbImage::new(width, height);
            for (src, dst) in rgba.pixels().zip(rgb.pixels_mut()) {
                let a = u16::from(src[3]);
                let inv = 255 - a;
                let r = ((u16::from(src[0]) * a + 255 * inv + 127) / 255) as u8;
                let g = ((u16::from(src[1]) * a + 255 * inv + 127) / 255) as u8;
                let b = ((u16::from(src[2]) * a + 255 * inv + 127) / 255) as u8;
                *dst = image::Rgb([r, g, b]);
            }
            rgb
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::png::PngEncoder;
    use image::{ImageEncoder, RgbaImage};

    fn encode_png_rgb(width: u32, height: u32, fill: [u8; 3]) -> Vec<u8> {
        let img = RgbImage::from_pixel(width, height, image::Rgb(fill));
        let mut out = Vec::new();
        PngEncoder::new(&mut out)
            .write_image(img.as_raw(), width, height, ExtendedColorType::Rgb8)
            .expect("encode synthetic rgb png");
        out
    }

    fn encode_png_rgba(width: u32, height: u32, fill: [u8; 4]) -> Vec<u8> {
        let img = RgbaImage::from_pixel(width, height, image::Rgba(fill));
        let mut out = Vec::new();
        PngEncoder::new(&mut out)
            .write_image(img.as_raw(), width, height, ExtendedColorType::Rgba8)
            .expect("encode synthetic rgba png");
        out
    }

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc: u32 = 0xFFFF_FFFF;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }

    fn synthetic_png_header(width: u32, height: u32) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        let mut ihdr = Vec::with_capacity(17);
        ihdr.extend_from_slice(b"IHDR");
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
        let crc = crc32(&ihdr);
        buf.extend_from_slice(&13u32.to_be_bytes());
        buf.extend_from_slice(&ihdr);
        buf.extend_from_slice(&crc.to_be_bytes());
        buf
    }

    #[test]
    fn transcode_cover_resizes_large_image_to_640_bound() {
        let png = encode_png_rgb(1000, 500, [40, 120, 200]);
        let jpeg = transcode_cover(&png).expect("valid large png should transcode");
        assert!(jpeg.starts_with(&[0xFF, 0xD8, 0xFF]));

        let decoded = image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg)
            .expect("output must be valid jpeg");
        assert_eq!(decoded.width(), 640);
        assert_eq!(decoded.height(), 320);
    }

    #[test]
    fn transcode_cover_flattens_transparent_png_to_white() {
        let png = encode_png_rgba(16, 16, [0, 0, 0, 0]);
        let jpeg = transcode_cover(&png).expect("valid rgba png should transcode");
        let decoded = image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg)
            .expect("output must be valid jpeg")
            .to_rgb8();
        let pixel = decoded.get_pixel(8, 8);
        assert!(pixel[0] >= 250 && pixel[1] >= 250 && pixel[2] >= 250);
    }

    #[test]
    fn transcode_cover_rejects_malformed_url_and_empty_inputs() {
        assert_eq!(transcode_cover(&[]), None);
        assert_eq!(transcode_cover(b"https://example.invalid/cover.jpg"), None);
        assert_eq!(transcode_cover(b"data:image/png;base64,iVBORw0KGgo="), None);
        assert_eq!(transcode_cover(b"not an image at all"), None);
    }

    #[test]
    fn transcode_cover_rejects_oversized_dimensions_and_pixel_bombs() {
        assert_eq!(transcode_cover(&synthetic_png_header(10_000, 100)), None);
        assert_eq!(transcode_cover(&synthetic_png_header(5_000, 5_000)), None);
    }

    #[test]
    fn transcode_cover_rejects_oversized_input_buffer() {
        let oversized = vec![0u8; MAX_COVER_INPUT_BYTES + 1];
        assert_eq!(transcode_cover(&oversized), None);
    }
}
