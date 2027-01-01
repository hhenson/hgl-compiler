//! The temporal candidate that an operator selects for a call in a graph (GEN-4, GEN-5): of
//! the program, of another module and of core, and core's `keys` of a connection (SET-1).

use super::{module, written};
use crate::Output;

fn holds(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// The text of the crate `name`.
fn krate<'a>(output: &'a Output, name: &str) -> &'a str {
    let path = format!("crates/{name}/src/lib.rs");
    let file = output.files.iter().find(|file| file.path == path);
    &file.unwrap_or_else(|| panic!("no {path}")).text
}

/// Whether the crate `name` uses the crate `used`.
fn uses(output: &Output, name: &str, used: &str) -> bool {
    let made = output.crates.iter().find(|made| made.name == name);
    made.unwrap().uses.iter().any(|name| name == used)
}

/// What each test is blocked by.
fn blocked(output: &Output) -> Vec<Option<&str>> {
    let tests = output.tests.iter();
    tests
        .map(|test| test.blocked.as_ref()?.unsupported_form.as_deref())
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

const LOWER: &str = "module lower
export operator score<T>(x: T) -> i64
export fn scored<T>(x: T) -> i64 requires score(T) -> i64 => score(x)
";

/// GEN-2, GEN-16: an instance calls the candidate of a module that its own does not import,
/// where that one's crate does not use it. Where it does, the call is refused.
#[test]
fn a_candidate_of_a_module_that_is_not_imported() {
    let grades = "module grades
use lower::{score}
export struct Grade {
    rank: i64
    note: str
}
impl fn score(x: Grade) -> i64 => x.rank
";
    let client = "module client
use lower::{scored}
use grades::{Grade}
fn through(rank: i64, note: str) -> i64 => scored(Grade(rank: rank, note: note))
test far { assert eval through([1], [\"a\"]) == [1] }
";
    let files = [
        ("lower.hgl", LOWER),
        ("grades.hgl", grades),
        ("client.hgl", client),
    ];
    let (output, said) = written(&files);
    assert_eq!(said, [""; 0]);
    assert_eq!(blocked(&output), [None]);
    assert!(uses(&output, "lower", "grades") && !uses(&output, "grades", "lower"));
    holds(krate(&output, "lower"), &["::grades::score(wiring, x"]);

    // The crate of `grades` now uses that of `lower`.
    let more = format!("{grades}fn here(x: Grade) -> i64 => scored(x)\n")
        .replace("{score}", "{score, scored}")
        + "test near { assert eval here([Grade(rank: 1, note: \"a\")]) == [1] }\n";
    let (output, _) = written(&[("lower.hgl", LOWER), ("grades.hgl", &more)]);
    let back = "a specialization that calls back into a crate that uses its own";
    assert_eq!(blocked(&output), [Some(back)]);
}

/// A candidate with no body in HGL is refused by its own name, and so is one that is given a
/// function.
#[test]
fn what_stays_refused_names_its_form() {
    let (_, said) = module(
        "module m
operator visit<R>(f: fn(i64) -> R, a: i64) -> i64
impl fn visit<R>(f: fn(i64) -> R, a: i64) -> i64 => a + 100
fn visited(a: i64) -> i64 => visit(fn(x) => x + 1, a)
fn present(x: i64?) -> i64 => not_null(x)
",
    );
    let [visit, null] = said.as_slice() else {
        panic!("{said:?}");
    };
    assert_eq!(
        visit,
        "3: the function specialized with a callable argument `visit`"
    );
    assert!(null.starts_with("5: "), "{null}");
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

/// OPS-9, OPS-17: core's bodies for `.identity`, of scalars and of nullable ones, and for a
/// window of a connection by ticks and by a duration.
#[test]
fn the_candidates_of_core_are_written() {
    let (output, said) = written(&[(
        "m.hgl",
        "module m
fn sum(a: i64, b: i64) -> i64 => a +{invalid: .identity} b
fn less(a: f64, b: f64) -> f64 => a -{invalid: .identity} b
fn of_nullables(a: i64?, b: i64?) -> i64? => a +{invalid: .identity} b
const fn count(xs: list<f64>) -> i64 => len(xs)
fn recent(x: f64) -> i64 => count(convert<rolling_window<f64, 3>>(x))
fn timed(x: f64) -> i64 => count(convert<rolling_window<f64, 3us, 0s>>(x))
",
    )]);
    assert_eq!(said, [""; 0]);
    holds(
        krate(&output, "core_"),
        &[
            "fn sum_of_atomic_i64_i64_i64(",
            "fn difference_of_atomic_f64_f64_f64(",
            "fn sum_of_valid_i64_(",
            "type Out = ::hgl_engine::window::CountWindow<f64, 3, 3>;",
            "wiring.time_window::<_, 3, 0>(temp0)",
        ],
    );
}
