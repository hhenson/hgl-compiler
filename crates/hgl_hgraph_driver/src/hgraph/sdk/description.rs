//! How a generated unit is compiled and an executable linked
//! ([`Description`]), and the file in the cache that keeps it.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::compiler::Family;
use crate::hgraph::build::write_text;

/// The file a prepared toolchain's description is kept in. It is
/// written last: a directory that holds it is ready.
pub(super) const DESCRIPTION: &str = "description.json";

/// The shared settings before a program's precompiled header is built.
pub(super) const BASE_DESCRIPTION: &str = "base-description.json";

/// Whether `path` is itself a regular file. A symlink is not, even one that
/// leads to a regular file.
pub(super) fn local_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
}

/// How a generated unit is compiled and an executable linked, for one
/// toolchain: what `prepare` works out once and keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::hgraph) struct Description {
    /// The compiler's family.
    pub(in crate::hgraph) family: Family,
    /// The compiler.
    pub(in crate::hgraph) compiler: String,
    /// The flags of a compile, each as the shell reads it: the
    /// standard, the defines and the include directories.
    pub(in crate::hgraph) compile: Vec<String>,
    /// The flags of a link, as the shell reads them: the libraries, in
    /// order, and where the executable finds them as it runs.
    pub(in crate::hgraph) link: Vec<String>,
    /// The forced include, if any. Its precompiled form is beside it.
    pub(in crate::hgraph) header: Option<String>,
    /// The directories an executable's libraries are loaded from: the
    /// runtime library's, the SDK's and its dependencies'. An executable
    /// is run with them in the family's [`Family::library_variable`],
    /// where it has one ([`library_path`]).
    pub(in crate::hgraph) libraries: Vec<String>,
}

impl Description {
    /// Publishes the finished settings as a local regular file. The cache
    /// may hold a symlink to a description with exactly the same bytes.
    pub(super) fn save(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::json!({
            "family": self.family.word(),
            "compiler": self.compiler,
            "compile": self.compile,
            "link": self.link,
            "header": self.header,
            "libraries": self.libraries,
        });
        write_text(path, &json.to_string())
    }
}

/// What an executable built with `description` is run with so that it
/// finds its libraries: the family's [`Family::library_variable`], and
/// as its value the description's directories before those it already
/// names. `None` where the family has no such variable.
pub(in crate::hgraph) fn library_path(
    description: &Description,
) -> Option<(&'static str, OsString)> {
    let variable = description.family.library_variable()?;
    let inherited = std::env::var_os(variable).filter(|value| !value.is_empty());
    let paths = description.libraries.iter().map(PathBuf::from).chain(
        inherited
            .as_deref()
            .into_iter()
            .flat_map(std::env::split_paths),
    );
    // A directory with a `:` in it cannot be named in the list; it is
    // then left to the executable's run path.
    std::env::join_paths(paths)
        .ok()
        .or(inherited)
        .filter(|value| !value.is_empty())
        .map(|value| (variable, value))
}

/// Reads a finished description from a regular file in the cache entry.
pub(super) fn cached_description(directory: &Path) -> Option<Description> {
    read_cached_description(&directory.join(DESCRIPTION))
}

/// Reads a cached description without following a link to another file.
pub(super) fn read_cached_description(path: &Path) -> Option<Description> {
    if !local_regular_file(path) {
        return None;
    }
    read_description(&fs::read_to_string(path).ok()?)
}

/// A description as `prepare` wrote it, or `None` for text that is not
/// one.
pub(super) fn read_description(text: &str) -> Option<Description> {
    let json: Value = serde_json::from_str(text).ok()?;
    let strings = |value: &Value| -> Option<Vec<String>> {
        value
            .as_array()?
            .iter()
            .map(|item| item.as_str().map(str::to_string))
            .collect()
    };
    Some(Description {
        family: Family::from_word(json["family"].as_str()?)?,
        compiler: json["compiler"].as_str()?.to_string(),
        compile: strings(&json["compile"])?,
        link: strings(&json["link"])?,
        header: match json.get("header")? {
            Value::Null => None,
            header => Some(header.as_str()?.to_string()),
        },
        libraries: strings(&json["libraries"])?,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::super::choice::Build;
    use super::super::entry::toolchain_directory;
    use super::super::fixtures::{install_fixture, toolchain};
    use super::{DESCRIPTION, read_description};

    /// Republishing an equal no-PCH description repairs its entry without
    /// writing through the symlink to the saved copy.
    #[cfg(unix)]
    #[test]
    fn publishing_a_description_replaces_an_equal_symlink() {
        let root = tempfile::tempdir().unwrap();
        let mut plain = toolchain(root.path(), Build::Optimised, false);
        plain.no_pch = true;
        let key = plain.key();
        let entry = toolchain_directory(root.path(), &key);
        install_fixture(&entry);
        let description = read_description(
            r#"{"family":"gcc","compiler":"g++","compile":[],"link":[],"header":null,"libraries":[]}"#,
        )
        .unwrap();
        let saved = entry.join("saved.json");
        description.save(&saved).unwrap();
        let original = fs::read(&saved).unwrap();
        let path = entry.join(DESCRIPTION);
        std::os::unix::fs::symlink(&saved, &path).unwrap();
        assert!(plain.prepared(root.path(), &key).is_none());

        description.save(&path).unwrap();
        assert!(fs::symlink_metadata(&path).unwrap().is_file());
        assert_eq!(fs::read(&saved).unwrap(), original);
        assert_eq!(plain.prepared(root.path(), &key), Some(description));
    }

    #[test]
    fn a_description_that_is_not_whole_is_none() {
        assert_eq!(read_description("{}"), None);
        assert_eq!(read_description("not json"), None);
    }
}
