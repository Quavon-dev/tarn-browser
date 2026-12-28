// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::io::Cursor;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use image::{ImageFormat, ImageReader, Limits, imageops::FilterType};

use crate::view_policy::SNAPSHOT_MAX_PIXELS;

const PNG: &str = "data:image/png;base64,";

/// A snapshot's PNG data URI scaled down to fit `bound` in pixels, or `None` when it is not a PNG.
pub fn fit(png: &str, (width, height): (u32, u32)) -> Option<String> {
    Some(crate::favicon::data_uri(&shrunk(STANDARD.decode(png.strip_prefix(PNG)?).ok()?, (width, height))?))
}

/// As `fit`, from and to a PNG's bytes.
pub fn shrunk(png: Vec<u8>, (width, height): (u32, u32)) -> Option<Vec<u8>> {
    let reader = || {
        let mut reader = ImageReader::with_format(Cursor::new(&png), ImageFormat::Png);
        let mut limits = Limits::default();
        limits.max_alloc = Some((SNAPSHOT_MAX_PIXELS * 4.) as u64);
        reader.limits(limits);
        reader
    };
    let (w, h) = reader().into_dimensions().ok()?;
    if w <= width && h <= height {
        return Some(png);
    }
    let small = reader().decode().ok()?.resize(width.max(1), height.max(1), FilterType::Triangle);
    let mut out = Vec::new();
    small.write_to(&mut Cursor::new(&mut out), ImageFormat::Png).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use image::RgbaImage;

    use super::*;

    fn png(width: u32, height: u32) -> String {
        let mut out = Vec::new();
        RgbaImage::new(width, height).write_to(&mut Cursor::new(&mut out), ImageFormat::Png).unwrap();
        crate::favicon::data_uri(&out)
    }

    fn size(png: &str) -> (u32, u32) {
        let bytes = STANDARD.decode(png.strip_prefix(PNG).unwrap()).unwrap();
        ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png).into_dimensions().unwrap()
    }

    #[test]
    fn a_large_still_shrinks_into_its_bound_and_keeps_its_shape() {
        let big = png(300, 600);
        assert_eq!(size(&fit(&big, (100, 100)).unwrap()), (50, 100));
        assert_eq!(size(&fit(&big, (200, 1000)).unwrap()), (200, 400));
        assert_eq!(fit(&big, (300, 600)).as_deref(), Some(big.as_str()), "one within its bound is kept as it is");
    }

    #[test]
    fn anything_but_a_png_is_refused() {
        assert_eq!(fit("data:image/png;base64,AAAA", (10, 10)), None);
        assert_eq!(fit("data:text/html,<b>", (10, 10)), None);
        assert_eq!(fit(&png(4, 4).replacen("image/png", "image/gif", 1), (10, 10)), None);
    }
}
