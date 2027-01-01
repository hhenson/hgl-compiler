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
        "wiring.switch::<_, ::hgl_engine::Wire<()>>(const {",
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
            "wiring.switch::<_, ::hgl_engine::Wire<()>>(",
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
            "wiring.switch_in_order(const {",
            "if !wiring.continues(1) { return ",
            "if !wiring.continues(2) { return ",
        ],
    );
}

/// CTRL-5, FN-3: the program that `tests/printed_once.rs` of the driver compiles and runs is
/// what is written for its HGL. Where a later branch has work of its own, the engine wires
/// the branches in order.
#[test]
fn the_program_that_prints_once_is_written_whole() {
    let goldens = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
        .join("../hgl_rust_driver/tests/goldens/printed_once");
    let read = |name: &str| {
        let text = std::fs::read_to_string(goldens.join(name)).unwrap();
        text.replace("\r\n", "\n")
    };
    let (text, said) = module(&read("printed_once.hgl"));
    assert_eq!(said, [""; 0]);
    // The attributes and the heading can stand only at the start of a crate.
    let (_, text) = text.split_once("Do not edit.\n").unwrap();
    assert!(
        text == read("printed_once.txt"),
        "`printed_once.txt` has to be:\n{text}"
    );
}

/// CTRL-7, CTRL-13, TYPE-5: a struct comes in with all its fields, leaves its branch as
/// their wires, and is a struct again after the selection. A `var` says where it is read.
#[test]
fn a_struct_is_taken_and_given_whole() {
    let (text, said) = written(
        "struct Quote {
    bid: i64
    ask: i64
}
fn chosen(on: bool, a: Quote, b: Quote) -> Quote => if on { a } else { b }
fn moved(on: bool, a: Quote) -> i64 {
    var last = a
    if on { last.bid = last.ask }
    return last.bid
}
fn paired(on: bool, a: tuple<i64, i64>) -> tuple<i64, i64> => if on { a }
",
    );
    assert_eq!(said, [""; 0]);
    let parts = [
        "let a = wiring.outer_whole(&a);",
        "{ let whole = a.clone().or_silent(|| ::hgl_engine::StructWire::new(",
        "let temp0 = { let whole = wiring.if_else(const {",
        "let mut last = wiring.held_whole(&last);",
        "wiring.reads_whole(&last);",
        "wiring.if_then(const {",
    ];
    holds(&text, &parts);
}

/// CTRL-6, CTRL-14: a bare `return` in a default that no value reaches gives a list that
/// never ticks. Its closure's result is dropped, so the list says its own length.
#[test]
fn a_dropped_list_says_its_length() {
    let (text, said) = written(
        "fn pick(b: bool, a: list<i64, 2>, c: list<i64, 2>) -> list<i64, 2> {
    var q = a
    switch b {
        case true: q = a
        case false: q = c
        default: { return }
    }
    return q
}
",
    );
    assert_eq!(said, [""; 0]);
    let silent = "::std::array::from_fn::<_, 2, _>(|_| wiring.replay::<i64>(vec![]))";
    holds(&text, &["let _ = (|| {", silent]);
    assert!(!text.contains("from_fn(|_|"), "{text}");
}

/// TYPE-5, CTRL-7, CTRL-14, RUN-4: a branch has a tuple or a list as the graph around it
/// does, a parameter by reference and a local in a box. So does what takes its result.
#[test]
fn a_tuple_keeps_its_storage_in_a_branch() {
    let (text, said) = written(
        "fn turned(on: bool, a: tuple<i64, i64>) -> i64 {
    var last = a
    if on { last = (last[1], last[0]) }
    return last[0]
}
fn first(on: bool, a: list<i64, 2>, b: list<i64, 2>) -> i64 {
    let made = if on { a } else { b }
    return made[0]
}
",
    );
    assert_eq!(said, [""; 0]);
    let parts = [
        "let mut last = ::hgl_engine::composite::stored(|| wiring.held_whole(&*last));",
        "wiring.reads_whole(&*last);",
        "last = ::hgl_engine::composite::stored(|| wiring.if_else(",
        "let a = &*::hgl_engine::composite::stored(|| wiring.outer_whole(&*a));",
        "let temp0 = &*::hgl_engine::composite::stored(|| wiring.if_else(",
        "let made = ::hgl_engine::composite::stored(|| *temp0);",
    ];
    holds(&text, &parts);
}

/// TIME-2, EXPR-34: a `var` that is asked for its type alone is read, before either arm.
#[test]
fn a_question_of_a_var_is_a_read_of_it() {
    let (text, said) = written(
        "abstract struct Base { id: i64 }
struct Named: Base { size: i64 }
fn kind(on: bool, b: Base) -> i64 {
    var last = b
    if on {
        if last is Named { return 1 } else { return 2 }
    }
    return 3
}
",
    );
    assert_eq!(said, [""; 0]);
    let read = "        wiring.reads_whole(&last);\n        if last.holds(wiring, ";
    holds(&text, &[read]);
    assert_eq!(text.matches("reads_whole(").count(), 1, "{text}");
}

/// EXPR-6, FN-3: what the right side of `&&` or `||` asks is read only where that is
/// evaluated, and what the left side asks always.
#[test]
fn a_skipped_question_reads_nothing() {
    let (text, said) = written(
        "abstract struct Base { id: i64 }
struct Named: Base { size: i64 }
fn kind(on: bool, b: Base, c: Base, const check: bool, const other: bool) -> i64 {
    var last = b
    var next = c
    if on {
        if check && (last is Named) { return 1 }
        if last is Named || (other && !(next is Named)) { return 2 }
        return 4
    }
    return 3
}
",
    );
    assert_eq!(said, [""; 0]);
    let parts = [
        "        if check && { wiring.reads_whole(&last); last.holds(wiring, ",
        "wiring.reads_whole(&last);\n",
        " || (other && { wiring.reads_whole(&next); !next.holds(wiring, ",
    ];
    holds(&text, &parts);
    assert!(!text.contains("wiring.reads_whole(&next);\n"), "{text}");
}

/// CTRL-6, TYPE-7: a label of an enum is its member, by its place and its name.
#[test]
fn an_enum_selects() {
    let (text, said) = written(
        "enum Side { buy = 4, sell }
fn edge(side: Side, bid: i64, ask: i64) -> i64 {
    switch side { case .sell: { return bid }
        default: { return ask } }
}
fn ordered(order: CmpResult, x: i64) -> i64 {
    var last = x
    switch order { case .greater: last = doubled(x) }
    return last
}
test t { eval edge([Side.buy], [1], [2]) }
",
    );
    assert_eq!(said, [""; 0]);
    let parts = [
        "side: Wire<::hgl_engine::types::Member>",
        "cases.case(::hgl_engine::types::Member::new(1, \"Side.sell\"), |wiring| {",
        "cases.case(::hgl_value_rules::compare::CmpResult::Greater, |wiring| {",
        "wiring.replay::<::hgl_engine::types::Member>(vec![(0, ::hgl_engine::types::Member::new(0, \"Side.buy\"))])",
    ];
    holds(&text, &parts);
}

/// Each form that is not written is named where it stands.
#[test]
fn the_other_selections_are_named() {
    let (_, said) = written(
        "struct Quote { bid: i64 }
fn recent(x: i64) -> rolling_window<i64, 3> { when { return x } }
fn size(xs: rolling_window<i64, 3>) -> i64 { when { return len(xs) } }
fn swapped(on: bool, x: i64, y: i64) -> i64 {
    var a = x
    var b = y
    if on { a = y
        b = x }
    return a - b
}
fn beside(on: bool, x: i64, y: dict<i64, f64>) -> f64 {
    var a = x
    var b = y
    if on { a = x
        b = y }
    return b[1]
}
fn taken(on: bool, xs: rolling_window<i64, 3>) -> i64 => if on { size(xs) }
fn given(on: bool, x: i64) -> rolling_window<i64, 3> => if on { recent(x) }
fn rows(on: bool, xs: list<i64>) -> list<i64> => if on { xs }
fn held(on: bool, quote: Quote?) -> Quote? => if on { quote }
",
    );
    assert_eq!(
        said,
        [
            "16: an `if` that gives more than one connection, one of them of `dict<i64, f64>`",
            "20: an `if` with a branch that takes a connection of `rolling_window<i64, 3>`",
            "21: an `if` that gives a connection of `rolling_window<i64, 3>`",
            "22: an `if` that gives a connection of `list<i64>`",
            "23: an `if` that gives a connection of `Quote?`",
        ]
    );
}

/// CTRL-4, CTRL-14: several results leave a branch as the parts of one composite, and
/// each goes to its own `var` after the selection.
#[test]
fn a_selection_gives_several_results() {
    let (text, said) = written(
        "struct Quote { bid: i64 }
fn swapped(on: bool, x: i64, q: Quote) -> i64 {
    var a = x
    var last = q
    if on {
        a = q.bid
        last = Quote(bid: x)
    }
    return a - last.bid
}
",
    );
    assert_eq!(said, [""; 0]);
    let parts = [
        "    let given_results = wiring.if_else(const {",
        "::hgl_engine::composite::Both { first: a, rest: ::hgl_engine::composite::Both { \
         first: { let whole = last.clone().or_silent(|| ",
        "    a = given_results.first;\n    last = ::hgl_engine::StructWire::new(",
        "(\"bid\", given_results.rest.first.first.into()), ",
    ];
    holds(&text, &parts);
}

/// CTRL-4: the results of one selection are held to the size of one composite, as Rust
/// resolves their type one in another.
#[test]
fn too_many_results_are_named() {
    let selection = |count: usize| {
        let each = |text: &dyn Fn(usize) -> String| (0..count).map(text).collect::<String>();
        let first = each(&|nth| format!("    var v{nth} = x\n"));
        let given = each(&|nth| format!("        v{nth} = y\n"));
        // Each is read after the selection, or it is no result.
        let read = each(&|nth| format!("v{nth} + ")) + "x";
        format!(
            "fn many(on: bool, x: i64, y: i64) -> i64 {{\n{first}    if on {{\n{given}    }}\n    \
             return {read}\n}}\n"
        )
    };
    assert_eq!(written(&selection(20)).1, [""; 0]);
    let at = 3 + 150 + 1;
    let said = format!("{at}: an `if` that gives so many connections");
    assert_eq!(written(&selection(150)).1, [said]);
}

/// TYPE-14, TYPE-15, UNIT-8: a null that a branch gives is published, and a `T` given for a
/// `T?` is seen as one. An optional argument that is left out has no value.
#[test]
fn a_null_is_a_value_that_a_branch_gives() {
    let (text, said) = written(
        "fn nulled(on: bool, x: i64?) -> i64? => if on { x } else { null }
fn seen(on: bool, y: i64, x: i64?) -> i64? => if on { x } else { y }
fn left(x: i64, y: i64? = null) -> i64? => y
fn leaves(x: i64) -> i64? => left(x)
",
    );
    assert_eq!(said, [""; 0]);
    let option = "::std::option::Option<i64>";
    let null = "wiring.replay(vec![(0, ::std::option::Option::<i64>::None)])";
    let silent = format!("wiring.replay::<{option}>(vec![])");
    holds(&text, &[null, &silent, "wiring.nullable(y)"]);
    assert_eq!(text.matches(null).count(), 1, "{text}");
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
    let parts = [
        "wiring.switch::<_, ::hgl_engine::Wire<()>>(",
        "cases.default(",
        "let _ = (|| {",
    ];
    holds(&text, &parts);
}

/// CTRL-6, CTRL-14, FN-3: such a default returns what the graph gives, whatever the
/// selection gives. A struct is taken apart for the selection alone.
#[test]
fn a_covered_return_is_of_the_graphs_type() {
    let (text, said) = written(
        "struct Quote { bid: i64 }
fn pick(b: bool, a: Quote, c: Quote, x: i64) -> i64 {
    var q = a
    switch b {
        case true: q = a
        case false: q = c
        default: return x
    }
    return q.bid
}
",
    );
    assert_eq!(said, [""; 0]);
    let parts = [
        "let _ = (|| {\n                x\n            })();",
        "{ let whole = q.clone().or_silent(|| ",
    ];
    holds(&text, &parts);
    assert!(!text.contains("= x.or_silent("), "{text}");
}
