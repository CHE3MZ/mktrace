//! Tracing the boundary between foreground and background into closed outlines.
//!
//! Each foreground pixel is treated as a unit square. The boundary between the
//! union of those squares and the background is then walked as a set of directed
//! edges, with the foreground kept on a fixed side. That keeps outer outlines
//! and hole outlines turning in opposite directions, which is what the SVG
//! fill rules expect.
//!
//! This is the pixel-domain step before any curve fitting. It is deliberately
//! literal: the outline hugs the pixel grid, and smoothing happens later.

use std::collections::HashMap;

use crate::geom::Point;
use crate::mask::Mask;

/// A closed outline. Points are listed in order and the first point is not
/// repeated at the end.
#[derive(Debug, Clone, PartialEq)]
pub struct Contour {
    /// Vertices of the outline.
    pub points: Vec<Point>,
}

type Vertex = (i32, i32);
type Edge = (Vertex, Vertex);

/// Trace the foreground boundary into closed contours.
///
/// Every connected foreground region yields one contour for its outer edge and
/// one contour for each hole inside it. Points that fall on a straight line are
/// dropped so that only corners remain.
#[must_use]
pub fn trace(mask: &Mask) -> Vec<Contour> {
    let edges = collect_edges(mask);
    stitch_loops(&edges)
}

/// Collect the directed boundary edges of every foreground pixel.
fn collect_edges(mask: &Mask) -> Vec<Edge> {
    let Ok(width) = i32::try_from(mask.width()) else {
        return Vec::new();
    };
    let Ok(height) = i32::try_from(mask.height()) else {
        return Vec::new();
    };

    let mut edges = Vec::new();
    for y in 0..height {
        for x in 0..width {
            if !mask.get(i64::from(x), i64::from(y)) {
                continue;
            }
            let is_background = |dx: i32, dy: i32| {
                !mask.get(i64::from(x) + i64::from(dx), i64::from(y) + i64::from(dy))
            };
            if is_background(0, -1) {
                edges.push(((x, y), (x + 1, y)));
            }
            if is_background(1, 0) {
                edges.push(((x + 1, y), (x + 1, y + 1)));
            }
            if is_background(0, 1) {
                edges.push(((x + 1, y + 1), (x, y + 1)));
            }
            if is_background(-1, 0) {
                edges.push(((x, y + 1), (x, y)));
            }
        }
    }
    edges
}

/// Follow the directed edges into closed loops.
fn stitch_loops(edges: &[Edge]) -> Vec<Contour> {
    let mut outgoing: HashMap<Vertex, Vec<usize>> = HashMap::new();
    for (index, edge) in edges.iter().enumerate() {
        outgoing.entry(edge.0).or_default().push(index);
    }

    let mut used = vec![false; edges.len()];
    let mut contours = Vec::new();

    for start in 0..edges.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let origin = edges[start].0;
        let mut path = vec![origin];
        let (mut from, mut to) = edges[start];

        loop {
            path.push(to);
            if to == origin {
                break;
            }
            let incoming = (to.0 - from.0, to.1 - from.1);
            let Some(next) = next_edge(&outgoing, &used, edges, to, incoming) else {
                break;
            };
            used[next] = true;
            from = to;
            to = edges[next].1;
        }

        if path.len() >= 4 && path.first() == path.last() {
            path.pop();
            let mut points: Vec<Point> = path
                .iter()
                .map(|vertex| Point::new(f64::from(vertex.0), f64::from(vertex.1)))
                .collect();
            remove_collinear(&mut points);
            if points.len() >= 3 {
                contours.push(Contour { points });
            }
        }
    }

    contours
}

/// Pick the unused edge that leaves `vertex`, preferring a right turn so that
/// diagonal touches stay resolved the same way every time.
fn next_edge(
    outgoing: &HashMap<Vertex, Vec<usize>>,
    used: &[bool],
    edges: &[Edge],
    vertex: Vertex,
    incoming: (i32, i32),
) -> Option<usize> {
    let candidates = outgoing.get(&vertex)?;
    for direction in turn_order(incoming) {
        for &index in candidates {
            if used[index] {
                continue;
            }
            let (from, to) = edges[index];
            if (to.0 - from.0, to.1 - from.1) == direction {
                return Some(index);
            }
        }
    }
    None
}

/// Candidate travel directions in the order we prefer them: sharpest right
/// turn first, then straight, then left, then a full reversal.
fn turn_order(incoming: (i32, i32)) -> [(i32, i32); 4] {
    let (dx, dy) = incoming;
    let clockwise = (-dy, dx);
    let counter = (dy, -dx);
    let reverse = (-dx, -dy);
    [clockwise, incoming, counter, reverse]
}

/// Drop vertices that sit on a straight line between their neighbours.
fn remove_collinear(points: &mut Vec<Point>) {
    let count = points.len();
    if count < 3 {
        return;
    }
    let mut kept = Vec::with_capacity(count);
    for index in 0..count {
        let previous = points[(index + count - 1) % count];
        let current = points[index];
        let next = points[(index + 1) % count];
        let cross = (current.x - previous.x) * (next.y - current.y)
            - (current.y - previous.y) * (next.x - current.x);
        if cross.abs() > f64::EPSILON {
            kept.push(current);
        }
    }
    *points = kept;
}

#[cfg(test)]
mod tests {
    use super::trace;
    use crate::mask::Mask;

    fn mask(width: u32, height: u32, on: &[(u32, u32)]) -> Mask {
        let mut cells = vec![false; (width * height) as usize];
        for &(x, y) in on {
            cells[(y * width + x) as usize] = true;
        }
        Mask::new(width, height, cells).expect("cells match the dimensions")
    }

    #[test]
    fn empty_mask_has_no_contours() {
        assert_eq!(trace(&mask(4, 4, &[])).len(), 0);
    }

    #[test]
    fn single_pixel_is_one_square() {
        let contours = trace(&mask(1, 1, &[(0, 0)]));
        assert_eq!(contours.len(), 1);
        assert_eq!(contours[0].points.len(), 4);
    }

    #[test]
    fn solid_two_by_two_is_one_square() {
        let contours = trace(&mask(2, 2, &[(0, 0), (1, 0), (0, 1), (1, 1)]));
        assert_eq!(contours.len(), 1);
        assert_eq!(contours[0].points.len(), 4);
    }

    #[test]
    fn a_hole_adds_a_second_contour() {
        let ring = [
            (0, 0),
            (1, 0),
            (2, 0),
            (0, 1),
            (2, 1),
            (0, 2),
            (1, 2),
            (2, 2),
        ];
        let contours = trace(&mask(3, 3, &ring));
        assert_eq!(contours.len(), 2);
    }

    #[test]
    fn collinear_points_are_dropped() {
        // A two pixel wide rectangle has six grid corners and should reduce
        // to the four real corners.
        let row = [(0, 0), (1, 0), (2, 0)];
        let contours = trace(&mask(3, 1, &row));
        assert_eq!(contours.len(), 1);
        assert_eq!(contours[0].points.len(), 4);
    }
}
