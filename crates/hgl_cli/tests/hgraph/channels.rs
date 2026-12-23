//! The channels that native adaptors serve, built and run on hgraph in real
//! time (SVC-12 to SVC-20, SVC-30, SVC-33, SVC-40, SVC-47, hgl-compiler#2001):
//! the emitted calls, runs and conversions beside the library's own tests of
//! the connector. In the integration tier.

use std::process::Command;

use super::{scratch, sdk_named, text, write};

const FIXTURE: [(&str, &str); 4] = [
    (
        "src/channels.hgl",
        include_str!("../fixtures/demo.channels/channels.hgl"),
    ),
    (
        "src/kinds.hgl",
        include_str!("../fixtures/demo.channels/kinds.hgl"),
    ),
    (
        "src/failing.hgl",
        include_str!("../fixtures/demo.channels/failing.hgl"),
    ),
    (
        "src/live.hgl",
        include_str!("../fixtures/demo.channels/live.hgl"),
    ),
];

/// Each provider offers what it does in `start` and in `on_input`, and so
/// makes its events before or in a cycle: the `length` of a run only ends it.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn native_adaptors_run_in_real_time_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("channels");
    write(&root, "hgl.toml", "source = ['src']\n");
    for (file, written) in FIXTURE {
        write(&root, file, written);
    }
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
    write(
        &root,
        "native/hgraph/demo/channels.cpp",
        include_str!("../fixtures/demo.channels/channels.cpp"),
    );

    let (status, said) = hgl(&["test", "--integration", "--target", "hgraph"]);
    assert_eq!(status, Some(1), "{said}");
    for wanted in [
        "executable cases: 23 passed, 4 failed, 0 not run",
        // SVC-13 item 2, RUN-4.
        "failing.hgl:14:9: a graph has a second call of the channel demo.channels::wire",
        // SVC-20 item 1.
        "failing.hgl:19:9: `max_pending` is more than zero, and this is 0",
        // SVC-16 item 4.
        "failing.hgl:24:9: `max_burst` is 9, above the `max_pending` of 8 that wire is bound with",
        // CSVC-9, CSVC-30.
        "failing.hgl:29:9: its `make` gives no adaptor (in socket serving wire, start",
    ] {
        assert!(said.contains(wanted), "{wanted:?} in {said}");
    }
    assert!(
        !said.contains("FAILED   executable  demo.channels::"),
        "{said}"
    );

    // SVC-11: an application binds one as a test does.
    let (status, said) = hgl(&["run"]);
    assert_eq!(status, Some(0), "{said}");
    let values: Vec<&str> = said
        .lines()
        .filter_map(|line| line.split_once("Z  "))
        .map(|(_, value)| value)
        .collect();
    assert_eq!(values, ["\"1\"", "\"2\"", "\"7\""], "{said}");
}
