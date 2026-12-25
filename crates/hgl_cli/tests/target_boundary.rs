//! Keeps concrete targets and native build tools out of the CLI source (#1255).

use std::fs;
use std::path::Path;

use walkdir::WalkDir;

#[test]
fn cli_sources_do_not_name_target_dependencies() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let names = ["cmake", "ninja", "hgraph", "hgl-rust", "hgl_rust"];
    let mut violations = Vec::new();

    for entry in WalkDir::new(&root).min_depth(1).sort_by_file_name() {
        let entry = entry.expect("the CLI source tree is readable");
        let path = entry.path();
        let relative = path.strip_prefix(&root).expect("entry is under src");
        let filename = entry.file_name().to_string_lossy().to_ascii_lowercase();
        for name in names {
            if filename.contains(name) {
                violations.push(format!("{} names {name}", relative.display()));
            }
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let bytes = fs::read(path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        for (index, line) in String::from_utf8_lossy(&bytes).lines().enumerate() {
            let line = line.to_ascii_lowercase();
            for name in names {
                if line.contains(name) {
                    violations.push(format!("{}:{} names {name}", relative.display(), index + 1));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Keep target names in the target registry or driver.\n{}",
        violations.join("\n"),
    );
}
