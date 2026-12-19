//! String append plans through the ordinary emit and SDK drivers.

#[cfg(feature = "nightly")]
use std::fs;

#[cfg(feature = "nightly")]
use super::argument;
use super::{hgl_in, scratch, sdk_named, text, write};

const SOURCE: &str = include_str!("../../../hgl_hgraph/tests/fixtures/demo.string_append.hgl");

/// TYPE-1 and EXPR-3: the loop appends directly, and safe chains do not
/// build any concatenation. Other places keep their selected operation.
#[cfg(feature = "nightly")]
#[test]
fn emits_a_string_append_without_concatenating_the_prefix() {
    let root = scratch("string-append-emit");
    let source = write(&root, "demo.string_append.hgl", SOURCE);
    let out = root.join("out");
    let output = hgl_in(
        &[
            "emit",
            &source,
            "--target",
            "hgraph",
            "--out",
            &argument(&out),
        ],
        &[],
        &[],
    );
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let written = fs::read_to_string(out.join("modules/mod-demo-string_append.cpp")).unwrap();

    let (_, loop_body) = written.split_once("// join_pieces(").unwrap();
    let (loop_body, _) = loop_body.split_once("return text_hgl;").unwrap();
    assert!(
        loop_body.contains("text_hgl.append(item_hgl);"),
        "{loop_body}"
    );
    assert!(!loop_body.contains("add__str_str"), "{loop_body}");

    let (_, joined) = written.split_once("// joined(").unwrap();
    let (joined, _) = joined.split_once("return text_hgl;").unwrap();
    let mut remaining = joined;
    for letter in "abc0123456789".chars() {
        let append = format!("text_hgl.append(::hgraph::Str{{\"{letter}\"}});");
        let (_, next) = remaining
            .split_once(&append)
            .unwrap_or_else(|| panic!("{joined}"));
        remaining = next;
    }
    assert!(!joined.contains("add__str_str"), "{joined}");

    for place in [
        "saved_hgl",
        "held_hgl",
        "record_hgl.text_hgl",
        "::hglrt::item(items_hgl, 0)",
    ] {
        assert!(
            written.contains(&format!("{place} = ::hglrt::add__str_str(")),
            "{place}"
        );
    }
    assert!(written.contains("text_hgl = ::hglrt::add__str_str(text_hgl, ::hgraph::Str{\"+\"});"));
}

/// FMT-5: each ordinary Core collection conversion gathers its parts in
/// one traversal and joins them, with no text of its own that grows in the
/// traversal, and the join appends each piece to one buffer in place.
#[cfg(feature = "nightly")]
#[test]
fn core_collection_conversions_append_in_place() {
    let root = scratch("collection-append-emit");
    let source = write(
        &root,
        "collections.hgl",
        r#"module collections
const fn render(a: list<i64>, b: list<i64, 2>, c: list<i64?>, d: list<i64?, 2>,
          e: set<i64>, f: dict<str, i64>, g: dict<str, i64?>) -> list<str> =>
    [convert<str>(a), convert<str>(b), convert<str>(c), convert<str>(d),
     convert<str>(e), convert<str>(f), convert<str>(g)]
"#,
    );
    let out = root.join("out");
    let output = hgl_in(
        &[
            "emit",
            &source,
            "--target",
            "hgraph",
            "--out",
            &argument(&out),
        ],
        &[],
        &[],
    );
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let written =
        fs::read_to_string(out.join("modules/mod-core.part-collection_text.cpp")).unwrap();

    let join = "join_1str_1list_1str_1_1hgl";

    // Fixed lists convert as lists, so seven arguments select five
    // instances: two lists, a set and two dictionaries.
    let mut conversions = 0;
    for candidate in written.split("// convert<").skip(1) {
        let signature = candidate.lines().next().unwrap();
        if !signature.contains("module core part collection_text") {
            continue;
        }
        let (candidate, _) = candidate
            .split_once("\n}  // namespace")
            .unwrap_or_else(|| panic!("{candidate}"));
        assert_eq!(candidate.matches("for (").count(), 1, "{candidate}");
        assert!(!candidate.contains("text_hgl"), "{candidate}");
        assert!(
            candidate.contains(".emplace_back(")
                || candidate.contains("fn_append<::hgraph::Str>(parts_hgl, "),
            "{candidate}"
        );
        assert!(
            candidate.contains(join)
                || candidate.contains("collection_text_set_parts_hgl(parts_hgl)")
                || candidate.contains("collection_text_dict_parts_hgl(parts_hgl)"),
            "{candidate}"
        );
        conversions += 1;
    }
    assert_eq!(conversions, 5);

    for parts in ["collection_text_set_parts(", "collection_text_dict_parts("] {
        let (_, helper) = written
            .split_once(&format!("// {parts}"))
            .unwrap_or_else(|| panic!("{written}"));
        let (helper, _) = helper.split_once("\n}\n").unwrap();
        assert!(helper.contains(join), "{helper}");
    }

    let core = fs::read_to_string(out.join("modules/mod-core.cpp")).unwrap();
    let (_, joined) = core
        .split_once("// join{separator: str = ...}(pieces: ...list<str>)")
        .unwrap_or_else(|| panic!("{core}"));
    let (joined, _) = joined.split_once("return text_hgl;").unwrap();
    assert!(joined.contains("text_hgl.append(prefix_hgl);"), "{joined}");
    assert!(joined.contains("text_hgl.append(piece_hgl);"), "{joined}");
    assert!(!joined.contains("add__str_str"), "{joined}");
}

/// TYPE-1 and EXPR-3: in-place append preserves the result, including
/// self-reads, saved aliases, RHS writes, and nested functions.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn string_append_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("string-append-sdk");
    let source = write(&root, "demo.string_append.hgl", SOURCE);
    let output = hgl_in(&["test", &source, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 3 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
