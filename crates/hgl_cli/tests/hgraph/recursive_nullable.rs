//! A struct that holds itself through a nullable field with a null
//! default (TYPE-6), through the ordinary emit and SDK drivers.

use super::{hgl_in, scratch, sdk_named, text, write};

const SOURCE: &str = concat!(
    "module audit.recursive_nullable\n",
    "struct Link {\n",
    "    value: i64\n",
    "    tail: Link? = null\n",
    "}\n",
    "const fn has_end() -> bool => Link(value: 1).tail == null\n",
    "const fn second(link: Link) -> i64 {\n",
    "    let tail = link.tail\n",
    "    if tail == null { return 0 } else { return tail.value }\n",
    "}\n",
    "const fn made() -> Link {\n",
    "    var link = Link(value: 1)\n",
    "    link.tail = Link(value: 7)\n",
    "    return link\n",
    "}\n",
    "const fn deep(link: Link) -> i64 => link.tail.value\n",
    "const fn two() -> bool => Link(value: 1, tail: Link(value: 2)).tail == Link(value: 2)\n",
    "const fn made_result() -> result<Link, error> => ok(Link(value: 3, tail: Link(value: 8)))\n",
    "const fn as_nullable() -> Link? => made_result()\n",
    "const fn is_end() -> bool => as_nullable() == null\n",
    "test native_case { assert has_end() }\n",
    "test finite { assert second(Link(value: 1)) == 0 && second(made()) == 7 && deep(made()) == 7 && two() && made().tail != null }\n",
    "test result_form { assert is_end() == false && as_nullable() == Link(value: 3, tail: Link(value: 8)) }\n",
);

/// TYPE-6: "A recursive optional field whose terminating default is
/// null" constructs one finite ordinary value, whose tail is null. The
/// hgraph target holds the field's payload indirectly (`hglrt::recursive`),
/// which names the struct without needing it complete; the value is
/// read, refined, compared with null and with its payload, assigned
/// and read through as any other. A result read as its nullable form
/// (ERR-15) is the same indirect value, through the struct's
/// `hglrt::nullable_of`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_nullable_recursive_struct_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("recursive-nullable-sdk");
    let source = write(&root, "audit.recursive_nullable.hgl", SOURCE);
    let output = hgl_in(&["test", &source, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 3 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
