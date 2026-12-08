//! mktrace command line entry point.

mod cli;

use std::path::Path;
use std::process::ExitCode;

use clap::Parser;

use cli::{Cli, CliError, Mode, Preset};
use mktrace::classify::{self, Profile};
use mktrace::pipeline::Options;
use mktrace::{ColorMode, FitMode, Raster};

/// Value the binary preset uses for its cutoff.
const BW_THRESHOLD: u8 = 128;

/// Colour counts chosen by the poster and photo presets.
const POSTER_COLORS: usize = 8;
const PHOTO_COLORS: usize = 32;

fn main() -> ExitCode {
    let arguments = Cli::parse();
    match run(&arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Resolve the paths, trace the image, and write the document.
fn run(arguments: &Cli) -> Result<(), CliError> {
    let input = arguments.input_path().ok_or(CliError::MissingInput)?;
    let output = arguments
        .output_path()
        .map_or_else(|| mktrace::output::default_path(input), Path::to_path_buf);

    let raster = mktrace::Raster::from_path(input)?;
    let options = options_for(arguments, &raster);
    let svg = mktrace::to_svg(&raster, &options);

    std::fs::write(&output, svg).map_err(|source| mktrace::Error::WriteOutput {
        path: output.clone(),
        source,
    })?;
    Ok(())
}

/// Turn the command line flags into pipeline options.
fn options_for(arguments: &Cli, raster: &Raster) -> Options {
    let mut options = Options::default();
    if let Some(preset) = arguments.preset {
        let resolved = match preset {
            Preset::Auto => match classify::classify(raster) {
                Profile::LineArt => Preset::Bw,
                Profile::FlatColour => Preset::Poster,
                Profile::Photo => Preset::Photo,
            },
            other => other,
        };
        options.colors = match resolved {
            Preset::Bw => ColorMode::Monochrome,
            Preset::Poster => ColorMode::Palette(POSTER_COLORS),
            Preset::Photo => ColorMode::Palette(PHOTO_COLORS),
            Preset::Auto => unreachable!("auto resolves to a concrete preset"),
        };
        if matches!(resolved, Preset::Bw) {
            options.threshold = BW_THRESHOLD;
        }
    }
    if let Some(threshold) = arguments.threshold {
        options.threshold = threshold;
    }
    options.mode = match arguments.mode {
        Mode::Pixel => FitMode::Pixel,
        Mode::Spline => FitMode::Spline,
    };
    if let Some(tolerance) = arguments.simplify {
        options.tolerance = tolerance;
    }
    if let Some(colors) = arguments.colors {
        options.colors = ColorMode::Palette(colors);
    }
    options
}
