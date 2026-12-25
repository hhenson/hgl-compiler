//! What the target writes for core's observations of a lifted call (LIFT-1 to
//! LIFT-22) and for its temporal `+` and `-` (TADD-1 to TADD-3). Core's own
//! cases run on the SDK in `hgl_build_tool check-core`; these tests hold the
//! code those runs rest on, so a change of it is seen without the SDK.

use super::{emit_with, keyed_unit};

/// The text of the node that the call of `helper` is lifted to: from its
/// comment to the end of its struct.
fn lifted_node<'a>(unit: &'a str, helper: &str) -> &'a str {
    let start = unit
        .find(&format!("// The call of `{helper}`"))
        .unwrap_or_else(|| panic!("no lifted call of `{helper}` in\n{unit}"));
    let node = &unit[start..];
    let end = node.find("\n    };").expect("the struct ends");
    &node[..end]
}

/// Asserts that `node` holds each of `written` and none of `absent`.
fn assert_node(node: &str, written: &[&str], absent: &[&str]) {
    for text in written {
        assert!(node.contains(text), "{text} not in\n{node}");
    }
    for text in absent {
        assert!(!node.contains(text), "{text} in\n{node}");
    }
}

/// LIFT-2, LIFT-4, LIFT-6, LIFT-8: a required input is one hgraph asks to be
/// valid; one with a default is read where it is valid and is the default
/// where it is not. The node has an `eval` and no start hook, so the default
/// alone evaluates nothing.
#[test]
fn a_default_stands_for_an_input_with_no_value() {
    let unit = keyed_unit(
        concat!(
            "module m\n",
            "const fn scale(value: f64, factor: f64 = 2.0) -> f64 => value * factor\n",
            "export fn scaled(value: f64, factor: f64) -> f64 => scale(value, factor)\n",
        ),
        "scale",
    );
    assert_node(
        lifted_node(&unit, "scale"),
        &[
            "::hgraph::In<\"value\", ::hgraph::TS<::hgraph::Float>> value_hgl",
            "::hgraph::In<\"factor\", ::hgraph::TS<::hgraph::Float>, ::hgraph::InputValidity::Unchecked> input_00_",
            "::hglrt::fn_valid(input_00_) ? ::hgraph::Float{::hglrt::checked_value(input_00_)} : ::hgraph::Float{2.0}",
        ],
        &["start(", "fn_admitted"],
    );
}

/// LIFT-5, LIFT-7, LIFT-16, LIFT-17, LIFT-18, LIFT-19: only an input that is
/// not valid takes the default, or null where there is none. A valid null is
/// read as any value is, and is what the helper is given.
#[test]
fn a_valid_null_is_given_as_it_is() {
    let unit = keyed_unit(
        concat!(
            "module m\n",
            "const fn probe(trigger: i64, value: f64? = 2.0) -> f64? => value\n",
            "const fn or_zero(trigger: i64, value: f64?) -> f64 {\n",
            "    if value == null { return 0.0 }\n",
            "    return value\n",
            "}\n",
            "export fn probed(trigger: i64, value: f64?) -> f64? => probe(trigger, value)\n",
            "export fn zeroed(trigger: i64, value: f64?) -> f64 => or_zero(trigger, value)\n",
        ),
        "nullable",
    );
    for (helper, fallback) in [("probe", "{2.0}"), ("or_zero", "{::std::nullopt}")] {
        let node = lifted_node(&unit, helper);
        assert_node(
            node,
            &[
                "::hgraph::InputValidity::Unchecked> input_",
                "::hglrt::fn_valid(input_",
                fallback,
            ],
            &["start("],
        );
    }
}

/// LIFT-1, LIFT-3, LIFT-9, LIFT-10, LIFT-14, LIFT-20, LIFT-21, LIFT-22: an
/// unsized list is read whole, as a value of its own, for one call of the
/// helper. Nothing asks its length or its elements, null, missing or none at
/// all.
#[test]
fn an_unsized_list_is_given_whole() {
    for element in ["f64", "f64?"] {
        let unit = keyed_unit(
            &format!(
                "module m\n\
                 const fn count_items(values: list<{element}>) -> i64 {{\n    \
                     var count = 0\n    \
                     for value in values {{ count += 1 }}\n    \
                     return count\n\
                 }}\n\
                 export fn counted(values: list<{element}>) -> i64 => count_items(values)\n"
            ),
            element,
        );
        let node = lifted_node(&unit, "count_items");
        assert_node(
            node,
            &["In<\"values\", "],
            &["fn_admitted", "all_valid", "for ("],
        );
        assert_eq!(node.matches("count_items_hgl(").count(), 1, "{node}");
    }
}

/// LIFT-11, LIFT-12, LIFT-13: a struct holds the helper back while it is valid and
/// not all valid, before a default is bound. The runtime's `fn_admitted`
/// takes an optional field that never published as null (END-7).
#[test]
fn a_struct_in_part_holds_the_helper_back() {
    let unit = keyed_unit(
        concat!(
            "module m\n",
            "struct Quote {\n    bid: i64\n    ask: i64\n    note: str?\n}\n",
            "const fn spread(quote: Quote) -> i64 => quote.ask - quote.bid\n",
            "const fn spread_or(pulse: i64, quote: Quote = Quote(bid: 0, ask: 1)) -> i64 =>\n",
            "    quote.ask - quote.bid\n",
            "export fn direct(quote: Quote) -> i64 => spread(quote)\n",
            "export fn defaulted(pulse: i64, quote: Quote) -> i64 => spread_or(pulse, quote)\n",
        ),
        "structs",
    );
    assert_node(
        lifted_node(&unit, "spread"),
        &["if (!::hglrt::fn_admitted(quote_hgl))"],
        &["Unchecked"],
    );
    let node = lifted_node(&unit, "spread_or");
    let held = node
        .find("&& !::hglrt::fn_admitted(input_")
        .unwrap_or_else(|| panic!("{node}"));
    let bound = node.find("[[maybe_unused]] const").expect("the binding");
    assert!(held < bound, "{node}");
}

/// TADD-1, TADD-2, TADD-3: with the option, core's node takes both operands though
/// neither need be valid, asks for both, the left and the right in that
/// order, and otherwise invalidates its output. Without it the value addition
/// is lifted, over two inputs that must be valid.
#[test]
fn an_identity_sum_admits_one_operand() {
    let files = |option: &str| {
        let source = format!("module m\nexport fn sum(a: i64, b: i64) -> i64 => a +{option} b\n");
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        assert_eq!(emitted.reported, Vec::<String>::new(), "{option}");
        emitted.output.files
    };
    let text = |files: &[hgl_hgraph::File], path: &str| {
        let file = files.iter().find(|file| file.path == path);
        file.unwrap_or_else(|| panic!("{path} is written"))
            .text
            .clone()
    };
    let plain = text(&files(""), "modules/mod-m.cpp");
    assert_node(lifted_node(&plain, "add_"), &["In<"], &["Unchecked"]);

    let identity = files("{invalid: .identity}");
    let caller = text(&identity, "modules/mod-m.cpp");
    assert!(!caller.contains("lifted (FN-6)"), "{caller}");
    let core = text(&identity, "modules/mod-core.cpp");
    let name = core
        .find("static constexpr auto name = \"core::add_[i64_i64_core__InvalidInputPolicy_identity]\"")
        .unwrap_or_else(|| panic!("{core}"));
    let mut node = &core[name..];
    // Each in the order the rule gives the cases.
    for written in [
        "::hgraph::InputValidity::Unchecked> lhs_hgl",
        "::hgraph::InputValidity::Unchecked> rhs_hgl",
        "if (::hglrt::fn_valid(lhs_hgl) && ::hglrt::fn_valid(rhs_hgl))",
        "if (::hglrt::fn_valid(lhs_hgl))",
        "if (::hglrt::fn_valid(rhs_hgl))",
        "::hglrt::fn_invalidate(out_)",
    ] {
        let at = node
            .find(written)
            .unwrap_or_else(|| panic!("{written} not in\n{node}"));
        node = &node[at + written.len()..];
    }
}
