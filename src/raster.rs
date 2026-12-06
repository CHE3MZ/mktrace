//! Decoding raster images into a plain pixel buffer.
//!
//! Everything downstream works on [`Raster`], so the rest of the crate never
//! depends on the decoder or its colour types.

use std::path::Path;

use image::RgbaImage;

use crate::error::{Error, Result};

/// Number of channels stored per pixel.
pub const CHANNELS: usize = 4;

/// A decoded image held as straight 8-bit RGBA pixels in row-major order.
#[derive(Debug, Clone)]
pub struct Raster {
    width: u32,
    height: u32,
    pixels: Vec<[u8; CHANNELS]>,
}

impl Raster {
    /// Build a raster from a pixel buffer.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidBuffer`] when the buffer holds a different
    /// number of pixels than `width * height`.
    #[must_use = "the constructed raster must be used"]
    pub fn new(width: u32, height: u32, pixels: Vec<[u8; CHANNELS]>) -> Result<Self> {
        let expected = (width as usize).checked_mul(height as usize);
        if expected != Some(pixels.len()) {
            return Err(Error::InvalidBuffer {
                width,
                height,
                actual: pixels.len(),
                expected: expected.unwrap_or(0),
            });
        }
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    /// Decode an image from a file.
    ///
    /// The file contents decide the format, with the extension used only as a
    /// hint. Supported inputs are PNG, JPEG, GIF, WebP, BMP, TIFF, ICO, PNM,
    /// and TGA.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ReadImage`] when the file cannot be read or decoded.
    pub fn from_path(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let decoded = image::open(path).map_err(|source| Error::ReadImage {
            path: path.to_path_buf(),
            source,
        })?;
        Ok(Self::from_rgba(&decoded.to_rgba8()))
    }

    /// Copy the pixels out of a decoded RGBA image.
    #[must_use]
    pub fn from_rgba(image: &RgbaImage) -> Self {
        let (width, height) = image.dimensions();
        let pixels = image.pixels().map(|pixel| pixel.0).collect();
        Self {
            width,
            height,
            pixels,
        }
    }

    /// Width of the image in pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Height of the image in pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Number of pixels in the image.
    #[must_use]
    pub fn pixel_count(&self) -> usize {
        self.pixels.len()
    }

    /// All pixels, row-major and top to bottom.
    #[must_use]
    pub fn pixels(&self) -> &[[u8; CHANNELS]] {
        &self.pixels
    }

    /// Read a single pixel.
    ///
    /// # Panics
    ///
    /// Panics when `x` or `y` is outside the image.
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> [u8; CHANNELS] {
        let index = y as usize * self.width as usize + x as usize;
        self.pixels[index]
    }
}
