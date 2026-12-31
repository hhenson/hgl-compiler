//! Source ordering of eval input and expectation keys (TST-7).

use crate::common;

use common::check;

/// Reads one trace on either side, with a valid trace on the other.
fn findings(trace: &str, expectation: bool) -> Vec<String> {
    let (input, expected) = if expectation {
        ("[0us: 1]", trace)
    } else {
        (trace, "[0us: 1]")
    };
    check(&[(
        "m.hgl",
        &format!(
            "module m\n\
             const EARLIER: datetime = @2026-01-01T00:00:01Z\n\
             const LATER: datetime = @2026-01-01T00:00:02Z\n\
             fn pass(value: i64) -> i64 => value\n\
             test order {{\n\
                 let dynamic = @2026-01-01T00:00:01Z\n\
                 assert eval pass(value: {input}) == {expected}\n\
             }}\n"
        ),
    )])
    .summary()
}

/// TST-7, CEVAL-2: compare value calls on both sides of an eval.
#[test]
fn computed_keys_are_compared_at_the_second_key() {
    let checked = check(&[(
        "m.hgl",
        r#"module m
const fn one() -> duration => 1us
const fn later() -> datetime => @2026-01-01T00:00:02Z
fn pass(x: i64) -> i64 => x
test order {
    eval pass([one(): 7, 1us: 9])
    assert eval pass([0us: 7]) == [one(): 7, 1us: 9]
    eval pass([later(): 7, @2026-01-01T00:00:01Z: 9])
    assert eval pass([0us: 7]) == [later(): 7, @2026-01-01T00:00:01Z: 9]
    eval pass([one(): 7, 2us: 9])
    let dynamic = 1us
    eval pass([dynamic: 7, dynamic: 9])
}
"#,
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:26 type/trace.key_order TST-7",
            "m.hgl:7:46 type/trace.key_order TST-7",
            "m.hgl:8:28 type/trace.key_order TST-7",
            "m.hgl:9:48 type/trace.key_order TST-7",
        ]
    );
}

/// GEN-7, TST-7: the selected instance can give a constant key on either side.
#[test]
fn generic_calls_in_timed_keys_use_their_instance() {
    let checked = check(&[(
        "m.hgl",
        r#"module m
const fn keep<T>(x: T) -> T => x
fn pass(x: i64) -> i64 => x
test order {
    eval pass([keep(1us): 7, 1us: 9])
    assert eval pass([0us: 7]) == [keep(1us): 7, 1us: 9]
    eval pass([keep(1us): 7, keep(2us): 9])
    let dynamic = 1us
    eval pass([keep(dynamic): 7, 1us: 9])
}
"#,
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:30 type/trace.key_order TST-7",
            "m.hgl:6:50 type/trace.key_order TST-7",
        ]
    );
}

/// TST-7, EXPR-1: a flat sum can have more links than the constant
/// reader allows nested calls. Compare the result on both sides of eval.
#[test]
fn long_duration_sums_are_constant_trace_keys() {
    let sum = ["1us"; 65].join(" + ");
    let trace = format!("[{sum}: 7, 65us: 9]");
    for expectation in [false, true] {
        let summary = findings(&trace, expectation);
        assert_eq!(summary.len(), 1, "{summary:?}");
        assert!(
            summary[0].ends_with(" type/trace.key_order TST-7"),
            "{summary:?}"
        );
    }
}

/// TST-7: keys strictly increase in inputs and expectations, using
/// instant ordering for datetimes rather than their written local time.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn constant_timed_trace_keys_strictly_increase() {
    let mut missing = Vec::new();
    for trace in [
        "[2us: 2, 1us: 1]",
        "[1us: 1, 1us: 2]",
        "[@2026-01-01T00:00:02Z: 2, @2026-01-01T00:00:01Z: 1]",
        "[@2026-01-01T00:00:01Z: 1, @2026-01-01T00:00:01Z: 2]",
        "[@2026-01-01T01:00:00+01:00: 1, @2026-01-01T00:00:00Z: 2]",
        "[@2026-01-01T00:00:00Z: 1, @2026-01-01T00:30:00+01:00: 2]",
        "[LATER: 2, EARLIER: 1]",
    ] {
        for expectation in [false, true] {
            let summary = findings(trace, expectation);
            if summary.len() != 1 || !summary[0].ends_with(" type/trace.key_order TST-7") {
                missing.push(format!("{trace}, expectation={expectation}: {summary:?}"));
            }
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

/// TST-7: increasing keys pass. Keys not known in source keep their
/// execution-time ordering check, including equal dynamic keys.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn ordered_and_dynamic_timed_trace_keys_keep_their_rules() {
    for trace in [
        "[1us: 1, 2us: 2]",
        "[@2025-12-31T23:59:59.999999Z: 1, @2026-01-01T00:00:00Z: 2]",
        "[@2026-01-01T01:00:00+01:00: 1, @2026-01-01T00:30:00Z: 2]",
        "[EARLIER: 1, LATER: 2]",
        "[dynamic: 1, dynamic: 2]",
    ] {
        for expectation in [false, true] {
            assert!(findings(trace, expectation).is_empty(), "{trace}");
        }
    }
}

/// TST-7: incompatible key kinds retain their type diagnostic rather
/// than acquiring an ordering comparison between unrelated time scales.
#[test]
fn a_mixed_trace_reports_its_key_type() {
    for trace in [
        "[1us: 1, @2026-01-01T00:00:00Z: 2]",
        "[@2026-01-01T00:00:00Z: 1, 1us: 2]",
    ] {
        for expectation in [false, true] {
            let summary = findings(trace, expectation);
            assert_eq!(summary.len(), 1, "{trace}: {summary:?}");
            assert!(summary[0].ends_with(" type/type.mismatch TST-7"));
        }
    }
}
