//! FN-8, FN-17, MAP-2: the C++ of a call that passes a function whole in a
//! pack, and of a keyed map that gives its children one. The fixture's own
//! tests say what each gives when it runs.

use super::emit_with;

const FIXTURE: &str =
    include_str!("../../../hgl_cli/tests/hgraph/fixtures/calls/demo.given_functions.hgl");

/// The fixture's module, each form of it written.
fn written() -> String {
    let emitted = emit_with(
        &[("demo.given_functions.hgl", FIXTURE)],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    emitted.module_cpp("demo-given_functions")
}

/// What each instance of the value function `name` takes, sorted: the C++
/// parameters of each definition in the namespace of its instances.
fn takes(text: &str, name: &str) -> Vec<String> {
    let mut inside = false;
    let mut found = Vec::new();
    for line in text.lines() {
        if let Some(namespace) = line.strip_prefix("namespace ") {
            inside = namespace.contains(&format!("i_::{name}_"));
        } else if inside && line.starts_with("::hgraph::Int of_") {
            let (_, parameters) = line.split_once('(').expect("a definition");
            let parameters = parameters.trim_end_matches(')');
            found.push(parameters.replace("[[maybe_unused]] ::hgraph::", ""));
        }
    }
    found.sort();
    found
}

/// FN-17: a function takes no parameter of its instance. FN-14: what one
/// carries does, the captures of two functions of one pack counted on.
#[test]
fn a_function_in_a_pack_is_written_into_its_instance() {
    let text = written();
    // One with `add_one`, and one for each order of `add_one` and `add_two`.
    assert_eq!(takes(&text, "picked"), ["Int pack_1_0_x_hgl"; 3]);
    assert_eq!(
        takes(&text, "outer"),
        [
            "Int pack_1_0_x_hgl",
            "Int pack_1_0_x_hgl, Int fn_capture_1_0_hgl, Int fn_capture_1_1_hgl, Int fn_capture_1_2_hgl",
        ]
    );
}

/// CTRL-16, GEN-7: each key of a loop calls the candidate it selects, with the
/// pack's values and no function. The three calls of `tag` name five keys.
#[test]
fn each_key_of_a_loop_calls_its_own_instance() {
    let text = written();
    assert_eq!(
        takes(&text, "tag"),
        [
            "Int pack_1_0_a_hgl, Bool pack_1_1_live_hgl, Int pack_1_2_b_hgl",
            "Int pack_1_0_a_hgl, Bool pack_1_1_live_hgl, Int pack_1_2_b_hgl",
            "Int pack_1_0_a_hgl, Bool pack_1_1_live_hgl, Int pack_1_2_b_hgl",
            "Int pack_1_0_a_hgl, Int pack_1_1_b_hgl",
            "Int pack_1_0_a_hgl, Int pack_1_1_b_hgl",
        ]
    );
}

/// MAP-2, FN-3: a keyed child's instance takes its member, and what the
/// function carries as an input, or as configuration where it is constant.
#[test]
fn a_keyed_child_takes_what_its_function_carries() {
    let text = written();
    for signature in [
        "// applied(member: i64) -> i64 (graph)",
        "// applied(member: i64, fn_capture_1_0: i64) -> i64 (graph)",
        "// summed(member: i64, const fn_capture_0_0: i64, fn_capture_2_0: i64) -> i64 (graph)",
    ] {
        assert!(text.contains(signature), "no `{signature}` in\n{text}");
    }
}
