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

/// The text of a fixture, read when the caller is compiled. Its path is from the
/// root of the repository, the same in every file that names it:
/// `fixture!("crates/hgl_cli/tests/fixtures/accepted.hgl")`. A macro that makes
/// the name gives the path in pieces, the first a folder that ends in `/`.
///
/// The caller is a crate in `crates/`: `env!` gives the folder of the crate that
/// the macro is used in, not of this one. Use [`path!`] for a file that a test
/// opens when it runs. The build tool's check of step inputs knows this macro by
/// its name (`list_checks/step_inputs/sources.rs`).
#[macro_export]
macro_rules! fixture {
    ($($piece:literal),+ $(,)?) => {
        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../", $($piece),+))
    };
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
