//! Turning a colour raster into a foreground mask.
//!
//! The first tracer works on a single foreground colour, so it needs one answer
//! per pixel: is this part of the drawing. Thresholding luminance is the
//! simplest way to get there, and it is what Potrace's `mkbitmap` front end
//! does before tracing.

use crate::mask::Mask;
use crate::raster::Raster;

/// Cutoff used when the caller does not pick one.
pub const DEFAULT_THRESHOLD: u8 = 128;

/// Luminance of one pixel, blended onto a white background.
///
/// Transparent pixels count as white, which matches how line art is usually
/// scanned. The weights are the Rec. 601 luma weights.
#[must_use]
pub fn luma_over_white(pixel: [u8; 4]) -> u8 {
    let alpha = u32::from(pixel[3]);
    let blend = |channel: u8| -> u32 {
        let value = u32::from(channel);
        (value * alpha + 255 * (255 - alpha)) / 255
    };
    let r = blend(pixel[0]);
    let g = blend(pixel[1]);
    let b = blend(pixel[2]);
    let luma = (299 * r + 587 * g + 114 * b) / 1000;
    u8::try_from(luma).unwrap_or(u8::MAX)
}

/// Mark pixels darker than `threshold` as foreground.
///
/// A pixel joins the foreground when its blended luminance is strictly below
/// the threshold, so a threshold of zero yields an empty mask.
#[must_use]
pub fn binarize(raster: &Raster, threshold: u8) -> Mask {
    let cutoff = u32::from(threshold);
    let cells = raster
        .pixels()
        .iter()
        .map(|pixel| u32::from(luma_over_white(*pixel)) < cutoff)
        .collect();
    Mask::from_cells(raster.width(), raster.height(), cells)
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_THRESHOLD, binarize, luma_over_white};
    use crate::raster::Raster;

    #[test]
    fn white_is_bright() {
        assert_eq!(luma_over_white([255, 255, 255, 255]), 255);
    }

    #[test]
    fn black_is_dark() {
        assert_eq!(luma_over_white([0, 0, 0, 255]), 0);
    }

    #[test]
    fn transparent_pixels_read_as_white() {
        assert_eq!(luma_over_white([0, 0, 0, 0]), 255);
    }

    #[test]
    fn threshold_splits_black_from_white() {
        let pixels = vec![[0, 0, 0, 255], [255, 255, 255, 255]];
        let raster = Raster::new(2, 1, pixels).expect("buffer matches 2x1");
        let mask = binarize(&raster, DEFAULT_THRESHOLD);
        assert!(mask.get(0, 0));
        assert!(!mask.get(1, 0));
    }

    #[test]
    fn zero_threshold_keeps_nothing() {
        let pixels = vec![[0, 0, 0, 255], [0, 0, 0, 255]];
        let raster = Raster::new(1, 2, pixels).expect("buffer matches 1x2");
        let mask = binarize(&raster, 0);
        assert_eq!(mask.foreground_count(), 0);
    }
}
