//! String append plans through the ordinary emit and SDK drivers.

use std::fs;

use super::{argument, hgl_in, scratch, text, write};

const SOURCE: &str = hgl_test_paths::fixture!(
    "crates/hgl_cli/tests/hgraph/fixtures/full/places/demo.string_append.hgl"
);
const OTHER_PLACES: &str =
    hgl_test_paths::fixture!("spec/hgl_core/tests/conformance/runtime/string_append.hgl");

/// TYPE-1 and EXPR-3: the loop appends directly, and safe chains do not
/// build any concatenation. Other places keep their selected operation.
#[test]
fn emits_a_string_append_without_concatenating_the_prefix() {
    let root = scratch("string-append-emit");
    // Drop Core's module header so both sets of appends emit into the same C++ file.
    let (_, places) = OTHER_PLACES.split_once('\n').expect("Core module header");
    let source = write(
        &root,
        "demo.string_append.hgl",
        &format!("{SOURCE}\n{places}"),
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

    // ERR-17.3: the operation is called in a lambda that holds its place in
    // the source, and what the lambda gives is assigned.
    for (place, read) in [
        ("saved_hgl", "saved_hgl, ::hglrt::checked_whole(input_hgl)"),
        ("held_hgl", "held_hgl, ::hglrt::checked_whole(input_hgl)"),
        (
            "record_hgl.text_hgl",
            "record_hgl.text_hgl, ::hgraph::Str{\"f\"}",
        ),
        ("    text_hgl", "text_hgl, ::hgraph::Str{\"+\"}"),
    ] {
        let (_, assigned) = written
            .split_once(&format!("{place} = [&]() -> decltype(auto) {{"))
            .unwrap_or_else(|| panic!("{place}"));
        let (assigned, _) = assigned.split_once("}();").unwrap();
        assert!(
            assigned.contains(&format!("return ::hglrt::add__str_str({read});")),
            "{place}: {assigned}"
        );
    }
    // EXPR-7, ERR-17.3: a place that may fail is looked up after its operand.
    let (_, element) = written
        .split_once("\n    ::hglrt::item(items_hgl, 0, ")
        .unwrap();
    let (element, _) = element
        .split_once("::hglrt::testing::statement();")
        .unwrap();
    let (_, element) = element
        .split_once(" = [&] { const ::hgraph::Str argument_01_ = ::hgraph::Str{\"e\"}; ")
        .unwrap_or_else(|| panic!("{element}"));
    assert!(
        element.starts_with("const ::hgraph::Str& argument_00_ = ::hglrt::item(items_hgl, 0, ")
            && element.contains("return ::hglrt::add__str_str(argument_00_, argument_01_);"),
        "{element}"
    );
}

/// The only `for` loop of an emitted C++ function: its header (up to the
/// first `)`), its body between the matching braces, and
/// the function's text outside the loop. The bodies read here hold no
/// brace inside a string literal, so counting braces finds the loop's end.
fn only_loop(function: &str) -> (&str, &str, String) {
    assert_eq!(function.matches("for (").count(), 1, "{function}");
    let at = function.find("for (").unwrap();
    let header_end = at + function[at..].find(')').unwrap();
    let open = header_end + function[header_end..].find('{').unwrap();
    let mut depth = 0;
    let close = function[open..]
        .char_indices()
        .find_map(|(offset, c)| {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            (depth == 0).then_some(open + offset)
        })
        .unwrap_or_else(|| panic!("{function}"));
    let header = &function[at..header_end];
    let outside = format!("{}{}", &function[..at], &function[close + 1..]);
    (header, &function[open + 1..close], outside)
}

/// Whether `statement` passes `variable` to an instance of Core's
/// `collection_text_member`, whose mangled namespace is
/// `collection_text_member_...` or, for a nullable member,
/// `collection_1text_1member_...`.
fn converts_member(statement: &str, variable: &str) -> bool {
    statement
        .match_indices(&format!("({variable})"))
        .any(|(at, _)| {
            let call = statement[..at].rsplit(' ').next().unwrap_or("");
            let (namespace, _) = call.rsplit_once("::of_").unwrap_or(("", ""));
            let segment = namespace.rsplit("::").next().unwrap_or("");
            segment.starts_with("collection_text_member_")
                || segment.starts_with("collection_1text_1member_")
        })
}

/// The checks of `core_collection_conversions_append_in_place` tell a
/// gather that appends an empty string per member from one that appends
/// the member's conversion, and a join whose appends follow its loop from
/// one whose appends are inside it.
#[test]
fn the_append_checks_reject_an_empty_part_and_an_append_after_the_loop() {
    let gathered = "for (const auto& item_hgl : value_hgl) {\n\
        parts.emplace_back(::a::collection_text_member_T_hgl_d1_::of_i64_hgl(item_hgl));\n}";
    let (_, body, _) = only_loop(gathered);
    assert!(converts_member(body, "item_hgl"));
    let empty = "for (const auto& item_hgl : value_hgl) {\n\
        parts.emplace_back(::hgraph::Str{\"\"});\n}";
    let (_, body, _) = only_loop(empty);
    assert!(!converts_member(body, "item_hgl"));
    let after = "for (const ::hgraph::Str& piece_hgl : pack_hgl)\n{\n    prefix_hgl = separator_hgl;\n}\n\
        text_hgl.append(prefix_hgl);\ntext_hgl.append(piece_hgl);\n";
    let (_, body, outside) = only_loop(after);
    assert!(!body.contains("text_hgl.append(piece_hgl);"));
    assert!(outside.contains(".append("));
}

/// FMT-5: each ordinary Core collection conversion gathers its parts in
/// one traversal that appends, in place, each member's own conversion,
/// with no text of its own; the join appends each piece to one buffer in
/// place, inside its loop.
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
        assert!(!candidate.contains("text_hgl"), "{candidate}");
        let (header, body, outside) = only_loop(candidate);
        // The gather traversal's one in-place append, of a list
        // comprehension or of `append(parts, ...)`, which holds the converted
        // member first (ERR-17.3) and takes `parts` by reference.
        let appends: Vec<&str> = body
            .lines()
            .filter(|line| {
                line.contains(".emplace_back(")
                    || line
                        .split_once("; auto& ")
                        .and_then(|(_, place)| place.split_once(" = parts_hgl; "))
                        .is_some_and(|(place, call)| {
                            call.contains(&format!("fn_append<::hgraph::Str>({place}, "))
                        })
            })
            .collect();
        assert_eq!(appends.len(), 1, "{body}");
        assert!(!outside.contains(".emplace_back("), "{candidate}");
        assert!(!outside.contains("fn_append<"), "{candidate}");
        // Each loop variable, a dictionary's key and value both, is
        // converted by the member conversion in that append.
        let (declaration, _) = header.split_once(" : ").unwrap();
        let declaration = declaration.replace("[[maybe_unused]] ", "");
        let variables: Vec<&str> = match declaration.split_once('[') {
            Some((_, names)) => names.trim_end_matches(']').split(", ").collect(),
            None => vec![declaration.rsplit(['&', ' ']).next().unwrap()],
        };
        assert!(!variables.is_empty(), "{header}");
        for variable in variables {
            assert!(converts_member(appends[0], variable), "{variable}: {body}");
        }
        assert!(
            outside.contains(join)
                || outside.contains("collection_text_set_parts_hgl(parts_hgl)")
                || outside.contains("collection_text_dict_parts_hgl(parts_hgl)"),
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
    // UNIT-11, FMT-5: the selected operator reaches the ordinary helpers
    // and join across parts. The unrelated logging functions stay out.
    assert!(!core.contains("log_debug_hgl"));
    assert!(!out.join("modules/mod-core.part-calendar.cpp").exists());
    let (_, joined) = core
        .split_once("// join{separator: str = ...}(pieces: ...list<str>)")
        .unwrap_or_else(|| panic!("{core}"));
    let (joined, _) = joined.split_once("return text_hgl;").unwrap();
    let (_, body, outside) = only_loop(joined);
    assert!(body.contains("text_hgl.append(prefix_hgl);"), "{body}");
    assert!(body.contains("text_hgl.append(piece_hgl);"), "{body}");
    assert!(!outside.contains(".append("), "{joined}");
    assert!(!joined.contains("add__str_str"), "{joined}");
}
