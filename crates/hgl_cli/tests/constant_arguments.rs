//! TYPE-24, FN-1 at the hgraph boundary, from an HGL program to its C++.

mod common;

use common::{argument, hgl, scratch, text, write};
use std::fs;
use std::process::Command;

/// Emit a small project whose concatenation crosses a block boundary.
fn emit_case(name: &str, body: &str, provider: Option<&str>) -> String {
    let root = scratch(name);
    write(&root, "hgl.toml", "source = ['src']\n");
    let block = "a".repeat(5000);
    write(
        &root,
        "src/probe.hgl",
        &format!("module probe\nconst BIG: bytes = convert<bytes>(\"{block}\")\n{body}"),
    );
    let run = |args: &[&str]| {
        let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
            .current_dir(&root)
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", text(&output.stderr));
    };
    if let Some(source) = provider {
        run(&["prepare"]);
        write(&root, "native/hgraph/probe.cpp", source);
    }
    run(&["emit", "--out", "out"]);
    fs::read_to_string(root.join("out/modules/mod-probe.cpp")).unwrap()
}

/// TYPE-10, UNIT-7, FN-1, TYPE-24. The iteration local of a list
/// conversion belongs to the default, both in a graph and held by eval.
#[test]
fn a_converted_default_keeps_its_constant_scope() {
    let unit = emit_case(
        "converted",
        r#"
const fn make() -> list<bytes, 1> => [BIG + BIG]
fn node(x: i64, const parts: list<bytes> = make()) -> bool {
    when { return parts[0].is_contiguous }
}
fn graph(x: i64) -> bool => node(x)
test converted {
    assert eval graph([1]) == [true]
    assert eval node([1]) == [true]
}
"#,
        None,
    );
    let wrapper = "::hglrt::constant_value<::hglrt::list<::hglrt::bytes>>";
    // ERR-17.3: both calls take a value held before their own location is set.
    assert!(unit.contains("node_hgl(wiring_, x_hgl, argument_"));
    assert_eq!(unit.matches(&format!(" = {wrapper}")).count(), 2);
    assert_eq!(unit.matches(wrapper).count(), 2);
}

/// ERR-7, MAP-1, FN-1, FN-6, TYPE-24. Only a callback's const inputs
/// take the wrapper, at the expression crossing into the child graph.
#[test]
fn callback_arguments_are_evaluated_by_the_parent() {
    let unit = emit_case(
        "callbacks",
        r#"
fn node(x: i64, const data: bytes) -> bool { when { return data.is_contiguous } }
const fn takes(x: i64, const data: bytes) -> bool => data.is_contiguous
const fn plain(x: i64, data: bytes) -> bool => data.is_contiguous
fn caught(x: i64) -> bool => capture(node, x, BIG + BIG).value
fn lifted(x: i64) -> bool => capture(takes, data: BIG + BIG, x: x).value
fn ordinary(x: i64) -> bool => capture(plain, x, BIG + BIG).value
fn mapped(rows: dict<str, i64>) -> dict<str, bool> => map(node, rows, BIG + BIG)
fn shared(rows: dict<str, i64>) -> dict<str, bool> => map(takes, rows, BIG + BIG)
fn whole(rows: dict<str, i64>) -> dict<str, bool> => map(plain, rows, BIG + BIG)
test callbacks {
    assert eval caught([1]) == [true]
    assert eval lifted([1]) == [true]
    assert eval mapped([{"a": 1}]) == [{"a": true}]
    assert eval shared([{"a": 1}]) == [{"a": true}]
}
"#,
        None,
    );
    for name in ["caught", "lifted", "mapped", "shared", "ordinary", "whole"] {
        let graph = unit
            .split_once(&format!("namespace n_::{name}_hgl"))
            .unwrap()
            .1;
        let body = graph.split_once("}  // namespace n_::").unwrap().0;
        // ERR-17: a call's source directive spans multiple lines.
        let (before_add, _) = body.split_once("add__bytes_bytes").unwrap();
        assert_eq!(
            before_add.contains("constant_value<::hglrt::bytes>"),
            !matches!(name, "ordinary" | "whole"),
            "{name}"
        );
    }
}

/// FN-1, TYPE-24, UNIT-8. A scalar native's omitted argument observes
/// the constant scope, even through an ordinary helper.
#[test]
fn a_native_default_can_read_bytes() {
    let provider = r#"#include "probe.hpp"
namespace hgl_native::probe_hgl::n_ {
::hgraph::Bool echo_hgl(::hgraph::Bool flag) { return flag; }
}
"#;
    let unit = emit_case(
        "native",
        r#"
native const fn echo(flag: bool = (BIG + BIG).is_contiguous) -> bool
const fn asks() -> bool => echo()
fn flag(x: i64, const seen: bool) -> bool { when { return seen } }
fn direct(x: i64) -> bool => flag(x, echo())
fn nested(x: i64) -> bool => flag(x, asks())
fn explicit(x: i64) -> bool => flag(x, echo(true))
test defaults {
    assert eval direct([1]) == [true]
    assert eval nested([1]) == [true]
}
"#,
        Some(provider),
    );
    // ERR-17.3: each value is held before the call sets its own location.
    assert_eq!(
        unit.matches("flag_hgl(wiring_, x_hgl, argument_").count(),
        3
    );
    let held = "const ::hgraph::Bool argument_";
    assert_eq!(
        unit.lines()
            .filter(|line| line.trim_start().starts_with(held))
            .filter(|line| line.contains(" = ::hglrt::constant_value<::hgraph::Bool>("))
            .count(),
        2
    );
    let (before_echo, _) = unit
        .split_once("::hglrt::provided<&::hgl_native::probe_hgl::n_::echo_hgl>(true)")
        .unwrap();
    let (_, argument) = before_echo.rsplit_once(held).unwrap();
    assert!(!argument.contains("constant_value"), "{argument}");
}

/// TYPE-24, conditions 3 and 5. Each side of BIG + BIG exceeds a block.
/// Check the value kept and a member read during evaluation, including
/// defaults. Two potentially failing arguments force EXPR-2 sequencing.
#[test]
fn constant_arguments_are_evaluated_and_kept_in_one_block() {
    let root = scratch("blocks");
    let source = root.join("src");
    write(
        &source,
        "blocks.hgl",
        &r#"module blocks
export const BIG: bytes = convert<bytes>("OCTETS")
fn node(x: i64, const data: bytes = BIG + BIG) -> bool {
    when modified(x) { return data.is_contiguous }
}
const fn takes(x: i64, const data: bytes = BIG + BIG) -> bool => data.is_contiguous
fn graph(x: i64) -> bool => node(x, BIG + BIG) && node(x)
fn lifted(x: i64) -> bool => takes(x, BIG + BIG) && takes(x)
const fn asks() -> bool => (BIG + BIG).is_contiguous
fn nested(const parts: list<bytes>, const seen: bool = asks()) -> bool {
    yield 1us: parts[0].is_contiguous && seen
}
export fn entry(const data: bytes, const seen: bool = (BIG + BIG).is_contiguous) -> bool {
    yield 1us: data.is_contiguous && seen
}

test configured {
    assert eval graph([1]) == [true]
    assert eval lifted([1]) == [true]
    assert eval node([1], BIG + BIG) == [true]
    assert eval takes([1]) == [true]
    assert eval entry(BIG + BIG) == [1us: true]
    assert eval nested([BIG + BIG]) == [1us: true]
}
"#
        .replace("OCTETS", &"a".repeat(5000)),
    );
    write(
        &source,
        "app.hgl",
        r#"application app
use blocks::{BIG, entry}
eval entry(BIG + BIG)
"#,
    );
    write(
        &source,
        "ordinary.hgl",
        r#"module ordinary
use blocks::{BIG}
const fn inspect(x: i64, data: bytes = BIG + BIG) -> bool => data.is_contiguous
fn node(x: i64, const data: bytes) -> bool {
    when modified(x) { return data.is_contiguous }
}
fn forwarded(x: i64, const own: bytes) -> bool => node(x, own + BIG)
fn plain(x: i64) -> bool => inspect(x, BIG + BIG)
const fn one() -> i64 => 1
fn numbers(const xs: list<i64>, const n: i64 = one()) -> i64 {
    yield 1us: xs[0] + n
}
test control {
    assert !(BIG + BIG).is_contiguous
    assert eval forwarded([1], BIG) == [false]
    assert eval plain([1]) == [false]
    assert eval inspect([1]) == [false]
    assert eval numbers([1]) == [1us: 2]
}
"#,
    );
    let out = root.join("out");
    let output = hgl(&["emit", &argument(&source), "--out", &argument(&out)]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    for (module, bytes, bools, lists) in [
        ("mod-blocks", 5, 0, 0),
        ("test-mod-blocks", 3, 2, 1),
        ("mod-app", 1, 1, 0),
        ("mod-ordinary", 0, 0, 0),
        ("test-mod-ordinary", 0, 0, 0),
    ] {
        let unit = fs::read_to_string(out.join(format!("modules/{module}.cpp"))).unwrap();
        assert_eq!(
            unit.matches("constant_value<::hglrt::bytes>").count(),
            bytes,
            "{module}"
        );
        assert_eq!(
            unit.matches("constant_value<::hgraph::Bool>").count(),
            bools,
            "{module}"
        );
        assert_eq!(
            unit.matches("constant_value<::hglrt::list<::hglrt::bytes>>")
                .count(),
            lists,
            "{module}"
        );
        assert_eq!(
            unit.matches("constant_value<").count(),
            bytes + bools + lists,
            "{module}"
        );
    }
}
