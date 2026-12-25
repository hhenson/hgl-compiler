//! `bytes` as the runtime library's own type (TYPE-1, #2823): a value in several blocks, made by a provider's C++, in
//! each place a program has for one, equal to the same octets in one block.

use std::path::Path;
use std::process::Command;

use super::{scratch, sdk_named, text, write};

const SOURCE: &str = include_str!("../fixtures/demo.octets/octets.hgl");
const PROVIDER: &str = include_str!("../fixtures/demo.octets/octets.cpp");

/// Runs `hgl` in `project`: its status, and all it says.
fn hgl(project: &Path, arguments: &[&str]) -> (Option<i32>, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_hgl"))
        .current_dir(project)
        .env(super::common::PROGRESS, "off")
        .args(arguments)
        .output()
        .unwrap();
    (
        output.status.code(),
        text(&output.stdout) + &text(&output.stderr),
    )
}

/// TYPE-1, OPS-2: every case of the fixture passes.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn bytes_in_blocks_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("octets");
    write(&root, "hgl.toml", "source = ['src']\n");
    write(&root, "src/octets.hgl", SOURCE);
    let (status, said) = hgl(&root, &["prepare"]);
    assert_eq!(status, Some(0), "{said}");
    write(&root, "native/hgraph/demo/octets.cpp", PROVIDER);
    let (status, said) = hgl(&root, &["test", "--target", "hgraph"]);
    assert_eq!(status, Some(0), "{said}");
    let summary = format!(
        "{} passed, 0 failed, 0 not run",
        SOURCE.matches("\ntest ").count()
    );
    assert!(said.contains(&summary), "{summary} in {said}");
}
