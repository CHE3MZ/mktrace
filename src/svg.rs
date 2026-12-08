//! Serializing traced paths into an SVG document.
//!
//! Each layer becomes one path element with the `evenodd` fill rule. That rule
//! counts nested outlines as holes without needing the contours to point in
//! opposite directions, so a colour region with another colour inside it comes
//! out right.

use std::fmt::Write as _;

use crate::geom::{Cubic, Point};
use crate::path::{Layer, Path, Segment};

/// Decimal places kept in path coordinates when the caller does not pick one.
pub const DEFAULT_PRECISION: u8 = 2;

/// Build a complete SVG document from layers in image space.
///
/// `width` and `height` set the view box, coordinates are written with
/// [`DEFAULT_PRECISION`] decimals, and the document carries an XML declaration,
/// the SVG 1.1 doctype, sizes in points, and one filled path per layer.
#[must_use]
pub fn document(width: u32, height: u32, layers: &[Layer]) -> String {
    let mut svg = String::new();
    svg.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n");
    svg.push_str(
        "<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \
         \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n",
    );
    let _ = writeln!(
        svg,
        "<svg width=\"{width}pt\" height=\"{height}pt\" viewBox=\"0 0 {width} {height}\" \
         version=\"1.1\" xmlns=\"http://www.w3.org/2000/svg\">"
    );

    for layer in layers.iter().filter(|layer| !layer.is_empty()) {
        let color = hex(layer.color);
        let _ = write!(
            svg,
            "<path fill=\"{color}\" fill-rule=\"evenodd\" opacity=\"1.00\" d=\""
        );
        svg.push_str(&path_data(&layer.paths, DEFAULT_PRECISION));
        svg.push_str("\" />\n");
    }
    svg.push_str("</svg>\n");
    svg
}

/// Format a colour as an `#rrggbb` string.
fn hex(color: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2])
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
            data.push_str(" Z");
        }
    }
    data
}

/// Write a command letter followed by one coordinate pair.
fn write_point(data: &mut String, command: char, point: Point, precision: u8) {
    let _ = write!(
        data,
        " {command} {} {}",
        number(point.x, precision),
        number(point.y, precision)
    );
}

/// Write a cubic segment as `C control1 control2 end`.
fn write_cubic(data: &mut String, cubic: Cubic, precision: u8) {
    let _ = write!(
        data,
        " C {} {} {} {} {} {}",
        number(cubic.control1.x, precision),
        number(cubic.control1.y, precision),
        number(cubic.control2.x, precision),
        number(cubic.control2.y, precision),
        number(cubic.end.x, precision),
        number(cubic.end.y, precision)
    );
}

/// Format a coordinate with a fixed number of decimals, keeping trailing zeros.
fn number(value: f64, precision: u8) -> String {
    format!("{value:.places$}", places = usize::from(precision))
}

#[cfg(test)]
mod tests {
    use super::{document, number};
    use crate::geom::{Cubic, Point};
    use crate::path::{Layer, Path};

    fn black() -> [u8; 3] {
        [0, 0, 0]
    }

    fn square() -> Path {
        Path::polyline(&[
            Point::new(0.0, 0.0),
            Point::new(1.0, 0.0),
            Point::new(1.0, 1.0),
            Point::new(0.0, 1.0),
        ])
    }

    #[test]
    fn coordinates_keep_two_decimals() {
        assert_eq!(number(3.0, 2), "3.00");
        assert_eq!(number(3.5, 2), "3.50");
        assert_eq!(number(3.25, 3), "3.250");
    }

    #[test]
    fn empty_input_still_makes_a_document() {
        let svg = document(4, 4, &[]);
        assert!(svg.starts_with("<?xml"));
        assert!(svg.contains("<svg"));
        assert!(svg.ends_with("</svg>\n"));
        assert!(!svg.contains("<path"));
    }

    #[test]
    fn a_square_becomes_one_path() {
        let svg = document(1, 1, &[Layer::new(black(), vec![square()])]);
        assert!(svg.contains("viewBox=\"0 0 1 1\""));
        assert!(svg.contains("width=\"1pt\" height=\"1pt\""));
        assert!(svg.contains(" M 0.00 0.00 L 1.00 0.00 L 1.00 1.00 L 0.00 1.00 Z"));
        assert!(svg.contains("fill=\"#000000\""));
        assert!(svg.contains("fill-rule=\"evenodd\""));
        assert!(svg.contains("opacity=\"1.00\""));
    }

    #[test]
    fn a_cubic_is_written_as_a_curve() {
        let cubic = Cubic::new(
            Point::new(0.0, 0.0),
            Point::new(1.0, 0.0),
            Point::new(1.0, 1.0),
            Point::new(0.0, 1.0),
        );
        let svg = document(1, 1, &[Layer::new(black(), vec![Path::cubics(&[cubic])])]);
        assert!(svg.contains(" M 0.00 0.00 C 1.00 0.00 1.00 1.00 0.00 1.00 Z"));
    }

    #[test]
    fn layers_are_filled_without_a_stroke() {
        let svg = document(
            1,
            1,
            &[
                Layer::new(black(), vec![square()]),
                Layer::new([255, 0, 0], vec![square()]),
            ],
        );
        assert!(svg.contains("fill=\"#000000\""));
        assert!(svg.contains("fill=\"#ff0000\""));
        assert!(!svg.contains("stroke"));
    }
}
