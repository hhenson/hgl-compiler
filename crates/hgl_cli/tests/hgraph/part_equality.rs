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

/// TST-1: a test's candidates are in view in its module's test runs. A
/// production function's `Grade?` beside a `Grade`, and its tuple of
/// `Grade`s, compare by the `eq_` a test declares when that test calls
/// it; and a production `eq_` that calls an operator a test answers is
/// called in the test's instance of it, inside a tuple as directly (r22
/// review probes).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_part_is_compared_with_the_test_candidates_in_view_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("part-equality-scope");
    let scoped = write(
        &root,
        "scoped.hgl",
        concat!(
            "module scoped\n",
            "struct Grade {\n",
            "    label: str\n",
            "    rank: i64\n",
            "}\n",
            "const fn same(lhs: Grade, rhs: Grade?) -> bool => lhs == rhs\n",
            "const fn pair(lhs: Grade, rhs: Grade) -> bool => (lhs, 1) == (rhs, 1)\n",
            "test ranks {\n",
            "    impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n",
            "    assert same(Grade(label: \"a\", rank: 1), Grade(label: \"b\", rank: 1))\n",
            "    assert pair(Grade(label: \"a\", rank: 1), Grade(label: \"b\", rank: 1))\n",
            "}\n",
        ),
    );
    let instanced = write(
        &root,
        "instanced.hgl",
        concat!(
            "module instanced\n",
            "struct Grade {\n",
            "    label: str\n",
            "    rank: i64\n",
            "}\n",
            "operator rank_key<T>(value: T) -> i64\n",
            "impl const fn rank_key<T>(value: T) -> i64 => 0\n",
            "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => rank_key(lhs) == rank_key(rhs)\n",
            "test keyed {\n",
            "    impl const fn rank_key(value: Grade) -> i64 => value.rank\n",
            "    let a = Grade(label: \"a\", rank: 1)\n",
            "    let b = Grade(label: \"a\", rank: 2)\n",
            "    assert a != b\n",
            "    assert (a, 1) != (b, 1)\n",
            "}\n",
        ),
    );
    for (file, expected) in [
        (&scoped, "passed   executable  scoped::ranks\n"),
        (&instanced, "passed   executable  instanced::keyed\n"),
    ] {
        let output = hgl_in(&["test", file, "--target", "hgraph"], &[], &[]);
        let stdout = text(&output.stdout);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{stdout}{}",
            text(&output.stderr)
        );
        assert_eq!(
            stdout,
            format!(
                "{expected}rejection cases: 0 passed, 0 failed\n\
                 executable cases: 1 passed, 0 failed, 0 not run\n"
            )
        );
    }
}

/// OPS-1, OPS-12, GEN-5: `==` of a `Grade` and a `str?` calls the `eq_`
/// the program declares for the two, and `!=` of them core's `ne_<L, R>`
/// over it (r22 round 2). A result is taken whole (ERR-15) and a tuple
/// written out is read as the candidate's parameter (EXPR-8) (round 3).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_declared_mixed_nullable_pair_is_called_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("part-equality-mixed");
    let file = write(
        &root,
        "mixed.hgl",
        concat!(
            "module mixed\n",
            "struct Grade {\n",
            "    label: str\n",
            "}\n",
            "impl const fn eq_(lhs: Grade, rhs: str?) -> bool => lhs.label == rhs\n",
            "const fn declared(lhs: Grade, rhs: str?) -> bool => lhs == rhs\n",
            "impl const fn eq_(lhs: result<i64, error>, rhs: str?) -> bool => rhs == \"ok\"\n",
            "impl const fn eq_(lhs: tuple<f64, bool>, rhs: str?) -> bool => lhs[1] && rhs == \"yes\"\n",
            "const fn attempt() -> result<i64, error> => ok(7)\n",
            "const fn whole(lhs: result<i64, error>, rhs: str?) -> bool => lhs == rhs\n",
            "const fn fitted(rhs: str?) -> bool => (1, true) == rhs\n",
            "test labels {\n",
            "    let pass = Grade(label: \"pass\")\n",
            "    assert declared(pass, \"pass\")\n",
            "    assert !declared(pass, \"fail\")\n",
            "    assert !declared(pass, null)\n",
            "    let held: str? = \"pass\"\n",
            "    assert pass == held\n",
            "    let other: str? = \"fail\"\n",
            "    assert pass != other\n",
            "    assert whole(attempt(), \"ok\")\n",
            "    assert !whole(attempt(), null)\n",
            "    assert fitted(\"yes\")\n",
            "    assert !fitted(null)\n",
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
        "passed   executable  mixed::labels\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 1 passed, 0 failed, 0 not run\n"
    );
}
