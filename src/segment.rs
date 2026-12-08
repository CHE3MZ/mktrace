//! Smoothing per-pixel colour labels before they become regions.
//!
//! Quantizing labels each pixel on its own, so a patch of near-identical shades
//! can end up split between two palette entries. This pass treats the labels as
//! a small Potts model and flips a pixel only when a neighbouring label is
//! almost as good a colour match as its own, which clears the speckle while
//! leaving real edges alone.

use crate::quantize::{composite_over_white, srgb_to_oklab};
use crate::raster::Raster;

/// How much a differing neighbour costs, in squared `OKLab` distance. Colours
/// closer than the square root of this are treated as ambiguous.
const SMOOTHING: f64 = 0.0015;

/// Passes over the label grid.
const ITERATIONS: usize = 2;

/// Relabel a grid so isolated speckle joins its neighbours.
#[must_use]
pub fn smooth(raster: &Raster, labels: &[u8], palette: &[[u8; 3]]) -> Vec<u8> {
    let width = raster.width() as usize;
    let height = raster.height() as usize;
    if width == 0 || height == 0 || palette.is_empty() || labels.len() != width * height {
        return labels.to_vec();
    }

    let pixel_labs: Vec<[f64; 3]> = raster
        .pixels()
        .iter()
        .map(|pixel| {
            let lab = srgb_to_oklab(composite_over_white(*pixel));
            [f64::from(lab[0]), f64::from(lab[1]), f64::from(lab[2])]
        })
        .collect();
    let palette_labs: Vec<[f64; 3]> = palette
        .iter()
        .map(|colour| {
            let lab = srgb_to_oklab(*colour);
            [f64::from(lab[0]), f64::from(lab[1]), f64::from(lab[2])]
        })
        .collect();

    let mut current = labels.to_vec();
    let mut next = current.clone();
    for _ in 0..ITERATIONS {
        for y in 0..height {
            for x in 0..width {
                let index = y * width + x;
                let mut neighbours = [0_u8; 4];
                let mut degree = 0;
                if x > 0 {
                    neighbours[degree] = current[index - 1];
                    degree += 1;
                }
                if x + 1 < width {
                    neighbours[degree] = current[index + 1];
                    degree += 1;
                }
                if y > 0 {
                    neighbours[degree] = current[index - width];
                    degree += 1;
                }
                if y + 1 < height {
                    neighbours[degree] = current[index + width];
                    degree += 1;
                }

                next[index] = best_label(
                    pixel_labs[index],
                    current[index],
                    &neighbours[..degree],
                    &palette_labs,
                );
            }
        }
        std::mem::swap(&mut current, &mut next);
    }
    current
}

/// Pick the label with the lowest colour cost plus a penalty for each neighbour
/// that carries a different label. Only the current label and the neighbour
/// labels are tried, since any other label already lost to one of them.
#[allow(clippy::cast_precision_loss)]
fn best_label(pixel: [f64; 3], current: u8, neighbours: &[u8], palette: &[[f64; 3]]) -> u8 {
    let mut candidates = [0_u8; 5];
    let mut count = 1;
    candidates[0] = current;
    for &label in neighbours {
        if !candidates[..count].contains(&label) {
            candidates[count] = label;
            count += 1;
        }
    }

    let mut best = current;
    let mut best_cost = f64::INFINITY;
    for &label in &candidates[..count] {
        let index = usize::from(label);
        if index >= palette.len() {
            continue;
        }
        let unary = squared_distance(pixel, palette[index]);
        let differing = neighbours.iter().filter(|&&other| other != label).count();
        let cost = unary + SMOOTHING * differing as f64;
        if cost < best_cost {
            best_cost = cost;
            best = label;
        }
    }
    best
}

/// Squared `OKLab` distance between two colours.
fn squared_distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dl = a[0] - b[0];
    let da = a[1] - b[1];
    let db = a[2] - b[2];
    dl * dl + da * da + db * db
}

#[cfg(test)]
mod tests {
    use super::smooth;
    use crate::raster::Raster;

    fn raster(width: u32, height: u32, pixels: Vec<[u8; 4]>) -> Raster {
        Raster::new(width, height, pixels).expect("buffer matches size")
    }

    #[test]
    fn an_isolated_speckle_joins_its_neighbours() {
        let mut pixels = vec![[100, 100, 100, 255]; 9];
        pixels[4] = [105, 105, 105, 255];
        let image = raster(3, 3, pixels);
        let labels = [0, 0, 0, 0, 1, 0, 0, 0, 0];
        let palette = [[100, 100, 100], [110, 110, 110]];
        let smoothed = smooth(&image, &labels, &palette);
        assert_eq!(smoothed, vec![0; 9]);
    }

    #[test]
    fn a_strong_edge_survives() {
        let pixels = vec![[0, 0, 0, 255], [255, 255, 255, 255]];
        let image = raster(2, 1, pixels);
        let labels = [0, 1];
        let palette = [[0, 0, 0], [255, 255, 255]];
        let smoothed = smooth(&image, &labels, &palette);
        assert_eq!(smoothed, vec![0, 1]);
    }

    #[test]
    fn a_uniform_field_is_unchanged() {
        let image = raster(2, 2, vec![[10, 20, 30, 255]; 4]);
        let labels = [0, 0, 0, 0];
        let palette = [[10, 20, 30]];
        assert_eq!(smooth(&image, &labels, &palette), labels);
    }
}
