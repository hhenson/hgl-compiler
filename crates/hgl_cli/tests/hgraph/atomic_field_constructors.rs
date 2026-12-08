//! Constructors and keyed literals for structs with composite `atomic<...>`
//! fields, and the deltas of lists and dictionaries of atomic members, run
//! in value code on the hgraph target (TYPE-4, TYPE-5, TYPE-9, TYPE-16).

use super::{argument, hgl_in, scratch, sdk_named, text, write};

/// TYPE-4, TYPE-5, TYPE-9: constructors and keyed literals for structs with
/// composite `atomic<...>` fields build and run in value code on the hgraph
/// target, reading back both present and null payloads.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn atomic_composite_field_constructors_run_on_hgraph() {
    if !sdk_named() {
        return;
    }
    let root = scratch("atomic-composite-field-constructors");
    write(
        &root,
        "src/demo.atomic-fields.hgl",
        concat!(
            "module demo.atomic_fields\n",
            "struct Lines {\n",
            "    lines: atomic<list<i64>>\n",
            "}\n",
            "struct Opt {\n",
            "    lines: atomic<list<i64>?>\n",
            "}\n",
            "struct MaybeLines {\n",
            "    lines: atomic<list<i64>>? = null\n",
            "}\n",
            "const fn l1() -> Lines => Lines(lines: [1, 2])\n",
            "const fn o1() -> Opt => Opt(lines: [1, 2])\n",
            "const fn o2() -> Opt => Opt(lines: null)\n",
            "const fn o4(given: list<i64>?) -> Opt => Opt(lines: given)\n",
            "const fn kl1() -> Lines => {lines: [1, 2]}\n",
            "const fn ko1() -> Opt => {lines: [1, 2]}\n",
            "const fn ko2() -> Opt => {lines: null}\n",
            "const fn m1() -> MaybeLines => MaybeLines(lines: [5, 6])\n",
            "const fn m2() -> MaybeLines => MaybeLines(lines: null)\n",
            "test atomic_field_constructors {\n",
            "    assert l1().lines == [1, 2]\n",
            "    assert o1().lines == [1, 2]\n",
            "    assert o2().lines == null\n",
            "    assert o4(null).lines == null\n",
            "    assert o4([3, 4]).lines == [3, 4]\n",
            "    assert kl1().lines == [1, 2]\n",
            "    assert ko1().lines == [1, 2]\n",
            "    assert ko2().lines == null\n",
            "    assert m1().lines == [5, 6]\n",
            "    assert m2().lines == null\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &argument(&root), "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 1 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// TYPE-16, hgl-compiler#1137: the delta of a list or a dictionary whose
/// members are atomic holds each member's delta whole: an `atomic<V>`'s, V,
/// and an `atomic<W?>`'s, the optional `delta<atomic<W?>>`, a published
/// null its empty form and a bare W taken as one. Each is made, read by its
/// properties, compared and written as text (FMT-5), in a growing and a
/// fixed list, a dictionary, and a list whose element holds the atomic.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn atomic_member_deltas_run_on_hgraph() {
    if !sdk_named() {
        return;
    }
    let root = scratch("atomic-member-deltas");
    write(&root, "src/demo.atomic-members.hgl", ATOMIC_MEMBERS);
    let output = hgl_in(&["test", &argument(&root), "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 4 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// The program of `atomic_member_deltas_run_on_hgraph`.
const ATOMIC_MEMBERS: &str = include_str!("../fixtures/demo.atomic_members.hgl");
