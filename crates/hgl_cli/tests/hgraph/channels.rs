//! The channels that native adaptors serve, built and run on hgraph in real
//! time (SVC-12 to SVC-20, SVC-30, SVC-32, SVC-33, SVC-40, SVC-47, hgl-compiler#2001):
//! the emitted calls, runs and conversions beside the library's own tests of
//! the connector, and what crosses at any depth (TYPE-16, #2483), a request's key among it
//! (CSVC-6, #2832), and the offers of deltas that join (CSVC-20, #2483). In the
//! integration tier.

use std::process::Command;

use super::{scratch, sdk_named, text, write};

const FIXTURE: [(&str, &str); 8] = [
    (
        "src/channels.hgl",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.channels/channels.hgl"),
    ),
    (
        "src/chosen.hgl",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.channels/chosen.hgl"),
    ),
    (
        "src/kinds.hgl",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.channels/kinds.hgl"),
    ),
    (
        "src/failing.hgl",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.channels/failing.hgl"),
    ),
    (
        "src/live.hgl",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.channels/live.hgl"),
    ),
    (
        "src/shapes.hgl",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.channels/shapes.hgl"),
    ),
    (
        "src/keys.hgl",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.channels/keys.hgl"),
    ),
    (
        "src/streams.hgl",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.channels/streams.hgl"),
    ),
];

/// The providers, each written over the source that `hgl prepare` creates.
const PROVIDERS: [(&str, &str); 4] = [
    (
        "native/hgraph/demo/channels.cpp",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.channels/channels.cpp"),
    ),
    (
        "native/hgraph/demo/channels/shapes.cpp",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.channels/shapes.cpp"),
    ),
    (
        "native/hgraph/demo/channels/keys.cpp",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.channels/keys.cpp"),
    ),
    (
        "native/hgraph/demo/channels/streams.cpp",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.channels/streams.cpp"),
    ),
];

/// Each case moves on by what has been heard, and so does the end of its run:
/// a run's `length` is a guard, and the clock decides no outcome.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn native_adaptors_run_in_real_time_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("native-channels");
    write(&root, "hgl.toml", "source = ['src']\n");
    for (file, written) in FIXTURE {
        write(&root, file, written);
    }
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
    for (file, written) in PROVIDERS {
        write(&root, file, written);
    }

    let (status, said) = hgl(&["test", "--integration", "--target", "hgraph"]);
    assert_eq!(status, Some(1), "{said}");
    for wanted in [
        "executable cases: 57 passed, 8 failed, 0 not run",
        // SVC-13 item 2, RUN-4.
        "failing.hgl:14:9: a graph has a second call of the channel demo.channels::wire",
        // SVC-20 item 1.
        "failing.hgl:19:9: `max_pending` is more than zero, and this is 0",
        // SVC-16 item 4.
        "failing.hgl:24:9: `max_burst` is 9, above the `max_pending` of 8 that wire is bound with",
        // CSVC-9, CSVC-30.
        "failing.hgl:29:9: its `make` gives no adaptor (in socket serving wire, start",
        // SVC-13 item 2: the two calls name two instances.
        "failing.hgl:41:9: a graph has a second call of the channel demo.channels::link",
        "failing.hgl:48:9: a channel member is read without a composed call",
        "failing.hgl:57:9: a channel member is read without a composed call",
        "failing.hgl:69:9: a channel member is read without a composed call",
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
