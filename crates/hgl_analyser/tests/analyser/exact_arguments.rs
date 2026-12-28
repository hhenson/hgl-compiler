//! GEN-5l (R5) in the analyser: an `if` or a block with a literal in it,
//! and an `atomic<S>` or window connection given to a value candidate, are
//! compared as any argument is.

use crate::common::{Checked, module, selected};

/// `text` checked with no error; two candidates may tie for another call.
fn accepted(text: &str) -> Checked {
    let checked = module(text);
    assert!(!checked.rejected, "{}", checked.report);
    checked
}

/// An operator `name` with a candidate for each of `types`.
fn operator(name: &str, types: [&str; 2]) -> String {
    let [first, second] = types;
    format!(
        "operator {name}<T>(value: T) -> str\n\
         impl const fn {name}(value: {first}) -> str => \"first\"\n\
         impl const fn {name}(value: {second}) -> str => \"second\"\n"
    )
}

/// GEN-5l, CTRL-10: an `if` has the one type of its branches' values and a
/// block that of its last expression, so each is taken as it is or widened
/// as that type is, whatever is written in it.
#[test]
fn a_branch_with_a_literal_is_compared_by_its_own_type() {
    // The candidate selected first, then the other.
    let rows = [
        ("if q { n } else { n }", ["i64", "i64?"]),
        ("if q { n } else { 0 }", ["i64", "i64?"]),
        (
            "if q { 0 } else { if r { n } else { -1 } }",
            ["i64", "i64?"],
        ),
        ("{ 1 }", ["i64", "i64?"]),
        ("if q { n } else { 0 }", ["i64", "any"]),
        ("if q { 1.5 } else { 2 }", ["f64", "f64?"]),
        ("if q { [n] } else { [0] }", ["list<i64>", "list<i64>?"]),
        ("if q { [1] } else { [2] }", ["list<f64>", "list<f64>?"]),
        ("if q { ns } else { [] }", ["list<i64>", "list<i64>?"]),
        // A null branch makes it a `T?`, which `any` or a parent widens.
        ("if q { n } else { null }", ["i64?", "any"]),
        ("if q { x } else { 0 }", ["i64?", "any"]),
        ("if q { [n] } else { null }", ["list<i64>?", "any"]),
        ("if q { d } else { null }", ["Dog?", "Animal?"]),
        (
            "if q { if r { d } else { a } } else { null }",
            ["Animal?", "any"],
        ),
        (
            "if q { null } else { if r { a } else { d } }",
            ["Animal?", "any"],
        ),
        // GEN-5k (R4): a `T?` taken whole outranks a read of it (ERR-12).
        ("if q { x } else { 0 }", ["i64?", "i64"]),
        ("if q { x } else { 0 }", ["any", "i64"]),
    ];
    let mut operators = String::new();
    let mut body = String::new();
    let mut expected = Vec::new();
    for (row, (argument, [chosen, other])) in rows.into_iter().enumerate() {
        for (order, types) in [[chosen, other], [other, chosen]].into_iter().enumerate() {
            let name = format!("pick{row}_{order}");
            operators += &operator(&name, types);
            body += &format!("let v{row}_{order} = {name}({argument})\n");
            expected.push(format!("{name}({chosen})"));
        }
    }
    let checked = accepted(&format!(
        "abstract struct Animal {{ name: str }}\nstruct Dog : Animal {{}}\n{operators}\
         const fn calls(q: bool, r: bool, n: i64, ns: list<i64>, d: Dog, a: Animal, x: i64?) {{\n{body}}}\n"
    ));
    let mut chosen = selected(&checked, "calls");
    chosen.retain(|call| call.starts_with("pick"));
    assert_eq!(chosen, expected);
}

/// GEN-5l, condition 4: the exact match stands before R6, though the other
/// candidate is concrete.
#[test]
fn a_branch_with_a_literal_prefers_the_exact_generic_candidate() {
    let checked = accepted(
        "operator shown<T>(value: T) -> str\n\
         impl const fn shown<T>(value: T) -> str => \"as it is\"\n\
         impl const fn shown(value: i64?) -> str => \"widened\"\n\
         const fn calls(q: bool, n: i64) {\n\
         let a = shown(if q { n } else { 0 })\n}\n",
    );
    assert_eq!(selected(&checked, "calls"), ["shown(T)"]);
}

/// GEN-5l, condition 6: a `.member` is taken as the type it is by a
/// parameter of its enum, and widened by one of that enum's `?` (TYPE-7).
#[test]
fn a_contextual_member_prefers_its_enum_to_the_nullable() {
    let mut operators = String::new();
    let mut body = String::new();
    let mut expected = Vec::new();
    for (row, argument) in [
        ".red",
        "{ .red }",
        "if q { .red } else { .green }",
        "if q { .red } else { c }",
    ]
    .into_iter()
    .enumerate()
    {
        for (order, types) in [["Color", "Color?"], ["Color?", "Color"]]
            .into_iter()
            .enumerate()
        {
            let name = format!("shade{row}_{order}");
            operators += &operator(&name, types);
            body += &format!("let v{row}_{order} = {name}({argument})\n");
            expected.push(format!("{name}(Color)"));
        }
    }
    let checked = accepted(&format!(
        "enum Color {{ red, green }}\n{operators}\
         const fn calls(q: bool, c: Color) {{\n{body}}}\n"
    ));
    assert_eq!(selected(&checked, "calls"), expected);
    // Two enums that both have the member are each its type.
    let checked = module(&format!(
        "enum Color {{ red, green }}\nenum Signal {{ red, amber }}\n{}\
         const fn calls() -> str => shade(.red)\n",
        operator("shade", ["Color", "Signal"])
    ));
    assert!(
        checked.report.contains("operator.ambiguous"),
        "{}",
        checked.report
    );
}

/// TYPE-14: a bare `null` has no type of its own, and stays tied.
#[test]
fn a_bare_null_stays_tied() {
    for argument in ["null", "{ null }"] {
        let checked = module(&format!(
            "{}const fn calls() -> str => pick({argument})\n",
            operator("pick", ["i64?", "str?"])
        ));
        let errors: Vec<_> = (checked.findings.iter())
            .map(|found| found.code.as_str())
            .filter(|code| !code.starts_with("warning/"))
            .collect();
        assert_eq!(
            errors,
            ["operator/operator.ambiguous"],
            "{}",
            checked.report
        );
    }
}

/// GEN-5l, GEN-5d, TYPE-9, TYPE-11: lifting passes an `atomic<S>` as its S
/// and a window as the list it reads as, and neither is a widening.
#[test]
fn a_connection_is_compared_as_lifting_passes_it() {
    let rows = [
        ("Quote", ["Quote", "Quote?"]),
        ("atomic<Quote>", ["Quote", "Quote?"]),
        ("atomic<Quote>", ["Quote", "any"]),
        ("atomic<tuple<i64, str>>", ["tuple<i64, str>", "any"]),
        ("rolling_window<i64, 2>", ["list<i64>", "list<i64>?"]),
        ("rolling_window<i64, 2>", ["list<i64>", "any"]),
    ];
    let mut text = "struct Quote { bid: i64 }\n".to_string();
    for (row, (connection, [chosen, other])) in rows.into_iter().enumerate() {
        for (order, types) in [[chosen, other], [other, chosen]].into_iter().enumerate() {
            let name = format!("pick{row}_{order}");
            text += &operator(&name, types);
            text += &format!("fn call{row}_{order}(value: {connection}) -> str => {name}(value)\n");
        }
    }
    let checked = accepted(&text);
    for (row, (connection, [chosen, _])) in rows.into_iter().enumerate() {
        for order in 0..2 {
            assert_eq!(
                selected(&checked, &format!("call{row}_{order}")),
                [format!("lifted pick{row}_{order}({chosen})")],
                "{connection}"
            );
        }
    }
    let checked = accepted(
        "struct Quote { bid: i64 }\n\
         operator marked<T>(value: T) -> str\n\
         impl const fn marked<T>(value: T) -> str => \"as it is\"\n\
         impl const fn marked(value: Quote?) -> str => \"widened\"\n\
         fn calls(quote: atomic<Quote>) -> str => marked(quote)\n",
    );
    assert_eq!(selected(&checked, "calls"), ["lifted marked(T)"]);
}
