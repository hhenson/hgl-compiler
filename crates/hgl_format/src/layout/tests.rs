//! What the pairs of files in `tests/layout/` do not show: the rules for
//! single tokens, line breaks and comments in odd places.

use hgl_diagnostics::{Diagnostics, render};
use hgl_parser::Limits;
use hgl_source::SourceMap;

use crate::{Options, Outcome, format};

/// `text` formatted, which must stay as it is when formatted again.
fn formatted(text: &str) -> String {
    let once = |text: &str| {
        let mut sources = SourceMap::new();
        let file = sources.add("test.hgl", text).unwrap();
        let mut diagnostics = Diagnostics::new();
        let limits = Limits::default();
        match format(&sources, file, Options::default(), limits, &mut diagnostics) {
            Ok(Outcome::Unchanged) => text.to_string(),
            Ok(Outcome::Changed(result)) => result,
            other => panic!("{other:?}\n{}", render::to_string(&sources, &diagnostics)),
        }
    };
    let result = once(text);
    assert_eq!(once(&result), result, "a second run");
    result
}

#[test]
fn spaces_stand_between_tokens_by_what_they_mean() {
    let source = "module m\n\
        struct  A<T>:B{x:list< i64 >=[1,2]}\n\
        const fn f<T>( a :T,b : i64=- 1 )->i64=>a[ 1 : b+1 ]*-b\n\
        const fn g(a: i64) -> bool {return(a<1)&&! (a>=2)}\n";
    // `>=` closes nothing (LEX-17), so the default is written apart.
    let source = source.replace(">=[", "> =[");
    assert_eq!(
        formatted(&source),
        "module m\n\
         struct A<T> : B { x: list<i64> = [1, 2] }\n\
         const fn f<T>(a: T, b: i64 = -1) -> i64 => a[1:b + 1] * -b\n\
         const fn g(a: i64) -> bool { return (a < 1) && !(a >= 2) }\n"
    );
}

#[test]
fn blank_lines_go_from_the_ends_of_a_block_and_are_one_at_most() {
    let source = "\n\nmodule m\n\n\n\nconst fn f() -> i64 {\n\n\
        let a = 1\n\n\n\nreturn a\n\n}\n\n\n";
    assert_eq!(
        formatted(source),
        "module m\n\nconst fn f() -> i64 {\n    let a = 1\n\n    return a\n}\n"
    );
}

#[test]
fn a_blank_line_separates_definitions_but_not_imports() {
    // SDOC-5. The comment stays with what it stands above.
    let source = "module m\nuse a.b as b\n\nuse a.c as c\n\
        const fn f() -> i64 {\nreturn 1\n}\n# g\nconst fn g() -> i64 => 1\n\
        /** Two. */\nconst fn h() -> i64 => 2\nconst A: i64 = 1\n";
    assert_eq!(
        formatted(source),
        "module m\nuse a.b as b\nuse a.c as c\n\
         const fn f() -> i64 {\n    return 1\n}\n\n# g\nconst fn g() -> i64 => 1\n\n\
         /** Two. */\nconst fn h() -> i64 => 2\n\nconst A: i64 = 1\n"
    );
}

#[test]
fn short_definitions_stand_as_the_author_wrote_them() {
    let source = "module m\n\nconst A: i64 = 1\nconst fn f() -> i64 => 1\n\n\
        const fn g() -> i64 => 2\n# h\nconst fn h() -> i64 => 3\n";
    assert_eq!(formatted(source), source);
}

#[test]
fn the_statements_of_an_application_stand_together() {
    let source = "application a.b\n\nuse a.c as c\n\nbind c::d\n\nrun c::e()\n";
    assert_eq!(
        formatted(source),
        "application a.b\n\nuse a.c as c\n\nbind c::d\nrun c::e()\n"
    );
}

#[test]
fn comments_keep_their_text_and_line() {
    let source = "module m\n\nconst fn f() -> i64 {\n  let a=1# one  \n\
        let/* x */b=2\n      # last\t\n}\n";
    assert_eq!(
        formatted(source),
        "module m\n\nconst fn f() -> i64 {\n    let a = 1  # one  \n\
         \x20   let /* x */ b = 2\n    # last\t\n}\n"
    );
}

#[test]
fn an_added_break_takes_the_form_of_one_inside_a_comment() {
    let source = "/* a\r\nb */\nmodule m\n\nconst fn f() -> i64 {\nreturn 1\n}\nconst A: i64 = 1\n";
    assert_eq!(
        formatted(source),
        "/* a\r\nb */\nmodule m\n\nconst fn f() -> i64 {\n    return 1\n}\n\r\nconst A: i64 = 1\n"
    );
}

#[test]
fn a_blank_line_between_two_forms_of_break_stays() {
    let source = "module m\r \nconst A: i64 = 1\n";
    assert_eq!(formatted(source), source);
}

#[test]
fn the_end_of_the_file_below_an_annotation_stays() {
    // TST-12: no line follows, the last one does, or another.
    let source = "module m\n\nconst A: i64 = 1\n# expect-error(name, \"a.b\")";
    for end in ["", "\n", "\n\n"] {
        let source = format!("{source}{end}");
        assert_eq!(formatted(&source), source);
    }
    assert_eq!(
        formatted(&format!("{source}\n\n\n")),
        format!("{source}\n\n")
    );
}

#[test]
fn a_comment_with_two_hashes_is_no_annotation() {
    let source = "module m\n\ntest t {\n    assert true\n    ## expect-error(name, \"a.b\")\n\n}\n";
    assert_eq!(formatted(source), source.replace("\n\n}", "\n}"));
}

#[test]
fn an_annotation_names_the_same_line() {
    // TST-12: the first names a blank line, the second a definition.
    let blank = "module m\n\ntest t {\n    assert true\n    # expect-error(name, \"a.b\")\n\n}\n";
    assert_eq!(formatted(blank), blank);
    let source = "module m\nconst fn f() -> i64 {\nreturn 1\n}\n\
        # expect-error(name, \"a.b\")\nconst A: i64 = 1\n";
    assert_eq!(
        formatted(source),
        "module m\nconst fn f() -> i64 {\n    return 1\n}\n\n\
         # expect-error(name, \"a.b\")\nconst A: i64 = 1\n"
    );
}

#[test]
fn a_constructor_that_may_compare_keeps_its_spacing() {
    // GEN-14: `h(a<b, c>(d))` has one argument or two.
    let source = "module m\n\nconst fn f(d: i64) -> i64 => h(a<b,c>(d),  1)\n";
    assert_eq!(
        formatted(source),
        "module m\n\nconst fn f(d: i64) -> i64 => h(a<b,c>(d), 1)\n"
    );
}

#[test]
fn a_blank_line_between_two_items_of_a_list_stays() {
    let source = "module m\n\nconst A: list<i64> = [\n\n\n1,\n\n2\n\n]\n";
    assert_eq!(
        formatted(source),
        "module m\n\nconst A: list<i64> = [\n    1,\n\n    2,\n]\n"
    );
}

#[test]
fn a_line_break_keeps_its_form() {
    // SDOC-5, LEX-15. A break that is added takes the first's form, and the
    // others keep theirs. A continuation goes, and its break with it (LEX-26).
    let source =
        "module m\r\nconst A: i64 = 1 + \\ \n2\nconst fn f() -> i64 { let a = 1\nreturn a }";
    assert_eq!(
        formatted(source),
        "module m\r\nconst A: i64 = 1 + 2\n\r\nconst fn f() -> i64 {\r\n    \
         let a = 1\n    return a\r\n}\r\n"
    );
}

#[test]
fn an_added_line_feed_joins_no_carriage_return() {
    let source = "module m\n\nconst A: i64 = 1\r/** B. */\rconst B: i64 = 1\r";
    assert_eq!(
        formatted(source),
        "module m\n\nconst A: i64 = 1\n\r/** B. */\rconst B: i64 = 1\r"
    );
}

#[test]
fn a_comment_goes_with_the_token_it_stands_beside() {
    let source = "module m\n\nconst fn f(a: i64) -> i64 {\n\
        let b = g(a # one\n, 2 /* two */, /* three */ 3 /* four */)\n\
        let c = [ # five\n1\n# six\n]\n\
        let d = # seven\n2\nreturn b /* eight */ # nine\n}\n";
    assert_eq!(
        formatted(source),
        "module m\n\nconst fn f(a: i64) -> i64 {\n\
         \x20   let b = g(\n        a  # one\n        ,\n        2 /* two */,\n\
         \x20       /* three */ 3,  /* four */\n    )\n\
         \x20   let c = [  # five\n        1,\n        # six\n    ]\n\
         \x20   let d =  # seven\n        2\n    return b  /* eight */ # nine\n}\n"
    );
}

#[test]
fn a_statement_with_an_annotation_inside_keeps_its_lines() {
    // TST-12: the annotation names what stands on the line below it.
    let source = "module m\n\ntest t {\n    g(1,\n        # expect-error(name, \"a.b\")\n        \
        a,  b)\n    h( 1 )\n}\n";
    assert_eq!(formatted(source), source.replace("h( 1 )", "h(1)"));
    // One in the block of a statement is its own affair.
    let source = "module m\n\ntest t {\n    for a in [1,2] {\n        \
        # expect-error(name, \"a.b\")\n        g( a )\n    }\n}\n";
    assert_eq!(formatted(source), source.replace("[1,2]", "[1, 2]"));
}

#[test]
fn an_annotation_above_a_documentation_comment_names_the_declaration() {
    // TST-12.
    let source = "module m\n\n# expect-error(name, \"a.b\")\n/** F. */\n\
        const fn f( a: i64 ) -> i64 {\n    return  a\n}\n";
    assert_eq!(formatted(source), source.replace("return  a", "return a"));
}

#[test]
fn a_text_block_moves_with_its_line() {
    // LEX-25: the value is the same. A line that is not indented enough to
    // move by itself keeps all of them.
    let source = "module m\n\nconst fn f() -> str {\n            return \"\"\"\n            \
        a\n\n              b\n            \"\"\"\n}\n";
    assert_eq!(
        formatted(source),
        "module m\n\nconst fn f() -> str {\n    return \"\"\"\n    \
         a\n\n      b\n    \"\"\"\n}\n"
    );
    let source = source
        .replace("            a", "  a")
        .replace("            \"\"\"\n}", "  \"\"\"\n}");
    assert_eq!(
        formatted(&source),
        source.replace("            return", "    return")
    );
}
