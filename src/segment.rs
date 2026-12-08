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

/// Regions smaller than this many pixels are absorbed into a neighbour.
pub const MIN_REGION_AREA: usize = 24;

/// Absorb small regions into the label that borders them most.
///
/// Fine hatching and noise leave many tiny components that would otherwise each
/// become their own region and read as speckle. This finds those pieces and
/// repaints them with the surrounding label, leaving large shapes untouched.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::many_single_char_names
)]
pub fn tidy(width: u32, height: u32, labels: &[u8], min_area: usize) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let n = w * h;
    if w == 0 || h == 0 || labels.len() != n || min_area <= 1 {
        return labels.to_vec();
    }

    let mut comp = vec![u32::MAX; n];
    let mut areas: Vec<usize> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for start in 0..n {
        if comp[start] != u32::MAX {
            continue;
        }
        let id = areas.len() as u32;
        let colour = labels[start];
        comp[start] = id;
        let mut area = 0;
        stack.push(start);
        while let Some(p) = stack.pop() {
            area += 1;
            let x = p % w;
            let y = p / w;
            if x > 0 && comp[p - 1] == u32::MAX && labels[p - 1] == colour {
                comp[p - 1] = id;
                stack.push(p - 1);
            }
            if x + 1 < w && comp[p + 1] == u32::MAX && labels[p + 1] == colour {
                comp[p + 1] = id;
                stack.push(p + 1);
            }
            if y > 0 && comp[p - w] == u32::MAX && labels[p - w] == colour {
                comp[p - w] = id;
                stack.push(p - w);
            }
            if y + 1 < h && comp[p + w] == u32::MAX && labels[p + w] == colour {
                comp[p + w] = id;
                stack.push(p + w);
            }
        }
        areas.push(area);
    }

    let mut out = labels.to_vec();
    let mut visited = vec![false; n];
    let mut done = vec![false; areas.len()];
    let mut counts: Vec<(u8, u32)> = Vec::new();
    let mut pixels: Vec<usize> = Vec::new();

    for start in 0..n {
        let id = comp[start];
        if areas[id as usize] >= min_area || done[id as usize] {
            continue;
        }
        done[id as usize] = true;

        pixels.clear();
        pixels.push(start);
        visited[start] = true;
        let mut head = 0;
        while head < pixels.len() {
            let p = pixels[head];
            head += 1;
            let x = p % w;
            let y = p / w;
            for neighbour in surroundings(p, x, y, w, h) {
                if !visited[neighbour] && comp[neighbour] == id {
                    visited[neighbour] = true;
                    pixels.push(neighbour);
                }
            }
        }

        counts.clear();
        for &p in &pixels {
            let x = p % w;
            let y = p / w;
            for neighbour in surroundings(p, x, y, w, h) {
                if comp[neighbour] != id {
                    add_count(&mut counts, labels[neighbour]);
                }
            }
        }

        if let Some(&(best, _)) = counts.iter().max_by_key(|entry| entry.1) {
            for &p in &pixels {
                out[p] = best;
            }
        }
    }
    out
}

/// The in-bounds 4-neighbours of a pixel.
#[allow(clippy::many_single_char_names)]
fn surroundings(p: usize, x: usize, y: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let mut list = [usize::MAX; 4];
    let mut count = 0;
    if x > 0 {
        list[count] = p - 1;
        count += 1;
    }
    if x + 1 < w {
        list[count] = p + 1;
        count += 1;
    }
    if y > 0 {
        list[count] = p - w;
        count += 1;
    }
    if y + 1 < h {
        list[count] = p + w;
        count += 1;
    }
    list.into_iter().take(count)
}

/// Add one to the count for a label, inserting it if it is new.
fn add_count(counts: &mut Vec<(u8, u32)>, label: u8) {
    if let Some(entry) = counts.iter_mut().find(|entry| entry.0 == label) {
        entry.1 += 1;
    } else {
        counts.push((label, 1));
    }
}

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

/// Merge thin regions that sit between two different colours.
///
/// A boundary between two flat colours often leaves a one-pixel band in an
/// intermediate tone. Traced as its own region, that band reads as a dark
/// outline around every shape. This finds components whose average width is
/// barely a pixel or two and that border more than one colour, then repaints
/// them with the label they share the most border with. Thin details surrounded
/// by a single colour, such as cables and facial lines, are left alone.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::many_single_char_names
)]
pub fn merge_thin(width: u32, height: u32, labels: &[u8]) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let n = w * h;
    if w == 0 || h == 0 || labels.len() != n {
        return labels.to_vec();
    }

    let mut comp = vec![u32::MAX; n];
    let mut areas: Vec<usize> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for start in 0..n {
        if comp[start] != u32::MAX {
            continue;
        }
        let id = areas.len() as u32;
        let colour = labels[start];
        comp[start] = id;
        let mut area = 0;
        stack.push(start);
        while let Some(p) = stack.pop() {
            area += 1;
            let x = p % w;
            let y = p / w;
            if x > 0 && comp[p - 1] == u32::MAX && labels[p - 1] == colour {
                comp[p - 1] = id;
                stack.push(p - 1);
            }
            if x + 1 < w && comp[p + 1] == u32::MAX && labels[p + 1] == colour {
                comp[p + 1] = id;
                stack.push(p + 1);
            }
            if y > 0 && comp[p - w] == u32::MAX && labels[p - w] == colour {
                comp[p - w] = id;
                stack.push(p - w);
            }
            if y + 1 < h && comp[p + w] == u32::MAX && labels[p + w] == colour {
                comp[p + w] = id;
                stack.push(p + w);
            }
        }
        areas.push(area);
    }

    let mut perimeters = vec![0_usize; areas.len()];
    let mut borders: Vec<Vec<(u8, u32)>> = vec![Vec::new(); areas.len()];
    for y in 0..h {
        for x in 0..w {
            let p = y * w + x;
            let here = comp[p] as usize;
            if x + 1 < w {
                let q = p + 1;
                let there = comp[q] as usize;
                if here != there {
                    perimeters[here] += 1;
                    perimeters[there] += 1;
                    add_count(&mut borders[here], labels[q]);
                    add_count(&mut borders[there], labels[p]);
                }
            }
            if y + 1 < h {
                let q = p + w;
                let there = comp[q] as usize;
                if here != there {
                    perimeters[here] += 1;
                    perimeters[there] += 1;
                    add_count(&mut borders[here], labels[q]);
                    add_count(&mut borders[there], labels[p]);
                }
            }
        }
    }

    let mut targets: Vec<Option<u8>> = vec![None; areas.len()];
    for id in 0..areas.len() {
        let perimeter = perimeters[id];
        if perimeter == 0 || (areas[id] as f64) > 2.0 * (perimeter as f64) {
            continue;
        }
        let mut counts = borders[id].clone();
        counts.sort_by_key(|entry| std::cmp::Reverse(entry.1));
        if counts.len() < 2 {
            continue;
        }
        let total: u32 = counts.iter().map(|entry| entry.1).sum();
        if u64::from(counts[1].1) * 5 < u64::from(total) {
            continue;
        }
        targets[id] = Some(counts[0].0);
    }

    let mut out = labels.to_vec();
    for (index, pixel) in out.iter_mut().enumerate() {
        if let Some(target) = targets[comp[index] as usize] {
            *pixel = target;
        }
    }
    out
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

    #[test]
    fn a_tiny_island_is_absorbed() {
        let mut labels = vec![0_u8; 25];
        labels[12] = 1;
        let tidied = super::tidy(5, 5, &labels, 4);
        assert!(tidied.iter().all(|&label| label == 0));
    }

    #[test]
    fn a_large_region_is_kept() {
        let mut labels = vec![0_u8; 25];
        for pixel in labels.iter_mut().take(10) {
            *pixel = 1;
        }
        let tidied = super::tidy(5, 5, &labels, 4);
        assert_eq!(tidied, labels);
    }
}
