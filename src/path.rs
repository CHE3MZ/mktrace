//! A vector path made of straight and cubic segments.
//!
//! Both tracers speak this shape: the pixel tracer fills a path with line
//! segments, the curve fitter fills it with cubics. The SVG writer only has to
//! know this type.

use crate::geom::{Cubic, Point};

/// One step of a path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segment {
    /// Straight line to the destination.
    Line(Point),
    /// Cubic curve to the destination.
    Cubic(Cubic),
}

/// A path that starts at a point and may close back onto it.
#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    /// Point the path starts at.
    pub start: Point,
    /// Segments that follow the start point.
    pub segments: Vec<Segment>,
    /// Whether the path closes back to the start.
    pub closed: bool,
}

/// A group of paths that share one fill colour.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    /// Fill colour, as 8-bit `RGB`.
    pub color: [u8; 3],
    /// Paths drawn with that colour.
    pub paths: Vec<Path>,
}

impl Layer {
    /// Group paths under a fill colour.
    #[must_use]
    pub const fn new(color: [u8; 3], paths: Vec<Path>) -> Self {
        Self { color, paths }
    }

    /// Whether the layer has any path to draw.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.paths.iter().all(Path::is_empty)
    }
}

impl Path {
    /// Build a closed outline from a polygon's points.
    #[must_use]
    pub fn polyline(points: &[Point]) -> Self {
        let Some((&start, rest)) = points.split_first() else {
            return Self::empty();
        };
        Self {
            start,
            segments: rest.iter().map(|point| Segment::Line(*point)).collect(),
            closed: true,
        }
    }

    /// Build a closed outline from a chain of cubics.
    #[must_use]
    pub fn cubics(chain: &[Cubic]) -> Self {
        let Some(&first) = chain.first() else {
            return Self::empty();
        };
        Self {
            start: first.start,
            segments: chain.iter().map(|cubic| Segment::Cubic(*cubic)).collect(),
            closed: true,
        }
    }

    /// An empty path that draws nothing.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            start: Point::new(0.0, 0.0),
            segments: Vec::new(),
            closed: false,
        }
    }

    /// Whether the path has anything to draw.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }
}
