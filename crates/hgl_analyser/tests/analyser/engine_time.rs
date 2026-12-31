//! FMT-9: evaluation-time places depend on the call's graph context.

use crate::common;

use common::module;

/// FMT-2, FMT-6, FMT-9: only a real evaluation-time place needs a cycle.
#[test]
fn graph_clock_lifts_the_value_candidate_without_temporal_arguments() {
    let checked = module(
        r#"fn opening() -> str => format("{engine_time}")
fn named() -> str => format("{engine_time:%T} {n}", n: 7)
fn escaped() -> str => format("{{engine_time}}")
fn wall() -> str => format("{wall_time}")"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    for (name, expected) in [
        ("opening", true),
        ("named", true),
        ("escaped", false),
        ("wall", false),
    ] {
        let mut calls = Vec::new();
        common::visit_selected(&checked, name, |_, _, lifted| calls.push(lifted));
        assert_eq!(calls, [expected], "{name}");
    }
}

#[test]
fn module_pattern_clock_selects_a_temporal_consumer() {
    // FMT-6, FMT-9, UNIT-13, GEN-5: the mark requires the graph candidate.
    use hgl_analyser::Role;

    let checked = module(
        r#"const fn pat(s: str) -> str => s
const P: str = pat("{engine_time}")
fn opened() -> str => format(P)
fn labelled() -> str {
    let stamp = format(P)
    return format("at {*}", stamp)
}"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let calls = |name: &str| {
        let mut calls = Vec::new();
        common::visit_selected(&checked, name, |candidate, _, lifted| {
            calls.push((candidate.kind.role(), lifted));
        });
        calls
    };
    let clock = (Some(Role::Value), true);
    assert_eq!(calls("opened"), [clock]);
    assert_eq!(calls("labelled"), [clock, (Some(Role::Temporal), false)]);
}

#[test]
fn module_pattern_clock_cannot_supply_a_constant() {
    // FN-3, FMT-9: the clock is a connection even in an uncalled graph.
    let checked = module(
        r#"const fn pat(s: str) -> str => s
const P: str = pat("{engine_time}")
fn keep(const s: str) -> str => s
fn bad() -> str => keep(format(P))"#,
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "phase/connection.as_constant");
    assert_eq!(checked.findings[0].rule, "FN-3");
}

#[test]
fn graph_format_calls_admit_evaluation_time_as_a_datetime() {
    // FMT-9: reserved clock places consume none of the call's arguments.
    let checked = module(
        r#"fn describe(value: i64) -> str => format("{engine_time:%S} {} {wall_time:%S}", value)
fn generic<const P: str>(value: i64) -> str => format(P, value)
fn forwarded(value: i64) -> str => generic<"{engine_time:%H:%M:%S} {}">(value)"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

#[test]
fn value_functions_and_handlers_still_reject_evaluation_time() {
    // FMT-9: value code has no graph evaluation-time operand.
    for source in [
        r#"const fn describe(value: i64) -> str => format("{engine_time:%S} {}", value)"#,
        r#"fn describe(value: i64) -> str {
    when modified(value) { return format("{engine_time:%S} {}", value) }
}"#,
    ] {
        let checked = module(source);
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, "type/format.argument");
        assert!(checked.report.contains("FMT-9"), "{}", checked.report);
    }
}

#[test]
fn engine_time_keeps_datetime_specifiers_and_unused_argument_checks() {
    // FMT-4, FMT-9: engine_time has datetime's specifiers, not i64's.
    let checked = module(r#"fn bad(value: i64) -> str => format("{engine_time:x} {}", value)"#);
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/format.specifier");
    // FMT-3: engine_time does not use a supplied argument.
    let checked = module(r#"fn bad(value: i64) -> str => format("{engine_time}", value)"#);
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "type/format.unused");
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn eval_input_values_have_no_cycle_time() {
    // FMT-9, TST-3: replay values and const arguments are made before
    // a run, even while its target call is read as composition.
    for (source, count) in [
        (
            r#"fn id(s: str) -> str => s
test t { assert eval id(s: [format("{engine_time:%S}")]) == ["x"] }"#,
            1,
        ),
        (
            r#"fn id(const s: str, v: i64) -> str => format("{} {}", s, v)
test t { assert eval id(s: format("{engine_time:%S}"), v: [1]) == ["x"] }"#,
            1,
        ),
        (
            r#"fn id(s: str) -> str => s
test t {
    const opening: datetime = @2026-01-02T03:04:05Z
    assert eval{start: opening, length: 4s} id(s: [0s: format("{engine_time:%S} {}", 1), 2s: format("{engine_time:%S} {}", 2)]) == [0s: "05 1", 2s: "07 2"]
}"#,
            2,
        ),
    ] {
        let checked = module(source);
        assert_eq!(checked.findings.len(), count, "{}", checked.report);
        assert!(
            checked
                .findings
                .iter()
                .all(|finding| finding.code == "type/format.argument"),
            "{}",
            checked.report
        );
    }
    // FMT-9: the process clock remains available to these value contexts.
    let checked = module(
        r#"fn id(const s: str, v: str) -> str => format("{} {}", s, v)
test t { assert eval id(s: format("{wall_time:%S}"), v: [format("{wall_time:%S}")]) == ["x"] }"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

#[test]
fn only_cores_private_declaration_receives_the_renderer_clock() {
    // UNIT-3, FMT-9: an application's same-named native is an ordinary call.
    // The literal would be rejected as an unmatched brace by the format checker.
    let checked = common::check(&[(
        "m.hgl",
        r#"module m part formatting
native const fn _format(const fmt_str: str, clock: Clock) -> str
const fn local(clock: Clock) -> str => _format("{", clock)"#,
    )]);
    assert!(checked.findings.is_empty(), "{}", checked.report);

    let checked = module(r#"const fn external(clock: Clock) -> str => _format("{}", clock)"#);
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "name/name.unknown");
}

/// FMT-9: `engine_time` and `wall_time` are reserved in a format string, so
/// neither "is ... a name a call gives an argument under". The key is
/// reported where a value call and a graph call write it, and core's own
/// forwarding is not. Any other name, `clock` among them, is an argument.
#[test]
fn a_format_call_gives_no_argument_under_a_clock_name() {
    let checked = module(
        r#"const fn value_engine(x: i64) -> str => format("{x}", x: x, engine_time: x)
const fn value_wall(x: i64) -> str => format("{wall_time}", wall_time: x)
fn graph_engine(x: i64) -> str => format("{engine_time}", engine_time: x)
fn graph_wall(x: i64) -> str => format("{wall_time}", wall_time: x)
const fn named(x: i64) -> str => format("{clock}", clock: x)
fn graph_named(x: i64) -> str => format("{clock} {engine_time}", clock: x)
const fn place(x: i64) -> str => format("{x} {wall_time}", x: x)"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:61 type/format.unused FMT-9",
            "m.hgl:3:61 type/format.unused FMT-9",
            "m.hgl:4:59 type/format.unused FMT-9",
            "m.hgl:5:55 type/format.unused FMT-9",
        ],
        "{}",
        checked.report
    );
    assert_eq!(checked.findings[0].primary, "engine_time");
}
