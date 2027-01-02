//! Which inputs the hgraph target's nodes ask to be valid before they run:
//! a handler's (TIME-3), and those of the nodes that read a held result as a
//! `T?` and make a T a success (ERR-15). The SDK cases of the last two are
//! `demo.nullable_branches` and `demo.whole_success`, run by `hgl_cli`.

use super::keyed_unit;

/// TIME-3, TIME-10: `valid(out)` names no input, so its handler has the
/// default admission: every input but a `ref` parameter that holds no
/// reference (hgl-compiler#2392). With `valid([])` beside it none is asked.
#[test]
fn a_handler_that_asks_for_out_alone_has_the_default_admission() {
    let unit = |header: &str| {
        let source = format!(
            r#"module m
export fn total(a: i64) -> i64 {{
    inject out
    when {header} {{ return 1 }}
}}
export fn keep(flag: bool, ref low: i64) -> ref i64 {{
    inject out
    when {header} {{ return low }}
}}
"#
        );
        keyed_unit(&source, header)
    };
    let a = |asked: &str| format!("::hgraph::In<\"a\", ::hgraph::TS<::hgraph::Int>{asked}> a_hgl");
    let flag = |asked: &str| {
        format!("::hgraph::In<\"flag\", ::hgraph::TS<::hgraph::Bool>{asked}> flag_hgl")
    };
    let low = "::hgraph::InputValidity::Unchecked> low_hgl";
    let unchecked = ", ::hgraph::InputValidity::Unchecked";
    for (header, asked) in [
        ("valid(out)", ""),
        ("modified() && valid(out)", ""),
        ("valid(out) && valid([])", unchecked),
    ] {
        let unit = unit(header);
        for written in [a(asked), flag(unchecked), low.to_string()] {
            assert!(unit.contains(&written), "{header}: {written} in\n{unit}");
        }
        // `keep` sees `low` withdrawn while `flag` holds it back, so it asks
        // for `flag` in its `eval` (TIME-4, hgl-compiler#2053).
        assert_eq!(
            unit.contains("if (!(::hglrt::fn_valid(flag_hgl))) return;"),
            asked.is_empty(),
            "{header}\n{unit}"
        );
        // The prologue of a `ref` parameter's start cycle asks for `low` on
        // its own account; the handler asks for `out` and not for it.
        for handler in unit.split("// when, ").skip(1) {
            let handler = handler.split("return;").next().unwrap_or_default();
            assert!(handler.contains("::fn_valid(out_)"), "{header}\n{unit}");
            assert!(!handler.contains("::fn_valid(low_hgl)"), "{header}\n{unit}");
        }
    }
}

/// TIME-3, END-5 (hgl-compiler#2852): a node asks what woke it before its
/// handlers where a `modified` selector does not: one that names an input a
/// hook passivates, itself or in an anonymous function, or that stands after
/// a condition that can fail.
#[test]
fn a_modified_handler_that_can_run_unwoken_asks_for_a_wake() {
    for (handler, asks) in [
        ("when modified(xs) && valid([]) { return true }", false),
        (
            "when modified(xs) && valid(n) && 12 // n > 0 { return true }",
            false,
        ),
        (
            "when valid(n) && 12 // n > 0 && modified(xs) { return true }",
            true,
        ),
        (
            "when modified(n, xs) && valid([]) {\n        passivate(n)\n        return true\n    }",
            true,
        ),
        (
            "when modified(n, xs) && valid([]) {\n        return (fn() {\n            passivate(n)\n            return true\n        })()\n    }",
            true,
        ),
        (
            "when modified(xs) && valid([]) {\n        passivate(n)\n        return true\n    }",
            false,
        ),
    ] {
        let source =
            format!("module m\nexport fn f(n: i64, xs: list<i64>) -> bool {{\n    {handler}\n}}\n");
        let unit = keyed_unit(&source, handler);
        assert_eq!(
            unit.contains("if (!((::hglrt::fn_is_active("),
            asks,
            "{handler}\n{unit}"
        );
    }
}

fn composite_unit(ty: &str, check: &str, handler: &str) -> String {
    let source = format!(
        r#"module m
struct Sides {{
    bid: list<i64>
    ask: list<i64>
}}
export fn f(n: i64, x: {ty}) -> bool{check}
{{
    {handler}
}}
"#
    );
    keyed_unit(&source, &source)
}

/// TIME-3, END-5, FN-20 (#2917): a valid sibling admits the node even
/// when a vacant list changes size. No loss record is needed for that test.
#[test]
fn a_valid_composite_can_leave_a_node_unwoken() {
    for (ty, check, handler, needs_wake) in [
        ("Sides", "", "when { return true }", true),
        ("Sides", "", "when modified(x) { return true }", false),
        (
            "Sides",
            "\n    expect n > 0 raises \"numeric.out_of_range\"",
            "when modified(x) { return true }",
            true,
        ),
        ("list<list<i64>, 2>", "", "when { return true }", true),
        ("list<Sides>", "", "when { return true }", true),
        ("list<list<i64>>", "", "when { return true }", true),
        // TYPE-9: a nullable row is told of its parts as the row itself is.
        ("list<tuple<i64, i64>?>", "", "when { return true }", true),
        ("list<i64>", "", "when { return true }", false),
        (
            "Sides",
            "",
            "when 12 // n > 0 && modified(n) { return true }",
            false,
        ),
        ("i64", "", "when { return true }", false),
    ] {
        let unit = composite_unit(ty, check, handler);
        assert_eq!(
            unit.contains("if (!((::hglrt::fn_is_active("),
            needs_wake,
            "{ty} {check} {handler}\n{unit}"
        );
        assert_eq!(
            unit.contains("LossWatch"),
            !check.is_empty(),
            "{ty} {check} {handler}\n{unit}"
        );
    }
}

/// TIME-3, END-5 (#4407): the wake guard precedes the first condition.
/// Only the subscribed inputs count, each while active, by HGL's tick.
#[test]
fn composite_wake_expressions() {
    for ty in ["Sides", "tuple<list<i64>, list<i64>>"] {
        for (handler, guard) in [
            (
                "when 12 // n > 0 && modified(x) { return true }",
                "if (!((::hglrt::fn_is_active(x_hgl) && ::hglrt::ticked(x_hgl)))) return;",
            ),
            (
                "when modified(n, x) {\n        passivate(n)\n        return true\n    }",
                "if (!((::hglrt::fn_is_active(n_hgl) && ::hglrt::ticked(n_hgl)) || (::hglrt::fn_is_active(x_hgl) && ::hglrt::ticked(x_hgl)))) return;",
            ),
        ] {
            let unit = composite_unit(ty, "", handler);
            assert!(!unit.contains("LossWatch"), "{unit}");
            let (before, _) = unit.split_once("// when, ").expect("handler");
            assert!(before.lines().any(|line| line.trim() == guard), "{unit}");
        }
    }
}

/// FN-16, END-5: a node that follows what its `ref` result designates asks
/// whether each input is active where an anonymous function passivates one.
#[test]
fn a_followed_result_sees_activity_changed_in_a_function() {
    let unit = keyed_unit(
        r#"module m
export fn pick(go: bool, a: i64) -> ref i64 {
    when modified(go) {
        let done = (fn() {
            passivate(go)
            return true
        })()
        return a
    }
}
"#,
        "pick",
    );
    assert!(unit.contains("::hglrt::fn_is_active(go_hgl)"), "{unit}");
}

/// Checks the first read node of `unit`: where it `clears`, it runs without a
/// valid input, holds each text of `guard` and invalidates its output, and
/// otherwise it does none of these. `case` names it in a failure.
fn assert_read_clears(unit: &str, guard: &[&str], clears: bool, case: &str) {
    let node = unit
        .split("\"m:read:")
        .nth(1)
        .and_then(|node| node.split("};").next())
        .unwrap_or_else(|| panic!("no read node for {case} in\n{unit}"));
    let shared = [
        "InputValidity::Unchecked> input_",
        "if (::hglrt::fn_valid(out_)) ::hglrt::fn_invalidate(out_);",
    ];
    for written in shared.iter().chain(guard) {
        assert_eq!(
            node.contains(written),
            clears,
            "{case}: {written} in\n{node}"
        );
    }
}

/// ERR-15, END-4: the node that reads a held result as a `T?` runs without
/// a valid input and clears its output (hgl-compiler#2155), where the
/// success is nullable too. One that reads the plain T asks for a valid
/// input, as it did.
#[test]
fn a_held_result_read_as_nullable_is_cleared_with_the_result() {
    let unit = |success: &str, read: &str| {
        let source = format!(
            r#"module m
fn quote(x: i64) -> result<{success}, error> {{
    when {{ return ok(x) }}
}}
export fn saved(x: i64) -> {read} {{
    let r = quote(x)
    return r
}}
"#
        );
        keyed_unit(&source, read)
    };
    let cleared = "if (!::hglrt::fn_valid(input_))\n";
    for (success, read, clears) in [
        ("i64", "i64?", true),
        ("i64?", "i64?", true),
        ("i64", "i64", false),
    ] {
        let unit = unit(success, read);
        assert_read_clears(&unit, &[cleared], clears, &format!("{success} as {read}"));
    }
}

/// ERR-15: the node that makes a T a success runs without a valid input, and
/// clears its output while the T is not whole (hgl-compiler#4072).
#[test]
fn a_success_is_cleared_while_its_value_is_not_whole() {
    for ty in [
        "i64",
        "Quote",
        "tuple<f64, f64>",
        "list<f64, 2>",
        "list<i64>",
        "dict<str, Quote>",
    ] {
        let source = format!(
            r#"module m
struct Quote {{
    bid: f64
    ask: f64
}}
export fn made(x: {ty}) -> result<{ty}, error> => ok(x)
"#
        );
        let unit = keyed_unit(&source, ty);
        // The value is read once: what is asked is what is published.
        let guard = [
            "auto whole_ = ::hglrt::whole_if_held(input_);\n",
            "if (!whole_.has_value())\n",
            "{*::std::move(whole_)}",
        ];
        assert_read_clears(&unit, &guard, true, ty);
    }
}

/// TIME-3, TIME-8. A target-only refusal and a mixed selector keep
/// statement order. Simulate an unsupported injection after analysis,
/// since RUN-6 rejects run_config in an actual node.
#[test]
fn the_first_refusal_in_a_node_wins() {
    use hgl_analyser::{Injectable, LocalKind};
    let source = r#"module m
fn mixed(x: i64) -> i64 {
    inject clock
    when modified([]) && modified(x) { return x }
}
"#;
    for injection_first in [true, false] {
        let (_, mut program, mut diagnostics) = super::analysed(&[("m.hgl", source)]);
        let module = program.module_index("m").unwrap();
        let body = program.modules[module].bodies[0].as_mut().unwrap();
        let local = body
            .locals
            .iter_mut()
            .find(|local| local.name == "clock")
            .unwrap();
        local.kind = LocalKind::Inject(Injectable::RunConfig);
        local.name = "run_config".into();
        if !injection_first {
            body.statements.swap(0, 1);
        }
        let lowered = hgl_lower::lower(
            &program,
            hgl_hgraph::CALLABLE_LIMITS,
            hgl_hgraph::RETURNING_PASSES,
            &mut diagnostics,
        );
        let node = lowered.nodes.declared((module, 0), None).first().unwrap();
        assert_eq!(node.injected[0].kind, Injectable::RunConfig);
        let refusal = node.refusal.unwrap();
        let (at, what, name) = if injection_first {
            (node.injected[0].at, "an injected `run_config`", "INJECTION")
        } else {
            (
                refusal.at,
                "`modified([])` beside another `modified` selector",
                "MODIFIED_NONE_BESIDE",
            )
        };
        let before = diagnostics.len();
        super::transpile_for(
            &lowered,
            &hgl_hgraph::runtime::provides,
            None,
            &mut diagnostics,
        );
        let messages: Vec<_> = diagnostics.as_slice()[before..]
            .iter()
            .filter(|report| report.primary.file == at.file)
            .map(|report| {
                let reason = report.unsupported_reason;
                (report.primary, report.message.clone(), reason)
            })
            .collect();
        assert_eq!(
            messages,
            [(
                at,
                format!("the hgraph target does not write {what} yet"),
                Some(name)
            )]
        );
    }
}

/// TIME-3, TIME-4, FN-16 (#3296). Following inputs defers even the
/// common validity tests to the handler, in header order.
#[test]
fn a_followed_result_preserves_written_validity_order() {
    let unit = keyed_unit(
        include_str!("../../../hgl_lower/src/tests/fixtures/nodes/code/m.hgl"),
        "pick",
    );
    let pick = unit.split_once("// pick(").unwrap().1;
    assert!(
        pick.contains(
            "::hglrt::fn_valid(b_hgl) && ::hglrt::fn_valid(a_hgl) && ::hglrt::fn_modified(side_hgl)"
        ),
        "{pick}"
    );
}

/// TIME-3, EXPR-6: on the first tick an invalid output cannot hide a
/// division by zero to its left. A mixed selector still admits both first.
#[test]
fn output_validity_is_checked_in_condition_order() {
    for (guard, first) in [("valid(out)", false), ("valid(out, n)", true)] {
        let source = format!(
            "module m\nexport fn f(n: i64) -> i64 {{\n    inject out\n    when 12 // n > 0 && {guard} {{ return 1 }}\n    when {{ return 7 }}\n}}\n"
        );
        let unit = keyed_unit(&source, guard);
        let handler = unit.split("// when, ").nth(1).unwrap();
        let valid = handler.find("::fn_valid(out_)").unwrap();
        let division = handler.find("::floordiv__i64_i64").unwrap();
        assert_eq!(valid < division, first, "{handler}");
    }
}
