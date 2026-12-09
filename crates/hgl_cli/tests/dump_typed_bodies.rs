//! Runs the hidden `hgl dump-typed-bodies`, the test instrumentation the
//! body-tree migration (#1437) compares a parent and a candidate with.

mod common;

use common::{argument, hgl, scratch, text, write};

/// Two runs over one program print the same text, which holds each typed
/// call with the callee it selected, the instance `instantiate` asks for
/// (GEN-8), and each concrete instance lowering finds (GEN-2).
#[test]
fn the_dump_is_deterministic_and_names_selected_callees() {
    let root = scratch("dump");
    write(
        &root,
        "app.hgl",
        concat!(
            "module app\n",
            "const fn twice<T>(value: T) -> T => value\n",
            "const fn four() -> i64 => twice(2) + twice(2)\n",
            "instantiate twice<str>\n",
            "test four_is_four { assert four() == 4 }\n",
        ),
    );
    let first = hgl(&["dump-typed-bodies", &argument(&root)]);
    let second = hgl(&["dump-typed-bodies", &argument(&root)]);
    assert_eq!(text(&first.stderr), "");
    assert_eq!(first.status.code(), Some(0));
    assert_eq!(first.stdout, second.stdout);
    let dump = text(&first.stdout);
    assert!(dump.contains("--- app declaration 1 `four` @"), "{dump}");
    assert!(dump.contains("--- app test 0 `four_is_four` @"), "{dump}");
    assert!(dump.contains("--- app instance 0 `twice` @"), "{dump}");
    // Lowering's instances, in suffix order: the call's and `instantiate`'s.
    assert!(dump.contains("--- app concrete 0 `twice` @"), "{dump}");
    assert!(dump.contains("((0, 0), \"i64\", false, None)"), "{dump}");
    assert!(dump.contains("((0, 0), \"str\", true, None)"), "{dump}");
    // The call of `twice` selects declaration 0 of `app`'s module.
    let app = dump
        .lines()
        .find_map(|line| line.strip_prefix("=== module ")?.strip_suffix(" app"))
        .expect("app's module is listed");
    let callee =
        format!("callee: Function {{ module: {app}, declaration: 0, generics: [Type(Scalar(I64))]");
    // A wide payload is broken one field per line: join it back up.
    let joined = dump.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(joined.contains(&callee), "{dump}");
}
