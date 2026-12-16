use anyhow::{Context, Result};
use std::io::Write;
use std::path::Path;
use tempfile::NamedTempFile;

pub struct OutputImage;

impl OutputImage {
    pub fn write(path: &Path, encode: impl FnOnce(&mut std::fs::File) -> Result<()>) -> Result<()> {
        let directory = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temporary = NamedTempFile::new_in(directory)?;

        encode(temporary.as_file_mut())?;
        temporary.as_file_mut().flush()?;
        temporary
            .persist_noclobber(path)
            .context("could not save image; choose a new output path")?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/unit/output_image_test.rs"]
mod tests;
