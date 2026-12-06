//! The end-to-end trace, from a decoded raster to an SVG document.

use crate::binarize::{self, DEFAULT_THRESHOLD};
use crate::contour;
use crate::fit;
use crate::path::Path;
use crate::raster::Raster;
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

/// Choices that steer a trace.
#[derive(Debug, Clone)]
pub struct Options {
    /// Luminance cutoff between background and foreground.
    ///
    /// Pixels strictly darker than this value become foreground.
    pub threshold: u8,
    /// How the boundary becomes geometry.
    pub mode: FitMode,
    /// Error tolerance, in pixels, for the smooth fit.
    pub tolerance: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            threshold: DEFAULT_THRESHOLD,
            mode: FitMode::default(),
            tolerance: fit::DEFAULT_TOLERANCE,
        }
    }
}

/// Trace a raster into an SVG document.
///
/// The current pipeline thresholds the image and traces the foreground
/// boundary. Colour layers come later.
#[must_use]
pub fn to_svg(raster: &Raster, options: &Options) -> String {
    let mask = binarize::binarize(raster, options.threshold);
    let contours = contour::trace(&mask);
    let paths: Vec<Path> = contours
        .iter()
        .map(|outline| outline_to_path(&outline.points, options))
        .filter(|path| !path.is_empty())
        .collect();
    svg::document(raster.width(), raster.height(), &paths)
}

/// Turn one traced outline into a path using the chosen fit mode.
fn outline_to_path(points: &[crate::geom::Point], options: &Options) -> Path {
    match options.mode {
        FitMode::Pixel => Path::polyline(points),
        FitMode::Spline => Path::cubics(&fit::fit_closed(points, options.tolerance)),
    }
}

#[cfg(test)]
mod tests {
    use super::{FitMode, Options, to_svg};
    use crate::raster::Raster;

    #[test]
    fn a_black_square_becomes_a_path() {
        let pixels = vec![[0, 0, 0, 255]; 4];
        let raster = Raster::new(2, 2, pixels).expect("buffer matches 2x2");
        let svg = to_svg(&raster, &Options::default());
        assert!(svg.contains("<path"));
        assert!(svg.contains("viewBox=\"0 0 2 2\""));
    }

    #[test]
    fn a_white_image_has_no_path() {
        let pixels = vec![[255, 255, 255, 255]; 4];
        let raster = Raster::new(2, 2, pixels).expect("buffer matches 2x2");
        let svg = to_svg(&raster, &Options::default());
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
                ..Options::default()
            },
        );
        assert!(pixel.contains('L'));
        let spline = to_svg(&raster, &Options::default());
        assert!(spline.contains('C'));
    }
}
