//! Command line surface for the tracer.

use std::path::Path;
use std::path::PathBuf;

use clap::{Parser, ValueEnum};
use thiserror::Error;

/// Trace a raster image into an SVG.
#[derive(Debug, Parser)]
#[command(name = "mktrace", version, about)]
pub struct Cli {
    /// Input image path.
    #[arg(value_name = "INPUT", conflicts_with = "input")]
    pub input_pos: Option<PathBuf>,

    /// Input image path, the same as the positional form.
    #[arg(short = 'i', long = "input", value_name = "INPUT")]
    pub input: Option<PathBuf>,

    /// Output SVG path.
    #[arg(value_name = "OUTPUT", conflicts_with = "output")]
    pub output_pos: Option<PathBuf>,

    /// Output SVG path, the same as the positional form.
    #[arg(short = 'o', long = "output", value_name = "OUTPUT")]
    pub output: Option<PathBuf>,

    /// Start from a built in parameter set.
    #[arg(long, value_enum)]
    pub preset: Option<Preset>,

    /// Luminance cutoff between background and foreground.
    #[arg(long, value_name = "0..=255")]
    pub threshold: Option<u8>,

    /// How the traced boundary becomes geometry.
    #[arg(long, value_enum, default_value_t = Mode::Spline)]
    pub mode: Mode,

    /// Smoothing tolerance in pixels for spline mode.
    ///
    /// Higher values merge more of the boundary into fewer, smoother curves.
    #[arg(long, value_name = "TOLERANCE")]
    pub simplify: Option<f64>,
}

impl Cli {
    /// Input path, taken from the flag or the positional, in that order.
    #[must_use]
    pub fn input_path(&self) -> Option<&Path> {
        self.input.as_deref().or(self.input_pos.as_deref())
    }

    /// Output path, taken from the flag or the positional, in that order.
    #[must_use]
    pub fn output_path(&self) -> Option<&Path> {
        self.output.as_deref().or(self.output_pos.as_deref())
    }
}

/// Built in parameter sets that choose sensible defaults.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Preset {
    /// Black and white line art.
    Bw,
    /// Flat colour poster art.
    Poster,
    /// Photographic input.
    Photo,
}

impl Preset {
    /// Lower case name used in messages.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Bw => "bw",
            Self::Poster => "poster",
            Self::Photo => "photo",
        }
    }
}

/// How the traced boundary becomes vector geometry.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Mode {
    /// Keep the pixel boundary as straight lines.
    Pixel,
    /// Fit smooth cubic Béziers.
    Spline,
}

/// Failures that can happen before or around a trace.
#[derive(Debug, Error)]
pub enum CliError {
    /// No input path was supplied on either form.
    #[error("no input image was given")]
    MissingInput,

    /// A preset with no implementation yet.
    #[error("the {0} preset is not implemented yet")]
    UnsupportedPreset(&'static str),

    /// A failure raised by the tracing library.
    #[error(transparent)]
    Trace(#[from] mktrace::Error),
}
