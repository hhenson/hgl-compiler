//! Which test programs take in a file of `runtime/` (#5379). A pull request's
//! pack builds these for a changed runtime file, and not the whole workspace.
//!
//! A program takes in what it embeds, what its crate's build script carries, what
//! it has of another crate that carries files, and what it opens when it runs.
//! A file that is only a Rust module of a program is not here:
//! `test_pack/selection.rs` follows modules from Cargo's targets, and finds the
//! programs of a changed manifest there. `step_inputs` compares the list with the
//! sources, file by file.

use std::collections::BTreeSet;

/// Each program, by its name in a pack, with the files that it takes in: a path
/// from the workspace's root, or a folder with `/**` for all that is in it. An
/// ending after that leaves out the folder's other files, and a row that starts
/// with `!` the one that it names.
pub(super) const READERS: &[(&str, &[&str])] = &[
    (
        "hgl_build_tool-bin-hgl_build_tool",
        &["runtime/hgraph/**", "runtime/rust/**"],
    ),
    (
        "hgl_build_tool-test-baseline",
        &["runtime/rust/tests/baseline/**"],
    ),
    ("hgl_build_tool-test-hgraph_commit", &["runtime/hgraph/**"]),
    (
        "hgl_cli-test-hgraph",
        &["runtime/hgraph/**", "runtime/rust/tests/baseline/**"],
    ),
    (
        "hgl_cli-test-rule_table",
        &[
            "runtime/hgraph/**.cpp",
            "runtime/hgraph/**.h",
            "runtime/rust/**.rs",
        ],
    ),
    ("hgl_format-test-corpus", &["runtime/**.hgl"]),
    (
        "hgl_hgraph-lib-hgl_hgraph",
        &["runtime/hgraph/**", "!runtime/hgraph/.clang-format"],
    ),
    (
        "hgl_hgraph-test-emit",
        &[
            "runtime/hgraph/include/**",
            "runtime/hgraph/src/made.cpp",
            "runtime/hgraph/tests/lent_outputs.inc",
        ],
    ),
    (
        "hgl_hgraph-test-generic_fields",
        &["runtime/hgraph/include/**"],
    ),
    (
        "hgl_hgraph-test-switch_references",
        &["runtime/hgraph/include/**"],
    ),
    (
        "hgl_hgraph_driver-lib-hgl_hgraph_driver",
        &["runtime/hgraph/**", "!runtime/hgraph/.clang-format"],
    ),
    (
        "hgl_rust-lib-hgl_rust",
        &[
            "runtime/hgraph/tests/**_cases.inc",
            "runtime/rust/src/**.rs",
            "runtime/rust/test_host/src/**.rs",
            "runtime/rust/tests/baseline/windows.hgl",
            "runtime/rust/tests/common/**.rs",
        ],
    ),
    (
        "hgl_rust-test-runtime",
        &[
            "runtime/hgraph/tests/**_cases.inc",
            "runtime/rust/Cargo.toml",
            "runtime/rust/src/**.rs",
            "runtime/rust/test_host/Cargo.toml",
            "runtime/rust/test_host/src/**.rs",
            "runtime/rust/tests/common/**.rs",
        ],
    ),
    (
        "hgl_rust_driver-lib-hgl_rust_driver",
        &[
            "runtime/hgraph/tests/**_cases.inc",
            "runtime/rust/alloc_count/src/lib.rs",
            "runtime/rust/ci/passing_cases.toml",
            "runtime/rust/src/**.rs",
            "runtime/rust/test_host/src/**.rs",
            "runtime/rust/tests/baseline/activity.hgl",
            "runtime/rust/tests/baseline/given.hgl",
            "runtime/rust/tests/baseline/hgraph.txt",
            "runtime/rust/tests/baseline/waits.hgl",
            "runtime/rust/tests/baseline/windows.hgl",
            "runtime/rust/tests/common/**.rs",
        ],
    ),
    (
        "hgl_source_checks-lib-hgl_source_checks",
        &["runtime/rust/net/src/**"],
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
    ("io-lib-hgl_io", &["runtime/rust/io/src/**.rs"]),
    ("rust-lib-hgl_engine", &["runtime/rust/src/**.rs"]),
    ("rust-test-graph", &["runtime/rust/tests/baseline/keys.hgl"]),
    ("rust-test-types", &["runtime/hgraph/tests/value_cases.inc"]),
];

/// Whether `path` is the file that `pattern` names, or one that it has of a folder.
pub(crate) fn covers(pattern: &str, path: &str) -> bool {
    match pattern.split_once("**") {
        // The folder keeps its `/`, so that `net` does not take in `net_tcp`.
        Some((folder, ending)) => path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.ends_with(ending)),
        None => path == pattern,
    }
}

/// Whether a program with these `patterns` in [`READERS`] takes in the file `path`.
pub(super) fn takes_in(patterns: &[&str], path: &str) -> bool {
    let left_out = |pattern: &str| pattern.strip_prefix('!') == Some(path);
    patterns.iter().any(|pattern| covers(pattern, path))
        && !patterns.iter().any(|pattern| left_out(pattern))
}

/// The programs that take in the file `path`, also where it is gone.
pub(crate) fn runtime_programs(path: &str) -> BTreeSet<String> {
    READERS
        .iter()
        .filter(|(_, patterns)| takes_in(patterns, path))
        .map(|(program, _)| (*program).to_owned())
        .collect()
}
