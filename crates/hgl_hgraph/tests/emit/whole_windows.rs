//! TIME-7, TYPE-11: a window given whole inside another value
//! (hgl-compiler#2417). hgraph replaces its samples, with no arrival in the
//! delta, so the target refuses it and names what to write.

use super::emit;

/// A struct that holds a window, for the programs below.
const HELD: &str = "module m
struct Held {
    last: i64
    held: rolling_window<i64, 3, 1>
}
struct Outer {
    inner: Held
}
struct Rows {
    n: i64
    rows: list<rolling_window<i64, 3, 1>>
}
";

/// The refusal of a whole `ty` written at `place` of a program.
fn refused(place: &str, ty: &str) -> String {
    format!(
        "m.hgl:{place} the hgraph target does not write a window given whole in a `{ty}` \
         (give what changed instead, with `delta_value`) yet"
    )
}

/// TIME-7, TYPE-11. A direct input passes its arrivals on. A whole
/// read of the output would replace the samples.
#[test]
fn a_window_given_whole_inside_any_form_is_refused() {
    for ty in [
        "Held",
        "tuple<i64, rolling_window<i64, 3, 1>>",
        "list<rolling_window<i64, 3, 1>>",
        "list<rolling_window<i64, 3, 1>, 2>",
        "dict<str, rolling_window<i64, 3, 1>>",
        "dict<str, Held>",
        "dict<str, tuple<i64, rolling_window<i64, 3, 1>>>",
        "dict<str, list<rolling_window<i64, 3, 1>>>",
        "dict<str, dict<str, Outer>>",
    ] {
        for (give, place) in [("return", "16:12"), ("out =", "16:11")] {
            let guard = if ty.starts_with("dict") || ty == "list<rolling_window<i64, 3, 1>>" {
                "valid(b)"
            } else {
                "all_valid(b)"
            };
            let publish = |source: &str| {
                format!(
                    "{HELD}fn on(b: {ty}) -> {ty} {{\ninject out\n    when {guard} {{\n    {give} {source}\n}} }}\n"
                )
            };
            // TIME-7. The output itself is never an input passed on.
            let whole = publish("out");
            assert_eq!(
                emit(&[("m.hgl", &whole)]).reported,
                [refused(place, ty)],
                "{whole}"
            );
            let program = publish("b");
            let emitted = emit(&[("m.hgl", &program)]);
            assert_eq!(emitted.reported, [""; 0], "{program}");
            let unit = emitted.module_cpp("m");
            assert!(
                unit.contains("::hglrt::pass_on(out_, b_hgl, "),
                "{program}\n{unit}"
            );
        }
    }
}

/// The other places that publish a value: a part of `out`, a branch of an
/// `if`, a dictionary or a comprehension written with a part read whole,
/// and an instance of a generic node. The analyser itself refuses a
/// list of windows' values written inside another value (#2528).
#[test]
fn each_place_that_publishes_refuses_it() {
    for (code, place, ty) in [
        (
            "fn on(b: Held) -> Outer {\ninject out\nwhen all_valid(b) {\nout.inner = b\n} }",
            "16:13",
            "Held",
        ),
        (
            "fn on(b: dict<str, Held>, c: bool) -> dict<str, Held> { when {\nreturn if c { b } else { {:} }\n} }",
            "14:8",
            "dict<str, Held>",
        ),
        (
            "fn on(b: dict<str, Held>) -> dict<str, Held> { when all_valid(b[\"a\"]) {\nreturn {\"a\": b[\"a\"]}\n} }",
            "14:8",
            "dict<str, Held>",
        ),
        (
            "fn on(b: dict<str, Rows>) -> list<Rows> { when {\nreturn [for k, r in b: r]\n} }",
            "14:8",
            "list<Rows>",
        ),
        (
            "fn same<T>(a: T, b: T, c: bool) -> T { when {\nreturn if c { a } else { b }\n} }\nfn on(b: dict<str, Held>, c: bool) -> dict<str, Held> => same(b, b, c)",
            "14:8",
            "dict<str, Held>",
        ),
    ] {
        let program = format!("{HELD}{code}\n");
        assert_eq!(
            emit(&[("m.hgl", &program)]).reported,
            [refused(place, ty)],
            "{program}"
        );
    }
}

/// What stays written: the change of a value that holds a window, an empty
/// value, which holds none, alone or inside a literal, an arrival, and a
/// value with no window.
#[test]
fn a_change_an_empty_value_and_an_arrival_are_written() {
    for code in [
        "fn on(b: dict<str, Held>) -> dict<str, Held> { when { return delta_value(b) } }",
        "fn on(b: tuple<i64, rolling_window<i64, 3, 1>>) -> tuple<i64, rolling_window<i64, 3, 1>> { when { return delta_value(b) } }",
        "fn on(x: i64) -> tuple<i64, rolling_window<i64, 3, 1>> { when { return (x, x) } }",
        "fn on(x: i64) -> dict<str, Held> { when { return {:} } }",
        "fn on(x: i64) -> list<rolling_window<i64, 3, 1>> { when { return [] } }",
        "fn opened(x: i64) -> dict<str, dict<str, rolling_window<i64, 3, 1>>> { when { return {\"a\": {:}} } }",
        "fn noted(x: i64) -> tuple<i64, list<rolling_window<i64, 3, 1>>> { when { return (x, []) } }",
        "fn made(x: i64) -> dict<str, Rows> { when { return {\"a\": Rows(n: x, rows: [])} } }",
        "fn chosen(x: i64) -> dict<str, dict<str, rolling_window<i64, 3, 1>>> { when { return {\"a\": if x > 0 { {:} } else { {:} }} } }",
        "fn each(x: i64) -> list<list<rolling_window<i64, 3, 1>>> { when { return [for n in [1, 2]: []] } }",
        "fn on(x: i64) -> rolling_window<i64, 3, 1> { when { return x } }",
        "fn on(b: rolling_window<i64, 3, 1>) -> list<i64> { when all_valid(b) { return b } }",
    ] {
        let program = format!("{HELD}{code}\n");
        assert_eq!(
            emit(&[("m.hgl", &program)]).reported,
            [] as [&str; 0],
            "{program}"
        );
    }
}
