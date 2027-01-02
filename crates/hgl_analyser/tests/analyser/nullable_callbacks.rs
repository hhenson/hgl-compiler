//! Nullable result inference and diagnostics for anonymous callbacks in the analyser.

use crate::common::module;

/// FN-17c, CTRL-10, TYPE-14: a nullable callback place and an implicit
/// null in a returned conditional both leave the other returns to decide T.
#[test]
fn nullable_callback_results_keep_their_payload_type() {
    let source = concat!(
        "const fn apply<R>(f: const fn(i64) -> R, x: i64) -> R => f(x)\n",
        "const fn opt<R>(f: const fn(i64) -> R?, x: i64) -> R? => f(x)\n",
    );
    for (call, guard, ty) in [
        (
            "opt(fn(v) { if v > 0 { return v }\nreturn null }, x)",
            "if y == null { return \"a\" }",
            "i64",
        ),
        (
            "opt(fn(v) { if v > 0 { return null }\nreturn v }, x)",
            "",
            "i64?",
        ),
        (
            "apply(fn(v) { if v > 1 { return v }\nreturn if v > 0 { return 3 } }, x)",
            "",
            "i64?",
        ),
    ] {
        let checked = module(&format!(
            "{source}const fn sample(x: i64) -> str {{\n\
             let y = {call}\n{guard}\nreturn y\n}}"
        ));
        assert_eq!(checked.findings.len(), 1, "{call}: {}", checked.report);
        assert_eq!(checked.findings[0].code, "type/type.mismatch");
        assert_eq!(checked.findings[0].primary, "y");
        assert!(
            checked.findings[0].message.contains(&format!("`{ty}`")),
            "{}",
            checked.report
        );
        let checked = module(&format!(
            "{source}const fn sample(x: i64) -> i64? {{\nlet y = {call}\nreturn y\n}}"
        ));
        assert!(checked.findings.is_empty(), "{call}: {}", checked.report);
    }
}

/// FN-17c condition 6, TYPE-14: report a null with no payload type at
/// the literal, and leave the receiving call free of a second diagnostic.
#[test]
fn an_open_nullable_callback_needs_a_payload_type() {
    let source = concat!(
        "const fn opt<R>(f: const fn(i64) -> R?, x: i64) -> R? => f(x)\n",
        "const fn either<R>(f: const fn(i64) -> R, g: const fn(i64) -> R) -> R => f(1)\n",
    );
    for call in [
        "either(fn(v) => null, fn(v) => null)",
        "either(fn(v) => null, fn(v) { if v > 0 { return null }\nreturn null })",
        "either(fn(v) { if v > 0 { return null }\nreturn null }, fn(v) => null)",
        "either(fn(v) => null, fn(v) { return if v > 0 { return null } })",
        "either(fn(v) => null, fn(v) { return if v > 0 { if v > 1 { return null } } else { null } })",
        "either(fn(v) { return if v > 0 { if v > 1 { return null } } else { null } }, fn(v) => null)",
        "opt(fn(v) { return if v > 0 { return null } else { null } }, x)",
        "opt(fn(v) { return if v > 0 { if v > 1 { return null } } else { null } }, x)",
        "opt(fn(v) { return if v > 0 { return null } }, x)",
        "opt(fn(v) => null, x)",
        "opt(fn(v) { return null }, x)",
        "opt(fn(v) { return { null } }, x)",
    ] {
        let checked = module(&format!(
            "{source}const fn sample(x: i64) -> str {{\nlet y = {call}\nreturn y\n}}"
        ));
        assert_eq!(checked.findings.len(), 1, "{call}: {}", checked.report);
        let finding = &checked.findings[0];
        assert_eq!(
            finding.code, "type/null.context_type",
            "{call}: {}",
            checked.report
        );
        assert_eq!(finding.primary, "null");
        let column = "let y = ".len() + call.find("null").unwrap() + 1;
        assert_eq!(
            finding.at,
            format!("m.hgl:5:{column}"),
            "{}",
            checked.report
        );
        assert_eq!(finding.rule, "TYPE-14");
    }
    let checked = module(&format!(
        "{source}const fn sample(x: i64) -> i64? {{\n\
         let y = opt<i64>(fn(v) => null, x)\nreturn y\n}}"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// CTRL-5, CTRL-10, FN-17c (#4425): what follows a `return` is not reached,
/// so it is no value of the branch and says nothing of the result's type.
#[test]
fn a_dead_tail_is_no_value_of_a_returned_branch() {
    let source = "const fn apply<R>(f: const fn(i64) -> R, x: i64) -> R => f(x)\n";
    for (body, ty) in [
        ("return if v > 0 { return 3\n0 }", "i64?"),
        ("return if v > 0 { return 3\n\"dead\" }", "i64?"),
        ("return if v > 0 { return 3\nnull }", "i64?"),
        (
            "return if v > 0 { if v > 1 { return 3 } else { return 4 }\n\"dead\" }",
            "i64?",
        ),
        (
            "return if v > 0 { switch v > 1 { case true: return 3\ncase false: return 4 }\n\"dead\" }",
            "i64?",
        ),
        (
            "return if v > 0 { return 3\n\"dead\" } else { null }",
            "i64?",
        ),
        ("return if v > 0 { return 3\nnull } else { 4 }", "i64"),
        // Every path returns before the outer `return` has a value.
        ("return if v > 0 { return 3 } else { return 4 }", "i64"),
        (
            "if v > 1 { return null }\nreturn if v > 0 { return 3 } else { return 4 }",
            "i64?",
        ),
    ] {
        let sample = |result: &str| {
            module(&format!(
                "{source}const fn sample(x: i64) -> {result} {{\n\
                 let y = apply(fn(v) {{ {body} }}, x)\nreturn y\n}}"
            ))
        };
        let checked = sample(ty);
        assert!(checked.findings.is_empty(), "{body}: {}", checked.report);
        let checked = sample("str");
        assert_eq!(checked.findings.len(), 1, "{body}: {}", checked.report);
        assert_eq!(checked.findings[0].code, "type/type.mismatch");
        assert!(
            checked.findings[0].message.contains(&format!("`{ty}`")),
            "{body}: {}",
            checked.report
        );
    }
}

/// CTRL-6, GEN-7 (#4425): the same after a `switch` that returns for each
/// value, by labels only an instance gives a value. Where such a `switch`
/// ends the branch, the branch gives no value either.
#[test]
fn a_dead_tail_after_a_generic_switch_is_no_value() {
    for tail in ["\n\"dead\"", "\nnull", ""] {
        for key in ["true", "false"] {
            let checked = module(&format!(
                "const fn apply<R>(f: const fn(i64) -> R, x: i64) -> R => f(x)\n\
                 const fn sample<const Key: bool>(x: i64) -> i64? {{\n\
                 let y = apply(fn(v) {{ return if v > 0 {{\n\
                 switch v > 1 {{\ncase Key: return 3\ncase !Key: return 4\n}}{tail}\n\
                 }} }}, x)\nreturn y\n}}\n\
                 const fn called(x: i64) -> i64? => sample<{key}>(x)\n"
            ));
            assert!(
                checked.findings.is_empty(),
                "{tail:?} {key}: {}",
                checked.report
            );
        }
    }
}

/// CTRL-5, CTRL-10, CTRL-16 (#4425): each pass of a graph's loop has a branch
/// of its own. One that returns in one pass is null in the other, whichever
/// is read last, and that null makes the result a `T?`.
#[test]
fn a_branch_that_returns_in_one_pass_is_null_in_another() {
    let sample = |pass: i64, result: &str| {
        module(&format!(
            "fn apply<R>(f: fn(i64) -> R, x: i64) -> R => f(x)\n\
             fn sample(const open: bool, x: i64) -> {result} {{\n\
             let y = apply(fn(v) {{\nfor i in 0..<2 {{\n\
             return if open {{\nif i == {pass} {{ return 3 }}\nnull\n\
             }} else {{ return 4 }}\n}}\nreturn v\n}}, x)\nreturn y\n}}"
        ))
    };
    for pass in [0, 1] {
        let checked = sample(pass, "i64?");
        assert!(checked.findings.is_empty(), "{pass}: {}", checked.report);
        let checked = sample(pass, "str");
        assert_eq!(checked.findings.len(), 1, "{pass}: {}", checked.report);
        assert!(
            checked.findings[0].message.contains("`i64?`"),
            "{pass}: {}",
            checked.report
        );
    }
}

/// CTRL-10, ERR-9 (#4425): a branch of statements alone has no value, and nor
/// has one whose `switch` leaves a value out (CTRL-6). That is one error, and
/// the missing `else` beside it is no second one.
#[test]
fn a_returned_branch_with_no_value_is_reported_once() {
    for branch in ["let y = v", "switch v > 1 { case true: return 3 }"] {
        let checked = module(&format!(
            "const fn apply<R>(f: const fn(i64) -> R, x: i64) -> R => f(x)\n\
             const fn sample(x: i64) -> i64? =>\n\
             apply(fn(v) {{ return if v > 0 {{ {branch} }} }}, x)\n"
        ));
        let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
        assert_eq!(
            codes,
            ["type/type.mismatch"],
            "{branch}: {}",
            checked.report
        );
    }
}
