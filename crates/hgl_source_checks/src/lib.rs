//! The checks that only read this repository's source files (#5594).
//!
//! It sits outside the compiler pipeline and uses no crate of the compiler, so
//! a wrong table or a file that is too long is reported in seconds, before any
//! stage is compiled:
//!
//! ```sh
//! cargo test -p hgl_source_checks
//! ```
//!
//! Each check is a test, so the test harness finds and names it and no list of
//! the checks is kept. A new check that needs only the text of the sources goes
//! here. One that runs compiler code stays with its crate and is named in
//! `crates/hgl_build_tool/src/list_checks.rs`.

pub mod file_length;

// `cfg(test)`: these modules are compiled for the tests alone.
#[cfg(test)]
mod analyser_layers;
#[cfg(test)]
mod cli_targets;
#[cfg(test)]
mod engine_memory;
#[cfg(test)]
mod format_dependencies;
#[cfg(test)]
mod hgraph_boundary;
#[cfg(test)]
mod net_layers;
#[cfg(test)]
mod rust_boundary;

/// The directory `path` of the workspace, in the checkout or an unpacked tree.
#[cfg(test)]
fn workspace(path: &str) -> std::path::PathBuf {
    // This crate is two levels below the workspace's root.
    hgl_test_paths::path!("CARGO_MANIFEST_DIR")
        .join("../..")
        .join(path)
}
