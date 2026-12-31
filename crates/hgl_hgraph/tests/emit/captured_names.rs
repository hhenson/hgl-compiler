//! FN-14, UNIT-12: an anonymous function that calls another takes on what
//! the other captures, under the name it has there. Two of one name stay
//! apart in the node or the child graph written for the call (#3053).

use super::{Emitted, emit, emit_with};

/// Writes `text`, which the target must take whole.
fn written(text: &str) -> Emitted {
    let emitted = emit(&[("probe.names.hgl", text)]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    emitted
}

/// The parameters of each function `declares` names in the structs whose
/// name starts with `kind`, in the order written.
fn parameters(emitted: &Emitted, kind: &str, declares: &str) -> Vec<String> {
    let mut found = Vec::new();
    for file in &emitted.output.files {
        for part in file.text.split(&format!("struct {kind}")).skip(1) {
            let (_, after) = part.split_once(declares).expect("the struct's function");
            let (list, _) = after.split_once('\n').expect("the end of its line");
            found.push(list.to_string());
        }
    }
    found
}

/// The labels, each a string literal, of a parameter list.
fn labels(list: &str) -> Vec<&str> {
    list.split('"').skip(1).step_by(2).collect()
}

/// Asserts that no two labels of `list` are one, and that it has `expected`.
fn assert_labels(list: &str, expected: &[&str]) {
    assert_eq!(labels(list), expected, "{list}");
    let mut distinct = expected.to_vec();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(distinct.len(), expected.len(), "{list}");
}

/// FN-6, FN-14: the inputs of a lifted anonymous function, called directly.
#[test]
fn a_lifted_function_names_each_input_of_one_name_apart() {
    let emitted = written(
        "module probe.names\n\n\
         fn lifted(step: const fn(i64) -> i64, value: i64) -> i64 => step(value)\n\
         fn outer(step: const fn(i64) -> i64, value: i64) -> i64 =>\n\
         \x20   lifted(fn(y) => step(y) + 1, value)\n\
         fn nested(y: i64, value: i64) -> i64 => outer(fn(x) => y + x, value)\n",
    );
    let lists = parameters(&emitted, "lifted_", "static void eval(");
    assert_eq!(lists.len(), 1, "{lists:?}");
    assert_labels(&lists[0], &["y#l0", "y#l1"]);
    for name in ["> y_hgl_l0_,", "> y_hgl_l1_,"] {
        assert!(lists[0].contains(name), "{}", lists[0]);
    }
}

/// FN-6, FN-12, FN-14: a window is read from its input's view, which the
/// body names as `eval` declares it.
#[test]
fn a_lifted_function_reads_a_window_by_the_name_its_input_has() {
    let emitted = emit_with(
        &[(
            "probe.names.hgl",
            "module probe.names\n\n\
             fn collect(reading: i64) -> rolling_window<i64, 3, 2> { when { return reading } }\n\
             fn direct(step: const fn(list<i64>) -> i64, value: rolling_window<i64, 3, 2>) -> i64 =>\n\
             \x20   step(value)\n\
             fn outer(step: const fn(list<i64>) -> i64, value: rolling_window<i64, 3, 2>) -> i64 =>\n\
             \x20   direct(fn(y) => step(y) + 1, value)\n\
             fn nested(y: i64, reading: i64) -> i64 =>\n\
             \x20   outer(fn(x) => y + x[0], collect(reading))\n",
        )],
        &|_| true,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let lists = parameters(&emitted, "lifted_", "static void eval(");
    assert_eq!(lists.len(), 1, "{lists:?}");
    assert_labels(&lists[0], &["y#l0", "y#l1"]);
    let body = emitted
        .output
        .files
        .iter()
        .find_map(|file| {
            let (_, after) = file.text.split_once("struct lifted_")?;
            let (_, body) = after.split_once("static void eval(")?;
            Some(body.split_once(" compose(")?.0)
        })
        .expect("the lifted node");
    let (declared, read) = body.split_once('\n').expect("the parameters' line");
    for name in ["y_hgl_l0_", "y_hgl_l1_"] {
        assert!(declared.contains(name), "{declared}");
        assert!(read.contains(name), "{read}");
    }
    // Neither is read by the name they share.
    assert!(!read.replace("y_hgl_l", "").contains("y_hgl"), "{read}");
}

/// ERR-7, FN-14: the same inside a `capture`, with a configuration of the
/// name too.
#[test]
fn a_captured_lifted_function_names_each_input_of_one_name_apart() {
    let emitted = written(
        "module probe.names\n\n\
         fn lifted(step: const fn(i64) -> i64, value: i64) -> i64? => capture(step, value).value\n\
         fn outer(step: const fn(i64) -> i64, value: i64, const y: i64) -> i64? =>\n\
         \x20   lifted(fn(x) => step(x) + y, value)\n\
         fn nested(y: i64, value: i64) -> i64? => outer(fn(x) => y + x, value, 1)\n",
    );
    let lists = parameters(&emitted, "lifted_", "static void eval(");
    assert_eq!(lists.len(), 1, "{lists:?}");
    let mut found = labels(&lists[0]);
    found.sort_unstable();
    assert_eq!(found, ["x", "y#l1", "y#l2"], "{}", lists[0]);
    for name in ["> x_hgl,", "> y_hgl_l1_,", "> y_hgl_l2_,"] {
        assert!(lists[0].contains(name), "{}", lists[0]);
    }
}

/// ERR-7, FN-17: the configurations a captured temporal function takes.
#[test]
fn a_capture_labels_each_configuration_of_one_name_apart() {
    let emitted = written(
        "module probe.names\n\n\
         fn node(x: i64) -> i64 { when { return 10 + x } }\n\
         fn guarded(step: fn(i64) -> i64, value: i64) -> i64? => capture(step, value).value\n\
         fn outer(step: fn(i64) -> i64, value: i64, const k: i64, const only: i64) -> i64? =>\n\
         \x20   guarded(fn(y) => step(y) + k + only, value)\n\
         fn nested(const k: i64, value: i64) -> i64? =>\n\
         \x20   outer(fn(x) => node(x) + k, value, k + 1, 0)\n",
    );
    let lists = parameters(&emitted, "captured_", "compose(");
    assert_eq!(lists.len(), 1, "{lists:?}");
    let found = labels(&lists[0]);
    let mut bases: Vec<&str> = found
        .iter()
        .map(|label| label.split('#').next().unwrap_or(label))
        .collect();
    bases.sort_unstable();
    assert_eq!(bases, ["k", "k", "only"], "{}", lists[0]);
    assert_labels(&lists[0], &found);
    // One whose name is its own keeps it.
    assert!(found.contains(&"only"), "{}", lists[0]);
}

/// ERR-7, FN-14, FN-17: an anonymous function has no declaration. What it
/// captures crosses the boundary after the written argument, a connection
/// as one and an ordinary value as a configuration (#2461).
#[test]
fn a_captured_anonymous_function_takes_its_captures() {
    let emitted = written(
        "module probe.names\n\
         fn node(n: i64) -> i64 { when { return n } }\n\
         fn guarded(step: fn(i64) -> i64, n: i64) -> i64? => capture(step, n).value\n\
         fn given(n: i64, by: i64, const k: i64) -> i64? => guarded(fn(x) => node(x) + by + k, n)\n",
    );
    let lists = parameters(&emitted, "captured_", "compose(");
    assert_eq!(lists.len(), 1, "{lists:?}");
    let list = &lists[0];
    assert_labels(list, &["k"]);
    let (ports, _) = list.split_once("::hgraph::Scalar<").expect("configuration");
    assert_eq!(ports.matches("::hgraph::Port<").count(), 2, "{list}");

    // FN-14, FN-17: compare the child call with its own declarations.
    // The two ports have the same type, so a swap would still compile.
    fn inputs(text: &str) -> Vec<&str> {
        text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .filter(|name| name.starts_with("input_0"))
            .collect()
    }
    let declared = inputs(list);
    assert_eq!(declared.len(), 3, "{list}");
    let call = emitted
        .output
        .files
        .iter()
        .find_map(|file| {
            let (_, after) = file.text.split_once(list.as_str())?;
            after
                .lines()
                .map(str::trim)
                .take_while(|line| *line != "};")
                .find_map(|line| line.strip_prefix("return "))
        })
        .expect("the capture child's return");
    assert_eq!(inputs(call), declared, "{call}");
}

/// ERR-8: the enclosing graph supplies the policy to the boundary.
#[test]
fn capture_passes_the_restart_policy_to_the_runtime() {
    let emitted = written(
        "module probe.names\n\n\
         fn price(x: i64) -> i64 { when { return x } }\n\
         fn watch(x: i64, const again: bool) -> i64 =>\n\
         \x20   capture{restart: again}(price, x).value\n",
    );
    assert!(emitted.output.files.iter().any(|file| {
        file.text.contains("::hglrt::capture_with_restart<")
            && file.text.contains("again_hgl")
            && file
                .text
                .contains("#include <hgraph/types/subgraph_wiring.h>")
    }));
}
