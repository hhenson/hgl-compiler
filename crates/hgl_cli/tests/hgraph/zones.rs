//! Checks timezone literals and temporal ports on the hgraph SDK.

use super::{hgl_in, scratch, sdk_named, text, write};

/// LEX-12: "The selected run provider checks exact catalog membership and
/// offset consistency." A zone the provider's catalogue does not have,
/// of a `timezone`, a `zoned_time` and a `zoned_datetime`, and an offset
/// that is not the zone's at the instant written, fail where the literal
/// is evaluated; an offset that is the zone's does not.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_zone_literal_is_checked_by_the_run_provider() {
    if !sdk_named() {
        return;
    }
    let root = scratch("zones");
    let file = write(
        &root,
        "src/demo.zones.hgl",
        concat!(
            "module demo.zones\n",
            "test a_zone_not_in_the_catalogue {\n",
            "    let zone = @[Nowhere/Atlantis]\n",
            "    assert zone == zone\n",
            "}\n",
            "test a_time_in_a_zone_not_in_the_catalogue {\n",
            "    let opening = @09:30[Nowhere/Atlantis]\n",
            "    assert opening == opening\n",
            "}\n",
            "test an_instant_in_a_zone_not_in_the_catalogue {\n",
            "    let at = @2026-09-03T09:30+01:00[Nowhere/Atlantis]\n",
            "    assert at == at\n",
            "}\n",
            "test an_offset_the_zone_does_not_have {\n",
            "    let at = @2026-09-03T08:30+00:00[Europe/London]\n",
            "    assert at == at\n",
            "}\n",
            "test an_offset_the_zone_has {\n",
            "    let at = @2026-09-03T09:30+01:00[Europe/London]\n",
            "    assert at == @2026-09-03T09:30+01:00[Europe/London]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
    let absent = "date_time.zone_resolution: the zone `Nowhere/Atlantis` is not in the run provider's zone catalogue";
    for (test, line, message) in [
        ("a_zone_not_in_the_catalogue", 3, absent),
        ("a_time_in_a_zone_not_in_the_catalogue", 7, absent),
        ("an_instant_in_a_zone_not_in_the_catalogue", 11, absent),
        (
            "an_offset_the_zone_does_not_have",
            15,
            "date_time.zone_resolution: the offset of `2026-09-03T08:30:00` is not the offset of the zone `Europe/London` at that time",
        ),
    ] {
        let row = format!("FAILED   executable  demo.zones::{test}\n    {file}:{line}:");
        let at = stdout
            .find(&row)
            .unwrap_or_else(|| panic!("{row}\n{stdout}"));
        let reason = stdout[at + row.len()..].lines().next().unwrap_or_default();
        assert!(reason.contains(message), "{stdout}");
    }
    assert!(
        stdout.contains("passed   executable  demo.zones::an_offset_the_zone_has"),
        "{stdout}"
    );
}

/// TYPE-2: a `timezone` and a `zoned_time` scalar port replay and record
/// each supplied value, and a delta read of one replays it (hgl-compiler
/// #957); a window of either holds its arrivals (TYPE-11, which #957's
/// scalar connection representation was the only lack for).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn timezone_and_zoned_time_ports_replay_and_record_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("timezone_ports");
    let zone = write(
        &root,
        "src/audit/timezone_trace.hgl",
        concat!(
            "module audit.timezone_trace\n",
            "fn zone(x: timezone) -> timezone => x\n",
            "test native_case { assert eval zone(x: [@[UTC]]) == [@[UTC]] }\n",
        ),
    );
    let time = write(
        &root,
        "src/audit/zoned_time_trace.hgl",
        concat!(
            "module audit.zoned_time_trace\n",
            "fn time_at(x: zoned_time) -> zoned_time => x\n",
            "test native_case { assert eval time_at(x: [@09:30[UTC]]) == [@09:30[UTC]] }\n",
        ),
    );
    let ports = write(
        &root,
        "src/audit/temporal_ports.hgl",
        concat!(
            "module audit.temporal_ports\n",
            "\n",
            "# A supplied timezone or zoned_time replays as the scalar it is,\n",
            "# and its trace records each published value whole (TYPE-2), as a\n",
            "# delta read of it does.\n",
            "fn zone_delta(x: timezone) -> timezone { when { return delta_value(x) } }\n",
            "fn time_delta(x: zoned_time) -> zoned_time { when { return delta_value(x) } }\n",
            "\n",
            "# An ordinary timezone or zoned_time wired as a constant connection\n",
            "# publishes once (FN-3).\n",
            "fn same_zone(held: timezone, supplied: timezone) -> timezone => supplied\n",
            "fn constant_zone(x: timezone) -> timezone => same_zone(x, @[UTC])\n",
            "fn same_time(held: zoned_time, supplied: zoned_time) -> zoned_time => supplied\n",
            "fn constant_time(x: zoned_time) -> zoned_time => same_time(x, @09:30[UTC])\n",
            "\n",
            "# A window of either holds its arrivals and replays them (TYPE-11).\n",
            "fn zone_window(x: timezone) -> rolling_window<timezone, 2> { when { return x } }\n",
            "fn time_window(x: zoned_time) -> rolling_window<zoned_time, 3us, 0s> { when { return x } }\n",
            "\n",
            "test zone_delta_replays {\n",
            "    assert eval zone_delta(x: [@[UTC], @[Europe/London]]) == [@[UTC], @[Europe/London]]\n",
            "}\n",
            "test time_delta_replays {\n",
            "    assert eval time_delta(x: [@09:30[UTC], @10:45[Europe/London]]) ==\n",
            "        [@09:30[UTC], @10:45[Europe/London]]\n",
            "}\n",
            "test a_zone_is_a_constant_connection {\n",
            "    assert eval constant_zone(x: [@[Europe/London]]) == [@[UTC]]\n",
            "}\n",
            "test a_time_is_a_constant_connection {\n",
            "    assert eval constant_time(x: [@10:45[Europe/London]]) == [@09:30[UTC]]\n",
            "}\n",
            "test a_zone_window_records_arrivals {\n",
            "    assert eval zone_window(x: [@[UTC], @[Europe/London]]) == [@[UTC], @[Europe/London]]\n",
            "}\n",
            "test a_time_window_records_arrivals {\n",
            "    assert eval time_window(x: [@09:30[UTC], @10:45[UTC]]) ==\n",
            "        [@09:30[UTC], @10:45[UTC]]\n",
            "}\n",
        ),
    );
    let output = hgl_in(
        &["test", &zone, &time, &ports, "--target", "hgraph"],
        &[],
        &[],
    );
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        "passed   executable  audit.temporal_ports::zone_delta_replays\n\
         passed   executable  audit.temporal_ports::time_delta_replays\n\
         passed   executable  audit.temporal_ports::a_zone_is_a_constant_connection\n\
         passed   executable  audit.temporal_ports::a_time_is_a_constant_connection\n\
         passed   executable  audit.temporal_ports::a_zone_window_records_arrivals\n\
         passed   executable  audit.temporal_ports::a_time_window_records_arrivals\n\
         passed   executable  audit.timezone_trace::native_case\n\
         passed   executable  audit.zoned_time_trace::native_case\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 8 passed, 0 failed, 0 not run\n"
    );
}
