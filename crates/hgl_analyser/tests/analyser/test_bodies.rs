//! The analyser against the rules on a named test's block: what it is
//! read as, and what an `assert` takes. Each test cites its rule. What a
//! test's block may hold is in `phases.rs`.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{Checked, check, module};
use hgl_analyser::hir::Stmt;

/// What each statement of the test `name`'s block is, in a word.
fn outline(checked: &Checked, name: &str) -> Vec<&'static str> {
    let module = checked.program.module("m").expect("module m exists");
    let index = module
        .tests
        .iter()
        .position(|test| test.name == name)
        .expect("the test exists");
    module.test_bodies[index]
        .as_ref()
        .expect("it has a block")
        .statements
        .iter()
        .map(|statement| match statement {
            Stmt::Declare { .. } => "let",
            Stmt::Assert { .. } => "assert",
            Stmt::AssertRaises { .. } => "raises",
            _ => "other",
        })
        .collect()
}

/// TST-3: "A test is a composition-phase block with assertions." TST-4:
/// "Assert requires a wiring-time bool." TST-11: the block of a
/// `raises` "has ordinary lexical test scope". An `eval` and a
/// comparison with one are in `evals.rs`.
#[test]
fn an_assert_takes_a_wiring_time_bool() {
    let checked = module(concat!(
        "const fn limit() -> i64 => 3\n",
        "fn forward(value: i64) -> i64 {\n",
        "    when { return value }\n",
        "}\n",
        "test asserted {\n",
        "    let bound = limit()\n",
        "    assert true\n",
        "    assert bound == 3\n",
        "    assert limit() > 2 && bound < 10\n",
        // A trace is compared by the harness (TST-4).
        "    assert eval forward(value: [7, _, 9]) == [7, _, 9]\n",
        "    assert eval forward(value: [_, _]) == []\n",
        "    let outcome = eval forward(value: [1])\n",
        "    assert outcome == []\n",
        // The block of a `raises` sees the test's locals.
        "    assert raises(\"value.missing_key\") {\n",
        "        let inner = bound + 1\n",
        "        assert inner == 4\n",
        "    }\n",
        "}\n",
        "test rejected {\n",
        "    let bound = limit()\n",
        // No bool: a number, a string, and a list whose entries say
        // nothing of what it holds.
        "    assert bound\n",
        "    assert \"text\"\n",
        "    assert []\n",
        // A node called outside an `eval`: a test's statements are
        // value code there (TST-3), which calls `const fn`s only.
        "    assert forward(bound) == 3\n",
        // What any block rejects.
        "    assert missing == 3\n",
        "    let wrong: str = bound\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:22:12 type/type.mismatch TST-4",
            "m.hgl:23:12 type/type.mismatch TST-4",
            "m.hgl:24:12 type/type.mismatch TST-4",
            "m.hgl:25:12 function-kind/call.role TST-3",
            "m.hgl:26:12 name/name.unknown UNIT-10",
            "m.hgl:27:22 type/type.mismatch EXPR-5",
        ]
    );
    // `missing` is a name nothing binds (UNIT-10), reported above.
    assert_eq!(checked.prelude_names("m"), ["missing"]);
    assert_eq!(
        outline(&checked, "asserted"),
        [
            "let", "assert", "assert", "assert", "assert", "assert", "let", "assert", "raises"
        ]
    );
}

/// TST-3: "The declarations it begins with (TST-1) and the bodies of
/// functions, including helpers and anonymous functions, are outside those
/// statements. In any other block, `assert` rejects", at the word (TST-22).
/// What it holds is not judged: `wrong`, `node` and `graph` report nothing
/// more. FN-7: an `assert` gives no value, so `last` still has none; and
/// it assigns nothing (CTRL-11).
#[test]
fn an_assert_outside_a_tests_own_statements_is_rejected() {
    let checked = module(concat!(
        "const fn last(x: i64) -> i64 {\n",
        "    assert x > 0\n",
        "}\n",
        "const fn wrong(x: i64) -> i64 {\n",
        "    assert x + \"no\"\n",
        "    x\n",
        "}\n",
        "fn gr(x: i64) -> i64 => x\n",
        "fn node(x: i64) -> i64 {\n",
        "    start { assert true }\n",
        "    when modified(x) {\n",
        "        assert gr(x)\n",
        "        return x\n",
        "    }\n",
        "}\n",
        "fn graph(x: i64) -> i64 {\n",
        "    assert raises(\"no.such\") { x + \"no\" }\n",
        "    return x\n",
        "}\n",
        "const fn unassigned(x: bool) -> i64 {\n",
        "    var y: i64\n",
        "    assert x\n",
        "    return y\n",
        "}\n",
        "const LIMIT: i64 = if true {\n",
        "    assert true\n",
        "    1\n",
        "} else { 2 }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:10 type/return.missing FN-7",
            "m.hgl:3:5 phase/assert.position TST-3",
            "m.hgl:6:5 phase/assert.position TST-3",
            "m.hgl:11:13 phase/assert.position TST-3",
            "m.hgl:13:9 phase/assert.position TST-3",
            "m.hgl:18:5 phase/assert.position TST-3",
            "m.hgl:23:5 phase/assert.position TST-3",
            "m.hgl:24:12 name/binding.unassigned EXPR-3",
            "m.hgl:27:5 phase/assert.position TST-3",
        ],
        "{}",
        checked.report
    );
    assert_eq!(checked.findings[1].primary, "assert");
}

/// TST-3: a test's own statements hold an `assert` "including in nested
/// control flow and in the block of `assert raises`", and its helpers, its
/// other declarations and its anonymous functions hold none.
#[test]
fn an_assert_in_a_test_stands_among_its_own_statements() {
    let checked = module(concat!(
        "const fn ap(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
        "test t {\n",
        "    const D: i64 = if true {\n",
        "        assert true\n",
        "        1\n",
        "    } else { 2 }\n",
        "    const fn helper(x: i64) -> i64 {\n",
        "        assert x > 0\n",
        "        x\n",
        "    }\n",
        "    if D > 0 { assert helper(1) == 1 }\n",
        "    for i in [1, 2] { assert i > 0 }\n",
        "    assert raises(\"value.missing_key\") {\n",
        "        assert D == 1\n",
        "        let y = ap(fn(a) {\n",
        "            assert a > 0\n",
        "            return a\n",
        "        }, 1)\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:9 phase/assert.position TST-3",
            "m.hgl:9:9 phase/assert.position TST-3",
            "m.hgl:17:13 phase/assert.position TST-3",
        ],
        "{}",
        checked.report
    );
}

/// TST-3, SVC-11 item 2: a test's `bind` is one of its own statements, so
/// a block in an option may `assert`, and what it asserts is typed. An
/// anonymous function there, and an application's `bind`, may not.
#[test]
fn an_assert_in_a_bind_is_a_tests_own() {
    let market = concat!(
        "module market\n",
        "export feed ticks() -> i64\n",
        "export adaptor own{level: i64} serves ticks { ticks = level }\n",
        "export subscribe latest<T>(key: str) -> T\n",
        "fn quiet<R>(x: i64) -> R { when valid(x) { } }\n",
        "export adaptor kept<T>{level: i64} serves latest<T> ",
        "{ latest = quiet<dict<str, T>>(level) }\n",
        "export fn read() -> i64 => ticks()\n",
    );
    let bind = |body: &str| format!("bind market::own{{level: {body}}}\n");
    let own = bind("if true { assert true\n3 } else { 4 }");
    let raises =
        bind("if true { assert raises(\"value.missing_key\") { assert true }\n3 } else { 4 }");
    let untyped = bind("if true { assert 1\n3 } else { 4 }");
    let nested = bind("(fn() { assert true\nreturn 3 })()");
    let generic = untyped.replace("own", "kept");
    let applied = untyped.replace("own", "kept<i64>");
    for (statement, in_test) in [
        (&own, None),
        (&raises, None),
        (&untyped, Some("type/type.mismatch TST-4")),
        (&generic, Some("type/type.mismatch TST-4")),
        (&applied, Some("type/type.mismatch TST-4")),
        (&nested, Some("phase/assert.position TST-3")),
    ] {
        let test = format!(
            "module m\nuse market as market\ntest t {{\n{statement}assert eval market::read() == [3]\n}}\n"
        );
        let checked = check(&[("market.hgl", market), ("m.hgl", &test)]);
        let found: Vec<_> = checked
            .summary()
            .iter()
            .map(|line| line.split_once(' ').expect("a code").1.to_string())
            .collect();
        let expected: Vec<_> = in_test.into_iter().collect();
        assert_eq!(found, expected, "{statement}: {}", checked.report);

        let application =
            format!("application a\nuse market as market\n{statement}run market::read()\n");
        let checked = check(&[("market.hgl", market), ("a.hgl", &application)]);
        let placed = checked
            .summary()
            .iter()
            .any(|line| line.ends_with("phase/assert.position TST-3"));
        assert!(placed, "{statement}: {}", checked.report);
    }
}

/// TST-3, GEN-8: an `instantiate` item is no test's statement, and an
/// `assert` in what it requests rejects.
#[test]
fn an_assert_in_an_instantiate_is_rejected() {
    let checked = module(concat!(
        "const fn counted<const N: i64>() -> i64 => N\n",
        "instantiate counted<(if true {\n",
        "    assert true\n",
        "    1\n",
        "} else { 2 })>\n",
    ));
    assert!(
        checked
            .summary()
            .iter()
            .any(|line| line == "m.hgl:4:5 phase/assert.position TST-3"),
        "{}",
        checked.report
    );
}
