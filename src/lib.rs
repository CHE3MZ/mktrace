//! Convert raster images into scalable vector graphics.
//!
//! mktrace reads a bitmap, finds the shapes inside it, and writes those shapes
//! as vector paths. The work happens in a few stages that can be used on their
//! own or run as a single pipeline:
//!
//! 1. decode the input into an [`Raster`] buffer,
//! 2. reduce it to something traceable,
//! 3. trace contours and fit curves,
//! 4. serialize the result to an output format.
//!
//! The tracing approach follows the published literature rather than any single
//! closed tool. The relevant references are Peter Selinger's Potrace paper for
//! the polygon and curve optimization, Philip Schneider's Graphics Gems curve
//! fitting for cubic Bézier segments, and Kopf and Lischinski's depixelization
//! work for handling low-resolution pixel art.
//!
//! # Example
//!
//! ```
//! use mktrace::Raster;
//!
//! let pixels = vec![[0, 0, 0, 0]; 4];
//! let raster = Raster::new(2, 2, pixels).unwrap();
//! assert_eq!(raster.width(), 2);
//! ```

pub mod binarize;
pub mod classify;
pub mod contour;
pub mod error;
pub mod filter;
pub mod fit;
pub mod geom;
pub mod mask;
pub mod output;
pub mod path;
pub mod pipeline;
pub mod quantize;
pub mod raster;
pub mod regions;
pub mod segment;
pub mod smooth;
pub mod svg;

pub use contour::{Contour, trace};
pub use error::{Error, Result};
pub use geom::{Cubic, Point};
pub use mask::Mask;
pub use path::{Layer, Path, Segment};
pub use pipeline::{ColorMode, FitMode, Options, to_svg};
pub use raster::Raster;
