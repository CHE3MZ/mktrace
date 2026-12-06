//! A one-bit-per-pixel foreground mask.
//!
//! Binarisation and, later, the colour layers all reduce to "is this pixel part
//! of the shape". A [`Mask`] stores that answer without keeping any colour
//! information around.

use crate::error::{Error, Result};

/// A single-channel image where each pixel is either foreground or background.
#[derive(Debug, Clone)]
pub struct Mask {
    width: u32,
    height: u32,
    cells: Vec<bool>,
}

impl Mask {
    /// Build a mask from a boolean buffer.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidBuffer`] when the buffer holds a different
    /// number of cells than `width * height`.
    pub fn new(width: u32, height: u32, cells: Vec<bool>) -> Result<Self> {
        let expected = (width as usize).checked_mul(height as usize);
        if expected != Some(cells.len()) {
            return Err(Error::InvalidBuffer {
                width,
                height,
                actual: cells.len(),
                expected: expected.unwrap_or(0),
            });
        }
        Ok(Self {
            width,
            height,
            cells,
        })
    }

    /// Build a mask from a buffer whose length already matches the dimensions.
    pub(crate) fn from_cells(width: u32, height: u32, cells: Vec<bool>) -> Self {
        debug_assert_eq!(cells.len(), width as usize * height as usize);
        Self {
            width,
            height,
            cells,
        }
    }

    /// Width of the mask in pixels.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Height of the mask in pixels.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// All cells, row-major and top to bottom.
    #[must_use]
    pub fn cells(&self) -> &[bool] {
        &self.cells
    }

    /// Read a cell, treating anything outside the mask as background.
    #[must_use]
    pub fn get(&self, x: i64, y: i64) -> bool {
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
            return false;
        };
        if x >= self.width as usize || y >= self.height as usize {
            return false;
        }
        self.cells[y * self.width as usize + x]
    }

    /// Write a cell.
    ///
    /// # Panics
    ///
    /// Panics when `x` or `y` is outside the mask.
    pub fn set(&mut self, x: u32, y: u32, value: bool) {
        let index = y as usize * self.width as usize + x as usize;
        self.cells[index] = value;
    }

    /// Number of foreground cells.
    #[must_use]
    pub fn foreground_count(&self) -> usize {
        self.cells.iter().filter(|cell| **cell).count()
    }
}
