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

/// TYPE-6, TYPE-4 (#2974): a one-field struct holding itself keeps its nested
/// value whether constructed directly or through a `let`, and forwards a
/// nullable value or `null` without losing or duplicating the nesting.
const ONE_FIELD_SOURCE: &str = concat!(
    "module audit.one_field_recursive\n",
    "struct Link { tail: Link? = null }\n",
    "const fn direct() -> bool => Link(tail: Link()).tail != null\n",
    "const fn via_let() -> bool {\n",
    "    let inner = Link()\n",
    "    return Link(tail: inner).tail != null\n",
    "}\n",
    "const fn nested_depth() -> bool {\n",
    "    let two = Link(tail: Link(tail: Link()))\n",
    "    let first = two.tail\n",
    "    if first == null { return false }\n",
    "    let second = first.tail\n",
    "    if second == null { return false }\n",
    "    return second.tail == null\n",
    "}\n",
    "const fn forward(maybe: Link?) -> bool => Link(tail: maybe).tail != null\n",
    "test single { assert direct() && via_let() && nested_depth() }\n",
    "test forwarding { assert !forward(null) && forward(Link()) && Link(tail: null).tail == null }\n",
);

/// TYPE-6, TYPE-4 (#2974): runs the one-field self-holding struct cases on the
/// hgraph SDK so C++ aggregate initialisation is verified end to end.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn one_field_recursive_struct_keeps_its_nested_value_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("one-field-recursive-sdk");
    let source = write(&root, "audit.one_field_recursive.hgl", ONE_FIELD_SOURCE);
    let output = hgl_in(&["test", &source, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 2 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// TYPE-3, TYPE-6 (#3013): a concrete struct (direct, via `let`, or via an
/// optional subtype) given for a nullable field of its self-holding abstract
/// parent compiles and keeps the nested value.
const ABSTRACT_RECURSIVE_SOURCE: &str = concat!(
    "module audit.abstract_recursive\n",
    "abstract struct Chain { next: Chain? = null }\n",
    "abstract struct Mid: Chain { mid: Mid? = null }\n",
    "struct Ended: Chain { rest: Ended? = null }\n",
    "struct Sub: Mid { sub: Sub? = null }\n",
    "struct Holder {\n",
    "    head: Chain? = Ended()\n",
    "    own: Holder? = null\n",
    "}\n",
    "const fn ended(chain: Chain) -> bool => chain.next == null\n",
    "const fn via_let() -> bool {\n",
    "    let inner = Ended()\n",
    "    return !ended(Ended(next: inner))\n",
    "}\n",
    "const fn from_mid(m: Mid) -> bool => !ended(Ended(next: m))\n",
    "const fn from_chain_opt(c: Chain?) -> bool => !ended(Ended(next: c))\n",
    "const fn from_ended_opt(e: Ended?) -> bool => !ended(Ended(next: e))\n",
    "const fn from_mid_opt(m: Mid?) -> bool => !ended(Ended(next: m))\n",
    "test concrete_direct { assert ended(Ended()) && !ended(Ended(next: Ended())) && via_let() }\n",
    "test sub_abstract { assert from_mid(Sub()) && !ended(Sub(next: Sub())) }\n",
    "test optional_forwarding {\n",
    "    let chain_val: Chain = Ended()\n",
    "    let mid_val: Mid = Sub()\n",
    "    assert !from_chain_opt(null) && from_chain_opt(chain_val)\n",
    "    assert from_chain_opt(Ended(next: Ended()).next)\n",
    "    assert !from_ended_opt(null) && from_ended_opt(Ended())\n",
    "    assert !from_mid_opt(null) && from_mid_opt(mid_val)\n",
    "    assert Holder().head != null\n",
    "}\n",
);

/// TYPE-3, TYPE-6 (#3013): runs concrete-to-abstract recursive field
/// construction and optional-subtype forwarding on the hgraph SDK.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn concrete_subtype_for_abstract_recursive_field_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("abstract-recursive-sdk");
    let source = write(
        &root,
        "audit.abstract_recursive.hgl",
        ABSTRACT_RECURSIVE_SOURCE,
    );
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
