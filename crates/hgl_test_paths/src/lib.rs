//! Paths and file copies for workspace tests and the build tool that runs them.
//! A packed command and all its descendants inherit the unpacked tree root.

use std::path::{Path, PathBuf};

pub mod copy;

/// Read a Cargo path at the call site, where Cargo supplies the fallback.
/// Each invocation keeps its path so callers can borrow it like a literal.
#[macro_export]
macro_rules! path {
    ($key:literal) => {{
        static PATH: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
        PATH.get_or_init(|| $crate::resolve($key, env!($key)))
            .as_path()
    }};
}

/// Resolve a path for [`path!`]. The pack keeps the workspace layout but
/// collects executables from all profiles under `target/debug`.
pub fn resolve(key: &str, compiled: &str) -> PathBuf {
    let Some(tree) = std::env::var_os("HGL_TEST_ROOT") else {
        return std::env::var_os(key).map_or_else(|| compiled.into(), PathBuf::from);
    };
    let tree = PathBuf::from(tree);
    match key {
        "CARGO_MANIFEST_DIR" => {
            let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .nth(2)
                .unwrap();
            tree.join(
                Path::new(compiled)
                    .strip_prefix(workspace)
                    .expect("workspace crate"),
            )
        }
        "CARGO_TARGET_TMPDIR" => tree.join("target/tmp"),
        _ => tree.join("target/debug").join(
            key.strip_prefix("CARGO_BIN_EXE_")
                .expect("Cargo executable"),
        ),
    }
}
