//! mktrace command line entry point.

mod cli;

use std::path::Path;
use std::process::ExitCode;

use clap::Parser;

use cli::{Cli, CliError, Mode, Preset};
use mktrace::FitMode;
use mktrace::pipeline::Options;

/// Value the binary preset uses for its cutoff.
const BW_THRESHOLD: u8 = 128;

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

    let options = options_for(arguments)?;
    let raster = mktrace::Raster::from_path(input)?;
    let svg = mktrace::to_svg(&raster, &options);

    std::fs::write(&output, svg).map_err(|source| mktrace::Error::WriteOutput {
        path: output.clone(),
        source,
    })?;
    Ok(())
}

/// Turn the command line flags into pipeline options.
fn options_for(arguments: &Cli) -> Result<Options, CliError> {
    let mut options = Options::default();
    if let Some(preset) = arguments.preset {
        match preset {
            Preset::Bw => options.threshold = BW_THRESHOLD,
            other => return Err(CliError::UnsupportedPreset(other.name())),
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
    Ok(options)
}
