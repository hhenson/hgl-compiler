//! Ordinary values that hold others, as text (`nodes::repr`, `nodes::ordinary`), and
//! computed constants. The driver's `generated::ordinary` compiles and runs a program
//! of them.

use crate::tests::{crate_text, holds, module, uses, written, written_with_source_core};

/// FN-1, EXPR-7, EXPR-8, OPS-2, OPS-14, TYPE-14: a value function takes and gives a struct, a set
/// and a nullable, and two are compared as their type is.
#[test]
fn a_value_function_holds_and_compares_values_of_parts() {
    let (text, said) = module(
        "module m
struct Quote {
    bid: f64
    ask: f64
}
const fn quote(p: f64) -> Quote => Quote(ask: p + 1.0, bid: p)
const fn best(q: Quote) -> f64 => q.ask
const fn same(a: Quote, b: Quote) -> bool => a == b
const fn alike(a: set<i64>, b: set<i64>) -> bool => a == b
const fn either(b: i64, a: i64?) -> bool => a == b
const fn listed(x: i64) -> list<i64?> => [x, null]
const fn found(book: dict<str, Quote>, id: str) -> f64 => book[id].bid
",
    );
    assert_eq!(said, [""; 0]);
    let quote = "::hgl_engine::composite::Both<f64, ::hgl_engine::composite::Both<f64, ()>>";
    holds(
        &text,
        &[
            &format!(
                "pub fn quote(mut p: f64) -> ::std::result::Result<{quote}, ::hgl_engine::Fault> {{"
            ),
            &format!("pub fn best(mut q: {quote}) -> "),
            "q.rest.first.clone()",
            &format!(
                "let temp3: {quote} = a.clone(); let temp4: {quote} = b.clone(); (temp3 == temp4)"
            ),
            "::hgl_engine::collections::same_members(&temp3, &temp4)",
            "let temp4: ::std::option::Option<i64> = Some(b);",
            "::std::vec::Vec::<::std::option::Option<i64>>::from([",
            "\"value.missing_key\"",
        ],
    );
}

/// OPS-2, OPS-12: a part whose type has an `==` of the program's is given to it.
#[test]
fn a_part_is_compared_by_its_own_equality() {
    let (text, said) = module(
        "module m
struct Grade {
    label: str
    rank: i64
}
impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank
const fn same(a: tuple<Grade, i64>, b: tuple<Grade, i64>) -> bool => a == b
",
    );
    assert_eq!(said, [""; 0]);
    let parts = "(crate::eq_(temp3.first.clone(), temp4.first.clone())? && \
                 (temp3.rest.first == temp4.rest.first))";
    holds(&text, &[parts]);
}

/// OPS-12, OPS-14, COLL-11: two dictionaries and two tuples that have a `<=>` of core's are
/// compared part by part, and the body of that `<=>` is not needed. The values of a key
/// are compared before the next key is looked up.
#[test]
fn collections_that_core_orders_are_compared_by_their_parts() {
    let (text, said) = module(
        "module m
const fn book(a: dict<str, i64>, b: dict<str, i64>) -> bool => a == b
const fn groups(a: dict<str, set<str>>, b: dict<str, set<str>>) -> bool => a == b
const fn pair(a: tuple<i64, str>, b: tuple<i64, str>) -> bool => a == b
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "::hgl_engine::collections::same_entries(&temp3, &temp4)",
            "if temp3.len() != temp4.len() { return Ok(false); } \
             for pair in ::hgl_engine::collections::by_key(&temp3, &temp4) { \
             let Some((temp5, temp6)) = pair else { return Ok(false); };",
            "::hgl_engine::collections::same_members(&(*temp5), &(*temp6))",
            "(temp3 == temp4)",
        ],
    );
}

/// UNIT-13: a constant that is computed is a function that keeps its value.
#[test]
fn a_computed_constant_is_kept() {
    let (text, said) = module(
        "module m
const STEP: i64 = 2
const TOTAL: i64 = STEP + 3
const fn total() -> i64 => TOTAL + STEP
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "pub fn TOTAL() -> ::std::result::Result<i64, ::hgl_engine::Fault> {",
            "static HELD: ::std::sync::OnceLock<",
            "crate::TOTAL()?",
            "2_i64",
        ],
    );
    assert!(!text.contains("fn STEP("), "{text}");
}

/// What is left is named where it stands: a property of a value with a zone.
#[test]
fn every_other_form_of_an_ordinary_value_is_named() {
    let (_, said) = module(
        "module m
const fn year() -> i64 => (@2026-09-03T00:30+01:00[Europe/London]).year
",
    );
    assert_eq!(said, ["2: a part of a value of the type `zoned_datetime`"]);
}

/// TYPE-5, EXPR-2, UNIT-7: the written fields are evaluated first, in the order written, and
/// then the default or the null of each other field, in the order of the fields.
#[test]
fn a_construction_takes_its_defaults() {
    let (text, said) = module(
        "module m
const fn note() -> i64 => 7
struct Quote {
    a: i64 = note()
    b: str?
    c: f64
    d: f64 = 2
}
struct Box<T> {
    value: T
    more: list<T> = []
}
const fn quote(x: f64) -> Quote => Quote(d: x, c: x + 1.0)
const fn short(x: f64) -> Quote => Quote(c: x)
const fn boxed(x: i64) -> Box<i64> => Box<i64>(value: x)
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "let temp6: f64 = x; let temp5: f64 = ",
            "let temp3: i64 = { crate::note()? }; \
             let temp4: ::std::option::Option<::hgl_engine::types::Str> = None::<",
            "let temp6: f64 = (2_i64 as f64); ",
            "let temp4: ::std::vec::Vec<i64> = ::std::vec::Vec::<i64>::new(); ",
        ],
    );
}

/// TYPE-5, TYPE-10: a call in a field default gives an ordinary fixed list, which the
/// construction converts to the engine's row.
#[test]
fn a_call_can_supply_a_fixed_list_field_default() {
    let (text, said) = module(
        "module m
const fn pair() -> list<i64, 2> => [1, 2]
struct S {
    xs: list<i64, 2> = pair()
    n: i64
}
fn made(x: i64) -> S { when { return S(n: x) } }
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &["::hgl_engine::composite::row::<i64, 2>(&{ crate::pair()? })"],
    );
}

/// TYPE-5, TYPE-10: a default whose lists lie in lists or tuples is converted whole, also
/// where it is written out.
#[test]
fn a_nested_fixed_list_field_default_is_converted() {
    let (text, said) = module(
        "module m
const fn grid() -> list<list<i64, 2>, 2> => [[1, 2], [3, 4]]
struct S {
    called: list<list<i64, 2>, 2> = grid()
    written: list<tuple<i64, i64>, 2> = [(1, 2), (3, 4)]
    mixed: tuple<list<i64, 2>, i64> = ([5, 6], 7)
    plain: tuple<i64, i64> = (8, 9)
    n: i64
}
fn made(x: i64) -> S { when { return S(n: x) } }
",
    );
    assert_eq!(said, [""; 0]);
    let path = "::hgl_engine::composite";
    let pair = format!("{path}::Both<i64, {path}::Both<i64, ()>>");
    let list = "::std::vec::Vec";
    let called = format!(
        "{path}::engine::<{path}::Row<{path}::Row<i64, 2>, 2>, {list}<{list}<i64>>>({{ crate::grid()? }})"
    );
    let written = format!("{path}::engine::<{path}::Row<{pair}, 2>, {list}<{pair}>>(");
    let mixed = format!(
        "{path}::engine::<{path}::Both<{path}::Row<i64, 2>, {path}::Both<i64, ()>>, \
         {path}::Both<{list}<i64>, {path}::Both<i64, ()>>>("
    );
    holds(&text, &[&called, &written, &mixed]);
    assert_eq!(text.matches("composite::engine::<").count(), 3, "{text}");
}

/// TYPE-5, CTRL-10, FN-14: a default can be a block. One that makes other structs is written out
/// with their defaults, up to a count, also where a function written in place makes them. A
/// field that is null because it has no default is none of them.
#[test]
fn a_default_is_written_out_up_to_a_count() {
    for (before, after) in [("", ""), ("(fn(v: i64) => ", ")(1)")] {
        let mut source = String::from(
            "module m
struct A0 {
    x: i64 = {
        let half = 2
        half + 1
    }
    note: str?
}
",
        );
        for step in 1..=14 {
            let of = step - 1;
            source +=
                &format!("struct A{step} {{ x: i64 = {before}A{of}().x + A{of}().x{after} }}\n");
        }
        let (text, said) = module(&format!("{source}const fn short() -> i64 => A2().x\n"));
        assert_eq!(said, [""; 0]);
        assert_eq!(text.matches("let half: i64 = 2_i64;").count(), 4, "{text}");
        // 1023 defaults, and 512 fields that are null.
        let (_, said) = module(&format!("{source}const fn most() -> i64 => A9().x\n"));
        assert_eq!(said, [""; 0]);
        let (_, said) = module(&format!("{source}const fn long() -> i64 => A14().x\n"));
        let reason = crate::reasons::NESTED_DEFAULTS.text;
        assert!(
            matches!(said.as_slice(), [one] if one.ends_with(reason)),
            "{said:?}"
        );
    }
}

/// ERR-5: as for a default of a parameter, it is not settled who gets the failure of a
/// default where the function around it gives a `result`.
#[test]
fn a_field_default_that_raises_is_named_in_a_function_of_a_result() {
    let (_, said) = module(
        "module m
const fn got() -> result<i64, error> => ok(1)
struct Read { value: i64 = got() }
const fn plain() -> i64 => Read().value
const fn checked() -> result<i64, error> => ok(Read().value)
",
    );
    let reason = crate::reasons::RAISING_DEFAULT.text;
    assert_eq!(said, [format!("3: {reason}")]);
}

/// EXPR-17, CTRL-12, CTRL-17, TYPE-10: a list made by a loop walks as a `for` does, and has
/// room for the passes that a type says.
#[test]
fn a_list_is_made_by_a_loop() {
    let (text, said) = module(
        "module m
const fn squares(n: i64) -> list<i64> => [for i in 0..<n: i * i]
const fn three(by: f64) -> list<f64, 3> => [for i in 0..<3: by]
const fn four() -> list<i64> => [for i in 0..<4: i]
const fn held(d: dict<str, i64>) -> list<i64> => [for k, v in d: v]
const fn rows(s: set<i64>) -> list<list<i64>> => [for x in s: [for i in 0..<x: i]]
fn row(x: i64) -> list<i64, 2> { when { return [for i in 0..<2: x + i] } }
fn pairs(x: i64) -> list<tuple<i64, i64>, 2> { when { return [for i in 0..<2: (x, i)] } }
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "let mut temp101: ::std::vec::Vec<i64> = ::std::vec::Vec::new();\n",
            "for i in (0_i64)..(n) {\n",
            "::std::vec::Vec<f64> = ::std::vec::Vec::with_capacity(3);\n",
            "let temp3: f64 = by;\n",
            "::std::vec::Vec<i64> = ::std::vec::Vec::with_capacity(4);\n",
            "for (k, v) in (d.clone()) {\n",
            "let temp3: ::std::vec::Vec<i64> = {\n",
            "temp101.push(temp3);\n",
            "::hgl_engine::composite::row::<i64, 2>(&{\n",
            "::hgl_engine::composite::row::<::hgl_engine::composite::Both<i64, \
             ::hgl_engine::composite::Both<i64, ()>>, 2>(&{\n",
        ],
    );
}

/// TYPE-7, UNIT-11: only core's own `CmpResult` has the comparison's Rust representation.
/// A user's five-member enum of that name is constructed by name without indexing that table.
#[test]
fn an_enum_named_as_cores_comparison_is_an_ordinary_enum() {
    let (output, said) = written_with_source_core(&[
        ("core.hgl", "module core\n"),
        (
            "m.hgl",
            "module m
enum CmpResult { a, b, c, d, e }
const fn pick(s: str) -> CmpResult => CmpResult(s)
",
        ),
    ]);
    assert_eq!(said, [""; 0]);
    let text = crate_text(&output, "m");
    holds(
        text,
        &[
            "match temp3.as_str() {",
            "\"e\" => Some(::hgl_engine::types::Member::new(4, \"CmpResult.e\"))",
            "None::<::hgl_engine::types::Member>",
        ],
    );
    assert!(
        !text.contains("::hgl_value_rules::compare::CmpResult"),
        "{text}"
    );
}

/// IDX-8, TYPE-7, TYPE-24: a property of a scalar, and a member by its number or its name.
#[test]
fn a_property_and_a_member_from_a_value_are_written() {
    let (text, said) = module(
        "module m
enum Side { buy = 4, sell = 7 }
const fn year(d: date) -> i64 => d.year
const fn hour(d: datetime) -> i64 => d.hour
const fn whole(b: bytes) -> bool => b.is_contiguous
const fn numbered(n: i64) -> Side => Side(n)
const fn named(n: str) -> Side => Side(n)
fn day(d: date) -> i64 { when { return d.day } }
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "{ let temp3 = &d; i64::from(temp3.parts().0) }",
            "temp3.time().micros().div_euclid(3_600_000_000).rem_euclid(24)",
            "{ let _ = &b; true }",
            "4_i64 => Some(",
            "match temp3.as_str() { \"buy\" => Some(",
            "no member of the enum is numbered {temp3}",
            "\"enum.no_member\"",
        ],
    );
}

/// UNIT-13, CTRL-10: the statements of a block in an initializer are written.
#[test]
fn a_constant_computed_by_a_block_is_written() {
    let (text, said) = module(
        "module m
const TOTAL: i64 = {
    let step = 1 + 1
    step * 3
}
const fn total() -> i64 => TOTAL
",
    );
    assert_eq!(said, [""; 0]);
    holds(&text, &["let step: i64 = ", "crate::TOTAL()?"]);
}

/// TYPE-5, TYPE-10: a node has a tuple that holds a fixed list in another form than a
/// value function has. What holds such a tuple is named, made here or by a function, and
/// so is a loop over it. A struct that holds a fixed list has one form.
#[test]
fn what_holds_a_tuple_with_a_fixed_list_is_named_in_a_node() {
    let (_, said) = module(
        "module m
const fn made(x: i64) -> list<tuple<i64, list<i64, 2>>> => [(x, [x, x])]
fn kept(x: i64) -> i64 {
    when {
        let r: tuple<i64, list<i64, 2>> = (x, [x, x])
        let xs: list<tuple<i64, list<i64, 2>>> = [r]
        return len(xs)
    }
}
fn walked(x: i64) -> i64 {
    when {
        var sum = 0
        for r in made(x) { sum += r[1][0] }
        return sum
    }
}
fn paired(x: i64) -> i64 {
    when {
        let p: tuple<tuple<i64, list<i64, 2>>, list<i64>> = ((x, [x, x]), [x])
        return p[1][0]
    }
}
",
    );
    let ty = "tuple<i64, list<i64, 2>>";
    assert_eq!(
        said,
        [
            format!("6: the local type `list<{ty}>`"),
            "13: an unsupported collection loop binding".to_owned(),
            format!("19: the local type `tuple<{ty}, list<i64>>`"),
        ]
    );
}

/// What each test of `files` is blocked by, and the crates.
fn crates(files: &[(&str, &str)]) -> (Vec<Option<String>>, Vec<crate::Crate>) {
    let (output, _) = written(files);
    let blocked = output.tests.iter().map(|test| {
        let form = test.blocked.as_ref()?.unsupported_form.as_deref()?;
        Some(form.to_owned())
    });
    (blocked.collect(), output.crates)
}

/// `client` imports `lower` and `grades`, and neither of those the other. The driver's
/// `generated::ordinary` builds and runs the same files.
const LOWER: &str = include_str!("../../../hgl_rust_driver/tests/goldens/callbacks/lower.hgl");
const GRADES: &str = include_str!("../../../hgl_rust_driver/tests/goldens/callbacks/grades.hgl");
const CLIENT: &str = include_str!("../../../hgl_rust_driver/tests/goldens/callbacks/client.hgl");

/// OPS-2, GEN-2, GEN-16: an instance of a generic function stands in its own module's
/// crate. One that calls the `==` of a module whose crate uses that one stands in the crate
/// of the `==`.
#[test]
fn an_instance_calls_no_crate_that_uses_its_own() {
    let upper = "module upper
use lower::{same}
struct Grade {
    label: str
    rank: i64
}
impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank
const fn graded(rank: i64) -> tuple<Grade, i64> => (Grade(label: \"a\", rank: rank), 1)
test through { assert same(graded(1), graded(1)) }
test whole { assert same(Grade(label: \"a\", rank: 1), Grade(label: \"b\", rank: 1)) }
test plain { assert same(1, 1) }
test here { assert graded(1) == graded(1) }
";
    let (blocked, made) = crates(&[("lower.hgl", LOWER), ("upper.hgl", upper)]);
    assert_eq!(blocked, [None, None, None, None]);
    assert!(uses(&made, "upper", "lower") && !uses(&made, "lower", "upper"));
}

/// GEN-2, GEN-16: such an instance is written where the crate that it calls does not use
/// its own, though its module does not import that one.
#[test]
fn an_instance_calls_a_module_that_it_does_not_import() {
    let files = [
        ("lower.hgl", LOWER),
        ("grades.hgl", GRADES),
        ("client.hgl", CLIENT),
    ];
    let (blocked, made) = crates(&files);
    assert_eq!(blocked, [None, None]);
    assert!(uses(&made, "client", "lower") && uses(&made, "lower", "grades"));
    assert!(!uses(&made, "grades", "lower"));
}

/// A function that is left out makes no crate use another: here one of `grades` that calls
/// `lower`, and a third that is not written. Where nothing is left out, the instance that
/// would close the circle stands in `grades`.
#[test]
fn a_function_that_is_left_out_makes_no_circle() {
    let grades = |more: &str| {
        let head = "module grades\nuse lower::{same}\n";
        GRADES.replacen("module grades\n", head, 1) + more
    };
    // A function that takes a value with a zone is not written.
    let unwritten = "const fn year(at: zoned_datetime) -> i64 => at.year
const fn helper(at: zoned_datetime) -> bool => same(1, 1) && year(at) == 2026
";
    let helper = "const fn helper() -> bool => same(1, 1)\n";
    for (more, used) in [(unwritten, true), (helper, false)] {
        let files = [
            ("lower.hgl", LOWER),
            ("grades.hgl", &*grades(more)),
            ("client.hgl", CLIENT),
        ];
        let (blocked, made) = crates(&files);
        assert_eq!(blocked, [None, None]);
        assert_eq!(uses(&made, "lower", "grades"), used);
        assert_eq!(uses(&made, "grades", "lower"), !used);
    }
}

/// Two generic modules, neither of which imports the other, can each call back into the
/// other. One of the two stays in its own crate, and the one that would then close the
/// circle stands in the other's.
#[test]
fn two_modules_that_call_back_into_each_other_are_no_circle() {
    let part = |name: &str, of: &str| {
        format!(
            "module {name}
export struct {of} {{
    rank: i64
    note: str
}}
impl const fn eq_(lhs: {of}, rhs: {of}) -> bool => lhs.rank == rhs.rank
export const fn same_{name}<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool => a == b
"
        )
    };
    let (left, right) = (part("left", "Left"), part("right", "Right"));
    let client = "module client
use left::{Left, same_left}
use right::{Right, same_right}
test one { assert same_left(Right(rank: 1, note: \"a\"), Right(rank: 1, note: \"b\")) }
test other { assert same_right(Left(rank: 1, note: \"a\"), Left(rank: 1, note: \"b\")) }
";
    let files = [
        ("left.hgl", &*left),
        ("right.hgl", &*right),
        ("client.hgl", client),
    ];
    let (blocked, made) = crates(&files);
    assert_eq!(blocked, [None, None]);
    assert!(uses(&made, "left", "right") != uses(&made, "right", "left"));
}

/// EXPR-9, ERR-6. Repeated reads use the index stored with the parameter.
#[test]
fn a_dictionary_loop_reuses_positions() {
    let (text, said) = module(
        "module m
const fn total(d: dict<i64, i64>) -> i64 {
    var sum = 0
    for k, v in d { sum += d[k] }
    return sum
}
",
    );
    assert!(said.is_empty(), "{said:?}");
    holds(
        &text,
        &[
            "::hgl_engine::collections::Entries<i64, i64>",
            "::hgl_engine::collections::entry(temp3, &temp4).cloned()",
            "value.missing_key",
        ],
    );
    assert!(!text.contains(".iter().find("));
}

/// UNIT-13, EXPR-7. Indexing borrows the list, while a whole return owns it.
#[test]
fn a_computed_list_is_borrowed_for_indexing() {
    let (text, said) = module(
        "module m
const LIMITS: list<i64> = [1 + 1, 3]
const fn limit(i: i64) -> i64 => LIMITS[i]
const fn all_limits() -> list<i64> => LIMITS
",
    );
    assert!(said.is_empty(), "{said:?}");
    holds(
        &text,
        &[
            "&'static ::std::vec::Vec<i64>",
            " = crate::LIMITS()?;",
            "crate::LIMITS()?.clone()",
        ],
    );
}

/// OPS-12, GEN-5. An ordinary call reads the selected comparison's outcome
/// even when both operands have a native Boolean representation.
#[test]
fn boolean_equality_reads_the_programs_comparison_outcome() {
    let (text, said) = module(
        "module m
impl const fn compare_(lhs: bool, rhs: bool) -> CmpResult => .equivalent
const fn same(a: bool, b: bool) -> bool => a == b
",
    );
    assert!(said.is_empty(), "{said:?}");
    holds(&text, &["crate::compare_(", "CmpResult::number("]);
}

/// CTRL-5, CTRL-10: a block that stands as a statement is a Rust block. It assigns a
/// variable outside it, keeps its names to itself (UNIT-12), and leaves the function.
#[test]
fn a_block_of_a_value_function_is_written() {
    let (text, said) = module(
        "module m
const fn nested(x: i64) -> i64 {
    var n = x
    {
        n = 7
        {
            let y = 40
            n = y
            if n > 50 { return 9 }
        }
    }
    {
        let y = 2
        n += y
    }
    return n
}
const fn leaves(x: i64) -> i64 {
    { return x }
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "    {\n        n = 7_i64;\n        {\n            let y: i64 = 40_i64;\n            n = y;\n",
            "return Ok(9_i64);",
            "    {\n        let y: i64 = 2_i64;\n",
            "    {\n        return Ok(x);\n    }\n",
        ],
    );
}

/// CTRL-16, CTRL-17, GEN-17b: each pass of an unrolled loop, over the keys of a pack or
/// the fields of a struct, is a block. The struct is evaluated once, and a loop over no
/// key has no pass.
#[test]
fn an_unrolled_loop_of_a_value_function_is_written() {
    let (text, said) = module(
        "module m
struct Point {
    x: i64
    y: i64
}
const fn point() -> Point => Point(x: 1, y: 2)
const fn count<...Ts>(items: ...Ts) -> i64 {
    var n = 0
    for k in arg_keys(Ts) { n += 1 }
    return n
}
const fn fields() -> i64 {
    var n = 0
    for name, v in point() {
        if name == \"y\" { return n + v }
        n += v
    }
    return n
}
test sizes {
    assert count() == 0
    assert count(1, true) == 2
}
",
    );
    assert_eq!(said, [""; 0]);
    assert_eq!(text.matches("crate::point()?").count(), 1, "{text}");
    // One block inside the function and the loop's for each key.
    let mut passes: Vec<_> = text
        .split("pub fn ")
        .filter(|function| function.starts_with("count"))
        .map(|function| function.matches("\n        {\n").count())
        .collect();
    passes.sort_unstable();
    assert_eq!(passes, [0, 2], "{text}");
}
