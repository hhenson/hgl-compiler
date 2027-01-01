//! What the pairs of files in `tests/layout/` do not show: the rules for
//! single tokens, line breaks and comments in odd places.

mod support;

use support::formatted_once;

/// `text` formatted, which must stay as it is when formatted again.
fn formatted(text: &str) -> String {
    let result = formatted_once("test.hgl", text);
    let again = formatted_once("test.hgl", &result);
    assert_eq!(again, result, "a second run");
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
fn a_padded_trace_keeps_the_break_before_its_opening_bracket() {
    // LEX-15: the CRLF before the unlabelled row stays in an LF file.
    let source = "module m\n\ntest rows {\n    assert eval echo(\r\n[1,2,3],) == [10,20,30]\n}\n";
    assert_eq!(
        formatted(source),
        "module m\n\ntest rows {\n    assert eval echo(\r\n          [ 1,  2,  3],\n    ) ==  [10, 20, 30]\n}\n"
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

#[test]
fn a_blank_line_that_ends_a_statement_of_an_application_stays() {
    // LEX-5: without it, `bind` takes the name below it.
    let source = "application a.b\n\nbind\n\nname\n\nput(c::x, 1)\n\nbind c::d\n";
    assert_eq!(
        formatted(source),
        "application a.b\n\nbind\n\nname\n\nput(c::x, 1)\nbind c::d\n"
    );
}

#[test]
fn a_blank_line_that_ends_an_inject_list_stays() {
    // LEX-6: after a comma the list takes a name on the next line, and `bind`,
    // `run` and a call begin with one.
    for next in ["bind b::c at \"venue.b\"", "run b::c()", "put(b::c, 1)"] {
        for end in ["", "  # one", "\n# one"] {
            let source = format!("application a.b\n\ninject run_config,{end}\n\n{next}\n");
            assert_eq!(formatted(&source), source);
        }
    }
    // Without the comma nothing goes on, and the statements stand together.
    let source = "application a.b\n\ninject run_config\n\nbind b::c at \"venue.b\"\n";
    assert_eq!(formatted(source), source.replace("config\n\n", "config\n"));
}

#[test]
fn two_breaks_below_an_annotation_at_the_end_stay_two() {
    // LEX-15: the space keeps the carriage return and the line feed apart.
    let source = "module m\n# expect-error(name, \"a.b\")\r \n";
    assert_eq!(formatted(source), source);
}

#[test]
fn an_annotation_above_a_comment_of_two_lines_names_no_declaration() {
    // TST-12: the line it names holds the start of the comment and no more.
    // The documentation comment begins on another line.
    let source = "module m\n\n# expect-error(name, \"a.b\")\n/* a\n b */ /** B. */\n\
        const fn f( a: i64 ) -> i64 => a\n";
    assert_eq!(formatted(source), source.replace("( a: i64 )", "(a: i64)"));
}

#[test]
fn the_value_of_an_anonymous_function_breaks_as_a_body_does() {
    let long =
        "first_of_the_operands_of_the_sum_of_values + second_of_the_operands_of_the_sum_of_values";
    let source = format!(
        "module m\n\nconst fn f() -> i64 {{\n    \
         let the_name_of_the_function = fn(x) => {long}\n    \
         let below = fn(x) =>\n        x\n    return g(fn(x) =>\n        x, 1)\n}}\n"
    );
    assert_eq!(
        formatted(&source),
        format!(
            "module m\n\nconst fn f() -> i64 {{\n    \
             let the_name_of_the_function = fn(x) =>\n        {long}\n    \
             let below = fn(x) =>\n        x\n    \
             return g(\n        fn(x) =>\n            x,\n        1,\n    )\n}}\n"
        )
    );
}

#[test]
fn a_blank_line_beside_a_function_with_a_block_stays() {
    let source = "module m\n\nconst fn f() -> i64 {\n    return g(\n        a,\n\n        \
        fn(x) {\n            let b = x\n            return b\n        },\n        c\n    )\n}\n";
    assert_eq!(
        formatted(source),
        source.replace("        c\n", "        c,\n")
    );
}

/// SDOC-5, SVC-2, SVC-51: breaking an interface signature must keep it parseable.
#[test]
fn wrapped_interface_inputs_end_without_a_comma() {
    let name = "audit".repeat(30);
    let text = formatted(&format!("module m\npublish {name}(price: i64)\n"));
    assert!(text.contains("(\n"), "{text}");
    assert!(!text.contains("i64,"), "{text}");
}

/// EXPR-21, LEX-5, LEX-26, CTRL-9: preserve the operand and statement boundaries.
#[test]
fn membership_round_trips_across_lines_and_braces() {
    let source = r#"module m
const fn known(x: str) -> bool => x in
{"key": 1}
const fn named(x: str) -> bool => (x
in ({key: 1}))
const fn check(x: i64) -> bool {
    let in = x
    in = x
    if in in ({1, 2}) { return true }
    return !(x \
in{strict: true} values)
}
"#;
    let result = formatted(source);
    assert!(result.contains("let in = x\n    in = x"), "{result}");
    let name = "collection".repeat(14);
    let long = formatted(&format!(
        "module m\nconst fn f() -> bool => item in {name}\n"
    ));
    assert!(long.contains("item in\n"), "{long}");
}
