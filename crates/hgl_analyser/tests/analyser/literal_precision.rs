//! GEN-5h, GEN-5i (R3) after GEN-5f (R1) in the analyser: whether an
//! integer literal is taken as an `f64` is settled among the candidates
//! that read the fewest `result` operands (ERR-15, EXPR-5).

use crate::common::{Checked, check, module, selected, selected_in_instances, visit_selected};
use hgl_analyser::Role;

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
    for condition in ["on && T in {str}", "T in {str} && on", "T != i64 && on"] {
        let guarded = format!("{candidate} {condition}");
        assert_eq!(
            picks(&[&guarded, WHOLE], "", "1"),
            Ok("k(result<i64, error>, f64)".to_string())
        );
    }
    let guarded = format!("{candidate} on || T in {{str}}");
    assert_eq!(picks(&[&guarded, WHOLE], "", "1"), none());
}

/// GEN-5h.4 and GEN-5o: R7 leaves both widest readings for R8, and
/// ignores an integer place all candidates share (#2329).
#[test]
fn widest_readings_survive_until_phase_selection() {
    let (checked, errors) = checked(
        r#"operator spread<A, B, C>(a: A, b: B, c: C) -> str
impl const fn spread(a: i64, b: f64, c: i64) -> str => "left"
impl const fn spread(a: f64, b: i64, c: i64) -> str => "right"
impl const fn spread(a: f64, b: f64, c: i64) -> str => "value"
impl fn spread(a: f64, b: f64, c: i64) -> str => "temporal"

fn calls(x: i64) -> str {
    let a = spread(1, 2, 3)
    let three = 3
    return spread(1, 2, three)
}
"#,
    );
    assert!(errors.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        ["spread(f64, f64, i64)", "spread(f64, f64, i64)"]
    );
    let mut roles = Vec::new();
    visit_selected(&checked, "calls", |candidate, _, _| {
        roles.push(candidate.kind.role());
    });
    assert_eq!(roles, [Some(Role::Value), Some(Role::Value)]);
}

/// GEN-5e.3 and GEN-5l: boxing an inferred constructor still counts as
/// a widening even when its fields could take their types from the call.
#[test]
fn a_constructor_and_a_scalar_can_have_opposite_exact_matches() {
    let (checked, errors) = checked(
        r#"struct Box<T> { value: T }
operator pick<A, B>(a: A, b: B) -> i64
impl const fn pick(a: Box<i64>, b: any) -> i64 => 1
impl const fn pick(a: any, b: i64) -> i64 => 2
const fn calls(n: i64) -> i64 => pick(Box(value: 1), n)
"#,
    );
    assert_eq!(
        errors,
        ["operator/operator.ambiguous"],
        "{}",
        checked.report
    );
}

/// GEN-5h.4: a shared integer place makes no difference, whether it is
/// the entire argument or inside a list (#2329).
#[test]
fn r7_ignores_shared_integer_places() {
    let (checked, errors) = checked(
        r#"operator two<A, B, C>(a: A, b: B, c: C) -> str
impl const fn two(a: f64, b: i64, c: i64) -> str => "mixed"
impl const fn two(a: f64, b: f64, c: i64) -> str => "wide"

operator pair<A, B>(a: A, b: B) -> str
impl const fn pair(a: f64, b: i64) -> str => "mixed"
impl const fn pair(a: f64, b: f64) -> str => "wide"

operator pick<A, B, C>(a: A, b: B, c: C) -> str
impl const fn pick(a: i64, b: i64, c: f64) -> str => "mixed"
impl const fn pick(a: f64, b: i64, c: f64) -> str => "wide"
impl const fn pick(a: i64, b: list<i64>, c: f64) -> str => "mixed list"
impl const fn pick(a: f64, b: list<i64>, c: f64) -> str => "wide list"

const fn calls() {
    let a = two(1, 2, 3)
    let b = pair(1, 2)
    let c = pick(1, 1, 2)
    let d = pick(1, [1], 2)
}
"#,
    );
    assert!(errors.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        [
            "two(f64, f64, i64)",
            "pair(f64, f64)",
            "pick(f64, i64, f64)",
            "pick(f64, list<i64>, f64)",
        ]
    );
}

/// GEN-5j, TYPE-10: a value bound by an input type counts with the type,
/// including when the condition also reads an option (#2329).
#[test]
fn input_sizes_can_exclude_the_integer_reading() {
    let (program, errors) = checked(
        r#"struct Grid<const K: i64> { cell: i64 }

operator sized<T>(xs: T) -> str
impl const fn sized<const N: i64>(xs: list<i64, N>) -> str requires N == 2 => "pair"
impl const fn sized(xs: list<f64>) -> str => "reals"

operator exact_size<T>(xs: T) -> str
impl const fn exact_size(xs: list<i64, 2>) -> str => "pair"
impl const fn exact_size(xs: list<f64>) -> str => "reals"

operator strict_size<T>(xs: T) -> str
impl const fn strict_size<const N: i64, const strict: bool = true>(xs: list<i64, N>) -> str
    requires N == 2 && strict => "pair"
impl const fn strict_size(xs: list<f64>) -> str => "reals"

operator grid<T, U>(x: T, n: U) -> str
impl const fn grid<const K: i64>(x: Grid<K>, n: i64) -> str requires K == 2 => "two"
impl const fn grid<const K: i64>(x: Grid<K>, n: f64) -> str => "real"

operator exact_grid<T, U>(x: T, n: U) -> str
impl const fn exact_grid(x: Grid<2>, n: i64) -> str => "two"
impl const fn exact_grid<const K: i64>(x: Grid<K>, n: f64) -> str => "real"

const fn calls() {
    let a = sized([1, 2])
    let b = sized([1, 2, 3])
    let c = strict_size([1, 2, 3])
    let three = Grid<3>(cell: 0)
    let d = grid(three, 1)
    let e = exact_size([1, 2, 3])
    let f = exact_grid(three, 1)
}
"#,
    );
    assert!(errors.is_empty(), "{}", program.report);
    assert_eq!(
        selected(&program, "calls"),
        [
            "sized(list<i64, N>)",
            "sized(list<f64>)",
            "strict_size(list<f64>)",
            "grid(Grid<K>, f64)",
            "exact_size(list<f64>)",
            "exact_grid(Grid<K>, f64)",
        ]
    );
    let (_, errors) = checked(
        r#"operator sized<T>(xs: T) -> str
impl const fn sized<const N: i64>(xs: list<i64, N>) -> str requires N == 2 => "pair"
impl const fn sized(xs: list<f64>) -> str => "reals"
const fn calls(three: list<i64, 3>) -> str => sized(three)
"#,
    );
    assert_eq!(errors, ["operator/operator.no_candidate"]);
}

/// GEN-5j: a named type requirement excludes the integer reading even
/// beside a quantifier over the same pack (#2329).
#[test]
fn a_pack_quantifier_does_not_mask_a_failing_type_condition() {
    let (checked, errors) = checked(
        r#"operator piece<T>(value: T) -> bool
impl const fn piece(value: f64) -> bool => true

operator takes<T>(value: T) -> bool
impl const fn takes<...Ts>(value: tuple<...Ts>) -> bool
    requires each T in types(Ts) { piece(T) -> bool } => true

operator pick<L, R>(lhs: L, rhs: R) -> str
impl const fn pick<T>(lhs: list<T>, rhs: T) -> str => "entry"
impl const fn pick<L, ...Ts>(lhs: L, rhs: tuple<...Ts>) -> str
    requires takes(tuple<...Ts>) -> bool && each T in types(Ts) { piece(T) -> bool } => "tuple"

const fn calls() -> str {
    let rows: list<tuple<f64, f64>> = []
    return pick(rows, (1, 2))
}
"#,
    );
    assert!(errors.is_empty(), "{}", checked.report);
    assert_eq!(selected(&checked, "calls"), ["pick(list<T>, T)"]);
}

/// GEN-5c, GEN-5j: the output requested of a call binds a value that the
/// result type writes, so a condition on it counts with the types. A value
/// that no type writes stays an option (#4395, #4775).
#[test]
fn a_requested_result_size_can_exclude_the_integer_reading() {
    let (program, errors) = checked(
        r#"operator fill<T, R>(x: T) -> R
impl const fn fill<const N: i64>(x: i64) -> list<f64, N> requires N == 2 => [0.0, 0.0]
impl const fn fill(x: f64) -> list<f64, 3> => [x, x, x]

operator strict<T, R>(x: T) -> R
impl const fn strict<const N: i64, const exact: bool = true>(x: i64) -> list<f64, N>
    requires N == 2 && exact => [0.0, 0.0]
impl const fn strict(x: f64) -> list<f64, 3> => [x, x, x]

const fn pair() -> list<f64, 2> => fill(1)
const fn three() -> list<f64, 3> => fill(1)
const fn both() -> list<f64, 3> => strict(1)
"#,
    );
    assert!(errors.is_empty(), "{}", program.report);
    assert_eq!(selected(&program, "pair"), ["fill(i64)"]);
    assert_eq!(selected(&program, "three"), ["fill(f64)"]);
    assert_eq!(selected(&program, "both"), ["strict(f64)"]);

    let (_, errors) = checked(
        r#"operator fill<T, R>(x: T) -> R
impl const fn fill<const N: i64, const exact: bool = false>(x: i64) -> list<f64, N>
    requires N == 3 && exact => [0.0, 0.0, 0.0]
impl const fn fill(x: f64) -> list<f64, 3> => [x, x, x]
const fn three() -> list<f64, 3> => fill(1)
"#,
    );
    assert_eq!(errors, ["operator/operator.no_candidate"]);
}

/// GEN-5i, GEN-5j, GEN-18: a law that the callback lacks for `i64` counts
/// with the types, so it excludes the integer reading also beside an
/// option, and the literal is the `f64` of the other candidate (#4159).
#[test]
fn a_law_beside_an_option_can_exclude_the_integer_reading() {
    for condition in [
        "associative(f)",
        "on && associative(f)",
        "associative(f) && on",
        "!(on || !associative(f))",
    ] {
        let (checked, errors) = checked(&format!(
            r#"operator plus<T>(a: T, b: T) -> T properties<f64> {{ associative }}
impl const fn plus(a: i64, b: i64) -> i64 => a + b
impl const fn plus(a: f64, b: f64) -> f64 => a + b
operator combine<T>(f: const fn(T, T) -> T, x: T) -> str
impl const fn combine<T, const on: bool = false>(f: const fn(T, T) -> T, x: T) -> str requires {condition} => "law"
impl const fn combine(f: const fn(f64, f64) -> f64, x: f64) -> str => "real"
const fn calls() -> str => combine(plus, 1)
"#
        ));
        assert!(errors.is_empty(), "{condition}: {}", checked.report);
        let chosen = selected(&checked, "calls");
        assert_eq!(chosen.len(), 1, "{condition}: {chosen:?}");
        assert!(chosen[0].ends_with(", f64)"), "{condition}: {chosen:?}");
    }
}

/// Two candidates of `sized`, the one that takes an `i64` under `condition`
/// with the generic parameters `option` beside its size, and `calls`, whose
/// `requires` is `stated`.
fn sized_candidates(option: &str, condition: &str, stated: &str) -> String {
    format!(
        r#"operator sized<X, Y>(xs: X, n: Y) -> str
impl const fn sized<const N: i64{option}>(xs: list<i64, N>, n: i64) -> str requires {condition} => "none"
impl const fn sized<const N: i64>(xs: list<i64, N>, n: f64) -> str => "real"
const fn calls<const N: i64>(xs: list<i64, N>) -> str requires {stated} => sized(xs, 1)
"#
    )
}

/// Asserts that the `1` in `calls` of [`sized_candidates`] is an `f64`.
fn assert_widens(option: &str, condition: &str, stated: &str) {
    let declared = sized_candidates(option, condition, stated);
    let (checked, errors) = checked(&format!(
        "{declared}const fn used(xs: list<i64, 2>) -> str => calls(xs)\n"
    ));
    let case = format!("{condition} under {stated}");
    assert!(errors.is_empty(), "{case}: {}", checked.report);
    // The body leaves the candidate to its instance.
    let chosen = selected_in_instances(&checked, "calls");
    assert_eq!(chosen.len(), 1, "{case}: {chosen:?}");
    assert!(chosen[0].ends_with(", f64)"), "{case}: {chosen:?}");
}

/// GEN-5i, GEN-5j, GEN-7b: what the caller's `requires` states of a size
/// holds in its body, so a candidate's condition that it contradicts
/// excludes the integer reading, whatever the option is (#4159).
#[test]
fn a_stated_size_beside_an_option_can_exclude_the_integer_reading() {
    for condition in ["!(N != 0)", "on && !(N != 0)", "!(on || N != 0)"] {
        assert_widens(", const on: bool = false", condition, "N != 0");
    }
}

/// GEN-5j, GEN-7b: a candidate's relation fails for every size that the
/// caller admits where the caller's `requires` states its opposite, so the
/// integer literal is the `f64` of the other candidate (#5244).
#[test]
fn the_opposite_of_a_stated_size_excludes_the_integer_reading() {
    for (condition, stated) in [
        ("N == 0", "N != 0"),
        ("0 == N", "N != 0"),
        ("N == 0", "!(N == 0)"),
        ("N != 2", "N == 2"),
        ("N == 0", "N != 0 && N != 1"),
        ("N == 0", "!(N == 0 || N == 1)"),
        ("N == 0", "N != 0 && N != 1 || N != 0 && N != 3"),
        ("N == 0 || N == 1", "N != 0 && N != 1"),
        ("N in {0, 1}", "!(N in {1, 0})"),
    ] {
        assert_widens("", condition, stated);
    }
}

/// GEN-5j, GEN-7b: a caller that still admits the size leaves the candidate's
/// condition unknown, so the literal keeps its integer reading (#5244).
#[test]
fn a_size_that_the_caller_admits_keeps_the_integer_reading() {
    for stated in ["N != 1", "N != 0 || N != 1", "!(N == 0 && N == 1)"] {
        let (checked, errors) = checked(&sized_candidates("", "N == 0", stated));
        assert_eq!(
            errors,
            ["operator/operator.no_candidate"],
            "{stated}: {}",
            checked.report
        );
    }
}

/// GEN-5j, GEN-7b: the sized-batches example, whose `raised_mean` excludes
/// the size that the candidate counting in ticks asks for, is accepted.
#[test]
fn the_sized_batches_example_is_accepted() {
    let source = include_str!("../../../../examples/sized-batches/sized_batches.hgl");
    let checked = check(&[("sized_batches.hgl", source)]);
    let errors: Vec<_> = (checked.summary().into_iter())
        .filter(|found| !found.contains("warning/"))
        .collect();
    assert!(errors.is_empty(), "{}", checked.report);
}
