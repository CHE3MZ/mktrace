//! Picking a sensible starting profile from an image.
//!
//! The three presets suit very different inputs, and a caller often does not
//! know which one fits. This looks at how many distinct colours the image holds
//! and sorts it into line art, flat poster art, or a photograph, so the trace
//! can start from a reasonable set of options.

use crate::quantize::composite_over_white;
use crate::raster::Raster;

/// Samples examined when measuring the colour spread.
const MAX_SAMPLES: usize = 8192;

/// Bins per channel in the coarse colour histogram.
const BINS: usize = 8;

/// A broad guess at what kind of image this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// Few colours, high contrast: black and white line art or a logo.
    LineArt,
    /// A modest palette of flat colours.
    FlatColour,
    /// Many shades, likely a photograph.
    Photo,
}

/// Classify a raster from the number of occupied colour bins.
#[must_use]
pub fn classify(raster: &Raster) -> Profile {
    let total = raster.pixel_count().max(1);
    let step = (total / MAX_SAMPLES).max(1);
    let mut weight = vec![0_u32; BINS * BINS * BINS];
    for pixel in raster.pixels().iter().step_by(step) {
        let rgb = composite_over_white(*pixel);
        let index = bin(rgb[0]) * BINS * BINS + bin(rgb[1]) * BINS + bin(rgb[2]);
        weight[index] += 1;
    }

    let heaviest = weight.iter().copied().max().unwrap_or(0);
    let floor = (heaviest / 50).max(1);
    let significant = weight.iter().filter(|&&w| w >= floor).count();
    if significant <= 6 {
        Profile::LineArt
    } else if significant <= 120 {
        Profile::FlatColour
    } else {
        Profile::Photo
    }
}

/// Map a channel value onto one of the coarse bins.
fn bin(value: u8) -> usize {
    (usize::from(value) * BINS / 256).min(BINS - 1)
}

#[cfg(test)]
mod tests {
    use super::{Profile, classify};
    use crate::raster::Raster;

    fn raster(width: u32, height: u32, pixels: Vec<[u8; 4]>) -> Raster {
        Raster::new(width, height, pixels).expect("buffer matches size")
    }

    #[test]
    fn two_colours_are_line_art() {
        let mut pixels = vec![[0, 0, 0, 255]; 16];
        for pixel in pixels.iter_mut().skip(8) {
            *pixel = [255, 255, 255, 255];
        }
        let image = raster(8, 2, pixels);
        assert_eq!(classify(&image), Profile::LineArt);
    }

    #[test]
    fn a_small_set_of_colours_is_flat() {
        let palette = [
            [200, 30, 30, 255],
            [30, 200, 30, 255],
            [30, 30, 200, 255],
            [200, 200, 30, 255],
            [30, 200, 200, 255],
            [200, 30, 200, 255],
            [120, 120, 120, 255],
            [30, 30, 30, 255],
        ];
        let pixels: Vec<[u8; 4]> = palette.iter().cycle().take(256).copied().collect();
        let image = raster(16, 16, pixels);
        assert_eq!(classify(&image), Profile::FlatColour);
    }

    #[allow(clippy::cast_possible_truncation)]
    #[test]
    fn a_wide_range_of_shades_is_a_photo() {
        let mut pixels = Vec::with_capacity(4096);
        for i in 0..4096_usize {
            let cell = i % 512;
            let r = ((cell % 8) * 32 + 16) as u8;
            let g = (((cell / 8) % 8) * 32 + 16) as u8;
            let b = ((cell / 64) * 32 + 16) as u8;
            pixels.push([r, g, b, 255]);
        }
        let image = raster(64, 64, pixels);
        assert_eq!(classify(&image), Profile::Photo);
    }
}
