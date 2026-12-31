//! The result of an anonymous function: what its returns and its place
//! give it, and calls of one that gives none.

use crate::common::module;

/// FN-7 checks a body's result and the use of its parameters against
/// their annotations or the context of a direct call. CTRL-5 targets
/// the anonymous function for a return inside it. A function given as a
/// result is no value (FN-17), and its body is checked all the same.
#[test]
fn an_anonymous_body_is_checked_with_its_own_types() {
    let checked = module(concat!(
        "const fn bad_result(v: i64) -> i64 => (fn(x: i64) -> i64 => \"text\")(v)\n",
        "const fn bad_use(v: i64) -> i64 => (fn(x: i64) -> i64 => if x { 1 } else { 2 })(v)\n",
        "const fn inferred(v: i64) -> i64 => (fn(x) => if x { 1 } else { 2 })(v)\n",
        "const fn inferred_result(v: i64) -> str => (fn(x) { return x })(v)\n",
        "const fn good(v: i64) -> i64 => (fn(x) => x + 1)(v)\n",
        "const fn declared(v: i64) -> i64 {\n",
        "    let f = (fn() -> i64 { return \"text\" })()\n",
        "    return v\n",
        "}\n",
        "const fn nested(v: i64) -> i64 {\n",
        "    let f = (fn() => fn() -> i64 => \"text\")()\n",
        "    return v\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:61 type/type.mismatch EXPR-5",
            "m.hgl:3:61 type/type.mismatch CTRL-10",
            "m.hgl:4:50 type/type.mismatch CTRL-10",
            "m.hgl:5:60 type/type.mismatch EXPR-5",
            "m.hgl:8:35 type/type.mismatch EXPR-5",
            "m.hgl:12:22 type/function.value FN-17",
            "m.hgl:12:37 type/type.mismatch EXPR-5",
        ]
    );
}

/// FN-7, FN-17c: a direct call whose function writes no result, where its
/// place expects none, gives what the body gives: every later check has
/// the type of its value.
#[test]
fn a_direct_anonymous_call_gives_what_its_body_gives() {
    let checked = module(concat!(
        "const fn compared(t: i64) -> bool => (fn(x) => x + 1)(t) == \"a\"\n",
        "const fn reassigned(t: i64) -> i64 {\n",
        "    var z = (fn(x) => { x + 1 })(t)\n",
        "    z = \"a\"\n",
        "    return z\n",
        "}\n",
        "const fn returned(t: i64) -> str {\n",
        "    let r = (fn(a: i64) => a * 2)(t)\n",
        "    return r\n",
        "}\n",
        "fn composed(t: i64) -> str {\n",
        "    let r = (fn(a: i64) => a * 2)(t)\n",
        "    return r\n",
        "}\n",
        "fn handled(t: i64) -> str {\n",
        "    when {\n",
        "        let r = (fn(a: i64) => a * 2)(t)\n",
        "        return r\n",
        "    }\n",
        "}\n",
        "const fn resultless(t: i64) -> i64 {\n",
        "    let r = (fn(a: i64) { let b = a })(t)\n",
        "    return t\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:58 operator/operator.no_candidate OPS-2",
            "m.hgl:5:9 type/type.mismatch EXPR-5",
            "m.hgl:10:12 type/type.mismatch EXPR-5",
            "m.hgl:14:12 type/type.mismatch EXPR-5",
            "m.hgl:19:16 type/type.mismatch EXPR-5",
            "m.hgl:23:13 type/type.mismatch FN-7",
        ],
        "{}",
        checked.report
    );
    let checked = module(concat!(
        "const fn two(t: i64) -> i64 {\n",
        "    let r = (fn(a: i64) {\n",
        "        if a > 0 { return 1 }\n",
        "        return a\n",
        "    })(t)\n",
        "    return r\n",
        "}\n",
        "const fn nested(t: i64) -> i64 {\n",
        "    let r = (fn(a) => (fn(b) => b + 1)(a))(t)\n",
        "    return r\n",
        "}\n",
        "const fn generic<T>(t: T) -> T {\n",
        "    let r = (fn(a) => a)(t)\n",
        "    return r\n",
        "}\n",
        "const fn dropped(t: i64) -> i64 {\n",
        "    (fn(a: i64) { let b = a })(t)\n",
        "    return t\n",
        "}\n",
        "test direct { assert (fn(x) => x + 1)(7) == 8\n assert generic(3) == 3 }\n",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// FN-17c, CTRL-10, TYPE-14: a `null` one `return` gives makes the
/// inferred result a `T?` wherever it stands. Alone it has no type.
#[test]
fn a_null_return_makes_an_inferred_anonymous_result_nullable() {
    let source = "const fn apply<R>(f: const fn(i64) -> R, x: i64) -> R => f(x)\n";
    for (body, result, expected) in [
        ("if v > 0 { return v }\nreturn null", "i64?", None),
        ("if v > 0 { return null }\nreturn v", "i64?", None),
        (
            "if v > 2 { return v }\nif v > 0 { return null }\nreturn 7",
            "i64?",
            None,
        ),
        (
            "if v > 2 { return 1 }\nif v > 0 { return null }\nreturn 2.5",
            "f64?",
            None,
        ),
        (
            "if v > 2 { return v }\nif v > 0 { null } else { null }",
            "i64?",
            None,
        ),
        (
            "if v > 0 { return v }\nreturn null",
            "str",
            Some("type.mismatch EXPR-5"),
        ),
        ("return null", "str", Some("null.context_type TYPE-14")),
        ("null", "str", Some("null.context_type TYPE-14")),
        (
            "if v > 0 { return null } else { return null }",
            "str",
            Some("null.context_type TYPE-14"),
        ),
        (
            "if v > 0 { return null }\nreturn null",
            "str",
            Some("null.context_type TYPE-14"),
        ),
        ("if v > 0 { return v } else { null }", "i64?", None),
        (
            "if v > 0 { return v } else { null }",
            "str",
            Some("type.mismatch EXPR-5"),
        ),
        (
            "if v > 0 { null } else { return v }",
            "str",
            Some("type.mismatch EXPR-5"),
        ),
        (
            "if v > 0 { null }",
            "str",
            Some("null.context_type TYPE-14"),
        ),
        // An `if` with no `else` ends in a null, as under a written `i64?`.
        (
            "if v > 1 { return null }\nif v > 0 { return v }",
            "i64?",
            None,
        ),
        (
            "if v > 1 { return null }\nif v > 0 { return v }\nlet z = 1",
            "i64?",
            Some("return.missing FN-7"),
        ),
    ] {
        for call in ["apply(fn(v) { BODY }, x)", "(fn(v) { BODY })(x)"] {
            let call = call.replace("BODY", body);
            // A `let` gives the call no type to take its result from.
            let checked = module(&format!(
                "{source}const fn c(x: i64) -> {result} {{\nlet y = {call}\nreturn y }}\n"
            ));
            let found: Vec<_> = checked
                .summary()
                .iter()
                .map(|line| line.split_once('/').expect("a code").1.to_string())
                .collect();
            assert_eq!(
                found,
                Vec::from_iter(expected),
                "{call}: {}",
                checked.report
            );
        }
    }
    // Two types stay two types with a `null` between them.
    let checked = module(&format!(
        "{source}{}",
        concat!(
            "const fn c(x: i64) -> i64? {\n",
            "    let y = apply(fn(v) {\n",
            "        if v > 2 { return v }\n",
            "        if v > 0 { return null }\n",
            "        return \"text\"\n",
            "    }, x)\n",
            "    return y\n",
            "}\n",
        ),
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert!(
        checked.summary()[0].contains("type.mismatch"),
        "{}",
        checked.report
    );
}

/// FN-17c, GEN-2b, GEN-2c: an incomplete result reports the expression
/// that needs a type. A non-nullable result place can supply that type.
#[test]
fn an_incomplete_anonymous_result_reports_its_missing_context() {
    let source = concat!(
        "const fn apply<R>(f: const fn(i64) -> R, x: i64) -> R => f(x)\n",
        "const fn required<T>(value: T?) -> T => value\n",
    );
    for (value, primary, code, rule) in [
        ("[]", "[]", "type/sequence.context_type", "EXPR-9"),
        ("([], 1)", "[]", "type/sequence.context_type", "EXPR-9"),
        ("(null, 1)", "null", "type/null.context_type", "TYPE-14"),
        (
            "required(null)",
            "required",
            "type/generic.unresolved",
            "GEN-8",
        ),
    ] {
        for callback in [
            format!("fn(v) => {value}"),
            format!("fn(v) {{ return {value} }}"),
        ] {
            for (place, result) in [("", "str"), (": list<i64>?", "list<i64>?")] {
                let checked = module(&format!(
                    "{source}const fn sample(x: i64) -> {result} {{\n\
                     let y{place} = apply({callback}, x)\nreturn y\n}}"
                ));
                assert_eq!(
                    checked.findings.len(),
                    1,
                    "{callback}{place}: {}",
                    checked.report,
                );
                let finding = &checked.findings[0];
                assert_eq!(finding.primary, primary, "{}", checked.report);
                assert_eq!(finding.code, code, "{}", checked.report);
                assert_eq!(finding.rule, rule, "{}", checked.report);
            }
        }
    }
    let checked = module(&format!(
        "{source}{}",
        concat!(
            "const fn list_value(x: i64) -> list<i64> {\n",
            "    let y = apply(fn(v) => [v], x)\n    return y\n}\n",
            "const fn pair(x: i64) -> tuple<i64, i64> {\n",
            "    let y = apply(fn(v) => (v, 1), x)\n    return y\n}\n",
            "const fn placed(x: i64) -> list<i64> {\n",
            "    let y: list<i64> = apply(fn(v) => [], x)\n    return y\n}\n",
            "const fn placed_pair(x: i64) -> tuple<i64?, i64> {\n",
            "    let y: tuple<i64?, i64> = apply(fn(v) => (null, 1), x)\n",
            "    return y\n}\n",
        )
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// FN-17c, ERR-9: a fault in one tuple entry leaves its siblings to check.
#[test]
fn an_incomplete_callback_tuple_reports_independent_entry_faults() {
    let checked = module(concat!(
        "const fn apply<R>(f: const fn(i64) -> R, x: i64) -> R => f(x)\n",
        "const fn sample(x: i64) -> str {\n",
        "    let y = apply(fn(v) => (missing_name, []), x)\n",
        "    return y\n",
        "}\n",
    ));
    assert_eq!(checked.findings.len(), 2, "{}", checked.report);
    let name = &checked.findings[0];
    let sequence = &checked.findings[1];
    assert_eq!(name.primary, "missing_name", "{}", checked.report);
    assert_eq!(name.code, "name/name.unknown", "{}", checked.report);
    assert_eq!(sequence.primary, "[]", "{}", checked.report);
    let code = &sequence.code;
    assert_eq!(code, "type/sequence.context_type", "{}", checked.report);
}

/// FN-7, FN-17c: a body that gives a value on one path gives one on every
/// path, also where only the body says what its result is. One that gives
/// none on any path has no result.
#[test]
fn an_inferred_anonymous_result_ends_every_path_in_a_value() {
    let source = concat!(
        "const fn visited<R>(f: const fn(i64) -> R, x: i64) -> i64 {\n",
        "    f(x)\n",
        "    return x\n",
        "}\n",
    );
    for (body, expected) in [
        ("if v > 0 { return 1 }", Some("return.missing FN-7")),
        ("for i in 0..<v { return i }", Some("return.missing FN-7")),
        ("if v > 0 { return }\nreturn 1", Some("type.mismatch FN-7")),
        ("if v > 0 { return }", None),
        ("if v > 0 { return 1 } else { return 2 }", None),
        ("if v > 0 { return 1 }\nv", None),
    ] {
        for call in ["visited(fn(v) { BODY }, x)", "(fn(v) { BODY })(x)"] {
            let call = call.replace("BODY", body);
            for holder in [
                format!("const fn c(x: i64) -> i64 {{\n{call}\nreturn x }}\n"),
                format!("fn c(x: i64) -> i64 {{\nwhen {{\n{call}\nreturn x }} }}\n"),
            ] {
                let checked = module(&format!("{source}{holder}"));
                let found: Vec<_> = checked
                    .summary()
                    .iter()
                    .map(|line| line.split_once('/').expect("a code").1.to_string())
                    .collect();
                assert_eq!(
                    found,
                    Vec::from_iter(expected),
                    "{call}: {}",
                    checked.report
                );
            }
        }
    }
}

/// FN-7, TYPE-8: a declared `any` is given on every path, as any other
/// result is: that its typing is left to a later pass does not make the
/// value optional. An `any?` ends as other `T?` results do, and a result
/// that is not known reports nothing more (ERR-9).
#[test]
fn a_result_of_any_is_given_on_every_path() {
    let missing: &[&str] = &["type/return.missing FN-7"];
    for (declaration, expected) in [
        (
            "const fn f(c: bool) -> any { if c { return \"a\" } }",
            missing,
        ),
        ("fn f(c: bool) -> any { if c { return \"a\" } }", missing),
        (
            "const fn f(c: bool) -> any { for i in 0..<3 { return i } }",
            missing,
        ),
        ("const fn f() -> any {}", missing),
        (
            "const fn f(c: bool) { (fn(v: bool) -> any { if v { return 1 } })(c) }",
            missing,
        ),
        // The body alone says the result is an `any`.
        (
            "const fn f(box: any, c: bool) { (fn(v) { if v { return box } })(c) }",
            missing,
        ),
        (
            "const fn f(c: bool) -> any { if c { return \"a\" } else { return 1 } }",
            &[],
        ),
        (
            "const fn f(c: bool) -> any { if c { return \"a\" }\n 1 }",
            &[],
        ),
        ("const fn f(c: bool) -> any? { if c { return \"a\" } }", &[]),
        (
            "const fn f(c: bool) -> any? { for i in 0..<3 { return i } }",
            missing,
        ),
        (
            "const fn f(c: bool) -> Unbound { if c { return \"a\" } }",
            &["name/name.unknown UNIT-10"],
        ),
    ] {
        let checked = module(&format!("{declaration}\n"));
        let found: Vec<_> = checked
            .summary()
            .iter()
            .map(|line| line.split_once(' ').expect("a place").1.to_string())
            .collect();
        assert_eq!(found, expected, "{declaration}: {}", checked.report);
    }
}

/// FN-14 permits a `let` capture in the anonymous body's checked scope
/// and rejects a `var` capture.
#[test]
fn an_anonymous_body_types_the_let_it_captures() {
    let checked = module(concat!(
        "const fn accepted(v: i64) -> i64 {\n",
        "    let fixed = 1\n",
        "    return (fn(x) => x + fixed)(v)\n",
        "}\n",
        "const fn rejected(v: i64) -> i64 {\n",
        "    var moving = 2\n",
        "    return (fn(x: i64) -> i64 => x + moving)(v)\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), ["m.hgl:8:38 name/name.captured FN-14"]);
}

/// FN-17c, EXPR-5: the returns of an anonymous function give one type,
/// whichever is written first. An integer literal is an `f64` beside one,
/// and an `i64` is not, also where a literal is returned before it.
#[test]
fn the_returns_of_an_anonymous_function_agree_in_any_order() {
    let cases = [
        ("1", "v", "2.5", false),
        ("v", "1", "2.5", false),
        ("1", "2.5", "v", false),
        ("2.5", "v", "1", false),
        ("2.5", "1", "v", false),
        ("v", "2.5", "1", false),
        ("if v > 3 { 1 } else { 2 }", "v", "2.5", false),
        ("1", "w", "2.5", false),
        ("1", "2.5", "-3", true),
        ("1", "-3", "2.5", true),
        ("if v > 3 { 1 } else { 2 }", "3", "2.5", true),
        ("1", "null", "2.5", true),
        ("1", "v", "2", true),
    ];
    // One module holds every case, each a function of `LINES` lines.
    const LINES: usize = 8;
    let mut text = String::new();
    let mut expected = Vec::new();
    for function in ["const fn", "fn"] {
        for (first, second, third, agree) in cases {
            let case = text.lines().count() / LINES;
            text.push_str(&format!(
                "{function} f{case}(x: i64) -> i64 {{\n\
                 let z = (fn(v: i64, w: i64?) {{\n\
                 if v > 1 {{ return {first} }}\n\
                 if v > 0 {{ return {second} }}\n\
                 return {third}\n\
                 }})(1, null)\n\
                 return x\n\
                 }}\n"
            ));
            if !agree {
                expected.push((case, "type/type.mismatch"));
            }
        }
    }
    let checked = module(&text);
    let found: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| {
            let line = finding.at.split(':').nth(1).expect("a line");
            let line: usize = line.parse().expect("a number");
            // The module's own line is the first.
            ((line - 2) / LINES, finding.code.as_str())
        })
        .collect();
    assert_eq!(found, expected, "{}", checked.report);
}

/// FN-7, FN-17c: a direct call whose body gives no result is no value, in
/// a graph as in value code, given ordinary values, a connection or none.
/// It stands as a statement.
#[test]
fn a_direct_call_with_no_result_is_no_value_in_a_graph() {
    let mut text = String::new();
    let mut expected = Vec::new();
    for function in ["fn", "const fn"] {
        for (statement, value) in [
            ("let y = (fn() { let z = 1 })()", true),
            ("let y = (fn(v: i64) { let z = v })(1)", true),
            ("let y = (fn(v: i64) { let z = v })(x)", true),
            ("let y = [(fn() { let z = 1 })()]", true),
            ("(fn() { let z = 1 })()", false),
            ("let y = (fn() { return })()", true),
            ("(fn() { return })()", false),
        ] {
            let line = text.lines().count() + 3;
            text.push_str(&format!(
                "{function} g{line}(x: i64) -> i64 {{\n{statement}\nreturn x }}\n"
            ));
            if value {
                let column = statement.find("(fn").expect("a call") + 1;
                expected.push(format!("m.hgl:{line}:{column} type/type.mismatch FN-7"));
            }
        }
    }
    let checked = module(&text);
    assert_eq!(checked.summary(), expected, "{}", checked.report);
}

/// FN-7, FN-17c, TYPE-8: a body that returns an `any` on one path gives a
/// value on every path of value code.
#[test]
fn a_bare_return_beside_an_any_is_rejected() {
    let checked = module(concat!(
        "const fn use_any(flag: bool, x: any) -> any {\n",
        "    let y = (fn(b: bool, a: any) {\n",
        "        if b { return }\n",
        "        return a\n",
        "    })(flag, x)\n",
        "    return y\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:16 type/type.mismatch FN-7"],
        "{}",
        checked.report
    );
}

/// FN-7, TYPE-8: a written `any` is a result like any other, so a bare
/// `return` rejects in value code, in an anonymous function called directly
/// or given to a function, and in a declared one.
#[test]
fn a_bare_return_to_a_written_any_is_rejected() {
    let checked = module(concat!(
        "const fn direct(flag: bool, x: any) -> any {\n",
        "    return (fn(b: bool, a: any) -> any {\n",
        "        if b { return }\n",
        "        return a\n",
        "    })(flag, x)\n",
        "}\n",
        "const fn alone() -> any {\n",
        "    return (fn() -> any { return })()\n",
        "}\n",
        "const fn expected(b: bool, x: any) -> any {\n",
        "    let y: any = (fn() { if b { return }\n",
        "        return x })()\n",
        "    return y\n",
        "}\n",
        "const fn apply(f: const fn(any) -> any, x: any) -> any => f(x)\n",
        "const fn given(x: any) -> any => apply(fn(a) -> any { return }, x)\n",
        "const fn declared(b: bool, x: any) -> any {\n",
        "    if b { return }\n",
        "    return x\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:16 type/type.mismatch FN-7",
            "m.hgl:9:27 type/type.mismatch FN-7",
            "m.hgl:12:33 type/type.mismatch FN-7",
            "m.hgl:17:55 type/type.mismatch FN-7",
            "m.hgl:19:12 type/type.mismatch FN-7",
        ],
        "{}",
        checked.report
    );
}
