//! A generic native function, which one provider defines for every type from the description it is given
//! (NATIVE-7, #5765): inherited fields, defaults, an enum, nested lists and a struct that holds itself.

use std::process::Command;

use super::{scratch, sdk_named, text, write};

const SOURCE: &str =
    hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.described/described.hgl");
const PROVIDER: &str =
    hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.described/described.cpp");

/// Every case of the fixture passes.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_provider_reads_the_description_of_a_type() {
    if !sdk_named() {
        return;
    }
    let root = scratch("described");
    write(&root, "hgl.toml", "source = ['src']\n");
    write(&root, "src/described.hgl", SOURCE);
    let hgl = |arguments: &[&str]| {
        let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
            .current_dir(&root)
            .env(super::common::PROGRESS, "off")
            .args(arguments)
            .output()
            .unwrap();
        let said = text(&output.stdout) + &text(&output.stderr);
        (output.status.code(), said)
    };
    let (status, said) = hgl(&["prepare"]);
    assert_eq!(status, Some(0), "{said}");
    write(&root, "native/hgraph/demo/described.cpp", PROVIDER);
    let (status, said) = hgl(&["test", "--target", "hgraph"]);
    assert_eq!(status, Some(0), "{said}");
    let cases = SOURCE.matches("\ntest ").count();
    let summary = format!("{cases} passed, 0 failed, 0 not run");
    assert!(said.contains(&summary), "{summary} in {said}");
}
