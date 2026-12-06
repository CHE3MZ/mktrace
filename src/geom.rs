//! Basic geometry types shared by the tracing stages.

use std::ops::{Add, Mul, Sub};

/// A point in image space, with the origin at the top-left corner and `y`
/// growing downward.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// Horizontal position.
    pub x: f64,
    /// Vertical position.
    pub y: f64,
}

impl Point {
    /// Build a point.
    #[must_use]
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// Dot product with another point, treated as a vector.
    #[must_use]
    pub fn dot(self, other: Self) -> f64 {
        self.x * other.x + self.y * other.y
    }

    /// Euclidean length, treating the point as a vector from the origin.
    #[must_use]
    pub fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    /// Unit vector in the same direction. A zero vector stays zero.
    #[must_use]
    pub fn normalize(self) -> Self {
        let length = self.length();
        if length > f64::EPSILON {
            self * (1.0 / length)
        } else {
            self
        }
    }

    /// Distance to another point.
    #[must_use]
    pub fn distance(self, other: Self) -> f64 {
        (self - other).length()
    }
}

impl Add for Point {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl Sub for Point {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl Mul<f64> for Point {
    type Output = Self;

    fn mul(self, rhs: f64) -> Self {
        Self::new(self.x * rhs, self.y * rhs)
    }
}

/// A cubic Bézier segment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cubic {
    /// Point the curve starts at.
    pub start: Point,
    /// First control point.
    pub control1: Point,
    /// Second control point.
    pub control2: Point,
    /// Point the curve ends at.
    pub end: Point,
}

impl Cubic {
    /// Build a cubic from its four points.
    #[must_use]
    pub const fn new(start: Point, control1: Point, control2: Point, end: Point) -> Self {
        Self {
            start,
            control1,
            control2,
            end,
        }
    }

    /// Evaluate the curve at `t`, from 0 at the start to 1 at the end.
    #[must_use]
    pub fn point_at(self, t: f64) -> Point {
        let remaining = 1.0 - t;
        self.start * (remaining * remaining * remaining)
            + self.control1 * (3.0 * t * remaining * remaining)
            + self.control2 * (3.0 * t * t * remaining)
            + self.end * (t * t * t)
    }

    /// First derivative at `t`.
    #[must_use]
    pub fn derivative_at(self, t: f64) -> Point {
        let remaining = 1.0 - t;
        (self.control1 - self.start) * (3.0 * remaining * remaining)
            + (self.control2 - self.control1) * (6.0 * remaining * t)
            + (self.end - self.control2) * (3.0 * t * t)
    }

    /// Second derivative at `t`.
    #[must_use]
    pub fn second_derivative_at(self, t: f64) -> Point {
        let remaining = 1.0 - t;
        (self.control2 - self.control1 * 2.0 + self.start) * (6.0 * remaining)
            + (self.end - self.control2 * 2.0 + self.control1) * (6.0 * t)
    }
}
