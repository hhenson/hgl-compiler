//! `ref` parameters and results, and the children they designate (FN-16,
//! TIME-10).

use super::{assert_goldens, emit_with, in_order, module};

/// FN-16, TIME-10: a `ref` parameter is hgraph's `REF` input and a `ref`
/// result its `REF` output, which the wiring function gives as a
/// connection of T; returning a whole `ref` parameter publishes what it
/// designates; an input that is no `ref` parameter, designated, is given
/// to the node again as a `REF` input it follows, and its state keeps
/// which one the result follows. Everything is written, and each test can
/// be run.
#[test]
fn references_are_written() {
    let emitted = emit_with(
        &[(
            "demo.references.hgl",
            include_str!("../../../hgl_cli/tests/hgraph/fixtures/temporal/demo.references.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.references", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-references.cpp")
        .unwrap()
        .text;
    for written in [
        // A `ref` parameter, passive where no handler subscribes to it,
        // and required by no header that names no validity selector: one
        // that holds no reference keeps no handler from running (FN-16,
        // the owner's decision of 2026-11-21).
        "::hgraph::In<\"low\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> low_hgl",
        // A header that asks `valid(target)` requires it (TIME-3).
        "::hgraph::In<\"take\", ::hgraph::TS<::hgraph::Bool>, ::hgraph::InputValidity::Unchecked> take_hgl, [[maybe_unused]] ::hgraph::In<\"target\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputActivity::Passive> target_hgl",
        // FN-16: "Returning a whole `ref` parameter samples its current
        // designation when the `return` executes".
        "out_.set(::hglrt::designation(high_hgl));",
        // "a `ref` result is a connection of T to whoever reads it".
        "(wiring_, flag_hgl, ::hglrt::designated(wiring_, low_hgl), ::hglrt::designated(wiring_, high_hgl)).as<::hgraph::TS<::hgraph::Int>>()",
        // An input designated is given again, and followed.
        "(wiring_, flag_hgl, low_hgl, high_hgl, ::hglrt::designated(wiring_, low_hgl), ::hglrt::designated(wiring_, high_hgl)).as<::hgraph::TS<::hgraph::Int>>()",
        "::hgraph::In<\"designated:low\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_01_",
        "if (designates_ == 0 && (::hglrt::ticked(designated_01_) || !designated_01_.valid()))",
        // FN-16: a position of a fixed list designated, `items[idx]`: each
        // position given again, the index checked, and the one it names
        // published.
        "(wiring_, idx_hgl, items_hgl, ::hglrt::designated(wiring_, ::hglrt::element_port(items_hgl, 0)), ::hglrt::designated(wiring_, ::hglrt::element_port(items_hgl, 1)))",
        "::hgraph::In<\"designated:items[1]\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_01_1_",
        "= ::hglrt::designated_position(::hglrt::checked_whole(idx_hgl), 2);",
        "out_.set(::hglrt::designation_of(position_00_, designated_01_0_, designated_01_1_));",
        // EXPR-7: a dictionary's entry selected in a graph, the library's
        // node whose result designates it, given as a connection of the
        // entry; a value key a constant connection.
        "::hglrt::shared_node<::hglrt::SelectedEntry<::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>, ::hgraph::TS<::hgraph::Str>, ::hgraph::TS<::hgraph::Int>>>(wiring_, ",
        ".as<::hgraph::TS<::hgraph::Int>>();",
        "::hglrt::constant<::hgraph::Str>(wiring_, ::hgraph::Str{\"A\"})",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
}

/// FN-16: a `ref` result designates a child of a `ref` parameter, a
/// position of a tuple and of a growing list, as of an ordinary input:
/// each is given to the node again, and none is reported.
#[test]
fn child_designations_are_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "struct Pair { left: i64\n right: i64 }\n",
                "\n",
                "fn route(idx: i64, ref items: list<i64, 3>) -> ref i64 {\n",
                "    when modified(idx) { return items[idx] }\n",
                "}\n",
                "\n",
                "fn ref_field(ref pair: Pair) -> ref i64 {\n",
                "    when valid([]) { return pair.left }\n",
                "}\n",
                "\n",
                "fn both(idx: i64, items: list<i64, 3>) -> ref list<i64, 3> {\n",
                "    when modified(idx) { return items }\n",
                "}\n",
                "\n",
                "fn mixed(idx: i64, items: list<i64, 3>) -> ref i64 {\n",
                "    when modified(idx) { return items[idx] }\n",
                "}\n",
                "\n",
                "fn tuple_position(data: tuple<i64, i64>) -> ref i64 {\n",
                "    when valid([]) { return data[1] }\n",
                "}\n",
                "\n",
                "fn growing(idx: i64, data: list<i64>) -> ref i64 {\n",
                "    when modified(idx) { return data[idx] }\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    for written in [
        // A position of a `ref` list: each given again, as an input's is.
        "::hgraph::In<\"designated:items[1]\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_01_1_",
        // A field of a `ref` struct.
        "::hgraph::In<\"designated:pair.0\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_00_f0_",
        "::hglrt::field_port<0>(pair_hgl)",
        // A position of a tuple, as a field is.
        "::hgraph::In<\"designated:data.1\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_00_f1_",
        "::hglrt::field_port<1>(data_hgl)",
        // FN-16, MAP-8, TIME-10: a missing position can be invalid without
        // reporting either event. The chosen path publishes an empty reference.
        "if (designates_ == 0 && (::hglrt::ticked(designated_00_f1_) || !designated_00_f1_.valid()))",
        "out_.set(::hglrt::designation(designated_00_f1_));",
        // A position of a growing list, read when the `return` runs.
        "::hgraph::In<\"designated:data[]\", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_01_elem_",
        "::hglrt::designate_element(designated_01_elem_, ::hglrt::checked_whole(idx_hgl), state_.modify().designated_01_elem_, out_);",
        "::hglrt::refresh_element_designation(designated_01_elem_, state_.modify().designated_01_elem_, out_);",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
}

/// EXPR-9, TYPE-10: an inner list literal's structural port is held before
/// the next entry is composed (EXPR-2). It names its port type, since a
/// `const auto` declaration cannot take a bare brace list.
#[test]
fn a_held_list_literal_port_names_its_type() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn nested(value: i64) -> list<list<i64, 2>, 2> =>\n",
                "    [[value, value + 1], [value + 2, value]]\n",
                "\n",
                "test observed { assert eval nested([2]) == [[[2, 3], [4, 2]]] }\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let pair = "::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>";
    for held in ["port_04_", "port_08_"] {
        let written = format!("const auto {held} = ::hgraph::Port<{pair}>{{&wiring_, ");
        assert!(unit.contains(&written), "{written} in\n{unit}");
    }
    assert!(!unit.contains("= {&wiring_"), "{unit}");
    assert_eq!(emitted.blocked("observed"), None);
}

/// EXPR-7: a child of a fixed list selected by a live index,
/// `values[index]`, is a node of its own (`element_port` of the index's
/// port), which a reader follows as the index ticks (TIME-10). Where the
/// list and the index may both fail, the list is wired first, held as a
/// port (EXPR-2). A growing list's child at a live index is a node that
/// resolves the index against the current length (GEN-21, #2171).
#[test]
fn a_live_index_selects_a_lists_child() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn item(values: list<i64, 2>, index: i64) -> i64 => values[index]\n",
                "\n",
                "fn keep(values: list<i64, 2>) -> list<i64, 2> => values\n",
                "\n",
                "fn pick(index: i64) -> i64 => index\n",
                "\n",
                "fn held(values: list<i64, 2>, index: i64) -> i64 => keep(values)[pick(index)]\n",
                "\n",
                "fn grow(values: list<i64>, index: i64) -> i64 => values[index]\n",
                "\n",
                "test observed { assert eval item(values: [[4, 8], [5, 12]], index: [0, 1]) == [4, 12] }\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    for written in [
        // The child wired as a node of its own at the live index.
        "return ::hglrt::element_port(values_hgl, index_hgl);",
        // The list wired first, held as a port, where either side may
        // fail (EXPR-2).
        "const auto port_00_ = ::hgl::m_hgl::m_::w_::keep_hgl(wiring_, values_hgl);",
        "const auto port_01_ = ::hgl::m_hgl::m_::w_::pick_hgl(wiring_, index_hgl);",
        "return ::hglrt::element_port(port_00_, port_01_);",
        // The growing list's child, by a node on the list and the index.
        "::hglrt::shared_node<::hglrt::SelectedElement<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>, ::hgraph::TS<::hgraph::Int>, ::hgraph::TS<::hgraph::Int>>>(wiring_, values_hgl, index_hgl).as<::hgraph::TS<::hgraph::Int>>();",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
    // The test runs: the target writes the whole program's C++.
    assert_eq!(emitted.blocked("observed"), None);
}

/// FN-16, TIME-10: an ordinary struct input's field, nested field, or
/// multiple fields designated by a `ref` result follow `hglrt::field_port`.
#[test]
fn struct_field_reference_designations_are_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Pair { left: i64\n right: i64 }\n",
                "struct Outer { inner: Pair\n note: i64? }\n",
                "fn pick(flag: bool, input: Pair) -> ref i64 {\n",
                "    when valid(flag) {\n",
                "        if flag { return input.left }\n",
                "        return input.right\n",
                "    }\n",
                "}\n",
                "fn deep(input: Outer) -> ref i64 {\n",
                "    when valid([]) { return input.inner.right }\n",
                "}\n",
                "fn opt(input: Outer) -> ref i64? {\n",
                "    when valid([]) { return input.note }\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    for written in [
        "::hgraph::In<\"designated:input.0\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_01_f0_",
        "::hgraph::In<\"designated:input.1\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_01_f1_",
        "::hglrt::designated(wiring_, ::hglrt::field_port<0>(input_hgl)), ::hglrt::designated(wiring_, ::hglrt::field_port<1>(input_hgl))",
        "::hgraph::In<\"designated:input.0.1\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_00_f0_1_",
        "::hglrt::field_port<1>(::hglrt::field_port<0>(input_hgl))",
        "::hgraph::In<\"designated:input.1\", ::hgraph::REF<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>, ::hgraph::InputValidity::Unchecked> designated_00_f1_",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
}

/// FN-16: the follower slot of every field follows first use, even on a wide node.
#[test]
fn wide_reference_selector_keeps_field_slots() {
    use hgl_hgraph_plan::references::follow::CANDIDATE_WALKS;
    use hgl_lower::nodes::{OBSERVED_WALK_PARAMETERS, OBSERVED_WALKS};

    let mut source = String::from("module m\nstruct Row {\n");
    for i in 0..200 {
        source.push_str(&format!("f{i}: i64\n"));
    }
    source.push_str("}\nfn pick(i: i64, input: Row) -> ref i64 {\nwhen valid(i) {\n");
    for i in (1..200).rev() {
        source.push_str(&format!("if i == {i} {{ return input.f{i} }}\n"));
    }
    source.push_str("return input.f0\n}\n}\n");
    CANDIDATE_WALKS.set(0);
    OBSERVED_WALK_PARAMETERS.set(Some(&["i", "input"]));
    OBSERVED_WALKS.set(0);
    let unit = super::module(&source);
    // FN-16: lowering walks the body once, and the inputs, the wiring with its
    // split of routes and each return take what it found. Rebuilding at each return used to add
    // another 200 walks of the same body.
    assert_eq!(CANDIDATE_WALKS.get(), 1);
    // TIME-10: pick is not called, so lowering needs no callee summary for it.
    // Its reader and split wiring share one actual analysis; a repeat would make two.
    assert_eq!(OBSERVED_WALKS.get(), 1);
    let mut lines = unit.lines().map(str::trim);
    let mut slots = 0;
    while let Some(line) = lines.next() {
        if line == format!("designates_ = {slots};") {
            assert_eq!(
                lines.next().unwrap(),
                format!(
                    "out_.set(::hglrt::designation(designated_01_f{}_));",
                    199 - slots
                )
            );
            slots += 1;
        }
    }
    assert_eq!(slots, 200);
}

/// TIME-7, END-5: one evaluation holds the designations of a `ref` result that a
/// path can write twice, whatever its type, and the node's state takes the input
/// followed at each write.
#[test]
fn repeated_designations_share_an_evaluation() {
    for ty in ["i64", "list<i64>", "dict<str, i64>", "Pair"] {
        let unit = module(&format!(
            "module m
struct Pair {{ a: i64
    b: i64 }}
export fn twice(low: {ty}, ref high: {ty}) -> ref {ty} {{
    inject out
    when valid([]) {{
        out = low
        out = high
        return low
    }}
}}
"
        ));
        assert_eq!(unit.matches("Evaluation<").count(), 1, "{ty}:\n{unit}");
        in_order(
            &unit,
            &[
                "::hglrt::FollowedInput designates_{state_.modify().designates_};",
                "const auto refresh_ = ::hglrt::after_eval([&]",
                // A write or a clear decides over the refresh, a repeat too.
                "if (designates_.written())",
                "::hglrt::publish_designation(out_, ::hglrt::designation(designated_00_));",
                "::hglrt::ReferenceEvaluation<decltype(out_)> reference_evaluation_{out_};",
                "reference_evaluation_.run([&](auto& out_) {",
                "designates_ = 0;",
                "out_.set(::hglrt::designation(designated_00_));",
                "designates_ = -1;",
                "out_.set(::hglrt::designation(high_hgl));",
                "designates_ = 0;",
                "out_.set(::hglrt::designation(designated_00_));",
                "return;",
                "        });",
            ],
        );
    }
}

/// TIME-7: a path that designates once publishes it where it is made.
#[test]
fn alternative_designations_stay_direct() {
    let unit = module(
        "module m
export fn once(flag: bool, low: i64, high: i64) -> ref i64 {
    inject out
    when modified(flag) {
        if flag { return high }
        out = low
    }
}
",
    );
    assert!(!unit.contains("Evaluation<"), "{unit}");
    // One for each branch. The refresh of each input gives no repeat.
    assert_eq!(unit.matches("out_.set(").count(), 2, "{unit}");
    let refreshed = "::hglrt::publish_designation(out_, ";
    assert_eq!(unit.matches(refreshed).count(), 2, "{unit}");
}

/// TIME-9: the time of a part of a `ref` result is that of the reference before
/// the evaluation, so a node that asks for it holds a single write too.
#[test]
fn a_reference_result_is_asked_for_the_time_of_a_part() {
    let unit = module(
        "module m
struct Pair { a: i64
    b: i64 }
export fn asked(low: Pair) -> ref Pair {
    inject out
    when valid([]) {
        if last_modified(out.a) == null { out = low }
    }
}
",
    );
    in_order(
        &unit,
        &[
            "::hglrt::ReferenceEvaluation<decltype(out_)> reference_evaluation_{out_};",
            "::hglrt::fn_last_modified(::hglrt::child<0>(out_))",
            "out_.set(::hglrt::designation(designated_00_));",
        ],
    );
}
