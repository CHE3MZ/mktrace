//! Choosing where traced output is written.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Extension used when the caller does not name an output file.
pub const SVG_EXTENSION: &str = "svg";

/// Fallback stem for inputs that have no file name to borrow.
const FALLBACK_STEM: &str = "output";

/// Derive an output path from an input path.
///
/// The file name keeps the input stem and switches the extension to `svg`.
/// The result holds only a file name, so `dir/photo.png` becomes `photo.svg`
/// in the working directory rather than next to the input.
#[must_use]
pub fn default_path(input: &Path) -> PathBuf {
    let stem = input
        .file_stem()
        .unwrap_or_else(|| OsStr::new(FALLBACK_STEM));
    let mut name = stem.to_os_string();
    name.push(".");
    name.push(SVG_EXTENSION);
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::default_path;

    #[test]
    fn keeps_the_stem_and_swaps_the_extension() {
        assert_eq!(
            default_path(Path::new("test.png")),
            PathBuf::from("test.svg")
        );
    }

    #[test]
    fn drops_the_input_directory() {
        assert_eq!(
            default_path(Path::new("dir/nested/photo.jpg")),
            PathBuf::from("photo.svg")
        );
    }

    #[test]
    fn adds_an_extension_when_there_is_none() {
        assert_eq!(default_path(Path::new("photo")), PathBuf::from("photo.svg"));
    }

    #[test]
    fn falls_back_when_there_is_no_stem() {
        assert_eq!(default_path(Path::new("")), PathBuf::from("output.svg"));
    }
}
