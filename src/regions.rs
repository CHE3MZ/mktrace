//! Vectorising a labelled image with shared boundaries.
//!
//! Each boundary between two regions is traced and fitted once, then reused by
//! both regions. Neighbouring outlines therefore share the exact same curves,
//! which removes the hairline gaps that appear when every region is fitted on
//! its own.

use std::collections::{HashMap, HashSet};

use crate::fit;
use crate::geom::{Cubic, Point};
use crate::path::{Layer, Path};
use crate::smooth;

/// A lattice corner, in pixel units.
type Vertex = (i32, i32);

/// A region label.
type Label = u8;

/// One boundary edge: the region it belongs to and the two corners it spans.
struct Edge {
    label: Label,
    from: Vertex,
    to: Vertex,
}

/// Vectorise a label map into one layer per label, largest first.
#[must_use]
pub fn vectorize(
    width: u32,
    height: u32,
    labels: &[u8],
    palette: &[[u8; 3]],
    tolerance: f64,
) -> Vec<Layer> {
    let loops = crack_loops(width, height, labels);
    let junctions = junction_vertices(width, height, labels);
    let mut cache: HashMap<Vec<Vertex>, Vec<Cubic>> = HashMap::new();
    let mut grouped: HashMap<Label, Vec<(Path, f64)>> = HashMap::new();
    for (label, points) in loops {
        let area = loop_area(&points);
        if area <= f64::EPSILON {
            continue;
        }
        let path = assemble_loop(&points, &junctions, tolerance, &mut cache);
        if !path.is_empty() {
            grouped.entry(label).or_default().push((path, area));
        }
    }
    let mut layers: Vec<(Layer, f64)> = grouped
        .into_iter()
        .map(|(label, entries)| {
            let total: f64 = entries.iter().map(|(_, area)| area).sum();
            let paths = entries.into_iter().map(|(path, _)| path).collect();
            let color = palette
                .get(usize::from(label))
                .copied()
                .unwrap_or([0, 0, 0]);
            (Layer::new(color, paths), total)
        })
        .collect();
    layers.sort_by(|(_, left), (_, right)| right.total_cmp(left));
    layers.into_iter().map(|(layer, _)| layer).collect()
}

/// Collect the oriented boundary edges of every region.
#[allow(
    clippy::cast_possible_wrap,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn crack_loops(width: u32, height: u32, labels: &[u8]) -> Vec<(Label, Vec<Vertex>)> {
    let wide = width as i32;
    let tall = height as i32;
    let label_at = |x: i32, y: i32| -> Option<Label> {
        if x < 0 || y < 0 || x >= wide || y >= tall {
            None
        } else {
            Some(labels[y as usize * width as usize + x as usize])
        }
    };
    let mut edges: Vec<Edge> = Vec::new();
    for y in 0..tall {
        for x in 0..wide {
            let here = label_at(x, y).expect("cell is inside the image");
            if label_at(x, y - 1) != Some(here) {
                edges.push(Edge {
                    label: here,
                    from: (x, y),
                    to: (x + 1, y),
                });
            }
            if label_at(x + 1, y) != Some(here) {
                edges.push(Edge {
                    label: here,
                    from: (x + 1, y),
                    to: (x + 1, y + 1),
                });
            }
            if label_at(x, y + 1) != Some(here) {
                edges.push(Edge {
                    label: here,
                    from: (x + 1, y + 1),
                    to: (x, y + 1),
                });
            }
            if label_at(x - 1, y) != Some(here) {
                edges.push(Edge {
                    label: here,
                    from: (x, y + 1),
                    to: (x, y),
                });
            }
        }
    }
    stitch(&edges)
}

/// Chain directed edges of each label into closed loops.
fn stitch(edges: &[Edge]) -> Vec<(Label, Vec<Vertex>)> {
    let mut outgoing: HashMap<Vertex, Vec<usize>> = HashMap::new();
    for (index, edge) in edges.iter().enumerate() {
        outgoing.entry(edge.from).or_default().push(index);
    }
    let mut used = vec![false; edges.len()];
    let mut loops = Vec::new();
    for start in 0..edges.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let label = edges[start].label;
        let origin = edges[start].from;
        let mut path = vec![origin];
        let (mut from, mut to) = (edges[start].from, edges[start].to);
        loop {
            path.push(to);
            if to == origin {
                break;
            }
            let incoming = (to.0 - from.0, to.1 - from.1);
            match pick_next(&outgoing, edges, &used, to, incoming, label) {
                Some(next) => {
                    used[next] = true;
                    from = to;
                    to = edges[next].to;
                }
                None => break,
            }
        }
        if path.len() >= 4 && path.first() == path.last() {
            path.pop();
            if path.len() >= 3 {
                loops.push((label, path));
            }
        }
    }
    loops
}

/// Pick the next unused edge of `label` leaving `vertex`, preferring a right
/// turn so diagonal touches resolve the same way every time.
fn pick_next(
    outgoing: &HashMap<Vertex, Vec<usize>>,
    edges: &[Edge],
    used: &[bool],
    vertex: Vertex,
    incoming: (i32, i32),
    label: Label,
) -> Option<usize> {
    let candidates = outgoing.get(&vertex)?;
    let (dx, dy) = incoming;
    let clockwise = (-dy, dx);
    let counter = (dy, -dx);
    let reverse = (-dx, -dy);
    for direction in [clockwise, incoming, counter, reverse] {
        for &index in candidates {
            if used[index] || edges[index].label != label {
                continue;
            }
            let (from, to) = (edges[index].from, edges[index].to);
            if (to.0 - from.0, to.1 - from.1) == direction {
                return Some(index);
            }
        }
    }
    None
}

/// Lattice corners where the boundary branches, i.e. not a plain pass-through.
#[allow(
    clippy::cast_possible_wrap,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn junction_vertices(width: u32, height: u32, labels: &[u8]) -> HashSet<Vertex> {
    let wide = width as i32;
    let tall = height as i32;
    let label_at = |x: i32, y: i32| -> Option<Label> {
        if x < 0 || y < 0 || x >= wide || y >= tall {
            None
        } else {
            Some(labels[y as usize * width as usize + x as usize])
        }
    };
    let mut degree: HashMap<Vertex, u32> = HashMap::new();
    let mut seen: HashSet<(Vertex, Vertex)> = HashSet::new();
    let mut add = |a: Vertex, b: Vertex| {
        let key = if a <= b { (a, b) } else { (b, a) };
        if seen.insert(key) {
            *degree.entry(a).or_insert(0) += 1;
            *degree.entry(b).or_insert(0) += 1;
        }
    };
    for y in 0..tall {
        for x in 0..wide {
            let here = label_at(x, y).expect("cell is inside the image");
            if label_at(x, y - 1) != Some(here) {
                add((x, y), (x + 1, y));
            }
            if label_at(x + 1, y) != Some(here) {
                add((x + 1, y), (x + 1, y + 1));
            }
            if label_at(x, y + 1) != Some(here) {
                add((x + 1, y + 1), (x, y + 1));
            }
            if label_at(x - 1, y) != Some(here) {
                add((x, y + 1), (x, y));
            }
        }
    }
    degree
        .into_iter()
        .filter(|(_, count)| *count != 2)
        .map(|(vertex, _)| vertex)
        .collect()
}

/// Build one region's path from boundary arcs, fitting each arc only once.
fn assemble_loop(
    points: &[Vertex],
    junctions: &HashSet<Vertex>,
    tolerance: f64,
    cache: &mut HashMap<Vec<Vertex>, Vec<Cubic>>,
) -> Path {
    let count = points.len();
    let splits: Vec<usize> = (0..count)
        .filter(|&index| junctions.contains(&points[index]))
        .collect();
    if splits.is_empty() {
        let forward = points.to_vec();
        let backward = reverse_vertices(&forward);
        let (key, reversed) = if forward <= backward {
            (forward, false)
        } else {
            (backward, true)
        };
        let cubics = cache.entry(key.clone()).or_insert_with(|| {
            let smoothed = smooth::smooth_closed(&to_points(&key));
            fit::fit_closed(&smoothed, tolerance)
        });
        let chain = if reversed {
            reverse_chain(cubics)
        } else {
            cubics.clone()
        };
        return Path::cubics(&chain);
    }
    let mut chain: Vec<Cubic> = Vec::new();
    for position in 0..splits.len() {
        let start = splits[position];
        let end = splits[(position + 1) % splits.len()];
        let mut arc = Vec::new();
        let mut index = start;
        loop {
            arc.push(points[index]);
            if index == end {
                break;
            }
            index = (index + 1) % count;
        }
        if arc.len() < 2 {
            continue;
        }
        let backward = reverse_vertices(&arc);
        let (key, reversed) = if arc <= backward {
            (arc, false)
        } else {
            (backward, true)
        };
        let cubics = cache
            .entry(key.clone())
            .or_insert_with(|| fit_arc(&key, tolerance));
        if reversed {
            chain.extend(reverse_chain(cubics));
        } else {
            chain.extend(cubics.iter().copied());
        }
    }
    Path::cubics(&chain)
}

/// Fit one open arc.
fn fit_arc(arc: &[Vertex], tolerance: f64) -> Vec<Cubic> {
    let points = to_points(arc);
    let smoothed = smooth::smooth_open(&points);
    fit::fit_open(&smoothed, tolerance)
}

/// Reverse a chain of cubics so it runs the other way.
fn reverse_chain(cubics: &[Cubic]) -> Vec<Cubic> {
    cubics
        .iter()
        .rev()
        .map(|cubic| Cubic::new(cubic.end, cubic.control2, cubic.control1, cubic.start))
        .collect()
}

/// The reversed copy of a vertex list.
fn reverse_vertices(points: &[Vertex]) -> Vec<Vertex> {
    points.iter().rev().copied().collect()
}

/// Convert lattice corners to points.
fn to_points(points: &[Vertex]) -> Vec<Point> {
    points
        .iter()
        .map(|&(x, y)| Point::new(f64::from(x), f64::from(y)))
        .collect()
}

/// Area of a closed lattice polygon by the shoelace formula.
fn loop_area(points: &[Vertex]) -> f64 {
    let count = points.len();
    let mut sum = 0.0;
    for index in 0..count {
        let (x1, y1) = points[index];
        let (x2, y2) = points[(index + 1) % count];
        sum += f64::from(x1) * f64::from(y2) - f64::from(x2) * f64::from(y1);
    }
    (sum / 2.0).abs()
}

#[cfg(test)]
mod tests {
    use super::vectorize;
    use crate::path::Segment;

    fn segmented(width: u32, height: u32, split: u32) -> Vec<u8> {
        let mut labels = vec![0; (width * height) as usize];
        for y in 0..height {
            for x in 0..width {
                labels[(y * width + x) as usize] = u8::from(x >= split);
            }
        }
        labels
    }

    #[test]
    fn two_regions_produce_two_layers() {
        let labels = segmented(4, 4, 2);
        let palette = [[0, 0, 0], [255, 255, 255]];
        let layers = vectorize(4, 4, &labels, &palette, 1.0);
        assert_eq!(layers.len(), 2);
    }

    #[test]
    #[allow(clippy::float_cmp, clippy::cast_possible_truncation)]
    fn shared_boundary_uses_the_same_curve_on_both_sides() {
        use std::collections::BTreeSet;
        let labels = segmented(4, 4, 2);
        let palette = [[0, 0, 0], [255, 255, 255]];
        let layers = vectorize(4, 4, &labels, &palette, 1.0);
        assert_eq!(layers.len(), 2);

        // The vertical seam is x = 2. Each side should carry the same seam
        // cubic, so the two regions meet exactly.
        let point = |x: f64, y: f64| {
            [
                (x * 1_000_000.0).round() as i64,
                (y * 1_000_000.0).round() as i64,
            ]
        };
        let key = |cubic: &crate::geom::Cubic| -> Vec<i64> {
            let forward = [
                point(cubic.start.x, cubic.start.y),
                point(cubic.control1.x, cubic.control1.y),
                point(cubic.control2.x, cubic.control2.y),
                point(cubic.end.x, cubic.end.y),
            ]
            .concat();
            let backward = [
                point(cubic.end.x, cubic.end.y),
                point(cubic.control2.x, cubic.control2.y),
                point(cubic.control1.x, cubic.control1.y),
                point(cubic.start.x, cubic.start.y),
            ]
            .concat();
            if forward <= backward {
                forward
            } else {
                backward
            }
        };
        let mut shared: BTreeSet<BTreeSet<Vec<i64>>> = BTreeSet::new();
        for layer in &layers {
            let seams: BTreeSet<Vec<i64>> = layer
                .paths
                .iter()
                .flat_map(|path| path.segments.iter())
                .filter_map(|segment| match segment {
                    Segment::Cubic(cubic)
                        if cubic.start.x == 2.0
                            && cubic.end.x == 2.0
                            && cubic.control1.x == 2.0
                            && cubic.control2.x == 2.0 =>
                    {
                        Some(key(cubic))
                    }
                    _ => None,
                })
                .collect();
            assert!(
                !seams.is_empty(),
                "a region is missing its half of the seam"
            );
            shared.insert(seams);
        }
        assert_eq!(shared.len(), 1, "the two sides fit the seam differently");
    }

    #[test]
    fn a_single_region_is_one_closed_path() {
        let labels = vec![0u8; 9];
        let palette = [[10, 20, 30]];
        let layers = vectorize(3, 3, &labels, &palette, 1.0);
        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0].paths.len(), 1);
    }
}
