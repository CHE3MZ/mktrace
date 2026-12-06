//! Error and result types shared across the crate.

use std::io;
use std::path::PathBuf;

use thiserror::Error;

/// Errors raised while loading, tracing, or writing images.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum Error {
    /// The input image could not be read or decoded.
    #[error("could not read the image at {path}")]
    ReadImage {
        /// Path of the image that failed to load.
        path: PathBuf,
        /// The decoder error that caused the failure.
        #[source]
        source: image::ImageError,
    },

    /// A pixel buffer did not match the dimensions it was given.
    #[error("expected {expected} entries for a {width}x{height} image but got {actual}")]
    InvalidBuffer {
        /// Width used to compute the expected length.
        width: u32,
        /// Height used to compute the expected length.
        height: u32,
        /// Number of bytes the caller provided.
        actual: usize,
        /// Number of bytes the dimensions require.
        expected: usize,
    },

    /// The output file could not be written.
    #[error("could not write the output to {path}")]
    WriteOutput {
        /// Path of the file that failed to write.
        path: PathBuf,
        /// The I/O error that caused the failure.
        #[source]
        source: io::Error,
    },
}

/// A `Result` whose error type is [`Error`].
pub type Result<T> = std::result::Result<T, Error>;
