//! Which test programs take in a file of `runtime/` (#5379). A pull request's
//! pack builds these for a changed runtime file, and not the whole workspace.
//!
//! A program takes in what it embeds, what its crate's build script carries and
//! what it opens when it runs. The Rust modules of the runtime's own crates are
//! not here: `test_pack/selection.rs` follows them from Cargo's targets.
//! `step_inputs` compares the list with the sources.

use std::collections::BTreeSet;

/// Each program, by its name in a pack, with the files that it takes in: a path
/// from the workspace's root, or a folder with `/**` for all that is in it.
pub(super) const READERS: &[(&str, &[&str])] = &[
    (
        "hgl_build_tool-bin-hgl_build_tool",
        &["runtime/hgraph/**", "runtime/rust/**"],
    ),
    (
        "hgl_build_tool-test-baseline",
        &[
            "runtime/rust/tests/baseline/**",
            "runtime/rust/tests/common/**",
        ],
    ),
    ("hgl_build_tool-test-hgraph_commit", &["runtime/hgraph/**"]),
    (
        "hgl_cli-test-hgraph",
        &["runtime/hgraph/**", "runtime/rust/**"],
    ),
    (
        "hgl_cli-test-rule_table",
        &["runtime/hgraph/**", "runtime/rust/**"],
    ),
    (
        "hgl_format-test-corpus",
        &["runtime/rust/tests/baseline/**"],
    ),
    ("hgl_hgraph-lib-hgl_hgraph", &["runtime/hgraph/**"]),
    (
        "hgl_hgraph-test-emit",
        &[
            "runtime/hgraph/include/hglrt/given.h",
            "runtime/hgraph/src/made.cpp",
        ],
    ),
    // It builds the library from the sources that `hgl_hgraph` carries.
    (
        "hgl_hgraph_driver-lib-hgl_hgraph_driver",
        &["runtime/hgraph/**"],
    ),
    (
        "hgl_rust-lib-hgl_rust",
        &[
            "runtime/hgraph/tests/**",
            "runtime/rust/src/**",
            "runtime/rust/test_host/src/**",
            "runtime/rust/tests/baseline/windows.hgl",
            "runtime/rust/tests/common/**",
        ],
    ),
    (
        "hgl_rust-test-runtime",
        &[
            "runtime/rust/Cargo.toml",
            "runtime/rust/test_host/Cargo.toml",
        ],
    ),
    (
        "hgl_rust_driver-lib-hgl_rust_driver",
        &[
            "runtime/rust/alloc_count/src/lib.rs",
            "runtime/rust/ci/passing_cases.toml",
            "runtime/rust/tests/baseline/activity.hgl",
            "runtime/rust/tests/baseline/given.hgl",
            "runtime/rust/tests/baseline/hgraph.txt",
            "runtime/rust/tests/baseline/waits.hgl",
            "runtime/rust/tests/baseline/windows.hgl",
        ],
    ),
    (
        "hgl_value_rules-lib-hgl_value_rules",
        &[
            "runtime/hgraph/tests/bytes_cases.inc",
            "runtime/hgraph/tests/conversion_cases.inc",
            "runtime/hgraph/tests/scalar_cases.inc",
            "runtime/hgraph/tests/temporal_cases.inc",
            "runtime/hgraph/tests/tenor_cases.inc",
            "runtime/hgraph/tests/text_cases.inc",
        ],
    ),
    ("rust-test-graph", &["runtime/rust/tests/baseline/keys.hgl"]),
    ("rust-test-types", &["runtime/hgraph/tests/value_cases.inc"]),
];

/// Whether `path` is the file that `pattern` names, or is in its folder.
pub(super) fn covers(pattern: &str, path: &str) -> bool {
    match pattern.strip_suffix("**") {
        // The folder keeps its `/`, so that `net` does not take in `net_tcp`.
        Some(folder) => path.starts_with(folder),
        None => path == pattern,
    }
}

/// The programs that take in the file `path`, also where it is gone.
pub(crate) fn runtime_programs(path: &str) -> BTreeSet<String> {
    READERS
        .iter()
        .filter(|(_, patterns)| patterns.iter().any(|pattern| covers(pattern, path)))
        .map(|(program, _)| (*program).to_owned())
        .collect()
}
