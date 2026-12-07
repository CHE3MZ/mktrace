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

/// Trace the level set of a scalar field into closed contours.
///
/// Samples sit at pixel centres, so a straight boundary lands back on the pixel
/// grid while corners are chamfered and antialiased edges move to their
/// sub-pixel crossing. `sample` is asked for values outside the image too, and
/// should answer with the background value there.
#[must_use]
pub fn trace_field(
    width: u32,
    height: u32,
    level: f64,
    sample: impl Fn(i64, i64) -> f64,
) -> Vec<Contour> {
    let width = i64::from(width);
    let height = i64::from(height);
    let mut segments: Vec<(Point, Point)> = Vec::new();
    for cy in -1..height {
        for cx in -1..width {
            let corners = [
                sample(cx, cy),
                sample(cx + 1, cy),
                sample(cx + 1, cy + 1),
                sample(cx, cy + 1),
            ];
            collect_cell(&mut segments, cx, cy, corners, level);
        }
    }
    chain_segments(&segments)
}

/// Emit the segments of one marching-squares cell.
#[allow(clippy::cast_precision_loss)]
fn collect_cell(
    segments: &mut Vec<(Point, Point)>,
    cx: i64,
    cy: i64,
    corners: [f64; 4],
    level: f64,
) {
    let center =
        |ox: i64, oy: i64| Point::new(cx as f64 + ox as f64 + 0.5, cy as f64 + oy as f64 + 0.5);
    let (a, b, c, d) = (corners[0], corners[1], corners[2], corners[3]);
    let (pa, pb, pc, pd) = (center(0, 0), center(1, 0), center(1, 1), center(0, 1));

    let crossings = [
        crossing(pa, a, pb, b, level),
        crossing(pb, b, pc, c, level),
        crossing(pd, d, pc, c, level),
        crossing(pa, a, pd, d, level),
    ];
    let present: Vec<Point> = crossings.into_iter().flatten().collect();

    match present.len() {
        2 => segments.push((present[0], present[1])),
        4 => {
            // A saddle: keep the two on-corners apart, which is the choice
            // that lets complementary masks share the same boundary.
            if a > level {
                segments.push((present[0], present[3]));
                segments.push((present[1], present[2]));
            } else {
                segments.push((present[0], present[1]));
                segments.push((present[3], present[2]));
            }
        }
        _ => {}
    }
}

/// Intersection of the segment between two samples with the level, if any.
fn crossing(from: Point, from_value: f64, to: Point, to_value: f64, level: f64) -> Option<Point> {
    if (from_value > level) == (to_value > level) {
        return None;
    }
    let denominator = to_value - from_value;
    if denominator.abs() < f64::EPSILON {
        return None;
    }
    let t = (level - from_value) / denominator;
    Some(Point::new(
        from.x + t * (to.x - from.x),
        from.y + t * (to.y - from.y),
    ))
}

/// Join undirected segments into closed contours.
fn chain_segments(segments: &[(Point, Point)]) -> Vec<Contour> {
    let mut adjacency: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (index, (start, end)) in segments.iter().enumerate() {
        adjacency.entry(point_key(*start)).or_default().push(index);
        adjacency.entry(point_key(*end)).or_default().push(index);
    }

    let mut used = vec![false; segments.len()];
    let mut contours = Vec::new();
    for start in 0..segments.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let (first, second) = segments[start];
        let mut path = vec![first, second];
        let mut current = second;
        let mut closed = false;

        while let Some(&next) = adjacency
            .get(&point_key(current))
            .and_then(|list| list.iter().find(|&&index| !used[index]))
        {
            used[next] = true;
            let (from, to) = segments[next];
            let step = if point_key(from) == point_key(current) {
                to
            } else {
                from
            };
            if point_key(step) == point_key(first) {
                closed = true;
                break;
            }
            path.push(step);
            current = step;
        }

        if closed && path.len() >= 3 {
            remove_collinear(&mut path);
            if path.len() >= 3 {
                contours.push(Contour { points: path });
            }
        }
    }
    contours
}

/// Rounded key for matching shared crossing points.
#[allow(clippy::cast_possible_truncation)]
fn point_key(point: Point) -> (i64, i64) {
    (
        (point.x * 1_000_000.0).round() as i64,
        (point.y * 1_000_000.0).round() as i64,
    )
}

#[cfg(test)]
mod tests {
    use super::{trace, trace_field};
    use crate::geom::Point;
    use crate::mask::Mask;

    fn mask(width: u32, height: u32, on: &[(u32, u32)]) -> Mask {
        let mut cells = vec![false; (width * height) as usize];
        for &(x, y) in on {
            cells[(y * width + x) as usize] = true;
        }
        Mask::new(width, height, cells).expect("cells match the dimensions")
    }

    fn sample(field: &[f64], width: u32, height: u32, x: i64, y: i64) -> f64 {
        if x < 0 || y < 0 {
            return 0.0;
        }
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
            return 0.0;
        };
        if x >= width as usize || y >= height as usize {
            return 0.0;
        }
        field[y * width as usize + x]
    }

    fn area(points: &[Point]) -> f64 {
        let count = points.len();
        let mut sum = 0.0;
        for index in 0..count {
            let current = points[index];
            let next = points[(index + 1) % count];
            sum += current.x * next.y - next.x * current.y;
        }
        (sum / 2.0).abs()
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

    #[test]
    fn field_traces_a_solid_block() {
        let (width, height) = (4_u32, 4_u32);
        let mut field = vec![0.0; (width * height) as usize];
        for index in 0..width * height {
            let (x, y) = (index % width, index / width);
            if (1..3).contains(&x) && (1..3).contains(&y) {
                field[(y * width + x) as usize] = 1.0;
            }
        }
        let contours = trace_field(width, height, 0.5, |x, y| {
            sample(&field, width, height, x, y)
        });
        assert_eq!(contours.len(), 1);
        let measured = area(&contours[0].points);
        assert!(measured > 3.0 && measured < 4.1, "area {measured}");
    }

    #[test]
    fn field_straight_edges_land_on_the_grid() {
        let (width, height) = (4_u32, 3_u32);
        let mut field = vec![0.0; (width * height) as usize];
        for index in 0..width * height {
            let (x, y) = (index % width, index / width);
            if (1..3).contains(&x) {
                field[(y * width + x) as usize] = 1.0;
            }
        }
        let contours = trace_field(width, height, 0.5, |x, y| {
            sample(&field, width, height, x, y)
        });
        assert_eq!(contours.len(), 1);
        let min_x = contours[0]
            .points
            .iter()
            .map(|point| point.x)
            .fold(f64::INFINITY, f64::min);
        let max_x = contours[0]
            .points
            .iter()
            .map(|point| point.x)
            .fold(f64::NEG_INFINITY, f64::max);
        assert!((min_x - 1.0).abs() < 0.01, "min x {min_x}");
        assert!((max_x - 3.0).abs() < 0.01, "max x {max_x}");
    }

    #[test]
    fn field_partial_coverage_moves_off_the_grid() {
        let field = vec![0.0, 0.25, 1.0];
        let contours = trace_field(3, 1, 0.5, |x, y| sample(&field, 3, 1, x, y));
        assert_eq!(contours.len(), 1);
        let min_x = contours[0]
            .points
            .iter()
            .map(|point| point.x)
            .fold(f64::INFINITY, f64::min);
        assert!(
            (min_x - 11.0 / 6.0).abs() < 0.05,
            "boundary should sit at about 1.83, got {min_x}"
        );
    }
}
