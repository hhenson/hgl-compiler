//! UNIT-10 reserves activation-form names on function declarations.
//! It also reserves the type query's name on functions and operators.

use crate::common;

use common::check;

/// UNIT-10 and TYPE-18 reserve `type` on callable declarations.
#[test]
fn the_type_query_reserves_function_and_operator_names() {
    let checked = check(&[
        (
            "generic.hgl",
            "module generic_query\nconst fn type<T>(x: T) -> T => x\n",
        ),
        (
            "operator.hgl",
            "module operator_query\noperator type(x: i64) -> i64\nimpl const fn type(x: i64) -> i64 => x\n",
        ),
        (
            "temporal.hgl",
            "module temporal_query\nfn type(x: i64) -> i64 => x\n",
        ),
        (
            "value.hgl",
            "module value_query\nconst fn type(x: i64) -> i64 => x\n",
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "generic.hgl:2:10 name/name.reserved UNIT-10",
            "operator.hgl:2:10 name/name.reserved UNIT-10",
            "temporal.hgl:2:4 name/name.reserved UNIT-10",
            "value.hgl:2:10 name/name.reserved UNIT-10",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-10 and UNIT-12 allow ordinary values and types named `type`.
#[test]
fn only_a_function_typed_parameter_conflicts_with_the_type_query() {
    let checked = check(&[
        (
            "binding.hgl",
            concat!(
                "module bindings\n",
                "const type: i64 = 2\n",
                "struct Record { type: i64 }\n",
                "const fn keep(type: i64) -> i64 => Record(type: type).type\n",
                "const fn apply(type: const fn(i64) -> i64) -> i64 => 1\n",
            ),
        ),
        (
            "enum.hgl",
            "module enum_query\nenum type { first, second }\n",
        ),
        (
            "struct.hgl",
            "module struct_query\nstruct type { x: i64 }\n",
        ),
        (
            "channel.hgl",
            "module channel_query\nchannel type(command: str) -> i64\n",
        ),
    ]);
    assert_eq!(
        checked.summary(),
        ["binding.hgl:5:16 name/name.duplicate UNIT-12"],
        "{}",
        checked.report
    );
}

/// UNIT-10, TYPE-18: each reserved name against kinds of declaration that
/// take it and kinds that do not. What one row refuses, another lets be.
#[test]
fn each_reserved_name_is_refused_to_its_own_kinds_alone() {
    let checked = check(&[
        (
            "callables.hgl",
            "module callables\nconst fn Type(x: i64) -> i64 => x\nchannel scheduled(command: str) -> i64\n",
        ),
        ("enum.hgl", "module an_enum\nenum Type { first, second }\n"),
        ("native.hgl", "module a_native\nnative type Type\n"),
        (
            "operator.hgl",
            "module an_operator\noperator type(x: i64) -> i64\n",
        ),
        ("struct.hgl", "module a_struct\nstruct Type { x: i64 }\n"),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "callables.hgl:3:9 name/name.reserved UNIT-10",
            "enum.hgl:2:6 name/name.reserved TYPE-18",
            "native.hgl:2:13 name/name.reserved TYPE-18",
            "operator.hgl:2:10 name/name.reserved UNIT-10",
            "struct.hgl:2:8 name/name.reserved TYPE-18",
        ],
        "{}",
        checked.report
    );
    for message in [
        "the type name `Type` is reserved for the descriptor type",
        "the name `type` is reserved for the type query `type(x)`",
        "the function name `scheduled` is reserved for the activation form `scheduled()`",
    ] {
        assert!(checked.report.contains(message), "{}", checked.report);
    }
}

/// FN-17 and UNIT-5 require distinct names within each signature.
#[test]
fn a_function_type_rejects_a_repeated_parameter_name() {
    let checked = check(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn by_place(g: const fn(x: i64, x: i64) -> i64) -> i64 => g(1, 2)\n",
            "const fn distinct(g: const fn(x: i64, y: i64) -> i64) -> i64 => g(x: 1, y: 2)\n",
            "const fn unnamed(g: const fn(i64, i64) -> i64) -> i64 => g(1, 2)\n",
            "const fn two(x: i64, x: i64) -> i64 => x\n",
        ),
    )]);
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:39 name/name.duplicate UNIT-5",
            "m.hgl:5:22 name/name.duplicate UNIT-5",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-15 reserves the activation form in aliases, as ERR-13 does for
/// result forms.
#[test]
fn imports_cannot_alias_a_reserved_activation_or_result_form() {
    let checked = check(&[
        ("lib.hgl", "module lib\nexport const fn one() -> i64 => 1\n"),
        (
            "activation.hgl",
            "module activation\nuse lib as scheduled\nconst fn a() -> i64 => scheduled::one()\n",
        ),
        (
            "result.hgl",
            "module result_alias\nuse lib as ok\nconst fn a() -> i64 => ok::one()\n",
        ),
        (
            "ordinary.hgl",
            "module ordinary_alias\nuse lib as helpers\nconst fn a() -> i64 => helpers::one()\n",
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "activation.hgl:2:12 name/name.duplicate UNIT-15",
            "result.hgl:2:12 name/name.duplicate ERR-13",
        ],
        "{}",
        checked.report
    );
}

/// Value functions, temporal phases, native declarations and test helpers
/// all use the name of their function declaration (UNIT-10, TIME-9).
#[test]
fn functions_named_for_an_activation_form_report_the_declared_name() {
    let checked = check(&[
        (
            "graph.hgl",
            "module temporal_graph\nfn scheduled(value: i64) -> i64 => value\n",
        ),
        (
            "native.hgl",
            "module native_api\nnative const fn scheduled() -> i64\nnative fn scheduled(value: i64) -> i64\n",
        ),
        (
            "native_part.hgl",
            "module native_api part provider\nnative const fn scheduled() -> i64 {}\nnative fn scheduled(value: i64) -> i64 { when; }\n",
        ),
        (
            "node.hgl",
            "module node_body\nfn scheduled(value: i64) -> i64 { when { return value } }\n",
        ),
        (
            "source.hgl",
            "module source_body\nfn scheduled() -> i64 {\n    yield 1s: 1\n}\n",
        ),
        (
            "test.hgl",
            "module test_helper\ntest named {\n    const fn scheduled() -> i64 => 1\n    assert true\n}\n",
        ),
        (
            "value.hgl",
            "module ordinary_value\nconst fn scheduled() -> i64 => 1\n",
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "graph.hgl:2:4 name/name.reserved UNIT-10",
            "native.hgl:2:17 name/name.reserved UNIT-10",
            "native.hgl:3:11 name/name.reserved UNIT-10",
            "node.hgl:2:4 name/name.reserved UNIT-10",
            "source.hgl:2:4 name/name.reserved UNIT-10",
            "test.hgl:3:14 name/name.reserved UNIT-10",
            "value.hgl:2:10 name/name.reserved UNIT-10",
        ],
        "{}",
        checked.report
    );
    assert!(checked.report.contains("the activation form `scheduled()`"));
}

/// UNIT-15 is proposed. UNIT-12 rejects a lexical binding, leaving its
/// use unresolved (UNIT-10), and allows a member of that name.
#[test]
fn other_module_declarations_and_member_names_keep_their_names() {
    let checked = check(&[
        (
            "operator.hgl",
            "module ordinary_operator\noperator scheduled(value: i64) -> i64\nimpl const fn scheduled(value: i64) -> i64 => value\n",
        ),
        (
            "struct.hgl",
            "module ordinary_struct\nstruct scheduled { value: i64 }\n",
        ),
        (
            "enum.hgl",
            "module ordinary_enum\nenum scheduled { first, second }\n",
        ),
        (
            "constant.hgl",
            "module ordinary_constant\nconst scheduled: i64 = 2\nconst fn read() -> i64 => scheduled\n",
        ),
        (
            "binding.hgl",
            concat!(
                "module bindings\n",
                "struct Record { scheduled: i64 }\n",
                "const fn keep(scheduled: i64) -> i64 => scheduled\n",
                "const fn keep_local(value: i64) -> i64 {\n",
                "    let scheduled = value\n",
                "    Record(scheduled: value).scheduled\n",
                "}\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        [
            "binding.hgl:3:15 name/name.duplicate UNIT-12",
            "binding.hgl:3:41 name/name.unknown UNIT-10",
            "binding.hgl:5:9 name/name.duplicate UNIT-12",
        ],
        "{}",
        checked.report
    );
}

/// A selective import reports the reserved name at the function's
/// declaration in its defining module (UNIT-2, UNIT-10).
#[test]
fn an_imported_function_reports_at_its_declaration() {
    let checked = check(&[
        (
            "exporter.hgl",
            "module a_exporter\nexport const fn scheduled() -> i64 => 1\n",
        ),
        (
            "importer.hgl",
            concat!(
                "module z_importer\n",
                "use a_exporter::{scheduled}\n",
                "const fn apply(f: const fn() -> i64) -> i64 => f()\n",
                "const fn use_import() -> i64 => apply(scheduled)\n",
            ),
        ),
    ]);
    assert_eq!(
        checked.summary(),
        ["exporter.hgl:2:17 name/name.reserved UNIT-10"],
        "{}",
        checked.report
    );
}
