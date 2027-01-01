//! Assemble the capture fixture and its pinned helpers for checking and SDK tests.

/// ERR-8, SOURCE-3: use the pinned programs with the revised assertions.
/// Each Core part starts with its helpers, then the first documented test.
pub(super) fn capture_source() -> String {
    let mut source =
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/probe.captured_function.hgl")
            .to_owned();
    for part in [
        hgl_test_paths::fixture!("spec/hgl_core/tests/conformance/runtime/captured_failures.hgl"),
        hgl_test_paths::fixture!("spec/hgl_core/tests/conformance/runtime/capture_progress.hgl"),
        hgl_test_paths::fixture!("spec/hgl_core/tests/conformance/runtime/error_provenance.hgl"),
    ] {
        let (_, body) = part.split_once('\n').expect("module header");
        source.push_str(body.split_once("/**").expect("first test").0);
    }
    let spec =
        include_str!("../../../../../spec/hgl_spec/spec/language/control-flow-and-sources.md");
    let (_, prices) = spec
        .split_once("module examples.closing_prices\n")
        .expect("closing prices");
    source.push_str(prices.split_once("```").expect("end of module").0);
    source
}
