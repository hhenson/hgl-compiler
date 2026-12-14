//! Core's structural `==` of a tuple, a list, a dictionary, a struct
//! and a nullable whose part's type has an equality the program declares,
//! run on the SDK (#1748). OPS-2: "A field, a position, and a value is
//! equal as `==` of its own type has it, at every depth: by the candidate
//! selected for that type, a `compare_` or a more specific `eq_` where it
//! has one".

use super::{hgl_in, scratch, sdk_named, text, write};

/// OPS-2, OPS-12, TYPE-14: `Grade`'s `eq_` compares ranks alone, and
/// `Money`'s `compare_` cents alone. Each comparison of a value that holds
/// one, `==` and `!=`, through a generic function's requirement, and a
/// `Grade?` beside a `Grade`, compares that part by it.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_part_is_compared_by_its_declared_equality_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("part-equality");
    let file = write(
        &root,
        "probe.hgl",
        concat!(
            "module probe\n",
            "struct Grade {\n",
            "    label: str\n",
            "    rank: i64\n",
            "}\n",
            "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n",
            "struct Money {\n",
            "    cents: i64\n",
            "    note: str\n",
            "}\n",
            "impl const fn compare_(lhs: Money, rhs: Money) -> CmpResult => lhs.cents <=> rhs.cents\n",
            "struct Report {\n",
            "    grade: Grade\n",
            "    count: i64\n",
            "}\n",
            "struct Box<T> {\n",
            "    value: T\n",
            "}\n",
            "const fn same<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool => a == b\n",
            "test tuples {\n",
            "    let pass = Grade(label: \"pass\", rank: 1)\n",
            "    let merit = Grade(label: \"merit\", rank: 1)\n",
            "    let fail = Grade(label: \"fail\", rank: 0)\n",
            "    assert (pass, 3) == (merit, 3)\n",
            "    assert (pass, 3) != (fail, 3)\n",
            "    assert !((pass, 3) != (merit, 3))\n",
            "    assert ((pass, 3), 4) == ((merit, 3), 4)\n",
            "    let a: tuple<Grade, i64?> = (pass, null)\n",
            "    let b: tuple<Grade, i64?> = (merit, null)\n",
            "    assert a == b\n",
            "    let c: tuple<Grade, i64?>? = (pass, 3)\n",
            "    let d: tuple<Grade, i64?> = (merit, 3)\n",
            "    assert c == d\n",
            "    let e: tuple<Grade, i64?> = (fail, 3)\n",
            "    assert c != e\n",
            "    let f: tuple<Grade, i64?>? = (merit, 3)\n",
            "    assert c == f\n",
            "    assert f != null\n",
            "    assert same((pass, 3), (merit, 3))\n",
            "}\n",
            "test collections {\n",
            "    let pass = Grade(label: \"pass\", rank: 1)\n",
            "    let merit = Grade(label: \"merit\", rank: 1)\n",
            "    let fail = Grade(label: \"fail\", rank: 0)\n",
            "    assert [pass, fail] == [merit, fail]\n",
            "    assert [pass] != [merit, fail]\n",
            "    assert [pass] != [fail]\n",
            "    assert {\"a\": pass} == {\"a\": merit}\n",
            "    assert {\"a\": pass} != {\"b\": merit}\n",
            "    assert {\"a\": pass} != {\"a\": fail}\n",
            "    let n: list<Grade?> = [pass, null]\n",
            "    let m: list<Grade?> = [merit, null]\n",
            "    assert n == m\n",
            "}\n",
            "test structs {\n",
            "    let pass = Grade(label: \"pass\", rank: 1)\n",
            "    let merit = Grade(label: \"merit\", rank: 1)\n",
            "    assert Report(grade: pass, count: 2) == Report(grade: merit, count: 2)\n",
            "    assert Report(grade: pass, count: 2) != Report(grade: merit, count: 3)\n",
            "    assert Box(value: pass) == Box(value: merit)\n",
            "    assert (Money(cents: 5, note: \"x\"), 1) == (Money(cents: 5, note: \"y\"), 1)\n",
            "    assert (Money(cents: 5, note: \"x\"), 1) != (Money(cents: 6, note: \"x\"), 1)\n",
            "    let g: Grade? = null\n",
            "    assert g != pass\n",
            "    let h: Grade? = merit\n",
            "    assert h == pass\n",
            "    assert pass == h\n",
            "    assert h != Grade(label: \"pass\", rank: 2)\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert_eq!(
        stdout,
        "passed   executable  probe::tuples\n\
         passed   executable  probe::collections\n\
         passed   executable  probe::structs\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 3 passed, 0 failed, 0 not run\n"
    );
}
