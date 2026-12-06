//! Serializing traced paths into an SVG document.
//!
//! For the first tracer every foreground shape shares one black fill, so the
//! whole image becomes a single path with the `evenodd` fill rule. That rule
//! counts nested outlines as holes without needing the contours to point in
//! opposite directions.

use std::fmt::Write as _;

use crate::geom::{Cubic, Point};
use crate::path::{Path, Segment};

/// Decimal places kept in path coordinates when the caller does not pick one.
pub const DEFAULT_PRECISION: u8 = 2;

/// Build a complete SVG document from paths in image space.
///
/// `width` and `height` set the view box, and coordinates are written with
/// [`DEFAULT_PRECISION`] decimals. Trailing zeros are trimmed.
#[must_use]
pub fn document(width: u32, height: u32, paths: &[Path]) -> String {
    let mut svg = String::new();
    svg.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\"");
    let _ = write!(
        svg,
        " width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">"
    );
    let has_content = paths.iter().any(|path| !path.is_empty());
    if has_content {
        svg.push_str("<path fill=\"#000000\" fill-rule=\"evenodd\" d=\"");
        svg.push_str(&path_data(paths, DEFAULT_PRECISION));
        svg.push_str("\"/>");
    }
    svg.push_str("</svg>");
    svg
}

/// Join every path into a single SVG path element body.
fn path_data(paths: &[Path], precision: u8) -> String {
    let mut data = String::new();
    for path in paths {
        if path.is_empty() {
            continue;
        }
        write_point(&mut data, 'M', path.start, precision);
        for segment in &path.segments {
            match segment {
                Segment::Line(point) => write_point(&mut data, 'L', *point, precision),
                Segment::Cubic(cubic) => write_cubic(&mut data, *cubic, precision),
            }
        }
        if path.closed {
            data.push('Z');
        }
    }
    data
}

/// Write a command letter followed by one coordinate pair.
fn write_point(data: &mut String, command: char, point: Point, precision: u8) {
    let _ = write!(
        data,
        "{command}{} {}",
        number(point.x, precision),
        number(point.y, precision)
    );
}

/// Write a cubic segment as `C control1 control2 end`.
fn write_cubic(data: &mut String, cubic: Cubic, precision: u8) {
    let _ = write!(
        data,
        "C{} {} {} {} {} {}",
        number(cubic.control1.x, precision),
        number(cubic.control1.y, precision),
        number(cubic.control2.x, precision),
        number(cubic.control2.y, precision),
        number(cubic.end.x, precision),
        number(cubic.end.y, precision)
    );
}

/// Format a coordinate, trimming trailing zeros so whole numbers stay short.
fn number(value: f64, precision: u8) -> String {
    let mut text = format!("{value:.places$}", places = usize::from(precision));
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::{document, number};
    use crate::geom::{Cubic, Point};
    use crate::path::Path;

    fn square() -> Path {
        Path::polyline(&[
            Point::new(0.0, 0.0),
            Point::new(1.0, 0.0),
            Point::new(1.0, 1.0),
            Point::new(0.0, 1.0),
        ])
    }

    #[test]
    fn whole_numbers_lose_their_decimals() {
        assert_eq!(number(3.0, 2), "3");
        assert_eq!(number(3.5, 2), "3.5");
        assert_eq!(number(3.25, 3), "3.25");
    }

    #[test]
    fn empty_input_still_makes_a_document() {
        let svg = document(4, 4, &[]);
        assert!(svg.starts_with("<svg"));
        assert!(svg.ends_with("</svg>"));
        assert!(!svg.contains("<path"));
    }

    #[test]
    fn a_square_becomes_one_path() {
        let svg = document(1, 1, &[square()]);
        assert!(svg.contains("viewBox=\"0 0 1 1\""));
        assert!(svg.contains("M0 0L1 0L1 1L0 1Z"));
        assert!(svg.contains("fill-rule=\"evenodd\""));
    }

    #[test]
    fn a_cubic_is_written_as_a_curve() {
        let cubic = Cubic::new(
            Point::new(0.0, 0.0),
            Point::new(1.0, 0.0),
            Point::new(1.0, 1.0),
            Point::new(0.0, 1.0),
        );
        let svg = document(1, 1, &[Path::cubics(&[cubic])]);
        assert!(svg.contains("M0 0C1 0 1 1 0 1Z"));
    }
}
