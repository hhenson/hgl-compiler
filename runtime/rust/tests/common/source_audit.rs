//! Which files of a crate may write `unsafe`. The engine and `hgl_io` each
//! hold their own sources to it, as a local attribute can override the crate
//! lint. `hgl_io` includes this file alone, by its path. It lies here since an
//! emitted workspace carries this folder with the engine's tests.

use std::path::Path;

/// Panics where a Rust file under `src` writes `unsafe` outside a line comment
/// and is not one of `allowed`. Paths start at the crate directory, in which
/// Cargo and the packed runner both start a test.
pub fn unsafe_stays_in(allowed: &[&str]) {
    // Miri's isolation does not allow this source audit to read the filesystem.
    if cfg!(miri) {
        return;
    }

    for file in allowed {
        assert!(Path::new(file).is_file(), "missing source {file}");
    }
    let mut directories = vec![Path::new("src").to_path_buf()];
    while let Some(directory) = directories.pop() {
        for entry in directory.read_dir().unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if allowed.iter().any(|file| path == Path::new(file)) {
                continue;
            }
            if entry.file_type().unwrap().is_dir() {
                directories.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let source = std::fs::read_to_string(&path).unwrap();
                for (line, text) in source.lines().enumerate() {
                    if text.trim_start().starts_with("//") {
                        continue;
                    }
                    let mut words = text.split(|c: char| !c.is_alphanumeric() && c != '_');
                    assert!(
                        !words.any(|word| word == "unsafe"),
                        "{}:{} writes unsafe",
                        path.display(),
                        line + 1
                    );
                }
            }
        }
    }
}
