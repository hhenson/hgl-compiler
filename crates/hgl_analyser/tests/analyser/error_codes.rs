//! The analyser against ERR-16, a module's `errors` block and the codes
//! it accepts. Each test cites its rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::check;

/// No lines.
const NONE: [&str; 0] = [];

/// A module that declares `order.lot`, with a function that makes an
/// error of it.
const ORDERS: &str = concat!(
    "module orders\n",
    "errors { \"order.lot\", \"order.refused\" }\n",
    "export const fn bad() -> error => error(message: \"lot\", code: \"order.lot\")\n",
);

/// ERR-16: "A `code` argument of `error(...)` written as a string
/// literal is an accepted code of the module it is written in
/// (`error_code.unknown`)", and a module's accepted codes are the
/// execution codes of the catalogue and its registry.
#[test]
fn a_written_code_is_accepted_when_the_module_declares_it() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "errors { \"order.lot\" }\n",
            "const fn declared() -> error => error(message: \"a\", code: \"order.lot\")\n",
            "const fn executed() -> error => error(message: \"b\", code: \"value.null\")\n",
            "const fn omitted() -> error => error(message: \"c\")\n",
            "const fn unknown() -> error => error(message: \"d\", code: \"order.lott\")\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:58 name/error_code.unknown ERR-16"],
        "{}",
        checked.report
    );
}

/// ERR-16: "A code given any other way, by a constant's name, a
/// parameter, or another error's `.code`, is not checked".
#[test]
fn a_code_given_another_way_is_not_checked() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const code: str = \"nowhere.declared\"\n",
            "const fn named() -> error => error(message: \"a\", code: code)\n",
            "const fn passed(code: str) -> error => error(message: \"b\", code: code)\n",
            "const fn passed_on(cause: error) -> error => error(message: \"c\", code: cause.code)\n",
        ),
    )]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// ERR-16: a module without a block accepts the catalogue's execution
/// codes only.
#[test]
fn a_module_with_no_block_accepts_the_catalogues_execution_codes() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn made() -> error => error(message: \"a\", code: \"price.negative\")\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:2:55 name/error_code.unknown ERR-16"],
        "{}",
        checked.report
    );
}

/// ERR-16: "A module's accepted codes are ... the registries of the
/// modules it imports, directly or through their imports." A code is no
/// name: it is not exported, and an import binds none.
#[test]
fn a_module_accepts_the_codes_of_the_modules_it_imports() {
    let checked = check(&[
        ("orders.hgl", ORDERS),
        (
            "desk.hgl",
            concat!(
                "module desk\n",
                "use orders::{bad}\n",
                "const fn own() -> error => error(message: \"a\", code: \"order.lot\")\n",
                "const fn other() -> error => error(message: \"b\", code: \"order.late\")\n",
                "const fn again() -> error => bad()\n",
            ),
        ),
        (
            "floor.hgl",
            concat!(
                "module floor\n",
                "use desk as d\n",
                "const fn through() -> error => error(message: \"c\", code: \"order.refused\")\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        ["desk.hgl:4:56 name/error_code.unknown ERR-16"],
        "{}",
        checked.report
    );
}

/// ERR-16: "Two modules of which neither imports the other may declare
/// the same code, and a module that imports both accepts it."
#[test]
fn unrelated_modules_may_declare_one_code() {
    let checked = check(&[
        (
            "a.hgl",
            "module a\nerrors { \"shared.code\" }\nexport const one: i64 = 1\n",
        ),
        (
            "b.hgl",
            "module b\nerrors { \"shared.code\" }\nexport const two: i64 = 2\n",
        ),
        (
            "c.hgl",
            concat!(
                "module c\n",
                "use a::{one}\n",
                "use b::{two}\n",
                "const fn made() -> error => error(message: \"x\", code: \"shared.code\")\n",
            ),
        ),
    ]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// ERR-16: a code "that a module it imports, directly or through their
/// imports, declares" rejects (`error_code.duplicate`), at the code in
/// the block.
#[test]
fn a_block_may_not_redeclare_an_imported_code() {
    let checked = check(&[
        ("orders.hgl", ORDERS),
        (
            "desk.hgl",
            "module desk\nuse orders::{bad}\nerrors { \"order.lot\" }\n",
        ),
        (
            "floor.hgl",
            "module floor\nuse desk as d\nerrors { \"fresh.code\", \"order.refused\" }\n",
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "desk.hgl:3:10 name/error_code.duplicate ERR-16",
            "floor.hgl:3:24 name/error_code.duplicate ERR-16",
        ],
        "{}",
        checked.report
    );
}

/// ERR-16: "A module has one block: a second, in the same file or in
/// another of its files, rejects", at the later block, in a file and then
/// in a part.
#[test]
fn a_module_has_one_block() {
    let checked = check(&[
        (
            "m.hgl",
            "module m\nerrors { \"a.one\" }\nerrors { \"a.two\" }\n",
        ),
        (
            "m_part.hgl",
            "module m part extra\nerrors { \"a.three\" }\n",
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:1 name/error_code.duplicate ERR-16",
            "m_part.hgl:2:1 name/error_code.duplicate ERR-16",
        ],
        "{}",
        checked.report
    );
}

/// ERR-16: a code the block "writes twice, a code that is an execution
/// code of the catalogue" rejects, at the later of the two codes. A code
/// that "only its table of source rejections or its table headed 'Warning
/// code' lists is not" an execution code.
#[test]
fn a_block_holds_each_code_once_and_no_execution_code() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "errors {\n",
            "    \"order.lot\",\n",
            "    \"order.lot\",\n",
            "    \"value.null\",\n",
            "    \"type.mismatch\",\n",
            "    \"statement.no_effect\",\n",
            "}\n",
            "const fn made() -> error => error(message: \"a\", code: \"type.mismatch\")\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:5 name/error_code.duplicate ERR-16",
            "m.hgl:5:5 name/error_code.duplicate ERR-16",
        ],
        "{}",
        checked.report
    );
}

/// ERR-16: among many distinct codes, the one written twice rejects at the
/// later of the two literals.
#[test]
fn a_late_duplicate_among_many_codes_rejects_at_the_later() {
    const CODES: usize = 1000;
    let codes: String = (0..CODES)
        .map(|code| format!("    \"many.c{code}\",\n"))
        .collect();
    let text = format!("module m\nerrors {{\n{codes}    \"many.c7\",\n    \"many.last\",\n}}\n");
    let checked = check(&[("m.hgl", &text)]);
    assert_eq!(
        checked.summary(),
        [format!(
            "m.hgl:{}:5 name/error_code.duplicate ERR-16",
            CODES + 3
        )],
        "{}",
        checked.report
    );
}

/// ERR-16: a code reaches the end of a long chain of imports with no codes
/// of their own, and a module that two paths reach declares it once.
#[test]
fn a_code_comes_through_a_long_chain_and_a_diamond() {
    const LINKS: usize = 60;
    let mut files = vec![("orders.hgl".to_string(), ORDERS.to_string())];
    let mut below = "orders".to_string();
    for link in 0..LINKS {
        let name = format!("link{link}");
        files.push((
            format!("{name}.hgl"),
            format!("module {name}\nuse {below} as below\n"),
        ));
        below = name;
    }
    files.push((
        "side.hgl".to_string(),
        "module side\nuse orders as below\n".to_string(),
    ));
    files.push((
        "top.hgl".to_string(),
        format!(
            "module top\nuse {below} as chain\nuse side as short\n\
             errors {{ \"top.code\", \"order.lot\" }}\n\
             const fn made() -> error => error(message: \"a\", code: \"order.refused\")\n"
        ),
    ));
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_str()))
        .collect();
    let checked = check(&files);
    assert_eq!(
        checked.summary(),
        ["top.hgl:4:22 name/error_code.duplicate ERR-16"],
        "{}",
        checked.report
    );
    assert_eq!(
        checked.findings[0].message,
        "`order.lot` is declared by `orders`, which this module imports"
    );
}

/// ERR-16, UNIT-3: in an import cycle a code written again is reported as
/// that of a module the file imports itself, and not of one further off.
#[test]
fn a_duplicate_in_an_import_cycle_names_the_direct_import() {
    let checked = check(&[
        (
            "a.hgl",
            "module a\nuse b as other\nerrors { \"shared.code\" }\n",
        ),
        (
            "b.hgl",
            "module b\nuse a as other\nuse c as below\nerrors { \"shared.code\" }\n",
        ),
        ("c.hgl", "module c\nerrors { \"shared.code\" }\n"),
    ]);
    let duplicates: Vec<_> = checked
        .findings
        .iter()
        .filter(|finding| finding.code == "name/error_code.duplicate")
        .map(|finding| (finding.at.as_str(), finding.message.as_str()))
        .collect();
    assert_eq!(
        duplicates,
        [
            (
                "a.hgl:3:10",
                "`shared.code` is declared by `b`, which this module imports"
            ),
            (
                "b.hgl:4:10",
                "`shared.code` is declared by `a`, which this module imports"
            ),
        ],
        "{}",
        checked.report
    );
}

/// ERR-16: a block may stand "at any place among that file's
/// declarations", and a code may be used before the block is written.
#[test]
fn a_block_may_follow_the_code_that_uses_it() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn made() -> error => error(message: \"a\", code: \"late.block\")\n",
            "errors { \"late.block\" }\n",
        ),
    )]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// ERR-16: a code is no name: it binds nothing, and `errors` is an
/// ordinary name elsewhere.
#[test]
fn a_code_binds_no_name() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "errors { \"order.lot\" }\n",
            "const fn whole(quantity: i64) -> i64 {\n",
            "    let errors = quantity % 100\n",
            "    return errors\n",
            "}\n",
        ),
    )]);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// ERR-16, TST-10: "`assert raises(\"code\")` requires one string literal
/// that is an accepted code of the test's module", and an imported
/// module's code is one.
#[test]
fn raises_names_an_accepted_code() {
    let checked = check(&[
        ("orders.hgl", ORDERS),
        (
            "desk.hgl",
            concat!(
                "module desk\n",
                "use orders::{bad}\n",
                "errors { \"desk.closed\" }\n",
                "fn lots(quantity: i64) -> i64 => quantity\n",
                "test imported { assert raises(\"order.lot\") { eval lots(quantity: [1]) } }\n",
                "test own { assert raises(\"desk.closed\") { eval lots(quantity: [1]) } }\n",
                "test catalogue { assert raises(\"value.null\") { eval lots(quantity: [1]) } }\n",
                "test unknown { assert raises(\"order.lott\") { eval lots(quantity: [1]) } }\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        ["desk.hgl:8:30 type/test.raises_code TST-10"],
        "{}",
        checked.report
    );
}

/// ERR-16: a generic function is read once for each instance, and its
/// unknown code is one finding.
#[test]
fn a_code_in_a_generic_function_is_reported_once() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn fail<T>(value: T) -> error => error(message: \"a\", code: \"no.such\")\n",
            "const fn one() -> error => fail(1)\n",
            "const fn two() -> error => fail(\"x\")\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:2:66 name/error_code.unknown ERR-16"],
        "{}",
        checked.report
    );
}

/// ERR-16, UNIT-14: an application declares its codes as a module does,
/// including `errors{` without a space before `{`, and rejects a second block.
#[test]
fn an_application_declares_its_codes_as_a_module_does() {
    let accepted = check(&[(
        "app.hgl",
        concat!(
            "application app\n",
            "errors{\"app.code\"}\n",
            "const fn fail() -> error => error(message: \"bad\", code: \"app.code\")\n",
            "fn entry() -> i64 => 1\n",
            "run entry()\n",
        ),
    )]);
    assert_eq!(accepted.summary(), NONE, "{}", accepted.report);

    let duplicate = check(&[(
        "app.hgl",
        concat!(
            "application app\n",
            "errors { \"app.one\" }\n",
            "errors { \"app.two\" }\n",
            "fn entry() -> i64 => 1\n",
            "run entry()\n",
        ),
    )]);
    assert_eq!(
        duplicate.summary(),
        ["app.hgl:3:1 name/error_code.duplicate ERR-16"],
        "{}",
        duplicate.report
    );
}

/// ERR-16, TST-10: a non-literal `raises` argument reports `test.raises_code`
/// naming accepted codes of the module.
#[test]
fn raises_without_a_string_literal_reports_accepted_codes() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const code: str = \"value.null\"\n",
            "fn lots(quantity: i64) -> i64 => quantity\n",
            "test bad { assert raises(code) { eval lots(quantity: [1]) } }\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:26 type/test.raises_code TST-10"],
        "{}",
        checked.report
    );
    assert!(
        checked
            .report
            .contains("`raises` names one accepted code of this module, as a string literal"),
        "{}",
        checked.report
    );
}

/// ERR-16, SDOC-1: `error_code.duplicate` points at the string literal itself,
/// not at an attached documentation comment before it.
#[test]
fn duplicate_error_code_points_at_the_literal_not_its_doc_comment() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "errors {\n",
            "    /** Documented catalogue code. */\n",
            "    \"value.null\",\n",
            "}\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:5 name/error_code.duplicate ERR-16"],
        "{}",
        checked.report
    );
}
