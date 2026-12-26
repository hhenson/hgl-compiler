//! Run the package script's native cache selection and publication (#3411, #3414).
//! Only the native build and bundle audits have stand-ins.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

#[test]
fn package_restores_only_the_snapshot_that_was_built() {
    let scratch = tempfile::tempdir().unwrap();
    // Packed tests carry the tool one directory above the test programs.
    let program = std::env::current_exe().unwrap();
    let packed = program.parent().unwrap().join("../hgl_build_tool");
    let tool = if packed.is_file() {
        packed
    } else {
        env!("CARGO_BIN_EXE_hgl_build_tool").into()
    };
    let output = Command::new("/bin/bash")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .args(["-c", include_str!("release_cache.sh"), "release_cache.sh"])
        .arg(tool)
        .arg(scratch.path().canonicalize().unwrap())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    for (case, expected, mode) in [
        ("switched", "A", 0o600),
        ("revised", "B", 0o600),
        ("restored", "B", 0o600),
        ("public", "B", 0o644),
        ("public-hit", "B", 0o644),
        ("dangling", "B", 0o644),
    ] {
        for tree in ["release", "debug/libexec/hgraph-debug"] {
            let notice = scratch
                .path()
                .join(case)
                .join(tree)
                .join("licenses/fmt/LICENSE");
            assert_eq!(
                fs::read_to_string(&notice).unwrap(),
                expected,
                "{case} {tree}"
            );
            assert_eq!(
                fs::metadata(&notice).unwrap().permissions().mode() & 0o777,
                mode,
                "{case} {tree}"
            );
        }
    }
}
