//! CTRL-2, RUN-4. Check a failed field default in a selected temporal arm on hgraph.

use super::{hgl_in, scratch, sdk_named, text, write};

/// CTRL-5, CTRL-10: both wiring-time guards must hold to skip the block tail.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn wiring_time_block_returns_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("wiring-time-block-returns");
    let file = write(
        &root,
        "m.hgl",
        include_str!("../../../hgl_lower/src/tests/selection/wiring_time_block.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 2 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// CTRL-2, FN-9, RUN-4, UNIT-7 (#2125): an unselected temporal arm whose
/// construction leaves out a field with a fallible default (a zone not in
/// the catalogue, a `set<any>` holding an `f64`, an enum from no member's
/// number) does not fail the parent's construction. Selected, the arm
/// raises `enum.no_member` and `key.unstable`, and the zone fails with the
/// run provider's message (LEX-12).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn omitted_fallible_field_defaults_run_on_selection() {
    if !sdk_named() {
        return;
    }
    let root = scratch("omitted-fallible-field-default");
    let file = write(
        &root,
        "audit.omitted_fallible_field_default.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/audit.omitted_fallible_field_default.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 2 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );

    let zoned = write(
        &root,
        "audit.selected_zone_default.hgl",
        concat!(
            "module audit.selected_zone_default\n",
            "struct BadZone { zone: timezone = @[Nowhere/Atlantis] }\n",
            "fn zoned(value: i64, const at: BadZone) -> i64 { when { return value } }\n",
            "fn bad_zone(open: bool, n: i64) -> i64 {\n",
            "    if open { return zoned(n, BadZone()) }\n",
            "    return 0\n",
            "}\n",
            "test selected_bad_zone {\n",
            "    assert eval bad_zone(open: [false, true], n: [1]) == [0, 1]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &zoned, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let row = format!(
        "FAILED   executable  audit.selected_zone_default::selected_bad_zone\n    {zoned}:"
    );
    let at = stdout
        .find(&row)
        .unwrap_or_else(|| panic!("{row}\n{stdout}"));
    let reason = stdout[at + row.len()..].lines().next().unwrap_or_default();
    assert!(
        reason.contains("the zone `Nowhere/Atlantis` is not in the run provider's zone catalogue"),
        "{stdout}"
    );
    assert!(
        stdout.ends_with("executable cases: 0 passed, 1 failed, 0 not run\n"),
        "{stdout}"
    );
}
