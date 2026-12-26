//! Runs atomic collections of structs with no nominal bundle on the hgraph
//! SDK (#2906).

use super::{hgl_in, scratch, sdk_named, text, write};

/// TYPE-9: an atomic collection or tuple of a struct that hgraph has no
/// bundle of, for a field, for no field, for its generic parameters or for
/// holding itself (TYPE-6), compiles and crosses a connection whole: hgraph
/// registers a collection by its name, which the struct's own name is part
/// of, and a tuple by the scalar each position is.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn atomic_collections_of_unbundled_structs_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("unbundled-structs");
    let file = write(
        &root,
        "demo.unbundled_structs.hgl",
        include_str!("../../../hgl_hgraph/tests/fixtures/demo.unbundled_structs.hgl"),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 6 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// TYPE-18, TYPE-8, TYPE-9: a struct that holds a `Type` writes its name and its
/// fields wherever a value is written (#3088): held by an abstract struct, and
/// below it in a struct, a list, a generic struct and an `any`. The two traces
/// differ, so that the report writes them.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_struct_that_holds_a_type_is_written_by_its_name_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("type-holding-structs");
    let file = write(
        &root,
        "probe.names.hgl",
        "module probe.names\n\
         struct Schema { item: Type }\n\
         struct Box<T> { value: T }\n\
         abstract struct Base { size: i64 }\n\
         struct Plain: Base { }\n\
         struct Typed: Base {\n    inner: Schema\n    many: list<Schema>\n    \
         box: Box<Schema>\n    boxed: any\n}\n\
         export const fn boxed() -> any => Schema(item: type(1))\n\
         fn held(x: i64) -> atomic<Base> {\n    when {\n        \
         let schema = Schema(item: type(x))\n        \
         return Typed(size: x, inner: schema, many: [schema], box: Box<Schema>(value: schema), boxed: boxed())\n    \
         }\n}\n\
         test written { assert eval held(x: [1]) == [Plain(size: 1)] }\n",
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    let schema = "probe.names::Schema(item: i64)";
    let typed = format!(
        "holding probe.names::Typed(size: 1, inner: {schema}, many: [{schema}], \
         box: probe.names::Box<probe.names::Schema>(value: {schema}), boxed: {schema})"
    );
    assert_eq!(output.status.code(), Some(1), "{stdout}");
    assert!(
        stdout.contains(&typed),
        "{typed}:\n{stdout}{}",
        text(&output.stderr)
    );
}
