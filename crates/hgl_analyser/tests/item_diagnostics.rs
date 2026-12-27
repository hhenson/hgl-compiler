//! SVC-2, TST-1 and UNIT-14 diagnostics at the parser–analyser boundary.

#[path = "analyser/common/mod.rs"]
mod common;

use common::check;

#[test]
fn named_test_exports_point_to_the_export_mark() {
    // TST-1, SVC-2 item 7: the same declarations are legal in private.
    let source = r#"module m
feed wire() -> i64
test t {
    export fn helper() -> i64 => 1
    export const fn twice(x: i64) -> i64 => x * 2
    export struct S { x: i64 }
    export enum E { one, two }
    export const n: i64 = 1
    export operator op(x: i64) -> i64
    export adaptor echo serves wire { wire = 1 }
    assert true
}
"#;
    let checked = check(&[("m.hgl", source)]);
    assert_eq!(
        checked.summary(),
        (4..=10)
            .map(|line| format!("m.hgl:{line}:5 module/test.export TST-1"))
            .collect::<Vec<_>>(),
        "{}",
        checked.report
    );
    let private = check(&[("m.hgl", &source.replace("export ", ""))]);
    assert!(private.findings.is_empty(), "{}", private.report);
}

#[test]
fn configured_calls_are_statements_even_when_named_bind() {
    // UNIT-14, LEX-10: the parentheses distinguish the call from a bind.
    for header in ["module m", "application m"] {
        let run = if header == "application m" {
            "run f()"
        } else {
            ""
        };
        let source = format!(
            "{header}\n\
             const fn bind{{limit: i64 = 1}}(x: i64) -> i64 => x\n\
             fn f() -> i64 => 1\n\
             bind{{limit: 2}}(1)\n\
             bind{{limit: bind{{limit: 1}}(2)}}(1)\n\
             put{{key: \"k\"}}(global_state, value: 1)\n\
             {run}\n"
        );
        let checked = check(&[("m.hgl", &source)]);
        assert_eq!(
            checked.summary(),
            [
                "m.hgl:4:1 phase/application.statement UNIT-14",
                "m.hgl:5:1 phase/application.statement UNIT-14",
                "m.hgl:6:1 phase/application.statement UNIT-14",
            ],
            "{}",
            checked.report
        );
    }
}

#[test]
fn a_store_value_can_use_a_configured_call() {
    // UNIT-14, CAP-6, LEX-10: the outer call is still a store put.
    let checked = check(&[(
        "a.hgl",
        r#"application a
const fn bind{limit: i64 = 1}(x: i64) -> i64 => x + limit
fn f() -> i64 => 1
inject global_state
put(global_state, "limit", bind{limit: 2}(1))
run f()
"#,
    )]);
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(checked.program.module("a").unwrap().store.len(), 2);
}

#[test]
fn an_application_rejects_other_statements_before_its_run() {
    // UNIT-14: each statement has its own report, including adjacent ones.
    let checked = check(&[(
        "a.hgl",
        "application a\nfn f() -> i64 => 1\nlet limit = 3\nif true { }\nrun f()\n",
    )]);
    assert_eq!(
        checked.summary(),
        [
            "a.hgl:3:1 phase/application.statement UNIT-14",
            "a.hgl:4:1 phase/application.statement UNIT-14",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-14: place application statements on line four, after the declarations.
fn application(statements: &str) -> String {
    format!(
        "application a\n\
         const fn bind<T>{{limit: i64 = 1}}(x: T) -> T => x\n\
         fn f() -> i64 => 1\n\
         {statements}\n\
         run f()\n"
    )
}

#[track_caller]
fn rejected_pair(statements: &str) {
    let source = application(statements);
    let checked = check(&[("a.hgl", &source)]);
    assert_eq!(
        checked.summary(),
        [
            "a.hgl:4:1 phase/application.statement UNIT-14",
            "a.hgl:5:1 phase/application.statement UNIT-14",
        ],
        "{}",
        checked.report
    );
}

#[test]
fn generic_calls_are_application_statements() {
    // UNIT-14, EXPR-10: configuration can follow generic arguments.
    rejected_pair("bind<i64>{limit: 2}(1)\nget<i64>(global_state, \"k\")");
}

#[test]
fn assignments_are_rejected_before_resolving_the_place() {
    // UNIT-14, EXPR-3: both simple and indexed assignments are statements.
    rejected_pair("x = 1\nxs[0] += 2");
}

#[test]
fn recovery_keeps_each_following_application_statement() {
    // UNIT-14: a syntax error must not hide later statements.
    let source = application("1 + 2\nlet x = 1\nif true { }");
    let checked = common::check_broken(&[("a.hgl", &source)]);
    let [syntax] = checked.front_end_findings.as_slice() else {
        panic!("{}", checked.report);
    };
    assert_eq!(syntax.at, "a.hgl:4:1");
    assert_eq!(syntax.code, "parse/syntax.expected_token");
    assert_eq!(
        checked.summary(),
        [
            "a.hgl:5:1 phase/application.statement UNIT-14",
            "a.hgl:6:1 phase/application.statement UNIT-14",
        ],
        "{}",
        checked.report
    );
}

#[test]
fn a_puts_empty_configuration_is_reported_once() {
    // UNIT-14, EXPR-10: the parser rejects `{}`, and the call is still a
    // `put`. Generic arguments make it no store statement.
    let puts = |call: &str| {
        let source = application(&format!(
            "inject global_state\n{call}(global_state, \"k\", 1)"
        ));
        common::check_broken(&[("a.hgl", &source)])
    };
    let empty = puts("put{}");
    let [syntax] = empty.front_end_findings.as_slice() else {
        panic!("{}", empty.report);
    };
    assert_eq!(syntax.at, "a.hgl:5:4");
    assert!(empty.findings.is_empty(), "{}", empty.report);
    let generic = puts("put<i64>");
    assert!(generic.front_end_findings.is_empty(), "{}", generic.report);
    assert_eq!(
        generic.summary(),
        ["a.hgl:5:1 phase/application.statement UNIT-14"],
        "{}",
        generic.report
    );
}
