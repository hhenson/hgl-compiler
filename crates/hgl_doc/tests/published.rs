//! What the documentation stage publishes of a declaration's `expect`
//! lines (FN-20, SDOC-4): the JSON model `write_json` writes, read back
//! as JSON, its version and each declaration's fields against those the
//! schema in `docs/documentation.schema.json` requires and allows; and the
//! signature `build_site` renders.

use std::collections::BTreeSet;

use hgl_analyser::{ParsedFile, Program, analyse};
use hgl_diagnostics::Diagnostics;
use hgl_lexer::lex;
use hgl_parser::{Entry, Limits, parse};
use hgl_source::SourceMap;
use serde_json::Value;

/// `source`, a module that checks, analysed, with its sources.
fn checked(source: &str) -> (Program, SourceMap) {
    let mut sources = SourceMap::new();
    let file = sources.add("m.hgl", source).unwrap();
    let mut diagnostics = Diagnostics::new();
    let tokens = lex(&sources, file, &mut diagnostics);
    let tree = parse(
        &sources,
        file,
        &tokens,
        Entry::SourceFile,
        Limits::DEFAULT,
        &mut diagnostics,
    );
    let program = analyse(&[ParsedFile::new(file, &tree)], &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    (program, sources)
}

/// The model of `source`, a module that checks, with private
/// declarations.
fn model(source: &str) -> Value {
    let (program, sources) = checked(source);
    let mut written = Vec::new();
    hgl_doc::write_json(&mut written, &program, &sources, |_| "m.hgl".into(), true).unwrap();
    serde_json::from_slice(&written).unwrap()
}

/// The schema's `$defs` entry `name`.
fn definition(name: &str) -> Value {
    let schema: Value =
        serde_json::from_str(include_str!("../../../docs/documentation.schema.json")).unwrap();
    schema["$defs"][name].clone()
}

/// FN-20, SDOC-4: the model gives each `expect` line as written, in
/// order, and an empty list for a declaration with none. Version 3 is the
/// version that has them, and every declaration has exactly the fields
/// the schema requires, which are all it allows.
#[test]
fn a_declarations_expect_lines_are_in_the_model() {
    let model = model(concat!(
        "module m\n",
        "errors { \"order.lot\" }\n",
        "const fn rounded{places: i64 = 2}(value: f64) -> f64\n",
        "    expect places >= 0 raises \"numeric.out_of_range\"\n",
        "    expect places <= 15 raises \"order.lot\"\n",
        "=> value\n",
        "const fn plain(value: i64) -> i64 => value\n",
    ));
    assert_eq!(model["schemaVersion"], 3);
    let schema: Value =
        serde_json::from_str(include_str!("../../../docs/documentation.schema.json")).unwrap();
    assert_eq!(schema["properties"]["schemaVersion"]["const"], 3);
    let module = model["modules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|module| module["name"] == "m")
        .unwrap();
    let declarations = module["declarations"].as_array().unwrap();
    let expects = |name: &str| {
        declarations
            .iter()
            .find(|declaration| declaration["name"] == name)
            .unwrap()["expects"]
            .clone()
    };
    assert_eq!(
        expects("rounded"),
        serde_json::json!([
            "expect places >= 0 raises \"numeric.out_of_range\"",
            "expect places <= 15 raises \"order.lot\"",
        ])
    );
    assert_eq!(expects("plain"), serde_json::json!([]));

    let shape = definition("declaration");
    let keys = |value: &Value| -> BTreeSet<String> {
        value.as_object().unwrap().keys().cloned().collect()
    };
    let required: BTreeSet<String> = shape["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|key| key.as_str().unwrap().to_string())
        .collect();
    assert_eq!(keys(&shape["properties"]), required);
    for declaration in declarations {
        assert_eq!(keys(declaration), required, "{}", declaration["name"]);
    }
}

/// SDOC-4, LEX-10: the `expect` that opens a line is a keyword there,
/// and links to nothing, though a function the signature can see is
/// named `expect`. A call of that function in the condition links to it.
#[test]
fn the_word_that_opens_a_line_links_to_nothing() {
    let (program, sources) = checked(concat!(
        "module m\n",
        "errors { \"order.lot\" }\n",
        "export const fn expect(x: i64) -> bool => x > 0\n",
        "export const fn guarded(x: i64) -> i64\n",
        "    expect expect(x) raises \"order.lot\"\n",
        "=> x\n",
    ));
    let site = hgl_doc::build_site(&program, &sources, |_| "m.hgl".into(), false);
    let page = site
        .iter()
        .find(|file| file.path == "modules/mod-m.html")
        .expect("the module's page");
    let page = String::from_utf8_lossy(&page.contents);
    assert!(
        page.contains("    expect <a href=\"#decl-expect\">expect</a>(x) raises"),
        "{page}"
    );
}

/// #1521, SDOC-4: the JSON path builds no signature projection, which only
/// the HTML site reads, and JSON is byte for byte what it is with one.
/// Defaults, initializers and members stay in the JSON.
#[test]
fn json_skips_signature_projection_and_keeps_every_field() {
    let (program, sources) = checked(concat!(
        "module m\n",
        "export const n: i64 = 7\n",
        "export const anonymous: i64 = (fn(n: i64) => n)(n) + n\n",
        "export const fn with_default(value: i64 = (fn(n: i64) => n)(n)) -> i64 => value\n",
        "export struct Pair {\n    first: i64 = n\n    second: i64\n}\n",
        "export enum Color {\n    Red = 1,\n    Green = 2,\n}\n",
        "test works { assert true }\n",
    ));
    let json = |project| {
        hgl_doc::json_with_signatures(&program, &sources, |_| "m.hgl".into(), true, project)
            .unwrap()
    };
    let (skipped, skipped_parts) = json(false);
    let (projected, projected_parts) = json(true);
    assert_eq!(skipped_parts, 0, "the JSON path projects no signature");
    assert!(projected_parts > 0, "the HTML projection still builds");
    assert_eq!(skipped, projected);
    let mut written = Vec::new();
    hgl_doc::write_json(&mut written, &program, &sources, |_| "m.hgl".into(), true).unwrap();
    assert_eq!(written, skipped);
    let text = String::from_utf8(skipped).unwrap();
    for kept in [
        "(fn(n: i64) => n)(n) + n",
        "(fn(n: i64) => n)(n)",
        "\"Green\"",
    ] {
        assert!(text.contains(kept), "{kept} stays in the JSON");
    }
}
