//! SVC-11, SVC-27, SVC-49. Check channel failures, applications and real-time services on hgraph.

use super::{hgl_in, scratch, sdk_named, text, write};

/// Runs `hgl` with `arguments` over `files`, written into the directory
/// `name`: what it printed, once it ended with success.
fn printed(name: &str, arguments: &[&str], files: &[(&str, &str)]) -> String {
    let root = scratch(name);
    let written: Vec<String> = files
        .iter()
        .map(|(file, program)| write(&root, file, program))
        .collect();
    let arguments: Vec<&str> = arguments
        .iter()
        .copied()
        .chain(written.iter().map(String::as_str))
        .collect();
    let output = hgl_in(&arguments, &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    stdout
}

/// SVC-49 item 4, ERR-1: an `ok` of `failed` ends the run with a failure.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_status_with_no_error_fails_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("channel-failed");
    let program = write(
        &root,
        "failed.hgl",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.channel_failure.hgl"),
    );
    let output = hgl_in(&["test", "--target", "hgraph", &program], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(output.status.code(), Some(1), "{stdout}");
    for told in [
        "a channel's status is set to an `ok` of `failed`, which carries no error (SVC-49)",
        "executable cases: 0 passed, 1 failed, 0 not run",
    ] {
        assert!(stdout.contains(told), "{stdout}");
    }
}

/// SVC-11, SVC-27: an application that binds an adaptor, simulated.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_application_binds_an_adaptor_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    // RUN-6, UNIT-14: topped adds the bound limit to each tick.
    // An omitted start selects 7, an explicitly supplied one selects 8.
    let files = [
        ("service_runs.hgl", SERVICE_RUNS),
        (
            "simulated.hgl",
            hgl_test_paths::fixture!(
                "crates/hgl_cli/tests/fixtures/demo.service_runs/simulated.hgl"
            ),
        ),
    ];
    assert_eq!(
        printed("service-application", &["run"], &files),
        "1970-01-01T00:00:00.001001Z  8
1970-01-01T00:00:00.002001Z  9
ran demo.service_runs.simulated on hgraph: 2 publications
"
    );
    assert_eq!(
        printed(
            "service-application-start",
            &["run", "--config", "start=@2026-01-02T00:00:00.000001Z"],
            &files,
        ),
        "2026-01-02T00:00:00.001001Z  9
2026-01-02T00:00:00.002001Z  10
ran demo.service_runs.simulated on hgraph: 2 publications
"
    );
}

/// The module of the applications and the integration tests below.
const SERVICE_RUNS: &str =
    hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.service_runs/service_runs.hgl");

/// SVC-27, CSVC-5, CSVC-12, CSVC-16, CSVC-38: what crosses a feedback, what
/// times out, a channel's arrivals and its status do so in real time as in a
/// simulation. In the integration tier.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn services_run_in_real_time_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let stdout = printed(
        "service-live-tests",
        &["test", "--integration-only", "--target", "hgraph"],
        &[("service_runs.hgl", SERVICE_RUNS)],
    );
    assert!(
        stdout.contains("executable cases: 4 passed, 0 failed, 0 not run"),
        "{stdout}"
    );
    let stdout = printed(
        "service-live-application",
        &["run"],
        &[
            ("service_runs.hgl", SERVICE_RUNS),
            (
                "live.hgl",
                hgl_test_paths::fixture!(
                    "crates/hgl_cli/tests/fixtures/demo.service_runs/live.hgl"
                ),
            ),
        ],
    );
    assert!(
        stdout.ends_with("ran demo.service_runs.live on hgraph: 2 publications\n"),
        "{stdout}"
    );
}
