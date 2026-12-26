//! Narrow each workspace output check to its matching sources, if any.
//! A rebuild checks many paths, but only needs one lookup per input (#3476).

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;

use hgl_driver::tree::SourcePath;

use crate::hgraph::inputs::check_output;

#[cfg(unix)]
type Identity = (u64, u64);
#[cfg(not(unix))]
type Identity = same_file::Handle;

/// Use the same identities as the application result guard (#3456).
/// Metadata works even for write-only Unix outputs.
#[cfg(unix)]
fn identity(_: &Path, metadata: &fs::Metadata) -> io::Result<Identity> {
    use std::os::unix::fs::MetadataExt as _;
    Ok((metadata.dev(), metadata.ino()))
}

#[cfg(not(unix))]
fn identity(path: &Path, _: &fs::Metadata) -> io::Result<Identity> {
    same_file::Handle::from_path(path)
}

/// Original paths keyed by file identity for the locked workspace.
#[derive(Default)]
pub(in crate::hgraph) struct SourceIndex(HashMap<Identity, Vec<SourcePath>>);

impl SourceIndex {
    /// Index every discovered file before any workspace contents change.
    pub(super) fn extend<'a>(
        &mut self,
        paths: impl Iterator<Item = &'a SourcePath>,
    ) -> Result<(), String> {
        for source in paths {
            let path = &source.path;
            let key = fs::metadata(path)
                .and_then(|metadata| identity(path, &metadata))
                .map_err(|error| format!("{}: {error}", path.display()))?;
            // A link may change before the guard checks the match. Keep
            // the other names for this file, including explicit roots.
            let names = self.0.entry(key).or_default();
            if names.last() != Some(source) {
                names.push(source.clone());
            }
        }
        Ok(())
    }

    /// Delegate a possible collision to the same guard used for launches.
    pub(in crate::hgraph) fn check(&self, path: &Path, kind: &str) -> Result<(), String> {
        let metadata = match fs::metadata(path) {
            Ok(metadata) if metadata.is_file() => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            // The launch guard also diagnoses inaccessible or non-file outputs.
            _ => return check_output(path, &[], kind),
        };
        let key =
            identity(path, &metadata).map_err(|error| format!("{}: {error}", path.display()))?;
        if let Some(names) = self.0.get(&key) {
            check_output(path, names, kind)?;
        }
        Ok(())
    }
}
