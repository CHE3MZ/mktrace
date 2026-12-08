//! Small image filters applied before segmentation.
//!
//! Fine engraving hatch marks and sensor noise fragment a colour trace into
//! thousands of slivers. An edge-preserving smooth averages that high-frequency
//! detail into the surrounding tone while keeping hard boundaries sharp, so the
//! segmenter sees broad regions instead of texture.

use crate::quantize::composite_over_white;
use crate::raster::Raster;

/// Standard deviation, in pixels, of the blur applied before colour tracing.
pub const DEFAULT_SIGMA: f64 = 2.0;

/// Window radius, in pixels, of the edge-preserving smoothing pass.
pub const DEFAULT_RADIUS: u32 = 4;

/// Spatial falloff of the edge-preserving pass, in pixels.
pub const DEFAULT_SPACE: f64 = 2.5;

/// Colour-distance falloff of the edge-preserving pass, in `0..=255` units.
pub const DEFAULT_RANGE: f64 = 120.0;

/// Smooth high-frequency texture while keeping strong edges sharp.
///
/// A plain Gaussian averages across every edge, which widens a hard boundary
/// into a multi-pixel ramp. Quantising that ramp invents a mid-tone band that
/// traces as a dark outline around each shape. A bilateral filter weights each
/// sample by how similar its colour is to the centre pixel, so engraving hatch
/// marks, which sit close to the local tone, melt away, while a real edge, where
/// the colour jumps, stays crisp.
///
/// Alpha is flattened onto white first. A zero radius returns the input.
///
/// # Panics
///
/// Panics only if the filtered buffer length disagrees with the source
/// dimensions, which cannot happen because the filter keeps both.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
pub fn bilateral(raster: &Raster, radius: u32, sigma_space: f64, sigma_range: f64) -> Raster {
    let width = raster.width() as usize;
    let height = raster.height() as usize;
    let radius = radius as usize;
    if radius == 0 || sigma_range <= 0.0 {
        return raster.clone();
    }
    let source: Vec<[f64; 3]> = raster
        .pixels()
        .iter()
        .map(|&pixel| {
            let rgb = composite_over_white(pixel);
            [f64::from(rgb[0]), f64::from(rgb[1]), f64::from(rgb[2])]
        })
        .collect();

    let span = radius * 2 + 1;
    let mut spatial = vec![0.0_f64; span * span];
    let space_scale = 2.0 * sigma_space * sigma_space;
    for dy in 0..span {
        for dx in 0..span {
            let y = dy as f64 - radius as f64;
            let x = dx as f64 - radius as f64;
            spatial[dy * span + dx] = (-(x * x + y * y) / space_scale).exp();
        }
    }

    let range_limit = 3 * 255 * 255 + 1;
    let range_scale = 2.0 * sigma_range * sigma_range;
    let range_lut: Vec<f64> = (0..range_limit)
        .map(|index| (-(index as f64) / range_scale).exp())
        .collect();

    let mut out = vec![[0_u8; 4]; width * height];
    for y in 0..height {
        for x in 0..width {
            let center = source[y * width + x];
            let mut sum = [0.0_f64; 3];
            let mut total = 0.0_f64;
            for dy in 0..span {
                let sy = y.saturating_add(dy).saturating_sub(radius).min(height - 1);
                for dx in 0..span {
                    let sx = x.saturating_add(dx).saturating_sub(radius).min(width - 1);
                    let sample = source[sy * width + sx];
                    let dr = sample[0] - center[0];
                    let dg = sample[1] - center[1];
                    let db = sample[2] - center[2];
                    let squared = (dr * dr + dg * dg + db * db) as usize;
                    let weight = spatial[dy * span + dx] * range_lut[squared.min(range_limit - 1)];
                    sum[0] += sample[0] * weight;
                    sum[1] += sample[1] * weight;
                    sum[2] += sample[2] * weight;
                    total += weight;
                }
            }
            let index = y * width + x;
            out[index] = [
                to_u8((sum[0] / total) as f32),
                to_u8((sum[1] / total) as f32),
                to_u8((sum[2] / total) as f32),
                255,
            ];
        }
    }
    Raster::new(raster.width(), raster.height(), out).expect("filter keeps the dimensions")
}

/// Window radius, in pixels, of the median de-speckling pass.
pub const DEFAULT_MEDIAN: u32 = 1;

/// Replace each pixel with the median of the window around it.
///
/// Engraving hatch marks are thin dark strokes on a lighter field. A median
/// makes a lone stroke disappear into its neighbours while leaving a step
/// between two broad tones where it is, so quantising afterwards yields flat
/// regions instead of a web of slivers. Alpha is flattened onto white first. A
/// zero radius returns the input.
///
/// # Panics
///
/// Panics only if the filtered buffer length disagrees with the source
/// dimensions, which cannot happen because the filter keeps both.
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn median(raster: &Raster, radius: u32) -> Raster {
    let width = raster.width() as usize;
    let height = raster.height() as usize;
    let radius = radius as usize;
    if radius == 0 {
        return raster.clone();
    }
    let source: Vec<[u8; 3]> = raster
        .pixels()
        .iter()
        .map(|&pixel| composite_over_white(pixel))
        .collect();

    let span = radius * 2 + 1;
    let samples = span * span;
    let mut window: Vec<u8> = Vec::with_capacity(samples);
    let mut out = vec![[0_u8; 4]; width * height];
    for y in 0..height {
        for x in 0..width {
            let mut channels = [0_u8; 3];
            for channel in 0..3 {
                window.clear();
                for dy in 0..span {
                    let sy = y.saturating_add(dy).saturating_sub(radius).min(height - 1);
                    for dx in 0..span {
                        let sx = x.saturating_add(dx).saturating_sub(radius).min(width - 1);
                        window.push(source[sy * width + sx][channel]);
                    }
                }
                let middle = samples / 2;
                channels[channel] = *window.select_nth_unstable(middle).1;
            }
            out[y * width + x] = [channels[0], channels[1], channels[2], 255];
        }
    }
    Raster::new(raster.width(), raster.height(), out).expect("filter keeps the dimensions")
}

/// Blur the image with a separable Gaussian of the given standard deviation.
///
/// Alpha is flattened onto white first, so the result is an opaque raster of the
/// same size. A non-positive `sigma` returns the input unchanged.
///
/// # Panics
///
/// Panics only if the blurred buffer length disagrees with the source
/// dimensions, which cannot happen because the blur keeps both.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn blur(raster: &Raster, sigma: f64) -> Raster {
    if sigma <= 0.0 {
        return raster.clone();
    }
    let width = raster.width() as usize;
    let height = raster.height() as usize;
    let radius = (3.0 * sigma).ceil() as usize;
    let kernel = gaussian_kernel(sigma, radius);

    let mut source: Vec<[f32; 3]> = raster
        .pixels()
        .iter()
        .map(|&pixel| {
            let rgb = composite_over_white(pixel);
            [f32::from(rgb[0]), f32::from(rgb[1]), f32::from(rgb[2])]
        })
        .collect();

    let horizontal = convolve(&source, width, height, &kernel, radius, true);
    source = convolve(&horizontal, width, height, &kernel, radius, false);

    let pixels = source
        .iter()
        .map(|channels| {
            [
                to_u8(channels[0]),
                to_u8(channels[1]),
                to_u8(channels[2]),
                255,
            ]
        })
        .collect();
    Raster::new(raster.width(), raster.height(), pixels).expect("blur keeps the dimensions")
}

/// Normalised one-dimensional Gaussian weights for `-radius..=radius`.
#[allow(clippy::cast_precision_loss)]
fn gaussian_kernel(sigma: f64, radius: usize) -> Vec<f64> {
    let mut weights = Vec::with_capacity(radius * 2 + 1);
    let denominator = 2.0 * sigma * sigma;
    let center = radius as f64;
    for index in 0..=(radius * 2) {
        let distance = index as f64 - center;
        weights.push((-distance * distance / denominator).exp());
    }
    let total: f64 = weights.iter().sum();
    weights.iter().map(|weight| weight / total).collect()
}

/// Run the kernel along one axis, clamping to the edge when it reaches a border.
#[allow(clippy::cast_possible_truncation)]
fn convolve(
    source: &[[f32; 3]],
    width: usize,
    height: usize,
    kernel: &[f64],
    radius: usize,
    horizontal: bool,
) -> Vec<[f32; 3]> {
    let mut out = vec![[0.0_f32; 3]; source.len()];
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0.0_f32; 3];
            for (index, &weight) in kernel.iter().enumerate() {
                let sample = if horizontal {
                    let sx = x
                        .saturating_add(index)
                        .saturating_sub(radius)
                        .min(width - 1);
                    source[y * width + sx]
                } else {
                    let sy = y
                        .saturating_add(index)
                        .saturating_sub(radius)
                        .min(height - 1);
                    source[sy * width + x]
                };
                for channel in 0..3 {
                    sum[channel] += sample[channel] * weight as f32;
                }
            }
            out[y * width + x] = sum;
        }
    }
    out
}

/// Convert a blurred channel back to 8-bit, rounding and clamping.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn to_u8(value: f32) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::{bilateral, blur};
    use crate::raster::Raster;

    #[test]
    fn a_flat_image_stays_flat() {
        let pixels = vec![[40, 80, 120, 255]; 25];
        let raster = Raster::new(5, 5, pixels).expect("buffer matches 5x5");
        let blurred = blur(&raster, 1.5);
        for pixel in blurred.pixels() {
            assert_eq!(pixel[0], 40);
            assert_eq!(pixel[1], 80);
            assert_eq!(pixel[2], 120);
        }
    }

    #[test]
    fn a_bright_pixel_spreads_to_its_neighbours() {
        let mut pixels = vec![[0, 0, 0, 255]; 25];
        pixels[12] = [255, 255, 255, 255];
        let raster = Raster::new(5, 5, pixels).expect("buffer matches 5x5");
        let blurred = blur(&raster, 1.0);
        assert!(blurred.pixel(2, 2)[0] < 255);
        assert!(blurred.pixel(2, 1)[0] > 0);
    }

    #[test]
    fn bilateral_keeps_a_hard_edge_crisp() {
        let mut pixels = vec![[0, 0, 0, 255]; 64];
        for x in 4..8 {
            for y in 0..8 {
                pixels[y * 8 + x] = [255, 255, 255, 255];
            }
        }
        let raster = Raster::new(8, 8, pixels).expect("buffer matches 8x8");
        let smoothed = bilateral(&raster, 2, 1.5, 30.0);
        assert_eq!(smoothed.pixel(3, 4)[0], 0);
        assert_eq!(smoothed.pixel(4, 4)[0], 255);
    }

    #[test]
    fn bilateral_erases_nearby_hatch_tones() {
        let mut pixels = vec![[128, 128, 128, 255]; 121];
        for x in (0..11).step_by(4) {
            for y in 0..11 {
                pixels[y * 11 + x] = [80, 80, 80, 255];
            }
        }
        let raster = Raster::new(11, 11, pixels).expect("buffer matches 11x11");
        let smoothed = bilateral(&raster, 3, 2.0, 120.0);
        for y in 1u32..10 {
            for x in 1u32..10 {
                let value = smoothed.pixel(x, y)[0];
                assert!(value > 100, "hatch tone {value} should average away");
            }
        }
    }
}
