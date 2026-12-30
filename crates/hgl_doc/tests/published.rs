//! What the documentation stage publishes of candidates (SDOC-10) and
//! `expect` lines (FN-20, SDOC-4). Check the JSON model against
//! `docs/documentation.schema.json` and inspect the rendered HTML.

use std::collections::BTreeSet;

use hgl_analyser::{ParsedFile, Program, analyse};
use hgl_diagnostics::Diagnostics;
use hgl_lexer::lex;
use hgl_parser::{Entry, Limits, parse};
use hgl_source::SourceMap;
use serde_json::Value;

/// `source`, a module that checks, analysed, with its sources.
fn checked(source: &str) -> (Program, SourceMap) {
    checked_files([("m.hgl", source)])
}

/// Analyse the given modules and applications as one program.
fn checked_files<const N: usize>(files: [(&str, &str); N]) -> (Program, SourceMap) {
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let parsed = files.map(|(name, source)| {
        let file = sources.add(name, source).unwrap();
        let tokens = lex(&sources, file, &mut diagnostics);
        let tree = parse(
            &sources,
            file,
            &tokens,
            Entry::SourceFile,
            Limits::DEFAULT,
            &mut diagnostics,
        );
        ParsedFile::new(file, &tree)
    });
    let program = analyse(&parsed, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    (program, sources)
}

/// SDOC-8, FN-4: bare, selective, aliased and dotted names can link to both functions.
#[test]
fn code_spans_link_to_both_functions_of_a_pair() {
    let (program, sources) = checked_files([
        (
            "provider.hgl",
            r#"module provider
/** Value. */
export const fn pair(x: i64) -> i64 => x
/** Temporal. */
export fn pair(x: i64) -> i64 => x
/** Solo. */
export const fn solo() -> i64 => 1
/** Local: `pair` and `solo`. */
export const fn local() -> i64 => 1
"#,
        ),
        (
            "consumer.hgl",
            r#"module consumer
use provider::{pair}
/** Selective: `pair`. Dotted: `provider.pair`. */
export const fn selective() -> i64 => 1
"#,
        ),
        (
            "aliased.hgl",
            r#"module aliased
use provider as dep
/** Alias: `dep::pair`. */
export const fn aliased() -> i64 => 1
"#,
        ),
    ]);
    let site = hgl_doc::build_site(&program, &sources, |_| "source.hgl".into(), false);
    for (module, prefix, occurrences) in [
        ("provider", "", vec![("Local", "pair")]),
        (
            "consumer",
            "mod-provider.html",
            vec![("Selective", "pair"), ("Dotted", "provider.pair")],
        ),
        ("aliased", "mod-provider.html", vec![("Alias", "dep::pair")]),
    ] {
        let path = format!("modules/mod-{module}.html");
        let page = site.iter().find(|file| file.path == path).unwrap();
        let html = std::str::from_utf8(&page.contents).unwrap();
        for (label, name) in occurrences {
            let start = format!("{label}: ");
            let (_, paragraph) = html.split_once(&start).unwrap();
            let links = paragraph.split_once("</p>").unwrap().0;
            for anchor in ["decl-pair", "decl-pair-2"] {
                assert!(
                    links.contains(&format!(
                        r#"<a href="{prefix}#{anchor}"><code>{name}</code></a>"#
                    )),
                    "{links}"
                );
            }
        }
        if module == "provider" {
            assert!(html.contains(r##"<a href="#decl-solo"><code>solo</code></a>"##));
        }
    }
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

/// SDOC-8 and TST-1: test comments and their declarations see the
/// bindings of that test, as well as the enclosing module and test context.
#[test]
fn code_spans_link_in_their_named_tests_scope() {
    let (program, sources) = checked(
        r#"module m

/** Outside: `base`, `module_value`. */
export const module_value: i64 = 1

test {
    /** Context: `module_value`, `base`. */
    const fn shared() -> i64 => module_value
}

/** First: `base`, `Loc`, `Loc.value`, `shared`. */
test first {
    struct Loc {
        /** Field: `base`. */
        value: i64
    }
    const fn base() -> i64 => shared()
    const other_only: i64 = 2

    /** Helper: `base`, `Loc.value`. */
    const fn helper() -> i64 => base() + other_only

    /** Parameter: `module_value`. */
    const fn shadow(module_value: i64) -> i64 => module_value
    assert shadow(helper()) == 3
}

/** Second: `base`, `other_only`. */
test second {
    const fn base() -> i64 => 2
    assert base() == 2
}
"#,
    );
    let site = hgl_doc::build_site(&program, &sources, |_| "m.hgl".into(), true);
    let page = site
        .iter()
        .find(|file| file.path == "modules/mod-m.html")
        .expect("the module's page");
    let page = String::from_utf8_lossy(&page.contents);
    for expected in [
        r##"Outside: <code>base</code>, <a href="#decl-module_value"><code>module_value</code></a>."##,
        r##"Context: <a href="#decl-module_value"><code>module_value</code></a>, <code>base</code>."##,
        concat!(
            r##"First: <a href="#decl-base"><code>base</code></a>, "##,
            r##"<a href="#decl-Loc"><code>Loc</code></a>, "##,
            r##"<a href="#decl-value"><code>Loc.value</code></a>, "##,
            r##"<a href="#decl-shared"><code>shared</code></a>."##,
        ),
        r##"Field: <a href="#decl-base"><code>base</code></a>."##,
        concat!(
            r##"Helper: <a href="#decl-base"><code>base</code></a>, "##,
            r##"<a href="#decl-value"><code>Loc.value</code></a>."##,
        ),
        "Parameter: <code>module_value</code>.",
        r##"Second: <a href="#decl-base-2"><code>base</code></a>, <code>other_only</code>."##,
    ] {
        assert!(page.contains(expected), "missing {expected}\n{page}");
    }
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

/// #1521, #2004, SDOC-4: the JSON path requests no classified header and no
/// signature projection, which only the HTML site reads. The counts come from the writers themselves, the
/// site being the positive control, and the JSON keeps every default,
/// initializer and candidate.
#[test]
fn json_requests_no_signature_work_and_keeps_every_field() {
    let (program, sources) = checked(concat!(
        "module m\n",
        "export const n: i64 = 7\n",
        "export const anonymous: i64 = (fn(n: i64) => n)(n) + n\n",
        "export const fn with_default(value: i64 = (fn(n: i64) => n)(n)) -> i64 => value\n",
        "export struct Pair {\n    first: i64 = n\n    second: i64\n}\n",
        "export operator choose<T>(value: T) -> i64\n",
        "impl const fn choose(value: i64) -> i64 => value\n",
        "test works { assert true }\n",
    ));
    hgl_doc::take();
    let mut written = Vec::new();
    hgl_doc::write_json(&mut written, &program, &sources, |_| "m.hgl".into(), true).unwrap();
    let json = hgl_doc::take();
    hgl_doc::build_site(&program, &sources, |_| "m.hgl".into(), true);
    let site = hgl_doc::take();
    assert_eq!(json.projected, 0, "the JSON path projects no signature");
    assert!(site.projected > 0, "the HTML site does: {site:?}");
    assert_eq!(json.classified, 0, "the JSON path classifies no header");
    assert!(site.classified > 0, "the HTML site does: {site:?}");

    let model: Value = serde_json::from_slice(&written).unwrap();
    let module = model["modules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|module| module["name"] == "m")
        .unwrap();
    let declaration = |name: &str| {
        module["declarations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|declaration| declaration["name"] == name)
            .unwrap()
    };
    assert_eq!(
        declaration("anonymous")["value"],
        "(fn(n: i64) => n)(n) + n"
    );
    assert_eq!(
        declaration("with_default")["parameters"][0]["default"],
        "(fn(n: i64) => n)(n)"
    );
    assert_eq!(declaration("Pair")["members"][0]["default"], "n");
    assert_eq!(
        declaration("choose")["candidates"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

/// #2004, SDOC-4, FN-14: lambda parameters in a default shadow a constant.
/// The JSON keeps the written default without classifying a name. The site
/// links the function called, and keeps each lambda's parameter plain.
#[test]
fn a_shadowing_default_is_classified_for_the_site_alone() {
    let default = "apply(fn(x: i64) => x, apply(fn(x: i64) => x, 1))";
    let (program, sources) = checked(&format!(
        "module demo.docs
const x: i64 = 3
const fn apply(f: const fn(i64) -> i64, v: i64) -> i64 => f(v)
export const fn sample(v: i64 = {default}) -> i64 => v
export const fn plain(v: i64 = x) -> i64 => v
"
    ));
    hgl_doc::take();
    let mut written = Vec::new();
    hgl_doc::write_json(&mut written, &program, &sources, |_| "m.hgl".into(), true).unwrap();
    assert_eq!(
        hgl_doc::take(),
        hgl_doc::Counts {
            file_reads: 1,
            ..Default::default()
        }
    );
    let model: Value = serde_json::from_slice(&written).unwrap();
    let sample = model["modules"][0]["declarations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|declaration| declaration["name"] == "sample")
        .unwrap();
    assert_eq!(sample["parameters"][0]["default"], default);

    let site = hgl_doc::build_site(&program, &sources, |_| "m.hgl".into(), true);
    assert!(hgl_doc::take().classified > 0);
    let page = site
        .iter()
        .find(|file| file.path == "modules/mod-demo.docs.html")
        .expect("the module's page");
    let page = String::from_utf8_lossy(&page.contents);
    let call = "<a href=\"#decl-apply\">apply</a>(fn(x: i64) =&gt; x, ";
    for expected in [
        format!("{call}{call}1))"),
        // The same name outside a lambda is the constant.
        "(v: i64 = <a href=\"#decl-x\">x</a>)".to_string(),
    ] {
        assert!(page.contains(&expected), "missing {expected}\n{page}");
    }
}

/// UNIT-3, UNIT-14, SDOC-10: an exported operator publishes module
/// candidates by default. Only private output includes application candidates.
#[test]
fn application_candidates_are_private_even_on_exported_operators() {
    let (program, sources) = checked_files([
        (
            "lib.hgl",
            "module lib
export operator o(x: i64) -> i64
export operator choose<T>(x: T) -> i64
",
        ),
        (
            "p.hgl",
            "application p
use lib::{o, choose}
/** First multiplier. */
impl const fn o(x: i64) -> i64 => x * 1
impl const fn choose(x: i64) -> i64 => x
fn g() -> i64 => 1
eval g()
",
        ),
        (
            "q.hgl",
            "application q
use lib::{o}
/** Second multiplier. */
impl const fn o(x: i64) -> i64 => x * 7
fn g() -> i64 => 1
eval g()
",
        ),
        // Sort after p so the private candidate would take the public anchor.
        (
            "z.hgl",
            "module z
use lib::{choose}
impl const fn choose(x: str) -> i64 => 0
",
        ),
    ]);
    let path = |file| sources.file(file).name().to_owned();
    let markers = ["First multiplier.", "Second multiplier."];
    for private in [false, true] {
        let mut written = Vec::new();
        hgl_doc::write_json(&mut written, &program, &sources, path, private).unwrap();
        let model: Value = serde_json::from_slice(&written).unwrap();
        let operator = model["modules"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|unit| unit["declarations"].as_array().unwrap())
            .find(|item| item["canonicalName"] == "lib::o")
            .unwrap();
        let candidates = operator["candidates"].as_array().unwrap();
        if private {
            assert_eq!(candidates.len(), 2);
            for (i, name) in ["p", "q"].iter().enumerate() {
                assert_eq!(candidates[i]["source"]["module"], *name);
                assert_eq!(candidates[i]["documentation"]["summary"], markers[i]);
            }
        } else {
            assert!(candidates.is_empty());
        }

        let site = hgl_doc::build_site(&program, &sources, path, private);
        for page in site.iter().filter(|file| file.path.ends_with(".html")) {
            let html = std::str::from_utf8(&page.contents).unwrap();
            for marker in markers {
                assert_eq!(
                    html.contains(marker),
                    private && page.path == "modules/mod-lib.html",
                    "{}",
                    page.path
                );
            }
        }
        let page = |name: &str| {
            let path = format!("modules/mod-{name}.html");
            let file = site.iter().find(|file| file.path == path).unwrap();
            std::str::from_utf8(&file.contents).unwrap()
        };
        for app in ["p", "q"] {
            assert_eq!(page(app).contains("Candidates for other modules"), private);
        }
        assert!(page("z").contains("mod-lib.html#decl-choose-2"));
    }
}

/// SDOC-1, SDOC-4, SDOC-10, ERR-16: one classified file view supplies
/// both the part and the error code even when there is no signature.
#[test]
fn private_error_comments_share_the_part_read() {
    let (program, sources) = checked(
        r#"module guide.only_codes

errors {
    /** Standalone code. */
    "only.code",
}
"#,
    );
    hgl_doc::take();
    let mut written = Vec::new();
    hgl_doc::write_json(
        &mut written,
        &program,
        &sources,
        |_| "only_codes.hgl".into(),
        true,
    )
    .unwrap();
    let json = hgl_doc::take();
    let site = hgl_doc::build_site(&program, &sources, |_| "only_codes.hgl".into(), true);
    let html = hgl_doc::take();
    for counts in [json, html] {
        assert_eq!(counts.file_reads, 1);
        assert_eq!(counts.projected, 0);
    }
    let model: Value = serde_json::from_slice(&written).unwrap();
    let codes = model["modules"][0]["errorCodes"].as_array().unwrap();
    assert_eq!(codes.len(), 1);
    assert_eq!(codes[0]["documentation"]["summary"], "Standalone code.");
    let page = site
        .iter()
        .find(|file| file.path == "modules/mod-guide.only_codes.html")
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&page.contents)
            .matches("Standalone code.")
            .count(),
        1
    );
}

/// SDOC-4: the implementing module and the operator's module share
/// the resolved source site, then format their own destinations.
#[test]
fn external_candidate_resolves_each_reference_once() {
    let (program, sources) = checked_files([
        (
            "api.hgl",
            "module guide.api\nexport operator choose<T>(value: T) -> i64\n",
        ),
        (
            "types.hgl",
            "module guide.types\nexport struct Price { raw: i64 }\n",
        ),
        (
            "impls.hgl",
            "module guide.impls\nuse guide.api::{choose}\nuse guide.types as types\nimpl const fn choose(value: types::Price) -> i64 => value.raw\n",
        ),
    ]);
    use hgl_analyser::written::{NameClass, WrittenView};
    let sites = program
        .modules
        .iter()
        .flat_map(|module| &module.declarations)
        .map(|item| {
            let view = item.written(&program);
            std::iter::once(&view.item)
                .chain(view.members.iter().map(|member| &member.item))
                .flat_map(|item| &item.names)
                .filter(|site| site.class == NameClass::Reference)
                .count()
        })
        .sum::<usize>();
    hgl_doc::take();
    let site = hgl_doc::build_site(&program, &sources, |_| "m.hgl".into(), false);
    assert_eq!(hgl_doc::take().resolved, sites);
    for module in ["guide.api", "guide.impls"] {
        let page = site
            .iter()
            .find(|file| file.path == format!("modules/mod-{module}.html"))
            .unwrap();
        let page = String::from_utf8_lossy(&page.contents);
        assert_eq!(
            page.matches("href=\"mod-guide.types.html#decl-Price\">types::Price</a>")
                .count(),
            1
        );
    }
}

/// SDOC-3, SDOC-7, SDOC-9: the same records serve the v3 wire order
/// and the rendered entry, with prose retained only for display.
#[test]
fn comment_records_keep_wire_order_and_markdown() {
    let source = r#"module m
/** **Add**.
Args:
    x: The *input*.
    More prose.
Examples:
    ~~~hgl
    assert true
    ~~~
*/
export const fn add(x: i64) -> i64 => x
"#;
    let (program, sources) = checked(source);
    let mut written = Vec::new();
    hgl_doc::write_json(&mut written, &program, &sources, |_| "m.hgl".into(), false).unwrap();
    let json = String::from_utf8(written).unwrap();
    let comment = json.split_once("\"documentation\": {").unwrap().1;
    let mut rest = comment;
    for key in [
        "text",
        "summary",
        "sections",
        "heading",
        "recognized",
        "text",
        "entries",
        "key",
        "text",
        "heading",
        "recognized",
        "text",
        "entries",
        "examples",
        "code",
        "position",
        "runnable",
    ] {
        rest = rest.split_once(&format!("\"{key}\":")).unwrap().1;
    }
    assert!(!comment.contains("\"prose\":"));
    let model: Value = serde_json::from_str(&json).unwrap();
    let comment = &model["modules"][0]["declarations"][0]["documentation"];
    assert_eq!(comment["summary"], "**Add**.");
    assert_eq!(comment["sections"][0]["entries"][0]["text"], "The *input*.");
    assert_eq!(comment["sections"][1]["text"], "~~~hgl\nassert true\n~~~");
    assert_eq!(comment["examples"][0]["position"], 1);
    let site = hgl_doc::build_site(&program, &sources, |_| "m.hgl".into(), false);
    let page = site
        .iter()
        .find(|file| file.path == "modules/mod-m.html")
        .unwrap();
    let page = String::from_utf8_lossy(&page.contents);
    assert!(page.contains("The <em>input</em>."));
    assert_eq!(page.matches("More prose.").count(), 1);
}
