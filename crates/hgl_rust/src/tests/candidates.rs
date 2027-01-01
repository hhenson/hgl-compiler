//! The temporal candidate that an operator selects for a call in a graph (GEN-4, GEN-5): of
//! the program, of another module and of core, and core's `keys` of a connection (SET-1).

use super::{crate_text, holds, module, uses, written};
use crate::Output;

/// The text of the public function `name` of the crate text `krate`.
fn function<'a>(krate: &'a str, name: &str) -> &'a str {
    let from = krate.find(&format!("pub fn {name}(")).expect(name);
    let text = &krate[from..];
    &text[..text.find("\n}\n").expect("its end")]
}

/// The tests that are blocked, each by its name and the form that is not written.
fn blocked(output: &Output) -> Vec<(&str, Option<&str>)> {
    let tests = output.tests.iter();
    tests
        .filter_map(|test| {
            let report = test.blocked.as_ref()?;
            Some((&*test.name, report.unsupported_form.as_deref()))
        })
        .collect()
}

/// GEN-5: a node, a graph and a generic candidate of one operator in one module are three
/// functions, and a call is of the one selected.
#[test]
fn each_candidate_has_a_function_of_its_own() {
    let (text, said) = module(
        "module m
operator score<T>(x: T) -> i64
impl fn score(x: i64) -> i64 { when { return x + 1 } }
impl fn score(x: bool) -> i64 => 7
impl fn score<T>(x: set<T>) -> i64 { when { return len(x) } }
fn of_a_number(x: i64) -> i64 => score(x)
fn of_a_flag(x: bool) -> i64 => score(x)
fn of_a_set(x: set<str>) -> i64 => score(x)
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "pub fn score(wiring: &mut Wiring, x: Wire<i64>) -> Wire<i64> {",
            "pub fn score_(wiring: &mut Wiring, x: Wire<bool>) -> Wire<i64> {",
            "pub fn score___str(wiring: &mut Wiring, x: Wire<::hgl_engine::Set<",
            "crate::score(wiring, x)",
            "crate::score_(wiring, x)",
            "crate::score___str(wiring, x)",
        ],
    );
}

/// TST-1, GEN-16: a test with a candidate of its own calls instances, in which its candidate
/// is seen. The graph and the node that they are of keep their own functions, which the rest
/// of the program calls.
#[test]
fn a_test_with_its_own_candidate_leaves_the_functions_of_the_program() {
    let (output, said) = written(&[(
        "m.hgl",
        "module m
operator score<T>(x: T) -> i64
impl fn score(x: i64) -> i64 => x + 1
fn kept(x: i64) -> i64 { when { return x } }
fn scored(x: i64) -> i64 => score(kept(x))
fn outer(x: i64) -> i64 => scored(kept(x))
test own {
    impl fn score(x: bool) -> i64 => 7
    assert eval scored([1]) == [2]
    assert eval kept([1]) == [1]
}
test plain { assert eval outer([1]) == [2] }
",
    )]);
    assert_eq!(said, [""; 0]);
    assert_eq!(blocked(&output), [("", None); 0]);
    let text = crate_text(&output, "m");
    for name in ["scored", "kept"] {
        for end in ["(", "_"] {
            holds(
                text,
                &[&format!("fn {name}{end}"), &format!("crate::{name}{end}")],
            );
        }
    }
}

/// The driver's `generated::candidates` builds and runs the same files. Their modules have
/// names that no other golden has, as the goldens are also checked as one tree (UNIT-1).
const LOWER: &str = include_str!("../../../hgl_rust_driver/tests/goldens/candidates/lower.hgl");
const GRADES: &str = include_str!("../../../hgl_rust_driver/tests/goldens/candidates/grades.hgl");
const CLIENT: &str = include_str!("../../../hgl_rust_driver/tests/goldens/candidates/client.hgl");

/// GEN-2, GEN-16: an instance calls the candidate of a module that its own does not import,
/// where that one's crate does not use it. Where it does, the instance stands there.
#[test]
fn a_candidate_of_a_module_that_is_not_imported() {
    let files = [
        ("lower.hgl", LOWER),
        ("grades.hgl", GRADES),
        ("client.hgl", CLIENT),
    ];
    let (output, said) = written(&files);
    assert_eq!(said, [""; 0]);
    assert_eq!(output.tests.len(), 4);
    assert_eq!(blocked(&output), [("", None); 0]);
    assert!(
        uses(&output.crates, "scores", "ratings") && !uses(&output.crates, "ratings", "scores")
    );
    holds(
        crate_text(&output, "scores"),
        &["::ratings::score(wiring, x"],
    );

    // The crate of `ratings` now uses that of `scores`.
    let more = GRADES.replacen("{score}", "{score, scored}", 1)
        + "fn here(x: Grade) -> i64 => scored(x)
test near { assert eval here([Grade(rank: 1, note: \"a\")]) == [1] }
";
    let (output, _) = written(&[("lower.hgl", LOWER), ("grades.hgl", &more)]);
    assert_eq!(output.tests.len(), 4);
    assert_eq!(blocked(&output), [("", None); 0]);
    holds(
        crate_text(&output, "ratings"),
        &[
            "fn scores_scored_",
            "crate::scores_scored_",
            "crate::score(wiring, x",
        ],
    );
}

/// FN-17: a candidate that is given a function is a function of its own for that one.
#[test]
fn a_candidate_that_is_given_a_function() {
    let (text, said) = module(
        "module m
operator visit<R>(f: fn(i64) -> R, a: i64) -> i64
impl fn visit<R>(f: fn(i64) -> R, a: i64) -> i64 => a + 100
fn visited(a: i64) -> i64 => visit(fn(x) => x + 1, a)
",
    );
    assert_eq!(said, [""; 0]);
    holds(&text, &["pub fn visit_", "crate::visit_"]);
}

/// SET-1, FN-3: `keys` of a connection is a node of the engine, whatever an entry is.
#[test]
fn keys_of_a_connection_is_a_node_of_the_engine() {
    let (text, said) = module(
        "module m
struct Quote {
    bid: f64
    ask: f64
}
fn of_numbers(book: dict<str, i64>) -> set<str> => keys(dictionary: book)
fn of_quotes(book: dict<i64, Quote>) -> set<i64> => keys(book)
",
    );
    assert_eq!(said, [""; 0]);
    assert_eq!(text.matches("wiring.keys(book)").count(), 2, "{text}");
}

/// OPS-9, FILT-1, OPS-17: core's bodies for `.identity`, of scalars and of nullable ones, for
/// `not_null` of a scalar, and for a window of a connection by ticks and by a duration.
#[test]
fn the_candidates_of_core_are_written() {
    let (output, said) = written(&[(
        "m.hgl",
        "module m
fn sum(a: i64, b: i64) -> i64 => a +{invalid: .identity} b
fn less(a: f64, b: f64) -> f64 => a -{invalid: .identity} b
fn of_nullables(a: i64?, b: i64?) -> i64? => a +{invalid: .identity} b
fn present(x: i64?) -> i64 => not_null(x)
const fn count(xs: list<f64>) -> i64 => len(xs)
fn recent(x: f64) -> i64 => count(convert<rolling_window<f64, 3>>(x))
fn timed(x: f64) -> i64 => count(convert<rolling_window<f64, 3us, 0s>>(x))
",
    )]);
    assert_eq!(said, [""; 0]);
    holds(
        crate_text(&output, "core_"),
        &[
            "fn sum_of_atomic_i64_i64_i64(",
            "fn difference_of_atomic_f64_f64_f64(",
            "fn sum_of_valid_i64_(",
            "pub fn not_null",
            "type Out = ::hgl_engine::window::CountWindow<f64, 3, 3>;",
            "wiring.time_window::<_, 3, 0>(temp0)",
        ],
    );
}

/// FILT-2: `not_null` of a scalar writes its output only where the value is not null, so a
/// null that it drops makes no tick, and it does not invalidate the output. The driver's
/// `the_candidates_of_core_run` runs it.
#[test]
fn a_null_that_is_dropped_writes_nothing() {
    let (output, said) = written(&[(
        "m.hgl",
        "module m\nfn present(x: i64?) -> i64 => not_null(x)\n",
    )]);
    assert_eq!(said, [""; 0]);
    let text = crate_text(&output, "core_");
    let (before, after) = text
        .split_once("?).is_some() {\n")
        .unwrap_or_else(|| panic!("no test for null in\n{text}"));
    // The block of that `if` ends at the first brace that stands as far in as its line.
    let line = before.lines().last().unwrap();
    let tab = &line[..line.len() - line.trim_start().len()];
    let (present, rest) = after.split_once(&format!("\n{tab}}}")).unwrap();
    assert!(present.contains("temp0.write(temp2);"), "{text}");
    for other in [before, rest] {
        assert!(!other.contains("temp0.write("), "{text}");
    }
    // The `invalidate` of a lost input is in the branch before the one that tests for null.
    assert!(!rest.contains("temp0.invalidate"), "{text}");
    // It is the one statement of that branch: a call before the `if` would run for a null too.
    let mut lines: Vec<&str> = before.lines().collect();
    assert_eq!(before.matches("temp0.invalidate").count(), 1, "{text}");
    let call = lines
        .iter()
        .position(|line| line.contains("temp0.invalidate"));
    let call = call.unwrap();
    let alone = |lines: &[&str], call: usize| {
        let lost = lines[call - 1].trim();
        lost.starts_with("if ") && lost.ends_with('{') && lines[call + 1].trim() == "} else {"
    };
    assert!(alone(&lines, call), "{text}");
    // #5713: with the call moved there, an `else` still follows it, and this check sees the move.
    lines.swap(call - 1, call);
    let moved = lines.join("\n");
    let (_, tested) = moved.rsplit_once("temp0.invalidate").unwrap();
    assert!(tested.contains("} else {\n"), "{moved}");
    assert!(!alone(&lines, call - 1), "{moved}");
}

/// COLL-6, EXPR-21: in value code `in` calls core's candidate for an entry of a list, a member
/// of a set, a key of a dictionary and an entry of one.
#[test]
fn membership_calls_the_candidate_of_each_collection() {
    let (output, said) = written(&[(
        "m.hgl",
        "module m
const fn listed(x: i64, values: list<i64>) -> bool => x in values
const fn member(x: str, values: set<str>) -> bool => x in values
const fn keyed(x: str, values: dict<str, i64>) -> bool => x in values
const fn paired(x: tuple<str, i64>, values: dict<str, i64>) -> bool => x in values
",
    )]);
    assert_eq!(said, [""; 0]);
    let (core, m) = (crate_text(&output, "core_"), crate_text(&output, "m"));
    let text = "::hgl_engine::types::Str";
    let members = format!("::hgl_engine::collections::Members<{text}>");
    let entries = format!("::hgl_engine::collections::Entries<{text}, i64>");
    let pair =
        format!("::hgl_engine::composite::Both<{text}, ::hgl_engine::composite::Both<i64, ()>>");
    for (caller, entry, values) in [
        ("listed", "i64", "::std::vec::Vec<i64>"),
        ("member", text, members.as_str()),
        ("keyed", text, entries.as_str()),
        ("paired", pair.as_str(), entries.as_str()),
    ] {
        let body = function(m, caller);
        let calls: Vec<&str> = body.split("::core_::").skip(1).collect();
        let [call] = calls[..] else {
            panic!("one call of core in {body}");
        };
        let (callee, _) = call.split_once('(').unwrap();
        assert!(callee.starts_with("in_"), "{body}");
        let signature = format!("pub fn {callee}(mut entry: {entry}, mut values: {values}) -> ");
        assert!(core.contains(&signature), "{signature}\n{core}");
    }
}
