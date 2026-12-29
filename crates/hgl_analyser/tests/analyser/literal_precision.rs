//! GEN-5h, GEN-5i (R3) after GEN-5f (R1) in the analyser: whether an
//! integer literal is taken as an `f64` is settled among the candidates
//! that read the fewest `result` operands (ERR-15, EXPR-5).

use crate::common::{Checked, module, selected};

/// `text` beside `made()`, a `result<i64, error>`, with the errors found.
fn checked(text: &str) -> (Checked, Vec<String>) {
    let checked = module(&format!(
        "const fn made() -> result<i64, error> => ok(7)\n{text}"
    ));
    let errors = (checked.findings.iter())
        .map(|found| found.code.as_str().to_string())
        .filter(|code| !code.trim_start_matches("local:").starts_with("warning/"))
        .collect();
    (checked, errors)
}

/// The candidate `k(made(), arguments)` selects among `candidates`, each
/// `<generics>(parameters) requires`, in both orders of declaration.
fn picks(candidates: &[&str], options: &str, arguments: &str) -> Result<String, Vec<String>> {
    let calls = |candidates: &mut dyn Iterator<Item = &&str>| {
        let declared: String = candidates
            .map(|candidate| {
                let (header, condition) = candidate.split_once(" requires ").map_or_else(
                    || (*candidate, String::new()),
                    |(header, condition)| (header, format!(" requires {condition}")),
                );
                format!("impl const fn k{header} -> str{condition} => \"\"\n")
            })
            .collect();
        let (checked, errors) = checked(&format!(
            "operator k<R, N>(r: R, n: N) -> str\n{declared}\
             const fn calls() -> str => k{options}(made(), {arguments})\n"
        ));
        if errors.is_empty() {
            // `-1` is a call of its own (EXPR-5).
            let mut calls = selected(&checked, "calls");
            calls.retain(|call| call.starts_with("k("));
            assert_eq!(calls.len(), 1, "{}", checked.report);
            Ok(calls.remove(0))
        } else {
            Err(errors)
        }
    };
    let found = calls(&mut candidates.iter());
    assert_eq!(found, calls(&mut candidates.iter().rev()), "{candidates:?}");
    found
}

fn none() -> Result<String, Vec<String>> {
    Err(vec!["operator/operator.no_candidate".into()])
}

const READS: &str = "(r: i64, n: i64)";
const OPTIONAL: &str = "<const mode: i64 = 0>(r: i64, n: i64) requires mode == 1";
const WHOLE: &str = "(r: result<i64, error>, n: f64)";

/// GEN-5f, GEN-5i condition 4: the candidate that takes the `result` whole
/// is selected, and the literal is the `f64` it asks for, whether the
/// other is admitted or its condition excludes it.
#[test]
fn fewer_result_reads_stand_before_an_integer_literal() {
    let whole = Ok("k(result<i64, error>, f64)".to_string());
    assert_eq!(picks(&[READS, WHOLE], "", "1"), whole);
    assert_eq!(picks(&[READS, WHOLE], "", "-1"), whole);
    // GEN-5i's own example: both candidates declare the option.
    let unguarded = "<const mode: i64 = 0>(r: result<i64, error>, n: f64)";
    assert_eq!(picks(&[OPTIONAL, unguarded], "{mode: 1}", "1"), whole);
    assert_eq!(picks(&[OPTIONAL, unguarded], "", "1"), whole);
    // EXPR-9: a literal in a collection written out is one too.
    assert_eq!(
        picks(
            &[
                "(r: i64, n: list<i64>)",
                "(r: result<i64, error>, n: list<f64>)"
            ],
            "",
            "[1, 2]"
        ),
        Ok("k(result<i64, error>, list<f64>)".to_string())
    );
}

/// GEN-5h, GEN-5i: among candidates that read as few results, R3 is as it
/// is in a call with none, for one its condition alone excludes too.
#[test]
fn an_integer_literal_is_settled_among_the_fewest_result_reads() {
    let reads = Ok("k(i64, i64)".to_string());
    assert_eq!(picks(&[READS, "(r: i64, n: f64)"], "", "1"), reads);
    assert_eq!(picks(&[OPTIONAL, "(r: i64, n: f64)"], "", "1"), none());
    assert_eq!(
        picks(&[WHOLE, "(r: result<i64, error>, n: i64?)"], "", "1"),
        Ok("k(result<i64, error>, i64?)".to_string())
    );
    let excluded = "<const mode: i64 = 0>(r: result<i64, error>, n: i64) requires mode == 1";
    assert_eq!(picks(&[excluded, WHOLE], "", "1"), none());
    // What R1 discards does not come back where R3 then leaves none.
    assert_eq!(picks(&[READS, excluded, WHOLE], "", "1"), none());
    // One that reads the `result` is selected where it is the only one.
    assert_eq!(picks(&[READS, excluded], "", "1"), reads);
    assert_eq!(
        picks(&["(r: i64, n: f64)"], "", "1"),
        Ok("k(i64, f64)".to_string())
    );
}

/// GEN-5h, GEN-5i, GEN-5j, GEN-5g: calls with no `result` operand.
#[test]
fn calls_without_a_result_settle_the_literal_as_before() {
    let (checked, errors) = checked(
        "operator doubled<T>(value: T) -> str\n\
         impl const fn doubled(value: i64) -> str => \"i64\"\n\
         impl const fn doubled(value: f64) -> str => \"f64\"\n\
         operator halved<T>(value: T) -> str\n\
         impl const fn halved(value: f64) -> str => \"f64\"\n\
         operator dbl<T>(v: T) -> T\n\
         impl const fn dbl<T>(v: T) -> T requires T in {str} => v\n\
         impl const fn dbl(v: f64) -> f64 => v * 2.0\n\
         operator choose<A, B>(a: A, b: B) -> str\n\
         impl const fn choose(a: set<i64>, b: i64) -> str => \"set\"\n\
         impl const fn choose(a: list<i64>, b: f64) -> str => \"list\"\n\
         const fn calls() {\n\
         \x20   let a = doubled(1)\n\
         \x20   let b = halved(1)\n\
         \x20   let c = dbl(1)\n\
         \x20   let d = choose([8, 13], 1)\n\
         }\n",
    );
    assert!(errors.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        [
            "doubled(i64)",
            "halved(f64)",
            "dbl(f64)",
            "choose(list<i64>, f64)"
        ]
    );
    assert!(
        checked.report.contains("operator.sequence_reading"),
        "{}",
        checked.report
    );
}

/// GEN-7: a condition on the caller's own option is not known there. It
/// leaves the call open only where the candidate could still be selected.
#[test]
fn an_unsettled_condition_counts_only_among_the_fewest_result_reads() {
    let calls = |first: &str| {
        checked(&format!(
            "operator k<R, N>(r: R, n: N) -> str\n\
             impl const fn k<const mode: i64 = 0>{first} -> str requires mode == 1 => \"\"\n\
             impl const fn k<const mode: i64 = 0>{WHOLE} -> str => \"\"\n\
             const fn calls<const m: i64>() -> str => k{{mode: m}}(made(), 1)\n"
        ))
    };
    let (checked, errors) = calls(READS);
    assert!(errors.is_empty(), "{}", checked.report);
    assert_eq!(selected(&checked, "calls"), ["k(result<i64, error>, f64)"]);

    let (checked, errors) = calls("(r: result<i64, error>, n: i64)");
    assert_eq!(errors, ["operator/operator.no_candidate"]);
    assert!(
        checked.report.contains("depends on a generic parameter"),
        "{}",
        checked.report
    );
}

/// GEN-2d, condition 7: a default that admission reads and that fails
/// rejects the call, whichever pass over the integer literal its candidate
/// is admitted in, and whether R1 leaves that candidate or not.
#[test]
fn a_required_default_that_fails_rejects_in_either_literal_reading() {
    let calls = |first: &str, second: &str, condition: &str, body: &str| {
        checked(&format!(
            "operator k<R, N, const a: i64>(r: R, n: N) -> str\n\
             impl const fn k<const a: i64, const b: i64 = 10 // a>{first} -> str\
             \x20requires {condition} => \"\"\n\
             impl const fn k<const a: i64>{second} -> str => \"\"\n\
             {body}\n"
        ))
    };
    let zero = "const fn calls() -> str => k(made(), 1, a: 0)";
    let read = "b != 1 || a == 0";
    let unread = "a == 0 || b != 1";
    let failed = ["type/generic.argument_constant"];
    for (first, second) in [(READS, WHOLE), (WHOLE, READS)] {
        let (checked, errors) = calls(first, second, read, zero);
        assert_eq!(errors, failed, "{}", checked.report);
    }
    // What `||` does not reach is not read, and does not fail, but where
    // the candidate that takes the default is the one selected.
    let (checked, errors) = calls(WHOLE, READS, unread, zero);
    assert_eq!(errors, failed, "{}", checked.report);
    let (checked, errors) = calls(READS, WHOLE, unread, zero);
    assert!(errors.is_empty(), "{}", checked.report);
    assert_eq!(selected(&checked, "calls"), ["k(result<i64, error>, f64)"]);

    // GEN-7: an instance judges again what the body cannot.
    let body = |given: i64| {
        format!(
            "const fn calls<const m: i64>() -> str => k(made(), 1, a: m)\n\
             const fn used() -> str => calls<{given}>()"
        )
    };
    let (checked, errors) = calls(READS, WHOLE, read, &body(5));
    assert!(errors.is_empty(), "{}", checked.report);
    let (checked, errors) = calls(READS, WHOLE, read, &body(0));
    assert_eq!(errors, failed, "{}", checked.report);
}

/// GEN-5i, GEN-5j: only a condition that rules out the integer regardless
/// of the option lets the other candidate widen it (#3745, #2329).
#[test]
fn a_type_condition_beside_an_option_can_exclude_the_integer_reading() {
    let candidate = "<T, const on: bool = false>(r: result<i64, error>, n: T) requires";
    for condition in ["on && T in {str}", "T in {str} && on"] {
        let guarded = format!("{candidate} {condition}");
        assert_eq!(
            picks(&[&guarded, WHOLE], "", "1"),
            Ok("k(result<i64, error>, f64)".to_string())
        );
    }
    let guarded = format!("{candidate} on || T in {{str}}");
    assert_eq!(picks(&[&guarded, WHOLE], "", "1"), none());
}
