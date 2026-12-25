//! GEN-7, EXPR-7 (#2777): the hgraph target writes field reads through a
//! type parameter (`value.name`) for every instance, with each instance's
//! own field and field type.

use hgl_analyser::{ParsedFile, analyse};
use hgl_diagnostics::{Diagnostics, render};
use hgl_hgraph::{CALLABLE_LIMITS, transpile_for};
use hgl_lexer::{lex, literal};
use hgl_parser::{Entry, Limits, parse};
use hgl_source::SourceMap;

/// Lexes, parses, analyses, lowers, and emits `source` (plus core), failing
/// on any analyser or target diagnostic, and returns the generated C++ of
/// `module_file` (for example `"modules/mod-demo-generic_fields.cpp"`).
fn emit_module(name: &str, source: &str, module_file: &str) -> String {
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let mut parsed = Vec::new();
    for &(file_name, text) in [(name, source)]
        .iter()
        .chain(hgl_analyser::CORE_FILES.iter())
    {
        let file = sources.add(file_name, text).unwrap();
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
        parsed.push(ParsedFile::new(file, &tree).with_source(sources.file(file).clone()));
    }
    let program = analyse(&parsed, &mut diagnostics);
    assert!(
        !diagnostics.has_errors(),
        "program rejected:\n{}",
        render::to_string(&sources, &diagnostics)
    );
    let lowered = hgl_lower::lower(
        &program,
        CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut diagnostics,
    );
    let output = transpile_for(
        &lowered,
        &hgl_hgraph::runtime::provides,
        None,
        &mut diagnostics,
    );
    assert!(
        !diagnostics.has_errors(),
        "emit rejected:\n{}",
        render::to_string(&sources, &diagnostics)
    );
    output
        .files
        .iter()
        .find(|file| file.path == module_file)
        .unwrap_or_else(|| panic!("missing emitted file {module_file}"))
        .text
        .clone()
}

/// GEN-7, EXPR-7 (#2777): field reads through a type parameter emit without
/// `target.unsupported` under `==`, singleton and multi-member `in`,
/// `in struct`, `is Shape`, `let`, node with `atomic<T>`, and graph with
/// `atomic<T>`.
#[test]
fn a_field_read_through_a_type_parameter_emits_for_every_form() {
    let cpp = emit_module(
        "demo.generic_fields.hgl",
        concat!(
            "module demo.generic_fields\n",
            "abstract struct Shape { name: str }\n",
            "struct Plain { name: str }\n",
            "struct Round : Shape { radius: f64 }\n",
            "struct Square : Shape { side: f64 }\n",
            "const fn eq_name<T>(value: T) -> str requires T == Plain => value.name\n",
            "const fn one_name<T>(value: T) -> str requires T in {Round} => value.name\n",
            "const fn two_name<T>(value: T) -> str requires T in {Round, Square} => value.name\n",
            "const fn cat_name<T>(value: T) -> str requires T in struct => value.name\n",
            "const fn shape_name<T>(value: T) -> str requires T is Shape => value.name\n",
            "const fn typed_let<T>(value: T) -> str requires T == Plain {\n",
            "    let s: str = value.name\n",
            "    return s\n",
            "}\n",
            "const fn inferred_let<T>(value: T) -> str requires T == Plain {\n",
            "    let s = value.name\n",
            "    return s\n",
            "}\n",
            "const fn bare_name<T>(value: T) -> str => value.name\n",
            "fn node_name<T>(value: atomic<T>) -> str requires T == Plain {\n",
            "    when { return value.name }\n",
            "}\n",
            "fn graph_name<T>(value: atomic<T>) -> str requires T == Plain => value.name\n",
            "fn node_plain(value: atomic<Plain>) -> str => node_name(value)\n",
            "fn graph_plain(value: atomic<Plain>) -> str => graph_name(value)\n",
            "test t {\n",
            "    let p = Plain(name: \"p\")\n",
            "    let r = Round(name: \"r\", radius: 1.5)\n",
            "    let s = Square(name: \"s\", side: 2.0)\n",
            "    assert eq_name(p) == \"p\"\n",
            "    assert one_name(r) == \"r\"\n",
            "    assert two_name(r) == \"r\"\n",
            "    assert two_name(s) == \"s\"\n",
            "    assert cat_name(p) == \"p\"\n",
            "    assert shape_name(s) == \"s\"\n",
            "    assert typed_let(p) == \"p\"\n",
            "    assert inferred_let(p) == \"p\"\n",
            "    assert bare_name(p) == \"p\"\n",
            "    assert eval node_plain(value: [p]) == [\"p\"]\n",
            "    assert eval graph_plain(value: [p]) == [\"p\"]\n",
            "    assert eval node_name<Plain>(value: [p]) == [\"p\"]\n",
            "    assert eval graph_name<Plain>(value: [p]) == [\"p\"]\n",
            "}\n",
        ),
        "modules/mod-demo-generic_fields.cpp",
    );
    assert!(cpp.contains(".name_hgl"), "{cpp}");
    assert!(cpp.contains("eq_name_hgl"), "{cpp}");
    assert!(cpp.contains("node_name_hgl"), "{cpp}");
    assert!(cpp.contains("graph_name_hgl"), "{cpp}");
}

/// GEN-7, EXPR-7 (#2777): where listed types give the same field name
/// different types, each instance emits with its own field type and
/// selected operator candidate.
#[test]
fn a_type_parameter_field_with_different_types_emits_per_instance() {
    let cpp = emit_module(
        "demo.field_types.hgl",
        concat!(
            "module demo.field_types\n",
            "struct IntBox { value: i64 }\n",
            "struct StrBox { value: str }\n",
            "operator describe<X>(x: X) -> str\n",
            "impl const fn describe(x: i64) -> str => format(\"i:{}\", x)\n",
            "impl const fn describe(x: str) -> str => format(\"s:{}\", x)\n",
            "const fn show<T>(box: T) -> str requires T in {IntBox, StrBox} => describe(box.value)\n",
            "const fn via_let<T>(box: T) -> str requires T in {IntBox, StrBox} {\n",
            "    let v = box.value\n",
            "    return describe(v)\n",
            "}\n",
            "fn node_show<T>(box: atomic<T>) -> str requires T in {IntBox, StrBox} {\n",
            "    when { return describe(box.value) }\n",
            "}\n",
            "test t {\n",
            "    assert show(IntBox(value: 7)) == \"i:7\"\n",
            "    assert show(StrBox(value: \"a\")) == \"s:a\"\n",
            "    assert via_let(IntBox(value: 9)) == \"i:9\"\n",
            "    assert via_let(StrBox(value: \"b\")) == \"s:b\"\n",
            "    assert eval node_show<IntBox>(box: [IntBox(value: 3)]) == [\"i:3\"]\n",
            "    assert eval node_show<StrBox>(box: [StrBox(value: \"c\")]) == [\"s:c\"]\n",
            "}\n",
        ),
        "modules/mod-demo-field_types.cpp",
    );
    assert!(cpp.contains(".value_hgl"), "{cpp}");
    assert!(cpp.contains("show_hgl"), "{cpp}");
    assert!(cpp.contains("node_show_hgl"), "{cpp}");
}
