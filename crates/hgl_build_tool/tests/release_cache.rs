//! Run the package script's native cache selection and publication (#3411, #3414).
//! Only the native build and bundle audits have stand-ins.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The build tool under test.
fn tool() -> &'static Path {
    hgl_test_paths::path!("CARGO_BIN_EXE_hgl_build_tool")
}

/// A file in a temporary checkout copy, which is no repository input.
fn copied_file(copy: &Path, shared: &Path, file: &str) -> PathBuf {
    PathBuf::from(format!("{}/{}/{}", copy.display(), shared.display(), file))
}

/// #3706: the audit's stamp reader and path walk are shared, and lie
/// outside the build tool's own sources. Every other input is the checkout's.
#[test]
fn native_key_tracks_the_shared_stamp_and_path_crate() {
    let scratch = tempfile::tempdir().unwrap();
    let copy = scratch.path();
    let checkout = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../..");
    fs::create_dir(PathBuf::from(format!("{}/crates", copy.display()))).unwrap();
    for entry in fs::read_dir(&checkout).unwrap() {
        let name = entry.unwrap().file_name();
        if name != "crates" {
            let copied = PathBuf::from(format!("{}/{}", copy.display(), name.to_string_lossy()));
            let source =
                PathBuf::from(format!("{}/{}", checkout.display(), name.to_string_lossy()));
            symlink(source, copied).unwrap();
        }
    }
    symlink(
        checkout.join("crates/hgl_build_tool"),
        PathBuf::from(format!("{}/crates/hgl_build_tool", copy.display())),
    )
    .unwrap();
    let shared = Path::new("crates/hgl_stamp_and_path");
    let files = [
        "Cargo.toml",
        "src/lib.rs",
        "src/resolve_path.rs",
        "src/sdk_stamp.rs",
    ];
    fs::create_dir_all(copied_file(copy, shared, "src")).unwrap();
    for file in files {
        fs::copy(
            PathBuf::from(format!(
                "{}/{}/{}",
                checkout.display(),
                shared.display(),
                file
            )),
            copied_file(copy, shared, file),
        )
        .unwrap();
    }
    // A missing probe is no error for this target, so no toolchain is needed.
    let key = || {
        let output = Command::new(tool())
            .current_dir(copy)
            .args(["native-key", "--target", "aarch64-apple-darwin"])
            .env_remove("CFLAGS")
            .env_remove("CXXFLAGS")
            .env_remove("LDFLAGS")
            .env_remove("CPPFLAGS")
            .env_remove("CPATH")
            .env_remove("C_INCLUDE_PATH")
            .env_remove("CPLUS_INCLUDE_PATH")
            .env_remove("CMAKE_C_COMPILER_LAUNCHER")
            .env_remove("CMAKE_CXX_COMPILER_LAUNCHER")
            .env_remove("CMAKE_TOOLCHAIN_FILE")
            .env_remove("HGL_RELEASE_SOURCE_FMT")
            .env_remove("HGL_RELEASE_SOURCE_SPDLOG")
            .env_remove("HGL_RELEASE_SOURCE_SIMDJSON")
            .env_remove("HGL_RELEASE_SOURCE_DATE")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        output.stdout
    };
    let original = key();
    assert_eq!(key(), original);
    for file in files {
        let path = copied_file(copy, shared, file);
        let source = fs::read_to_string(&path).unwrap();
        fs::write(&path, format!("{source}\n")).unwrap();
        assert_ne!(key(), original, "{file}");
        fs::write(&path, source).unwrap();
    }
}

#[test]
fn package_restores_only_the_snapshot_that_was_built() {
    let scratch = tempfile::tempdir().unwrap();
    let output = Command::new("/bin/bash")
        .current_dir(hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../.."))
        .args(["-c", include_str!("release_cache.sh"), "release_cache.sh"])
        .arg(tool())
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
            // A temporary notice is no repository input for the source checker.
            let notice = PathBuf::from(format!(
                "{}/{}/{}/licenses/fmt/LICENSE",
                scratch.path().display(),
                case,
                tree
            ));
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
