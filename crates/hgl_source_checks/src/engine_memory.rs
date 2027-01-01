//! The limits of the engine's one module with `unsafe`, `runtime/rust/src/memory.rs`
//! (`docs/design/hgl-rust/DESIGN.md`, the unsafe core).

/// The engine's sources, from the workspace's root.
const SOURCES: &str = "runtime/rust/src";

/// The number of lines of `file`, a path below [`SOURCES`].
fn lines(file: &str) -> usize {
    let path = crate::workspace(SOURCES).join(file);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    text.lines().count()
}

/// The files of the module stay small enough to be read as a whole
/// (hgl-compiler#3037).
#[test]
fn the_module_is_at_most_1070_lines() {
    let files = [
        "memory.rs",
        "memory/link.rs",
        "memory/records.rs",
        "memory/slab.rs",
    ];
    let lines: usize = files.iter().map(|file| lines(file)).sum();
    assert!(lines <= 1070, "{lines} lines");
}

/// The file that establishes which types can lie in frames has its own limit.
#[test]
fn registrations_are_at_most_150_lines() {
    let lines = lines("stored.rs");
    assert!(lines <= 150, "{lines} lines");
}

/// Audit source as well as the crate lint, which a local attribute can override.
#[test]
fn unsafe_stays_in_memory_and_stored() {
    let src = crate::workspace(SOURCES);
    assert!(src.join("lib.rs").is_file(), "missing engine sources");
    let allowed = [
        "memory.rs",
        "memory/link.rs",
        "memory/records.rs",
        "memory/slab.rs",
        "memory/tests.rs",
        "stored.rs",
    ];
    let mut directories = vec![src.clone()];
    while let Some(directory) = directories.pop() {
        for entry in directory.read_dir().unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if allowed.iter().any(|file| path == src.join(file)) {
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
