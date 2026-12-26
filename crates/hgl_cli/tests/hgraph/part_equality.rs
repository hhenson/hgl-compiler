//! Core's structural `==` of a tuple, a list, a dictionary, a struct
//! and a nullable whose part's type has an equality the program declares,
//! run on the SDK (#1748). OPS-2: "A field, a position, and a value is
//! equal as `==` of its own type has it, at every depth: by the candidate
//! selected for that type, a `compare_` or a more specific `eq_` where it
//! has one".

use std::collections::HashMap;
use std::path::Path;
use std::process::Output;

use super::{argument, hgl_in, scratch, sdk_named, text, write};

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

/// Writes each `(module, source)` to its own file under a scratch
/// directory named `name`, runs `hgl test` on it on hgraph, and checks
/// its one test, `t`, passes. Each case is a module of its own, so no
/// other comparison in it records what `==` selects for its types first.
fn each_passes(name: &str, cases: &[(&str, &str)]) {
    let root = scratch(name);
    for (module, source) in cases {
        let file = write(&root, &format!("{module}.hgl"), source);
        let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
        let stdout = text(&output.stdout);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{module}: {stdout}{}",
            text(&output.stderr)
        );
        assert_eq!(
            stdout,
            format!(
                "passed   executable  {module}::t\n\
                 rejection cases: 0 passed, 0 failed\n\
                 executable cases: 1 passed, 0 failed, 0 not run\n"
            ),
            "{module}"
        );
    }
}

/// OPS-12, GEN-5, EXPR-19: a candidate a program declares for a pair
/// whole, `Grade?` with `Grade?`, a `Grade` with a `Grade?`, a result
/// with an `i64?` (ERR-15), is called by the symbol as by its name; a
/// test against `null` stays one. EXPR-5: `(null, true)` and `.dark` are
/// read as its parameters. OPS-2: an `i64?` beside an `f64` is compared
/// by the numeric candidate a named call selects (r6 4, 5, 6, 9).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_declared_whole_pair_is_called_by_its_symbol_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    each_passes(
        "part-equality-whole",
        &[
            (
                "nullables",
                concat!(
                    "module nullables\n",
                    "struct Grade {\n",
                    "    label: str\n",
                    "    rank: i64\n",
                    "}\n",
                    "impl const fn eq_(lhs: Grade?, rhs: Grade?) -> bool => false\n",
                    "test t {\n",
                    "    let a: Grade? = Grade(label: \"a\", rank: 1)\n",
                    "    let b: Grade? = Grade(label: \"a\", rank: 1)\n",
                    "    assert !(a == b)\n",
                    "    assert a != b\n",
                    "    assert a != null\n",
                    "}\n",
                ),
            ),
            (
                "mixed",
                concat!(
                    "module mixed\n",
                    "struct Grade {\n",
                    "    label: str\n",
                    "    rank: i64\n",
                    "}\n",
                    "impl const fn eq_(lhs: Grade, rhs: Grade?) -> bool => false\n",
                    "impl const fn ne_(lhs: Grade, rhs: Grade?) -> bool => false\n",
                    "test t {\n",
                    "    let a = Grade(label: \"a\", rank: 1)\n",
                    "    let b: Grade? = Grade(label: \"a\", rank: 1)\n",
                    "    assert !(a == b)\n",
                    "    assert !(a != b)\n",
                    "}\n",
                ),
            ),
            (
                "results",
                concat!(
                    "module results\n",
                    "impl const fn eq_(lhs: result<i64, error>, rhs: i64?) -> bool => true\n",
                    "const fn one() -> result<i64, error> => ok(1)\n",
                    "test t {\n",
                    "    let held: i64? = 2\n",
                    "    assert one() == held\n",
                    "}\n",
                ),
            ),
            (
                "contextual",
                concat!(
                    "module contextual\n",
                    "enum Tone { dark, light }\n",
                    "impl const fn eq_(lhs: tuple<i64?, bool>, rhs: str?) -> bool => rhs == \"yes\"\n",
                    "impl const fn eq_(lhs: Tone, rhs: str?) -> bool => rhs == \"dark\"\n",
                    "const fn pair(rhs: str?) -> bool => (null, true) == rhs\n",
                    "const fn tone(rhs: str?) -> bool => .dark == rhs\n",
                    "test t {\n",
                    "    assert pair(\"yes\")\n",
                    "    assert !pair(null)\n",
                    "    assert tone(\"dark\")\n",
                    "}\n",
                ),
            ),
            (
                "configured",
                concat!(
                    "module configured\n",
                    "struct Grade {\n",
                    "    rank: i64\n",
                    "}\n",
                    "impl const fn eq_<const flavor: i64>(a: Grade?, b: Grade?) -> bool => flavor == 1\n",
                    "impl const fn ne_<const flavor: i64>(a: Grade?, b: Grade?) -> bool => flavor != 1\n",
                    "test t {\n",
                    "    let a: Grade? = Grade(rank: 1)\n",
                    "    let b: Grade? = Grade(rank: 2)\n",
                    "    assert a =={flavor: 1} b\n",
                    "    assert !(a !={flavor: 1} b)\n",
                    "    assert eq_{flavor: 1}(a, b)\n",
                    "    assert !ne_{flavor: 1}(a, b)\n",
                    "}\n",
                ),
            ),
            (
                "scaled",
                concat!(
                    "module scaled\n",
                    "struct Grade {\n",
                    "    rank: i64\n",
                    "}\n",
                    "impl const fn eq_(a: Grade?, b: Grade?, scale: i64 = 1) -> bool => scale == 2\n",
                    "impl const fn ne_(a: Grade?, b: Grade?, scale: i64 = 1) -> bool => scale != 2\n",
                    "const fn symbol(a: Grade?, b: Grade?, s: i64?) -> bool => a =={scale: s} b\n",
                    "const fn nsymbol(a: Grade?, b: Grade?, s: i64?) -> bool => a !={scale: s} b\n",
                    "const fn named(a: Grade?, b: Grade?, s: i64?) -> bool => eq_(a, b, scale: s)\n",
                    "const fn nnamed(a: Grade?, b: Grade?, s: i64?) -> bool => ne_(a, b, scale: s)\n",
                    "test t {\n",
                    "    let a: Grade? = Grade(rank: 1)\n",
                    "    assert symbol(a, null, 2)\n",
                    "    assert !nsymbol(a, null, 2)\n",
                    "    assert named(a, null, 2)\n",
                    "    assert !nnamed(a, null, 2)\n",
                    "}\n",
                ),
            ),
            (
                "numbers",
                concat!(
                    "module numbers\n",
                    "const fn near(x: i64?) -> bool => x == 2.0\n",
                    "test t {\n",
                    "    assert near(2)\n",
                    "    assert !near(3)\n",
                    "}\n",
                ),
            ),
        ],
    );
}

/// OPS-2: parts compared by their own equality where the target writes
/// them part by part, each case alone in its module. TYPE-10: a
/// fixed-size list part is given to a declared `eq_(list<Card>,
/// list<Card>)` as a list. GEN-7, GEN-16: a generic function's part of
/// type `T`, in a tuple (`both`) or as a `T?`'s payload (`held`), is
/// compared in its instance by the equality its requirement is answered
/// with. ERR-2: two results are equal where both succeed with equal
/// values, by the value's own equality, or both fail with equal errors.
/// A type held at many places is compared by one helper (r6 1, 2, 10,
/// 11; r18 2).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_part_is_compared_by_its_equality_in_each_shape_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let mut deep = String::from(concat!(
        "module deep\n",
        "struct S0 {\n",
        "    v: i64\n",
        "    w: i64\n",
        "}\n",
        "impl const fn eq_(lhs: S0, rhs: S0) -> bool => lhs.v == rhs.v\n",
    ));
    for level in 1..=18 {
        let below = level - 1;
        deep.push_str(&format!(
            "struct S{level} {{\n    a: list<S{below}>\n    b: list<S{below}>\n}}\n"
        ));
    }
    deep.push_str(concat!(
        "test t {\n",
        "    let x = S18(a: [], b: [S17(a: [], b: [])])\n",
        "    assert (x, 1) == (S18(a: [], b: [S17(a: [], b: [])]), 1)\n",
        "    assert (x, 1) != (S18(a: [], b: []), 1)\n",
        "}\n",
    ));
    let grade = concat!(
        "struct Grade {\n",
        "    label: str\n",
        "    rank: i64\n",
        "}\n",
        "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n",
    );
    // Each of `x == y`, `x != y`, `y == x` and `y != x` alone in its
    // module: a `null` `y` is unequal, not read (TYPE-14, r23 1).
    let held = |module: &str, written: &str, equal: bool| {
        let (is, not) = if equal { ("", "!") } else { ("!", "") };
        format!(
            "module {module}\n{grade}\
             const fn held<T>(x: T, y: T?) -> bool requires eq_(T, T) -> bool => {written}\n\
             test t {{\n    \
             assert {is}held(Grade(label: \"a\", rank: 1), Grade(label: \"b\", rank: 1))\n    \
             assert {not}held(Grade(label: \"a\", rank: 1), Grade(label: \"a\", rank: 2))\n    \
             assert {not}held(Grade(label: \"a\", rank: 1), null)\n\
             }}\n"
        )
    };
    let held_eq = held("held_eq", "x == y", true);
    let held_ne = held("held_ne", "x != y", false);
    let back_eq = held("back_eq", "y == x", true);
    let back_ne = held("back_ne", "y != x", false);
    let both = format!(
        "module both\n{grade}{}",
        concat!(
            "const fn both<T>(x: T, y: T) -> bool requires eq_(T, T) -> bool => (x, 1) == (y, 1)\n",
            "test t {\n",
            "    assert both(Grade(label: \"a\", rank: 1), Grade(label: \"b\", rank: 1))\n",
            "    assert !both(Grade(label: \"a\", rank: 1), Grade(label: \"a\", rank: 2))\n",
            "}\n",
        )
    );
    let results = format!(
        "module results\n{grade}{}",
        concat!(
            "const fn graded(rank: i64, label: str) -> result<Grade, str> => ok(Grade(label: label, rank: rank))\n",
            "const fn failed(message: str) -> result<Grade, str> => err(message)\n",
            "test t {\n",
            "    assert (graded(1, \"a\"), 1) == (graded(1, \"b\"), 1)\n",
            "    assert (graded(1, \"a\"), 1) != (graded(2, \"a\"), 1)\n",
            "    assert (graded(1, \"a\"), 1) != (failed(\"x\"), 1)\n",
            "    assert (failed(\"x\"), 1) == (failed(\"x\"), 1)\n",
            "    assert (failed(\"x\"), 1) != (failed(\"y\"), 1)\n",
            "}\n",
        )
    );
    each_passes(
        "part-equality-shapes",
        &[
            (
                "fixed",
                concat!(
                    "module fixed\n",
                    "struct Card {\n",
                    "    rank: i64\n",
                    "}\n",
                    "impl const fn eq_(lhs: list<Card>, rhs: list<Card>) -> bool => true\n",
                    "test t {\n",
                    "    let a: list<Card, 1> = [Card(rank: 1)]\n",
                    "    let b: list<Card, 1> = [Card(rank: 2)]\n",
                    "    assert (a, 1) == (b, 1)\n",
                    "}\n",
                ),
            ),
            ("held_eq", &held_eq),
            ("held_ne", &held_ne),
            ("back_eq", &back_eq),
            ("back_ne", &back_ne),
            ("both", &both),
            ("results", &results),
            ("deep", &deep),
        ],
    );
}

/// A module with a crossed pair of `eq_` candidates for `Grade` where
/// `crossed`, and `Grade`'s `eq_` by rank otherwise, with `body` after
/// it (#1773).
fn callback_module(crossed: bool, body: &str) -> String {
    let equality = if crossed {
        concat!(
            "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n",
            "impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n",
        )
    } else {
        "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n"
    };
    format!(
        "module callback\n\
         struct Grade {{\n    label: str\n    rank: i64\n}}\n\
         {equality}\
         const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n\
         const fn apply(f: const fn(tuple<Grade, i64>, tuple<Grade, i64>) -> bool, a: tuple<Grade, i64>, b: tuple<Grade, i64>) -> bool => f(a, b)\n\
         const fn outer<V>(f: const fn(V, V) -> bool, a: V, b: V) -> bool => f(a, b)\n\
         operator pick<X, Y>(f: const fn(X, X) -> bool, x: Y) -> i64\n\
         impl const fn pick(f: const fn(tuple<Grade, i64>, tuple<Grade, i64>) -> bool, x: i64) -> i64 => 1\n\
         impl const fn pick(f: const fn(i64, i64) -> bool, x: i64?) -> i64 => 2\n\
         const fn twice<V>(f: const fn(V, V) -> bool, a: V) -> bool => f(a, a)\n\
         operator chosen<X, Y>(f: const fn(X) -> bool, x: Y) -> i64\n\
         impl const fn chosen(f: const fn(tuple<Grade, i64>) -> bool, x: i64) -> i64 => 1\n\
         impl const fn chosen(f: const fn(i64) -> bool, x: i64?) -> i64 => 2\n\
         const fn lead<...Ps>(f: const fn(tuple<Grade, i64>, ...{{Ps}}) -> bool, given: tuple<Grade, i64>) -> bool => f(given)\n\
         const key: str = \"a\"\n\
         operator keep<...Ps>(f: const fn(...{{Ps}}) -> bool, x: Ps[key]) -> bool\n\
         impl const fn keep<...Ps>(f: const fn(...{{Ps}}) -> bool, x: Ps[key]) -> bool => true\n\
         operator reflect<...Ps, ...As>(f: const fn(...{{Ps}}) -> bool, args: ...{{As for f}}) -> bool\n\
         impl const fn reflect<...Ps, ...As>(f: const fn(...{{Ps}}) -> bool, args: ...{{As for f}}) -> bool\n    \
         requires each k in arg_keys(As) {{ As[k] in {{Ps[k]}} }} => true\n\
         {body}"
    )
}

/// OPS-2, GEN-5, GEN-16: a generic function or a bare equality operator
/// given as a callback, specialized for `tuple<Grade, i64>` whose `Grade`
/// has no one `==`, is rejected by `hgl emit` in analysis, where a call
/// of it directly is, and not left to the target to decline; given to
/// an overloaded `pick`, it does not drop the exact candidate for the
/// `i64?` one, nor where it is read in a lambda given to `chosen`, and
/// is found in a lambda `lead` keeps against its reflected template, and
/// in a direct anonymous call, or a `type(...)` query's operand
/// (TYPE-18), in one the keyed `keep` keeps. With
/// one equality for `Grade` the same callbacks are written (#1773).
#[test]
fn a_callback_with_a_part_of_no_one_equality_is_rejected_before_the_target() {
    let root = scratch("part-equality-callback");
    for (name, crossed, callback) in [
        ("same", true, "apply(same, x, x)"),
        ("operator", true, "apply(eq_, x, x)"),
        ("complement", true, "apply(ne_, x, x)"),
        ("generic", true, "outer(same, x, x)"),
        ("overload", true, "pick(eq_, 1) == 1"),
        ("lambda", true, "chosen(fn(a) => twice(same, a), 1) == 1"),
        ("reflected-lambda", true, "lead(fn(a) => twice(same, a), x)"),
        (
            "direct-call",
            true,
            "keep(fn(a: tuple<Grade, i64>) => (fn(b: tuple<Grade, i64>) => twice(same, b))(a), x)",
        ),
        (
            "type-query",
            true,
            "keep(fn(a: tuple<Grade, i64>) => type(twice(same, a)) == type(true), x)",
        ),
        ("reflected", true, "reflect(same, x, x)"),
        (
            "written",
            false,
            "apply(same, x, x) && apply(eq_, x, x) && outer(ne_, x, x) && pick(same, 1) == 1 \
             && reflect(same, x, x) && chosen(fn(a) => twice(same, a), 1) == 1 \
             && lead(fn(a) => twice(same, a), x) \
             && keep(fn(a: tuple<Grade, i64>) => (fn(b: tuple<Grade, i64>) => twice(same, b))(a), x) \
             && keep(fn(a: tuple<Grade, i64>) => type(twice(same, a)) == type(true), x)",
        ),
    ] {
        let file = write(
            &root,
            &format!("{name}/callback.hgl"),
            &callback_module(
                crossed,
                &format!("export const fn use_it(x: tuple<Grade, i64>) -> bool => {callback}\n"),
            ),
        );
        let out = root.join(name).join("out");
        let output = hgl_in(
            &[
                "emit",
                &file,
                "--target",
                "hgraph",
                "--out",
                &argument(&out),
            ],
            &[],
            &[],
        );
        let stderr = text(&output.stderr);
        assert!(!stderr.contains("target.unsupported"), "{name}: {stderr}");
        if crossed {
            assert_eq!(output.status.code(), Some(1), "{name}: {stderr}");
            assert_eq!(
                stderr
                    .matches("error[operator/operator.no_candidate]")
                    .count(),
                1,
                "{name}: {stderr}"
            );
        } else {
            assert_eq!(output.status.code(), Some(0), "{name}: {stderr}");
        }
    }
}

/// OPS-2, GEN-7, GEN-16: a generic wrapper that compares `tuple<T, i64>`
/// structurally, through a callback `apply(same, (x, 1))` or a direct
/// `same((x, 1), (x, 1))`, has the equality of its `T` part selected
/// where `T` is `Grade`, in the instance. With one `eq_` for `Grade`,
/// with or without the wrapper stating `requires eq_(T, T)`, `hgl emit`
/// writes it; with a crossed pair it is rejected there, in analysis,
/// `operator.no_candidate` once, and not left to the target (#1783).
#[test]
fn a_generic_wrapper_has_its_part_equality_selected_in_the_instance() {
    let root = scratch("part-equality-wrapper");
    let crossed = concat!(
        "impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n",
        "impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n",
    );
    let sole = "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n";
    for (name, equality, requires, wrapped) in [
        ("callback", crossed, "", "apply(same, (x, 1))"),
        ("direct", crossed, "", "same((x, 1), (x, 1))"),
        ("callback-sole", sole, "", "apply(same, (x, 1))"),
        ("direct-sole", sole, "", "same((x, 1), (x, 1))"),
        (
            "callback-stated",
            sole,
            " requires eq_(T, T) -> bool",
            "apply(same, (x, 1))",
        ),
        (
            "direct-stated",
            sole,
            " requires eq_(T, T) -> bool",
            "same((x, 1), (x, 1))",
        ),
    ] {
        let source = format!(
            "module wrapper\n\
             struct Grade {{\n    rank: i64\n}}\n\
             {equality}\
             const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n\
             const fn apply<T>(f: const fn(T, T) -> bool, x: T) -> bool => f(x, x)\n\
             const fn inner<T>(x: T) -> bool{requires} => {wrapped}\n\
             export const fn j(x: Grade) -> bool => inner(x)\n"
        );
        let file = write(&root, &format!("{name}/wrapper.hgl"), &source);
        let out = root.join(name).join("out");
        let output = hgl_in(
            &[
                "emit",
                &file,
                "--target",
                "hgraph",
                "--out",
                &argument(&out),
            ],
            &[],
            &[],
        );
        let stderr = text(&output.stderr);
        assert!(!stderr.contains("target.unsupported"), "{name}: {stderr}");
        if equality == crossed {
            assert_eq!(output.status.code(), Some(1), "{name}: {stderr}");
            assert_eq!(
                stderr
                    .matches("error[operator/operator.no_candidate]")
                    .count(),
                1,
                "{name}: {stderr}"
            );
        } else {
            assert_eq!(output.status.code(), Some(0), "{name}: {stderr}");
        }
    }
}

/// OPS-2, GEN-7 (I1), GEN-13: selecting equality for the `Tag<N>` part
/// in the instance must give the same answer as writing `Tag<2>` directly,
/// both for a call of `same` and for `same` as a callback (#1795).
#[test]
fn a_value_argument_selects_the_part_equality_in_the_instance() {
    let root = scratch("part-equality-value");
    let crossed = concat!(
        "impl const fn eq_<T>(lhs: T, rhs: Tag<2>) -> bool => true\n",
        "impl const fn eq_<T>(lhs: Tag<2>, rhs: T) -> bool => false\n",
    );
    let sole = "impl const fn eq_(lhs: Tag<2>, rhs: Tag<2>) -> bool => lhs.rank == rhs.rank\n";
    for (wrapper, inner, invoke) in [
        ("concrete", "inner(x: Tag<2>)", "inner(x)"),
        ("generic", "inner<const N: i64>(x: Tag<N>)", "inner(x)"),
        (
            "expression",
            "inner<const N: i64>(x: Tag<N + 1>)",
            "inner<1>(x)",
        ),
    ] {
        for (form, call) in [
            ("direct", "same((x, 1), (x, 1))"),
            ("callback", "apply(same, (x, 1))"),
        ] {
            for (candidates, equality) in [("sole", sole), ("crossed", crossed)] {
                let name = format!("{wrapper}-{form}-{candidates}");
                let source = format!(
                    "module wrapper\n\
                     struct Tag<const N: i64> {{\n    rank: i64\n}}\n\
                     {equality}\
                     const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n\
                     const fn apply<T>(f: const fn(T, T) -> bool, x: T) -> bool => f(x, x)\n\
                     const fn {inner} -> bool => {call}\n\
                     export const fn j(x: Tag<2>) -> bool => {invoke}\n"
                );
                let file = write(&root, &format!("{name}/wrapper.hgl"), &source);
                let out = root.join(&name).join("out");
                let check = |args: &[&str]| {
                    let output = hgl_in(args, &[], &[]);
                    let stderr = text(&output.stderr);
                    let case = format!("{name} {}: {stderr}", args[0]);
                    if equality == crossed {
                        assert_eq!(output.status.code(), Some(1), "{case}");
                        assert_eq!(stderr.matches("error[").count(), 1, "{case}");
                        assert!(
                            stderr.contains("error[operator/operator.no_candidate]"),
                            "{case}"
                        );
                        assert!(stderr.contains("part of `Tag<2>`"), "{case}");
                    } else {
                        assert!(output.status.success(), "{case}");
                    }
                };
                check(&["check", &file]);
                check(&[
                    "emit",
                    &file,
                    "--target",
                    "hgraph",
                    "--out",
                    &argument(&out),
                ]);
                if equality == sole {
                    let cpp = std::fs::read_to_string(out.join("modules/mod-wrapper.cpp")).unwrap();
                    assert!(
                        cpp.contains("::c_::eq_"),
                        "{name}: missing call to Tag<2>'s eq_"
                    );
                }
            }
        }
    }
}

/// OPS-2, GEN-7: a part of a generic wrapper's comparison that is
/// concrete in the declaration, as the `Grade` of `tuple<T, Grade>`, is
/// reported where the declaration is read and not again by each instance
/// that reads it; a part its arguments make newly invalid, the `Other`
/// of `inner(Other, ...)` whose `==` is crossed too, is reported once for
/// that instance (#1783, Sol 10174). The declaration's report stands for
/// its own comparison site only: a second comparison in the body, of
/// `tuple<T, i64>`, makes the same `Grade` newly invalid where `T` is
/// `Grade`, and is reported once for that instance (Sol 10179).
#[test]
fn an_instance_does_not_repeat_a_part_its_declaration_reported() {
    let root = scratch("part-equality-wrapper-repeat");
    let crossed = |name: &str| {
        format!(
            "impl const fn eq_<T>(lhs: T, rhs: {name}) -> bool => true\n\
             impl const fn eq_<T>(lhs: {name}, rhs: T) -> bool => false\n"
        )
    };
    // Each body with the `Grade` and `Other` reports expected: the
    // declaration's `Grade`, once, and `k`'s `Other` for each site that
    // holds `T`; and `j`'s `Grade` for a site that does not hold it.
    for (name, wrapped, grades, others) in [
        ("direct", "same((x, g), (x, g))", 1, 1),
        ("callback", "apply(same, (x, g))", 1, 1),
        (
            "direct-two-sites",
            "same((x, g), (x, g)) && same((x, 1), (x, 1))",
            2,
            2,
        ),
        (
            "callback-two-sites",
            "apply(same, (x, g)) && apply(same, (x, 1))",
            2,
            2,
        ),
    ] {
        let source = format!(
            "module repeat\n\
             struct Grade {{\n    rank: i64\n}}\n\
             struct Other {{\n    rank: i64\n}}\n\
             {}{}\
             const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n\
             const fn apply<T>(f: const fn(T, T) -> bool, x: T) -> bool => f(x, x)\n\
             const fn inner<T>(x: T, g: Grade) -> bool => {wrapped}\n\
             export const fn j(x: Grade, g: Grade) -> bool => inner(x, g)\n\
             export const fn k(x: Other, g: Grade) -> bool => inner(x, g)\n",
            crossed("Grade"),
            crossed("Other"),
        );
        let file = write(&root, &format!("{name}/repeat.hgl"), &source);
        let out = root.join(name).join("out");
        let output = hgl_in(
            &[
                "emit",
                &file,
                "--target",
                "hgraph",
                "--out",
                &argument(&out),
            ],
            &[],
            &[],
        );
        let stderr = text(&output.stderr);
        assert!(!stderr.contains("target.unsupported"), "{name}: {stderr}");
        assert_eq!(output.status.code(), Some(1), "{name}: {stderr}");
        let reports: Vec<&str> = stderr
            .lines()
            .filter(|line| line.starts_with("error[operator/operator.no_candidate]"))
            .collect();
        let each = |part: &str| reports.iter().filter(|line| line.contains(part)).count();
        assert_eq!(each("part of `Grade`"), grades, "{name}: {stderr}");
        assert_eq!(each("part of `Other`"), others, "{name}: {stderr}");
        assert_eq!(reports.len(), grades + others, "{name}: {stderr}");
        assert!(
            reports
                .iter()
                .all(|line| !line.contains("tuple<Grade, Grade>")),
            "{name}: {stderr}"
        );
    }
}

/// OPS-2, GEN-7: a part reported by an overload's trial reading that is
/// taken back is no report the declaration made, so the instance of the
/// generic wrapper whose chosen overload reads the lambda reports its
/// `Grade` once, in either order of the two overloads: the primary span
/// is the call that makes the instance, the related one the `==` in its
/// body (#1783, Astra 10190).
#[test]
fn a_taken_back_trial_leaves_no_reported_part_behind() {
    let root = scratch("part-equality-trial");
    let exact = "impl const fn choose(f: const fn(Grade) -> bool, x: i64) -> i64 => 1\n";
    let generic = "impl const fn choose<V>(f: const fn(V) -> bool, x: V) -> i64 => 2\n";
    for (name, first, second) in [
        ("exact-first", exact, generic),
        ("generic-first", generic, exact),
    ] {
        let source = format!(
            "module trial\n\
             struct Grade {{\n    rank: i64\n}}\n\
             impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n\
             impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n\
             operator choose<X, Y>(f: const fn(X) -> bool, x: Y) -> i64\n\
             {first}{second}\
             const fn inner<T>(x: T) -> bool => choose(fn(a) => (a, 1) == (a, 1), x) == 2\n\
             export const fn j(x: Grade) -> bool => inner(x)\n"
        );
        let file = write(&root, &format!("{name}/trial.hgl"), &source);
        let out = root.join(name).join("out");
        let output = hgl_in(
            &[
                "emit",
                &file,
                "--target",
                "hgraph",
                "--out",
                &argument(&out),
            ],
            &[],
            &[],
        );
        let stderr = text(&output.stderr);
        assert!(!stderr.contains("target.unsupported"), "{name}: {stderr}");
        assert_eq!(output.status.code(), Some(1), "{name}: {stderr}");
        assert_eq!(
            stderr
                .matches("error[operator/operator.no_candidate]")
                .count(),
            1,
            "{name}: {stderr}"
        );
        let report = &stderr[stderr
            .find("error[operator/operator.no_candidate]")
            .unwrap()..];
        // The call that makes the instance is the primary span, on line
        // 11 under the exact overload first or generic first alike.
        assert!(report.contains("trial.hgl:11:40"), "{name}: {stderr}");
        assert!(
            report.contains("the instance's body rejects here"),
            "{name}: {stderr}"
        );
        assert!(
            report.contains("makes the instance `inner<Grade>`"),
            "{name}: {stderr}"
        );
    }
}

/// OPS-2, GEN-7: where the one implementation of an operator is the
/// failed trial of a callback, its errors stand with the call, and so do
/// the parts they reported: the `Grade` of `tuple<T, Grade>` is reported
/// at the declaration, direct or through `same`, and not again by the
/// instance `inner<bool>`; a part the instance makes newly invalid, the
/// `Grade` of `tuple<T, i64>` where `T` is `Grade`, is reported once
/// (#1783, Astra 10199).
#[test]
fn a_sole_failed_trial_keeps_the_parts_it_reported() {
    let root = scratch("part-equality-sole-trial");
    for (name, body, argument_type, reports) in [
        ("direct", "(a, g) == (a, g)", "bool", 1),
        ("callback", "same((a, g), (a, g))", "bool", 1),
        // Three callbacks, each at its own site: each is reported once.
        (
            "direct-sites",
            "(a, g) == (a, g), x) == 2 && choose(fn(b) => (b, g) == (b, g), x) == 2 && choose(fn(c) => (c, g) == (c, g)",
            "bool",
            3,
        ),
        ("direct-new-part", "(a, 1) == (a, 1)", "Grade", 1),
        ("callback-new-part", "same((a, 1), (a, 1))", "Grade", 1),
    ] {
        let source = format!(
            "module sole\n\
             struct Grade {{\n    rank: i64\n}}\n\
             impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n\
             impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n\
             const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n\
             operator choose<X, Y>(f: const fn(X) -> bool, x: Y) -> i64\n\
             impl const fn choose<V>(f: const fn(V) -> bool, x: V) -> i64 => 2\n\
             const fn inner<T>(x: T, g: Grade) -> bool => choose(fn(a) => {body}, x) == 2\n\
             export const fn j(x: {argument_type}, g: Grade) -> bool => inner(x, g)\n"
        );
        let file = write(&root, &format!("{name}/sole.hgl"), &source);
        let out = root.join(name).join("out");
        let output = hgl_in(
            &[
                "emit",
                &file,
                "--target",
                "hgraph",
                "--out",
                &argument(&out),
            ],
            &[],
            &[],
        );
        let stderr = text(&output.stderr);
        assert!(!stderr.contains("target.unsupported"), "{name}: {stderr}");
        assert_eq!(output.status.code(), Some(1), "{name}: {stderr}");
        assert_eq!(
            stderr
                .matches("error[operator/operator.no_candidate]")
                .count(),
            reports,
            "{name}: {stderr}"
        );
        // The declaration's report is at the `==` of its body, line 10;
        // the instance's, the call that makes it, on line 11.
        let line = if argument_type == "bool" {
            "sole.hgl:10:"
        } else {
            "sole.hgl:11:"
        };
        assert!(stderr.contains(line), "{name}: {stderr}");
    }
}

/// FN-10, GEN-16, OPS-2: with `Grade`'s `==` crossed, a lambda given to
/// `scalar`, whose exact `fn(i64)` candidate is selected over a widening
/// `fn(tuple<Grade, i64>)`, reads `twice(same, b)` for `i64` alone: the
/// discarded candidate's reading of the direct call is not checked, so
/// `hgl emit` writes it whichever candidate is declared first, kept by
/// the keyed operator `keep` or a keyed function (#1773, Sol 10098), and
/// so where `twice(same, c)` is a `type(...)` query's operand (TYPE-18,
/// Astra 10108).
#[test]
fn a_discarded_overload_reading_is_not_a_fault_at_emit() {
    let root = scratch("part-equality-discarded");
    let exact = "impl const fn scalar(f: const fn(i64) -> bool, x: i64) -> bool => true\n";
    let widening =
        "impl const fn scalar(f: const fn(tuple<Grade, i64>) -> bool, x: i64?) -> bool => false\n";
    for (order, candidates) in [
        ("exact-first", format!("{exact}{widening}")),
        ("widening-first", format!("{widening}{exact}")),
    ] {
        for ((receiver, call), (form, callback)) in [("operator", "keep"), ("function", "kept")]
            .into_iter()
            .flat_map(|receiver| {
                [
                    ("direct", "(fn(b) -> bool => twice(same, b))(c)"),
                    ("query", "type(twice(same, c)) == type(true)"),
                ]
                .map(|form| (receiver, form))
            })
        {
            let name = format!("{order}-{receiver}-{form}");
            let file = write(
                &root,
                &format!("{name}/callback.hgl"),
                &callback_module(
                    true,
                    &format!(
                        "operator scalar<X, Y>(f: const fn(X) -> bool, x: Y) -> bool\n\
                         {candidates}\
                         const fn kept<...Ps>(f: const fn(...{{Ps}}) -> bool, x: Ps[key]) -> bool => true\n\
                         export const fn use_it(x: i64) -> bool => \
                         {call}(fn(a: i64) => scalar(fn(c) => {callback}, a), x)\n"
                    ),
                ),
            );
            let out = root.join(&name).join("out");
            let output = hgl_in(
                &[
                    "emit",
                    &file,
                    "--target",
                    "hgraph",
                    "--out",
                    &argument(&out),
                ],
                &[],
                &[],
            );
            let stderr = text(&output.stderr);
            assert_eq!(output.status.code(), Some(0), "{name}: {stderr}");
        }
    }
}

/// CTRL-12, CTRL-16, TYPE-18, OPS-2: a field loop's `if` guarded by
/// `type(twice(same, item))` folds to its chosen branch; in a lambda the
/// keyed `keep` keeps, `hgl emit` rejects the crossed `Grade` once in
/// analysis whichever field is declared first, for a keyed function and
/// a keyed public operator, and writes it with one equality (#1773,
/// Astra 10115).
#[test]
fn a_folded_guard_query_is_checked_at_emit() {
    let root = scratch("part-equality-folded-guard");
    for crossed in [true, false] {
        for (order, fields) in [
            ("ab", "    a: tuple<Grade, i64>\n    b: i64\n"),
            ("ba", "    b: i64\n    a: tuple<Grade, i64>\n"),
        ] {
            for (receiver, call) in [("operator", "keep"), ("function", "kept")] {
                let name = format!("{crossed}-{order}-{receiver}");
                let file = write(
                    &root,
                    &format!("{name}/callback.hgl"),
                    &callback_module(
                        crossed,
                        &format!(
                            "struct Mixed {{\n{fields}}}\n\
                             const fn kept<...Ps>(f: const fn(...{{Ps}}) -> bool, x: Ps[key]) -> bool => true\n\
                             export const fn use_it(x: Mixed) -> bool => {call}(fn(a: Mixed) -> bool {{\n    \
                             var hit = false\n    \
                             for k, item in a {{\n        \
                             if type(twice(same, item)) == type(true) {{ hit = true }}\n    \
                             }}\n    \
                             return hit\n\
                             }}, x)\n"
                        ),
                    ),
                );
                let out = root.join(&name).join("out");
                let output = hgl_in(
                    &[
                        "emit",
                        &file,
                        "--target",
                        "hgraph",
                        "--out",
                        &argument(&out),
                    ],
                    &[],
                    &[],
                );
                let stderr = text(&output.stderr);
                if crossed {
                    assert_eq!(output.status.code(), Some(1), "{name}: {stderr}");
                    assert_eq!(
                        stderr
                            .matches("error[operator/operator.no_candidate]")
                            .count(),
                        1,
                        "{name}: {stderr}"
                    );
                } else {
                    assert_eq!(output.status.code(), Some(0), "{name}: {stderr}");
                }
            }
        }
    }
}

/// OPS-2, GEN-16: a structural `==` reached through a callback, a
/// generic function's requirement or a bare `eq_` or `ne_`, compares
/// `Grade` by its declared `eq_`, ranks alone. GEN-5: `pick` selects its
/// exact `i64` candidate, which returns 1, and so does `chosen` given a
/// lambda whose `same` compares `tuple<Grade, i64>` (#1773, Sol 10080).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_callback_compares_a_part_by_its_declared_equality_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("part-equality-callback-sdk");
    let file = write(
        &root,
        "callback.hgl",
        &callback_module(
            false,
            concat!(
                "test t {\n",
                "    let pass = (Grade(label: \"pass\", rank: 1), 3)\n",
                "    let merit = (Grade(label: \"merit\", rank: 1), 3)\n",
                "    let fail = (Grade(label: \"fail\", rank: 0), 3)\n",
                "    assert apply(same, pass, merit)\n",
                "    assert !apply(same, pass, fail)\n",
                "    assert apply(eq_, pass, merit)\n",
                "    assert !apply(ne_, pass, merit)\n",
                "    assert apply(ne_, pass, fail)\n",
                "    assert outer(same, pass, merit)\n",
                "    assert outer(eq_, [pass], [merit])\n",
                "    assert pick(same, 1) == 1\n",
                "    assert pick(eq_, 1) == 1\n",
                "    assert pick(ne_, 1) == 1\n",
                "    assert reflect(same, pass, merit)\n",
                "    assert chosen(fn(a) => twice(same, a), 1) == 1\n",
                "    assert lead(fn(a) => twice(same, a), pass)\n",
                "}\n",
            ),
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
        "passed   executable  callback::t\n\
         rejection cases: 0 passed, 0 failed\n\
         executable cases: 1 passed, 0 failed, 0 not run\n"
    );
}

/// A module whose `Mixed` holds `fields`, with `Grade`'s and `Mark`'s
/// `==` crossed (two `eq_` that tie, GEN-5) where `crossed` names them,
/// and declared otherwise, whose `probe` gives `receiver` a lambda whose
/// field loop runs `step` for each field (CTRL-12). `requires` adds to
/// the `requires` of `same` and gives `twice` one, where not empty.
/// A batched row has its own module and admits only its own `Grade` and
/// `Mark` as the generic operand of a crossed candidate. That keeps the
/// original ties within the row and avoids ties for mixed-row operands
/// (UNIT-4, GEN-3, GEN-6).
fn field_loop_module(
    row: Option<&str>,
    crossed: [bool; 2],
    fields: &str,
    (receiver, step): (&str, &str),
    requires: [&str; 2],
) -> String {
    let (module, constraint) = match row {
        Some(name) => (name.replace('-', "_"), " requires T in {Grade, Mark}"),
        None => ("review".to_string(), ""),
    };
    let equality = |crossed: bool, name: &str| {
        if crossed {
            format!(
                "impl const fn eq_<T>(lhs: T, rhs: {name}) -> bool{constraint} => true\n\
                 impl const fn eq_<T>(lhs: {name}, rhs: T) -> bool{constraint} => false\n"
            )
        } else {
            format!("impl const fn eq_(lhs: {name}, rhs: {name}) -> bool => lhs.rank == rhs.rank\n")
        }
    };
    let [same, twice] = requires;
    format!(
        "module {module}\n\
         struct Grade {{ rank: i64 }}\n\
         struct Mark {{ rank: i64 }}\n\
         {}{}\
         const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool{same} => a == b\n\
         const fn twice<V>(f: const fn(V, V) -> bool, a: V) -> bool{twice} => f(a, a)\n\
         {}",
        equality(crossed[0], "Grade"),
        equality(crossed[1], "Mark"),
        field_loop_probe(fields, receiver, step),
    )
}

/// `Mixed` holding `fields`, the receivers `reflected` and `fixed`, and
/// a `probe` that gives `receiver` a lambda whose field loop runs `step`
/// for each field (CTRL-12).
fn field_loop_probe(fields: &str, receiver: &str, step: &str) -> String {
    format!(
        "struct Mixed {{\n{fields}}}\n\
         const key: str = \"p\"\n\
         const fn reflected<...Ps>(f: const fn(...{{Ps}}) -> bool, x: Ps[key]) -> bool => true\n\
         const fn fixed(f: const fn(Mixed) -> bool, x: Mixed) -> bool => f(x)\n\
         export const fn probe(x: Mixed) -> bool => {receiver}(fn(p: Mixed) -> bool {{\n    \
         var hit = false\n    \
         for k, item in p {{\n        \
         {step}\n    \
         }}\n    \
         return hit\n\
         }}, x)\n"
    )
}

/// The field loop steps of [`field_loop_module`]: a direct anonymous call
/// (FN-10), a `type(...)` query's operand (TYPE-18) in a folded guard
/// (CTRL-16), and a call in the loop's body itself, its callback grouped
/// `(same)` included.
const FIELD_LOOP_STEPS: [(&str, &str); 4] = [
    (
        "direct",
        "hit = (fn(b) -> bool => twice(same, b))(item) && hit",
    ),
    (
        "query",
        "if type(twice(same, item)) == type(true) { hit = true }",
    ),
    ("plain", "hit = twice(same, item) && hit"),
    ("grouped", "hit = twice((same), item) && hit"),
];

/// What one `hgl` command reported of a program.
struct Run {
    /// `check` or `emit`.
    command: &'static str,
    /// The exit code.
    code: Option<i32>,
    /// The parts its `operator.no_candidate` errors name, in order.
    parts: Vec<String>,
    /// Its standard error.
    stderr: String,
}

/// `hgl check`, then `hgl emit`, of the program of `files`, by path and
/// text, written under `root` in `name`.
fn reported_parts(root: &Path, name: &str, files: &[(&str, &str)]) -> [Run; 2] {
    for (path, text) in files {
        write(root, &format!("{name}/src/{path}"), text);
    }
    check_and_emit(&root.join(name)).map(|(command, output)| {
        let stderr = text(&output.stderr);
        let parts = stderr
            .lines()
            .filter_map(reported_part)
            .map(str::to_string)
            .collect();
        Run {
            command,
            code: output.status.code(),
            parts,
            stderr,
        }
    })
}

/// Run both CLI commands against the source tree under `root`.
fn check_and_emit(root: &Path) -> [(&'static str, Output); 2] {
    let source = argument(&root.join("src"));
    let out = argument(&root.join("out"));
    [
        ("check", hgl_in(&["check", &source], &[], &[])),
        (
            "emit",
            hgl_in(
                &["emit", &source, "--target", "hgraph", "--out", &out],
                &[],
                &[],
            ),
        ),
    ]
}

/// The part named in a structural equality error heading.
fn reported_part(heading: &str) -> Option<&str> {
    heading
        .strip_prefix("error[operator/operator.no_candidate]")?
        .split("its part of `")
        .nth(1)?
        .split('`')
        .next()
}

/// A field-loop matrix row, with its own source and expected rejections.
struct FieldLoopRow {
    name: String,
    source: String,
    parts: &'static [&'static str],
    requires_errors: usize,
}

/// Share the core load across a matrix and attribute each diagnostic to
/// its row by the rendered source location.
fn assert_field_loop_rows(root: &Path, rows: &[FieldLoopRow]) {
    let paths: Vec<_> = rows
        .iter()
        .map(|row| write(root, &format!("src/{}.hgl", row.name), &row.source))
        .collect();
    for (command, output) in check_and_emit(root) {
        let stderr = text(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{} {command}: {stderr}",
            root.display()
        );

        let mut by_path: HashMap<_, Vec<_>> = HashMap::new();
        for diagnostic in stderr.split("\n\n") {
            let mut lines = diagnostic.lines();
            let Some(heading) = lines.next() else {
                continue;
            };
            if !heading.starts_with("error[") && !heading.starts_with("warning[") {
                continue;
            }
            // The renderer prints a source header for each file in a
            // diagnostic. Split from the end to allow colons in the path.
            let mut locations = lines
                .filter_map(|line| line.trim_start().strip_prefix("┌─ "))
                .filter_map(|location| location.rsplitn(3, ':').nth(2));
            let path = locations.next().unwrap_or_else(|| {
                panic!("{command}: missing source location for {heading}\n{stderr}")
            });
            assert!(
                locations.all(|related| related == path),
                "{path} {command}: diagnostic crosses rows\n{diagnostic}"
            );
            by_path.entry(path).or_default().push(heading);
        }
        for (row, path) in rows.iter().zip(&paths) {
            let headings = by_path.remove(path.as_str()).unwrap_or_default();
            let parts: Vec<_> = headings
                .iter()
                .filter_map(|line| reported_part(line))
                .collect();
            let requires_errors = headings
                .iter()
                .filter(|line| line.starts_with("error[constraint/requires.unmet]"))
                .count();
            let tie_warnings = headings
                .iter()
                .filter(|line| line.starts_with("warning[operator.candidates_tie]"))
                .count();
            let name = &row.name;
            assert_eq!(parts, row.parts, "{name} {command}: {headings:?}");
            assert_eq!(
                requires_errors, row.requires_errors,
                "{name} {command}: {headings:?}"
            );
            assert_eq!(
                tie_warnings,
                2 * row.parts.len(),
                "{name} {command}: each crossed part declares two tied candidates: {headings:?}"
            );
            assert_eq!(
                headings.len(),
                row.parts.len() + row.requires_errors + tie_warnings,
                "{name} {command}: {headings:?}"
            );
        }
        assert!(
            by_path.is_empty(),
            "{command}: errors outside the matrix: {by_path:?}"
        );
    }
}

/// The errors `stderr` reports, by their heading.
fn errors(stderr: &str) -> usize {
    stderr
        .lines()
        .filter(|line| line.starts_with("error["))
        .count()
}

/// OPS-2, FN-10, FN-17, CTRL-12: a field loop in a lambda compares
/// `tuple<Grade, i64>` and `tuple<Mark, i64>` at one site. With both
/// `==` crossed each part is reported, whichever field is declared
/// first, for a reflected and a fixed receiver, by `hgl check` and
/// `hgl emit`; with one declared, the other alone (#1786).
#[test]
fn a_field_loop_reports_each_distinct_part_at_one_site() {
    let root = scratch("part-equality-field-loop-distinct");
    let mut rows = Vec::new();
    for (order, fields, first) in [
        (
            "gm",
            "    a: tuple<Grade, i64>\n    b: tuple<Mark, i64>\n",
            "Grade",
        ),
        (
            "mg",
            "    b: tuple<Mark, i64>\n    a: tuple<Grade, i64>\n",
            "Mark",
        ),
    ] {
        for receiver in ["reflected", "fixed"] {
            for (form, step) in FIELD_LOOP_STEPS {
                for (crossing, crossed) in [
                    ("both", [true, true]),
                    ("mark", [false, true]),
                    ("grade", [true, false]),
                ] {
                    let name = format!("{order}-{receiver}-{form}-{crossing}");
                    let source =
                        field_loop_module(Some(&name), crossed, fields, (receiver, step), ["", ""]);
                    let parts: &[_] = match crossing {
                        "both" if first == "Grade" => &["Grade", "Mark"],
                        "both" => &["Mark", "Grade"],
                        "mark" => &["Mark"],
                        _ => &["Grade"],
                    };
                    rows.push(FieldLoopRow {
                        name,
                        source,
                        parts,
                        requires_errors: 0,
                    });
                }
            }
        }
    }
    assert_field_loop_rows(&root, &rows);
}

/// GEN-3, OPS-2, FN-17, CTRL-12: in a field loop in a lambda, the
/// reading for `tuple<Grade, i64>` is rejected by a `requires` that
/// `tuple<Mark, i64>` meets, of `same` or of the `twice` given it, and
/// `Mark`'s `==` is crossed. The `requires.unmet` and `Mark`'s part are
/// each reported once, whichever field is declared first, for a
/// reflected and a fixed receiver: one reading's rejection does not
/// stand for another's (#1786).
#[test]
fn a_field_loop_reading_rejected_by_its_requires_leaves_another_checked() {
    let root = scratch("part-equality-field-loop-rejected");
    let mut rows = Vec::new();
    let only_mark = " U in {tuple<Mark, i64>}";
    for (order, fields) in [
        ("gm", "    a: tuple<Grade, i64>\n    b: tuple<Mark, i64>\n"),
        ("mg", "    b: tuple<Mark, i64>\n    a: tuple<Grade, i64>\n"),
    ] {
        for (rejecting, requires) in [
            ("same", [format!(" &&{only_mark}"), String::new()]),
            (
                "twice",
                [
                    String::new(),
                    format!(" requires{}", only_mark.replace('U', "V")),
                ],
            ),
        ] {
            for receiver in ["reflected", "fixed"] {
                for (form, step) in FIELD_LOOP_STEPS {
                    let name = format!("{order}-{rejecting}-{receiver}-{form}");
                    let source = field_loop_module(
                        Some(&name),
                        [false, true],
                        fields,
                        (receiver, step),
                        [&requires[0], &requires[1]],
                    );
                    rows.push(FieldLoopRow {
                        name,
                        source,
                        parts: &["Mark"],
                        requires_errors: 1,
                    });
                }
            }
        }
    }
    assert_field_loop_rows(&root, &rows);
}

/// OPS-2, CTRL-12, CTRL-16, TYPE-18: a field loop in a lambda compares
/// `tuple<Grade, i64>` for two fields at one site. With `Grade`'s `==`
/// crossed, the part is reported once there, for a fixed and a reflected
/// receiver, by `hgl check` and `hgl emit`; with it declared, by
/// neither, and the program is written (#1789), its direct anonymous
/// call in a fixed receiver's lambda among them (FN-10, #1884).
#[test]
fn a_field_loop_reports_a_repeated_part_once_at_one_site() {
    let root = scratch("part-equality-field-loop-repeated");
    let fields = "    a: tuple<Grade, i64>\n    c: tuple<Grade, i64>\n";
    for receiver in ["fixed", "reflected"] {
        for (form, step) in FIELD_LOOP_STEPS {
            for crossed in [true, false] {
                let name = format!("{receiver}-{form}-{crossed}");
                let module =
                    field_loop_module(None, [crossed, false], fields, (receiver, step), ["", ""]);
                for run in reported_parts(&root, &name, &[("review.hgl", &module)]) {
                    let (command, stderr) = (run.command, &run.stderr);
                    if crossed {
                        assert_eq!(run.code, Some(1), "{name} {command}: {stderr}");
                        assert_eq!(run.parts, ["Grade"], "{name} {command}: {stderr}");
                        assert_eq!(errors(stderr), 1, "{name} {command}: {stderr}");
                    } else {
                        assert_eq!(run.code, Some(0), "{name} {command}: {stderr}");
                    }
                }
            }
        }
    }
}

/// OPS-2, UNIT-4: `Grade` of `first` and `Grade` of `second` are two
/// types, each with its `==` crossed. Each is reported where one `==`
/// compares both, `tuple<first::Grade, second::Grade>`, a dictionary's
/// entry read on trial before it is read included, and where a field
/// loop compares one for each field, for a reflected and a fixed
/// receiver; `tuple<first::Grade, first::Grade>` reports its one once.
#[test]
fn a_part_named_alike_in_two_modules_is_reported_for_each() {
    let root = scratch("part-equality-two-modules");
    let module = |name: &str| {
        format!(
            "module {name}\n\
             export struct Grade {{ rank: i64 }}\n\
             impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n\
             impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n"
        )
    };
    let (first, second) = (module("first"), module("second"));
    let head = "module review\n\
                use first as f\n\
                use second as s\n\
                const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n\
                const fn twice<V>(f: const fn(V, V) -> bool, a: V) -> bool => f(a, a)\n";
    let mut cases = vec![
        (
            "both".to_string(),
            format!("{head}export const fn pair(x: tuple<f::Grade, s::Grade>) -> bool => x == x\n"),
            2,
        ),
        (
            "probed".to_string(),
            format!(
                "{head}export const fn pair(x: tuple<f::Grade, s::Grade>) -> bool {{\n    \
                 let m = {{\"k\": x == x}}\n    \
                 return true\n\
                 }}\n"
            ),
            2,
        ),
        (
            "one".to_string(),
            format!("{head}export const fn pair(x: tuple<f::Grade, f::Grade>) -> bool => x == x\n"),
            1,
        ),
    ];
    for receiver in ["reflected", "fixed"] {
        for (form, step) in FIELD_LOOP_STEPS {
            let fields = "    a: tuple<f::Grade, i64>\n    b: tuple<s::Grade, i64>\n";
            cases.push((
                format!("loop-{receiver}-{form}"),
                format!("{head}{}", field_loop_probe(fields, receiver, step)),
                2,
            ));
        }
    }
    for (name, review, reports) in cases {
        let files = [
            ("first.hgl", first.as_str()),
            ("second.hgl", second.as_str()),
            ("review.hgl", review.as_str()),
        ];
        for run in reported_parts(&root, &name, &files) {
            let (command, stderr) = (run.command, &run.stderr);
            assert_eq!(run.code, Some(1), "{name} {command}: {stderr}");
            assert_eq!(
                run.parts,
                vec!["Grade"; reports],
                "{name} {command}: {stderr}"
            );
            assert_eq!(errors(stderr), reports, "{name} {command}: {stderr}");
        }
    }
}

/// OPS-2, CTRL-12, GEN-7, GEN-20: a field loop in a lambda given to a
/// fixed receiver compares `tuple<Grade, i64>` for two fields with
/// `Grade`'s `==` crossed. `Grade` is reported once at its site where
/// each reading's report is the sole failed trial of `choose`, restored
/// after it is taken back, and where an index's report follows the
/// `result.required_variant` an assignment through `.value` takes back
/// (Astra r18).
#[test]
fn a_restored_or_shifted_part_report_is_not_repeated() {
    let root = scratch("part-equality-field-loop-restored");
    let head = "module review\n\
                struct Grade { rank: i64 }\n\
                impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n\
                impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n\
                const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n\
                const fn twice<V>(f: const fn(V, V) -> bool, a: V) -> bool => f(a, a)\n\
                operator choose<X, Y>(f: const fn(X) -> bool, x: Y) -> i64\n\
                impl const fn choose<V>(f: const fn(V) -> bool, x: V) -> i64 => 2\n\
                struct Mixed {\n    a: tuple<Grade, i64>\n    c: tuple<Grade, i64>\n}\n\
                const fn fixed(f: const fn(Mixed) -> bool, x: Mixed) -> bool => f(x)\n";
    for (name, local, step) in [
        (
            "trial",
            "",
            "let n = choose(fn(a) => a == a, item)\n        hit = n == 2 || hit",
        ),
        (
            "retracted",
            "var held: result<dict<bool, i64>, error> = ok({true: 1})\n    ",
            "held.value[twice(same, item)] = 1",
        ),
    ] {
        let module = format!(
            "{head}export const fn probe(x: Mixed) -> bool => fixed(fn(p: Mixed) -> bool {{\n    \
             var hit = false\n    \
             {local}for k, item in p {{\n        \
             {step}\n    \
             }}\n    \
             return hit\n\
             }}, x)\n"
        );
        for run in reported_parts(&root, name, &[("review.hgl", &module)]) {
            let (command, stderr) = (run.command, &run.stderr);
            assert_eq!(run.code, Some(1), "{name} {command}: {stderr}");
            assert_eq!(run.parts, ["Grade"], "{name} {command}: {stderr}");
        }
    }
}

/// OPS-2, CTRL-12, FN-17, GEN-17: a field loop in a lambda gives
/// `sample((item, item), same<tuple<Grade, i64>>)` for an `i64` field,
/// whose pack rejects `same`, and a `tuple<Grade, i64>` field, which
/// fits. Each reading keeps its own verdict: the pack's mismatch and the
/// crossed `Grade` are each reported once, whichever field is declared
/// first, for a reflected and a fixed receiver (#1786, Astra r18).
#[test]
fn a_field_loop_reading_rejected_by_its_pack_leaves_another_checked() {
    let root = scratch("part-equality-field-loop-pack");
    let head = "module review\n\
                struct Grade { rank: i64 }\n\
                impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n\
                impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n\
                const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n\
                const fn sample<...Ps>(given: tuple<...Ps>, f: const fn(...{Ps}) -> bool) -> bool => true\n";
    let step = "hit = sample((item, item), same<tuple<Grade, i64>>) && hit";
    for (order, fields) in [
        ("ab", "    a: i64\n    b: tuple<Grade, i64>\n"),
        ("ba", "    b: tuple<Grade, i64>\n    a: i64\n"),
    ] {
        for receiver in ["reflected", "fixed"] {
            let name = format!("{order}-{receiver}");
            let module = format!("{head}{}", field_loop_probe(fields, receiver, step));
            for run in reported_parts(&root, &name, &[("review.hgl", &module)]) {
                let (command, stderr) = (run.command, &run.stderr);
                assert_eq!(run.code, Some(1), "{name} {command}: {stderr}");
                assert_eq!(run.parts, ["Grade"], "{name} {command}: {stderr}");
                assert_eq!(errors(stderr), 2, "{name} {command}: {stderr}");
                assert_eq!(
                    stderr.matches("error[type/type.mismatch]").count(),
                    1,
                    "{name} {command}: {stderr}"
                );
            }
        }
    }
}

/// OPS-2, UNIT-4: parts shown alike, `tuple<Grade, Grade, Grade>` of
/// `Grade`s from two modules in the orders (f, s, f), (f, s, s) and
/// (s, f, s), each with its `==` crossed, are each reported, in one
/// comparison and in a field loop's readings at one site; a part
/// repeated is reported once. Each report notes the part's type with
/// its modules (Astra r18).
#[test]
fn a_part_shown_alike_is_reported_by_its_type() {
    let root = scratch("part-equality-shown-alike");
    let module = |name: &str| {
        format!(
            "module {name}\n\
             export struct Grade {{ rank: i64 }}\n\
             impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n\
             impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n"
        )
    };
    let (first, second) = (module("first"), module("second"));
    let [fsf, fss, sfs] = [
        "tuple<f::Grade, s::Grade, f::Grade>",
        "tuple<f::Grade, s::Grade, s::Grade>",
        "tuple<s::Grade, f::Grade, s::Grade>",
    ];
    let mut head = "module review\nuse first as f\nuse second as s\n".to_string();
    for triple in [fsf, fss, sfs] {
        head.push_str(&format!(
            "impl const fn eq_<T>(lhs: T, rhs: {triple}) -> bool => true\n\
             impl const fn eq_<T>(lhs: {triple}, rhs: T) -> bool => false\n"
        ));
    }
    head.push_str(
        "const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n\
         const fn twice<V>(f: const fn(V, V) -> bool, a: V) -> bool => f(a, a)\n",
    );
    let noted = |triple: &str| {
        format!(
            "the part's type is `{}`",
            triple.replace("f::", "first::").replace("s::", "second::")
        )
    };
    let compared = |types: &[&str]| {
        format!(
            "{head}export const fn probe(x: tuple<{}>) -> bool => x == x\n",
            types.join(", ")
        )
    };
    let mut cases = vec![
        (
            "three".to_string(),
            compared(&[fsf, fss, sfs]),
            vec![fsf, fss, sfs],
        ),
        ("repeated".to_string(), compared(&[fsf, fsf]), vec![fsf]),
    ];
    for receiver in ["reflected", "fixed"] {
        for (form, triples) in [("two", [fsf, fss]), ("one", [fsf, fsf])] {
            let fields = format!(
                "    a: tuple<{}, i64>\n    b: tuple<{}, i64>\n",
                triples[0], triples[1]
            );
            let step = "hit = twice(same, item) && hit";
            let mut expected = vec![triples[0]];
            if triples[1] != triples[0] {
                expected.push(triples[1]);
            }
            cases.push((
                format!("loop-{receiver}-{form}"),
                format!("{head}{}", field_loop_probe(&fields, receiver, step)),
                expected,
            ));
        }
    }
    for (name, review, triples) in cases {
        let files = [
            ("first.hgl", first.as_str()),
            ("second.hgl", second.as_str()),
            ("review.hgl", review.as_str()),
        ];
        for run in reported_parts(&root, &name, &files) {
            let (command, stderr) = (run.command, &run.stderr);
            assert_eq!(run.code, Some(1), "{name} {command}: {stderr}");
            assert_eq!(
                run.parts,
                vec!["tuple<Grade, Grade, Grade>"; triples.len()],
                "{name} {command}: {stderr}"
            );
            assert_eq!(errors(stderr), triples.len(), "{name} {command}: {stderr}");
            for triple in triples.iter().copied() {
                assert_eq!(
                    stderr.matches(&noted(triple)).count(),
                    1,
                    "{name} {command}: {stderr}"
                );
            }
        }
    }
}

/// OPS-2, TYPE-18, CTRL-16, GEN-10, GEN-16: the crossed `Grade` is
/// reported by `hgl check` and `hgl emit` where a kept lambda's
/// Type-valued generic argument queries `twice(same, p)` (#1787), where a
/// field loop's folded guard queries a bare `eq_` or `ne_` callback
/// (#1788), and at a direct call and a callback of a function with a type
/// pack, through its scalar requirement and one over its members (#1779).
#[test]
fn a_query_argument_a_folded_guard_and_a_type_pack_report_their_parts() {
    let root = scratch("part-equality-1787-1788-1779");
    let head = "module review\n\
                struct Grade { rank: i64 }\n\
                impl const fn eq_<T>(lhs: T, rhs: Grade) -> bool => true\n\
                impl const fn eq_<T>(lhs: Grade, rhs: T) -> bool => false\n\
                const fn same<U>(a: U, b: U) -> bool requires eq_(U, U) -> bool => a == b\n\
                const fn twice<V>(f: const fn(V, V) -> bool, a: V) -> bool => f(a, a)\n";
    let guard = |callback: &str| {
        format!(
            "{head}struct Mixed {{\n    a: tuple<Grade, i64>\n    b: i64\n}}\n\
             export const fn probe(p: Mixed) -> bool {{\n    \
             var hit = false\n    \
             for k, item in p {{\n        \
             if type(twice({callback}, item)) == type(true) {{ hit = true }}\n    \
             }}\n    \
             return hit\n\
             }}\n"
        )
    };
    let cases = [
        (
            "query-argument",
            format!(
                "{head}const key: str = \"p\"\n\
                 const fn tag<const K: Type>() -> Type => K\n\
                 const fn keep<...Ps>(f: const fn(...{{Ps}}) -> bool, x: Ps[key]) -> bool => true\n\
                 export const fn probe(x: tuple<Grade, i64>) -> bool =>\n    \
                 keep(fn(p: tuple<Grade, i64>) => tag<type(twice(same, p))>() == type(true), x)\n"
            ),
            vec!["Grade"],
        ),
        ("guard-eq", guard("eq_"), vec!["Grade"]),
        ("guard-ne", guard("ne_"), vec!["Grade"]),
        (
            "type-pack",
            format!(
                "{head}const fn splat<U, ...Ps>(a: U, b: U, tag: tuple<...Ps>) -> bool requires eq_(U, U) -> bool && each T in types(Ps) {{ eq_(T, T) -> bool }} => a == b\n\
                 const fn apply2(f: const fn(i64, i64, tuple<tuple<Grade, i64>, i64>) -> bool, a: tuple<tuple<Grade, i64>, i64>) -> bool => f(1, 1, a)\n\
                 export const fn direct(x: tuple<Grade, Grade>) -> bool => splat(x, x, (1, 2))\n\
                 export const fn member(x: tuple<tuple<Grade, i64>, i64>) -> bool => apply2(splat, x)\n"
            ),
            vec!["Grade", "Grade"],
        ),
    ];
    for (name, review, parts) in cases {
        for run in reported_parts(&root, name, &[("review.hgl", review.as_str())]) {
            let (command, stderr) = (run.command, &run.stderr);
            assert_eq!(run.code, Some(1), "{name} {command}: {stderr}");
            assert_eq!(run.parts, parts, "{name} {command}: {stderr}");
            assert_eq!(errors(stderr), parts.len(), "{name} {command}: {stderr}");
        }
    }
}
