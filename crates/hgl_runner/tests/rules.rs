//! The runner against the rules of source-error expectations, TST-12 to
//! TST-15. Each test cites the rule it checks.
//!
//! What is tested is the runner: which line an annotation applies to,
//! what owns it, and how errors and annotations are matched. Most cases
//! are lexical and syntax errors, which need no other declaration; the
//! analyser's are in `a_name_or_module_rejection_is_a_case`.

mod common;

use common::{run_all, run_on, run_selected};
use hgl_analyser::Program;
use hgl_runner::{CaseKind, Executor, Outcome, Selection};

/// No lines.
const NONE: [&str; 0] = [];

/// Run one source file with the default selection.
fn run_cases(text: &str) -> common::Ran {
    run_all(&[("cases.hgl", text)])
}

// ---- TST-12: annotations and owners ----

/// TST-12: an annotation "applies to the next physical source line that
/// is not itself an annotation, so several may precede one line", and
/// "The enclosing named test/declaration/import owns the whole rejection
/// case".
#[test]
fn an_annotation_applies_to_the_next_line_and_its_item_owns_the_case() {
    let ran = run_cases(concat!(
        "module examples.rejection\n",
        // An import owns a case.
        "# expect-error(parse, \"syntax.expected_token\")\n",
        "use lib::{}\n",
        "\n",
        // A declaration, with the annotation directly before it.
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "const fn one() -> str => \"a\\q\"\n",
        "\n",
        // Two errors on one line take two annotations.
        "    # expect-error(parse, \"string.unknown_escape\")\n",
        "\t#expect-error( parse ,\t\"string.unclosed\" )\t\n",
        "const fn two() -> str => \"a\\q\" + \"b\n",
        "\n",
        // The annotation stands inside its owner, before the line.
        "const fn three() -> str {\n",
        "    let fine = \"a\"\n",
        "    # expect-error(parse, \"string.unknown_escape\")\n",
        "    return \"a\\q\"\n",
        "}\n",
        "\n",
        // A named test owns a case, and so does a helper in a context.
        "test rejected {\n",
        "    # expect-error(parse, \"string.unknown_escape\")\n",
        "    assert \"a\\q\" == \"a\"\n",
        "}\n",
        "test {\n",
        "    # expect-error(parse, \"string.unknown_escape\")\n",
        "    const fn helper() -> str => \"a\\q\"\n",
        "}\n",
    ));
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "passed rejection cases.hgl:3 use lib",
            "passed rejection cases.hgl:6 const fn one",
            "passed rejection cases.hgl:10 const fn two",
            "passed rejection cases.hgl:12 const fn three",
            "passed rejection examples.rejection::rejected",
            "passed rejection cases.hgl:24 const fn helper",
        ]
    );
    assert!(ran.report.succeeded());
}

/// TST-12: "Where that line begins, after any spaces or tabs, with the
/// documentation comment of a declaration (SDOC-1), the annotation
/// applies to the line the declaration begins on: it stands before the
/// comment and never between the comment and its declaration". The
/// comment leaves with its owner, so the surviving source has no
/// `doc.unattached`.
#[test]
fn an_annotation_before_a_declarations_documentation_applies_to_the_declaration() {
    let ran = run_cases(concat!(
        "module m\n",
        // The specification's illustration.
        "# expect-error(type, \"constant.failure\")\n",
        "/** A constant whose division has a zero divisor. */\n",
        "export const ZERO: i64 = 7 // 0\n",
        "\n",
        // A comment of several lines, and two annotations.
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "/**\n",
        " * Two errors on one line.\n",
        " */\n",
        "const fn two() -> str => \"a\\q\" + \"b\\q\"\n",
        "\n",
        // A field, an enum member and a declaration inside a named
        // test: documented, indented, and none an owner.
        "struct Point {\n",
        "    # expect-error(parse, \"syntax.unexpected_character\")\n",
        "    /** The first coordinate. */\n",
        "    x: f64 $\n",
        "}\n",
        "enum Colour {\n",
        "    # expect-error(parse, \"syntax.unexpected_character\")\n",
        "\t/** The first colour. */\n",
        "    Red $\n",
        "}\n",
        "test documented {\n",
        "    # expect-error(parse, \"string.unknown_escape\")\n",
        "    /** A helper. */\n",
        "    const fn helper() -> str => \"a\\q\"\n",
        "    assert helper() == \"a\"\n",
        "}\n",
        // A comment and its declaration on one line.
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "/** One line. */ const fn one() -> str => \"a\\q\"\n",
        // The wrong line still fails, against the declaration's first
        // line and not the comment's.
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "/** Its error is on a later line. */\n",
        "const fn later() -> str =>\n",
        "    \"a\\q\"\n",
    ));
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "passed rejection cases.hgl:4 const ZERO",
            "passed rejection cases.hgl:11 const fn two",
            "passed rejection cases.hgl:13 struct Point",
            "passed rejection cases.hgl:18 enum Colour",
            "passed rejection m::documented",
            "passed rejection cases.hgl:30 const fn one",
            "failed rejection cases.hgl:33 const fn later",
            "  missing parse/string.unknown_escape cases.hgl:33",
            "  unexpected parse/string.unknown_escape cases.hgl:34:7",
        ]
    );
}

/// TST-12 and SDOC-1: the placement is for the comment a declaration
/// has. Before a comment that documents nothing, or the earlier of two,
/// an annotation applies to the comment's own line, which no item owns.
/// One between a comment and its declaration leaves the comment
/// unattached. One above a line of code that ends in a comment applies
/// to that line.
#[test]
fn an_annotation_before_other_documentation_applies_as_before() {
    let ran = run_cases(concat!(
        "/** The module. */\n",
        "module m\n",
        "# expect-error(parse, \"doc.unattached\")\n",
        "/** Documents nothing. */\n",
        "\n",
        "# expect-error(parse, \"doc.repeated\")\n",
        "/** The earlier. */\n",
        "/** The later. */\n",
        "fn a() {}\n",
    ));
    assert_eq!(
        ran.stopped,
        [
            "cases.hgl:3:1 this `expect-error` annotation applies to a line of no import, \
             declaration or named test (TST-12)",
            "cases.hgl:6:1 this `expect-error` annotation applies to a line of no import, \
             declaration or named test (TST-12)",
            "cases.hgl:4:1 parse/doc.unattached",
            "cases.hgl:7:1 parse/doc.repeated",
        ]
    );
    assert_eq!(ran.cases, NONE);

    // An annotation between a comment and its declaration: the comment
    // is unattached, an error of the surviving source, and no case runs.
    let ran = run_cases(concat!(
        "module m\n",
        "/** A constant whose division has a zero divisor. */\n",
        "# expect-error(type, \"constant.failure\")\n",
        "const ZERO: i64 = 7 // 0\n",
    ));
    assert_eq!(ran.stopped, ["cases.hgl:2:1 parse/doc.unattached"]);
    assert_eq!(ran.cases, NONE);

    // A line of code that ends in a documentation comment is a line of
    // code: the annotations apply to it, and the comment there documents
    // nothing.
    let ran = run_cases(concat!(
        "module m\n",
        "const fn one() -> str {\n",
        "    # expect-error(parse, \"string.unknown_escape\")\n",
        "    # expect-error(parse, \"doc.unattached\")\n",
        "    return \"a\\q\" /** Documents nothing. */\n",
        "}\n",
    ));
    assert_eq!(ran.stopped, NONE);
    assert_eq!(ran.cases, ["passed rejection cases.hgl:2 const fn one"]);
}

/// TST-12: "A line comment that begins `expect-error` after `#` and any
/// spaces or tabs, without that form, is invalid metadata (TST-14)", and
/// an annotation is "alone on its line". TST-14: "Invalid metadata ...
/// prevent execution."
#[test]
fn invalid_metadata_stops_the_run() {
    let ran = run_cases(concat!(
        "module m\n",
        "# expect-error(parse \"string.unclosed\")\n",
        "fn a() {}\n",
        "# expect-error(parse, \"no.such_code\")\n",
        "fn b() {}\n",
        "fn c() {} # expect-error(parse, \"string.unclosed\")\n",
        "# expect-error (parse, \"string.unclosed\")\n",
        "fn d() {}\n",
        // An ordinary comment that mentions the word is no annotation.
        "# see expect-error(parse, \"string.unclosed\") above\n",
        "test survives { assert true }\n",
    ));
    assert_eq!(
        ran.stopped,
        [
            "cases.hgl:2:1 invalid `expect-error` annotation: a comma follows the category (TST-12)",
            "cases.hgl:4:1 invalid `expect-error` annotation: the diagnostic catalogue has no \
             `no.such_code` in category `parse` (TST-12)",
            "cases.hgl:6:11 an `expect-error` annotation stands alone on its line (TST-12)",
            "cases.hgl:7:1 invalid `expect-error` annotation: `(` directly follows `expect-error` \
             (TST-12)",
        ]
    );
    assert_eq!(ran.cases, NONE, "no case is run");
    assert!(ran.report.prevented());
    assert!(!ran.report.succeeded());
}

/// TST-12: "An unnamed context's header cannot own a case, nor can a
/// blank or comment line."
#[test]
fn an_annotation_with_no_owner_stops_the_run() {
    let ran = run_cases(concat!(
        "module m\n",
        "# expect-error(parse, \"syntax.expected_token\")\n",
        "\n",
        "fn a() {}\n",
        "# expect-error(parse, \"syntax.expected_token\")\n",
        "# an ordinary comment is a line, and no item\n",
        "fn b() {}\n",
        "# expect-error(parse, \"syntax.expected_token\")\n",
        "test {\n",
        "    fn helper() {}\n",
        "# expect-error(parse, \"syntax.expected_token\")\n",
        "}\n",
        "# expect-error(parse, \"syntax.expected_token\")",
    ));
    assert_eq!(
        ran.stopped,
        [
            "cases.hgl:13:1 an `expect-error` annotation applies to the next line, and none \
             follows (TST-12)",
            "cases.hgl:2:1 this `expect-error` annotation applies to a line of no import, \
             declaration or named test (TST-12)",
            "cases.hgl:5:1 this `expect-error` annotation applies to a line of no import, \
             declaration or named test (TST-12)",
            "cases.hgl:8:1 this `expect-error` annotation applies to a line of no import, \
             declaration or named test (TST-12)",
            "cases.hgl:11:1 this `expect-error` annotation applies to a line of no import, \
             declaration or named test (TST-12)",
        ]
    );
    assert_eq!(ran.cases, NONE);
}

/// TST-12: "reliable source boundaries are required: an item that shares
/// a line with another item, a module line, or a context's brace owns no
/// case." An item on a line with the `test {` or the `}` of its context
/// shares that line with the context, so an error there is not surely
/// its own and it owns no case.
#[test]
fn an_item_on_a_line_with_its_contexts_braces_owns_no_case() {
    let ran = run_cases(concat!(
        "module m\n",
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "test { const fn one() -> str => \"a\\q\" }\n",
        "test {\n",
        "    # expect-error(parse, \"string.unknown_escape\")\n",
        "    const fn two() -> str => \"a\\q\" }\n",
        "test {\n",
        // On lines of its own, the helper owns its case.
        "    # expect-error(parse, \"string.unknown_escape\")\n",
        "    const fn three() -> str => \"a\\q\"\n",
        "}\n",
    ));
    assert_eq!(
        ran.stopped,
        [
            "cases.hgl:2:1 this `expect-error` annotation applies to a line of no import, \
             declaration or named test (TST-12)",
            "cases.hgl:5:5 this `expect-error` annotation applies to a line of no import, \
             declaration or named test (TST-12)",
            "cases.hgl:3:35 parse/string.unknown_escape",
            "cases.hgl:6:32 parse/string.unknown_escape",
        ]
    );
    assert_eq!(ran.cases, NONE);
}

/// TST-12: "reliable source boundaries are required", and TST-14:
/// "ambiguous boundaries ... prevent execution." Two items on one line
/// share it: an error there could be either's, so neither owns a case
/// and the errors on the line are the surviving source's. The same
/// holds for an item on the `module` line.
#[test]
fn items_that_share_a_line_own_no_case() {
    let ran = run_cases(concat!(
        "module m\n",
        "# expect-error(parse, \"syntax.expected_token\")\n",
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "fn removed() {} const fn surviving() -> str => \"bad\\q\"\n",
    ));
    assert_eq!(
        ran.stopped,
        [
            "cases.hgl:2:1 this `expect-error` annotation applies to a line of no import, \
             declaration or named test (TST-12)",
            "cases.hgl:3:1 this `expect-error` annotation applies to a line of no import, \
             declaration or named test (TST-12)",
            "cases.hgl:4:17 parse/syntax.expected_token",
            "cases.hgl:4:52 parse/string.unknown_escape",
        ]
    );
    assert_eq!(ran.cases, NONE);

    // An item that shares a line with an unannotated `module` line owns
    // no case either (TST-12).
    let ran = run_cases(concat!(
        "module m const fn first() -> str {\n",
        "    # expect-error(parse, \"string.unknown_escape\")\n",
        "    return \"bad\\q\"\n",
        "}\n",
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "const fn alone() -> str => \"bad\\q\"\n",
    ));
    assert_eq!(
        ran.stopped,
        [
            "cases.hgl:2:5 this `expect-error` annotation applies to a line of no import, \
             declaration or named test (TST-12)",
            "cases.hgl:1:10 parse/syntax.expected_token",
            "cases.hgl:3:16 parse/string.unknown_escape",
        ]
    );
    assert_eq!(ran.cases, NONE);
}

/// TST-13: "Exclude all rejection owners from executable source", and
/// TST-14: "surviving-source errors prevent execution." An error is an
/// owner's only when it is inside the owner. Text the parser could place
/// nowhere, after an item on its line, is not: with the item left out it
/// is still there.
#[test]
fn an_error_beside_an_owner_is_the_surviving_sources() {
    let ran = run_cases(concat!(
        "module m\n",
        "# expect-error(parse, \"syntax.expected_token\")\n",
        "fn removed() {} 42\n",
    ));
    assert_eq!(ran.stopped, ["cases.hgl:3:17 parse/syntax.expected_token"]);
    assert_eq!(ran.cases, NONE);

    // With no space between them the error still starts after the item.
    let ran = run_cases(concat!(
        "module m\n",
        "# expect-error(parse, \"syntax.expected_token\")\n",
        "fn removed() {}42\n",
    ));
    assert_eq!(ran.stopped, ["cases.hgl:3:16 parse/syntax.expected_token"]);
    assert_eq!(ran.cases, NONE);

    // Nor is a documentation comment that documents nothing, after the
    // file's last item: the item is whole, and the comment is beside it.
    let ran = run_cases(concat!(
        "module m\n",
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "const fn last() -> str => \"a\\q\" /** Documents nothing. */\n",
    ));
    assert_eq!(ran.stopped.len(), 1, "{:?}", ran.stopped);
    assert!(
        ran.stopped[0].starts_with("cases.hgl:3:33 parse/doc."),
        "{:?}",
        ran.stopped
    );
    assert_eq!(ran.cases, NONE);

    // Something missing after an item's last token is the item's: the
    // parser reports it at the item's end.
    let ran = run_cases(concat!(
        "module m\n",
        "# expect-error(parse, \"syntax.expected_token\")\n",
        "fn cut_short() ->\n",
        "\n",
        "test survives { assert true }\n",
    ));
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "passed rejection cases.hgl:3 fn cut_short",
            "not-run executable m::survives",
        ]
    );
}

/// TST-12: "An unnamed context's header cannot own a case." A context
/// the end of the file cuts short is what that error is for, whether or
/// not a line break ends the file: when none does, the file ends on the
/// last line of the context's last item, and the error is still not that
/// item's.
#[test]
fn an_open_contexts_error_is_not_its_last_items() {
    let ran = run_cases(concat!(
        "module m\n",
        "test {\n",
        "# expect-error(parse, \"syntax.expected_token\")\n",
        "fn helper() {}",
    ));
    assert_eq!(ran.stopped, ["cases.hgl:4:15 parse/syntax.expected_token"]);
    assert_eq!(ran.cases, NONE);

    // A top-level item that the end of the file cuts short owns that
    // error, with or without a line break after it.
    for ending in ["", "\n"] {
        let text = format!(
            "module m\nfn open() {{\n# expect-error(parse, \"syntax.expected_token\")\nstep(){ending}"
        );
        let ran = run_cases(&text);
        assert_eq!(ran.stopped, NONE, "{ending:?}");
        // With a line break the error is on the line after `step()`,
        // and the annotation applies to the line of `step()`.
        let expected: &[&str] = if ending.is_empty() {
            &["passed rejection cases.hgl:2 fn open"]
        } else {
            &[
                "failed rejection cases.hgl:2 fn open",
                "  missing parse/syntax.expected_token cases.hgl:4",
                "  unexpected parse/syntax.expected_token cases.hgl:5:1",
            ]
        };
        assert_eq!(ran.cases, expected, "{ending:?}");
    }
}

// ---- TST-13: owners left out, and matching ----

/// TST-13, ERR-9: front-end errors suppress contract diagnostics during
/// analysis of both declaration-owned and file-owned rejection cases.
#[test]
fn candidate_cases_do_not_report_follow_on_contract_errors() {
    for (result, code, candidate) in [
        (
            "str",
            "syntax.expected_token",
            "impl const fn label(x: i64) -> => \"a\"",
        ),
        (
            "i64",
            "string.unknown_escape",
            r#"impl const fn label(x: i64) -> str => "\q""#,
        ),
        (
            "str",
            "syntax.unexpected_character",
            "impl const fn label(x: i64) -> i64 => 1 § + 2",
        ),
        (
            "str",
            "syntax.expected_token",
            "impl const fn label(x: i64) { return ) }",
        ),
        (
            "str",
            "syntax.expected_token",
            "impl const fn label(x) -> i64 => 1",
        ),
    ] {
        let tail = format!(
            "operator label(x: i64) -> {result}\n# expect-error(parse, \"{code}\")\n{candidate}\n"
        );
        let item = format!("module m\n{tail}");
        let plain = item.replacen("# expect-error", "# ignore-error", 1);
        let checked = common::check(&[("m.hgl", &plain)]);
        let plain_errors: Vec<_> = checked
            .surviving
            .as_slice()
            .iter()
            .filter(|error| error.severity == hgl_diagnostics::Severity::Error)
            .collect();
        assert_eq!(plain_errors.len(), 1, "{candidate}: {plain_errors:?}");
        assert_eq!(plain_errors[0].category, hgl_diagnostics::Category::Parse);
        assert_eq!(plain_errors[0].code.as_str(), code);

        let ran = run_all(&[("m.hgl", &item)]);
        assert_eq!(ran.stopped, NONE, "{candidate}");
        assert_eq!(
            ran.cases,
            ["passed rejection m.hgl:4 impl fn label"],
            "{candidate}"
        );
        assert_eq!(
            ran.report.cases[0].expected.iter().collect::<Vec<_>>(),
            plain_errors
        );

        let file =
            format!("# expect-error(module, \"module.duplicate_unnamed\")\nmodule m\n{tail}");
        let ran = run_all(&[("a.hgl", "module m\n"), ("b.hgl", &file)]);
        assert_eq!(ran.stopped, NONE, "{candidate}");
        assert_eq!(
            ran.cases,
            ["passed rejection b.hgl:2 module m"],
            "{candidate}"
        );
    }
}

/// TST-13: the wrong token immediately after an unfinished declaration
/// and its skipped tail belong to the same item. A complete item ends
/// before extra tokens on its line.
#[test]
fn an_unfinished_item_owns_its_wrong_token_and_skipped_tail() {
    for item in [
        "fn f(x: i64) -> 5 => x",
        "const A: i64 = )",
        "const A: i64 = }",
        "fn f(x: i64) -> } => x",
        "fn f(x: i64) }",
        "const A: 5 = 1",
        "fn f(x: i64) i64 => x",
        "struct S ( a: i64 )",
        "test t assert true",
        "fn f(x: i64) -> => x",
        "fn f(x 5) -> i64 => 1",
    ] {
        let source = format!(
            "module m\n# expect-error(parse, \"syntax.expected_token\")\n{item}\n\ntest beside {{ assert true }}\n"
        );
        let mut executor = Scripted::saying(vec![Outcome::Passed]);
        let ran = run_on(
            &[("m.hgl", &source)],
            &Selection::default(),
            Some(&mut executor),
        );
        assert_eq!(ran.stopped, NONE, "{item}");
        assert_eq!(ran.cases.len(), 2, "{item}: {:?}", ran.cases);
        assert!(
            ran.cases[0].starts_with("passed rejection "),
            "{item}: {:?}",
            ran.cases
        );
        assert_eq!(ran.cases[1], "passed executable m::beside");
    }

    let ran = run_all(&[(
        "m.hgl",
        "module m\n# expect-error(parse, \"syntax.expected_token\")\nconst A: i64 = 1 2\ntest beside { assert true }\n",
    )]);
    assert_eq!(ran.stopped, ["m.hgl:3:18 parse/syntax.expected_token"]);
    assert_eq!(ran.cases, NONE);
}

/// TST-13: "Exclude all rejection owners from executable source. Check
/// each selected owner independently alongside the surviving module".
#[test]
fn each_owner_is_checked_alone_beside_the_surviving_source() {
    let ran = run_all(&[
        (
            "cases.hgl",
            concat!(
                "module examples.rejection\n",
                "fn scale() {}\n",
                // Two owners with one name: each is checked without the
                // other, so neither is a duplicate of the other.
                "# expect-error(parse, \"string.unknown_escape\")\n",
                "const fn twin() -> str => \"a\\q\"\n",
                "# expect-error(parse, \"string.unknown_escape\")\n",
                "const fn twin() -> str => \"b\\q\"\n",
                "test survives { assert true }\n",
            ),
        ),
        (
            "part.hgl",
            concat!(
                "module examples.rejection part more\n",
                "# expect-error(parse, \"string.unclosed\")\n",
                "const fn other() -> str => \"a\n",
            ),
        ),
    ]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "passed rejection cases.hgl:4 const fn twin",
            "passed rejection cases.hgl:6 const fn twin",
            "passed rejection part.hgl:3 const fn other",
            "not-run executable examples.rejection::survives",
        ]
    );
}

/// TST-13: "Every primary diagnostic must match one annotation exactly by
/// category, code, file, and next-line location; every annotation must
/// match once." TST-14: "A rejection mismatch fails that case while other
/// valid cases continue."
#[test]
fn errors_and_annotations_match_one_to_one() {
    let ran = run_cases(concat!(
        "module m\n",
        // The wrong code.
        "# expect-error(parse, \"string.unclosed\")\n",
        "const fn code() -> str => \"a\\q\"\n",
        // The wrong line: the error is on the line after.
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "const fn line() -> str =>\n",
        "    \"a\\q\"\n",
        // One error, expected twice.
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "const fn twice() -> str => \"a\\q\"\n",
        // Two errors, one expected.
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "const fn more() -> str => \"a\\q\" + \"b\\q\"\n",
        // Nothing wrong with it.
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "const fn accepted() -> str => \"a\"\n",
        // And one that is right, after the others.
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "const fn right() -> str => \"a\\q\"\n",
    ));
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "failed rejection cases.hgl:3 const fn code",
            "  missing parse/string.unclosed cases.hgl:3",
            "  unexpected parse/string.unknown_escape cases.hgl:3:29",
            "failed rejection cases.hgl:5 const fn line",
            "  missing parse/string.unknown_escape cases.hgl:5",
            "  unexpected parse/string.unknown_escape cases.hgl:6:7",
            "failed rejection cases.hgl:9 const fn twice",
            "  missing parse/string.unknown_escape cases.hgl:9",
            "failed rejection cases.hgl:11 const fn more",
            "  unexpected parse/string.unknown_escape cases.hgl:11:37",
            "failed rejection cases.hgl:13 const fn accepted",
            "  missing parse/string.unknown_escape cases.hgl:13",
            "passed rejection cases.hgl:15 const fn right",
        ]
    );
    assert!(!ran.report.succeeded());
    assert_eq!(
        ran.report
            .count(CaseKind::Rejection, |outcome| *outcome == Outcome::Passed),
        1
    );
}

/// TST-13: "Check each selected owner independently alongside the
/// surviving module". With the owner left out the module is accepted;
/// put back, the owner is rejected, and that error is its case's. These
/// are the rejections the units-and-names chapter lists for its own
/// illustration, each with the code the catalogue gives it.
#[test]
fn a_name_or_module_rejection_is_a_case() {
    let ran = run_all(&[(
        "defaults.hgl",
        concat!(
            "module examples.defaults\n",
            "\n",
            // An import owns a case too.
            "# expect-error(module, \"import.unknown_module\")\n",
            "use examples.missing::{thing}\n",
            "\n",
            "const fn seed() -> i64 => 7\n",
            "const fn choose(base: i64, value: i64 = seed()) -> i64 => base + value\n",
            "\n",
            // UNIT-7: "a default of `base` in place of `seed()` reads a
            // formal argument".
            "# expect-error(name, \"default.formal_argument\")\n",
            "const fn defaulted(base: i64, value: i64 = base) -> i64 => value\n",
            "\n",
            // UNIT-12 permits a parameter named for the module's `seed`.
            "const fn first(seed: i64) -> i64 => seed\n",
            "\n",
            "\n",
            // UNIT-12: "a local named `base` in a block body".
            "const fn local(base: i64) -> i64 {\n",
            "    # expect-error(name, \"name.duplicate\")\n",
            "    let base = 1\n",
            "    return base\n",
            "}\n",
            "\n",
            // UNIT-12: "a local declared in two cases of one `switch`".
            "const fn cases(base: i64) -> i64 {\n",
            "    switch base {\n",
            "        case 1:\n",
            "            let chosen = 1\n",
            "        case 2:\n",
            "            # expect-error(name, \"name.duplicate\")\n",
            "            let chosen = 2\n",
            "    }\n",
            "    return base\n",
            "}\n",
            "\n",
            // UNIT-12, TST-2: "a test helper named `choose`".
            "test {\n",
            "    # expect-error(name, \"name.duplicate\")\n",
            "    const fn choose() -> i64 => 1\n",
            "}\n",
            "\n",
            // TIME-8: "`inject` names no other", and SDOC-1: a
            // documentation comment that documents nothing.
            "fn node(value: i64) -> i64 {\n",
            "    # expect-error(injectable, \"inject.unknown_capability\")\n",
            "    inject banana\n",
            "    # expect-error(parse, \"doc.unattached\")\n",
            "    /** In a body. */\n",
            "    when { return value }\n",
            "}\n",
            "\n",
            "test defining_closure {\n",
            "    assert choose(1) == 8\n",
            "}\n",
        ),
    )]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "passed rejection defaults.hgl:4 use examples.missing",
            "passed rejection defaults.hgl:10 const fn defaulted",
            "passed rejection defaults.hgl:15 const fn local",
            "passed rejection defaults.hgl:21 const fn cases",
            "passed rejection defaults.hgl:34 const fn choose",
            "passed rejection defaults.hgl:37 fn node",
            "not-run executable examples.defaults::defining_closure",
        ]
    );
}

/// TST-13: an error the owner causes is its case's "wherever it is
/// located", and must meet one of the owner's annotations. One with a
/// different code, or one the owner causes at another declaration, does
/// not, and the case fails.
#[test]
fn an_error_of_the_analyser_must_meet_an_annotation_of_its_owner() {
    let ran = run_all(&[
        (
            "cases.hgl",
            concat!(
                "module m\n",
                "fn scale() {}\n",
                // Put back, this is a duplicate, which is not what its
                // annotation expects.
                "# expect-error(parse, \"syntax.expected_token\")\n",
                "fn scale() {}\n",
                // Put back, this import makes a helper's name one its module
                // imports. The error is at the helper, which has no
                // annotation of this owner.
                "test {\n",
                "    fn shared() {}\n",
                "}\n",
            ),
        ),
        ("lib.hgl", "module lib\nexport fn shared() {}\n"),
        (
            "part.hgl",
            concat!(
                "module m part second\n",
                "# expect-error(name, \"name.duplicate\")\n",
                "use lib::{shared}\n",
            ),
        ),
    ]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "failed rejection cases.hgl:4 fn scale",
            "  missing parse/syntax.expected_token cases.hgl:4",
            "  unexpected name/name.duplicate cases.hgl:4:4",
            "failed rejection part.hgl:3 use lib",
            "  missing name/name.duplicate part.hgl:3",
            "  unexpected name/name.duplicate cases.hgl:6:8",
        ]
    );
}

/// TST-14: "surviving-source errors prevent execution." An error with no
/// annotation, in an item that owns no case, is one.
#[test]
fn an_error_in_the_surviving_source_stops_the_run() {
    let ran = run_cases(concat!(
        "module m\n",
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "const fn expected() -> str => \"a\\q\"\n",
        "const fn stray() -> str => \"b\\q\"\n",
        "fn twice() {}\n",
        "fn twice() {}\n",
    ));
    assert_eq!(
        ran.stopped,
        [
            "cases.hgl:4:30 parse/string.unknown_escape",
            "cases.hgl:6:4 name/name.duplicate",
        ]
    );
    assert_eq!(ran.cases, NONE);
    assert!(ran.report.prevented());
}

/// ERR-1 and TST-14: warnings stay in the runner report and cases remain
/// available. UNIT-12 supplies the shadowing warning.
#[test]
fn a_warning_in_the_surviving_source_leaves_cases_available() {
    let ran = run_cases(concat!(
        "module m\n",
        "const fn value(x: i64) -> i64 => x\n",
        "test survives {\n",
        "    let value = value(1)\n",
        "    assert value == 1\n",
        "}\n",
    ));
    assert!(!ran.report.prevented());
    assert_eq!(ran.stopped, NONE);
    assert_eq!(ran.cases, ["not-run executable m::survives"]);
    assert!(ran.report.surviving.as_slice().iter().any(|diagnostic| {
        diagnostic.code.as_str() == "name.hides_declaration"
            && diagnostic.severity == hgl_diagnostics::Severity::Warning
    }));
}

/// TST-13: "Use the primary range's first character and the EOF
/// position's line for EOF errors."
#[test]
fn an_error_at_the_end_of_the_file_is_on_its_last_line() {
    // The block is never closed: the parser reports the missing `}` at
    // the end of the file, which is the empty line after the annotation.
    let ran = run_cases(concat!(
        "module m\n",
        "test survives { assert true }\n",
        "fn open() {\n",
        "    # expect-error(parse, \"syntax.expected_token\")\n",
    ));
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "passed rejection cases.hgl:3 fn open",
            "not-run executable m::survives",
        ]
    );

    // The primary range's first character: a comment that never closes
    // is reported where it opens, though it runs to the end of the file.
    let ran = run_cases(concat!(
        "module m\n",
        "# expect-error(parse, \"comment.unclosed\")\n",
        "# expect-error(parse, \"syntax.expected_token\")\n",
        "fn open() { /* never closed",
    ));
    assert_eq!(ran.stopped, NONE);
    assert_eq!(ran.cases, ["passed rejection cases.hgl:4 fn open"]);
}

/// TST-12: "An unnamed context's header cannot own a case", and
/// TST-14: "ambiguous boundaries, or surviving-source errors prevent
/// execution." An unnamed context that the end of the file cuts short
/// is what reaches the last line. The item before it does not own that
/// line, nor does a helper inside it.
#[test]
fn the_end_of_the_file_belongs_to_the_item_that_ends_the_file() {
    // The context is left open after an annotated function. Its missing
    // `}` is an error of the surviving source, not one of the function's.
    let ran = run_cases(concat!(
        "module m\n",
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "const fn f() -> str => \"a\\q\"\n",
        "test {\n",
        "    fn helper() {}\n",
    ));
    assert_eq!(ran.stopped, ["cases.hgl:6:1 parse/syntax.expected_token"]);
    assert_eq!(ran.cases, NONE);

    // An annotation cannot give that line to the function either.
    let ran = run_cases(concat!(
        "module m\n",
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "const fn f() -> str => \"a\\q\"\n",
        "test {\n",
        "    fn helper() {}\n",
        "# expect-error(parse, \"syntax.expected_token\")\n",
    ));
    assert_eq!(
        ran.stopped,
        [
            "cases.hgl:6:1 this `expect-error` annotation applies to a line of no import, \
             declaration or named test (TST-12)",
            "cases.hgl:7:1 parse/syntax.expected_token",
        ]
    );
    assert_eq!(ran.cases, NONE);

    // Nor does a helper left open inside the context own it: the
    // context is open as well, and which of the two the end of the
    // file cut short is not for the runner to guess.
    let ran = run_cases(concat!(
        "module m\n",
        "test {\n",
        "    # expect-error(parse, \"string.unknown_escape\")\n",
        "    const fn helper() -> str => \"a\\q\"\n",
        "    fn open() {\n",
    ));
    assert_eq!(ran.stopped, ["cases.hgl:6:1 parse/syntax.expected_token"]);
    assert_eq!(ran.cases, NONE);

    // A complete item that ends the file owns the last line, so an
    // annotation there is read, and fails: nothing is wrong with it.
    let ran = run_cases(concat!(
        "module m\n",
        "fn whole() {}\n",
        "# expect-error(parse, \"syntax.expected_token\")\n",
    ));
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "failed rejection cases.hgl:2 fn whole",
            "  missing parse/syntax.expected_token cases.hgl:4",
        ]
    );
}

// ---- TST-14 and TST-15: selection and what is reported ----

/// A program with two tests to run, a test that is a rejection case, and
/// a declaration that is one.
const SELECTABLE: [(&str, &str); 2] = [
    (
        "a.hgl",
        concat!(
            "module one\n",
            "test first { assert true }\n",
            "test rejected {\n",
            "    # expect-error(parse, \"string.unknown_escape\")\n",
            "    assert \"a\\q\" == \"a\"\n",
            "}\n",
            "# expect-error(parse, \"string.unknown_escape\")\n",
            "const fn declared() -> str => \"a\\q\"\n",
        ),
    ),
    (
        "b.hgl",
        "module two\ntest first { assert true }\ntest second { assert true }\n",
    ),
];

/// TST-15: "Report each selected case's identity, kind, and outcome;
/// declaration-owned identities include original file and owner-start
/// line." TST-14: "Report executed/rejected counts separately".
#[test]
fn every_case_is_reported_with_its_identity_kind_and_outcome() {
    let ran = run_all(&SELECTABLE);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "passed rejection one::rejected",
            "passed rejection a.hgl:8 const fn declared",
            "not-run executable one::first",
            "not-run executable two::first",
            "not-run executable two::second",
        ]
    );
    let passed = |outcome: &Outcome| *outcome == Outcome::Passed;
    assert_eq!(ran.report.count(CaseKind::Rejection, passed), 2);
    assert_eq!(ran.report.count(CaseKind::Executable, passed), 0);
    assert_eq!(
        ran.report.count(CaseKind::Executable, |outcome| matches!(
            outcome,
            Outcome::NotRun(_)
        )),
        3
    );
    // TST-15: "Success requires every selected executable and required
    // rejection case to pass." A test that was not run did not pass.
    assert!(!ran.report.succeeded());
}

/// TST-15: "A rejection-only run is valid."
#[test]
fn a_rejection_only_run_selects_no_test_to_run() {
    let selection = Selection {
        rejections_only: true,
        ..Selection::default()
    };
    let ran = run_selected(&SELECTABLE, &selection);
    assert_eq!(
        ran.cases,
        [
            "passed rejection one::rejected",
            "passed rejection a.hgl:8 const fn declared",
        ]
    );
    assert!(ran.report.succeeded());
}

/// TST-14: "Named selectors include rejection tests; declaration-owned
/// cases always run."
#[test]
fn a_selector_names_tests_and_declaration_owned_cases_always_run() {
    let select = |tests: &[&str]| {
        let selection = Selection {
            tests: tests.iter().map(|name| name.to_string()).collect(),
            ..Selection::default()
        };
        run_selected(&SELECTABLE, &selection).cases
    };
    // A bare name selects the test of that name in every module.
    assert_eq!(
        select(&["first"]),
        [
            "passed rejection a.hgl:8 const fn declared",
            "not-run executable one::first",
            "not-run executable two::first",
        ]
    );
    // A name with its module selects one.
    assert_eq!(
        select(&["two::first", "rejected"]),
        [
            "passed rejection one::rejected",
            "passed rejection a.hgl:8 const fn declared",
            "not-run executable two::first",
        ]
    );
}

/// TST-17: "An integration test is run only when it is asked for; a run
/// of a module's tests leaves it out. In every other respect it is a
/// test".
#[test]
fn an_integration_test_is_left_out_unless_it_is_asked_for() {
    const PROGRAM: [(&str, &str); 1] = [(
        "a.hgl",
        concat!(
            "module one\n",
            "test first { assert true }\n",
            "integration_test live { assert true }\n",
            "integration_test wrong {\n",
            "    # expect-error(parse, \"string.unknown_escape\")\n",
            "    assert \"a\\q\" == \"a\"\n",
            "}\n",
        ),
    )];
    let select = |tests: &[&str], integration: bool| {
        let selection = Selection {
            tests: tests.iter().map(|name| name.to_string()).collect(),
            integration,
            ..Selection::default()
        };
        let ran = run_selected(&PROGRAM, &selection);
        assert_eq!(ran.stopped, NONE);
        ran.cases
    };
    // The integration test and its rejection case are both left out.
    assert_eq!(select(&[], false), ["not-run executable one::first"]);
    // Asked for, it is a test as any other.
    assert_eq!(
        select(&[], true),
        [
            "passed rejection one::wrong",
            "not-run executable one::first",
            "not-run executable one::live",
        ]
    );
    // Its name asks for it.
    assert_eq!(select(&["live"], false), ["not-run executable one::live"]);
    assert_eq!(select(&["wrong"], false), ["passed rejection one::wrong"]);
    assert_eq!(select(&["first"], true), ["not-run executable one::first"]);
}

/// UNIT-14: an application "holds what a module holds", tests among
/// them. A test of one is named by the application's path, a rejection
/// test as any other, and an annotated `application` line owns its file
/// (TST-19).
#[test]
fn a_test_of_an_application_is_named_by_its_path() {
    const PROGRAM: [(&str, &str); 1] = [(
        "live.hgl",
        concat!(
            "application app.live\n",
            "test first { assert true }\n",
            "test rejected {\n",
            "    # expect-error(parse, \"string.unknown_escape\")\n",
            "    assert \"a\\q\" == \"a\"\n",
            "}\n",
            "run entry()\n",
        ),
    )];
    let ran = run_all(&PROGRAM);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "passed rejection app.live::rejected",
            "not-run executable app.live::first",
        ]
    );
    // The path selects it.
    let selection = Selection {
        tests: vec!["app.live::rejected".to_string()],
        ..Selection::default()
    };
    let ran = run_selected(&PROGRAM, &selection);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(ran.cases, ["passed rejection app.live::rejected"]);

    // TST-13: a run statement owns a case as any item does. With it
    // left out, the application is not one that has no run statement.
    let ran = run_all(&[(
        "live.hgl",
        concat!(
            "application app.live\n",
            "# expect-error(parse, \"syntax.expected_token\")\n",
            "run beat(1 2)\n",
        ),
    )]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(ran.cases, ["passed rejection live.hgl:3 run statement"]);

    // RUN-1: what a run statement calls is checked as its case.
    let ran = run_all(&[(
        "live.hgl",
        concat!(
            "application app.live\n",
            "const fn fixed() -> i64 => 1\n",
            "# expect-error(type, \"run.entry\")\n",
            "run fixed()\n",
        ),
    )]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(ran.cases, ["passed rejection live.hgl:4 run statement"]);

    // TST-19: an annotation over the `application` line makes the file
    // own one rejection case (here its expected error is missing).
    let ran = run_all(&[(
        "live.hgl",
        "# expect-error(parse, \"string.unknown_escape\")\napplication app.live\nfn entry() {}\nrun entry()\n",
    )]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "failed rejection live.hgl:2 application app.live",
            "  missing parse/string.unknown_escape live.hgl:2",
        ]
    );
}

/// TST-14: "Unknown selectors reject."
#[test]
fn an_unknown_selector_stops_the_run() {
    let selection = Selection {
        tests: vec![
            "first".to_string(),
            "third".to_string(),
            "one::second".to_string(),
        ],
        ..Selection::default()
    };
    let ran = run_selected(&SELECTABLE, &selection);
    assert_eq!(
        ran.stopped,
        [
            "no test is named `third` (TST-14)",
            "no test is named `one::second` (TST-14)",
        ]
    );
    assert_eq!(ran.cases, NONE);
}

/// TST-15: "A run with no cases supplies no conformance evidence." It is
/// not a failure either.
#[test]
fn a_program_with_no_cases_has_none_to_report() {
    let ran = run_all(&[("m.hgl", "module m\nfn f() {}\n")]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(ran.cases, NONE);
    assert!(ran.report.succeeded());
    assert!(ran.report.cases.is_empty());
}

/// LEX-15: a line break is LF, CRLF or CR, and they mean the same. The
/// lines an annotation and an error are on are counted alike under each.
#[test]
fn lines_are_counted_alike_under_every_line_break() {
    let text = concat!(
        "module m\n",
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "# expect-error(parse, \"string.unclosed\")\n",
        "const fn two() -> str => \"a\\q\" + \"b\n",
        "test rejected {\n",
        "    # expect-error(parse, \"string.unknown_escape\")\n",
        "    assert \"a\\q\" == \"a\"\n",
        "}\n",
        "fn open() {\n",
        "    # expect-error(parse, \"syntax.expected_token\")\n",
    );
    let expected = [
        "passed rejection cases.hgl:4 const fn two",
        "passed rejection m::rejected",
        "passed rejection cases.hgl:9 fn open",
    ];
    for line_break in ["\n", "\r\n", "\r"] {
        let text = text.replace('\n', line_break);
        let ran = run_cases(&text);
        assert_eq!(ran.stopped, NONE, "{line_break:?}");
        assert_eq!(ran.cases, expected, "{line_break:?}");
    }
}

/// An executor that runs nothing itself: it records the tests it was
/// asked for, and says of each what `said` holds for its position.
struct Scripted {
    /// The outcomes to give, in order. One too few leaves the last
    /// test asked for with none.
    said: Vec<Outcome>,
    /// The tests each call asked for.
    asked: Vec<Vec<String>>,
    /// The modules of the program each call was given.
    modules: Vec<Vec<String>>,
}

impl Scripted {
    fn saying(said: Vec<Outcome>) -> Scripted {
        Scripted {
            said,
            asked: Vec::new(),
            modules: Vec::new(),
        }
    }
}

impl Executor for Scripted {
    fn execute(&mut self, program: &Program, tests: &[String]) -> Vec<Outcome> {
        self.asked.push(tests.to_vec());
        self.modules.push(
            program
                .modules
                .iter()
                .map(|module| module.path.clone())
                .collect(),
        );
        self.said.clone()
    }
}

/// A program with a rejection case and three tests to run.
const TO_RUN: &str = concat!(
    "module examples.runs\n",
    "# expect-error(parse, \"string.unknown_escape\")\n",
    "const fn bad_escape() -> str => \"a\\q\"\n",
    "test first { assert true }\n",
    "test second { assert true }\n",
    "test third { assert true }\n",
);

/// TST-15: "Success requires every selected executable and required
/// rejection case to pass. ... Report each selected case's identity,
/// kind, and outcome". The executable cases are given to the executor
/// once, as `module.path::name` in source order, with the surviving
/// source analysed; what it says of each is that case's outcome, and
/// one it says nothing of is not run.
#[test]
fn executable_cases_are_run_by_the_executor() {
    let mut executor = Scripted::saying(vec![
        Outcome::Passed,
        Outcome::FailedRun("the assertion does not hold".to_string()),
    ]);
    let ran = run_on(
        &[("run.hgl", TO_RUN)],
        &Selection::default(),
        Some(&mut executor),
    );
    assert_eq!(
        executor.asked,
        [[
            "examples.runs::first",
            "examples.runs::second",
            "examples.runs::third"
        ]]
    );
    assert!(
        executor.modules[0].contains(&"examples.runs".to_string()),
        "the program given is the surviving source's"
    );
    assert_eq!(
        ran.cases,
        [
            "passed rejection run.hgl:3 const fn bad_escape",
            "passed executable examples.runs::first",
            "failed executable examples.runs::second",
            "  said the assertion does not hold",
            "not-run executable examples.runs::third",
            "  said the target gave it no outcome",
        ]
    );
    assert!(!ran.report.succeeded());

    // Every case passes: the run succeeds.
    let mut executor = Scripted::saying(vec![Outcome::Passed; 3]);
    let ran = run_on(
        &[("run.hgl", TO_RUN)],
        &Selection::default(),
        Some(&mut executor),
    );
    assert!(ran.report.succeeded());
    assert_eq!(
        ran.report
            .count(CaseKind::Executable, |outcome| *outcome == Outcome::Passed),
        3
    );

    // TST-14: a selector names the tests to run, and the executor is
    // asked for those alone.
    let mut executor = Scripted::saying(vec![Outcome::Passed]);
    let selection = Selection {
        tests: vec!["second".to_string()],
        ..Selection::default()
    };
    let ran = run_on(&[("run.hgl", TO_RUN)], &selection, Some(&mut executor));
    assert_eq!(executor.asked, [["examples.runs::second"]]);
    assert!(ran.report.succeeded());
}

/// TST-14: "Invalid metadata, ambiguous boundaries, or surviving-source
/// errors prevent execution." A run that is stopped asks the executor
/// for nothing; nor does a rejection-only run, or one with no test.
#[test]
fn a_stopped_run_executes_nothing() {
    let mut executor = Scripted::saying(vec![Outcome::Passed]);
    let ran = run_on(
        &[(
            "stopped.hgl",
            concat!(
                "module examples.stopped\n",
                "const fn wrong() -> i64 => true\n",
                "test first { assert true }\n",
            ),
        )],
        &Selection::default(),
        Some(&mut executor),
    );
    assert!(ran.report.prevented());
    assert_eq!(executor.asked, Vec::<Vec<String>>::new());
    assert_eq!(ran.cases, Vec::<String>::new());

    let mut executor = Scripted::saying(vec![Outcome::Passed]);
    let selection = Selection {
        rejections_only: true,
        ..Selection::default()
    };
    let ran = run_on(&[("run.hgl", TO_RUN)], &selection, Some(&mut executor));
    assert_eq!(executor.asked, Vec::<Vec<String>>::new());
    assert!(ran.report.succeeded());

    let mut executor = Scripted::saying(vec![Outcome::Passed]);
    let ran = run_on(
        &[("none.hgl", "module examples.none\n")],
        &Selection::default(),
        Some(&mut executor),
    );
    assert_eq!(executor.asked, Vec::<Vec<String>>::new());
    assert!(ran.report.succeeded());
}

// ---- TST-12 and TST-13: text blocks, comments and cut-short items ----

/// TST-13: an error whose first character or EOF position is inside a
/// text block (LEX-25), on a line after the one it begins on, is
/// matched at the line the block begins on. Covers all four layouts of
/// hgl_core#449 and an unclosed text block at EOF.
#[test]
fn an_error_inside_a_text_block_is_matched_at_its_opening_line() {
    let ran = run_all(&[(
        "blocks.hgl",
        concat!(
            "module examples.blocks\n",
            // 1. Line indented less than the closing delimiter (hgl_spec#445).
            "# expect-error(parse, \"string.malformed_text_block\")\n",
            "const UNDER_INDENTED: str = \"\"\"\n",
            "    first\n",
            "  under\n",
            "    \"\"\"\n",
            "\n",
            // 2. Closing `"""` after other text on its line (hgl_core#449).
            "# expect-error(parse, \"string.malformed_text_block\")\n",
            "const TEXT_BEFORE_CLOSER: str = \"\"\"\n",
            "    first\n",
            "    text \"\"\"\n",
            "\n",
            // 3. Backslash before a line break inside a text block (hgl_core#449).
            "# expect-error(parse, \"string.unknown_escape\")\n",
            "const BACKSLASH_BREAK: str = \"\"\"\n",
            "    first\\\n",
            "    second\n",
            "    \"\"\"\n",
            "\n",
            // 4. Unknown escape on an inner line (hgl_core#449).
            "# expect-error(parse, \"string.unknown_escape\")\n",
            "const INNER_ESCAPE: str = \"\"\"\n",
            "    first\n",
            "    \\q\n",
            "    \"\"\"\n",
            "\n",
            // 5. Text block inside a function body: matched at the
            // opening `"""` line, not the declaration line.
            "const fn next_line() -> str {\n",
            "    # expect-error(parse, \"string.malformed_text_block\")\n",
            "    return \"\"\"\n",
            "        first\n",
            "      under\n",
            "        \"\"\"\n",
            "}\n",
            "\n",
            // 6. Wrong line: annotating `const fn` when `"""` opens below fails.
            "# expect-error(parse, \"string.malformed_text_block\")\n",
            "const fn wrong_line() -> str {\n",
            "    return \"\"\"\n",
            "        first\n",
            "      under\n",
            "        \"\"\"\n",
            "}\n",
        ),
    )]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "passed rejection blocks.hgl:3 const UNDER_INDENTED",
            "passed rejection blocks.hgl:9 const TEXT_BEFORE_CLOSER",
            "passed rejection blocks.hgl:14 const BACKSLASH_BREAK",
            "passed rejection blocks.hgl:20 const INNER_ESCAPE",
            "passed rejection blocks.hgl:25 const fn next_line",
            "failed rejection blocks.hgl:34 const fn wrong_line",
            "  missing parse/string.malformed_text_block blocks.hgl:34",
            "  unexpected parse/string.malformed_text_block blocks.hgl:37:1",
        ]
    );

    // Unclosed text block inside an open function, with a trailing line
    // break: EOF is inside the unclosed block, so both `string.unclosed`
    // and the missing `}` at EOF match at the block's opening line.
    let ran = run_all(&[(
        "unclosed.hgl",
        concat!(
            "module examples.unclosed\n",
            "fn open() {\n",
            "    # expect-error(parse, \"string.unclosed\")\n",
            "    # expect-error(parse, \"syntax.expected_token\")\n",
            "    let text = \"\"\"\n",
            "        never closed\n",
        ),
    )]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(ran.cases, ["passed rejection unclosed.hgl:2 fn open"]);
}

/// TST-12 and TST-13: an unclosed comment at the end of a cut-short
/// item matches its EOF error at the comment's opening line, with or
/// without a final line break, and when the comment stands on a line of
/// its own under the item; a comment after a whole item stays the
/// surviving source's error.
#[test]
fn an_unclosed_comment_matches_its_eof_error_at_its_opening_line() {
    // With and without a final line break (hgl_spec#445).
    for ending in ["\n", ""] {
        let text = format!(
            concat!(
                "module m\n",
                "# expect-error(parse, \"comment.unclosed\")\n",
                "# expect-error(parse, \"syntax.expected_token\")\n",
                "fn open() {{ /* never closed{ending}"
            ),
            ending = ending
        );
        let ran = run_cases(&text);
        assert_eq!(ran.stopped, NONE, "{ending:?}");
        assert_eq!(
            ran.cases,
            ["passed rejection cases.hgl:4 fn open"],
            "{ending:?}"
        );
    }

    // Comment on a line of its own under a cut-short item: TST-12 gives
    // the lines between the item's own and the file's last line to the
    // item, with or without a final line break or inner comment lines.
    for tail in [
        "/* never closed",
        "/* never closed\n",
        "/* never closed\nstill open\n",
    ] {
        let text = format!(
            concat!(
                "module m\n",
                "fn open() {{\n",
                "    # expect-error(parse, \"comment.unclosed\")\n",
                "    # expect-error(parse, \"syntax.expected_token\")\n",
                "    {tail}"
            ),
            tail = tail
        );
        let ran = run_cases(&text);
        assert_eq!(ran.stopped, NONE, "{tail:?}");
        assert_eq!(
            ran.cases,
            ["passed rejection cases.hgl:2 fn open"],
            "{tail:?}"
        );
    }

    // TST-13: a comment after a whole item, closed or not, is not inside
    // the item and stays the surviving source's error.
    let ran = run_cases(concat!(
        "module m\n",
        "# expect-error(parse, \"comment.unclosed\")\n",
        "const A: i64 = 1 /* never closed\n",
    ));
    assert_eq!(ran.stopped, ["cases.hgl:3:18 parse/comment.unclosed"]);
    assert_eq!(ran.cases, NONE);

    // A closed multi-line comment at EOF does not contain EOF: the
    // missing `}` is matched at EOF's own line (line 3), not the
    // comment's opening line (line 2).
    let ran = run_cases(concat!(
        "module m\n",
        "# expect-error(parse, \"syntax.expected_token\")\n",
        "fn open() { /* closed\n",
        "*/",
    ));
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "failed rejection cases.hgl:3 fn open",
            "  missing parse/syntax.expected_token cases.hgl:3",
            "  unexpected parse/syntax.expected_token cases.hgl:4:3",
        ]
    );
}

/// TST-12 and TST-13: a declaration's documentation comment redirects
/// annotations when only spaces, tabs or comments precede it on its
/// line, and any error inside that comment matches at the declaration's
/// line. A documentation comment after a token on its line moves none.
#[test]
fn an_error_in_a_declarations_documentation_comment_matches_at_the_declaration() {
    let ran = run_all(&[(
        "docs.hgl",
        concat!(
            "module examples.docs\n",
            // Round 5 illustration (hgl_spec#445): `/* note */ /** ...`
            // with `doc.unknown_key`.
            "# expect-error(name, \"doc.unknown_key\")\n",
            "/* note */ /** Summary.\n",
            "Args:\n",
            "    typo: Input.\n",
            "*/\n",
            "fn f(value: i64) -> i64 => value\n",
            "\n",
            // Same layout with `constant.failure` in the declaration.
            "# expect-error(type, \"constant.failure\")\n",
            "/* note */ /** Summary. */\n",
            "export const ZERO: i64 = 7 // 0\n",
            "\n",
            // `doc.unknown_key` with the comment alone on its lines.
            "# expect-error(name, \"doc.unknown_key\")\n",
            "/** Summary.\n",
            "Args:\n",
            "    wrong: Input.\n",
            "*/\n",
            "fn g(value: i64) -> i64 => value\n",
            "\n",
            // Multiple comments before the documentation comment.
            "# expect-error(type, \"constant.failure\")\n",
            "/**/ /* first */ /** Summary. */\n",
            "export const ONE: i64 = 7 // 0\n",
            "\n",
            // Documented-constant illustration of tests-and-eval.md.
            "# expect-error(type, \"constant.failure\")\n",
            "/** A constant whose division has a zero divisor. */\n",
            "export const TWO: i64 = 7 // 0\n",
        ),
    )]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "passed rejection docs.hgl:7 fn f",
            "passed rejection docs.hgl:11 const ZERO",
            "passed rejection docs.hgl:18 fn g",
            "passed rejection docs.hgl:22 const ONE",
            "passed rejection docs.hgl:26 const TWO",
        ]
    );

    // A documentation comment that begins after a token on its line
    // moves no annotation, and the two declarations share that line so
    // neither owns a case (hgl_spec#445).
    let ran = run_all(&[(
        "shared.hgl",
        concat!(
            "module examples.shared\n",
            "# expect-error(type, \"constant.failure\")\n",
            "export const A: i64 = 7 // 0 /** Summary of B. */\n",
            "export const B: i64 = 1\n",
        ),
    )]);
    assert_eq!(
        ran.stopped,
        [
            "shared.hgl:2:1 this `expect-error` annotation applies to a line of no import, \
             declaration or named test (TST-12)",
            "shared.hgl:3:23 type/constant.failure",
        ]
    );
    assert_eq!(ran.cases, NONE);
}

// ---- TST-18 to TST-21: a file as an owner ----

/// TST-18, TST-20 and TST-21: an annotation that applies to a file's
/// `module` line makes that whole file the owner of one rejection case,
/// left out of the surviving module and checked alongside it, with
/// duplicate-file errors reported once in the owner's file regardless
/// of path order.
#[test]
fn an_annotated_module_line_owns_its_file() {
    let surviving_part = concat!(
        "module examples.shared_part part curves\n",
        "\n",
        "export const FLAT: f64 = 0.0\n",
    );
    let annotated_part = concat!(
        "# expect-error(module, \"module.duplicate_part\")\n",
        "module examples.shared_part part curves\n",
        "\n",
        "export const STEEP: f64 = 1.0\n",
    );

    // Annotated file sorts last: passes.
    let ran = run_all(&[("a.hgl", surviving_part), ("b.hgl", annotated_part)]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        ["passed rejection b.hgl:2 module examples.shared_part part curves"]
    );

    // Annotated file sorts first: still passes, duplicate reported in
    // the owner's file (TST-20).
    let ran = run_all(&[("a.hgl", annotated_part), ("b.hgl", surviving_part)]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        ["passed rejection a.hgl:2 module examples.shared_part part curves"]
    );

    // Both files annotated: neither survives, so each checked alone
    // reports no duplicate and both fail (hgl_spec#446 illustration).
    let ran = run_all(&[("a.hgl", annotated_part), ("b.hgl", annotated_part)]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "failed rejection a.hgl:2 module examples.shared_part part curves",
            "  missing module/module.duplicate_part a.hgl:2",
            "failed rejection b.hgl:2 module examples.shared_part part curves",
            "  missing module/module.duplicate_part b.hgl:2",
        ]
    );

    // Three files with one part name and no annotation: two errors, in
    // the second and third files, as before (TST-20 changes nothing
    // when no file owns a case).
    let ran = run_all(&[
        ("a.hgl", surviving_part),
        (
            "b.hgl",
            "module examples.shared_part part curves\nexport const MID: f64 = 0.5\n",
        ),
        (
            "c.hgl",
            "module examples.shared_part part curves\nexport const STEEP: f64 = 1.0\n",
        ),
    ]);
    assert_eq!(
        ran.stopped,
        [
            "b.hgl:1:34 module/module.duplicate_part",
            "c.hgl:1:34 module/module.duplicate_part",
        ]
    );
    assert_eq!(ran.cases, NONE);

    // Second unnamed file, annotation before its documentation comment
    // (TST-12, TST-18, TST-20, TST-21): passes in either path order,
    // with the `module` line (line 3) as owner-start line.
    let unnamed_surviving = "module examples.unnamed\nexport const A: i64 = 1\n";
    let unnamed_documented = concat!(
        "# expect-error(module, \"module.duplicate_unnamed\")\n",
        "/** The second unnamed file. */\n",
        "module examples.unnamed\n",
        "export const B: i64 = 2\n",
    );
    for (files, expected_id) in [
        (
            [("a.hgl", unnamed_documented), ("b.hgl", unnamed_surviving)],
            "a.hgl:3 module examples.unnamed",
        ),
        (
            [("a.hgl", unnamed_surviving), ("b.hgl", unnamed_documented)],
            "b.hgl:3 module examples.unnamed",
        ),
    ] {
        let ran = run_all(&files);
        assert_eq!(ran.stopped, NONE);
        assert_eq!(ran.cases, [format!("passed rejection {expected_id}")]);
    }

    // TST-18: every annotation and every lexical or syntax error in an
    // owned file belongs to that one case, including an EOF error where
    // an unnamed context ends the file (hgl_spec#446 round 5).
    let open_context_dup = concat!(
        "# expect-error(module, \"module.duplicate_part\")\n",
        "module examples.shared_part part curves\n",
        "\n",
        "export const STEEP: f64 = 1.0\n",
        "# expect-error(parse, \"syntax.expected_token\")\n",
        "test {",
    );
    let ran = run_all(&[("a.hgl", surviving_part), ("b.hgl", open_context_dup)]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        ["passed rejection b.hgl:2 module examples.shared_part part curves"]
    );

    // TST-18: no item of an owned file owns a case of its own, and
    // named tests inside an owned file are left out of executable cases.
    let with_inner = concat!(
        "# expect-error(module, \"module.duplicate_part\")\n",
        "module examples.shared_part part curves\n",
        "# expect-error(parse, \"string.unknown_escape\")\n",
        "const fn bad() -> str => \"a\\q\"\n",
        "test inside_owned { assert true }\n",
    );
    let ran = run_all(&[("a.hgl", surviving_part), ("b.hgl", with_inner)]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        ["passed rejection b.hgl:2 module examples.shared_part part curves"]
    );
    // TST-13, SDOC-1: a detached documentation comment at the top of an
    // owned file is NOT attached to the `SourceFile` root or to `module`:
    // its `doc.unattached` stays at line 1 and must not match an
    // annotation on the `module` line (line 3).
    let ran = run_all(&[(
        "detached.hgl",
        concat!(
            "/** Detached. */\n",
            "# expect-error(parse, \"doc.unattached\")\n",
            "module m\n",
        ),
    )]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "failed rejection detached.hgl:3 module m",
            "  missing parse/doc.unattached detached.hgl:3",
            "  unexpected parse/doc.unattached detached.hgl:1:1",
        ]
    );
}

/// TST-19 and TST-20: an `application` line is a module line in TST-12
/// and TST-18, and a colliding owned file reports `application.duplicate_path`
/// once in the owner's file and in no surviving file.
#[test]
fn an_annotated_application_line_owns_its_file() {
    // Application with no `run` statement, annotated (TST-19).
    let ran = run_all(&[(
        "empty.hgl",
        concat!(
            "# expect-error(module, \"application.run_count\")\n",
            "application examples.empty\n",
            "fn helper() -> i64 => 1\n",
        ),
    )]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        ["passed rejection empty.hgl:2 application examples.empty"]
    );

    // Round 5 illustration (hgl_spec#446): annotated `application p`
    // beside surviving two-part module `p` reports one error at the
    // application's path, whichever path sorts first or last.
    let part_a = "module examples.two_parts part a\nexport const A: i64 = 1\n";
    let part_b = "module examples.two_parts part b\nexport const B: i64 = 2\n";
    let plain_app = concat!(
        "application examples.two_parts\n",
        "fn started() -> i64 => 1\n",
        "run started()\n",
    );
    let annotated_app =
        format!("# expect-error(module, \"application.duplicate_path\")\n{plain_app}");

    // Without annotation: two `application.duplicate_path` errors, one
    // in each module file, whether the application's path sorts first
    // or last (unchanged when no file owns a case).
    for files in [
        [("a.hgl", plain_app), ("b.hgl", part_a), ("c.hgl", part_b)],
        [("a.hgl", part_a), ("b.hgl", part_b), ("c.hgl", plain_app)],
    ] {
        let ran = run_all(&files);
        assert_eq!(ran.stopped.len(), 2, "{:?}", ran.stopped);
        assert!(
            ran.stopped
                .iter()
                .all(|line| line.ends_with("module/application.duplicate_path")),
            "{:?}",
            ran.stopped
        );
        assert_eq!(ran.cases, NONE);
    }

    // With annotation: passes with one error at the application's path
    // and none in either surviving module file (TST-19, TST-20).
    for (files, expected_id) in [
        (
            [
                ("a.hgl", annotated_app.as_str()),
                ("b.hgl", part_a),
                ("c.hgl", part_b),
            ],
            "a.hgl:2 application examples.two_parts",
        ),
        (
            [
                ("a.hgl", part_a),
                ("b.hgl", part_b),
                ("c.hgl", annotated_app.as_str()),
            ],
            "c.hgl:2 application examples.two_parts",
        ),
    ] {
        let ran = run_all(&files);
        assert_eq!(ran.stopped, NONE);
        assert_eq!(ran.cases, [format!("passed rejection {expected_id}")]);
    }

    // SDOC-1, TST-12, TST-19: a comment between the annotation and the
    // application header keeps the whole file as the rejection owner.
    let documented_app = format!(
        "# expect-error(module, \"application.duplicate_path\")\n/** Runs once. */\n{plain_app}"
    );
    let ran = run_all(&[
        ("a.hgl", &documented_app),
        ("b.hgl", part_a),
        ("c.hgl", part_b),
    ]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        ["passed rejection a.hgl:3 application examples.two_parts"]
    );

    // TST-18, TST-20: a colliding application owner is still checked
    // for its own UNIT-14 `application.run_count` and declarations.
    let empty_colliding_both = concat!(
        "# expect-error(module, \"application.duplicate_path\")\n",
        "# expect-error(module, \"application.run_count\")\n",
        "application examples.two_parts\n",
    );
    let ran = run_all(&[
        ("a.hgl", empty_colliding_both),
        ("b.hgl", part_a),
        ("c.hgl", part_b),
    ]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        ["passed rejection a.hgl:3 application examples.two_parts"]
    );
    let empty_colliding_only_dup = concat!(
        "# expect-error(module, \"application.duplicate_path\")\n",
        "application examples.two_parts\n",
    );
    let ran = run_all(&[
        ("a.hgl", empty_colliding_only_dup),
        ("b.hgl", part_a),
        ("c.hgl", part_b),
    ]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "failed rejection a.hgl:2 application examples.two_parts",
            "  unexpected module/application.run_count a.hgl:2:13",
        ]
    );

    // UNIT-3, GEN-4, TST-13, TST-20: a colliding `application core`
    // is a distinct unit from surviving `module core`, so it cannot
    // call a private operator of `core` through its symbol.
    let core_private_not = "module core\noperator not_(value: bool) -> bool\n";
    let app_calling_private_not = concat!(
        "# expect-error(module, \"application.duplicate_path\")\n",
        "# expect-error(module, \"application.run_count\")\n",
        "application core\n",
        "const fn one() -> bool => !true\n",
    );
    let ran = run_all(&[
        ("core.hgl", core_private_not),
        ("app.hgl", app_calling_private_not),
    ]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "failed rejection app.hgl:3 application core",
            "  unexpected operator/operator.no_candidate app.hgl:4:27",
        ]
    );
    let app_expecting_all_three = concat!(
        "# expect-error(module, \"application.duplicate_path\")\n",
        "# expect-error(module, \"application.run_count\")\n",
        "application core\n",
        "# expect-error(operator, \"operator.no_candidate\")\n",
        "const fn one() -> bool => !true\n",
    );
    let ran = run_all(&[
        ("core.hgl", core_private_not),
        ("app.hgl", app_expecting_all_three),
    ]);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(ran.cases, ["passed rejection app.hgl:3 application core"]);

    // Annotated `module` file beside a surviving `application` of the
    // same path: one error at the module's path (TST-20).
    let annotated_mod = concat!(
        "# expect-error(module, \"application.duplicate_path\")\n",
        "module examples.two_parts\n",
        "export const X: i64 = 1\n",
    );
    for (files, expected_id) in [
        (
            [("a.hgl", annotated_mod), ("b.hgl", plain_app)],
            "a.hgl:2 module examples.two_parts",
        ),
        (
            [("a.hgl", plain_app), ("b.hgl", annotated_mod)],
            "b.hgl:2 module examples.two_parts",
        ),
    ] {
        let ran = run_all(&files);
        assert_eq!(ran.stopped, NONE);
        assert_eq!(ran.cases, [format!("passed rejection {expected_id}")]);
    }
}

/// TST-14, TST-21: a file-owned case runs under named selectors,
/// `--rejections-only`, and `--integration-only`. It carries file and
/// module-line identity.
#[test]
fn a_file_owned_case_is_declaration_owned() {
    let files = [
        (
            "base.hgl",
            concat!(
                "module examples.shared part curves\n",
                "export const FLAT: f64 = 0.0\n",
                "test keep { assert true }\n",
                "integration_test live { assert true }\n",
            ),
        ),
        (
            "dup.hgl",
            concat!(
                "# expect-error(module, \"module.duplicate_part\")\n",
                "module examples.shared part curves\n",
                "export const STEEP: f64 = 1.0\n",
            ),
        ),
    ];

    // Named selector still runs the declaration-owned file case.
    let by_name = Selection {
        tests: vec!["keep".to_string()],
        ..Selection::default()
    };
    let ran = run_selected(&files, &by_name);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "passed rejection dup.hgl:2 module examples.shared part curves",
            "not-run executable examples.shared::keep",
        ]
    );

    // `--rejections-only` runs it and succeeds.
    let rejections = Selection {
        rejections_only: true,
        ..Selection::default()
    };
    let ran = run_selected(&files, &rejections);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        ["passed rejection dup.hgl:2 module examples.shared part curves"]
    );
    assert!(ran.report.succeeded());

    // A file-owned case is declaration-owned and runs with integration-only (TST-14).
    let integration_only = Selection {
        integration_only: true,
        ..Selection::default()
    };
    let ran = run_selected(&files, &integration_only);
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "passed rejection dup.hgl:2 module examples.shared part curves",
            "not-run executable examples.shared::live",
        ]
    );
}

/// TST-12, TST-13: an interface, an adaptor and a test that holds one
/// and its `bind` each own a case (SVC-2, SVC-10, SVC-11). Left out, the
/// construct is no part of the surviving source, so what is reported of
/// it stops nothing; put back, the test is one case with the report it
/// expects.
#[test]
fn a_services_construct_owns_a_case() {
    let ran = run_cases(concat!(
        "module examples.services\n",
        "# expect-error(parse, \"syntax.expected_token\")\n",
        "export feed ticks( -> i64\n",
        "\n",
        "const fn one() -> i64 => 1\n",
        "\n",
        "test stubbed {\n",
        "    adaptor echo serves other {\n",
        "        other = 1\n",
        "    }\n",
        "    bind echo\n",
        "    # expect-error(parse, \"string.unknown_escape\")\n",
        "    assert \"a\\q\" == \"a\"\n",
        "}\n",
    ));
    assert_eq!(ran.stopped, NONE);
    assert_eq!(
        ran.cases,
        [
            "passed rejection cases.hgl:3 feed ticks",
            "passed rejection examples.services::stubbed",
        ]
    );
}

// ---- FN-20: the code of a call an `expect` rejects ----

/// TST-12: "with the category `constraint` it may also be any accepted code
/// of the module (ERR-16), the code of a call that an `expect` rejects where
/// it is compiled (FN-20)": one of its `errors` block, or an execution code.
#[test]
fn a_call_an_expect_rejects_is_a_case() {
    let ran = run_cases(concat!(
        "module examples.expected\n",
        "errors { \"order.floor\" }\n",
        "const fn floor(n: i64) -> i64\n",
        "    expect n != 0 raises \"numeric.out_of_range\"\n",
        "    expect n > 0 raises \"order.floor\"\n",
        "=> n\n",
        "# expect-error(constraint, \"order.floor\")\n",
        "const fn below() -> i64 => floor(-1)\n",
        "# expect-error(constraint, \"numeric.out_of_range\")\n",
        "const fn zero() -> i64 => floor(0)\n",
        "# expect-error(constraint, \"order.floor\")\n",
        "const fn fine() -> i64 => floor(1)\n",
        "test within {\n",
        "    # expect-error(constraint, \"order.floor\")\n",
        "    assert floor(-2) == 1\n",
        "}\n",
    ));
    let outcomes: Vec<_> = ran
        .report
        .cases
        .iter()
        .map(|case| case.outcome == Outcome::Passed)
        .collect();
    assert_eq!(outcomes, [true, true, false, true], "{:?}", ran.report);
}

/// TST-12, TST-14: a code the module does not accept, or an accepted one
/// under another category, is invalid metadata and stops the run.
#[test]
fn a_code_the_module_does_not_accept_is_invalid() {
    for annotation in ["constraint, \"order.other\"", "type, \"order.floor\""] {
        let ran = run_cases(&format!(
            "module examples.expected\nerrors {{ \"order.floor\" }}\n\
             # expect-error({annotation})\nconst fn one() -> i64 => 1\n"
        ));
        assert!(ran.report.cases.is_empty(), "{annotation}");
        let [problem] = &ran.report.problems[..] else {
            panic!("{annotation}: {:?}", ran.report.problems);
        };
        assert!(
            problem
                .message
                .starts_with("invalid `expect-error` annotation"),
            "{}",
            problem.message
        );
    }
}

/// TST-12, TST-18: a file that owns its case is held to its own module, with
/// the `errors` block it brings; a code that lacks is invalid metadata, which
/// stops the other files' cases too (TST-14).
#[test]
fn a_file_owner_is_held_to_its_own_codes() {
    let whole = |code: &str| {
        format!(
            "# expect-error(module, \"import.unknown_module\")\nmodule examples.whole\n\
             errors {{ \"order.floor\" }}\nuse examples.missing::{{thing}}\n\
             const fn floor(n: i64) -> i64\n    expect n > 0 raises \"order.floor\"\n=> n\n\
             # expect-error(constraint, \"{code}\")\nconst fn low() -> i64 => floor(0)\n"
        )
    };
    let other = "module examples.other\ntest runs { assert true }\n";
    let invalid = run_all(&[("whole.hgl", &whole("order.other")), ("other.hgl", other)]);
    assert!(invalid.report.cases.is_empty(), "{:?}", invalid.report);
    let [problem] = &invalid.report.problems[..] else {
        panic!("{:?}", invalid.report.problems);
    };
    assert!(
        problem.message.contains("`order.other` is no code"),
        "{}",
        problem.message
    );
    let valid = run_all(&[("whole.hgl", &whole("order.floor")), ("other.hgl", other)]);
    assert_eq!(valid.report.problems, []);
    assert_eq!(valid.report.cases.len(), 2, "{:?}", valid.report);
}
