//! Each kind of damage a formatter could do is found by the comparison.

use hgl_diagnostics::Diagnostics;
use hgl_format::check::{Damage, compare};
use hgl_format::{Options, Outcome, format};
use hgl_lexer::lex;
use hgl_parser::{Entry, Limits, SyntaxNode, parse};
use hgl_source::SourceMap;

const SOURCE: &str = "\
module m

# above
/** Says what it is. */
const fn f(a: i64, b: i64) -> i64 {
    let c = a - b  # beside
    return c + \\
        1
}

const A: i64 = 1
";

fn tree(text: &str) -> SyntaxNode {
    let mut sources = SourceMap::new();
    let file = sources.add("test.hgl", text).unwrap();
    let mut diagnostics = Diagnostics::new();
    let tokens = lex(&sources, file, &mut diagnostics);
    let limits = Limits::default();
    let entry = Entry::SourceFile;
    parse(&sources, file, &tokens, entry, limits, &mut diagnostics).syntax()
}

/// Compares `SOURCE` with itself after `from` is replaced by `to`.
fn changed(from: &str, to: &str) -> Result<(), Damage> {
    assert_eq!(SOURCE.matches(from).count(), 1, "{from:?}");
    compare(&tree(SOURCE), &tree(&SOURCE.replace(from, to)))
}

#[test]
fn whitespace_and_blank_lines_are_no_damage() {
    assert_eq!(changed("let c = a - b", "  let  c=a-b"), Ok(()));
    assert_eq!(changed("}\n\nconst A", "}\nconst A"), Ok(()));
    assert_eq!(changed("module m\n", "\n\nmodule m\n\n"), Ok(()));
    assert_eq!(changed("= 1\n", "= 1"), Ok(()));
    assert_eq!(changed("\\\n", "\\  \n"), Ok(()));
}

#[test]
fn a_token_lost_added_or_changed_is_found() {
    for (from, to) in [
        ("a - b", "a b"),
        ("a - b", "a - - b"),
        ("a - b", "a - d"),
        ("a - b", "b - a"),
        ("const A: i64 = 1\n", ""),
    ] {
        let damage = changed(from, to);
        assert!(
            matches!(damage, Err(Damage::Token { .. })),
            "{to:?}: {damage:?}"
        );
    }
    assert_eq!(
        changed("module m", "module n"),
        Err(Damage::Token { place: 2 })
    );
}

#[test]
fn only_a_text_block_may_be_written_otherwise() {
    // LEX-25: the value of each pair is the same.
    let source = "module m\n\nconst A: str = ";
    let compared = |old: &str, new: &str| {
        let [old, new] = [old, new].map(|text| tree(&format!("{source}{text}\n")));
        compare(&old, &new)
    };
    let damaged = Err(Damage::Token { place: 8 });
    assert_eq!(compared("\"a\"", "\"\\u{61}\""), damaged);
    assert_eq!(compared("\"a\"", "\"\"\"\n    a\\\n    \"\"\""), damaged);
    let block = "\"\"\"\n    a\n    \"\"\"";
    assert_eq!(compared(block, &block.replace("    ", "  ")), Ok(()));
    assert_eq!(compared(block, &block.replace('a', "\\u{61}")), damaged);
}

#[test]
fn a_comment_lost_added_changed_or_moved_is_found() {
    for (from, to) in [
        ("  # beside", ""),
        ("return c", "/* new */ return c"),
        ("# beside", "# besides"),
        ("# beside\n", "# beside  \n"),
        ("let c = a - b  # beside", "# beside\n    let c = a - b"),
        (
            "# above\n/** Says what it is. */",
            "/** Says what it is. */\n# above",
        ),
    ] {
        let damage = changed(from, to);
        assert!(
            matches!(damage, Err(Damage::Comment { .. })),
            "{to:?}: {damage:?}"
        );
    }
}

#[test]
fn a_line_that_is_joined_or_broken_is_no_damage() {
    assert_eq!(changed("{\n    let", "{ let"), Ok(()));
    assert_eq!(changed("let c = a", "let c =\n a"), Ok(()));
    // LEX-26: a continuation is whitespace.
    assert_eq!(changed("\\\n", ""), Ok(()));
}

#[test]
fn a_line_break_that_is_rewritten_is_found() {
    // One that is kept has its form, and an added one that of the first.
    for (from, to) in [
        ("# above\n/**", "# above\r\n/**"),
        ("i64 = 1\n", "i64 = 1\r\n"),
        ("let c = a", "let c =\r\n a"),
    ] {
        let damage = changed(from, to);
        assert!(
            matches!(damage, Err(Damage::LineBreak { .. })),
            "{to:?}: {damage:?}"
        );
    }
}

#[test]
fn only_a_comma_after_the_last_item_may_be_added() {
    assert_eq!(changed("b: i64)", "b: i64,)"), Ok(()));
    let list = "module m\n\nconst A: list<i64> = [(1), 2]\n";
    let compared = |from: &str, to: &str| compare(&tree(list), &tree(&list.replace(from, to)));
    assert_eq!(compared("2]", "2,]"), Ok(()));
    assert_eq!(compared("(1),", "(1)"), Err(Damage::Token { place: 15 }));
    assert_eq!(compared("2]", "2,,]"), Err(Damage::Token { place: 17 }));
    // `(1,)` is a tuple.
    assert_eq!(compared("(1)", "(1,)"), Err(Damage::Tree));
    // One that is there stays.
    let with = list.replace("2]", "2,]");
    assert_eq!(
        compare(&tree(&with), &tree(list)),
        Err(Damage::Token { place: 17 })
    );
}

#[test]
fn text_of_several_lines_may_only_move_as_a_whole() {
    let source =
        "module m\n\n/* a\n   b\n     c */\nconst A: str = \"\"\"\n    d\n      e\n    \"\"\"\n";
    let compared = |from: &str, to: &str| {
        assert!(source.contains(from), "{from:?}");
        compare(&tree(source), &tree(&source.replace(from, to)))
    };
    assert_eq!(compared("\n   b\n     c", "\n b\n   c"), Ok(()));
    assert_eq!(compared("\n   b\n     c", "\n     b\n       c"), Ok(()));
    assert_eq!(
        compared("\n   b", "\n  b"),
        Err(Damage::Comment { place: 2 })
    );
    assert_eq!(compared("    d\n      e\n    ", "  d\n    e\n  "), Ok(()));
    assert_eq!(compared("    d", "     d"), Err(Damage::Token { place: 8 }));
}

#[test]
fn an_annotation_that_names_another_line_is_found() {
    // TST-12: it names the line below it, blank or not.
    let blank = "module m\n\ntest t {\n    # expect-error(name, \"a.b\")\n\n}\n";
    let brace = blank.replace("\n\n}", "\n}");
    for (before, after) in [(blank, &*brace), (&*brace, blank)] {
        let damage = compare(&tree(before), &tree(after));
        assert!(
            matches!(damage, Err(Damage::LineBreak { .. })),
            "{damage:?}"
        );
    }
}

#[test]
fn a_change_below_a_last_annotation_is_found() {
    let last = "module m\n\nconst A: i64 = 1\n# expect-error(name, \"a.b\")";
    let ends =
        ["", "\n", "\r\n", "\n\n", "\n\r\n", "\r\n\n"].map(|end| tree(&format!("{last}{end}")));
    for (before, one) in ends.iter().enumerate() {
        for (after, other) in ends.iter().enumerate() {
            assert_eq!(compare(one, other).is_ok(), before == after);
        }
    }
}

#[test]
fn the_same_tokens_in_another_tree_are_found() {
    // GEN-14, LEX-27: apart, `<` and `>` compare. Touching, they may hold
    // the arguments of a type.
    let apart = "module m\n\nconst fn f() -> bool => a < b > (c)\n";
    let touching = apart.replace("a < b > (c)", "a<b>(c)");
    assert_eq!(compare(&tree(apart), &tree(&touching)), Err(Damage::Tree));
}

#[test]
fn a_file_with_a_syntax_error_is_refused_and_reported() {
    // The parser reports the first, the lexer the second, and the check of
    // literals the third. In the next two a blank line cuts a clause off its
    // declaration (LEX-5), so there is none for the formatter to remove
    // (SDOC-5). In the last two a documentation comment documents nothing
    // (SDOC-1), so an annotation above it names no declaration (TST-12).
    for text in [
        "module m\nconst fn f( => 1\n",
        "module m\nconst A: str = \"open\n",
        "module m\nconst A: date = @2026-02-30\n",
        "module m\nconst fn f<T>(a: T) -> T\n\n    requires T in {i64, f64}\n    => a\n",
        "module m\nconst fn f(a: i64) -> i64\n\n    expect a > 0 raises \"m.low\"\n    => a\n",
        "module m\ntest t {\n    # expect-error(name, \"a.b\")\n    /** A. */\n\n    let a = 1\n}\n",
        "module m\n# expect-error(name, \"a.b\")\n/** A. */ /** B. */\nconst A: i64 = 1\n",
    ] {
        let mut sources = SourceMap::new();
        let file = sources.add("test.hgl", text).unwrap();
        let mut diagnostics = Diagnostics::new();
        let options = Options::default();
        let outcome = format(&sources, file, options, Limits::default(), &mut diagnostics);
        assert_eq!(outcome, Ok(Outcome::Rejected));
        assert!(diagnostics.has_errors());
    }
}
