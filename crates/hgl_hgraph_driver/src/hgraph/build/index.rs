//! Narrow each workspace output check to its matching sources, if any.
//! Each preflight revalidates inputs once, independently of output count (#3476).

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;

use hgl_driver::tree::SourcePath;

use crate::hgraph::inputs::check_output;

#[cfg(unix)]
type Identity = (u64, u64);
#[cfg(not(unix))]
// The two inventories share the same handle for each indexed input.
type Identity = std::sync::Arc<same_file::Handle>;

/// Use the same identities as the application result guard (#3456).
/// Metadata works even for write-only Unix outputs.
#[cfg(unix)]
fn identity(_: &Path, metadata: &fs::Metadata) -> io::Result<Identity> {
    use std::os::unix::fs::MetadataExt as _;
    Ok((metadata.dev(), metadata.ino()))
}

#[cfg(not(unix))]
fn identity(path: &Path, _: &fs::Metadata) -> io::Result<Identity> {
    same_file::Handle::from_path(path).map(std::sync::Arc::new)
}

fn file_identity(path: &Path) -> Result<Identity, String> {
    fs::metadata(path)
        .and_then(|metadata| identity(path, &metadata))
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// Whether two existing names identify one file, including hard links.
pub(in crate::hgraph) fn same_file(left: &Path, right: &Path) -> Result<bool, String> {
    Ok(file_identity(left)? == file_identity(right)?)
}

/// Original paths keyed by file identity for the locked workspace.
#[derive(Clone, Default)]
pub(in crate::hgraph) struct SourceIndex(HashMap<Identity, Vec<SourcePath>>);

impl SourceIndex {
    /// Index every discovered file before any workspace contents change.
    pub(in crate::hgraph) fn extend<'a>(
        &mut self,
        paths: impl Iterator<Item = &'a SourcePath>,
    ) -> Result<(), String> {
        for source in paths {
            let key = file_identity(&source.path)?;
            // A link may change before the guard checks the match. Keep
            // the other names for this file, including explicit roots.
            let names = self.0.entry(key).or_default();
            if names.last() != Some(source) {
                names.push(source.clone());
            }
        }
        Ok(())
    }

    /// A workspace lock does not stop an editor publishing a new file at
    /// an input path. A changed identity makes every negative lookup stale.
    pub(in crate::hgraph) fn validate(&self) -> Result<(), String> {
        for (original, names) in &self.0 {
            for source in names {
                if file_identity(&source.path)? != *original {
                    return Err(format!(
                        "input {} changed during the build",
                        source.path.display()
                    ));
                }
            }
        }
        Ok(())
    }

    /// Delegate a possible collision to the same guard used for launches.
    pub(in crate::hgraph) fn check(&self, path: &Path, kind: &str) -> Result<(), String> {
        self.check_metadata(path, kind, fs::metadata(path))
    }

    /// Native tools can create directories before writing their outputs.
    /// A link that fails to resolve now may then lead to a source (#3550).
    pub(super) fn check_native_output(&self, path: &Path, kind: &str) -> Result<(), String> {
        match fs::metadata(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                check_missing_native_output(path, kind)
            }
            metadata => self.check_metadata(path, kind, metadata),
        }
    }

    fn check_metadata(
        &self,
        path: &Path,
        kind: &str,
        metadata: io::Result<fs::Metadata>,
    ) -> Result<(), String> {
        let metadata = match metadata {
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

/// Find the first existing component, which can itself be an unresolved link.
fn check_missing_native_output(path: &Path, kind: &str) -> Result<(), String> {
    for component in path.ancestors() {
        match fs::symlink_metadata(component) {
            Ok(metadata) => {
                if metadata.is_symlink()
                    && let Err(error) = fs::metadata(component)
                {
                    return Err(format!(
                        "{kind} at {} has an unresolved symlink at {}: {error}",
                        path.display(),
                        component.display(),
                    ));
                }
                return Ok(());
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", component.display())),
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    /// #3550: creation of a directory can also resolve a link above an output.
    #[test]
    fn native_output_checks_an_unresolved_parent_link() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let objects = root.join("objects");
        fs::create_dir(&objects).unwrap();
        let link = root.join("obj");
        symlink("missing/../objects", &link).unwrap();
        let depfile = link.join("unit.o.d");
        let inputs = SourceIndex::default();
        let error = inputs
            .check_native_output(&depfile, "compiler depfile")
            .unwrap_err();
        assert!(error.contains("unresolved symlink"), "{error}");
        assert!(error.contains(depfile.to_str().unwrap()), "{error}");

        fs::create_dir(root.join("missing")).unwrap();
        assert!(link.is_dir());
        inputs
            .check_native_output(&depfile, "compiler depfile")
            .unwrap();
    }
}
