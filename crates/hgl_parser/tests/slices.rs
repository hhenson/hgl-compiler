//! EXPR-35: slices, `x[a:b:c]`, and which reading `a::b` has in brackets.
//!
//! `fixtures/slices/` holds HGL of the specification that is newer than
//! this repository's pin: `examples.slices`, `examples.composition_slices`
//! and the fragment of GEN-19f, as `hgl_spec` has them at `5f14367558c5`,
//! but for the first line of the second, its `eval-run` mark.
//! The corpus test reads them from the chapters once the pin has them.

mod common;

use common::{Outcome, entry_for, run};
use hgl_diagnostics::Diagnostics;
use hgl_lexer::lex;
use hgl_parser::ast::{AstNode, SliceExpr};
use hgl_parser::documentation::parse_examples;
use hgl_parser::{Entry, HasSpan, Limits, SyntaxKind, outline, parse};
use hgl_source::SourceMap;

/// Parses `text`, which the grammar accepts.
fn accepted(entry: Entry, text: &str) -> Outcome {
    let outcome = run(entry, text);
    assert_eq!(outcome.findings, [], "`{text}`\n{}", outcome.report);
    assert!(!outcome.has_error_node(), "`{text}`");
    outcome
}

/// Every slice of `outcome` in source order, the outer of two first, each
/// as its base, begin, end and step. `-` stands for a part left out.
fn slices(outcome: &Outcome) -> Vec<[String; 4]> {
    outcome
        .tree
        .descendants()
        .filter_map(SliceExpr::cast)
        .map(|slice| {
            [slice.base(), slice.begin(), slice.end(), slice.step()]
                .map(|part| part.map_or("-".to_string(), |node| node.text().to_string()))
        })
        .collect()
}

/// The parts of the one slice in the statement `text`.
fn parts(text: &str) -> [String; 4] {
    let found = slices(&accepted(Entry::Statements, text));
    let [slice] = found.as_slice() else {
        panic!("`{text}` has {} slices", found.len());
    };
    slice.clone()
}

/// A file in which `pc` is an import alias, with `body` as the value of a
/// function that has the parameters `xs` and `a`.
fn with_alias(body: &str) -> String {
    format!(
        "module m\n\nuse pricing.curves as pc\n\n\
         const fn f(xs: list<i64>, a: i64) -> i64 => {body}\n"
    )
}

/// The outline of the function body in [`with_alias`].
fn body(text: &str) -> String {
    let outcome = accepted(Entry::SourceFile, &with_alias(text));
    let arrow = outcome
        .tree
        .descendants()
        .find(|node| node.kind() == SyntaxKind::ArrowBody)
        .expect("a body");
    outline(&arrow.children().next().expect("an expression"))
}

/// Each diagnostic of the rejected statement `text`, as
/// `code rule line:column: message`, and the notes of all of them.
fn rejected(text: &str) -> (Vec<String>, String) {
    let outcome = run(Entry::Statements, text);
    let found = outcome
        .findings
        .iter()
        .map(|finding| {
            let rule = finding.rule.unwrap_or("-");
            format!(
                "{} {rule} {}: {}",
                finding.code, finding.at, finding.message
            )
        })
        .collect();
    (found, outcome.report)
}

#[test]
fn every_part_of_a_slice_may_be_left_out() {
    // EXPR-35, condition 1.
    for (text, expected) in [
        ("xs[:]", ["xs", "-", "-", "-"]),
        ("xs[a:]", ["xs", "a", "-", "-"]),
        ("xs[:b]", ["xs", "-", "b", "-"]),
        ("xs[a:b]", ["xs", "a", "b", "-"]),
        ("xs[::]", ["xs", "-", "-", "-"]),
        ("xs[a::]", ["xs", "a", "-", "-"]),
        ("xs[::c]", ["xs", "-", "-", "c"]),
        ("xs[a::c]", ["xs", "a", "-", "c"]),
        ("xs[:b:]", ["xs", "-", "b", "-"]),
        ("xs[a:b:]", ["xs", "a", "b", "-"]),
        ("xs[:b:c]", ["xs", "-", "b", "c"]),
        ("xs[a:b:c]", ["xs", "a", "b", "c"]),
        // `: :` is `::` with the reading as a name left out.
        ("xs[: :]", ["xs", "-", "-", "-"]),
        ("xs[a: :b]", ["xs", "a", "-", "b"]),
        ("xs[-3:-1:-2]", ["xs", "-3", "-1", "-2"]),
        ("xs[10::-2]", ["xs", "10", "-", "-2"]),
        ("xs[a::-1]", ["xs", "a", "-", "-1"]),
        ("xs[n + 1:len(xs) - 1]", ["xs", "n + 1", "len(xs) - 1", "-"]),
        ("f(x)[1:]", ["f(x)", "1", "-", "-"]),
        ("p.row[p.a::b]", ["p.row", "p.a", "-", "b"]),
        ("xs[a<b:c>(d)]", ["xs", "a<b", "c>(d)", "-"]),
        ("xs[\n    1 :\n    3\n]", ["xs", "1", "3", "-"]),
    ] {
        assert_eq!(parts(text), expected, "`{text}`");
    }
}

#[test]
fn the_slices_of_the_owners_program_are_read() {
    for (text, expected) in [
        ("let head = data[:4]", ["data", "-", "4", "-"]),
        ("let back = xs[::-1]", ["xs", "-", "-", "-1"]),
        ("let word = line[2:5]", ["line", "2", "5", "-"]),
    ] {
        assert_eq!(parts(text), expected, "`{text}`");
    }
}

#[test]
fn a_slice_is_a_node_of_its_own() {
    let tree = |text: &str| accepted(Entry::Statements, text).outline();
    assert_eq!(
        tree("xs[1::2]"),
        "Fragment[ExprStmt[SliceExpr[NameExpr[\"xs\"] \"[\" Literal[\"1\"] \"::\" \
         Literal[\"2\"] \"]\"]]]"
    );
    // EXPR-7: without a colon it is an index still.
    assert_eq!(
        tree("xs[1]"),
        "Fragment[ExprStmt[IndexExpr[NameExpr[\"xs\"] \"[\" Literal[\"1\"] \"]\"]]]"
    );
    assert_eq!(
        tree("xs[1:3][0]"),
        "Fragment[ExprStmt[IndexExpr[SliceExpr[NameExpr[\"xs\"] \"[\" Literal[\"1\"] \":\" \
         Literal[\"3\"] \"]\"] \"[\" Literal[\"0\"] \"]\"]]]"
    );
    let both = slices(&accepted(Entry::Statements, "xs[ys[1:]:][::2]"));
    assert_eq!(
        both,
        [
            ["xs[ys[1:]:]", "-", "-", "2"],
            ["xs", "ys[1:]", "-", "-"],
            ["ys", "1", "-", "-"],
        ]
    );
}

#[test]
fn what_stands_before_a_double_colon_in_brackets_decides() {
    // EXPR-35, condition 9. An import alias qualifies the name after it.
    let named = "IndexExpr[NameExpr[\"xs\"] \"[\" \
                 NameExpr[QualifiedName[\"pc\" \"::\" \"b\"]] \"]\"]";
    assert_eq!(body("xs[pc::b]"), named);
    // One that a parameter hides is read as the alias still.
    let hidden = "module m\n\nuse pricing.curves as pc\n\n\
                  const fn f(xs: list<i64>, pc: i64) -> i64 => xs[pc::b]\n";
    assert!(slices(&accepted(Entry::SourceFile, hidden)).is_empty());
    // Any other name begins a slice. Whether it is a parameter, a local, a
    // constant, an enum, a function or nothing is the analyser's to say.
    for name in ["a", "local", "LIMIT", "Side", "helper", "nothing"] {
        assert_eq!(
            body(&format!("xs[{name}::b]")),
            format!(
                "SliceExpr[NameExpr[\"xs\"] \"[\" NameExpr[\"{name}\"] \"::\" \
                 NameExpr[\"b\"] \"]\"]"
            )
        );
    }
    let ends = |text: &str| {
        let found = slices(&accepted(Entry::SourceFile, &with_alias(text)));
        assert_eq!(found.len(), 1, "`{text}`");
        found[0].clone()
    };
    for (text, expected) in [
        // Both readings in one pair of brackets.
        ("xs[pc::b:3]", ["xs", "pc::b", "3", "-"]),
        ("xs[pc::b::2]", ["xs", "pc::b", "-", "2"]),
        ("xs[1:pc::b]", ["xs", "1", "pc::b", "-"]),
        ("xs[a::pc::b]", ["xs", "a", "-", "pc::b"]),
        ("xs[2::pc::b]", ["xs", "2", "-", "pc::b"]),
        // The name need not be all of the begin or the step.
        ("xs[1 + a::b * 2]", ["xs", "1 + a", "-", "b * 2"]),
        ("xs[a::f(1)]", ["xs", "a", "-", "f(1)"]),
        // No name on each side, or a member's name before it.
        ("xs[pc::-1]", ["xs", "pc", "-", "-1"]),
        // How a slice is written whatever the name is.
        ("xs[pc: :b]", ["xs", "pc", "-", "b"]),
        ("xs[(pc)::b]", ["xs", "(pc)", "-", "b"]),
        ("xs[a.pc::b]", ["xs", "a.pc", "-", "b"]),
    ] {
        assert_eq!(ends(text), expected, "`{text}`");
    }
}

#[test]
fn a_double_colon_in_the_step_qualifies_a_name() {
    // EXPR-35, UNIT-2: no `::` of the slice's can follow its step, so there
    // `a::b` is a name whatever `a` is, and the analyser judges the alias.
    for (text, expected) in [
        ("xs[::nothing::step]", ["xs", "-", "-", "nothing::step"]),
        ("xs[a::nothing::step]", ["xs", "a", "-", "nothing::step"]),
        ("xs[0:1:nothing::step]", ["xs", "0", "1", "nothing::step"]),
        ("xs[0::1 + a::b * 2]", ["xs", "0", "-", "1 + a::b * 2"]),
        (
            "xs[::Box<nothing::T>(1)]",
            ["xs", "-", "-", "Box<nothing::T>(1)"],
        ),
    ] {
        assert_eq!(parts(text), expected, "`{text}`");
        let outcome = accepted(Entry::Statements, text);
        assert!(outcome.outline().contains("QualifiedName"), "`{text}`");
    }
    // Brackets within the step begin again.
    assert_eq!(
        slices(&accepted(Entry::Statements, "xs[::ys[a::b]]")),
        [["xs", "-", "-", "ys[a::b]"], ["ys", "a", "-", "b"]]
    );
    // GEN-14: the step of a slice that a comparison exposes is read alike.
    let result = accepted(Entry::Statements, "xs[a<b::c<nothing::T>(1)>(d)]");
    let run = result
        .tree
        .descendants()
        .find(|node| node.kind() == SyntaxKind::UndecidedConstructor)
        .expect("an undecided run");
    let fork = result.comparisons.fork(&run).expect("a fork");
    assert_eq!(
        format!("Fragment[ExprStmt[{}]]", outline(&fork.comparison)),
        accepted(Entry::Statements, "xs[a < b::c<nothing::T>(1) > (d)]").outline(),
    );
}

#[test]
fn a_delimiter_in_the_brackets_ends_the_reading_as_a_slice() {
    // EXPR-35, condition 9: "outside any parentheses, brackets or braces
    // within them". There `a::b` is a name whatever `a` is (UNIT-2).
    for text in ["xs[(a::b)]", "xs[f(a::b)]", "xs[[a::b]]", "xs[{ a::b }]"] {
        let outcome = accepted(Entry::Statements, text);
        assert!(slices(&outcome).is_empty(), "`{text}`");
        assert!(outcome.outline().contains("QualifiedName"), "`{text}`");
    }
    // And outside brackets altogether.
    let outcome = accepted(Entry::Statements, "let x = a::b");
    assert!(outcome.outline().contains("QualifiedName"));
    // Brackets within brackets begin again.
    assert_eq!(parts("xs[(ys[a::b])]"), ["ys", "a", "-", "b"]);
}

/// The one slice inside a node, formatted as `[base, begin, end, step]`.
fn slice_parts(node: &hgl_parser::SyntaxNode) -> [String; 4] {
    let slice = SliceExpr::cast(node.clone())
        .or_else(|| node.descendants().find_map(SliceExpr::cast))
        .expect("a slice");
    [slice.base(), slice.begin(), slice.end(), slice.step()]
        .map(|part| part.map_or("-".to_string(), |node| node.text().to_string()))
}

#[test]
fn a_run_of_angles_is_a_slice_where_its_double_colon_is() {
    // LEX-27, EXPR-35 condition 9: a spaced `<` compares directly, so the
    // `::` splits the subscript into a slice without an undecided run.
    assert_eq!(parts("xs[a < b::c > (d)]"), ["xs", "a < b", "-", "c > (d)"]);

    // GEN-14, EXPR-35 condition 9: an attached `head<b::c>(d)` keeps
    // `UndecidedConstructor` so GEN-14 can inspect `head` (`Box<nothing::T>(1)`),
    // while retaining the slice reading in the comparison fork. Compare the
    // full fork outline against the spaced parse to verify grouping and
    // suffix attachment (as in `tests/rules.rs`).
    for (text, spaced, expected) in [
        (
            "xs[Box<nothing::T>(1)]",
            "xs[Box < nothing::T > (1)]",
            ["xs", "Box<nothing", "-", "T>(1)"],
        ),
        (
            "xs[a<b::c>(d)]",
            "xs[a < b::c > (d)]",
            ["xs", "a<b", "-", "c>(d)"],
        ),
        (
            "xs[a<b::c>(d) + 1]",
            "xs[a < b::c > (d) + 1]",
            ["xs", "a<b", "-", "c>(d) + 1"],
        ),
        (
            "xs[1 + a<b::c>(d)]",
            "xs[1 + a < b::c > (d)]",
            ["xs", "1 + a<b", "-", "c>(d)"],
        ),
        (
            "xs[fn() => a<b::c>(d)]",
            "xs[fn() => a < b::c > (d)]",
            ["xs", "fn() => a<b", "-", "c>(d)"],
        ),
        (
            "xs[a<b::c>(d)[0]]",
            "xs[a < b::c > (d)[0]]",
            ["xs", "a<b", "-", "c>(d)[0]"],
        ),
    ] {
        let result = accepted(Entry::Statements, text);
        let root = result.tree;
        assert!(
            root.descendants()
                .all(|node| node.kind() != SyntaxKind::SliceExpr),
            "`{text}`"
        );
        let run = root
            .descendants()
            .find(|node| node.kind() == SyntaxKind::UndecidedConstructor)
            .unwrap_or_else(|| panic!("`{text}` missing UndecidedConstructor"));
        assert!(outline(&run).contains("QualifiedName"), "`{text}`");
        let fork = result
            .comparisons
            .fork(&run)
            .unwrap_or_else(|| panic!("`{text}` missing comparison fork"));
        assert_eq!(fork.constructor.kind(), SyntaxKind::IndexExpr, "`{text}`");
        assert_eq!(fork.comparison.kind(), SyntaxKind::SliceExpr, "`{text}`");
        assert_eq!(fork.constructor.text().to_string(), text, "`{text}`");
        assert_eq!(fork.comparison.text().to_string(), text, "`{text}`");
        assert_eq!(fork.comparison.span(), fork.constructor.span(), "`{text}`");
        assert_eq!(slice_parts(&fork.comparison), expected, "`{text}`");
        assert_eq!(
            format!("Fragment[ExprStmt[{}]]", outline(&fork.comparison)),
            accepted(Entry::Statements, spaced).outline(),
            "`{text}` vs `{spaced}`"
        );
    }

    // Nested undecided runs inside brackets: outer `p<...>(e)` forks to a
    // comparison still holding inner `a<b::c>(d)`, whose fork becomes the slice.
    let nested = accepted(Entry::Statements, "xs[p<a<b::c>(d)>(e)]");
    let outer = nested
        .tree
        .descendants()
        .find(|node| node.kind() == SyntaxKind::UndecidedConstructor)
        .expect("outer UndecidedConstructor");
    let outer_fork = nested.comparisons.fork(&outer).expect("outer fork");
    assert_eq!(outer_fork.constructor.kind(), SyntaxKind::IndexExpr);
    assert_eq!(outer_fork.comparison.kind(), SyntaxKind::IndexExpr);
    let inner = outer_fork
        .comparison
        .descendants()
        .find(|node| node.kind() == SyntaxKind::UndecidedConstructor)
        .expect("inner UndecidedConstructor");
    let inner_fork = nested.comparisons.fork(&inner).expect("inner fork");
    assert_eq!(inner_fork.comparison.kind(), SyntaxKind::SliceExpr);
    assert_eq!(
        slice_parts(&inner_fork.comparison),
        ["xs", "p<a<b", "-", "c>(d)>(e)"]
    );
    assert_eq!(
        format!("Fragment[ExprStmt[{}]]", outline(&inner_fork.comparison)),
        accepted(Entry::Statements, "xs[p < a < b::c > (d) > (e)]").outline(),
    );

    // GEN-14, EXPR-35 condition 9: once one run forks to a `SliceExpr`, a
    // second run in the slice's step or begin can still fork to its legal
    // comparison while any nested second `::` split is restricted to
    // `TypedConstructor`.
    for (text, spaced_after_first, spaced_after_second) in [
        (
            "xs[a<b::c>(d) + p<q<r::s>(t)>(u)]",
            "xs[a < b::c > (d) + p<q<r::s>(t)>(u)]",
            "xs[a < b::c > (d) + p < q<r::s>(t) > (u)]",
        ),
        (
            "xs[p<q<r::s>(t)>(u) + a<b::c>(d)]",
            "xs[p<q<r::s>(t)>(u) + a < b::c > (d)]",
            "xs[p < q<r::s>(t) > (u) + a < b::c > (d)]",
        ),
    ] {
        let result = accepted(Entry::Statements, text);
        let a_run = result
            .tree
            .descendants()
            .find(|node| {
                node.kind() == SyntaxKind::UndecidedConstructor
                    && node.text().to_string().starts_with("a<")
            })
            .expect("a run");
        let slice_fork = result.comparisons.fork(&a_run).expect("a fork to slice");
        assert_eq!(slice_fork.comparison.kind(), SyntaxKind::SliceExpr);
        assert_eq!(
            format!("Fragment[ExprStmt[{}]]", outline(&slice_fork.comparison)),
            accepted(Entry::Statements, spaced_after_first).outline(),
            "`{text}` after first fork"
        );
        let p_run = slice_fork
            .comparison
            .descendants()
            .find(|node| {
                node.kind() == SyntaxKind::UndecidedConstructor
                    && node.text().to_string().starts_with("p<")
            })
            .expect("p run in slice");
        let p_fork = result
            .comparisons
            .fork(&p_run)
            .expect("p fork in generated slice");
        assert_eq!(p_fork.comparison.span(), p_fork.constructor.span());
        assert!(
            p_fork
                .comparison
                .descendants()
                .any(|node| node.kind() == SyntaxKind::TypedConstructor
                    && node.text() == "q<r::s>(t)"),
            "`{text}` should restrict q to TypedConstructor: {}",
            outline(&p_fork.comparison)
        );
        assert!(
            p_fork
                .comparison
                .descendants()
                .all(|node| node.kind() != SyntaxKind::UndecidedConstructor),
            "`{text}` should leave no undecided split in p's comparison"
        );
        let full_slice = p_fork
            .comparison
            .ancestors()
            .find(|node| node.kind() == SyntaxKind::SliceExpr)
            .expect("enclosing slice");
        // Written directly in a step, `q<r::s>(t)` splits nothing and stays
        // undecided. The fork took it from a begin, where it is restricted.
        assert_eq!(
            format!("Fragment[ExprStmt[{}]]", outline(&full_slice)),
            accepted(Entry::Statements, spaced_after_second)
                .outline()
                .replace("UndecidedConstructor", "TypedConstructor"),
            "`{text}` after second fork"
        );
    }

    // A direct second splitting run at the same bracket level is restricted
    // to `TypedConstructor` on the generated slice arm, while a splitting run
    // inside nested brackets (`ys[...]`) stays undecided.
    let two_splits = accepted(
        Entry::Statements,
        "xs[a<b::c>(d) + e<f::g>(h) + ys[i<j::k>(l)]]",
    );
    let a_run = two_splits
        .tree
        .descendants()
        .find(|node| {
            node.kind() == SyntaxKind::UndecidedConstructor
                && node.text().to_string().starts_with("a<")
        })
        .expect("a run");
    let slice_fork = two_splits.comparisons.fork(&a_run).expect("slice fork");
    assert!(
        slice_fork
            .comparison
            .descendants()
            .any(|node| node.kind() == SyntaxKind::TypedConstructor && node.text() == "e<f::g>(h)"),
        "{}",
        outline(&slice_fork.comparison)
    );
    let inner_i = slice_fork
        .comparison
        .descendants()
        .find(|node| node.kind() == SyntaxKind::UndecidedConstructor && node.text() == "i<j::k>(l)")
        .expect("nested bracket run stays undecided");
    let inner_slice = two_splits
        .comparisons
        .fork(&inner_i)
        .expect("nested bracket run still forks to its own slice");
    assert_eq!(inner_slice.comparison.kind(), SyntaxKind::SliceExpr);
    assert_eq!(
        slice_parts(&inner_slice.comparison),
        ["ys", "i<j", "-", "k>(l)"]
    );

    // Declared-alias qualified head with unknown-alias type argument keeps
    // `UndecidedConstructor` and forks to the slice.
    let qualified = accepted(Entry::SourceFile, &with_alias("xs[pc::Box<nothing::T>(1)]"));
    let run = qualified
        .tree
        .descendants()
        .find(|node| node.kind() == SyntaxKind::UndecidedConstructor)
        .expect("qualified UndecidedConstructor");
    let fork = qualified.comparisons.fork(&run).expect("qualified fork");
    assert_eq!(fork.constructor.kind(), SyntaxKind::IndexExpr);
    assert_eq!(fork.comparison.kind(), SyntaxKind::SliceExpr);
    assert_eq!(
        slice_parts(&fork.comparison),
        ["xs", "pc::Box<nothing", "-", "T>(1)"]
    );
    assert_eq!(
        outline(&fork.comparison),
        body("xs[pc::Box < nothing::T > (1)]"),
    );

    // When another slice colon already stands at the same bracket level,
    // no comparison trial may expose a `::` split; non-splitting runs stay
    // undecided.
    for (text, expected) in [
        (
            "xs[Box<nothing::T>(1):3]",
            ["xs", "Box<nothing::T>(1)", "3", "-"],
        ),
        (
            "xs[0:Box<nothing::T>(1)]",
            ["xs", "0", "Box<nothing::T>(1)", "-"],
        ),
    ] {
        let result = accepted(Entry::Statements, text);
        let root = result.tree;
        assert_eq!(slice_parts(&root), expected, "`{text}`");
        assert!(
            root.descendants()
                .all(|node| node.kind() != SyntaxKind::UndecidedConstructor),
            "`{text}`"
        );
        assert!(
            root.descendants()
                .any(|node| node.kind() == SyntaxKind::TypedConstructor),
            "`{text}`"
        );
    }
    let slice_with_non_splitting = accepted(Entry::Statements, "xs[0:a<b>(c)]");
    let run = slice_with_non_splitting
        .tree
        .descendants()
        .find(|node| node.kind() == SyntaxKind::UndecidedConstructor)
        .expect("non-splitting UndecidedConstructor in slice");
    let fork = slice_with_non_splitting
        .comparisons
        .fork(&run)
        .expect("non-splitting fork in slice");
    assert_eq!(fork.constructor.kind(), SyntaxKind::UndecidedConstructor);
    assert_eq!(fork.comparison.kind(), SyntaxKind::BinaryExpr);
    let slice_with_nested_split = accepted(Entry::Statements, "xs[0:p<q<r::s>(t)>(u)]");
    let run = slice_with_nested_split
        .tree
        .descendants()
        .find(|node| node.kind() == SyntaxKind::UndecidedConstructor)
        .expect("p run in explicit slice");
    let fork = slice_with_nested_split
        .comparisons
        .fork(&run)
        .expect("p fork in explicit slice");
    assert_eq!(
        format!(
            "Fragment[ExprStmt[{}]]",
            outline(
                &fork
                    .comparison
                    .ancestors()
                    .find(|n| n.kind() == SyntaxKind::SliceExpr)
                    .unwrap()
            )
        ),
        accepted(Entry::Statements, "xs[0:p < q<r::s>(t) > (u)]").outline(),
    );

    // An alias qualifies the name there too, and both readings stand.
    let tree = body("xs[a<pc::c>(d)]");
    assert!(
        tree.starts_with("IndexExpr[NameExpr[\"xs\"] \"[\" UndecidedConstructor["),
        "{tree}"
    );
    let tree = body("xs[a < pc::c > (d)]");
    assert!(
        tree.starts_with("IndexExpr[NameExpr[\"xs\"] \"[\" BinaryExpr["),
        "{tree}"
    );
    // Where the tokens are no slice, they are the constructor or the
    // reference they are elsewhere, and the analyser judges the name.
    for text in [
        "xs[Box<list<nothing::T>>(1)]",
        "xs[Box<nothing::T?>(1)]",
        "xs[make<nothing::T>{by: 1}(2)]",
        "xs[scale<nothing::T>]",
    ] {
        let outcome = accepted(Entry::Statements, text);
        assert!(slices(&outcome).is_empty(), "`{text}`");
        assert!(outcome.outline().contains("QualifiedName"), "`{text}`");
    }
}

#[test]
fn a_double_colon_before_the_operand_can_end_is_no_slices() {
    // A condition ends at its `{`, the target of a run at its `(`, and the
    // result of a function at its body. No `:` of the slice can stand
    // before those. A type is no value, so `::` in one qualifies (UNIT-2).
    for text in [
        "xs[if nothing::flag { 0 } else { 1 }]",
        "xs[if a { 0 } else if nothing::flag { 1 } else { 2 }]",
        "xs[eval nothing::f()]",
        "xs[run nothing::f()]",
        "xs[eval nothing::f<i64>()]",
        "xs[fn() -> nothing::T => 1]",
        "xs[fn() -> nothing::T { return 1 }]",
        "xs[x is nothing::T]",
        "xs[x is nothing::T?]",
        "xs[x is nothing::T<i64>]",
    ] {
        let outcome = accepted(Entry::Statements, text);
        assert!(slices(&outcome).is_empty(), "`{text}`");
        assert!(outcome.outline().contains("QualifiedName"), "`{text}`");
    }
    // After them the brackets go on as before.
    for (text, expected) in [
        (
            "xs[if a::f { 0 } else { 1 }:3]",
            ["xs", "if a::f { 0 } else { 1 }", "3", "-"],
        ),
        (
            "xs[if a { 0 } else { 1 }::b]",
            ["xs", "if a { 0 } else { 1 }", "-", "b"],
        ),
        ("xs[eval a::f()::b]", ["xs", "eval a::f()", "-", "b"]),
        ("xs[eval f() + a::b]", ["xs", "eval f() + a", "-", "b"]),
        ("xs[run f():a]", ["xs", "run f()", "a", "-"]),
        ("xs[fn() -> T => a::b]", ["xs", "fn() -> T => a", "-", "b"]),
        (
            "xs[fn() -> a::T => 1::b]",
            ["xs", "fn() -> a::T => 1", "-", "b"],
        ),
        ("xs[x is T::2]", ["xs", "x is T", "-", "2"]),
        ("xs[x is a::T::b]", ["xs", "x is a::T", "-", "b"]),
        ("xs[x is T:b]", ["xs", "x is T", "b", "-"]),
    ] {
        assert_eq!(parts(text), expected, "`{text}`");
    }
}

#[test]
fn only_an_import_that_is_read_declares_an_alias() {
    // LEX-5: `as` takes no name across a blank line.
    let outcome = run(
        Entry::SourceFile,
        "module m\n\nuse pricing.curves as\n\n\
         helper(1)\n\nconst fn f(xs: list<i64>, helper: i64) -> i64 => xs[helper::b]\n",
    );
    assert!(!outcome.findings.is_empty());
    assert_eq!(slices(&outcome), [["xs", "helper", "-", "b"]]);
}

#[test]
fn a_documentation_example_sees_the_aliases_of_its_file() {
    // SDOC-9: an example is parsed apart from the file it stands in.
    let text = "module m\n\nuse pricing.curves as pc\n\n\
                /**\nA note.\n\nExamples:\n    ```hgl\n    let x = xs[pc::b]\n    \
                let y = xs[a::b]\n    ```\n*/\nexport const marker: i64 = 1\n";
    let mut sources = SourceMap::new();
    let file = sources.add("docs.hgl", text).unwrap();
    let mut diagnostics = Diagnostics::new();
    let limits = Limits::default();
    let tokens = lex(&sources, file, &mut diagnostics);
    let entry = Entry::SourceFile;
    let root = parse(&sources, file, &tokens, entry, limits, &mut diagnostics).syntax();
    let examples = parse_examples(&sources, file, &root, limits, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let tree = outline(&examples[0].test);
    assert!(
        tree.contains("QualifiedName[\"pc\" \"::\" \"b\"]"),
        "{tree}"
    );
    assert!(
        tree.contains("NameExpr[\"a\"] \"::\" NameExpr[\"b\"]"),
        "{tree}"
    );
}

#[test]
fn a_slice_is_never_assigned() {
    // EXPR-35, condition 7: the report stands at the first colon.
    for (text, column, colon) in [
        ("xs[1:3] = ys", 5, ":"),
        ("xs[:] = ys", 4, ":"),
        ("xs[1:3] += ys", 5, ":"),
        ("xs[a::b] = ys", 5, "::"),
        ("xs[a::b] *= ys", 5, "::"),
        ("xs[a<b::c>(d)] = ys", 7, "::"),
        ("xs[a<b::c>(d)] += ys", 7, "::"),
        ("xs[a<b::c>(d) + 1] = ys", 7, "::"),
        ("xs[p<a<b::c>(d)>(e)] = ys", 9, "::"),
        ("xs[a<b::c>(d)][0] = y", 7, "::"),
        ("xs[1:3][0] = y", 5, ":"),
        ("p.xs[1:3].name = y", 7, ":"),
        ("xs[0][1:3] = ys", 8, ":"),
    ] {
        let (found, report) = rejected(text);
        assert_eq!(
            found,
            [format!(
                "syntax.expected_token EXPR-35 1:{column}: expected `]`, found `{colon}`"
            )],
            "`{text}`"
        );
        assert!(
            report.contains("a slice is read, and never assigned"),
            "{report}"
        );
    }
    // A second error in the statement comes after it, in source order.
    for text in ["xs[1:3] =", "xs[1:3] = +"] {
        let mut sources = SourceMap::new();
        let file = sources.add("test.hgl", text).unwrap();
        let mut diagnostics = Diagnostics::new();
        let tokens = lex(&sources, file, &mut diagnostics);
        let entry = Entry::Statements;
        parse(
            &sources,
            file,
            &tokens,
            entry,
            Limits::default(),
            &mut diagnostics,
        );
        let starts: Vec<u32> = diagnostics
            .as_slice()
            .iter()
            .map(|diagnostic| diagnostic.primary.span.start)
            .collect();
        assert!(starts.len() > 1, "`{text}`");
        assert!(starts.is_sorted(), "`{text}`: {starts:?}");
    }
    // The statement after it is read as usual.
    let outcome = run(Entry::Statements, "xs[1:3] = ys\nxs[0] = y\n");
    assert_eq!(outcome.findings.len(), 1, "{}", outcome.report);
    assert!(outcome.outline().contains("AssignStmt[IndexExpr["));
    // An element is assigned, also one that an alias's constant or a
    // generic constructor selects, and a slice or undecided angle-slice
    // stands in a nested index of a place and on the right.
    accepted(Entry::Statements, "xs[len(ys[1:])] = ys[1:][0]");
    accepted(Entry::Statements, "xs[Box<i64>(1)] = y");
    accepted(Entry::Statements, "xs[Box<T>(1)] = y");
    accepted(Entry::Statements, "xs[Box<list<nothing::T>>(1)] = y");
    accepted(Entry::Statements, "xs[Box<nothing::T?>(1)] = y");
    let nested_place = accepted(Entry::Statements, "xs[ys[Box<nothing::T>(1)]] = y");
    assert!(
        nested_place
            .tree
            .descendants()
            .any(|node| node.kind() == SyntaxKind::UndecidedConstructor),
        "nested index in place should preserve UndecidedConstructor"
    );
    let assigned = "module m\n\nuse pricing.curves as pc\n\n\
                    fn f() {\n    xs[pc::b] = 1\n    xs[Box<pc::T>(1)] = 1\n}\n";
    let outcome = accepted(Entry::SourceFile, assigned);
    assert!(outcome.outline().contains("AssignStmt[IndexExpr["));
    // A comparison is no assignment, and keeps `UndecidedConstructor`.
    accepted(Entry::Statements, "assert xs[1:3] == ys");
    let cmp = accepted(Entry::Statements, "xs[Box<nothing::T>(1)] == ys");
    let cmp_run = cmp
        .tree
        .descendants()
        .find(|node| node.kind() == SyntaxKind::UndecidedConstructor)
        .expect("comparison statement keeps UndecidedConstructor");
    let cmp_fork = cmp.comparisons.fork(&cmp_run).expect("comparison fork");
    assert_eq!(cmp_fork.comparison.kind(), SyntaxKind::SliceExpr);
}

#[test]
fn a_slice_has_at_most_three_parts() {
    for (text, column, colon) in [
        ("xs[a:b:c:d]", 9, ":"),
        ("xs[a::b:c]", 8, ":"),
        ("xs[a:b::c]", 7, "::"),
        ("xs[0:1:a:b]", 9, ":"),
        ("xs[:::]", 6, ":"),
    ] {
        let (found, report) = rejected(text);
        assert_eq!(
            found,
            [format!(
                "syntax.expected_token EXPR-35 1:{column}: expected `]`, found `{colon}`"
            )],
            "`{text}`"
        );
        assert!(report.contains("a begin, an end and a step"), "{report}");
    }
    // EXPR-7: brackets hold something, and one thing.
    let (found, _) = rejected("xs[]");
    assert_eq!(
        found,
        ["syntax.expected_token - 1:4: expected an expression, found `]`"]
    );
    let (found, _) = rejected("xs[1:2, 3]");
    assert_eq!(
        found,
        ["syntax.expected_token - 1:7: expected `]`, found `,`"]
    );
}

#[test]
fn the_specifications_slices_parse() {
    // The number of slices each writes, counted by hand.
    for (text, count) in [
        (include_str!("fixtures/slices/slices.hgl"), 15),
        (include_str!("fixtures/slices/composition_slices.hgl"), 8),
        (include_str!("fixtures/slices/candidate.hgl"), 1),
    ] {
        let outcome = accepted(entry_for(text), text);
        assert_eq!(slices(&outcome).len(), count, "{:?}", slices(&outcome));
    }
    // GEN-19f: the declaration, its option and a call that gives it.
    let candidate = accepted(
        Entry::Declarations,
        include_str!("fixtures/slices/candidate.hgl"),
    );
    let tree = candidate.outline();
    assert!(
        tree.starts_with("Fragment[FnDecl[\"impl\" \"const\" \"fn\" \"slice\" ConfigParamList["),
        "{tree}"
    );
    assert!(
        tree.contains("CallExpr[NameExpr[\"slice\"] OperatorConfig["),
        "{tree}"
    );
}

#[test]
fn a_slice_cut_short_anywhere_still_gives_a_tree() {
    // `run` checks that the tree holds the whole text and that each
    // diagnostic points inside it.
    for text in [
        "xs[a:b:c]",
        "xs[a::b] = ys",
        "xs[1:3] += ys[::-1]",
        "xs[pc::b:c] = 1",
    ] {
        for end in 0..=text.len() {
            run(Entry::Statements, &text[..end]);
            // And without the character at `end`.
            let rest = text.get(end + 1..).unwrap_or("");
            run(Entry::Statements, &format!("{}{rest}", &text[..end]));
        }
    }
}
