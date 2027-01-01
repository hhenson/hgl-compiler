//! Component walk shared by source discovery, provider preparation and the
//! release audit. The last two inspect paths whose final directories may not
//! exist yet.

use std::io;
use std::path::{Component, Path, PathBuf};

/// The trailing name that `components` drops from a directory lookup.
fn directory_suffix(path: &Path) -> Option<&'static str> {
    let bytes = path.as_os_str().as_encoded_bytes();
    let is_separator = |&byte: &u8| std::path::is_separator(byte.into());
    let mut trimmed = bytes;
    while let Some((_, prefix)) = trimmed.split_last().filter(|(last, _)| is_separator(last)) {
        trimmed = prefix;
    }
    if trimmed
        .strip_suffix(b".")
        .and_then(|prefix| prefix.last())
        .is_some_and(is_separator)
    {
        return Some(".");
    }
    (trimmed.len() != bytes.len()).then_some("")
}

/// Resolve each link before processing the next component. The caller
/// decides which lookup errors can be ignored, including at `..` and
/// where a link's target must be a directory. An error of `lookup` ends the
/// walk, so one that looks for a place on the way can stop there.
pub fn resolve_path(
    path: &Path,
    mut lookup: impl FnMut(&Path) -> io::Result<Option<PathBuf>>,
) -> io::Result<PathBuf> {
    // `dyn`: it calls itself, and one that took any `impl` would be compiled
    // for a reference to a reference, without end.
    fn follow(
        resolved: &mut PathBuf,
        path: &Path,
        lookup: &mut dyn FnMut(&Path) -> io::Result<Option<PathBuf>>,
        links: &mut usize,
    ) -> io::Result<()> {
        for part in path.components() {
            match part {
                Component::ParentDir => {
                    // Looking up the parent requires search permission.
                    lookup(&resolved.join(".."))?;
                    resolved.pop();
                }
                Component::CurDir => {}
                Component::Normal(name) => {
                    resolved.push(name);
                    if let Some(target) = lookup(resolved)? {
                        if *links == 40 {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "too many symlinks",
                            ));
                        }
                        *links += 1;
                        resolved.pop();
                        // A relative target starts beside its link. An
                        // absolute target replaces the path at its root.
                        follow(resolved, &target, lookup, links)?;
                    }
                }
                other => resolved.push(other.as_os_str()),
            }
        }
        // A slash requires a directory. Looking up its final dot also
        // requires search permission inside that directory.
        if let Some(suffix) = directory_suffix(path) {
            lookup(&resolved.join(suffix))?;
        }
        Ok(())
    }

    let mut whole = std::path::absolute(path)?;
    // `absolute` keeps a last slash and drops a last dot, which asks for
    // more: search permission inside the directory.
    if directory_suffix(path) == Some(".") {
        whole.push(".");
    }
    let mut resolved = PathBuf::new();
    follow(&mut resolved, &whole, &mut lookup, &mut 0)?;
    Ok(resolved)
}
