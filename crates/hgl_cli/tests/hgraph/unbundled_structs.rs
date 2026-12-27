//! TYPE-9. Check how hgraph reports a struct that holds a type.

use super::{hgl_in, scratch, sdk_named, text, write};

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
