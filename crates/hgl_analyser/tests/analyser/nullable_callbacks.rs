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
