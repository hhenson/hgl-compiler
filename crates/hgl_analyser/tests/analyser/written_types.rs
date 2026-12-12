//! The order the type reader and the early constant reader report in,
//! once they read the body tree (#1440): enum numbers, then each
//! declaration's signature and the types its body writes, in written
//! order, then the tests, the run and store statements and the
//! `instantiate` items, around the passes that still read the parser's
//! tree. A node the parser recovered is read once, and the reading ends.

use hgl_analyser::{CORE_FILES, ParsedFile, analyse};
use hgl_diagnostics::Diagnostics;
use hgl_lexer::{lex, literal};
use hgl_parser::{Entry, Limits, parse};
use hgl_source::SourceMap;

/// The analyser's diagnostics for `text`, as `line:column code rule`, in
/// the order the passes emit them: the front end's are left out.
fn emitted(text: &str) -> Vec<String> {
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let mut parsed = Vec::new();
    for (name, text) in [("m.hgl", text)].iter().chain(&CORE_FILES) {
        let file = sources.add(*name, *text).expect("a source file");
        let tokens = lex(&sources, file, &mut diagnostics);
        literal::validate_literals(&sources, file, &tokens, &mut diagnostics);
        let tree = parse(
            &sources,
            file,
            &tokens,
            Entry::SourceFile,
            Limits::default(),
            &mut diagnostics,
        );
        parsed.push(ParsedFile::new(file, tree.syntax()).with_source(sources.file(file).clone()));
    }
    let front_end = diagnostics.len();
    analyse(&parsed, &mut diagnostics);
    diagnostics.as_slice()[front_end..]
        .iter()
        .map(|diagnostic| {
            let source = sources.file(diagnostic.primary.file);
            format!(
                "{} {} {}",
                source.line_col(diagnostic.primary.span.start),
                diagnostic.code.as_str(),
                diagnostic.rule.unwrap_or("-")
            )
        })
        .collect()
}

/// Forward and cyclic constants, a failing and an unevaluated operand,
/// enum numbers, sizes, generic defaults, a cold type query, nested
/// annotations in a body and a test, and an instantiation: each fault
/// at its own site, in the order analysis reports it.
#[test]
fn the_type_and_constant_readers_keep_their_order() {
    let text = concat!(
        "module m\n",
        "enum Mode { slow, fast = BASE + 1, bad = \"x\" }\n",
        "const BASE: i64 = LATER\n",
        "const LATER: i64 = 3\n",
        "const CYCLE_A: i64 = CYCLE_B + 1\n",
        "const CYCLE_B: i64 = CYCLE_A + 1\n",
        "const DIV: i64 = 1 // 0\n",
        "const KIND: Type = type(DIV)\n",
        "struct Grid<const W: i64, const H: i64 = W> { cells: list<f64, W> }\n",
        "struct Tagged<const M: Mode> { v: i64 }\n",
        "const fn sized(a: list<i64, -1>, b: rolling_window<f64, 1s, 2>, c: Grid<2, 3, 4>) -> i64 => 1\n",
        "const fn tagged(a: Tagged<.slower>, b: Tagged<Mode(9)>, c: set<i64?>) -> i64 => 1\n",
        "fn body(x: i64) -> i64 {\n",
        "    let a: list<signal> = []\n",
        "    let f = fn(y: dict<i64?, i64>) -> i64 => 1\n",
        "    let g: list<i64, \"n\"> = [1]\n",
        "    return x\n",
        "}\n",
        "const fn pick<const N: i64, T>(x: T) -> T => x\n",
        "test t {\n",
        "    let h: atomic<signal> = 1\n",
        "    assert pick<\"a\", i64>(1) == 1\n",
        "}\n",
        "instantiate pick<1, 2, 3>\n",
    );
    assert_eq!(
        emitted(text),
        [
            // Enum numbers, read first (TYPE-7).
            "2:42 enum.value TYPE-7",
            // Each declaration's signature, then what its body writes.
            "11:29 list.size TYPE-10",
            "11:37 type.not_ordinary FN-1",
            "11:61 rolling_window.size_kind TYPE-11",
            "11:68 generic.argument_count GEN-2",
            "12:27 member.unknown TYPE-7",
            "12:47 generic.argument_constant GEN-8",
            "12:64 nullable.key TYPE-14",
            "14:17 signal.position TYPE-12",
            "15:24 nullable.key TYPE-14",
            "16:22 list.size TYPE-10",
            // The test's block, then the `instantiate` item.
            "21:19 type.not_ordinary TYPE-12",
            "22:17 type.mismatch EXPR-5",
            "24:13 generic.argument_count GEN-8",
            "24:21 generic.argument_kind GEN-14",
            // The constants' own checks, after the types are read.
            "7:18 constant.failure UNIT-13",
            "21:29 type.mismatch EXPR-5",
            "5:7 constant.cycle UNIT-13",
            "6:7 constant.cycle UNIT-13",
        ]
    );
}

/// An index the parser recovered, `a[1 2]`, holds its extra child under
/// a recovered gap: what holds the index is what holds the gap, and the
/// reading ends (a reader that took the gap for the index asked again
/// forever).
#[test]
fn a_recovered_index_is_read_once() {
    let text = concat!(
        "module m\n",
        "const fn extra(a: list<i64>) -> i64 => a[1 2] + (a b)\n",
        "const fn typed(a: list<i64, 2 3>) -> list<i64, (1 2)> => a\n",
    );
    assert_eq!(
        emitted(text),
        [
            "2:47 operator.no_candidate OPS-1",
            "3:58 type.mismatch EXPR-5"
        ]
    );
}

/// EXPR-1, ERR-9: recovery retains the extra word, but the local is
/// still read at its own site inside the grouping.
#[test]
fn recovered_group_keeps_the_inner_location() {
    use hgl_analyser::hir::{ExprKind, walk_statements};
    let text = "module m\nconst fn extra(a: i64) -> i64 => 1 + (a b)\n";
    let checked = super::common::check_broken(&[("m.hgl", text)]);
    let mut locals = Vec::new();
    walk_statements(
        &super::common::body(&checked, "extra").statements,
        &mut |value| {
            if matches!(value.kind, ExprKind::Local(_)) {
                let span = value.at.span;
                locals.push(&text[span.start as usize..span.end as usize]);
            }
        },
    );
    assert_eq!(locals, ["a"]);
}
