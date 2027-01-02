//! Exercises the JSON documentation stage through the command that publishes
//! its model, using core and the declaration forms of SDOC-1.

mod common;

use std::fs;

use common::{argument, fixture, hgl, scratch, text, write};
use serde_json::{Value, json};

fn module<'a>(model: &'a Value, name: &str) -> &'a Value {
    model["modules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|module| module["name"] == name)
        .unwrap()
}

fn declaration<'a>(module: &'a Value, name: &str) -> &'a Value {
    module["declarations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|declaration| declaration["name"] == name)
        .unwrap()
}

fn document(arguments: &[&str]) -> Vec<u8> {
    let mut argv = vec!["doc", "--format", "json"];
    argv.extend(arguments);
    let output = hgl(&argv);
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(output.stderr.is_empty(), "{}", text(&output.stderr));
    output.stdout
}

/// TYPE-10: both spellings present the same analysed type in the API model.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn growing_list_spellings_have_one_api_type() {
    let root = scratch("documentation-list-identity");
    let source = write(
        &root,
        "lists.hgl",
        concat!(
            "module lists\n",
            "export struct Packet<T> { value: T }\n",
            "export const fn plain(value: Packet<list<i64>>) -> list<i64> => value.value\n",
            "export const fn explicit(value: Packet<list<i64, unbounded>>) -> list<i64, unbounded> => value.value\n",
        ),
    );
    let model: Value = serde_json::from_slice(&document(&[&source])).unwrap();
    let lists = module(&model, "lists");
    let plain = declaration(lists, "plain");
    let explicit = declaration(lists, "explicit");
    assert_eq!(
        plain["parameters"][0]["type"],
        explicit["parameters"][0]["type"]
    );
    assert_eq!(plain["result"]["type"], "list<i64>");
    assert_eq!(explicit["result"]["type"], "list<i64>");
}

/// SDOC-1, SDOC-3 and SDOC-9: a native property's summary, sections and
/// runnable example belong to the property, including a LEX-9 keyword name.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn native_property_documentation_preserves_sections_and_identity() {
    let root = scratch("documentation-native-property");
    let source = write(
        &root,
        "thing.hgl",
        r#"module properties

/** A thing. */
export native type Thing {
    /** Its level.

    Notes:
        Use the current **level**.
    Rules:
        SDOC-1.
    Examples:
        ~~~hgl
        assert true
        ~~~
    */

    if: i64
    limit: i64
}
"#,
    );
    let model: Value = serde_json::from_slice(&document(&[&source])).unwrap();
    let thing = declaration(module(&model, "properties"), "Thing");
    assert_eq!(thing["documentation"]["summary"], "A thing.");
    let members = thing["members"].as_array().unwrap();
    assert_eq!(members.len(), 2);
    let property = &members[0];
    assert_eq!(property["kind"], "nativeProperty");
    assert_eq!(property["canonicalName"], "properties::Thing.if");
    assert_eq!(property["type"], "i64");
    assert_eq!(property["source"]["line"], 17);
    assert_eq!(property["documentation"]["summary"], "Its level.");
    assert_eq!(
        property["documentation"]["sections"],
        json!([
            {"heading": "Notes:", "recognized": true, "text": "Use the current **level**.", "entries": []},
            {"heading": "Rules:", "recognized": true, "text": "SDOC-1.", "entries": []},
            {"heading": "Examples:", "recognized": true, "text": "~~~hgl\nassert true\n~~~", "entries": []}
        ])
    );
    assert_eq!(
        property["documentation"]["examples"],
        json!([{"code": "assert true\n", "position": 1, "runnable": true}])
    );
    assert_eq!(members[1]["name"], "limit");
    assert!(members[1]["documentation"].is_null());

    let listed = hgl(&["test", &source, "--test", "properties::Thing.if#example-1"]);
    assert_eq!(listed.status.code(), Some(2), "{}", text(&listed.stderr));
    let listing = text(&listed.stdout);
    assert!(
        listing.contains("not run  executable  properties::Thing.if#example-1\n"),
        "{listing}"
    );
}

/// SDOC-9 with LEX-9: an example on a struct field or enum member named by a
/// reserved word keeps its owner-qualified selector, as an ordinary name does.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn reserved_struct_field_and_enum_member_examples_keep_their_selectors() {
    let root = scratch("documentation-reserved-members");
    let source = write(
        &root,
        "members.hgl",
        r#"module members

export struct Record {
    /** A field.

    Examples:
        ~~~hgl
        assert true
        ~~~
    */
    if: i64
    /** An ordinary field.

    Examples:
        ~~~hgl
        assert true
        ~~~
    */
    level: i64
}

export enum Choice {
    /** A member.

    Examples:
        ~~~hgl
        assert true
        ~~~
    */
    if,
    /** An ordinary member.

    Examples:
        ~~~hgl
        assert true
        ~~~
    */
    other,
}
"#,
    );
    let listed = hgl(&["test", &source]);
    assert_eq!(listed.status.code(), Some(2), "{}", text(&listed.stderr));
    let listing = text(&listed.stdout);
    for selector in [
        "members::Record.if#example-1",
        "members::Record.level#example-1",
        "members::Choice.if#example-1",
        "members::Choice.other#example-1",
    ] {
        assert!(
            listing.contains(&format!("not run  executable  {selector}\n")),
            "{listing}"
        );
    }
    assert!(!listing.contains("[declaration]"), "{listing}");

    let selected = hgl(&["test", &source, "--test", "members::Choice.if#example-1"]);
    assert_eq!(
        selected.status.code(),
        Some(2),
        "{}",
        text(&selected.stderr)
    );
    assert_eq!(
        text(&selected.stdout)
            .lines()
            .filter(|line| line.starts_with("not run"))
            .collect::<Vec<_>>(),
        ["not run  executable  members::Choice.if#example-1"]
    );
}

/// SDOC-1, SDOC-2, SDOC-3 and SDOC-10. The module, functions, operator, struct,
/// field, enum, member, native type and named test keep their own comments.
#[test]
fn declaration_fixture_preserves_interfaces_and_comment_structure() {
    let model: Value = serde_json::from_slice(&document(&[&fixture("doc")])).unwrap();
    assert_eq!(model["schemaVersion"], 3);
    let api = module(&model, "examples.apidoc");
    assert_eq!(
        api["parts"][0]["documentation"]["summary"],
        "The application programming interface."
    );
    assert_eq!(api["parts"][1]["name"], "shifts");
    assert_eq!(api["parts"][1]["source"]["file"], "parts/shift.hgl");
    assert_eq!(
        api["parts"][1]["documentation"]["summary"],
        "A part that contains candidates."
    );
    assert_eq!(api["declarations"].as_array().unwrap().len(), 8);
    let value = declaration(api, "identity");
    assert_eq!(value["canonicalName"], "examples.apidoc::identity");
    assert_eq!(value["role"], "value");
    assert_eq!(value["genericParameters"][0]["kind"], "type");
    assert_eq!(value["genericParameters"][1]["kind"], "value");
    assert_eq!(value["genericParameters"][1]["type"], "i64");
    assert_eq!(value["genericParameters"][1]["default"], "3");
    assert_eq!(value["parameters"][1]["default"], "2");
    assert_eq!(value["result"]["type"], "T");
    assert_eq!(value["requires"], "requires N == 3");
    assert_eq!(
        value["source"],
        json!({
            "module": "examples.apidoc",
            "part": null,
            "file": "api.hgl",
            "line": 57,
            "column": 17
        })
    );
    let comment = &value["documentation"];
    assert_eq!(comment["summary"], "First public callable.");
    assert_eq!(
        comment["sections"],
        json!([
            {
                "heading": "Args:",
                "recognized": true,
                "text": "input: A café value with  two spaces.\n    A continuation that keeps its indent.\ncount:",
                "entries": [
                    {"key": "input", "text": "A café value with  two spaces.\nA continuation that keeps its indent."},
                    {"key": "count", "text": ""}
                ]
            },
            {
                "heading": "Type Args:",
                "recognized": true,
                "text": "T: Its type.\nN: Its maximum.",
                "entries": [{"key": "T", "text": "Its type."}, {"key": "N", "text": "Its maximum."}]
            },
            {"heading": "Unknown:", "recognized": false, "text": "A heading that stays prose.", "entries": []},
            {"heading": "Returns:", "recognized": true, "text": "The same value, `input`.", "entries": []},
            {"heading": "Requires:", "recognized": true, "text": "N == 3: Exactly three.", "entries": [{"key": "N == 3", "text": "Exactly three."}]},
            {"heading": "Notes:", "recognized": true, "text": "|x|     |y|\n| ----- | - |\n| café  | \\\\ |", "entries": []},
            {"heading": "Examples:", "recognized": true, "text": "~~~hgl\nassert false\n~~~", "entries": []}
        ])
    );
    let temporal = &api["declarations"][5];
    assert_eq!(temporal["canonicalName"], value["canonicalName"]);
    assert_eq!(temporal["role"], "temporal");
    assert_eq!(
        temporal["documentation"]["summary"],
        "The temporal callable with the same canonical name."
    );
    let structure = declaration(api, "Box");
    assert_eq!(structure["kind"], "struct");
    assert_eq!(structure["documentation"]["summary"], "A typed box.");
    assert_eq!(structure["members"][0]["kind"], "field");
    assert_eq!(structure["members"][0]["type"], "T");
    assert_eq!(
        structure["members"][0]["documentation"]["summary"],
        "The payload."
    );
    assert_eq!(structure["members"][1]["default"], "\"café\"");
    let side = declaration(api, "Side");
    assert_eq!(side["kind"], "enum");
    assert_eq!(side["documentation"]["summary"], "Named sides.");
    assert_eq!(side["members"][0]["kind"], "enumMember");
    assert_eq!(side["members"][0]["documentation"]["summary"], "A buyer.");
    assert_eq!(side["members"][1]["value"], "3");
    let handle = declaration(api, "Handle");
    assert_eq!(handle["kind"], "nativeType");
    assert_eq!(handle["documentation"]["summary"], "A native handle.");
    assert_eq!(handle["members"][0]["kind"], "nativeProperty");
    let native = declaration(api, "identify");
    assert_eq!(native["kind"], "nativeFunction");
    assert_eq!(native["documentation"]["summary"], "A host function.");
    assert_eq!(native["parameters"][0]["default"], "\"host\"");
    assert!(declaration(api, "meaning")["documentation"].is_null());

    let model: Value = serde_json::from_slice(&document(&[&fixture("doc"), "--private"])).unwrap();
    let api = module(&model, "examples.apidoc");
    assert_eq!(api["declarations"].as_array().unwrap().len(), 10);
    assert_eq!(declaration(api, "internal")["exported"], false);
    let test = declaration(api, "works");
    assert_eq!(test["kind"], "test");
    assert_eq!(test["documentation"]["summary"], "A named test.");
}

/// SDOC-2 and SDOC-3. The JSON layout isolates the first paragraph and
/// preserves author-supplied headings without making their content keyed.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn first_paragraph_and_authored_headings_keep_their_own_sections() {
    let root = scratch("documentation-sections");
    let source = write(
        &root,
        "sections.hgl",
        r#"module sections

/**
Rules:
    A check must pass.
Status:
    Covered.
*/
test works { assert true }

/** Keep the value.
    Args:
        value: Passed through unchanged.
    Options:
        fallback: Prose, even with a key-like name.
            Keep the relative indentation.

        A second paragraph about the option.
    Returns:
        The supplied value.
*/
export const fn retain(value: i64) -> i64 => value

/** A short lead
    still in the first paragraph.

    A second paragraph introduces this table:

    | Value | Meaning |
    | ----- | ------- |
    | One   | Start   |

    Notes:
        More detail.
*/
export const one: i64 = 1
"#,
    );
    let model: Value = serde_json::from_slice(&document(&[&source, "--private"])).unwrap();
    let sections = module(&model, "sections");
    let test = &declaration(sections, "works")["documentation"];
    assert_eq!(test["summary"], "");
    assert_eq!(
        test["sections"],
        json!([
            {"heading": "Rules:", "recognized": true, "text": "A check must pass.", "entries": []},
            {"heading": "Status:", "recognized": true, "text": "Covered.", "entries": []}
        ])
    );
    let function = &declaration(sections, "retain")["documentation"];
    assert_eq!(function["summary"], "Keep the value.");
    assert_eq!(
        function["sections"],
        json!([
            {
                "heading": "Args:",
                "recognized": true,
                "text": "value: Passed through unchanged.",
                "entries": [{"key": "value", "text": "Passed through unchanged."}]
            },
            {
                "heading": "Options:",
                "recognized": true,
                "text": "fallback: Prose, even with a key-like name.\n    Keep the relative indentation.\n\nA second paragraph about the option.",
                "entries": []
            },
            {"heading": "Returns:", "recognized": true, "text": "The supplied value.", "entries": []}
        ])
    );
    let table = &declaration(sections, "one")["documentation"];
    assert_eq!(
        table["summary"],
        "A short lead\nstill in the first paragraph."
    );
    assert_eq!(
        table["sections"],
        json!([
            {
                "heading": null,
                "recognized": false,
                "text": "A second paragraph introduces this table:\n\n| Value | Meaning |\n| ----- | ------- |\n| One   | Start   |",
                "entries": []
            },
            {"heading": "Notes:", "recognized": true, "text": "More detail.", "entries": []}
        ])
    );
}

/// SDOC-2, SDOC-3 and SDOC-7: entry continuations use their own common
/// margin, and headings keep their place and declared status after blank lines.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn documentation_extracts_entry_markdown_and_section_headings() {
    let root = scratch("documentation-entry-markdown");
    let source = write(
        &root,
        "extraction.hgl",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/doc_extraction.hgl"),
    );
    let model: Value = serde_json::from_slice(&document(&[&source])).unwrap();
    let comment =
        &declaration(module(&model, "extraction_check"), "describe_value")["documentation"];
    let sections = comment["sections"].as_array().unwrap();
    assert_eq!(sections.len(), 5);
    assert_eq!(
        sections[0]["entries"],
        json!([{"key": "value", "text": concat!(
            "First paragraph.\n\n| Key | Value |\n| --- | ----- |\n| one | two   |\n\n",
            "- Item\n  Second line\n\n~~~hgl no-run\nassert true\n~~~\n\nLast paragraph."
        )}])
    );
    assert_eq!(
        sections[1..],
        [
            json!({"heading": "Options:", "recognized": true, "text": "- Preserve the option as a list.", "entries": []}),
            json!({"heading": "Rules:", "recognized": true, "text": "SDOC-7.", "entries": []}),
            json!({"heading": "Status:", "recognized": true, "text": "Covered.", "entries": []}),
            json!({"heading": "Notes for display:", "recognized": false, "text": "A custom section.", "entries": []}),
        ]
    );
    assert_eq!(
        comment["examples"],
        json!([{"code": "assert true\n", "position": null, "runnable": false}])
    );
}

/// SDOC-2, SDOC-3 and SDOC-7. Markdown fences preserve literal headings
/// and apparent keys while ordinary headings retain their meaning.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn fenced_markdown_preserves_literal_headings_and_keys() {
    let root = scratch("documentation-fences");
    let source = write(
        &root,
        "fences.hgl",
        r#"module fences

/** Shows comment syntax.
~~~text
Args:
    sample: Shown literally.
Options:
    A literal authored heading.
~~~

````text
Returns:
    This is literal too.
```
Status:
    A shorter fence did not end this block.
````

Args:
    ~~~text
    not_a_parameter: Also literal.
    ~~~
    value: The parameter.
Returns:
    The value.
*/
export const fn show(value: i64) -> i64 => value
"#,
    );
    let checked = hgl(&["check", &source]);
    assert!(checked.status.success(), "{}", text(&checked.stderr));

    let model: Value = serde_json::from_slice(&document(&[&source])).unwrap();
    let show = declaration(module(&model, "fences"), "show");
    let comment = &show["documentation"];
    let fences = concat!(
        "~~~text\nArgs:\n    sample: Shown literally.\n",
        "Options:\n    A literal authored heading.\n~~~\n\n",
        "````text\nReturns:\n    This is literal too.\n```\n",
        "Status:\n    A shorter fence did not end this block.\n````"
    );
    assert_eq!(comment["summary"], "Shows comment syntax.");
    assert_eq!(
        comment["text"],
        format!(
            "Shows comment syntax.\n{fences}\n\nArgs:\n    ~~~text\n    not_a_parameter: Also literal.\n    ~~~\n    value: The parameter.\nReturns:\n    The value."
        )
    );
    assert_eq!(
        comment["sections"],
        json!([
            {"heading": null, "recognized": false, "text": fences, "entries": []},
            {
                "heading": "Args:",
                "recognized": true,
                "text": "~~~text\nnot_a_parameter: Also literal.\n~~~\nvalue: The parameter.",
                "entries": [{"key": "value", "text": "The parameter."}]
            },
            {"heading": "Returns:", "recognized": true, "text": "The value.", "entries": []}
        ])
    );
}

/// SDOC-4. Candidates follow their operator, including native candidates
/// and a candidate implemented in another module. The interface and each
/// candidate retain their own text, signature and source part.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn operator_candidates_keep_their_own_documentation() {
    let model: Value = serde_json::from_slice(&document(&[&fixture("doc")])).unwrap();
    let api = module(&model, "examples.apidoc");
    let operator = declaration(api, "shifted");
    assert_eq!(operator["kind"], "operator");
    assert_eq!(operator["exported"], true);
    assert_eq!(
        operator["documentation"]["summary"],
        "A public operator's own documentation."
    );
    assert_eq!(operator["configurationParameters"][0]["default"], "2");
    assert_eq!(operator["configurationParameters"][0]["name"], "offset");
    assert_eq!(operator["parameters"][0]["name"], "input");
    let candidates = operator["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 3);
    assert_eq!(candidates[0]["canonicalName"], operator["canonicalName"]);
    assert_eq!(candidates[0]["kind"], "candidate");
    assert_eq!(candidates[0]["parameters"][0]["type"], "i64");
    assert_eq!(candidates[0]["result"]["type"], "i64");
    assert_eq!(
        candidates[0]["documentation"]["summary"],
        "An integer candidate's text."
    );
    assert_eq!(candidates[0]["source"]["part"], "shifts");
    assert_eq!(candidates[1]["kind"], "nativeCandidate");
    assert_eq!(candidates[1]["result"]["type"], "f64");
    assert_eq!(
        candidates[1]["documentation"]["summary"],
        "A native floating candidate's text."
    );
    assert_eq!(candidates[2]["result"]["type"], "duration");
    assert_eq!(candidates[2]["source"]["module"], "examples.other");
    assert_eq!(
        candidates[2]["documentation"]["summary"],
        "An externally declared duration candidate."
    );
    assert_eq!(module(&model, "examples.other")["declarations"], json!([]));
}

/// SDOC-2 and LEX-15. Identical logical source, with roots reordered and
/// written elsewhere using CR and CRLF, gives the exact same UTF-8 bytes.
/// `--out` writes those bytes without also printing them.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn roots_location_newlines_and_destination_preserve_model_bytes() {
    let original = fixture("doc");
    let files = [
        (
            "api.hgl",
            hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/doc/api.hgl"),
            "\r\n",
        ),
        (
            "foreign.hgl",
            hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/doc/foreign.hgl"),
            "\r",
        ),
        (
            "parts/shift.hgl",
            hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/doc/parts/shift.hgl"),
            "\n",
        ),
    ];
    let relocated = scratch("relocated");
    for (name, source, ending) in files {
        write(&relocated, name, &source.replace('\n', ending));
    }
    // Add the two copies of the nested directory as roots in opposite
    // orders. Each copy has the same pair of relative roots.
    let first = document(&[&original, &fixture("doc/parts"), "--private"]);
    let second = document(&[
        &argument(&relocated.join("parts")),
        &argument(&relocated),
        "--private",
    ]);
    assert_eq!(first, second);
    assert_eq!(first.last(), Some(&b'\n'));
    assert!(!first.contains(&b'\r'));
    assert!(!text(&first).contains(&original));

    // The source walker reads a file only once, even when a root also
    // names it explicitly with a different spelling.
    let alias = argument(&relocated.join("parts/../parts/shift.hgl"));
    assert_eq!(
        document(&[&alias, &argument(&relocated), "--private"]),
        document(&[&original, "--private"])
    );

    let out = scratch("output").join("new");
    let output = hgl(&[
        "doc",
        &argument(&relocated),
        "--format",
        "json",
        "--out",
        &argument(&out),
        "--private",
    ]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    assert!(output.stdout.is_empty());
    assert_eq!(
        fs::read(out.join("documentation.json")).unwrap(),
        document(&[&original, "--private"])
    );
}

/// SDOC-4. Core is read from its own source root and exposes the interfaces,
/// modes and native candidates from that program.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn pinned_core_has_a_model_of_its_own_source_parts() {
    let core_root = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../spec/hgl_core/hgl");
    let core_root = argument(&core_root);
    let bytes = document(&[&core_root]);
    let model: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(model["modules"].as_array().unwrap().len(), 1);
    let core = module(&model, "core");
    assert_eq!(core["parts"][0]["source"]["file"], "core/core.hgl");
    assert!(core["parts"][0]["name"].is_null());
    let append = declaration(core, "append");
    assert_eq!(append["source"]["file"], "native/lists.hgl");
    assert_eq!(append["source"]["part"], "lists");
    assert_eq!(append["genericParameters"][0]["name"], "V");
    assert_eq!(append["parameters"][0]["type"], "list<V>");
    assert_eq!(append["parameters"][0]["var"], true);
    let add = declaration(core, "add_");
    assert_eq!(add["kind"], "operator");
    let candidates = add["candidates"].as_array().unwrap();
    assert!(candidates.iter().any(|candidate| {
        candidate["kind"] == "nativeCandidate"
            && candidate["parameters"][0]["type"] == "i64"
            && candidate["result"]["type"] == "i64"
            && candidate["source"]["part"] == "scalar_operators"
    }));
    assert!(
        core["declarations"]
            .as_array()
            .unwrap()
            .iter()
            .all(|declaration| declaration["exported"] == true)
    );
    assert!(!text(&bytes).contains("<core>/"));
}

/// SDOC-3. Analysis still rejects invalid documentation keys, with no
/// partially written model and with diagnostics on standard error.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_rejected_program_writes_diagnostics_instead_of_a_model() {
    let root = scratch("rejected");
    let source = write(
        &root,
        "rejected.hgl",
        "module rejected\n/**\nArgs:\n    missing: Documentation.\n*/\nexport const fn accepted(value: i64) -> i64 => value\n",
    );
    let out = root.join("output");
    let output = hgl(&["doc", &source, "--format", "json", "--out", &argument(&out)]);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).contains("doc.unknown_key"));
    assert!(output.stdout.is_empty());
    assert!(!out.exists());
}

/// TST-1 and SDOC-10: a test's candidate is private to the module's tests, and
/// the type identity in private documentation includes its owner.
/// GEN-8 and UNIT-3 (Spec #390 P1): an `instantiate` declaration exports
/// nothing. The module's public model has no declaration; its private
/// model has only the written ones, without the request.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn instantiate_exports_no_declaration() {
    let root = scratch("documentation-instantiate");
    let file = write(
        &root,
        "demo.counterfoil.hgl",
        hgl_test_paths::fixture!("crates/hgl_hgraph/tests/fixtures/demo.counterfoil.hgl"),
    );
    let public: Value = serde_json::from_slice(&document(&[&file])).unwrap();
    assert_eq!(
        module(&public, "demo.counterfoil")["declarations"],
        json!([])
    );
    let private: Value = serde_json::from_slice(&document(&[&file, "--private"])).unwrap();
    let mut names: Vec<_> = module(&private, "demo.counterfoil")["declarations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|declaration| {
            (
                declaration["kind"].as_str().unwrap(),
                declaration["name"].as_str().unwrap(),
            )
        })
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            ("function", "caption"),
            ("function", "posting"),
            ("operator", "countermark"),
            ("test", "counterfoil_values"),
        ]
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn test_local_declarations_are_not_part_of_an_operators_public_interface() {
    let file = fixture("test_local_declarations.hgl");
    let public: Value = serde_json::from_slice(&document(&[&file])).unwrap();
    let exported = module(&public, "demo.test_local_declarations");
    let candidates = declaration(exported, "classify")["candidates"]
        .as_array()
        .unwrap();
    assert_eq!(candidates.len(), 1);
    let mut exported_names: Vec<_> = exported["declarations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|declaration| declaration["name"].as_str().unwrap())
        .collect();
    exported_names.sort_unstable();
    assert_eq!(exported_names, ["classify", "relay", "render_relay"]);

    let private: Value = serde_json::from_slice(&document(&[&file, "--private"])).unwrap();
    let decls = module(&private, "demo.test_local_declarations")["declarations"]
        .as_array()
        .unwrap();
    let names = decls
        .iter()
        .filter(|decl| decl["kind"] == "struct" && decl["name"] == "Closed")
        .map(|decl| decl["canonicalName"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "demo.test_local_declarations::with_a_type::Closed",
            "demo.test_local_declarations::independent_types_and_operator::Closed",
            "demo.test_local_declarations::local_calendar::Closed",
        ]
    );
}

/// ERR-16, SDOC-1, SDOC-9 and SDOC-10: a module's or application's error codes
/// are omitted from the default exported interface and published with
/// `--private` along with their source part, attached comments and runnable
/// examples. Selectors with embedded `::` match bare and qualified forms while
/// rejecting trailing suffixes (TST-14).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn error_codes_preserve_comments_parts_and_examples() {
    let root = scratch("documentation-error-codes");
    write(
        &root,
        "orders.hgl",
        r#"module examples.orders

export const fn whole_lots(quantity: i64) -> result<i64, error> {
    if quantity % 100 != 0 {
        return err(error(message: "quantity must be whole lots", code: "order.lot"))
    }
    return ok(quantity // 100)
}
"#,
    );
    write(
        &root,
        "codes.hgl",
        r#"module examples.orders part codes

errors {
    /** The quantity is not a whole number of lots.

    Notes:
        Raised by `whole_lots`.
    Examples:
        ~~~hgl
        assert is_err(whole_lots(250))
        ~~~
    */
    "order.lot",
    "order.refused",
    /** A code containing a separator.

    Examples:
        ~~~hgl
        assert true
        ~~~
    */
    "desk::lot",
}
"#,
    );
    write(&root, "plain.hgl", "module examples.plain\n");
    write(
        &root,
        "app.hgl",
        r#"application examples.app

errors {
    /** Application refusal. */
    "app.failed",
}

fn entry() -> i64 => 1

run entry()
"#,
    );

    let root_arg = argument(&root);

    // SDOC-10, ERR-16: error codes are not exported, so default output omits
    // them for both modules and applications.
    let public: Value = serde_json::from_slice(&document(&[&root_arg])).unwrap();
    assert_eq!(public["schemaVersion"], 3);
    assert!(
        module(&public, "examples.orders")
            .get("errorCodes")
            .is_none()
    );
    assert!(module(&public, "examples.app").get("errorCodes").is_none());
    assert!(
        module(&public, "examples.plain")
            .get("errorCodes")
            .is_none()
    );

    // `--private` publishes module and application error codes (schema v2 and later).
    let private: Value = serde_json::from_slice(&document(&[&root_arg, "--private"])).unwrap();
    assert_eq!(private["schemaVersion"], 3);

    let orders = module(&private, "examples.orders");
    let codes = orders["errorCodes"].as_array().unwrap();
    assert_eq!(codes.len(), 3);
    assert_eq!(codes[0]["code"], "order.lot");
    assert_eq!(
        codes[0]["source"],
        json!({
            "module": "examples.orders",
            "part": "codes",
            "file": "codes.hgl",
            "line": 13,
            "column": 5
        })
    );
    assert_eq!(
        codes[0]["documentation"]["summary"],
        "The quantity is not a whole number of lots."
    );
    assert_eq!(
        codes[0]["documentation"]["sections"],
        json!([
            {"heading": "Notes:", "recognized": true, "text": "Raised by `whole_lots`.", "entries": []},
            {"heading": "Examples:", "recognized": true, "text": "~~~hgl\nassert is_err(whole_lots(250))\n~~~", "entries": []}
        ])
    );
    assert_eq!(
        codes[0]["documentation"]["examples"],
        json!([{"code": "assert is_err(whole_lots(250))\n", "position": 1, "runnable": true}])
    );
    assert_eq!(codes[1]["code"], "order.refused");
    assert_eq!(codes[1]["source"]["line"], 14);
    assert!(codes[1]["documentation"].is_null());
    assert_eq!(codes[2]["code"], "desk::lot");

    // Modules without an `errors` block omit `errorCodes` (schema v2 and later).
    let plain = module(&private, "examples.plain");
    assert!(plain.get("errorCodes").is_none());

    // UNIT-14, ERR-16: an application publishes its error codes with `--private`.
    let app = module(&private, "examples.app");
    let app_codes = app["errorCodes"].as_array().unwrap();
    assert_eq!(app_codes.len(), 1);
    assert_eq!(app_codes[0]["code"], "app.failed");
    assert_eq!(
        app_codes[0]["documentation"]["summary"],
        "Application refusal."
    );

    // SDOC-9, TST-14: qualified and bare selectors match runnable examples on
    // error codes, including codes containing `::`, while a trailing fragment
    // is rejected as an unknown selector.
    for (selector, expected) in [
        (
            "examples.orders::[error order.lot]#example-1",
            "examples.orders::[error order.lot]#example-1",
        ),
        (
            "[error desk::lot]#example-1",
            "examples.orders::[error desk::lot]#example-1",
        ),
        (
            "examples.orders::[error desk::lot]#example-1",
            "examples.orders::[error desk::lot]#example-1",
        ),
    ] {
        let listed = hgl(&["test", &root_arg, "--test", selector]);
        assert_eq!(listed.status.code(), Some(2), "{}", text(&listed.stderr));
        assert!(
            text(&listed.stdout).contains(&format!("not run  executable  {expected}\n")),
            "selector={selector}: {}",
            text(&listed.stdout)
        );
    }

    let suffix = hgl(&["test", &root_arg, "--test", "lot]#example-1"]);
    assert_eq!(suffix.status.code(), Some(1), "{}", text(&suffix.stdout));
    assert!(
        text(&suffix.stderr).contains("no test is named `lot]#example-1`"),
        "{}",
        text(&suffix.stderr)
    );
}

/// SDOC-2, SDOC-3 and SDOC-9: colon-ended text beside the opening `/**`
/// delimiter stays in `summary`, while headings on their own lines form
/// sections and opening-line `Examples:` fences stay non-runnable.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn colon_ended_opening_line_stays_in_summary_and_later_headings_keep_sections() {
    let extraction_source =
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/doc_extraction.hgl");
    let root = scratch("documentation-opening-colon");
    let extraction = write(&root, "extraction.hgl", extraction_source);
    let extraction_model: Value = serde_json::from_slice(&document(&[&extraction])).unwrap();
    let prose_example = &declaration(
        module(&extraction_model, "extraction_check"),
        "prose_example",
    )["documentation"];
    assert_eq!(
        prose_example["summary"],
        "Examples:\n    ~~~hgl\n    assert false\n    ~~~"
    );
    assert_eq!(
        prose_example["sections"],
        json!([{
            "heading": "Notes:",
            "recognized": true,
            "text": "The same-line heading remains prose in the model.",
            "entries": []
        }])
    );
    assert!(
        prose_example["examples"].is_null(),
        "{}",
        prose_example["examples"]
    );

    let source = write(
        &root,
        "opening.hgl",
        r#"module opening

/** Notes:
    Recognized spelling on the opening line.
Rules:
    Genuine later section.
*/
export const recognized_lead: i64 = 1

/** Custom phrase:
    Custom colon-ended opening summary.

Own custom:
    Indented body under an own-line custom heading.
Notes:
    Later recognized section.
*/
export const custom_lead: i64 = 2

/** Examples:
    ~~~hgl
    assert false
    ~~~
*/
export const opening_examples_fence: i64 = 3

/**
Own custom:
    Indented body.
Examples:
    ~~~hgl
    assert true
    ~~~
*/
export const own_line_controls: i64 = 4
"#,
    );
    let model: Value = serde_json::from_slice(&document(&[&source])).unwrap();
    let opening = module(&model, "opening");

    let recognized_lead = &declaration(opening, "recognized_lead")["documentation"];
    assert_eq!(
        recognized_lead["summary"],
        "Notes:\n    Recognized spelling on the opening line."
    );
    assert_eq!(
        recognized_lead["sections"],
        json!([{
            "heading": "Rules:",
            "recognized": true,
            "text": "Genuine later section.",
            "entries": []
        }])
    );

    let custom_lead = &declaration(opening, "custom_lead")["documentation"];
    assert_eq!(
        custom_lead["summary"],
        "Custom phrase:\n    Custom colon-ended opening summary."
    );
    assert_eq!(
        custom_lead["sections"],
        json!([
            {
                "heading": "Own custom:",
                "recognized": false,
                "text": "Indented body under an own-line custom heading.",
                "entries": []
            },
            {
                "heading": "Notes:",
                "recognized": true,
                "text": "Later recognized section.",
                "entries": []
            }
        ])
    );

    let opening_examples = &declaration(opening, "opening_examples_fence")["documentation"];
    assert_eq!(opening_examples["summary"], "Examples:");
    assert_eq!(
        opening_examples["sections"],
        json!([{
            "heading": null,
            "recognized": false,
            "text": "~~~hgl\nassert false\n~~~",
            "entries": []
        }])
    );
    assert_eq!(
        opening_examples["examples"],
        json!([{"code": "assert false\n", "position": null, "runnable": false}])
    );

    let controls = &declaration(opening, "own_line_controls")["documentation"];
    assert_eq!(controls["summary"], "");
    assert_eq!(
        controls["sections"],
        json!([
            {
                "heading": "Own custom:",
                "recognized": false,
                "text": "Indented body.",
                "entries": []
            },
            {
                "heading": "Examples:",
                "recognized": true,
                "text": "~~~hgl\nassert true\n~~~",
                "entries": []
            }
        ])
    );
    assert_eq!(
        controls["examples"],
        json!([{"code": "assert true\n", "position": 1, "runnable": true}])
    );

    let listed = hgl(&["test", &source]);
    assert_eq!(listed.status.code(), Some(2), "{}", text(&listed.stderr));
    let listing = text(&listed.stdout);
    assert!(
        listing.contains("not run  executable  opening::own_line_controls#example-1\n"),
        "{listing}"
    );
    assert!(!listing.contains("opening_examples_fence"), "{listing}");
}

/// SVC-2, SVC-3, SVC-10. Each interface and adaptor is documented under
/// its own kind, with the options it writes: `path` is written by none.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn services_are_documented_under_their_kinds() {
    let root = scratch("documentation-services");
    let source = write(
        &root,
        "services.hgl",
        concat!(
            "module services\n",
            "/** The count. */\n",
            "export feed ticks() -> i64\n",
            "export subscribe quotes(symbol: str) -> f64\n",
            "export request twice{timeout: duration = 1s}(value: i64) -> response<i64, i64>\n",
            "export publish audit(value: i64)\n",
            "export adaptor steady{level: i64 = 3} serves ticks { ticks = level }\n",
        ),
    );
    let model: Value = serde_json::from_slice(&document(&[&source])).unwrap();
    let services = module(&model, "services");
    for (name, kind, options, parameters) in [
        ("ticks", "feed", json!([]), json!([])),
        ("quotes", "subscribe", json!([]), json!(["symbol"])),
        ("twice", "request", json!(["timeout"]), json!(["value"])),
        ("audit", "publish", json!([]), json!(["value"])),
        ("steady", "adaptor", json!(["level"]), json!([])),
    ] {
        let found = declaration(services, name);
        let names = |list: &str| -> Value {
            let list = found[list].as_array().unwrap();
            list.iter().map(|each| each["name"].clone()).collect()
        };
        assert_eq!(found["kind"], kind);
        assert_eq!(names("configurationParameters"), options, "{name}");
        assert_eq!(names("parameters"), parameters, "{name}");
    }
    assert_eq!(
        declaration(services, "ticks")["documentation"]["summary"],
        "The count."
    );
}

/// SDOC-7, SDOC-9: authored headings remove their margin for shown
/// examples. Only the Examples fence takes a position.
#[test]
fn authored_heading_fences_preserve_example_order() {
    let source = fixture("doc_fences.hgl");
    let model: Value = serde_json::from_slice(&document(&[&source])).unwrap();
    let comment = &declaration(module(&model, "sample"), "x")["documentation"];
    assert_eq!(
        comment["examples"],
        json!([
            {"code":"assert true\n","position":null,"runnable":false},
            {"code":"assert true\n","position":1,"runnable":true}
        ])
    );
}

/// LEX-11, LEX-12, SDOC-3: clock and offset colons belong to the key.
#[test]
fn requirement_entries_preserve_temporal_literals() {
    let root = scratch("documentation-temporal-keys");
    let source = write(
        &root,
        "instants.hgl",
        r#"module instants

/** UTC instant.
Requires:
    t == @2024-01-01T00:00Z: UTC.
*/
export const fn at<const t: datetime>(v: i64) -> i64 requires t == @2024-01-01T00:00Z => v

/** Local instant.
Requires:
    t == @2024-01-01T01:00+01:00[Europe/Paris]: Paris.
*/
export const fn zoned<const t: zoned_datetime>(v: i64) -> i64
    requires t == @2024-01-01T01:00+01:00[Europe/Paris] => v
"#,
    );
    let model: Value = serde_json::from_slice(&document(&[&source])).unwrap();
    let instants = module(&model, "instants");
    for (name, key, description) in [
        ("at", "t == @2024-01-01T00:00Z", "UTC."),
        (
            "zoned",
            "t == @2024-01-01T01:00+01:00[Europe/Paris]",
            "Paris.",
        ),
    ] {
        let comment = &declaration(instants, name)["documentation"];
        assert_eq!(
            comment["sections"][0]["entries"],
            json!([{"key": key, "text": description}])
        );
    }
}
