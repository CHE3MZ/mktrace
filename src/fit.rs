//! Fitting cubic Bézier curves to traced polylines.
//!
//! The method is Philip J. Schneider's "An Algorithm for Automatically Fitting
//! Digitized Curves" from Graphics Gems, 1990. It fits a cubic to a run of
//! points by least squares, measures the worst error, and splits the run at the
//! worst point when the error is too large. Splitting continues until every
//! curve stays within the caller's tolerance.

use crate::geom::{Cubic, Point};

/// Error tolerance, in pixels, used when the caller does not pick one.
pub const DEFAULT_TOLERANCE: f64 = 0.3;

/// Smallest tolerance accepted, so a tiny value cannot force endless splits.
const MIN_TOLERANCE: f64 = 1e-3;

/// How many parameter refinements to try before splitting a run.
const MAX_REFINEMENTS: usize = 4;

/// Points sampled along each curve when testing a merge.
const MERGE_SAMPLES: usize = 8;

/// Two cubics can only merge when their tangents line up at least this well.
const MERGE_COSINE: f64 = 0.9;

/// A merged curve may stray at most this fraction of the tolerance from the
/// pair it replaces, so the merge never drifts past the caller's budget.
const MERGE_FRACTION: f64 = 0.5;

/// Fit a closed outline into a chain of cubics.
///
/// The chain starts and ends at the same point. When the outline has a clear
/// corner the chain is cut there, so the seam falls on a corner instead of in
/// the middle of a smooth run.
#[must_use]
pub fn fit_closed(points: &[Point], tolerance: f64) -> Vec<Cubic> {
    if points.len() < 3 {
        return Vec::new();
    }
    let tolerance = tolerance.max(MIN_TOLERANCE);
    let seam = sharpest_corner(points);
    let ordered = rotate_and_close(points, seam);
    let start_tangent = left_tangent(&ordered);
    let end_tangent = right_tangent(&ordered);

    let mut chain = Vec::new();
    fit_run(
        &ordered,
        start_tangent,
        end_tangent,
        tolerance * tolerance,
        &mut chain,
    );
    merge_chain(&chain, tolerance)
}

/// Fit an open polyline into a chain of cubics.
#[must_use]
pub fn fit_open(points: &[Point], tolerance: f64) -> Vec<Cubic> {
    if points.len() < 2 {
        return Vec::new();
    }
    let tolerance = tolerance.max(MIN_TOLERANCE);
    let start_tangent = left_tangent(points);
    let end_tangent = right_tangent(points);
    let mut chain = Vec::new();
    fit_run(
        points,
        start_tangent,
        end_tangent,
        tolerance * tolerance,
        &mut chain,
    );
    merge_chain(&chain, tolerance)
}

/// Fold adjacent cubics together when the join is smooth and one curve covers
/// both within tolerance. Runs left to right, so a merge can chain onward.
fn merge_chain(chain: &[Cubic], tolerance: f64) -> Vec<Cubic> {
    let mut merged: Vec<Cubic> = Vec::new();
    for &curve in chain {
        match merged.last() {
            Some(&previous) => match try_merge(previous, curve, tolerance) {
                Some(combined) => *merged.last_mut().unwrap() = combined,
                None => merged.push(curve),
            },
            None => merged.push(curve),
        }
    }
    merged
}

/// Fit one cubic over both curves and keep it when the join is smooth and the
/// result stays close to the pair.
fn try_merge(previous: Cubic, next: Cubic, tolerance: f64) -> Option<Cubic> {
    let join = (previous.end - previous.control2).normalize();
    let following = (next.control1 - next.start).normalize();
    if join.dot(following) < MERGE_COSINE {
        return None;
    }

    let mut points = sample_curve(&previous);
    points.extend(sample_curve(&next).into_iter().skip(1));
    let start_tangent = (previous.control1 - previous.start).normalize();
    let end_tangent = (next.control2 - next.end).normalize();
    let parameters = chord_length_parameterize(&points);
    let curve = generate_bezier(&points, &parameters, start_tangent, end_tangent);
    let (error, _) = max_error(&points, curve, &parameters);
    let allowed = tolerance * MERGE_FRACTION;
    if error < allowed * allowed {
        Some(curve)
    } else {
        None
    }
}

/// Points along a curve at even steps, endpoints included.
#[allow(clippy::cast_precision_loss)]
fn sample_curve(curve: &Cubic) -> Vec<Point> {
    (0..=MERGE_SAMPLES)
        .map(|step| curve.point_at(step as f64 / MERGE_SAMPLES as f64))
        .collect()
}

/// Index of the vertex with the sharpest turn.
fn sharpest_corner(points: &[Point]) -> usize {
    let count = points.len();
    let mut best = 0;
    let mut sharpest = 2.0;
    for index in 0..count {
        let previous = points[(index + count - 1) % count];
        let current = points[index];
        let next = points[(index + 1) % count];
        let incoming = (current - previous).normalize();
        let outgoing = (next - current).normalize();
        let cosine = incoming.dot(outgoing);
        if cosine < sharpest {
            sharpest = cosine;
            best = index;
        }
    }
    best
}

/// Reorder the outline so it starts at `seam`, with the first point repeated at
/// the end so the run is fitted as a closed loop.
fn rotate_and_close(points: &[Point], seam: usize) -> Vec<Point> {
    let count = points.len();
    (0..=count).map(|i| points[(seam + i) % count]).collect()
}

/// Tangent at the start, pointing along the run.
fn left_tangent(points: &[Point]) -> Point {
    (points[1] - points[0]).normalize()
}

/// Tangent at the end, pointing back along the run.
fn right_tangent(points: &[Point]) -> Point {
    (points[points.len() - 2] - points[points.len() - 1]).normalize()
}

/// Fit one run of points, splitting recursively when it cannot hold tolerance.
fn fit_run(
    points: &[Point],
    start_tangent: Point,
    end_tangent: Point,
    tolerance: f64,
    out: &mut Vec<Cubic>,
) {
    if points.len() < 2 {
        return;
    }
    if points.len() == 2 {
        out.push(line_curve(points[0], points[1], start_tangent, end_tangent));
        return;
    }

    let mut parameters = chord_length_parameterize(points);
    let mut curve = generate_bezier(points, &parameters, start_tangent, end_tangent);
    let (mut error, mut split) = max_error(points, curve, &parameters);
    if error < tolerance {
        out.push(curve);
        return;
    }

    for _ in 0..MAX_REFINEMENTS {
        parameters = reparameterize(points, &parameters, curve);
        curve = generate_bezier(points, &parameters, start_tangent, end_tangent);
        let measured = max_error(points, curve, &parameters);
        error = measured.0;
        split = measured.1;
        if error < tolerance {
            out.push(curve);
            return;
        }
    }

    let center = (points[split - 1] - points[split + 1]).normalize();
    fit_run(&points[..=split], start_tangent, center, tolerance, out);
    fit_run(&points[split..], center * -1.0, end_tangent, tolerance, out);
}

/// A cubic that behaves like the straight segment between two points.
fn line_curve(start: Point, end: Point, start_tangent: Point, end_tangent: Point) -> Cubic {
    let distance = start.distance(end) / 3.0;
    Cubic::new(
        start,
        start + start_tangent * distance,
        end + end_tangent * distance,
        end,
    )
}

/// Cumulative chord length for each point, scaled to the range 0 to 1.
fn chord_length_parameterize(points: &[Point]) -> Vec<f64> {
    let mut parameters = vec![0.0; points.len()];
    for index in 1..points.len() {
        parameters[index] = parameters[index - 1] + points[index].distance(points[index - 1]);
    }
    let total = parameters[parameters.len() - 1];
    if total > f64::EPSILON {
        for value in &mut parameters {
            *value /= total;
        }
    }
    parameters
}

/// Least squares fit of one cubic with the endpoint tangents held fixed.
fn generate_bezier(
    points: &[Point],
    parameters: &[f64],
    start_tangent: Point,
    end_tangent: Point,
) -> Cubic {
    let last = points.len() - 1;
    let start = points[0];
    let end = points[last];

    let mut c00 = 0.0;
    let mut c01 = 0.0;
    let mut c11 = 0.0;
    let mut x0 = 0.0;
    let mut x1 = 0.0;

    for (point, &t) in points.iter().zip(parameters) {
        let remaining = 1.0 - t;
        let b0 = remaining * remaining * remaining;
        let b1 = 3.0 * t * remaining * remaining;
        let b2 = 3.0 * t * t * remaining;
        let b3 = t * t * t;

        let a0 = start_tangent * b1;
        let a1 = end_tangent * b2;
        c00 += a0.dot(a0);
        c01 += a0.dot(a1);
        c11 += a1.dot(a1);

        let tmp = *point - (start * (b0 + b1) + end * (b2 + b3));
        x0 += a0.dot(tmp);
        x1 += a1.dot(tmp);
    }

    let determinant = c00 * c11 - c01 * c01;
    let (mut alpha_start, mut alpha_end) = if determinant.abs() > f64::EPSILON {
        (
            (x0 * c11 - x1 * c01) / determinant,
            (c00 * x1 - c01 * x0) / determinant,
        )
    } else {
        (0.0, 0.0)
    };

    let chord = start.distance(end);
    if chord > f64::EPSILON {
        let uniform = chord / 3.0;
        let epsilon = 1e-6 * chord;
        let limit = chord;
        alpha_start = clamp_alpha(alpha_start, uniform, epsilon, limit);
        alpha_end = clamp_alpha(alpha_end, uniform, epsilon, limit);
    }

    Cubic::new(
        start,
        start + start_tangent * alpha_start,
        end + end_tangent * alpha_end,
        end,
    )
}

/// Keep a Bézier handle length sane: reject a non-finite or collapsed value in
/// favour of the uniform guess, and cap an overshoot so one bad solve cannot
/// throw a wild loop across the drawing.
fn clamp_alpha(value: f64, uniform: f64, epsilon: f64, limit: f64) -> f64 {
    if !value.is_finite() || value < epsilon {
        uniform
    } else {
        value.min(limit)
    }
}

/// Worst squared distance from the points to the curve, and where it happens.
fn max_error(points: &[Point], curve: Cubic, parameters: &[f64]) -> (f64, usize) {
    let mut worst = 0.0;
    let mut split = points.len() / 2;
    for (index, (&t, &point)) in parameters.iter().zip(points).enumerate() {
        if index == 0 || index == points.len() - 1 {
            continue;
        }
        let offset = curve.point_at(t) - point;
        let squared = offset.dot(offset);
        if squared >= worst {
            worst = squared;
            split = index;
        }
    }
    (worst, split)
}

/// One Newton-Raphson step toward the parameter that minimises each distance.
fn reparameterize(points: &[Point], parameters: &[f64], curve: Cubic) -> Vec<f64> {
    points
        .iter()
        .zip(parameters)
        .map(|(point, &t)| {
            let offset = curve.point_at(t) - *point;
            let first = curve.derivative_at(t);
            let second = curve.second_derivative_at(t);
            let denominator = first.dot(first) + offset.dot(second);
            let numerator = offset.dot(first);
            if denominator.abs() < f64::EPSILON {
                t
            } else {
                (t - numerator / denominator).clamp(0.0, 1.0)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_TOLERANCE, fit_closed, fit_open};
    use crate::geom::{Cubic, Point};

    fn chain_is_connected(chain: &[Cubic]) -> bool {
        chain.windows(2).all(|pair| pair[0].end == pair[1].start)
    }

    #[test]
    fn a_straight_run_becomes_one_curve() {
        let points: Vec<Point> = (0..=4).map(|i| Point::new(f64::from(i), 0.0)).collect();
        let chain = fit_open(&points, DEFAULT_TOLERANCE);
        assert_eq!(chain.len(), 1);
        assert_eq!(chain[0].start, Point::new(0.0, 0.0));
        assert_eq!(chain[0].end, Point::new(4.0, 0.0));
    }

    #[test]
    fn a_square_keeps_its_corners() {
        let points = vec![
            Point::new(0.0, 0.0),
            Point::new(100.0, 0.0),
            Point::new(100.0, 100.0),
            Point::new(0.0, 100.0),
        ];
        let chain = fit_closed(&points, 1.0);
        assert!(chain.len() >= 3, "square used {} cubics", chain.len());
        assert!(chain_is_connected(&chain));
        assert_eq!(chain.first().unwrap().start, chain.last().unwrap().end);
    }

    #[test]
    fn a_circle_fits_within_tolerance() {
        let radius = 50.0;
        let count = 64;
        let points: Vec<Point> = (0..count)
            .map(|i| {
                let angle = std::f64::consts::TAU * f64::from(i) / f64::from(count);
                Point::new(radius * angle.cos(), radius * angle.sin())
            })
            .collect();
        let tolerance = 0.5;
        let chain = fit_closed(&points, tolerance);
        assert_ne!(chain.len(), 0);
        assert!(chain_is_connected(&chain));
        assert_eq!(chain.first().unwrap().start, chain.last().unwrap().end);
        assert!(chain.len() <= 8, "used {} cubics", chain.len());

        for curve in &chain {
            for step in 0..=8 {
                let t = f64::from(step) / 8.0;
                let distance = curve.point_at(t).length();
                assert!(
                    (distance - radius).abs() < tolerance,
                    "curve strays {distance} from the circle"
                );
            }
        }
    }
}
