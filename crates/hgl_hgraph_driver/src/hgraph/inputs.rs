//! Protect the source files discovered by the driver from workspace writes.

use std::fs;
use std::io;
use std::path::Path;

use hgl_driver::tree::SourcePath;

/// Check the file behind the name, including through symlinks and hard links.
/// An explicit input may have any extension (#3456).
pub(super) fn check_output(path: &Path, inputs: &[SourcePath], kind: &str) -> Result<(), String> {
    let metadata = match fs::metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("{}: {error}", path.display())),
        Ok(metadata) => metadata,
    };
    if !metadata.is_file() {
        return Err(format!("{} is not a regular file", path.display()));
    }
    // On Unix a previous output may be replaceable without being readable.
    #[cfg(unix)]
    let output = identity(&metadata);
    #[cfg(not(unix))]
    let output = same_file::Handle::from_path(path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    for input in inputs {
        let source = &input.path;
        #[cfg(unix)]
        let id = fs::metadata(source).map(|metadata| identity(&metadata));
        #[cfg(not(unix))]
        let id = same_file::Handle::from_path(source);
        if output == id.map_err(|error| format!("{}: {error}", source.display()))? {
            return Err(format!(
                "{kind} at {} would overwrite input {}",
                path.display(),
                source.display()
            ));
        }
    }
    Ok(())
}

/// An inode identifies a file within its device.
#[cfg(unix)]
fn identity(metadata: &fs::Metadata) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt as _;

    (metadata.dev(), metadata.ino())
}
