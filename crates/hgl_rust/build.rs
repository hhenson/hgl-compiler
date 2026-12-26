//! Puts the Rust sources that every generated program needs into the crate,
//! and the oldest Rust that builds them.
//!
//! An installed `hgl` has no checkout of the repository and builds with no
//! network, so it carries them, as `hgl_hgraph` carries `runtime/hgraph`. This
//! writes `runtime_files.rs` into Cargo's output directory, which
//! `src/runtime.rs` includes: each source file's path in a generated workspace,
//! and its text. The manifests there are not those of this repository, which
//! take fields from its workspace: the build driver writes them.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// The directory of each carried crate in a generated workspace's `runtime`
/// (`src/runtime.rs` says the rest of it), and here.
const CARRIED: [(&str, &str); 3] = [
    ("engine", "runtime/rust"),
    ("test_host", "runtime/rust/test_host"),
    ("value_rules", "crates/hgl_value_rules"),
];

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("set by Cargo"));
    let root = manifest.join("../..");
    let mut files = Vec::new();
    for (name, directory) in CARRIED {
        let sources = root.join(directory).join("src");
        println!("cargo::rerun-if-changed={}", sources.display());
        collect(&sources, &format!("runtime/{name}/src"), &mut files);
    }
    // The engine's unit tests share these helpers with its integration tests.
    let helpers = root.join("runtime/rust/tests/common");
    println!("cargo::rerun-if-changed={}", helpers.display());
    collect(&helpers, "runtime/engine/tests/common", &mut files);

    // The value-rule tests share these cases with hgraph's C++ tests. Keep
    // their paths relative to `crates/hgl_value_rules/src` in the emitted tree.
    for suite in ["scalar", "temporal", "text"] {
        let path = format!("runtime/hgraph/tests/{suite}_cases.inc");
        let source = root.join(&path);
        println!("cargo::rerun-if-changed={}", source.display());
        files.push((
            path,
            source
                .canonicalize()
                .expect("the shared test cases are there"),
        ));
    }
    files.sort();
    let mut text = String::from("&[\n");
    for (path, source) in &files {
        // `{:?}` writes a Rust string literal, escapes included.
        let source = source.display().to_string();
        writeln!(text, "    ({path:?}, include_str!({source:?})),")
            .expect("writing to a string cannot fail");
    }
    text.push(']');
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("set by Cargo"));
    fs::write(out.join("runtime_files.rs"), text).expect("the output directory is writable");

    let toolchain = root.join("rust-toolchain.toml");
    println!("cargo::rerun-if-changed={}", toolchain.display());
    let text = fs::read_to_string(toolchain).expect("the toolchain file is readable");
    println!("cargo::rustc-env=HGL_OLDEST_RUST={}", pinned(&text));
}

/// The release that `rust-toolchain.toml` pins, such as `1.100.0`.
fn pinned(toolchain: &str) -> &str {
    let channel = toolchain
        .lines()
        .find_map(|line| line.strip_prefix("channel = \"")?.strip_suffix('"'))
        .expect("the toolchain file has a channel");
    assert!(
        channel.split('.').all(|part| part.parse::<u32>().is_ok()),
        "the channel {channel} is no release, so it is no oldest version"
    );
    channel
}

/// Every Rust file under `directory`, with its path under `to`.
fn collect(directory: &Path, to: &str, files: &mut Vec<(String, PathBuf)>) {
    for entry in fs::read_dir(directory).expect("the carried sources are readable") {
        let path = entry.expect("the carried sources are readable").path();
        let name = path.file_name().expect("an entry has a name");
        let to = format!("{to}/{}", name.to_string_lossy());
        if path.is_dir() {
            collect(&path, &to, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let path = fs::canonicalize(&path).expect("the file is there");
            files.push((to, path));
        }
    }
}
