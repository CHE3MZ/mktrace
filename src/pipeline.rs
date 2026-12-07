//! The end-to-end trace, from a decoded raster to an SVG document.

use crate::binarize::{self, DEFAULT_THRESHOLD};
use crate::contour;
use crate::fit;
use crate::geom::Point;
use crate::path::{Layer, Path};
use crate::quantize::{self, DEFAULT_COLORS};
use crate::raster::Raster;
use crate::smooth;
use crate::svg;

/// How the traced boundary is turned into vector geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FitMode {
    /// Keep the pixel boundary exactly, as straight lines.
    Pixel,
    /// Fit smooth cubic Béziers to the boundary.
    #[default]
    Spline,
}

/// How colour is handled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    /// One black foreground layer over a transparent background.
    Monochrome,
    /// Quantize to at most this many colours and draw each as a layer.
    Palette(usize),
}

/// Choices that steer a trace.
#[derive(Debug, Clone)]
pub struct Options {
    /// Luminance cutoff between background and foreground, used in monochrome
    /// mode.
    pub threshold: u8,
    /// How the boundary becomes geometry.
    pub mode: FitMode,
    /// Error tolerance, in pixels, for the smooth fit.
    pub tolerance: f64,
    /// How colour is handled.
    pub colors: ColorMode,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            threshold: DEFAULT_THRESHOLD,
            mode: FitMode::default(),
            tolerance: fit::DEFAULT_TOLERANCE,
            colors: ColorMode::Palette(DEFAULT_COLORS),
        }
    }
}

/// Trace a raster into an SVG document.
#[must_use]
pub fn to_svg(raster: &Raster, options: &Options) -> String {
    let layers = match options.colors {
        ColorMode::Monochrome => monochrome_layers(raster, options),
        ColorMode::Palette(count) => palette_layers(raster, options, count),
    };
    svg::document(raster.width(), raster.height(), &layers)
}

/// Trace the dark foreground as one black layer, using antialiasing to place
/// the boundary off the pixel grid.
fn monochrome_layers(raster: &Raster, options: &Options) -> Vec<Layer> {
    let coverage: Vec<f64> = raster
        .pixels()
        .iter()
        .map(|pixel| 1.0 - f64::from(binarize::luma_over_white(*pixel)) / 255.0)
        .collect();
    let level = 1.0 - f64::from(options.threshold) / 255.0;
    let paths: Vec<Path> = traced_paths(
        raster.width(),
        raster.height(),
        level,
        |x, y| sample_field(&coverage, raster.width(), raster.height(), x, y),
        options,
    )
    .into_iter()
    .map(|(path, _)| path)
    .collect();
    if paths.is_empty() {
        Vec::new()
    } else {
        vec![Layer::new([0, 0, 0], paths)]
    }
}

/// Quantize the image and trace one layer per palette entry, painted with the
/// larger regions first so small details stay on top.
fn palette_layers(raster: &Raster, options: &Options, count: usize) -> Vec<Layer> {
    let quantized = quantize::quantize(raster, count);
    let labels = quantized.labels();
    let mut layers: Vec<(Layer, f64)> = Vec::new();
    for (index, &color) in quantized.palette().iter().enumerate() {
        let label = u8::try_from(index).unwrap_or(u8::MAX);
        let traced = traced_paths(
            raster.width(),
            raster.height(),
            0.5,
            |x, y| sample_label(labels, raster.width(), raster.height(), label, x, y),
            options,
        );
        if traced.is_empty() {
            continue;
        }
        let area: f64 = traced.iter().map(|(_, area)| area).sum();
        let paths = traced.into_iter().map(|(path, _)| path).collect();
        layers.push((Layer::new(color, paths), area));
    }
    layers.sort_by(|(_, left), (_, right)| right.total_cmp(left));
    layers.into_iter().map(|(layer, _)| layer).collect()
}

/// Trace a scalar field into finished paths, each paired with its area in
/// pixels.
fn traced_paths(
    width: u32,
    height: u32,
    level: f64,
    sample: impl Fn(i64, i64) -> f64,
    options: &Options,
) -> Vec<(Path, f64)> {
    contour::trace_field(width, height, level, sample)
        .iter()
        .filter_map(|outline| {
            let path = outline_to_path(&outline.points, options);
            if path.is_empty() {
                None
            } else {
                Some((path, outline_area(&outline.points)))
            }
        })
        .collect()
}

/// Area of a closed outline by the shoelace formula.
fn outline_area(points: &[Point]) -> f64 {
    let count = points.len();
    let mut sum = 0.0;
    for index in 0..count {
        let current = points[index];
        let next = points[(index + 1) % count];
        sum += current.x * next.y - next.x * current.y;
    }
    (sum / 2.0).abs()
}

/// Read a field value at a pixel, treating anything outside as background.
fn sample_field(field: &[f64], width: u32, height: u32, x: i64, y: i64) -> f64 {
    match inside(width, height, x, y) {
        Some(index) => field[index],
        None => 0.0,
    }
}

/// Membership of one label at a pixel, treating anything outside as background.
fn sample_label(labels: &[u8], width: u32, height: u32, label: u8, x: i64, y: i64) -> f64 {
    match inside(width, height, x, y) {
        Some(index) if labels[index] == label => 1.0,
        _ => 0.0,
    }
}

/// Flat index for a pixel, or nothing when it falls outside the image.
fn inside(width: u32, height: u32, x: i64, y: i64) -> Option<usize> {
    if x < 0 || y < 0 {
        return None;
    }
    let x = usize::try_from(x).ok()?;
    let y = usize::try_from(y).ok()?;
    if x >= width as usize || y >= height as usize {
        return None;
    }
    Some(y * width as usize + x)
}

/// Turn one traced outline into a path using the chosen fit mode.
fn outline_to_path(points: &[Point], options: &Options) -> Path {
    match options.mode {
        FitMode::Pixel => Path::polyline(points),
        FitMode::Spline => {
            // The global smoother pays off on line art, where boundaries are
            // long and clean. On textured colour art it needs the segmentation
            // stage first, so palette mode keeps the traced boundary for now.
            let smoothed = if matches!(options.colors, ColorMode::Monochrome) {
                smooth::smooth_closed(points)
            } else {
                points.to_vec()
            };
            Path::cubics(&fit::fit_closed(&smoothed, options.tolerance))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ColorMode, FitMode, Options, to_svg};
    use crate::raster::Raster;

    fn monochrome() -> Options {
        Options {
            colors: ColorMode::Monochrome,
            ..Options::default()
        }
    }

    #[test]
    fn a_black_square_becomes_a_path() {
        let pixels = vec![[0, 0, 0, 255]; 4];
        let raster = Raster::new(2, 2, pixels).expect("buffer matches 2x2");
        let svg = to_svg(&raster, &monochrome());
        assert!(svg.contains("<path"));
        assert!(svg.contains("viewBox=\"0 0 2 2\""));
    }

    #[test]
    fn a_white_image_has_no_path_in_monochrome() {
        let pixels = vec![[255, 255, 255, 255]; 4];
        let raster = Raster::new(2, 2, pixels).expect("buffer matches 2x2");
        let svg = to_svg(&raster, &monochrome());
        assert!(!svg.contains("<path"));
    }

    #[test]
    fn pixel_mode_writes_lines_and_spline_mode_writes_curves() {
        let pixels = vec![[0, 0, 0, 255]; 16];
        let raster = Raster::new(4, 4, pixels).expect("buffer matches 4x4");
        let pixel = to_svg(
            &raster,
            &Options {
                mode: FitMode::Pixel,
                ..monochrome()
            },
        );
        assert!(pixel.contains('L'));
        let spline = to_svg(&raster, &monochrome());
        assert!(spline.contains('C'));
    }

    #[test]
    fn colour_mode_draws_one_layer_per_colour() {
        let mut pixels = vec![[255, 255, 255, 255]; 36];
        for y in 0..6 {
            for x in 0..3 {
                pixels[y * 6 + x] = [0, 0, 0, 255];
            }
        }
        let raster = Raster::new(6, 6, pixels).expect("buffer matches 6x6");
        let svg = to_svg(
            &raster,
            &Options {
                colors: ColorMode::Palette(2),
                ..Options::default()
            },
        );
        assert_eq!(svg.matches("<path").count(), 2);
    }

    #[test]
    fn a_lone_dark_pixel_is_kept() {
        let mut pixels = vec![[255, 255, 255, 255]; 25];
        pixels[12] = [0, 0, 0, 255];
        let raster = Raster::new(5, 5, pixels).expect("buffer matches 5x5");
        let svg = to_svg(&raster, &monochrome());
        assert!(svg.contains("<path"));
    }
}
