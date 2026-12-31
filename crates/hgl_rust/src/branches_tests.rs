//! `if` and `switch` over a connection as text (`graphs::branches`). The driver's
//! `generated::branches` compiles and runs programs of them.

use crate::tests::module;

/// A node, and `source` after it.
fn written(source: &str) -> (String, Vec<String>) {
    module(&format!(
        "module m
fn doubled(x: i64) -> i64 {{ when valid(x) {{ return x * 2 }} }}
{source}"
    ))
}

/// Each of `parts` is in `text`.
fn holds(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// CTRL-2, CTRL-3, CTRL-13: each branch wires a graph of its own from what it takes,
/// and one that the source leaves out has none.
#[test]
fn an_if_has_a_closure_for_each_branch() {
    let (text, said) = written(
        "fn chosen(open: bool, x: i64) -> i64 => if open { doubled(x) } else { x }
fn opened(open: bool, x: i64) -> i64 => if open { x }
",
    );
    assert_eq!(said, [""; 0]);
    let host =
        "(const { &::hgl_engine::NodeDesc { name: \"if\", at: crate::at(3) } }, open, |wiring| {";
    let both = format!(
        "    let temp0 = wiring.if_else{host}
        let x = wiring.outer(x);
        let temp0 = crate::doubled(wiring, x);
        if wiring.failure().is_some() {{
            return wiring.replay::<i64>(vec![]);
        }}
        temp0
    }}, |wiring| {{
        let x = wiring.outer(x);
        x
    }});
    if wiring.failure().is_some() {{
        return wiring.replay::<i64>(vec![]);
    }}
    temp0
"
    );
    holds(&text, &[&both, "let temp0 = wiring.if_then(const {"]);
}

/// CTRL-6, UNIT-13: a label is written as its value. A value with no case fails in
/// the engine, so nothing is written for it.
#[test]
fn a_switch_has_a_case_for_each_label() {
    let (text, said) = written(
        "const low: i64 = 3
const next: i64 = low + 1
fn by_text(side: str, x: i64) -> i64 {
    switch side { case \"buy\": { return doubled(x) }
        default: { return x } }
}
fn by_number(n: i64, x: i64) -> i64 {
    var last = x
    switch n { case next: last = doubled(last) }
    return last
}
",
    );
    assert_eq!(said, [""; 0]);
    let parts = [
        "    wiring.switch(const { &::hgl_engine::NodeDesc { name: \"switch\", at: crate::at(6) } }, side, |cases| {\n",
        "        cases.case(::hgl_engine::types::Str::from(\"buy\"), |wiring| {\n",
        "        cases.default(|wiring| {\n",
        "    last = wiring.switch(",
        "        cases.case(4, |wiring| {\n",
        "            let mut last = wiring.held(last);\n",
        "            wiring.reads(last);\n            last = crate::doubled(wiring, last);\n",
    ];
    holds(&text, &parts);
    assert_eq!(text.matches("cases.default(").count(), 1, "{text}");
}

/// CTRL-6: a `switch` with no result says so, as one with no label has nothing else
/// from which Rust could tell.
#[test]
fn a_switch_without_a_result_names_its_type() {
    let (text, said) = written(
        "fn empty(route: i64, x: i64) -> i64 {
    switch route { }
    return x
}
",
    );
    assert_eq!(said, [""; 0]);
    let parts = [
        "wiring.switch::<_, ()>(const {",
        ", route, |cases| {\n    });\n",
    ];
    holds(&text, &parts);
}

/// CTRL-6, CTRL-14: default-only writes wire inside a covered switch without
/// making the surrounding if a multi-output selection (#4988).
#[test]
fn an_if_wires_the_writes_of_a_nested_covered_default() {
    let (text, said) = written(
        "fn pick(a: bool, b: bool, x: i64) -> i64 {
    var y = x
    var z = x
    if a {
        switch b {
            case true: {}
            case false: {}
            default: {
                y = doubled(x)
                z = doubled(x)
            }
        }
    }
    return y + z
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "wiring.if_then(",
            "wiring.switch::<_, ()>(",
            "cases.default(|wiring| {",
            "y = crate::doubled(wiring, x);",
            "z = crate::doubled(wiring, x);",
        ],
    );
}

/// TIME-2, FN-3, CTRL-14: a branch says where it reads a `var` of the graph around
/// it, and before the step that does.
#[test]
fn a_read_of_a_var_is_told() {
    let (text, said) = written(
        "fn replaced(on: bool, x: i64, y: i64) -> i64 {
    var last = x
    if on { last = doubled(y) } else { last = doubled(last) }
    return last
}
",
    );
    assert_eq!(said, [""; 0]);
    let parts = [
        "        let y = wiring.outer(y);\n        let mut last = wiring.held(last);\n        \
         last = crate::doubled(wiring, y);\n",
        "        wiring.reads(last);\n        last = crate::doubled(wiring, last);\n",
    ];
    holds(&text, &parts);
    // Not of one in the graph itself.
    assert!(!text.contains("\n    wiring.reads("), "{text}");
}

/// CTRL-5, ERR-17: what follows an early `return` is in the branch that goes on.
/// Where two do, each copy says that it follows the selection.
#[test]
fn what_follows_a_return_is_in_the_branches() {
    let (text, said) = written(
        "fn early(ended: bool, x: i64) -> i64 {
    if ended { return x }
    let twice = doubled(x)
    return twice
}
fn wired(x: i64) -> i64 => doubled(x)
fn copied(n: i64, ended: bool, x: i64) -> i64 {
    var last = x
    if ended {
        last = wired(x)
        if ended { return x }
    } else { last = wired(last) }
    let twice = wired(last)
    return twice
}
",
    );
    assert_eq!(said, [""; 0]);
    let (early, copied) = text.split_once("fn wired(").unwrap();
    assert!(!early.contains("continues("), "{early}");
    holds(early, &["let twice = crate::doubled(wiring, x);"]);
    assert_eq!(copied.matches("let twice = ").count(), 2, "{copied}");
    holds(
        copied,
        &[
            "if !wiring.continues(1) { return ",
            "if !wiring.continues(2) { return ",
        ],
    );
}

/// Each form that is not written is named where it stands.
#[test]
fn the_other_selections_are_named() {
    let (_, said) = written(
        "fn held(book: dict<str, i64>) -> i64 { when valid(book) { return len(book) } }
fn swapped(on: bool, x: i64, y: i64) -> i64 {
    var a = x
    var b = y
    if on { a = y
        b = x }
    return a - b
}
fn taken(on: bool, book: dict<str, i64>) -> i64 => if on { held(book) }
fn given(on: bool, book: dict<str, i64>) -> dict<str, i64> => if on { book }
",
    );
    assert_eq!(
        said,
        [
            "7: an `if` that gives more than one connection",
            "11: an `if` with a branch that takes a connection of `dict<str, i64>`",
            "12: an `if` that gives a connection of `dict<str, i64>`",
        ]
    );
}

/// CTRL-5, CTRL-6, FN-3: the default wires a return of its own, while
/// the selection has no result and the graph continues outside it.
#[test]
fn a_covered_return_stays_inside_the_default() {
    let (text, said) = written(
        "fn pick(b: bool, x: i64) -> i64 {
    switch b {
        case true: {}
        case false: {}
        default: return x
    }
    return doubled(x)
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &["wiring.switch::<_, ()>(", "cases.default(", "let _ = (|| {"],
    );
}
