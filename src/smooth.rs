//! Global contour smoothing.
//!
//! After marching squares the boundary follows the pixel staircase. This stage
//! relaxes that polygon into a smooth curve while keeping it close to the traced
//! edge, so a later Bézier fit stays clean instead of following the jitter or
//! blurring the shape.
//!
//! The energy has four parts. Each node pays a data term that anchors it to its
//! traced position, a quadratic (curvature) prior that keeps the solve well
//! conditioned, an angular prior that penalises the turn between the incoming and
//! outgoing directions, and a length term that evens out node spacing. The three
//! phases raise the angular weight and lower the length weight in turn. Nodes are
//! resampled to even spacing first, and sharp turns are pinned so they survive
//! the relaxation.

use crate::geom::Point;

/// Distance, in pixels, between resampled nodes.
pub const NODE_SPACING: f64 = 1.0;

/// Turn cosine below which a node is treated as a corner. `0.6` is about a 53
/// degree turn.
pub const CORNER_COSINE: f64 = 0.6;

/// Most a node may move from its traced position, in pixels.
const MAX_MOVE: f64 = 2.5;

/// Ridge added under the angular prior's square root, so a straight run has a
/// finite, non-zero cost.
const ANGULAR_EPS: f64 = 1e-3;

/// Weight of the data term against the priors.
const DATA_WEIGHT: f64 = 1.0;

/// Relaxation passes per phase.
const EPOCHS: usize = 24;

/// Conjugate-gradient iterations for the conditioning solve.
const ITERATIONS: usize = 64;

/// Prior weights for one relaxation phase.
struct Phase {
    /// Curvature prior, which also conditions the linear solve.
    quadratic: f64,
    /// Angular prior.
    angular: f64,
    /// Length penalty.
    length: f64,
}

/// The three phases: the angular weight rises while the length weight falls.
const PHASES: [Phase; 3] = [
    Phase {
        quadratic: 1.0,
        angular: 6.0,
        length: 4.0,
    },
    Phase {
        quadratic: 1.0,
        angular: 6.0,
        length: 0.5,
    },
    Phase {
        quadratic: 1.0,
        angular: 12.0,
        length: 0.1,
    },
];

/// Smooth a closed outline, keeping abrupt corners sharp.
#[must_use]
pub fn smooth_closed(points: &[Point]) -> Vec<Point> {
    smooth_with(points, NODE_SPACING, CORNER_COSINE)
}

/// Smooth a closed outline with explicit parameters, for tuning and tests.
#[must_use]
pub fn smooth_with(points: &[Point], spacing: f64, corner_cosine: f64) -> Vec<Point> {
    if points.len() < 4 {
        return points.to_vec();
    }
    let resampled = dedupe(resample_closed(points, spacing));
    if resampled.len() < 4 {
        return resampled;
    }
    let frozen = corner_mask(&resampled, corner_cosine);
    let mut smoothed = resampled.clone();
    for phase in &PHASES {
        smoothed = relax(&smoothed, &resampled, &frozen, phase);
    }
    smoothed
        .iter()
        .zip(&resampled)
        .map(|(&moved, &original)| clamp_move(original, moved, MAX_MOVE))
        .collect()
}

/// Relaxation passes for an open arc.
const OPEN_EPOCHS: usize = 12;

/// Smooth an open arc while keeping its two ends fixed, so it still meets the
/// arcs at either junction. A short Laplacian relaxation is enough here because
/// the arc already follows the pixel boundary.
#[must_use]
pub fn smooth_open(points: &[Point]) -> Vec<Point> {
    let count = points.len();
    if count < 3 {
        return points.to_vec();
    }
    let mut smoothed = points.to_vec();
    for _ in 0..OPEN_EPOCHS {
        let mut next = smoothed.clone();
        for index in 1..count - 1 {
            next[index] =
                (smoothed[index - 1] + smoothed[index] * 2.0 + smoothed[index + 1]) * 0.25;
        }
        smoothed = next;
    }
    smoothed
}

/// Hold a node within `limit` pixels of where it started.
fn clamp_move(original: Point, moved: Point, limit: f64) -> Point {
    let delta = moved - original;
    let distance = delta.length();
    if distance > limit && distance > f64::EPSILON {
        original + delta * (limit / distance)
    } else {
        moved
    }
}

/// Drop points that repeat their predecessor, and a closing point equal to the
/// first, so the solver never sees a zero-length edge.
fn dedupe(points: Vec<Point>) -> Vec<Point> {
    let mut out: Vec<Point> = Vec::with_capacity(points.len());
    for point in points {
        if out.last().is_none_or(|&last| last.distance(point) > 1e-9) {
            out.push(point);
        }
    }
    if out.len() > 1 {
        let first = out[0];
        while out.len() > 1 && out.last().is_some_and(|&last| last.distance(first) <= 1e-9) {
            out.pop();
        }
    }
    out
}

/// Resample a closed polygon to even arc-length spacing.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::cast_possible_truncation
)]
fn resample_closed(points: &[Point], spacing: f64) -> Vec<Point> {
    let count = points.len();
    let total: f64 = (0..count)
        .map(|index| points[index].distance(points[(index + 1) % count]))
        .sum();
    if !total.is_finite() || total <= spacing {
        return points.to_vec();
    }
    let nodes = ((total / spacing).round() as usize).max(3);
    let step = total / nodes as f64;
    let mut out = Vec::with_capacity(nodes);
    let mut segment = 0usize;
    let mut segment_start = 0.0;
    let mut segment_len = points[0].distance(points[1 % count]);
    for index in 0..nodes {
        let target = index as f64 * step;
        while segment_start + segment_len < target && segment + 1 < count {
            segment_start += segment_len;
            segment += 1;
            segment_len = points[segment % count].distance(points[(segment + 1) % count]);
        }
        let t = if segment_len > f64::EPSILON {
            ((target - segment_start) / segment_len).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let from = points[segment % count];
        let to = points[(segment + 1) % count];
        out.push(from + (to - from) * t);
    }
    out
}

/// Flag the nodes whose turn is sharper than the corner cosine.
fn corner_mask(points: &[Point], corner_cosine: f64) -> Vec<bool> {
    let count = points.len();
    (0..count)
        .map(|index| {
            let previous = points[(index + count - 1) % count];
            let current = points[index];
            let next = points[(index + 1) % count];
            let incoming = (current - previous).normalize();
            let outgoing = (next - current).normalize();
            incoming.dot(outgoing) < corner_cosine
        })
        .collect()
}

/// Run one relaxation phase, leaving the pinned nodes in place.
fn relax(current: &[Point], data: &[Point], frozen: &[bool], phase: &Phase) -> Vec<Point> {
    let mut smoothed = current.to_vec();
    let weight = phase.quadratic / DATA_WEIGHT;
    for _ in 0..EPOCHS {
        let gradient = nonlinear_gradient(&smoothed, phase);
        let mut rhs_x = vec![0.0; smoothed.len()];
        let mut rhs_y = vec![0.0; smoothed.len()];
        for (index, anchor) in data.iter().enumerate() {
            if frozen[index] {
                rhs_x[index] = anchor.x;
                rhs_y[index] = anchor.y;
            } else {
                rhs_x[index] = anchor.x - gradient[index].x / (2.0 * DATA_WEIGHT);
                rhs_y[index] = anchor.y - gradient[index].y / (2.0 * DATA_WEIGHT);
            }
        }
        let solved_x = conjugate_gradient(&rhs_x, weight, frozen);
        let solved_y = conjugate_gradient(&rhs_y, weight, frozen);
        smoothed = (0..smoothed.len())
            .map(|index| {
                if frozen[index] {
                    data[index]
                } else {
                    Point::new(solved_x[index], solved_y[index])
                }
            })
            .collect();
    }
    smoothed
}

/// Gradient of the angular and length priors. Each node touches its two
/// neighbours, so the terms are scattered into all three.
fn nonlinear_gradient(points: &[Point], phase: &Phase) -> Vec<Point> {
    let count = points.len();
    let mut gradient = vec![Point::new(0.0, 0.0); count];
    for index in 0..count {
        let previous = points[(index + count - 1) % count];
        let current = points[index];
        let next = points[(index + 1) % count];
        let incoming = current - previous;
        let outgoing = next - current;
        let in_length = incoming.length().max(f64::EPSILON);
        let out_length = outgoing.length().max(f64::EPSILON);
        let in_unit = incoming * (1.0 / in_length);
        let out_unit = outgoing * (1.0 / out_length);

        let turn = in_unit - out_unit;
        let turn_size = (turn.dot(turn) + ANGULAR_EPS).sqrt();
        let along_in = turn - in_unit * in_unit.dot(turn);
        let along_out = turn - out_unit * out_unit.dot(turn);
        let angular_scale = phase.angular / turn_size;
        gradient[index] = gradient[index]
            + (along_in * (angular_scale / in_length) + along_out * (angular_scale / out_length));
        gradient[(index + count - 1) % count] =
            gradient[(index + count - 1) % count] - along_in * (angular_scale / in_length);
        gradient[(index + 1) % count] =
            gradient[(index + 1) % count] - along_out * (angular_scale / out_length);

        let stretch = out_length - in_length;
        let length_scale = phase.length * 2.0 * stretch;
        gradient[index] = gradient[index] + (out_unit - in_unit) * length_scale;
        gradient[(index + count - 1) % count] =
            gradient[(index + count - 1) % count] + in_unit * length_scale;
        gradient[(index + 1) % count] = gradient[(index + 1) % count] + out_unit * length_scale;
    }
    gradient
}

/// Solve `(I + w LᵀL) x = values` for one coordinate, with the pinned nodes held
/// by an identity row. `L` is the cyclic second-difference operator.
fn conjugate_gradient(values: &[f64], weight: f64, frozen: &[bool]) -> Vec<f64> {
    let apply = |input: &[f64]| apply_operator(input, weight, frozen);
    cg_loop(values, &apply, values.len())
}

/// Apply `(I + w LᵀL)` to a coordinate vector, replacing pinned rows with the
/// identity so the solve leaves them fixed.
fn apply_operator(input: &[f64], weight: f64, frozen: &[bool]) -> Vec<f64> {
    let count = input.len();
    let second_difference = |index: usize| -> f64 {
        let previous = input[(index + count - 1) % count];
        let next = input[(index + 1) % count];
        next - 2.0 * input[index] + previous
    };
    let mut out = vec![0.0; count];
    for index in 0..count {
        if frozen[index] {
            out[index] = input[index];
            continue;
        }
        let differs = second_difference(index);
        let before = second_difference((index + count - 1) % count);
        let after = second_difference((index + 1) % count);
        out[index] = input[index] + weight * (before - 2.0 * differs + after);
    }
    out
}

/// Conjugate-gradient loop for `A x = values` with the matrix-free `apply`.
fn cg_loop(values: &[f64], apply: &impl Fn(&[f64]) -> Vec<f64>, count: usize) -> Vec<f64> {
    let mut x = values.to_vec();
    let initial = apply(&x);
    let mut residual: Vec<f64> = values
        .iter()
        .zip(&initial)
        .map(|(value, product)| value - product)
        .collect();
    let mut squared = dot(&residual, &residual);
    let mut direction = residual.clone();
    if squared <= f64::EPSILON {
        return x;
    }
    for _ in 0..ITERATIONS {
        let product = apply(&direction);
        let denominator = dot(&direction, &product);
        if denominator.abs() <= f64::EPSILON {
            break;
        }
        let alpha = squared / denominator;
        for index in 0..count {
            x[index] += alpha * direction[index];
            residual[index] -= alpha * product[index];
        }
        let next_squared = dot(&residual, &residual);
        if next_squared <= f64::EPSILON {
            break;
        }
        let beta = next_squared / squared;
        for index in 0..count {
            direction[index] = residual[index] + beta * direction[index];
        }
        squared = next_squared;
    }
    x
}

/// Dot product of two equal-length vectors.
fn dot(left: &[f64], right: &[f64]) -> f64 {
    left.iter().zip(right).map(|(a, b)| a * b).sum()
}

#[cfg(test)]
mod tests {
    use super::{CORNER_COSINE, NODE_SPACING, smooth_with};
    use crate::geom::Point;

    fn square(size: f64) -> Vec<Point> {
        vec![
            Point::new(0.0, 0.0),
            Point::new(size, 0.0),
            Point::new(size, size),
            Point::new(0.0, size),
        ]
    }

    // Total squared second difference around a closed loop.
    fn roughness(points: &[Point]) -> f64 {
        let count = points.len();
        (0..count)
            .map(|index| {
                let second = points[(index + 1) % count] - points[index] * 2.0
                    + points[(index + count - 1) % count];
                second.dot(second)
            })
            .sum()
    }

    #[test]
    fn a_square_keeps_its_corners() {
        let smoothed = smooth_with(&square(100.0), NODE_SPACING, CORNER_COSINE);
        for corner in square(100.0) {
            assert!(
                smoothed.iter().any(|point| point.distance(corner) < 0.01),
                "a corner at {corner:?} moved"
            );
        }
    }

    #[test]
    fn a_ragged_circle_gets_smoother() {
        use std::f64::consts::TAU;
        let count = 240;
        let radius = 50.0;
        let points: Vec<Point> = (0..count)
            .map(|index| {
                let angle = TAU * f64::from(index) / f64::from(count);
                let r = radius + if index % 2 == 0 { 2.0 } else { -2.0 };
                Point::new(r * angle.cos(), r * angle.sin())
            })
            .collect();
        let smoothed = smooth_with(&points, NODE_SPACING, CORNER_COSINE);
        assert!(
            roughness(&smoothed) < roughness(&points),
            "the circle did not get smoother"
        );
    }

    #[test]
    fn nodes_stay_near_the_original_circle() {
        use std::f64::consts::TAU;
        let count = 200;
        let radius = 50.0;
        let points: Vec<Point> = (0..count)
            .map(|index| {
                let angle = TAU * f64::from(index) / f64::from(count);
                let r = radius + if index % 2 == 0 { 1.5 } else { -1.5 };
                Point::new(r * angle.cos(), r * angle.sin())
            })
            .collect();
        let smoothed = smooth_with(&points, NODE_SPACING, CORNER_COSINE);
        for point in &smoothed {
            let distance = point.length();
            assert!(
                (distance - radius).abs() < 5.0,
                "a node ran off to radius {distance}"
            );
        }
    }
}
