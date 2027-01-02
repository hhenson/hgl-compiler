//! MAP-10: the C++ of a native `map` of a function that gives no result.
//! MAP-4: the key type of one with a result is here beside it, and MAP-2: the
//! dictionary that a split set is written as.

use super::emit_with;

const SOURCE: &str = r#"module m
publish audit(event: i64)
feed seen() -> i64
fn total(events: dict<requestor_id, i64>) -> i64 { when modified(events) { return 1 } }
adaptor journal serves audit, seen { seen = total(audit.event) }

fn noted(key: str, value: i64, by: i64) { when { debug_print("{} {}", key, value * by) } }
fn plain(value: i64) { when { debug_print("{}", value) } }
fn keyed(items: dict<str, i64>, by: i64, only: set<str>) { map{keys: only}(noted, items, by) }
fn placed(items: list<i64>) { map(plain, items) }
test plain_maps {
    eval keyed([], [], [])
    eval placed([])
}
"#;

fn unit(more: &str) -> String {
    let emitted = emit_with(
        &[("m.hgl", &format!("{SOURCE}{more}"))],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let files = &emitted.output.files;
    let unit = files.iter().find(|file| file.path == "modules/mod-m.cpp");
    unit.expect("the module's unit").text.clone()
}

/// MAP-5, MAP-6, MAP-10: hgraph's `map_sink_` takes what `map_` does, its child
/// gives nothing, and there is no result to publish.
#[test]
fn a_map_with_no_result_is_a_sink() {
    let text = unit("");
    assert!(!text.contains("#include <hgraph/types/graph_wiring.h>"));
    assert_eq!(
        text.matches("::hgraph::compiled::map_sink_(").count(),
        2,
        "{text}"
    );
    for (written, times) in [
        ("::hglrt::explicit_map_keys(", 1),
        ("::hgraph::MapKeyArg::First", 1),
        ("::hgraph::MapKeyArg::None, ::std::nullopt)", 1),
        (
            "static void compose(::hgraph::Wiring& wiring_, ::hgraph::Port<",
            2,
        ),
        ("::hgraph::compiled::map_(", 0),
        ("keyed_map_child_result", 0),
        ("published_map_", 0),
    ] {
        assert_eq!(text.matches(written).count(), times, "{written}\n{text}");
    }
}

/// SVC-13, MAP-10: children that hold a client are named by a node, which
/// `map_sink_` does not give. So each has a result that never ticks.
#[test]
fn a_map_with_no_result_that_holds_a_client_is_named() {
    let text = unit(
        "fn told(items: dict<str, i64>) { map(audit, items) }\n\
         fn told_at(items: list<i64>) { map(audit, items) }\n\
         test clients {\n    bind journal\n    eval told([])\n    eval told_at([])\n}\n",
    );
    assert_eq!(
        text.matches("::hgraph::compiled::map_sink_(").count(),
        2,
        "{text}"
    );
    for form in ["TSD<::hgraph::Str, ", "TSL<"] {
        let named = format!(
            "::hglrt::services::holding_sink<::hgraph::{form}::hgraph::TS<::hgraph::Bool>>>(wiring_, "
        );
        assert_eq!(text.matches(&named).count(), 1, "{named}\n{text}");
    }
    assert!(
        text.contains("::hglrt::compile_child<::hglrt::services::Sink<keyed_map_"),
        "{text}"
    );
    assert!(!text.contains("published_map_"), "{text}");
}

/// MAP-4: K is the key type of the split dictionary. The child takes its key
/// as one, and the map's result is keyed by it: the one its children give, and
/// the one that names children with no result.
#[test]
fn a_map_has_the_key_type_of_its_split_dictionary() {
    let text = unit(
        "fn risen(key: date, value: i64) -> bool { when { return value > 0 } }\n\
         fn by_date(items: dict<date, i64>) -> dict<date, bool> => map(risen, items)\n\
         fn told_by_date(items: dict<date, i64>) { map(audit, items) }\n",
    );
    let keyed = "::hgraph::TSD<::hgraph::Date, ::hgraph::TS<::hgraph::Bool>>";
    let children = format!("const ::hgraph::Port<{keyed}> keyed_map_00_children_{{wiring_, ");
    let composed = format!("static ::hgraph::Port<{keyed}> compose(");
    let held = format!("holding_sink<{keyed}>(wiring_, keyed_map_00_children_");
    for (written, count) in [
        (
            "static ::hgraph::Port<::hgraph::TS<::hgraph::Bool>> compose(::hgraph::Wiring& wiring_, ::hgraph::Port<::hgraph::TS<::hgraph::Date>> input_0_",
            1,
        ),
        // Of each map: the one with a result, and the one held by a sink.
        (children.as_str(), 2),
        (composed.as_str(), 1),
        (
            "::hglrt::published_map_entries(wiring_, keyed_map_00_children_",
            1,
        ),
        (held.as_str(), 1),
    ] {
        assert_eq!(text.matches(written).count(), count, "{written}\n{text}");
    }
}

/// MAP-2, MAP-4, MAP-5, SVC-13: a split set is the dictionary of its members,
/// which is a node's own and so is split as it is. It takes part in a join, and
/// gives the key type of children that hold a client and have no result.
#[test]
fn a_split_set_is_the_dictionary_of_its_members() {
    let text = unit(
        "fn risen(day: date, value: i64) -> bool { when { return value > 0 } }\n\
         fn beside(days: set<date>, items: dict<date, i64>) -> dict<date, bool> => map(risen, days, items)\n\
         fn told_each(ids: set<i64>) { map(audit, ids) }\n\
         test sets {\n    bind journal\n    eval told_each([])\n    eval beside([], [])\n}\n",
    );
    for (written, count) in [
        (
            "::hglrt::map_members<::hgraph::TSD<::hgraph::Date, ::hgraph::TS<::hgraph::Date>>>(wiring_, ",
            1,
        ),
        (
            "::hglrt::map_members<::hgraph::TSD<::hgraph::Int, ::hgraph::TS<::hgraph::Int>>>(wiring_, ",
            1,
        ),
        ("::hglrt::joined_map_keys(", 1),
        ("::hglrt::map_split(wiring_, ::hglrt::map_members", 0),
        (
            "holding_sink<::hgraph::TSD<::hgraph::Int, ::hgraph::TS<::hgraph::Bool>>>(wiring_, ",
            1,
        ),
    ] {
        assert_eq!(text.matches(written).count(), count, "{written}\n{text}");
    }
}

/// MAP-2, MAP-9, TYPE-1: a set of sets is split alike, each member the key of
/// its child, which takes the key whole and reads it by its members.
#[test]
fn a_set_of_sets_is_split_by_its_sets() {
    let text = unit(
        "fn both(key: set<i64>, members: set<i64>) -> i64 { when { return len(key) + len(members) } }\n\
         fn sizes(groups: set<set<i64>>) -> dict<set<i64>, i64> => map(both, groups)\n\
         test sets {\n    eval sizes([])\n}\n",
    );
    for written in [
        "::hglrt::map_members<::hgraph::TSD<::hglrt::set<::hgraph::Int>, ::hgraph::TSS<::hgraph::Int>>>(wiring_, ",
        "::hgraph::Port<::hgraph::TS<::hglrt::set<::hgraph::Int>>> ",
        "::hglrt::whole_parts<::hgraph::TSS<::hgraph::Int>>(wiring_, ",
    ] {
        assert!(text.contains(written), "{written}\n{text}");
    }
}

/// MAP-2, MAP-6, MAP-9, MAP-10: both map forms join only split lists.
/// The position and the whole argument have no part in the length.
#[test]
fn several_growing_lists_join_positions_separately_from_values() {
    let text = unit(
        r#"fn pair(key: i64, x: i64, by: i64, y: i64) -> i64 => key + x * by + y
fn pairs(xs: list<i64>, ys: list<i64>, by: i64) -> list<i64> => map(pair, xs, by, ys)
fn log_pair(x: i64, y: i64) { when { debug_print("{} {}", x, y) } }
fn log_pairs(xs: list<i64>, ys: list<i64>) { map{join: .left}(log_pair, y: ys, x: xs) }
test joined {
    eval pairs([], [], [])
    eval log_pairs([], [])
}
"#,
    );
    assert_eq!(text.matches("::hglrt::position_entries<").count(), 4);
    assert_eq!(text.matches("::hglrt::joined_map_keys(").count(), 2);
    assert_eq!(text.matches("::hglrt::position_list(").count(), 1);
    assert!(text.contains("split_{0, 2}"), "{text}");
    assert!(text.contains("::hglrt::MapKeyJoin::Left"), "{text}");
}

/// SVC-39, TIME-2, MAP-6: register the integer-keyed host before the
/// list writer. A service sink has no list to publish.
#[test]
fn joined_service_clients_name_the_map_itself() {
    let text = unit(
        r#"fn read_pair(x: i64, y: i64) -> i64 => x + y + seen()
fn read_pairs(xs: list<i64>, ys: list<i64>) -> list<i64> => map(read_pair, xs, ys)
fn send_pair(x: i64, y: i64) { audit(x + y) }
fn send_pairs(xs: list<i64>, ys: list<i64>) { map(send_pair, xs, ys) }
test clients {
    bind journal
    eval read_pairs([], [])
    eval send_pairs([], [])
}
"#,
    );
    let (before, after) = text.split_once("::hglrt::position_list(").expect(&text);
    assert!(
        before.contains("::hglrt::services::holding(wiring_, keyed_map_00_children_"),
        "{text}"
    );
    assert!(
        after.starts_with("wiring_, keyed_map_00_children_.erased(), "),
        "{text}"
    );
    assert!(!after.contains("::hglrt::position_list("), "{text}");
    assert!(text.contains("holding_sink<::hgraph::TSD<::hgraph::Int, ::hgraph::TS<::hgraph::Bool>>>(wiring_, keyed_map_00_children_"), "{text}");
}

/// MAP-7, MAP-8, FN-17. An anonymous stop guard captures the direct
/// split. Passing the other split through a producer ends its binding.
#[test]
fn stop_tracks_the_forwarded_split_only() {
    let text = unit(
        r#"fn held(x: i64) -> i64 { when { return x } }
fn close(a: i64, b: i64) {
    when { }
    stop { if (fn() => valid(a))() && valid(b) { debug_print("present") } }
}
fn forward(x: i64, y: i64) {
    let direct = y
    close(direct, held(x))
}
fn together(a: dict<str, i64>, b: dict<str, i64>) { map(forward, a, b) }
test stop_reads { eval together([], []) }
"#,
    );
    assert!(
        text.contains("#include <hgraph/types/graph_wiring.h>"),
        "{text}"
    );
    assert_eq!(
        text.matches("::hglrt::Calls::map_entry(").count(),
        1,
        "{text}"
    );
    assert!(
        text.contains("map_entry(input_1_.erased(), stop_book_1_.erased(), stop_key_.erased()"),
        "{text}"
    );
    assert_eq!(
        text.matches("::hglrt::stop_sample<false>").count(),
        2,
        "{text}"
    );
}

/// MAP-7, MAP-9, TIME-5. A stop read needs the list and position even
/// when the callback does not request its key.
#[test]
fn stop_reads_the_original_list_by_position() {
    let text = unit(
        r#"fn closing(x: i64) {
    when { }
    stop { if valid(x) { debug_print("{}", x) } }
}
fn positions(xs: list<i64>) { map(closing, xs) }
test list_stop { eval positions([[1]]) }
"#,
    );
    assert!(
        text.contains("map_entry(input_0_.erased(), stop_book_0_.erased(), stop_key_.erased()"),
        "{text}"
    );
    assert!(!text.contains("::hglrt::map_split_references("), "{text}");
}
