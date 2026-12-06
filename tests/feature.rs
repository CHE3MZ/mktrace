//! End-to-end checks that run against the repository test assets.

use std::path::PathBuf;

use mktrace::{ColorMode, Options, Raster};

/// Absolute path to a file in the shared test asset directory.
fn asset(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join("tests")
        .join(name)
}

#[test]
fn decodes_a_png_asset() {
    let raster = Raster::from_path(asset("base_image_1.png")).expect("decode base image");
    assert!(raster.width() > 0);
    assert!(raster.height() > 0);
    assert_eq!(
        raster.pixel_count(),
        raster.width() as usize * raster.height() as usize
    );
}

#[test]
fn traces_line_art_into_a_document() {
    let raster = Raster::from_path(asset("base_image_1.png")).expect("decode base image");
    let options = Options {
        colors: ColorMode::Monochrome,
        ..Options::default()
    };
    let svg = mktrace::to_svg(&raster, &options);
    assert!(svg.starts_with("<svg"));
    assert!(svg.contains("<path"));
}
