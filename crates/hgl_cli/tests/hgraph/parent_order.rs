//! OPS-14's candidate of `compare_` for two values typed as one abstract
//! struct, which compares them at run time (hgl_core#194, owner ruling
//! `q-4c0734c3`), through the ordinary emit and SDK drivers (#1433).
//!
//! The pinned core does not declare the candidate yet (hgl_core#198), so
//! each test brings its own core: the bundled one, with the candidate
//! added to its native scalar operators where it is not there. A program
//! that brings `module core` is checked with that one.

use std::path::Path;

use super::{hgl_in, scratch, sdk_named, text, write};

/// Core's native candidate for two values typed as one abstract struct,
/// as the issue states it (OPS-14, GEN-3's `abstract struct` category).
const CANDIDATE: &str = "native impl const fn compare_<S>(lhs: S, rhs: S) -> CmpResult\n    requires S in abstract struct\n";

/// The file of core that declares the native scalar operators.
const NATIVE_OPERATORS: &str = "<core>/native/scalar_operators.hgl";

/// Writes the bundled core under `root/core`, with [`CANDIDATE`] added to
/// its native scalar operators where it does not declare one.
fn write_core(root: &Path) {
    let mut patched = false;
    for (name, source) in hgl_analyser::CORE_FILES {
        let path = name
            .strip_prefix("<core>/")
            .expect("core's files are named under <core>/");
        let mut source = source.to_string();
        if name == NATIVE_OPERATORS {
            if !source.contains("requires S in abstract struct") {
                source.push('\n');
                source.push_str(CANDIDATE);
            }
            patched = true;
        }
        write(root, &format!("core/{path}"), &source);
    }
    assert!(
        patched,
        "core declares its native scalar operators in {NATIVE_OPERATORS}"
    );
}

/// OPS-14's illustration of the order seen through an abstract struct,
/// and the table's row for it: each kind of field, a set's and a
/// dictionary's delta (TYPE-16b), a nested parent, a
/// generic struct, a parent of a parent, and the comparisons OPS-12
/// derives from it.
const SOURCE: &str = concat!(
    "module audit.parent_order\n",
    "\n",
    "abstract struct Leg {}\n",
    "struct Fixed : Leg {\n",
    "    rate: f64\n",
    "}\n",
    "struct Timed : Leg {\n",
    "    rank: i64\n",
    "    at: zoned_datetime\n",
    "}\n",
    "enum Side { buy, sell }\n",
    "struct Point {\n",
    "    x: i64\n",
    "    y: i64\n",
    "}\n",
    "struct Mixed : Leg {\n",
    "    side: Side\n",
    "    size: i64\n",
    "    tags: list<i64>\n",
    "    stamps: list<zoned_datetime>\n",
    "}\n",
    "struct Parts : Leg {\n",
    "    pair: tuple<i64, str>\n",
    "    point: Point\n",
    "    names: set<str>\n",
    "    note: str?\n",
    "}\n",
    "abstract struct Inner {}\n",
    "struct One : Inner {\n",
    "    n: i64\n",
    "}\n",
    "struct Two : Inner {\n",
    "    n: i64\n",
    "}\n",
    "struct Holder : Leg {\n",
    "    inner: Inner\n",
    "}\n",
    "struct Wrapped : Leg {\n",
    "    timed: Timed\n",
    "}\n",
    "struct Boxed<T> : Leg {\n",
    "    value: T\n",
    "}\n",
    "struct Changes : Leg {\n",
    "    rank: i64\n",
    "    moved: delta<set<str>>\n",
    "    booked: delta<dict<str, i64>>\n",
    "}\n",
    "abstract struct Mid : Leg {}\n",
    "struct Deep : Mid {\n",
    "    n: i64\n",
    "}\n",
    "\n",
    "const fn order(lhs: Leg, rhs: Leg) -> CmpResult => lhs <=> rhs\n",
    "const fn as_leg(value: Mid) -> Leg => value\n",
    "const fn below(lhs: Leg, rhs: Leg) -> bool => lhs < rhs\n",
    "const fn at_most(lhs: Leg, rhs: Leg) -> bool => lhs <= rhs\n",
    "const fn equal(lhs: Leg, rhs: Leg) -> bool => lhs == rhs\n",
    "const fn unequal(lhs: Leg, rhs: Leg) -> bool => lhs != rhs\n",
    "\n",
    "test parent_order {\n",
    "    let low = Fixed(rate: 1.0)\n",
    "    let london = Timed(rank: 1, at: @2026-09-03T09:30+01:00[Europe/London])\n",
    "    let utc = Timed(rank: 1, at: @2026-09-03T08:30+00:00[UTC])\n",
    "    assert order(low, Fixed(rate: 2.0)) == .less\n",
    "    assert order(low, london) == .unordered\n",
    "    assert order(london, london) == .equivalent\n",
    "    assert order(london, utc) == .unordered\n",
    "    assert order(london, Timed(rank: 2, at: utc.at)) == .less\n",
    "}\n",
    "\n",
    "test parent_fields {\n",
    "    let nan = 0.0 / 0.0\n",
    "    assert order(Fixed(rate: 2.0), Fixed(rate: 1.0)) == .greater\n",
    "    assert order(Fixed(rate: nan), Fixed(rate: nan)) == .unordered\n",
    "    assert order(Fixed(rate: -0.0), Fixed(rate: 0.0)) == .equivalent\n",
    "    let buy = Mixed(side: Side.buy, size: 1, tags: [5], stamps: [])\n",
    "    assert order(buy, Mixed(side: Side.sell, size: 2, tags: [5], stamps: [])) == .unordered\n",
    "    assert order(buy, Mixed(side: Side.buy, size: 2, tags: [], stamps: [])) == .less\n",
    "    assert order(buy, Mixed(side: Side.buy, size: 1, tags: [0, 0], stamps: [])) == .less\n",
    "    assert order(buy, Mixed(side: Side.buy, size: 1, tags: [4], stamps: [])) == .greater\n",
    "    let stamped = Mixed(side: Side.buy, size: 1, tags: [5], stamps: [@2026-09-03T08:30+00:00[UTC]])\n",
    "    assert order(buy, stamped) == .unordered\n",
    "    assert order(stamped, stamped) == .equivalent\n",
    "    let parts = Parts(pair: (1, \"b\"), point: Point(x: 1, y: 9), names: [\"a\"], note: null)\n",
    "    assert order(parts, parts) == .equivalent\n",
    "    assert order(parts, Parts(pair: (1, \"c\"), point: Point(x: 0, y: 0), names: [], note: \"x\")) == .less\n",
    "    assert order(parts, Parts(pair: (1, \"b\"), point: Point(x: 1, y: 8), names: [], note: \"x\")) == .greater\n",
    "    assert order(parts, Parts(pair: (1, \"b\"), point: Point(x: 1, y: 9), names: [\"a\", \"b\"], note: \"x\")) == .less\n",
    "    assert order(parts, Parts(pair: (1, \"b\"), point: Point(x: 1, y: 9), names: [\"b\"], note: null)) == .unordered\n",
    "    assert order(parts, Parts(pair: (1, \"b\"), point: Point(x: 1, y: 9), names: [\"a\"], note: \"x\")) == .unordered\n",
    "}\n",
    "\n",
    "test parent_deltas {\n",
    "    let added = delta<set<str>>(added: [\"a\"])\n",
    "    let none = delta<set<str>>()\n",
    "    let booked = delta<dict<str, i64>>(updated: [\"a\": 1], removed: [\"b\"])\n",
    "    let dropped = delta<dict<str, i64>>(removed: [\"b\"])\n",
    "    let full = Changes(rank: 1, moved: added, booked: booked)\n",
    "    assert order(full, Changes(rank: 1, moved: added, booked: booked)) == .equivalent\n",
    "    assert order(Changes(rank: 1, moved: none, booked: dropped), Changes(rank: 1, moved: none, booked: dropped)) == .equivalent\n",
    "    assert order(Changes(rank: 1, moved: none, booked: booked), full) == .unordered\n",
    "    assert order(full, Changes(rank: 1, moved: none, booked: booked)) == .unordered\n",
    "    assert order(Changes(rank: 1, moved: added, booked: dropped), full) == .unordered\n",
    "    assert order(full, Changes(rank: 1, moved: added, booked: dropped)) == .unordered\n",
    "    assert order(full, Changes(rank: 2, moved: none, booked: dropped)) == .less\n",
    "    assert equal(full, full) && unequal(full, Changes(rank: 1, moved: none, booked: booked))\n",
    "}\n",
    "\n",
    "test parent_nesting {\n",
    "    assert order(Holder(inner: One(n: 1)), Holder(inner: One(n: 2))) == .less\n",
    "    assert order(Holder(inner: One(n: 1)), Holder(inner: Two(n: 1))) == .unordered\n",
    "    let london = Timed(rank: 1, at: @2026-09-03T09:30+01:00[Europe/London])\n",
    "    assert order(Wrapped(timed: london), Wrapped(timed: london)) == .equivalent\n",
    "    assert order(Wrapped(timed: london), Wrapped(timed: Timed(rank: 2, at: london.at))) == .unordered\n",
    "    assert order(Boxed<i64>(value: 1), Boxed<i64>(value: 2)) == .less\n",
    "    assert order(Boxed<i64>(value: 1), Boxed<f64>(value: 1.0)) == .unordered\n",
    "    assert order(as_leg(Deep(n: 1)), Deep(n: 2)) == .less\n",
    "    assert order(as_leg(Deep(n: 1)), Fixed(rate: 1.0)) == .unordered\n",
    "}\n",
    "\n",
    "test parent_operators {\n",
    "    let low = Fixed(rate: 1.0)\n",
    "    let high = Fixed(rate: 2.0)\n",
    "    let london = Timed(rank: 1, at: @2026-09-03T09:30+01:00[Europe/London])\n",
    "    let utc = Timed(rank: 1, at: @2026-09-03T08:30+00:00[UTC])\n",
    "    assert below(low, high) && !below(high, low) && at_most(low, low)\n",
    "    assert !below(low, london) && !below(london, low) && !at_most(low, london)\n",
    "    assert equal(low, Fixed(rate: 1.0)) && unequal(low, high)\n",
    "    assert equal(london, london) && unequal(london, utc) && unequal(low, london)\n",
    "}\n",
);

/// OPS-14 (#192): two values typed as one concrete struct with a field
/// that has no `compare_` have no `<`. `hgl emit` writes no program
/// with a rejection case, so only the test run is given it.
const REJECTED: &str = concat!(
    "\n",
    "# expect-error(operator, \"operator.no_candidate\")\n",
    "const fn timed_below(lhs: Timed, rhs: Timed) -> bool => lhs < rhs\n",
);

/// The path of the program's own module under `root`, written there with
/// core, and with `extra` after [`SOURCE`].
fn write_program(root: &Path, extra: &str) -> String {
    write_core(root);
    write(root, "audit.parent_order.hgl", &format!("{SOURCE}{extra}"))
}

/// OPS-14: the hgraph target writes a call of core's native candidate for
/// two values typed as one abstract struct as the library's provider,
/// `hglrt::compare__S_S`, given the parent (NATIVE-7), and does not report
/// it as a candidate it does not write.
#[cfg(feature = "nightly")]
#[test]
fn the_abstract_parent_candidate_is_written_as_its_provider() {
    let root = scratch("parent-order-emit");
    write_program(&root, "");
    let out = root.join("out");
    let output = hgl_in(
        &[
            "emit",
            "--target",
            "hgraph",
            "--out",
            &out.display().to_string(),
            &root.display().to_string(),
        ],
        &[],
        &[],
    );
    assert!(
        output.status.success(),
        "{}{}",
        text(&output.stdout),
        text(&output.stderr)
    );
    let unit = std::fs::read_to_string(out.join("modules/mod-audit-parent_order.cpp"))
        .expect("the module's unit is written");
    assert!(
        unit.contains("return ::hglrt::compare__S_S<::hgl::audit_hgl::parent_order_hgl::m_::Leg_hgl>(lhs_hgl, rhs_hgl);"),
        "{unit}"
    );
}

/// OPS-14 (hgl_core#194): two values typed as one abstract struct compare
/// at run time. Different concrete structs, and one generic struct with
/// different arguments, are `unordered`; one struct compares field by
/// field in order, a field whose type has no `compare_` (an enum, a
/// nullable, a `zoned_datetime`, a list of one, a concrete struct with
/// one) by its `==`, a set's and a dictionary's delta among them
/// (TYPE-16b, #1508); a nested parent compares the same way. OPS-12's
/// `<`, `<=`, `==` and `!=` read the outcome. Two values typed as one
/// concrete struct with an unordered field have no `<` (#192).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn values_typed_as_one_abstract_struct_compare_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("parent-order-sdk");
    let program = write_program(&root, REJECTED);
    let output = hgl_in(
        &[
            "test",
            &root.display().to_string(),
            "--test-path",
            &program,
            "--target",
            "hgraph",
        ],
        &[],
        &[],
    );
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with(
            "rejection cases: 1 passed, 0 failed\nexecutable cases: 5 passed, 0 failed, 0 not run\n"
        ),
        "{stdout}"
    );
}
