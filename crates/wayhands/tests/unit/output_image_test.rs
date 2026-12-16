use super::*;
use std::fs;
use std::os::unix::fs::PermissionsExt;

#[test]
fn captures_are_private_and_previous_files_survive() {
    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("capture.png");
    OutputImage::write(&output, |file| Ok(file.write_all(b"first")?)).unwrap();

    let mode = fs::metadata(&output).unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0);
    assert!(OutputImage::write(&output, |file| Ok(file.write_all(b"next")?)).is_err());
    assert_eq!(fs::read(&output).unwrap(), b"first");
}

#[test]
fn encoding_failure_leaves_no_partial_file() {
    let directory = tempfile::tempdir().unwrap();
    let output = directory.path().join("capture.png");
    let result = OutputImage::write(&output, |file| {
        file.write_all(b"partial")?;
        anyhow::bail!("encoder stopped")
    });

    assert!(result.is_err());
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
}
