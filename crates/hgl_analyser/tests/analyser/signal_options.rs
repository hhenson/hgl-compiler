//! A temporal operator candidate's `signal` option, given a connection of
//! any type in a graph (TYPE-12, GEN-5, GEN-6, FN-18).

use crate::common;

use common::check;

const DECLARATIONS: &str = concat!(
    "module m\n",
    "export operator pick(x: i64) -> i64\n",
    "impl const fn pick(x: i64) -> i64 => x\n",
    "impl fn pick{beat: signal}(x: i64) -> i64 { when modified(beat) { return x } }\n",
    "export operator tick() -> i64\n",
    "impl const fn tick() -> i64 => 0\n",
    "impl fn tick{beat: signal}() -> i64 { when modified(beat) { return 1 } }\n",
);

/// TYPE-12: "`signal` is a complete temporal input constraint with no
/// readable payload", so a candidate's `signal` option takes a connection
/// of each type as a function's `signal` parameter does. GEN-6: "a
/// candidate whose option has none is admitted only when the call gives
/// it", so the option selects the temporal candidate.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_signal_option_takes_a_connection_of_any_type() {
    for ty in ["bool", "i64", "str", "list<i64>", "dict<str, f64>"] {
        for call in ["pick{beat: b}(x)", "tick{beat: b}()"] {
            let source = format!("{DECLARATIONS}fn g(x: i64, b: {ty}) -> i64 => {call}\n");
            let checked = check(&[("m.hgl", &source)]);
            assert!(!checked.rejected, "{ty}, {call}: {}", checked.report);
        }
    }
}

/// GEN-5: in a value function a call selects among the value candidates,
/// none of which declares the option. A temporal one does, so the name is
/// an option of the operator (GEN-7b, condition 5).
#[test]
fn a_signal_option_is_no_value_candidates() {
    let source =
        format!("{DECLARATIONS}const fn v(x: i64, b: bool) -> i64 => pick{{beat: b}}(x)\n");
    let checked = check(&[("m.hgl", &source)]);
    assert!(checked.rejected, "{}", checked.report);
    assert!(
        checked.report.contains("operator.no_candidate"),
        "{}",
        checked.report
    );
}
