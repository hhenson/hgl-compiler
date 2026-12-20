//! Runs the hidden `hgl dump-lowered`, the printed form of what lowering
//! gives a target (#1949).

mod common;

use common::{argument, hgl, scratch, text, write};

/// Two runs over one program print the same text, which holds each
/// instance lowering makes with its suffix and signature (GEN-2, GEN-8),
/// and then the reader variants.
#[test]
fn the_dump_is_deterministic_and_names_each_instance() {
    let root = scratch("lowered");
    write(
        &root,
        "app.hgl",
        concat!(
            "module app\n",
            "const fn twice<T>(value: T) -> T => value\n",
            "const fn four() -> i64 => twice(2) + twice(2)\n",
            "instantiate twice<str>\n",
        ),
    );
    let first = hgl(&["dump-lowered", &argument(&root)]);
    let second = hgl(&["dump-lowered", &argument(&root)]);
    assert_eq!(text(&first.stderr), "");
    assert_eq!(first.status.code(), Some(0));
    assert_eq!(first.stdout, second.stdout);
    let dump = text(&first.stdout);
    assert!(dump.starts_with("=== instances "), "{dump}");
    // In suffix order: the call's instance, then `instantiate`'s.
    let i64_at = dump.find("    \"i64\"\n").expect("the i64 instance");
    let str_at = dump.find("    \"str\"\n").expect("the str instance");
    assert!(i64_at < str_at, "{dump}");
    assert!(dump.contains(" `twice` @"), "{dump}");
    assert!(dump.contains("\n=== readers\n"), "{dump}");
}

/// A program with errors is not lowered: the dump is empty and the
/// command exits as `hgl check` does.
#[test]
fn a_rejected_program_is_not_lowered() {
    let root = scratch("lowered-rejected");
    write(
        &root,
        "app.hgl",
        "module app\nconst fn bad() -> i64 => \"no\"\n",
    );
    let dumped = hgl(&["dump-lowered", &argument(&root)]);
    assert_eq!(text(&dumped.stdout), "");
    assert_ne!(dumped.status.code(), Some(0));
}
