//! Reducing a colour image to a small palette.
//!
//! Colours are compared in `OKLab`, which keeps distances closer to how the eye
//! sees them than raw `RGB` does. The palette comes from median cut, a simple and
//! deterministic split that keeps dividing the colour box with the widest range
//! until it reaches the requested size.

use crate::mask::Mask;
use crate::raster::Raster;

/// Colours used when the caller does not pick a number.
pub const DEFAULT_COLORS: usize = 96;

/// Largest palette the label type can describe.
pub const MAX_COLORS: usize = 256;

/// Most samples fed to median cut, so large images stay quick.
const MAX_SAMPLES: usize = 65_536;

/// Lloyd passes run after median cut to settle the palette.
const LLOYD_ITERATIONS: usize = 6;

/// Bins per channel in the colour histogram.
const HISTOGRAM_BINS: usize = 16;

/// A palette plus the per-pixel label that maps the image onto it.
#[derive(Debug, Clone)]
pub struct Quantized {
    width: u32,
    height: u32,
    palette: Vec<[u8; 3]>,
    labels: Vec<u8>,
}

impl Quantized {
    /// The palette, one entry per label.
    #[must_use]
    pub fn palette(&self) -> &[[u8; 3]] {
        &self.palette
    }

    /// Every pixel label, row-major and top to bottom.
    #[must_use]
    pub fn labels(&self) -> &[u8] {
        &self.labels
    }

    /// The label of one pixel.
    ///
    /// # Panics
    ///
    /// Panics when `x` or `y` is outside the image.
    #[must_use]
    pub fn label(&self, x: u32, y: u32) -> u8 {
        self.labels[y as usize * self.width as usize + x as usize]
    }

    /// A mask that is on wherever the label matches `index`.
    #[must_use]
    pub fn mask_for(&self, index: u8) -> Mask {
        let cells = self.labels.iter().map(|&label| label == index).collect();
        Mask::from_cells(self.width, self.height, cells)
    }
}

/// Quantize a raster to at most `colors` colours.
#[must_use]
pub fn quantize(raster: &Raster, colors: usize) -> Quantized {
    let samples = sample_pixels(raster);
    let requested = colors.clamp(1, MAX_COLORS);
    let mut centroids = seed(&samples, requested);
    refine(&samples, &mut centroids, LLOYD_ITERATIONS);

    let palette: Vec<[u8; 3]> = centroids.iter().map(|lab| oklab_to_srgb(*lab)).collect();
    let labels = assign(raster, &centroids);

    Quantized {
        width: raster.width(),
        height: raster.height(),
        palette,
        labels,
    }
}

/// Gather a bounded set of pixel colours in `OKLab`.
fn sample_pixels(raster: &Raster) -> Vec<[f32; 3]> {
    let step = (raster.pixel_count() / MAX_SAMPLES).max(1);
    raster
        .pixels()
        .iter()
        .step_by(step)
        .map(|pixel| srgb_to_oklab(composite_over_white(*pixel)))
        .collect()
}

/// Pick starting centroids. Dominant histogram peaks come first; median cut
/// fills in when the image has fewer peaks than the requested count.
fn seed(samples: &[[f32; 3]], count: usize) -> Vec<[f32; 3]> {
    let peaks = histogram_peaks(samples, count);
    if peaks.len() >= count {
        peaks.into_iter().take(count).collect()
    } else {
        median_cut(samples, count)
    }
}

/// Up to `limit` dominant colours, taken from peaks of a `HISTOGRAM_BINS` cube.
///
/// A cell is a peak when no neighbour weighs more, and after a peak is kept its
/// neighbouring cells are skipped so the next one comes from a different part of
/// the colour space.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap
)]
fn histogram_peaks(samples: &[[f32; 3]], limit: usize) -> Vec<[f32; 3]> {
    if samples.is_empty() || limit == 0 {
        return Vec::new();
    }
    let mut low = [f32::INFINITY; 3];
    let mut high = [f32::NEG_INFINITY; 3];
    for sample in samples {
        for channel in 0..3 {
            low[channel] = low[channel].min(sample[channel]);
            high[channel] = high[channel].max(sample[channel]);
        }
    }

    let bins = HISTOGRAM_BINS;
    let cells = bins * bins * bins;
    let mut sum = vec![[0.0_f64; 3]; cells];
    let mut weight = vec![0_u32; cells];
    let bin_of = |value: f32, channel: usize| -> usize {
        let span = high[channel] - low[channel];
        if span <= f32::EPSILON {
            0
        } else {
            (((value - low[channel]) / span) * (bins - 1) as f32).round() as usize
        }
    };
    for sample in samples {
        let index =
            bin_of(sample[0], 0) * bins * bins + bin_of(sample[1], 1) * bins + bin_of(sample[2], 2);
        weight[index] += 1;
        for channel in 0..3 {
            sum[index][channel] += f64::from(sample[channel]);
        }
    }

    let mut peaks: Vec<(u32, usize)> = Vec::new();
    for index in 0..cells {
        if weight[index] == 0 {
            continue;
        }
        let (bx, by, bz) = unbins(index, bins);
        let mut is_peak = true;
        'neighbours: for dx in -1_i32..=1 {
            for dy in -1_i32..=1 {
                for dz in -1_i32..=1 {
                    if dx == 0 && dy == 0 && dz == 0 {
                        continue;
                    }
                    let (nx, ny, nz) = (bx as i32 + dx, by as i32 + dy, bz as i32 + dz);
                    if nx < 0
                        || ny < 0
                        || nz < 0
                        || nx >= bins as i32
                        || ny >= bins as i32
                        || nz >= bins as i32
                    {
                        continue;
                    }
                    let neighbour = nx as usize * bins * bins + ny as usize * bins + nz as usize;
                    if weight[neighbour] > weight[index]
                        || (weight[neighbour] == weight[index] && neighbour < index)
                    {
                        is_peak = false;
                        break 'neighbours;
                    }
                }
            }
        }
        if is_peak {
            peaks.push((weight[index], index));
        }
    }
    peaks.sort_by_key(|&(weight, _)| std::cmp::Reverse(weight));
    peaks.dedup_by_key(|(_, index)| *index);

    let mut kept: Vec<usize> = Vec::new();
    for (_, index) in peaks {
        if kept.len() >= limit {
            break;
        }
        let (bx, by, bz) = unbins(index, bins);
        let crowded = kept.iter().any(|&other| {
            let (ox, oy, oz) = unbins(other, bins);
            (bx as i32 - ox as i32).abs() <= 1
                && (by as i32 - oy as i32).abs() <= 1
                && (bz as i32 - oz as i32).abs() <= 1
        });
        if !crowded {
            kept.push(index);
        }
    }

    kept.iter()
        .map(|&index| {
            let count = f64::from(weight[index]);
            [
                (sum[index][0] / count) as f32,
                (sum[index][1] / count) as f32,
                (sum[index][2] / count) as f32,
            ]
        })
        .collect()
}

/// Split a cube index back into its three bin coordinates.
fn unbins(index: usize, bins: usize) -> (usize, usize, usize) {
    (index / (bins * bins), (index / bins) % bins, index % bins)
}

/// Split the colour box with the widest range until `count` boxes remain.
fn median_cut(samples: &[[f32; 3]], count: usize) -> Vec<[f32; 3]> {
    let mut boxes = vec![samples.to_vec()];
    while boxes.len() < count {
        let Some(index) = widest_box(&boxes) else {
            break;
        };
        let mut chosen = boxes.swap_remove(index);
        let channel = widest_channel(&chosen);
        chosen.sort_by(|a, b| a[channel].total_cmp(&b[channel]));
        let right = chosen.split_off(chosen.len() / 2);
        boxes.push(chosen);
        boxes.push(right);
    }
    boxes.iter().map(|group| mean(group)).collect()
}

/// Index of the splittable box whose widest channel spans the most.
fn widest_box(boxes: &[Vec<[f32; 3]>]) -> Option<usize> {
    let mut chosen = None;
    let mut best = 0.0;
    for (index, group) in boxes.iter().enumerate() {
        if group.len() < 2 {
            continue;
        }
        let range = widest_range(group);
        if range <= f32::EPSILON {
            continue;
        }
        if chosen.is_none() || range > best {
            best = range;
            chosen = Some(index);
        }
    }
    chosen
}

/// Channel index with the largest spread in a group.
fn widest_channel(group: &[[f32; 3]]) -> usize {
    let mut channel = 0;
    let mut best = -1.0;
    for index in 0..3 {
        let range = channel_range(group, index);
        if range > best {
            best = range;
            channel = index;
        }
    }
    channel
}

/// Largest channel spread across all three channels.
fn widest_range(group: &[[f32; 3]]) -> f32 {
    (0..3)
        .map(|index| channel_range(group, index))
        .fold(0.0, f32::max)
}

/// Spread of one channel in a group.
fn channel_range(group: &[[f32; 3]], channel: usize) -> f32 {
    let mut low = f32::INFINITY;
    let mut high = f32::NEG_INFINITY;
    for sample in group {
        low = low.min(sample[channel]);
        high = high.max(sample[channel]);
    }
    high - low
}

/// Average colour of a group.
#[allow(clippy::cast_precision_loss)]
fn mean(group: &[[f32; 3]]) -> [f32; 3] {
    let mut sum = [0.0_f32; 3];
    for sample in group {
        for channel in 0..3 {
            sum[channel] += sample[channel];
        }
    }
    let count = group.len().max(1) as f32;
    [sum[0] / count, sum[1] / count, sum[2] / count]
}

/// Label every pixel with the nearest palette entry.
fn assign(raster: &Raster, centroids: &[[f32; 3]]) -> Vec<u8> {
    raster
        .pixels()
        .iter()
        .map(|pixel| {
            let lab = srgb_to_oklab(composite_over_white(*pixel));
            u8::try_from(nearest_index(centroids, lab)).unwrap_or(u8::MAX)
        })
        .collect()
}

/// Refine centroids with a few Lloyd passes, each placing a centroid at the
/// mean of the colours nearest to it.
#[allow(clippy::cast_precision_loss)]
fn refine(samples: &[[f32; 3]], centroids: &mut [[f32; 3]], iterations: usize) {
    for _ in 0..iterations {
        let mut sums = vec![[0.0_f32; 3]; centroids.len()];
        let mut counts = vec![0_usize; centroids.len()];
        for &sample in samples {
            let index = nearest_index(centroids, sample);
            for channel in 0..3 {
                sums[index][channel] += sample[channel];
            }
            counts[index] += 1;
        }
        for (index, centroid) in centroids.iter_mut().enumerate() {
            if counts[index] > 0 {
                let count = counts[index] as f32;
                *centroid = [
                    sums[index][0] / count,
                    sums[index][1] / count,
                    sums[index][2] / count,
                ];
            }
        }
    }
}

/// Index of the centroid closest to `lab`.
fn nearest_index(centroids: &[[f32; 3]], lab: [f32; 3]) -> usize {
    let mut best = 0;
    let mut best_distance = f32::INFINITY;
    for (index, centroid) in centroids.iter().enumerate() {
        let distance = squared_distance(*centroid, lab);
        if distance < best_distance {
            best_distance = distance;
            best = index;
        }
    }
    best
}

/// Squared `OKLab` distance between two colours.
fn squared_distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dl = a[0] - b[0];
    let da = a[1] - b[1];
    let db = a[2] - b[2];
    dl * dl + da * da + db * db
}

/// Flatten a pixel onto white using its alpha channel.
pub(crate) fn composite_over_white(pixel: [u8; 4]) -> [u8; 3] {
    let alpha = u32::from(pixel[3]);
    let blend = |channel: u8| -> u8 {
        let value = u32::from(channel);
        u8::try_from((value * alpha + 255 * (255 - alpha)) / 255).unwrap_or(u8::MAX)
    };
    [blend(pixel[0]), blend(pixel[1]), blend(pixel[2])]
}

/// Convert an `sRGB` colour to `OKLab`.
#[allow(clippy::many_single_char_names)]
pub(crate) fn srgb_to_oklab(rgb: [u8; 3]) -> [f32; 3] {
    let r = srgb_to_linear(f32::from(rgb[0]) / 255.0);
    let g = srgb_to_linear(f32::from(rgb[1]) / 255.0);
    let b = srgb_to_linear(f32::from(rgb[2]) / 255.0);

    let l = 0.412_221_47 * r + 0.536_332_54 * g + 0.051_445_995 * b;
    let m = 0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b;
    let s = 0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b;

    let l = l.cbrt();
    let m = m.cbrt();
    let s = s.cbrt();

    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// Convert an `OKLab` colour back to `sRGB`, clamped to the displayable range.
#[allow(clippy::many_single_char_names)]
fn oklab_to_srgb(lab: [f32; 3]) -> [u8; 3] {
    let l = lab[0] + 0.396_337_78 * lab[1] + 0.215_803_76 * lab[2];
    let m = lab[0] - 0.105_561_346 * lab[1] - 0.063_854_17 * lab[2];
    let s = lab[0] - 0.089_484_18 * lab[1] - 1.291_485_5 * lab[2];

    let l = l * l * l;
    let m = m * m * m;
    let s = s * s * s;

    let r = 4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s;
    let g = -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s;
    let b = -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s;

    [linear_to_srgb(r), linear_to_srgb(g), linear_to_srgb(b)]
}

/// `sRGB` gamma curve, from an encoded channel to linear light.
fn srgb_to_linear(value: f32) -> f32 {
    if value <= 0.040_45 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

/// Inverse `sRGB` gamma curve, from linear light to an encoded byte.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn linear_to_srgb(value: f32) -> u8 {
    let encoded = if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    };
    (encoded.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_COLORS, quantize};
    use crate::raster::Raster;

    #[test]
    fn a_two_colour_image_keeps_two_colours() {
        let pixels = vec![[0, 0, 0, 255], [255, 255, 255, 255]];
        let raster = Raster::new(2, 1, pixels).expect("buffer matches 2x1");
        let quantized = quantize(&raster, 2);
        assert_eq!(quantized.palette().len(), 2);
        assert_ne!(quantized.label(0, 0), quantized.label(1, 0));
    }

    #[test]
    fn one_colour_needs_one_entry() {
        let pixels = vec![[10, 20, 30, 255]; 4];
        let raster = Raster::new(2, 2, pixels).expect("buffer matches 2x2");
        let quantized = quantize(&raster, DEFAULT_COLORS);
        assert_eq!(quantized.palette().len(), 1);
    }

    #[test]
    fn masks_select_the_matching_pixels() {
        let pixels = vec![[0, 0, 0, 255], [255, 255, 255, 255]];
        let raster = Raster::new(2, 1, pixels).expect("buffer matches 2x1");
        let quantized = quantize(&raster, 2);
        let black = quantized.label(0, 0);
        let mask = quantized.mask_for(black);
        assert!(mask.get(0, 0));
        assert!(!mask.get(1, 0));
    }

    #[test]
    fn refinement_settles_centroids_on_the_clusters() {
        // Eight blacks and one white. Median cut splits the black mass and
        // lands a grey in the middle; Lloyd should pull the light entry back
        // to white.
        let values = [0_u8, 0, 0, 0, 0, 0, 0, 0, 255];
        let pixels: Vec<[u8; 4]> = values
            .iter()
            .map(|&value| [value, value, value, 255])
            .collect();
        let raster = Raster::new(9, 1, pixels).expect("buffer matches 9x1");
        let quantized = quantize(&raster, 2);
        let light = quantized
            .palette()
            .iter()
            .any(|c| c.iter().all(|&x| x > 230));
        let dark = quantized
            .palette()
            .iter()
            .any(|c| c.iter().all(|&x| x < 40));
        assert!(
            light,
            "expected a near white entry, got {:?}",
            quantized.palette()
        );
        assert!(
            dark,
            "expected a near black entry, got {:?}",
            quantized.palette()
        );
    }
}
