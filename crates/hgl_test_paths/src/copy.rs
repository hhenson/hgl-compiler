//! Tree traversal and timed file copies for test fixtures and release packaging.
//! Both sit outside the compiler pipeline.

use std::fs::{self, FileTimes};
use std::io;
use std::path::Path;
use std::time::SystemTime;

/// An entry in a copy. The caller decides how to handle directories and links.
pub enum Entry {
    /// Before visiting the directory's children.
    Directory,
    /// After visiting the children, with the directory's original metadata.
    Finished(fs::Metadata),
    /// An ordinary file.
    File,
    /// A symbolic link, visited without following its target.
    Link,
    /// An entry such as a socket or a pipe.
    Special,
}

/// Visit each source path with its corresponding destination path.
/// The destination can be relative when the caller is taking a snapshot.
pub fn copy_tree(
    source: &Path,
    destination: &Path,
    visit: &mut impl FnMut(&Path, &Path, Entry) -> io::Result<()>,
) -> io::Result<()> {
    let metadata = fs::metadata(source)?;
    visit(source, destination, Entry::Directory)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let from = entry.path();
        let to = destination.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_tree(&from, &to, visit)?;
        } else if kind.is_file() {
            visit(&from, &to, Entry::File)?;
        } else if kind.is_symlink() {
            visit(&from, &to, Entry::Link)?;
        } else {
            visit(&from, &to, Entry::Special)?;
        }
    }
    visit(source, destination, Entry::Finished(metadata))
}

/// A file on disk or the bytes and modification time saved in a fixture.
pub enum Contents<'a> {
    /// Copy the file's mode and both timestamps.
    Disk(&'a Path),
    /// Restore the bytes and modification time in a new workspace.
    Memory(&'a [u8], SystemTime),
}

/// Write the contents before restoring the timestamps that writing would change.
pub fn copy_file(source: Contents<'_>, destination: &Path) -> io::Result<()> {
    let times = match source {
        Contents::Disk(path) => {
            let times = timestamps(&fs::metadata(path)?)?;
            fs::copy(path, destination)?;
            times
        }
        Contents::Memory(bytes, modified) => {
            fs::write(destination, bytes)?;
            FileTimes::new().set_modified(modified)
        }
    };
    fs::set_times(destination, times)
}

/// Read both timestamps before a copy can change the access time.
pub fn timestamps(metadata: &fs::Metadata) -> io::Result<FileTimes> {
    Ok(FileTimes::new()
        .set_accessed(metadata.accessed()?)
        .set_modified(metadata.modified()?))
}
