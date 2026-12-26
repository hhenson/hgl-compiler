//! Buffer pools built and run on hgraph (TIME-13, core's CAP-9, #2825): the pool a `bind` gives a native adaptor,
//! which is each run's own, beside the library's tests of a pool. In the integration tier.

use std::process::Command;

use super::{scratch, sdk_named, text, write};

const SOURCE: &str = include_str!("../fixtures/demo.pools/pools.hgl");
const PROVIDER: &str = include_str!("../fixtures/demo.pools/pools.cpp");

/// Every case of the fixture passes. It is run from the pin of core that has `BufferPool` on (hgl_core#825).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn buffer_pools_run_on_the_sdk() {
    let core = hgl_analyser::CORE_FILES;
    if !core
        .iter()
        .any(|(_, text)| text.contains("make_buffer_pool"))
    {
        eprintln!("not run: the pinned core has no `make_buffer_pool` (hgl_core#825)");
        return;
    }
    if !sdk_named() {
        return;
    }
    let root = scratch("pools");
    write(&root, "hgl.toml", "source = ['src']\n");
    write(&root, "src/pools.hgl", SOURCE);
    let hgl = |arguments: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_hgl"))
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
    write(&root, "native/hgraph/demo/pools.cpp", PROVIDER);
    let (status, said) = hgl(&["test", "--integration", "--target", "hgraph"]);
    assert_eq!(status, Some(0), "{said}");
    let summary = format!(
        "{} passed, 0 failed, 0 not run",
        SOURCE.matches("\nintegration_test ").count()
    );
    assert!(said.contains(&summary), "{summary} in {said}");
}
