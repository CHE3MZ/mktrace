//! The end-to-end trace, from a decoded raster to an SVG document.

use crate::binarize::{self, DEFAULT_THRESHOLD};
use crate::contour;
use crate::path::Path;
use crate::raster::Raster;
use crate::svg;

/// Choices that steer a trace.
#[derive(Debug, Clone)]
pub struct Options {
    /// Luminance cutoff between background and foreground.
    ///
    /// Pixels strictly darker than this value become foreground.
    pub threshold: u8,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            threshold: DEFAULT_THRESHOLD,
        }
    }
}

/// Trace a raster into an SVG document.
///
/// The current pipeline thresholds the image and traces the foreground
/// boundary as straight lines. Colour layers and curve fitting come later.
#[must_use]
pub fn to_svg(raster: &Raster, options: &Options) -> String {
    let mask = binarize::binarize(raster, options.threshold);
    let contours = contour::trace(&mask);
    let paths: Vec<Path> = contours
        .iter()
        .map(|outline| Path::polyline(&outline.points))
        .collect();
    svg::document(raster.width(), raster.height(), &paths)
}

#[cfg(test)]
mod tests {
    use super::{Options, to_svg};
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
}
