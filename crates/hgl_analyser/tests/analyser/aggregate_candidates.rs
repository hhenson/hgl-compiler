//! GEN-5h and GEN-5l (R3, R5) in the analyser: rank admitted candidates
//! for tuples, collections (EXPR-8, EXPR-9) and constructors (GEN-2e)
//! written directly in a call.

use crate::common::{module, selected, selected_in_instances};

/// GEN-5l, TYPE-8, TYPE-14, TYPE-16: even a bare parameter wins before
/// R6 can prefer a nullable or atomic delta pattern or `any`.
#[test]
fn written_aggregates_prefer_the_exact_candidate() {
    let checked = module(
        r#"operator ph<T>(value: T) -> str
impl const fn ph(value: tuple<i64>) -> str => "tuple"
impl const fn ph(value: tuple<i64>?) -> str => "nullable tuple"

operator pf<T>(value: T) -> str
impl const fn pf<T>(value: list<T>?) -> str => "nullable list"
impl const fn pf<T>(value: list<T>) -> str => "list"

operator pd<T>(value: T) -> str
impl const fn pd<T>(value: T) -> str => "bare"
impl const fn pd<T>(value: T?) -> str => "nullable"

operator pc<T>(value: T) -> str
impl const fn pc<T>(value: delta<atomic<T?>>) -> str => "delta-atomic"
impl const fn pc<T>(value: T) -> str => "bare"

operator pg<T>(value: T) -> str
impl const fn pg<T>(value: list<T>) -> str => "list"
impl const fn pg<T>(value: delta<atomic<list<T>?>>) -> str => "delta-atomic list"

operator take<T>(value: T) -> str
impl const fn take(value: any) -> str => "any"
impl const fn take<T>(value: T) -> str => "bare"

const fn calls() {
    let a = ph((3,))
    let b = pf([1, 2])
    let c = pd((3,))
    let d = pd([1, 2])
    let e = pc((3,))
    let f = pc([1, 2])
    let g = pg([1, 2])
    let h = pd({1, 2})
    let i = pd({"x": 1})
    let j = take(((3,)))
    let k = take([1, 2])
}
"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        [
            "ph(tuple<i64>)",
            "pf(list<T>)",
            "pd(T)",
            "pd(T)",
            "pc(T)",
            "pc(T)",
            "pg(list<T>)",
            "pd(T)",
            "pd(T)",
            "take(T)",
            "take(T)",
        ]
    );
}

/// GEN-5l, EXPR-5, EXPR-9: the candidate supplies the entry type in
/// both calls. Neither the empty list nor a change of precision widens
/// the list itself.
#[test]
fn a_contextual_entry_type_does_not_widen_the_collection() {
    let checked = module(
        r#"operator pick<T>(value: T) -> i64
impl const fn pick(value: list<f64>?) -> i64 => 1
impl const fn pick(value: list<f64>) -> i64 => 2
const fn calls() {
    let a = pick([])
    let b = pick([1])
}
"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        ["pick(list<f64>)", "pick(list<f64>)"]
    );
}

/// GEN-5l, TYPE-10: both list patterns take the sequence exactly. The
/// other argument decides at R5 in either position, before size at R6.
#[test]
fn a_written_extent_does_not_cancel_an_exact_match_elsewhere() {
    let checked = module(
        r#"operator g<A, B>(a: A, b: B) -> str
impl const fn g(a: list<i64>, b: i64) -> str => "unsized, exact"
impl const fn g<const N: i64>(a: list<i64, N>, b: any) -> str => "sized, any"

operator j<A, B>(a: A, b: B) -> str
impl const fn j<const N: i64>(a: any, b: list<i64, N>) -> str => "any, sized"
impl const fn j(a: i64, b: list<i64>) -> str => "exact, unsized"

const fn calls(n: i64) {
    let two: list<i64, 2> = [1, 2]
    let a = g([1, 2], n)
    let b = g(two, n)
    let c = j(n, [1, 2])
    let d = j(n, two)
    let e = g(b: n, a: [1, 2])
}
"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        [
            "g(list<i64>, i64)",
            "g(list<i64>, i64)",
            "j(i64, list<i64>)",
            "j(i64, list<i64>)",
            "g(list<i64>, i64)",
        ]
    );
}

/// GEN-5e: widening the written tuple and widening the first argument
/// are opposing preferences, so neither candidate can win at R6.
#[test]
fn opposing_widenings_remain_ambiguous() {
    let checked = module(
        r#"operator pick<A, B>(a: A, b: B) -> i64
impl const fn pick(a: any, b: tuple<i64>) -> i64 => 1
impl const fn pick(a: i64, b: tuple<i64>?) -> i64 => 2
const fn call(n: i64) -> i64 => pick(n, (3,))
"#,
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:33 operator/operator.ambiguous GEN-5"],
        "{}",
        checked.report
    );
}

/// GEN-5d, GEN-5h (R3): the ranking looks inside a constructor that
/// writes no generic arguments, and a call that takes its own from its
/// place, as it does inside a tuple, so an integer
/// literal among its fields stays the `i64` it is where a candidate takes
/// it so (#2277).
#[test]
fn a_constructor_ranks_by_its_fields() {
    let declarations = concat!(
        "struct Box<T> { value: T }\n",
        "struct Tag<T> {\n    weight: f64\n    value: T\n}\n",
        "const fn make<T>(a: T) -> Box<T> => Box<T>(value: a)\n",
        "const fn apply<A, B>(f: const fn(A) -> B, a: A) -> B => f(a)\n",
    );
    let cases = [
        ("Box<i64>", "Box<f64>", "Box(value: 1)", true),
        ("Box<i64>", "Box<f64>", "Box(value: 1.5)", false),
        (
            "Box<i64>",
            "Box<f64>",
            "if b { Box(value: 1) } else { Box(value: 2) }",
            true,
        ),
        (
            "Box<Box<i64>>",
            "Box<Box<f64>>",
            "Box(value: Box(value: 1))",
            true,
        ),
        (
            "Box<Box<i64>>",
            "Box<Box<f64>>",
            "Box(value: Box(value: 1.5))",
            false,
        ),
        (
            "Box<tuple<i64, str>>",
            "Box<tuple<f64, str>>",
            "Box(value: (1, \"x\"))",
            true,
        ),
        (
            "tuple<Box<i64>, str>",
            "tuple<Box<f64>, str>",
            "(Box(value: 1), \"x\")",
            true,
        ),
        (
            "tuple<Box<i64>, str>",
            "tuple<Box<f64>, str>",
            "(Box(value: 1.5), \"x\")",
            false,
        ),
        ("list<Box<i64>>", "list<Box<f64>>", "[Box(value: 1)]", true),
        // The `weight` is an `f64` for both, and does not count.
        (
            "tuple<Tag<i64>, str>",
            "tuple<Tag<f64>, str>",
            "(Tag(weight: 1, value: 2), \"x\")",
            true,
        ),
        ("Tag<i64>", "Tag<f64>", "Tag(weight: 1, value: 2)", true),
        // GEN-2b: a call that takes its type from its place is as one.
        ("Box<i64>", "Box<f64>", "make(1)", true),
        ("Box<i64>", "Box<f64>", "make(1.5)", false),
        ("str", "Box<f64>", "make(1)", false),
        (
            "Box<Box<i64>>",
            "Box<Box<f64>>",
            "Box(value: make(1))",
            true,
        ),
        (
            "tuple<Box<i64>, str>",
            "tuple<Box<f64>, str>",
            "(make(1), \"x\")",
            true,
        ),
        // One that a callback leads from the place to counts as well.
        ("i64", "f64", "apply(fn(x) => x, 3)", true),
        ("i64", "f64", "apply(fn(x) => x, 3.5)", false),
        ("i64", "f64", "apply(fn(x) => x * 10, 3)", true),
        // Nor does the literal of a constructor that writes its arguments.
        (
            "tuple<Box<f64>, i64>",
            "tuple<Box<f64>, f64>",
            "(Box<f64>(value: 1), 2)",
            true,
        ),
        // GEN-5l (R5): as the type it has alone, before a widened one, or no
        // other candidate at all.
        ("Box<i64>", "Box<any>", "Box(value: 1)", true),
        ("Box<i64>", "Box<i64?>", "Box(value: 1)", true),
        ("Box<i64>", "Box<i64?>", "Box(value: v)", true),
        ("Box<any>", "Box<f64>", "Box(value: 1)", true),
        ("str", "Box<f64>", "Box(value: 1)", false),
        ("str", "Box<f64>", "(Box(value: 1))", false),
    ];
    // Neither is preferred for being declared first.
    let mut source = declarations.to_string();
    let mut calls = String::new();
    let mut expected = Vec::new();
    for (index, (whole, real, given, takes_whole)) in cases.into_iter().enumerate() {
        for (order, [first, second]) in [[whole, real], [real, whole]].into_iter().enumerate() {
            let name = format!("label{index}_{order}");
            source += &format!(
                "operator {name}<T>(value: T) -> i64\n\
                 impl const fn {name}(value: {first}) -> i64 => 1\n\
                 impl const fn {name}(value: {second}) -> i64 => 2\n"
            );
            calls += &format!("    let kept{index}_{order} = {name}({given})\n");
            expected.push(format!(
                "{name}({})",
                if takes_whole { whole } else { real }
            ));
        }
    }
    let checked = module(&format!(
        "{source}const fn calls(b: bool, v: i64) {{\n{calls}}}\n"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(selected(&checked, "calls"), expected);
}

/// GEN-5l.2, GEN-5e.3: a constructor's fields, and the entries in them, are
/// compared one by one, as a tuple's entries are. Candidates that each widen
/// another one are ambiguous, whatever another argument prefers, and in each
/// instance of a generic body too (GEN-7).
#[test]
fn candidates_that_widen_different_fields_are_ambiguous() {
    let first = "tuple<i64?, i64>";
    let second = "tuple<i64, i64?>";
    for (left, right, given) in [
        (first.to_string(), second.to_string(), "(1, 2)"),
        (
            format!("Box<{first}>"),
            format!("Box<{second}>"),
            "Box(value: (1, 2))",
        ),
        (
            format!("Box<Box<{first}>>"),
            format!("Box<Box<{second}>>"),
            "Box(value: Box(value: (1, 2)))",
        ),
        (
            format!("tuple<Box<{first}>, str>"),
            format!("tuple<Box<{second}>, str>"),
            "(Box(value: (1, 2)), \"x\")",
        ),
        (
            "Duo<i64?, i64>".to_string(),
            "Duo<i64, i64?>".to_string(),
            "Duo(b: 2, a: 1)",
        ),
    ] {
        let checked = module(&format!(
            "struct Box<T> {{ value: T }}\n\
             struct Duo<A, B> {{\n    a: A\n    b: B\n}}\n\
             operator alone<T>(a: T) -> i64\n\
             impl const fn alone(a: {left}) -> i64 => 1\n\
             impl const fn alone(a: {right}) -> i64 => 2\n\
             operator beside<T, U>(a: T, b: U) -> i64\n\
             impl const fn beside(a: {left}, b: i64) -> i64 => 1\n\
             impl const fn beside(a: {right}, b: i64?) -> i64 => 2\n\
             impl const fn beside(a: any, b: str) -> i64 => 3\n\
             const fn sole() -> i64 => alone({given})\n\
             const fn both() -> i64 => beside({given}, 3)\n\
             const fn late<T>(t: T) -> i64 requires T in {{i64, str}} => beside({given}, t)\n\
             const fn instance() -> i64 => late(3)\n"
        ));
        let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
        assert_eq!(
            codes, ["operator/operator.ambiguous"; 3],
            "{given}: {}",
            checked.report
        );
    }
}

/// GEN-5l.6, GEN-5e.2: a field that has no type alone, a `.member` or a
/// `null`, is compared in its place, and leaves the others to be.
#[test]
fn a_constructor_ranks_a_field_that_takes_its_type_from_its_place() {
    let checked = module(
        "enum Side { buy, sell }\n\
         struct Box<T> { value: T }\n\
         operator side<T>(a: T) -> i64\n\
         impl const fn side(a: Box<Side?>) -> i64 => 1\n\
         impl const fn side(a: Box<Side>) -> i64 => 2\n\
         operator pair<T>(a: T) -> i64\n\
         impl const fn pair(a: Box<tuple<i64?, any>>) -> i64 => 1\n\
         impl const fn pair(a: Box<tuple<i64?, i64>>) -> i64 => 2\n\
         const fn calls() {\n    let a = side(Box(value: .buy))\n    \
         let b = pair(Box(value: (null, 1)))\n}\n",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        ["side(Box<Side>)", "pair(Box<tuple<i64?, i64>>)"]
    );
}

/// GEN-5h.2 (R3): a literal counts among an entry's only where the place of
/// the entry reaches it: through the result of a call, or through a callback
/// from there. One that the call itself widens does not.
#[test]
fn a_literal_a_call_widens_by_itself_is_no_entrys() {
    let checked = module(
        "const fn fixed<T>(x: T, y: T) -> bool => true\n\
         const fn keep<T>(x: T) -> T => x\n\
         const fn apply<A, B>(f: const fn(A) -> B, a: A) -> B => f(a)\n\
         const fn seen<A, B>(f: const fn(A) -> bool, a: A, b: B) -> B => b\n\
         operator flagged<T>(a: T) -> i64\n\
         impl const fn flagged(a: tuple<bool, f64>) -> i64 => 1\n\
         impl const fn flagged(a: tuple<bool, i64>) -> i64 => 2\n\
         operator named<T>(a: T) -> i64\n\
         impl const fn named(a: tuple<f64, str>) -> i64 => 1\n\
         impl const fn named(a: tuple<i64, str>) -> i64 => 2\n\
         const fn calls() {\n    let a = flagged((fixed(1.5, 1), 2))\n    \
         let b = named((seen(fn(x: f64) => true, 1, 3), \"x\"))\n    \
         let c = named((keep(3), \"x\"))\n    \
         let d = named((apply(fn(x) => x, 3), \"x\"))\n}\n",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        [
            "flagged(tuple<bool, i64>)",
            "named(tuple<i64, str>)",
            "named(tuple<i64, str>)",
            "named(tuple<i64, str>)"
        ]
    );
}

/// GEN-2b, GEN-2e, OPS-2: a constructor operand takes the struct the
/// operand before it decided, for `==`, `!=` and a declared operator; one
/// written first decides the type itself, as a tuple does (#2277).
#[test]
fn a_constructor_operand_takes_the_struct_the_first_decided() {
    let declarations = concat!(
        "struct Box<T> { value: T }\n",
        "abstract struct Shape { id: i64 }\n",
        "struct Round : Shape { radius: f64 }\n",
        "operator both<A, B>(a: A, b: B) -> bool\n",
        "impl const fn both<T>(a: T, b: T) -> bool => true\n",
        "const fn make<T>(a: T) -> Box<T> => Box<T>(value: a)\n",
    );
    let read = |calls: &[(&str, String)]| {
        let calls: String = calls
            .iter()
            .enumerate()
            .map(|(index, (held, call))| {
                format!(
                    "const fn uses{index}(p: {held}, round: Round, count: i64, other: Box<i64>, \
                     held: i64?) -> bool => {call}\n"
                )
            })
            .collect();
        module(&format!("{declarations}{calls}"))
    };
    let accepted: Vec<_> = [
        ("Box<f64>", "Box(value: 1)"),
        ("Box<f64>", "(Box(value: 1))"),
        ("Box<f64>", "make(1)"),
        ("Box<i64?>", "Box(value: 1)"),
        ("Box<set<i64>>", "Box(value: {1, 2})"),
        ("Box<Shape>", "Box(value: round)"),
        ("Box<i64>", "Box(value: held)"),
        ("Box<Box<f64>>", "Box(value: Box(value: 1))"),
        ("tuple<Box<f64>, str>", "(Box(value: 1), \"x\")"),
    ]
    .into_iter()
    .flat_map(|(held, given)| {
        [
            (held, format!("p == {given}")),
            (held, format!("p != {given}")),
            (held, format!("both(p, {given})")),
        ]
    })
    .collect();
    let checked = read(&accepted);
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let refused = [
        ("Box<f64>", "p == Box(value: \"a\")"),
        ("Box<f64>", "p == Box(value: count)"),
        ("Box<f64>", "p == other"),
        ("Box<f64>", "p == make(count)"),
        ("Box<f64>", "p == make<i64>(1)"),
        ("Box<f64>", "Box(value: 1) == p"),
        ("Box<f64>", "make(1) == p"),
        ("tuple<f64, str>", "(1, \"x\") == p"),
    ]
    .map(|(held, call)| (held, call.to_string()));
    let checked = read(&refused);
    let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
    assert_eq!(
        codes, ["operator/operator.no_candidate"; 8],
        "{}",
        checked.report
    );
}

/// A constructor that a candidate takes as the type it has alone is read
/// once, however deep the calls nest (`reading.limit`, #2277).
#[test]
fn nested_constructor_arguments_are_read_once() {
    // Match the analyser stack used by `hgl`: 24 nested generic calls
    // are beyond the default Rust test thread's stack.
    std::thread::Builder::new()
        .stack_size(hgl_analyser::stack_size(hgl_parser::Limits::default()))
        .spawn(|| {
            let nested = (0..24).fold("1".to_string(), |held, _| {
                format!("keep(Box(value: {held}))")
            });
            let checked = module(&format!(
                "struct Box<T> {{ value: T }}\n\
                 operator keep<T>(value: T) -> T\n\
                 impl const fn keep<T>(value: T) -> T => value\n\
                 const fn calls() {{\n    let kept = {nested}\n}}\n"
            ));
            assert!(checked.findings.is_empty(), "{}", checked.report);
        })
        .expect("the thread starts")
        .join()
        .expect("the nested calls are read");
}

/// EXPR-9, GEN-5g: brackets in a field are a list, as they are given alone, so
/// the candidate that takes a `list` is selected whatever another argument
/// prefers, in each instance too (GEN-7). Until #4064 a `set` alone is taken.
#[test]
fn brackets_in_a_constructor_are_a_list_before_other_arguments_rank() {
    for (list, set, given) in [
        ("list<i64>", "set<i64>", "[1, 2]"),
        ("Box<list<i64>>", "Box<set<i64>>", "Box(value: [1, 2])"),
        ("Box<list<f64>>", "Box<set<i64>>", "Box(value: [1, 2])"),
        (
            "Box<list<tuple<str, i64>>>",
            "Box<dict<str, i64>>",
            "Box(value: [\"a\": 1])",
        ),
        (
            "Box<Box<list<i64>>>",
            "Box<Box<set<i64>>>",
            "Box(value: Box(value: [1, 2]))",
        ),
        (
            "tuple<Box<list<i64>>, str>",
            "tuple<Box<set<i64>>, str>",
            "(Box(value: [1, 2]), \"x\")",
        ),
        ("Box<any>", "Box<set<i64>>", "Box(value: [1, 2])"),
        ("any", "Box<set<i64>>", "Box(value: [1, 2])"),
        ("list<i64>", "set<i64>", "keep([1, 2])"),
        (
            "Box<list<i64>>",
            "Box<set<i64>>",
            "keep(Box(value: [1, 2]))",
        ),
        // Each bracket is read on its own: the second is a set for both.
        (
            "tuple<list<i64>, set<i64>>",
            "tuple<set<i64>, set<i64>>",
            "pair([1], [2])",
        ),
        (
            "Box<tuple<list<i64>, set<i64>>?>",
            "Box<tuple<set<i64>, set<i64>>?>",
            "all([1], [2])",
        ),
        (
            "Box<tuple<list<i64>, set<i64>>>",
            "Box<tuple<set<i64>, set<i64>>>",
            "Box(value: pair([1], [2]))",
        ),
        // EXPR-9: brackets below an `any` are the list they are alone.
        ("tuple<any>", "tuple<set<i64>>", "keep(([1],))"),
        (
            "Box<tuple<any>>",
            "Box<tuple<set<i64>>>",
            "Box(value: ([1],))",
        ),
        (
            "tuple<any, set<i64>>",
            "tuple<set<i64>, set<i64>>",
            "pair([1], [2])",
        ),
        ("list<any>", "list<set<i64>>", "keep([[1], [2]])"),
        (
            "tuple<any>",
            "tuple<Box<set<i64>>>",
            "keep((Box(value: [1]),))",
        ),
        (
            "tuple<any>",
            "tuple<list<Box<set<i64>>>>",
            "keep(([Box(value: [1])],))",
        ),
        ("any", "tuple<Box<set<i64>>>", "(Box(value: [1]),)"),
        ("any", "list<Box<set<i64>>>", "[Box(value: [1])]"),
        ("any", "set<Box<set<i64>>>", "{Box(value: [1]),}"),
        (
            "tuple<any>",
            "tuple<dict<str, Box<set<i64>>>>",
            "keep(({\"a\": Box(value: [1])},))",
        ),
        ("tuple<any>", "tuple<dict<str, i64>>", "keep(([\"a\": 1],))"),
    ] {
        let checked = module(&format!(
            "struct Box<T> {{ value: T }}\n\
             const fn keep<T>(x: T) -> T => x\n\
             const fn pair<A, B>(a: A, b: B) -> tuple<A, B> => (a, b)\n\
             const fn all<...Ts>(items: ...Ts) -> Box<tuple<...Ts>?> => Box(value: null)\n\
             operator pick<T, U>(a: T, b: U) -> i64\n\
             impl const fn pick(a: {set}, b: i64) -> i64 => 1\n\
             impl const fn pick(a: {list}, b: i64?) -> i64 => 2\n\
             impl const fn pick(a: any, b: str) -> i64 => 3\n\
             operator only<T>(a: T) -> i64\n\
             impl const fn only(a: {set}) -> i64 => 1\n\
             const fn direct() -> i64 => pick({given}, 3)\n\
             const fn alone() -> i64 => only({given})\n\
             const fn late<T>(t: T) -> i64 requires T in {{i64, str}} => pick({given}, t)\n\
             const fn instance() -> i64 => late(3)\n"
        ));
        assert!(!checked.rejected, "{list}: {given}: {}", checked.report);
        assert_eq!(
            selected(&checked, "direct"),
            [format!("pick({list}, i64?)")],
            "{given}"
        );
        assert_eq!(
            selected_in_instances(&checked, "late"),
            [format!("value pick<>({list}, i64?)")],
            "{given}"
        );
    }
}

/// GEN-5g, GEN-5l: candidates that each take another field's brackets as a
/// list are ambiguous. Braces are a set, and leave the other argument to rank.
#[test]
fn fields_read_otherwise_by_each_candidate_are_ambiguous() {
    for (given, codes) in [
        ("Duo(a: [1], b: [2])", &["operator/operator.ambiguous"][..]),
        ("two([1], [2])", &["operator/operator.ambiguous"]),
        ("Duo(a: [1], b: {2,})", &[]),
        ("two([1], {2,})", &[]),
        ("two(([1],), ([2],))", &["operator/operator.ambiguous"]),
        // Braces are a set, and the list of the first is preferred.
        (
            "two(([1],), ({2,},))",
            &["local:warning/operator.sequence_reading"],
        ),
    ] {
        let checked = module(&format!(
            "struct Duo<A, B> {{\n    a: A\n    b: B\n}}\n\
             const fn two<A, B>(a: A, b: B) -> Duo<A, B> => Duo(a: a, b: b)\n\
             operator cross<T>(d: T) -> i64\n\
             impl const fn cross(d: Duo<list<i64>, set<i64>>) -> i64 => 1\n\
             impl const fn cross(d: Duo<set<i64>, list<i64>>) -> i64 => 2\n\
             impl const fn cross(d: Duo<tuple<any>, tuple<set<i64>>>) -> i64 => 3\n\
             impl const fn cross(d: Duo<tuple<set<i64>>, tuple<any>>) -> i64 => 4\n\
             const fn call() -> i64 => cross({given})\n"
        ));
        let found: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
        assert_eq!(found, codes, "{given}: {}", checked.report);
    }
}

/// GEN-5l.6, GEN-7: a field that has no type alone is compared in its place in
/// each instance of a generic body, as in a direct call.
#[test]
fn an_instance_ranks_a_field_that_takes_its_type_from_its_place() {
    for (left, right, given) in [
        ("Box<Side>", "Box<Side?>", "Box(value: .buy)"),
        (
            "Box<Box<Side>>",
            "Box<Box<Side?>>",
            "Box(value: Box(value: .buy))",
        ),
        (
            "Box<tuple<Side, i64>>",
            "Box<tuple<Side?, i64>>",
            "Box(value: (.buy, 1))",
        ),
        (
            "Box<tuple<i64?, i64>>",
            "Box<tuple<i64?, any>>",
            "Box(value: (null, 1))",
        ),
        (
            "tuple<Box<Side>, i64>",
            "tuple<Box<Side?>, i64>",
            "(Box(value: .buy), 1)",
        ),
    ] {
        for kind in ["const fn", "fn"] {
            let checked = module(&format!(
                "enum Side {{ buy, sell }}\n\
                 struct Box<T> {{ value: T }}\n\
                 operator pick<T, U>(a: T, b: U) -> i64\n\
                 impl const fn pick(a: {right}, b: i64) -> i64 => 1\n\
                 impl const fn pick(a: {left}, b: i64) -> i64 => 2\n\
                 impl const fn pick(a: {left}, b: str) -> i64 => 3\n\
                 {kind} direct(n: i64) -> i64 => pick({given}, n)\n\
                 {kind} late<T>(t: T) -> i64 requires T in {{i64, str}} => pick({given}, t)\n\
                 {kind} instance(n: i64) -> i64 => late(n)\n"
            ));
            assert!(
                checked.findings.is_empty(),
                "{kind} {given}: {}",
                checked.report
            );
            let direct = selected(&checked, "direct");
            let direct: Vec<_> = (direct.iter())
                .map(|one| one.trim_start_matches("lifted "))
                .collect();
            assert_eq!(direct, [format!("pick({left}, i64)")], "{kind} {given}");
            assert_eq!(
                selected_in_instances(&checked, "late"),
                [format!("value pick<>({left}, i64)")],
                "{kind} {given}"
            );
        }
    }
}

/// GEN-5h.2 (R3): a callback that writes the type of its input fixes it, so no
/// place changes the literal given there. One that does not leaves it open.
#[test]
fn a_literal_a_callbacks_written_input_fixes_is_no_entrys() {
    let checked = module(
        "const fn apply<A, B>(f: const fn(A) -> B, a: A) -> B => f(a)\n\
         const fn half(x: f64) -> f64 => x\n\
         operator named<T>(a: T) -> i64\n\
         impl const fn named(a: tuple<f64, f64>) -> i64 => 1\n\
         impl const fn named(a: tuple<f64, i64>) -> i64 => 2\n\
         const fn also<A, B>(f: const fn(A) -> B, a: A, b: B) -> B => b\n\
         const fn calls() {\n    let a = named((apply(fn(x: f64) => x, 1), 2))\n    \
         let b = named((apply(half, 1), 2))\n    \
         let c = named((also(fn(x: f64) => x, 1, 3), 2))\n    \
         let d = named((also(fn(x: str) -> f64 => 0.5, \"x\", 3), 2))\n    \
         let e = named((also(half, 1, 3), 2))\n}\n",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(selected(&checked, "calls"), ["named(tuple<f64, i64>)"; 5]);
}

/// GEN-5l.2: a constructor whose fields have no type alone is still widened to
/// a `T?` or to `any`, and one is to a parent whatever its fields are.
#[test]
fn a_constructor_is_compared_apart_from_its_fields() {
    let checked = module(
        "enum Side { buy, sell }\n\
         struct Box<T> { value: T }\n\
         abstract struct Base<T> { value: T }\n\
         struct Child<T> : Base<T> { }\n\
         operator outer<T>(a: T) -> i64\n\
         impl const fn outer(a: Box<Side>?) -> i64 => 1\n\
         impl const fn outer(a: Box<Side>) -> i64 => 2\n\
         operator parent<T>(a: T) -> i64\n\
         impl const fn parent(a: Base<i64>) -> i64 => 1\n\
         impl const fn parent(a: Child<i64?>) -> i64 => 2\n\
         const fn calls() {\n    let a = outer(Box(value: .buy))\n    \
         let b = parent(Child(value: 1))\n}\n",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        ["outer(Box<Side>)", "parent(Child<i64?>)"]
    );
}

/// EXPR-9, GEN-5g: brackets in the constructors and calls of a dictionary's
/// entries are a list, below an `any` too.
#[test]
fn brackets_in_a_dictionarys_entries_are_a_list() {
    for (list, set, given) in [
        (
            "any",
            "dict<str, Box<set<i64>>>",
            "{\"a\": Box(value: [1])}",
        ),
        (
            "any",
            "tuple<dict<str, Box<set<i64>>>>",
            "({\"a\": Box(value: [1])},)",
        ),
        ("any", "dict<str, set<i64>>", "{\"a\": keep([1])}"),
        ("any", "dict<str, set<i64>>", "{\"a\": [1]}"),
        (
            "dict<str, any>",
            "dict<str, Box<set<i64>>>",
            "{\"a\": Box(value: [1])}",
        ),
        (
            "dict<str, list<i64>>",
            "dict<str, set<i64>>",
            "{\"a\": keep([1])}",
        ),
    ] {
        let checked = module(&format!(
            "struct Box<T> {{ value: T }}\n\
             const fn keep<T>(x: T) -> T => x\n\
             operator pick<T, U>(a: T, b: U) -> i64\n\
             impl const fn pick(a: {set}, b: i64) -> i64 => 1\n\
             impl const fn pick(a: {list}, b: i64?) -> i64 => 2\n\
             const fn direct() -> i64 => pick({given}, 3)\n"
        ));
        assert!(!checked.rejected, "{given}: {}", checked.report);
        assert_eq!(
            selected(&checked, "direct"),
            [format!("pick({list}, i64?)")],
            "{given}"
        );
    }
}

/// Check calls of an operator with a candidate for each of `types`, in both
/// declaration orders: the type each call selects, or `None` for a call
/// that is ambiguous.
#[track_caller]
fn labels(types: &[&str], calls: &[(&str, Option<&str>)]) {
    let mut candidates: Vec<_> = types
        .iter()
        .map(|ty| {
            let generic = if ty.contains('T') { "<T>" } else { "" };
            format!("impl const fn label{generic}(v: {ty}) -> i64 => 1\n")
        })
        .collect();
    let functions: String = calls
        .iter()
        .enumerate()
        .map(|(index, (call, _))| format!("const fn call_{index}(n: i64) -> i64 => {call}\n"))
        .collect();
    let ties = calls.iter().filter(|(_, ty)| ty.is_none()).count();
    for _ in 0..2 {
        let checked = module(&format!(
            "operator label<T>(v: T) -> i64\n{}{functions}",
            candidates.concat()
        ));
        checked.assert_ambiguous(ties);
        for (index, (call, expected)) in calls.iter().enumerate() {
            if let Some(expected) = expected {
                // The symbols among its entries, `-1` say, come after it.
                let found = selected(&checked, &format!("call_{index}"));
                assert_eq!(found[0], format!("label({expected})"), "{call}");
            }
        }
        candidates.reverse();
    }
}

/// GEN-5l.2, GEN-5e (#2438): the entries of a tuple written out are
/// compared one by one at R5, after R3 has settled its literals.
#[test]
fn a_tuples_entries_are_compared_as_arguments_are() {
    let whole = "tuple<i64, str>";
    let exact = [
        ("label((1, \"x\"))", Some(whole)),
        ("label((n, \"x\"))", Some(whole)),
    ];
    labels(&[whole, "tuple<any, str>"], &exact);
    labels(&[whole, "tuple<i64?, str>"], &exact);
    // GEN-5h.2 (R3): the `any` candidate keeps the literal an `i64`.
    labels(
        &["tuple<f64, str>", "tuple<any, str>"],
        &[("label((1, \"x\"))", Some("tuple<any, str>"))],
    );
    let (first, second) = ("tuple<T, i64, any>", "tuple<any, any, i64>");
    labels(&[first, second], &[("label((1, 2, 3))", None)]);
    // GEN-5e.4: a candidate that outranks both ends it.
    let third = "tuple<i64, i64, i64>";
    labels(
        &[first, second, third],
        &[("label((1, 2, 3))", Some(third))],
    );
}

/// GEN-5h.4 (R7, #2438): of candidates that differ only in which literals
/// of a value written out they take as an `f64`, the one that takes each.
#[test]
fn the_candidate_that_widens_every_differing_literal_entry_wins() {
    let mixed = "tuple<f64, i64>";
    let real = "tuple<f64, f64>";
    labels(
        &[mixed, real],
        &[
            ("label((1, 1))", Some(real)),
            ("label((1.0, 1))", Some(mixed)),
            ("label((1, 1.0))", Some(real)),
        ],
    );
    let crossed = "tuple<i64, f64>";
    labels(&[mixed, crossed, real], &[("label((1, -1))", Some(real))]);
    labels(&[mixed, crossed], &[("label((1, 1))", None)]);
    let nested = "tuple<list<f64>, f64>";
    labels(
        &["tuple<list<i64>, f64>", "tuple<list<f64>, i64>", nested],
        &[
            ("label(([1, 2], 1))", Some(nested)),
            ("label(([1 + 2], if n > 0 { 1 } else { 2 }))", Some(nested)),
        ],
    );
    // An operand that is no literal keeps its type: `add_(i64, f64)`.
    labels(
        &[mixed, real],
        &[
            ("label((1, n + 1))", Some(real)),
            ("label((1, n * n + 1))", Some(real)),
        ],
    );
    let dictionary = "tuple<dict<str, f64>, f64>";
    labels(
        &[
            "tuple<dict<str, i64>, f64>",
            "tuple<dict<str, f64>, i64>",
            dictionary,
        ],
        &[("label(({\"a\": 1}, 1))", Some(dictionary))],
    );
}

/// GEN-5h.2 (#4394): the field already reads its second entry as a
/// float before either candidate settles the empty list's element.
#[test]
fn a_fixed_float_does_not_force_the_widening_pass() {
    let checked = module(
        r#"struct Mixed<A> {
    items: tuple<list<A>, f64>
}
operator pick<T, N>(v: T, n: N) -> str
impl const fn pick(v: Mixed<str>, n: i64) -> str => "exact int"
impl const fn pick(v: Mixed<str>, n: f64) -> str => "widened float"

const fn calls() {
    let a = pick(Mixed(items: ([], 2)), 1)
    let b = pick(Mixed(items: ([], 2.0)), 1)
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(selected(&checked, "calls"), ["pick(Mixed<str>, i64)"; 2]);
}

/// GEN-5h.2, GEN-2b (#4394): the same for an argument of a call whose result
/// takes its type from its place, and for a constructor inside another. A
/// literal that the candidate widens beside the fixed one still counts.
#[test]
fn a_fixed_float_in_a_call_does_not_force_the_widening_pass() {
    let checked = module(
        r#"struct Mixed<A> {
    items: tuple<list<A>, f64>
}
struct Box<T> { value: T }
struct Pair<A> { items: tuple<A, f64> }
const fn mixed<A>(items: tuple<list<A>, f64>) -> Mixed<A> => Mixed<A>(items: items)
operator pick<T, N>(v: T, n: N) -> str
impl const fn pick(v: Mixed<str>, n: i64) -> str => "exact int"
impl const fn pick(v: Mixed<str>, n: f64) -> str => "widened float"
impl const fn pick(v: Box<Mixed<str>>, n: i64) -> str => "exact int in a box"
impl const fn pick(v: Box<Mixed<str>>, n: f64) -> str => "widened float in a box"
operator kind<T>(v: T) -> str
impl const fn kind(v: Pair<f64>) -> str => "real"
impl const fn kind(v: any) -> str => "any"

const fn calls() {
    let a = pick(mixed(([], 2)), 1)
    let b = pick(Box(value: Mixed(items: ([], 2))), 1)
    let c = kind(Pair(items: (1, 2)))
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        [
            "pick(Mixed<str>, i64)",
            "pick(Box<Mixed<str>>, i64)",
            "kind(any)"
        ]
    );
}

/// GEN-5h.2, GEN-2b (#4198): a literal that an earlier argument of its call, or
/// an earlier field of its constructor, already makes an `f64` is no candidate's
/// widening, so the integer beside the call stays the `i64` it is.
#[test]
fn a_literal_beside_a_float_of_its_type_does_not_force_the_widening_pass() {
    let checked = module(
        r#"struct Two<A> {
    a: A
    b: A
}
const fn first<T>(x: T, y: T) -> T => x
operator pick<T, N>(v: T, n: N) -> str
impl const fn pick(v: f64, n: i64) -> str => "exact int"
impl const fn pick(v: f64, n: f64) -> str => "widened float"
impl const fn pick(v: Two<f64>, n: i64) -> str => "exact int in a struct"
impl const fn pick(v: Two<f64>, n: f64) -> str => "widened float in a struct"

const fn calls() {
    let a = pick(first(2.5, 1), 1)
    let b = pick(Two(a: 2.5, b: 1), 1)
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        ["pick(f64, i64)", "pick(Two<f64>, i64)"]
    );
}

/// GEN-5h.2, GEN-8 (#4570): a call that writes the first of its generic
/// arguments leaves the rest to its place, so a literal given to one of
/// those counts at R3, in a nested call too. A literal whose type the call
/// writes is no candidate's widening. Each call stands in a list, whose
/// entries are read as the candidate's.
#[test]
fn r3_counts_the_literals_a_written_prefix_leaves_to_the_place() {
    let checked = module(
        r#"struct Pair<A, B> {
    left: A
    right: B
}
struct Box<T> { value: T }
const fn make_pair<A, B>(left: A, right: B) -> Pair<A, B> =>
    Pair(left: left, right: right)
const fn boxed<T>(value: T) -> Box<T> => Box(value: value)

operator label<A, B>(p: list<Pair<A, B>>, tag: str?) -> str
impl const fn label(p: list<Pair<i64, i64>>, tag: str?) -> str => "ints"
impl const fn label(p: list<Pair<i64, f64>>, tag: str) -> str => "widened_float"

operator nested<T>(p: list<Box<T>>, tag: str?) -> str
impl const fn nested(p: list<Box<Pair<i64, i64>>>, tag: str?) -> str => "ints"
impl const fn nested(p: list<Box<Pair<i64, f64>>>, tag: str) -> str => "widened_float"

operator fixed<A, B>(p: list<Pair<A, B>>, tag: str?) -> str
impl const fn fixed(p: list<Pair<f64, i64>>, tag: str?) -> str => "written"
impl const fn fixed(p: list<Pair<f64, f64>>, tag: str) -> str => "widened_float"

const fn labels() {
    let a = label([make_pair(1, 2)], "ok")
    let b = label([make_pair<i64>(1, 2)], "ok")
    let c = label([make_pair<i64, i64>(1, 2)], "ok")
    let d = label([make_pair<i64>(1, 2.0)], "ok")
}
const fn nests() {
    let a = nested([boxed(make_pair<i64>(1, 2))], "ok")
    let b = nested([Box(value: make_pair<i64>(1, 2))], "ok")
}
const fn fixes() {
    let a = fixed([make_pair<f64>(1, 2)], "ok")
    let b = fixed([make_pair<f64, f64>(1, 2)], "ok")
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    let ints = "label(list<Pair<i64, i64>>, str?)";
    assert_eq!(
        selected(&checked, "labels"),
        [ints, ints, ints, "label(list<Pair<i64, f64>>, str)"]
    );
    assert_eq!(
        selected(&checked, "nests"),
        ["nested(list<Box<Pair<i64, i64>>>, str?)"; 2]
    );
    assert_eq!(
        selected(&checked, "fixes"),
        [
            "fixed(list<Pair<f64, i64>>, str?)",
            "fixed(list<Pair<f64, f64>>, str)"
        ]
    );
}

/// GEN-5h.2, GEN-8b (#4570): the types written from a pack's place on are the
/// positional pack's, so a generic parameter declared after it, and a tuple's
/// pack declared before it, are left to the place and their literals count.
#[test]
fn r3_counts_the_literals_beside_a_written_pack() {
    for (call, whole, widened) in [
        // The prefix ends before the pack.
        (
            "before<f64>(1, 2, 3)",
            "Pair<f64, tuple<i64, i64>?>",
            "Pair<f64, tuple<i64, f64>?>",
        ),
        // Both types are the pack's, and `B` is left.
        (
            "after<i64, i64>(2, 1, 1)",
            "Pair<tuple<i64, i64>?, i64>",
            "Pair<tuple<i64, i64>?, f64>",
        ),
        // The type is that of `Ts`, and `Us` is left.
        (
            "beside<str>((1, 2), \"a\")",
            "Pair<tuple<i64, i64>, tuple<str>?>",
            "Pair<tuple<i64, f64>, tuple<str>?>",
        ),
    ] {
        let checked = module(&format!(
            r#"struct Pair<A, B> {{
    left: A
    right: B
}}
const fn before<A, ...Ts>(left: A, rest: ...Ts) -> Pair<A, tuple<...Ts>?> =>
    Pair(left: left, right: null)
const fn after<...Ts, B>(right: B, rest: ...Ts) -> Pair<tuple<...Ts>?, B> =>
    Pair(left: null, right: right)
const fn beside<...Us, ...Ts>(left: tuple<...Us>, rest: ...Ts) -> Pair<tuple<...Us>, tuple<...Ts>?> =>
    Pair(left: left, right: null)
operator label<T>(p: list<T>, tag: str?) -> str
impl const fn label(p: list<{whole}>, tag: str?) -> str => "whole"
impl const fn label(p: list<{widened}>, tag: str) -> str => "widened"
const fn call() -> str => label([{call}], "ok")
"#
        ));
        assert!(!checked.rejected, "{call}: {}", checked.report);
        assert_eq!(
            selected(&checked, "call"),
            [format!("label(list<{whole}>, str?)")],
            "{call}"
        );
    }
}

/// GEN-8 condition 3, GEN-5h.2 (#4570): a constructor writes all of its
/// generic arguments or none, so a written prefix rejects. Written whole, the
/// literals of its fields are fixed.
#[test]
fn a_constructor_with_a_written_prefix_rejects() {
    let label = |written: &str| {
        module(&format!(
            r#"struct Pair<A, B> {{
    left: A
    right: B
}}
operator label<A, B>(p: list<Pair<A, B>>, tag: str?) -> str
impl const fn label(p: list<Pair<i64, i64>>, tag: str?) -> str => "ints"
impl const fn label(p: list<Pair<i64, f64>>, tag: str) -> str => "widened_float"
const fn call() -> str => label([Pair<{written}>(left: 1, right: 2)], "ok")
"#
        ))
    };
    let checked = label("i64");
    assert!(checked.rejected);
    assert!(
        (checked.findings.iter()).any(|found| found.code == "type/generic.argument_count"),
        "{}",
        checked.report
    );
    let checked = label("i64, i64");
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        selected(&checked, "call"),
        ["label(list<Pair<i64, i64>>, str?)"]
    );
}

/// GEN-5h.2, CTRL-10, ERR-12 (#4394): the float candidate would have
/// to widen the fields of the constructor in each of these positions.
#[test]
fn r3_follows_constructor_fields_through_value_tails() {
    let checked = module(
        r#"struct Bounds<L, H> {
    low: L
    high: H
}
operator classify<T>(items: list<T>) -> str
impl const fn classify(items: list<Bounds<f64, f64>>) -> str => "real"
impl const fn classify(items: list<any>) -> str => "any"

const fn calls(c: bool) {
    let a = classify([Bounds(low: 1, high: 2)])
    let b = classify([{ Bounds(low: 1, high: 2) }])
    let d = classify([if c { Bounds(low: 1, high: 2) } else { Bounds(low: 3, high: 4) }])
    let e = classify([if c { Bounds(low: 1, high: 2) }])
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(selected(&checked, "calls"), ["classify(list<any>)"; 4]);
}

/// GEN-5h.2, ERR-2 (#4443): R3 sees inferred fields beneath a tag, and
/// it also sees a tagged literal in a collection entry.
#[test]
fn r3_follows_tagged_payloads() {
    let checked = module(
        r#"struct Bounds<L, H> {
    low: L
    high: H
}
operator classify<T>(item: T) -> str
impl const fn classify(item: result<Bounds<i64, i64>, error>) -> str => "whole"
impl const fn classify(item: result<Bounds<f64, f64>, error>) -> str => "real"
impl const fn classify(item: list<result<str, i64>>) -> str => "whole"
impl const fn classify(item: list<result<str, f64>>) -> str => "real"

const fn calls() {
    let a = classify(ok(Bounds(low: 1, high: 2)))
    let b = classify(ok(Bounds(low: 1.0, high: 2.0)))
    let c = classify([err(1)])
    let d = classify([err(1.0)])
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        [
            "classify(result<Bounds<i64, i64>, error>)",
            "classify(result<Bounds<f64, f64>, error>)",
            "classify(list<result<str, i64>>)",
            "classify(list<result<str, f64>>)",
        ]
    );
}

/// GEN-5l, GEN-41, ERR-2 (#4443): R5 sees an exact payload and R6
/// prefers the nearer parent where both candidates widen the payload.
#[test]
fn tagged_payloads_supply_exact_and_parent_matches() {
    let checked = module(
        r#"abstract struct Base { count: i64 }
abstract struct Near : Base {}
struct Leaf : Near {}

operator exact<T>(item: T) -> str
impl const fn exact(item: result<str, i64?>) -> str => "nullable"
impl const fn exact(item: result<str, i64>) -> str => "exact"

operator parent<T>(item: T) -> str
impl const fn parent(item: result<Base, error>) -> str => "base"
impl const fn parent(item: result<Near, error>) -> str => "near"

const fn calls() {
    let a = exact(err(1))
    let b = parent(ok(Leaf(count: 1)))
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        ["exact(result<str, i64>)", "parent(result<Near, error>)"]
    );
}

/// GEN-5h.2, EXPR-9, CTRL-10 (#4394): fitting square brackets to a
/// dictionary changes how the pair is stored, but its value still
/// needs a widening for the float candidate.
#[test]
fn r3_follows_constructor_fields_in_dictionary_values() {
    let checked = module(
        r#"struct Bounds<L, H> {
    low: L
    high: H
}
operator classify<T>(items: T) -> str
impl const fn classify(items: dict<str, Bounds<f64, f64>>) -> str => "real"
impl const fn classify(items: dict<str, any>) -> str => "any"

const fn calls() {
    let a = classify(["x": { Bounds(low: 1, high: 2) }])
    let b = classify({"x": Bounds(low: 1, high: 2)})
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(selected(&checked, "calls"), ["classify(dict<str, any>)"; 2]);
}

/// GEN-5h.2,4: a constructor with inferred generics gives each field
/// its own literal place (#2329).
#[test]
fn r7_compares_written_constructor_fields() {
    let checked = module(
        r#"struct Two<A, B> {
    a: A
    b: B
    fixed: f64
}

operator label<T>(v: T) -> i64
impl const fn label(v: Two<f64, i64>) -> i64 => 1
impl const fn label(v: Two<f64, f64>) -> i64 => 2

const fn calls() {
    let a = label(Two(a: 1, b: 1, fixed: 1))
    let b = label(Two<f64, i64>(a: 1, b: 1, fixed: 1))
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        ["label(Two<f64, f64>)", "label(Two<f64, i64>)"]
    );
}

/// GEN-5l.2,6: enum shorthand in a constructor field prefers its exact
/// enum type, including in a tuple written as the field value.
#[test]
fn r5_compares_contextual_constructor_members() {
    let checked = module(
        r#"enum Side { buy, sell }
struct Order<T> { side: T }

operator label<T>(value: T) -> str
impl const fn label(value: Order<Side>) -> str => "exact"
impl const fn label(value: Order<Side?>) -> str => "nullable"
impl const fn label(value: Order<tuple<Side, i64>>) -> str => "exact tuple"
impl const fn label(value: Order<tuple<Side?, i64>>) -> str => "nullable tuple"

const fn calls() {
    let direct = label(Order(side: .buy))
    let nested = label(Order(side: (.buy, 1)))
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        ["label(Order<Side>)", "label(Order<tuple<Side, i64>>)"]
    );
}

/// GEN-5h.4, TYPE-14: a null beside a literal in one list takes no part, and
/// a place that holds a null alone has no literal for R7 to compare.
#[test]
fn a_null_entry_leaves_the_choice_to_the_literals_beside_it() {
    let whole = "tuple<f64, list<i64?>>";
    let real = "tuple<f64, list<f64?>>";
    labels(
        &[whole, real],
        &[
            ("label((1, [1, null]))", Some(real)),
            ("label((1, [null, 1]))", Some(real)),
            ("label((1, [null]))", None),
        ],
    );
    labels(
        &["tuple<f64, i64?, i64>", "tuple<f64, f64?, f64>"],
        &[("label((1, null, 1))", None)],
    );
}

/// ERR-15, GEN-5h.2: R1 precedes R3 for inferred fields and call arguments.
#[test]
fn a_whole_result_beats_keeping_an_integer_in_a_box() {
    let checked = module(
        r#"struct Box<T> { value: T }
const fn make_box<T>(value: T) -> Box<T> => Box(value: value)
operator combine<R, B>(r: R, b: B) -> str
impl const fn combine(r: i64, b: Box<i64>) -> str => "payload"
impl const fn combine(r: result<i64, error>, b: Box<f64>) -> str => "whole"
const fn calls(r: result<i64, error>) {
    let a = combine(r, Box(value: 1))
    let b = combine(r, make_box(1))
}
"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        ["combine(result<i64, error>, Box<f64>)"; 2]
    );
}

/// GEN-2b, GEN-5h.4: follow the result back to the written arguments,
/// including when a generic call reverses their order or names them explicitly.
#[test]
fn tied_candidates_compare_literals_in_generic_call_arguments() {
    let checked = module(
        r#"struct Bounds<A, B> {
    opening: A
    closing: B
}
const fn reversed<A, B>(last: B, first: A) -> Bounds<A, B> => Bounds(opening: first, closing: last)
operator pick<B>(b: B) -> str
impl const fn pick(b: Bounds<f64, i64>) -> str => "first"
impl const fn pick(b: Bounds<i64, f64>) -> str => "last"
impl const fn pick(b: Bounds<f64, f64>) -> str => "both"
const fn calls() {
    let a = pick(reversed(2, 1))
    let b = pick(reversed(first: 1, last: 2))
    let c = pick(reversed<f64, i64>(2, 1))
}
"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        [
            "pick(Bounds<f64, f64>)",
            "pick(Bounds<f64, f64>)",
            "pick(Bounds<f64, i64>)"
        ]
    );
}

/// GEN-5h.4: an unwritten generic or omitted parameter cannot supply
/// a literal to explain a difference between the candidates.
#[test]
fn r7_requires_agreement_outside_written_call_arguments() {
    let source = r#"struct Tag<T, const N: i64> { value: T }
const fn make_tag<T, const N: i64 = 1>(value: T) -> Tag<T, N> => Tag<T, N>(value: value)
operator pick<A, B>(a: A, b: B) -> str
impl const fn pick(a: Tag<i64, 2>, b: f64) -> str => "first"
impl const fn pick(a: Tag<f64, 3>, b: f64) -> str => "second"
const fn tag() -> str => pick(make_tag(1), 2)

struct Box<T> { value: T }
const fn boxed<T>(value: T, other: T? = null) -> Box<T> => Box(value: value)
operator choose<A, B>(a: A, b: B) -> str
impl const fn choose(a: Box<i64>, b: f64) -> str => "first"
impl const fn choose(a: Box<f64>, b: f64) -> str => "second"
const fn omitted() -> str => choose(boxed(1), 2)
"#;
    let checked = module(source);
    let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
    assert_eq!(
        codes, ["operator/operator.ambiguous"; 2],
        "{}",
        checked.report
    );

    // GEN-5h.4: matching result-only arguments and fixed defaults leave
    // only the written literal to compare.
    let same = source
        .replace("Tag<f64, 3>", "Tag<f64, 2>")
        .replace("other: T?", "other: i64?");
    let checked = module(&same);
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(selected(&checked, "tag"), ["pick(Tag<f64, 2>, f64)"]);
    assert_eq!(selected(&checked, "omitted"), ["choose(Box<f64>, f64)"]);
}

/// GEN-5h.4: a fixed arithmetic operand contributes no differing literal.
#[test]
fn r7_ignores_a_fixed_call_beside_an_arithmetic_literal() {
    let checked = module(
        r#"const fn id<T>(x: T) -> T => x
operator label<T>(t: T) -> str
impl const fn label(t: tuple<f64, i64>) -> str => "integer"
impl const fn label(t: tuple<f64, f64>) -> str => "float"
const fn calls(n: i64) {
    let a = label((1, n + 1))
    let b = label((1, id(n) + 1))
    let c = label((1, id<i64>(n) + 1))
}
"#,
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let labels: Vec<_> = selected(&checked, "calls")
        .into_iter()
        .filter(|name| name.starts_with("label("))
        .collect();
    assert_eq!(labels, ["label(tuple<f64, f64>)"; 3]);
}

/// GEN-5l, GEN-5d, TYPE-16, ERR-2 (#4502): the delta of a nullable result
/// widens a tag, and its payload is compared under the delta too.
#[test]
fn a_nullable_delta_widens_a_tagged_value() {
    let checked = module(
        r#"abstract struct Base { count: i64 }
abstract struct Near : Base {}
struct Leaf : Near {}

operator passed<T, U>(item: T, other: U) -> str
impl const fn passed<V>(item: result<i64, V>, other: V) -> str => "exact"
impl const fn passed(item: delta<result<i64, str>?>, other: str) -> str => "delta"

operator failed<T, U>(item: T, other: U) -> str
impl const fn failed<V>(item: result<V, i64>, other: V) -> str => "exact"
impl const fn failed(item: delta<result<str, i64>?>, other: str) -> str => "delta"

operator whole<T>(item: T) -> str
impl const fn whole(item: result<i64, error>) -> str => "exact"
impl const fn whole(item: delta<result<i64, error>?>) -> str => "delta"

operator unbound<T>(item: T) -> str
impl const fn unbound<V>(item: result<V, error>) -> str => "exact"
impl const fn unbound(item: delta<result<i64, error>?>) -> str => "delta"

operator only<T>(item: T) -> str
impl const fn only(item: delta<result<i64, error>?>) -> str => "delta"

operator inner<T>(item: T) -> str
impl const fn inner(item: delta<result<str, i64?>?>) -> str => "nullable"
impl const fn inner(item: delta<result<str, i64>?>) -> str => "exact"

operator parent<T>(item: T) -> str
impl const fn parent(item: delta<result<Base, error>?>) -> str => "base"
impl const fn parent(item: delta<result<Near, error>?>) -> str => "near"

const fn calls(held: result<i64, error>) {
    let a = passed(ok(1), "a")
    let b = passed({ ok(1) }, "a")
    let c = failed(err(1), "a")
    let d = failed({ err(1) }, "a")
    let e = whole(ok(1))
    let f = unbound(held)
    let g = only(ok(1))
    let h = inner(err(1))
    let i = parent(ok(Leaf(count: 1)))
}
# ERR-2, GEN-2b: the payload alone binds no parameter of a result, so only
# the delta takes this tag.
const fn payload_alone() {
    let a = unbound(ok(1))
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        selected(&checked, "calls"),
        [
            "passed(result<i64, V>, V)",
            "passed(result<i64, V>, V)",
            "failed(result<V, i64>, V)",
            "failed(result<V, i64>, V)",
            "whole(result<i64, error>)",
            "unbound(result<V, error>)",
            "only(delta<result<i64, error>?>)",
            "inner(delta<result<str, i64>?>)",
            "parent(delta<result<Near, error>?>)",
        ]
    );
    assert_eq!(
        selected(&checked, "payload_alone"),
        ["unbound(delta<result<i64, error>?>)"]
    );
}

/// CTRL-10, GEN-5l, GEN-41, ERR-2 (#4502): a block and an `if` pass their
/// place to a tag, whose payload is compared as that of a direct one is.
#[test]
fn tagged_payloads_are_compared_through_value_tails() {
    let checked = module(
        r#"enum Side { buy, sell }
abstract struct Base { count: i64 }
abstract struct Near : Base {}
struct Leaf : Near {}

operator failed<T, U>(item: T, other: U) -> str
impl const fn failed<S>(item: result<S, i64>, other: S) -> str => "exact"
impl const fn failed(item: result<str, i64?>, other: str) -> str => "nullable"

operator passed<T, U>(item: T, other: U) -> str
impl const fn passed<S>(item: result<i64, S>, other: S) -> str => "exact"
impl const fn passed(item: result<i64?, str>, other: str) -> str => "nullable"

operator shade<T>(item: T) -> str
impl const fn shade(item: result<str, Side?>) -> str => "nullable"
impl const fn shade(item: result<str, Side>) -> str => "exact"

operator parent<T>(item: T) -> str
impl const fn parent(item: result<Base, error>) -> str => "base"
impl const fn parent(item: result<Near, error>) -> str => "near"

const fn failures(c: bool) {
    let a = failed(err(1), "a")
    let b = failed({ err(1) }, "a")
    let d = failed(if c { err(1) } else { err(2) }, "a")
    let e = failed(if true { err(1) } else { err(2) }, "a")
    let f = failed({ if c { err(1) } else { ok("b") } }, "a")
}
const fn successes(c: bool) {
    let a = passed(ok(1), "a")
    let b = passed({ ok(1) }, "a")
    let d = passed(if c { ok(1) } else { ok(2) }, "a")
    let e = passed(if c { ok(1) } else { err("b") }, "a")
}
const fn members(c: bool) {
    let a = shade(err(.buy))
    let b = shade({ err(.buy) })
    let d = shade(if c { err(.buy) } else { err(.sell) })
}
const fn parents(c: bool) {
    let a = parent({ ok(Leaf(count: 1)) })
    let b = parent(if c { ok(Leaf(count: 1)) } else { ok(Leaf(count: 2)) })
}
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        selected(&checked, "failures"),
        ["failed(result<S, i64>, S)"; 5]
    );
    assert_eq!(
        selected(&checked, "successes"),
        ["passed(result<i64, S>, S)"; 4]
    );
    assert_eq!(
        selected(&checked, "members"),
        ["shade(result<str, Side>)"; 3]
    );
    assert_eq!(
        selected(&checked, "parents"),
        ["parent(result<Near, error>)"; 2]
    );
}

/// GEN-41, GEN-5e, ERR-2 (#4502): a tag in a list, a set or a dictionary
/// supplies its payload to R6, whichever entry holds it. The nearer parent
/// wins, and a better match at the other parameter makes the call ambiguous.
#[test]
fn tagged_entries_supply_the_nearer_parent() {
    let leaf = "Leaf(count: 1)";
    for (tag, other) in [("ok", "err"), ("err", "ok")] {
        let result = |parent: &str| match tag {
            "ok" => format!("result<{parent}, str>"),
            _ => format!("result<str, {parent}>"),
        };
        for (before, calls) in [
            (
                "list<",
                [
                    format!("[{tag}({leaf})]"),
                    format!("[{other}(\"no\"), {tag}({leaf})]"),
                ],
            ),
            (
                "set<",
                [
                    format!("{{{tag}({leaf}),}}"),
                    format!("{{{other}(\"no\"), {tag}({leaf})}}"),
                ],
            ),
            (
                "dict<str, ",
                [
                    format!("{{\"a\": {tag}({leaf})}}"),
                    format!("{{\"a\": {other}(\"no\"), \"b\": {tag}({leaf})}}"),
                ],
            ),
        ] {
            let base = format!("{before}{}>", result("Base"));
            let near = format!("{before}{}>", result("Near"));
            for call in calls {
                let source = format!(
                    r#"abstract struct Base {{ count: i64 }}
abstract struct Near : Base {{}}
struct Leaf : Near {{}}

operator nearer<A>(items: A) -> str
impl const fn nearer(items: {base}) -> str => "base"
impl const fn nearer(items: {near}) -> str => "near"

operator crossed<A, B>(items: A, tag: B) -> str
impl const fn crossed(items: {base}, tag: i64) -> str => "base"
impl const fn crossed<U>(items: {near}, tag: U) -> str => "near"

const fn control() -> str => nearer({call})
"#
                );
                let checked = module(&source);
                assert!(!checked.rejected, "{source}\n{}", checked.report);
                assert_eq!(
                    selected(&checked, "control"),
                    [format!("nearer({near})")],
                    "{source}"
                );
                let source = format!("{source}const fn call() -> str => crossed({call}, 0)\n");
                let checked = module(&source);
                assert_eq!(checked.findings.len(), 1, "{source}\n{}", checked.report);
                assert_eq!(
                    checked.findings[0].code, "operator/operator.ambiguous",
                    "{source}"
                );
            }
        }
    }
}

/// CTRL-10, GEN-2b, GEN-2e (#4199): a block that holds a value alone, and each
/// arm of an `if`, passes the candidate's type to the constructor it comes to,
/// as a direct argument has it. An arm that has a type of its own keeps it.
#[test]
fn a_constructor_in_an_arm_takes_the_candidates_type() {
    let source = |calls: &str| {
        format!(
            "struct Box<T> {{ value: T }}\n\
             const fn make<T>(a: T) -> Box<T> => Box<T>(value: a)\n\
             operator wide<T>(a: T) -> i64\n\
             impl const fn wide(a: Box<i64?>) -> i64 => 1\n\
             {calls}"
        )
    };
    for given in [
        "Box(value: 1)",
        "{ Box(value: 1) }",
        "if b { Box(value: 1) } else { Box(value: 2) }",
        "(if b { Box(value: v) } else { Box(value: 2) })",
        "if b { make(1) } else { Box(value: 2) }",
        "if b { Box(value: 1) } else { if b { Box(value: 2) } else { Box(value: 3) } }",
    ] {
        let checked = module(&source(&format!(
            "const fn call(b: bool, v: i64) -> i64 => wide({given})\n"
        )));
        assert!(checked.findings.is_empty(), "{given}: {}", checked.report);
        assert_eq!(selected(&checked, "call"), ["wide(Box<i64?>)"], "{given}");
    }
    let checked = module(&source(
        "const fn call(b: bool, held: Box<i64>) -> i64 =>\n    \
             wide(if b { Box(value: 1) } else { held })\n",
    ));
    let codes: Vec<_> = checked.findings.iter().map(|found| &found.code).collect();
    assert_eq!(
        codes,
        ["operator/operator.no_candidate"],
        "{}",
        checked.report
    );
}

/// GEN-41, GEN-5n: every pack entry can supply the struct at a nested place.
#[test]
fn pack_parent_order_uses_every_tuple() {
    for args in ["([], 0), ([s], 0)", "([s], 0), ([], 0)"] {
        let checked = module(&format!(
            "abstract struct Shape {{}}
abstract struct Flat : Shape {{}}
struct Square : Flat {{}}
operator pick<T>(xs: ...T) -> i64
impl const fn pick(xs: ...tuple<list<Flat>, i64>) -> i64 => 1
impl const fn pick(xs: ...tuple<list<Shape>, i64>) -> i64 => 2
const fn probe(s: Square) -> i64 => pick({args})"
        ));
        assert!(!checked.rejected, "{}", checked.report);
        assert_eq!(
            selected(&checked, "probe"),
            ["pick(tuple<list<Flat>, i64>)"]
        );
    }
}

/// GEN-5h.4, GEN-6g: an omitted parameter has no written integer literal.
#[test]
fn omitted_places_must_agree_for_literal_preference() {
    for omitted in ["bool", "str"] {
        let checked = module(&format!(
            "operator pick<A, B, C>(a: A, b: B, c: C? = null) -> i64
impl const fn pick(a: f64, b: i64, c: str? = null) -> i64 => 1
impl const fn pick(a: f64, b: f64, c: {omitted}? = null) -> i64 => 2
const fn probe() -> i64 => pick(1, 2)"
        ));
        if omitted == "bool" {
            assert_eq!(
                checked
                    .judging()
                    .map(|d| d.code.as_str())
                    .collect::<Vec<_>>(),
                ["operator/operator.ambiguous"],
                "{}",
                checked.report
            );
        } else {
            assert!(checked.findings.is_empty(), "{}", checked.report);
            assert_eq!(selected(&checked, "probe"), ["pick(f64, f64, str?)"]);
        }
    }
}

/// GEN-5h.2,4 (R3, R7), TYPE-16, ERR-2 (#4614): a literal counts under the
/// delta that takes what is written, as it does under a `?`: the candidate
/// that widens both wins over those that widen one, and one that widens none
/// over all of them.
#[test]
fn literals_rank_under_a_nullable_delta() {
    for (whole, given) in [
        ("delta<result<tuple<A, B>, str>?>", "ok((1, 2))"),
        ("delta<result<str, tuple<A, B>>?>", "err((1, 2))"),
        ("delta<result<Duo<A, B>, str>?>", "ok(Duo(a: 1, b: 2))"),
        ("delta<tuple<A, B>>", "(1, 2)"),
        ("delta<tuple<A, B>?>", "(1, 2)"),
        // GEN-2b, GEN-2e, TYPE-16 (#4823): the constructor and the
        // function take the same context as at the bare struct.
        ("Duo<A, B>", "Duo(a: 1, b: 2)"),
        ("Duo<A, B>", "two(1, 2)"),
        ("delta<atomic<Duo<A, B>?>>", "Duo(a: 1, b: 2)"),
        ("delta<atomic<Duo<A, B>?>>", "two(1, 2)"),
        ("delta<atomic<Duo<A, B>?>>", "update(1, 2)"),
        ("delta<atomic<tuple<A, B>?>>", "(1, 2)"),
        ("delta<atomic<list<tuple<A, B>>?>>", "[(1, 2)]"),
        // TYPE-16c: a position is read as its delta, here the tuple itself.
        ("delta<tuple<atomic<tuple<A, B>>, str>>", "((1, 2), \"x\")"),
        ("list<delta<result<tuple<A, B>, str>?>>", "[ok((1, 2))]"),
        // GEN-2b: a function that gives the delta, or the value it takes.
        ("delta<result<tuple<A, B>, str>?>", "changed(1, 2)"),
        ("list<delta<result<tuple<A, B>, str>?>>", "[changed(1, 2)]"),
        ("delta<result<tuple<A, B>, str>?>", "ok(pair(1, 2))"),
        (
            "delta<tuple<atomic<tuple<A, B>>, str>>",
            "(pair(1, 2), \"x\")",
        ),
        // ERR-15: the delta that a result holds is read from it.
        ("list<delta<result<tuple<A, B>, str>?>>", "[raised(1, 2)]"),
    ] {
        let of = |a: &str, b: &str| whole.replace('A', a).replace('B', b);
        let mixed = [of("f64", "i64"), of("i64", "f64"), of("f64", "f64")];
        let call = |types: &[String]| {
            let candidates: String = (types.iter())
                .map(|ty| format!("impl const fn pick(value: {ty}) -> i64 => 1\n"))
                .collect();
            let checked = module(&format!(
                "struct Duo<A, B> {{\n    a: A\n    b: B\n}}\n\
                 const fn pair<A, B>(a: A, b: B) -> tuple<A, B> => (a, b)\n\
                 const fn two<A, B>(a: A, b: B) -> Duo<A, B> => Duo(a: a, b: b)\n\
                 const fn update<A, B>(a: A, b: B) -> delta<atomic<Duo<A, B>?>> => two(a, b)\n\
                 const fn changed<A, B>(a: A, b: B) -> delta<result<tuple<A, B>, str>?> => \
                 ok((a, b))\n\
                 const fn raised<A, B>(a: A, b: B) -> \
                 result<delta<result<tuple<A, B>, str>?>, error> => ok(changed(a, b))\n\
                 operator pick<T>(value: T) -> i64\n\
                 {candidates}const fn call() -> i64 => pick({given})\n"
            ));
            assert!(checked.findings.is_empty(), "{whole}: {}", checked.report);
            let mut calls = selected(&checked, "call");
            calls.retain(|name| name.starts_with("pick("));
            calls
        };
        if whole.contains("Duo") && !whole.contains("result") {
            let pair = [mixed[0].clone(), mixed[2].clone()];
            assert_eq!(call(&pair), [format!("pick({})", pair[1])]);
        }
        assert_eq!(call(&mixed), [format!("pick({})", mixed[2])]);
        let all = [&mixed[..], &[of("i64", "i64")]].concat();
        assert_eq!(call(&all), [format!("pick({})", all[3])]);
    }
}

/// GEN-5g, TYPE-5, TYPE-16: follow the literal's place through a
/// named field or the nullable payload of an atomic delta.
#[test]
fn a_field_or_delta_supplies_the_bracket_reading() {
    let checked = module(
        r#"struct Bag<T> { items: T }
operator bag(x: Bag<list<tuple<str, i64>>>) -> i64
impl const fn bag(x: Bag<list<tuple<str, i64>>>) -> i64 => 1
const fn field() -> i64 => bag({items: ["a": 1]})
operator pick<T>(x: T) -> i64
impl const fn pick(x: delta<atomic<list<i64>?>>) -> i64 => 1
impl const fn pick(x: delta<atomic<set<i64>?>>) -> i64 => 2
const fn call() -> i64 => pick([1])
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        selected(&checked, "field"),
        ["bag(Bag<list<tuple<str, i64>>>)"]
    );
    assert_eq!(
        selected(&checked, "call"),
        ["pick(delta<atomic<list<i64>?>>)"]
    );
}

/// LEX-9: run is reserved and cannot name the test function.
/// TIME-1: all_valid admits the dictionary but leaves key presence to runtime.
/// GEN-5f, GEN-5k, ERR-12, ERR-14, ERR-15: count each implicit
/// read at its own round, including a nullable success.
#[test]
fn a_nullable_result_place_and_a_nullable_success_avoid_reads() {
    let checked = module(
        r#"operator look<T>(x: T) -> str
impl const fn look(x: result<i64, error>?) -> str => "whole"
impl const fn look(x: i64) -> str => "read"
fn probe(d: dict<str, i64>) -> str {
    when all_valid(d) { return look(d["a"]) }
}
operator take<X>(x: X) -> str
impl const fn take<T>(x: T?) -> str => "whole"
impl const fn take(x: i64) -> str => "read"
const fn probe_success(r: result<i64?, error>) -> result<str, error> => ok(take(r))
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert!(
        selected(&checked, "probe")
            .iter()
            .any(|name| name == "look(result<i64, error>?)"),
        "{}",
        checked.report
    );
    assert_eq!(selected(&checked, "probe_success"), ["take(T?)"]);
}

/// GEN-5l.6, TYPE-7, CTRL-10: only an enum supplies a member's
/// context. A null branch makes the whole expression nullable already.
#[test]
fn a_contextual_member_needs_an_enum_and_keeps_a_null_branch() {
    let checked = module(
        "enum Color { red, green }
operator pick<T>(x: T) -> i64
impl const fn pick(x: Color?) -> i64 => 1
impl const fn pick(x: any) -> i64 => 2
const fn direct() -> i64 => pick(.red)
const fn branch(q: bool) -> i64 => pick(if q { .red } else { null })
const fn omitted(q: bool) -> i64 => pick(if q { .red })
",
    );
    assert!(!checked.rejected, "{}", checked.report);
    for name in ["direct", "branch", "omitted"] {
        assert_eq!(selected(&checked, name), ["pick(Color?)"]);
    }
}

/// CTRL-13, GEN-5l.6: a connection condition without an else keeps
/// the member's type, so only the nullable candidate widens it.
#[test]
fn a_conditional_connection_keeps_the_exact_enum() {
    let checked = module(
        "enum Color { red, green }
operator pick<T>(x: T) -> i64
impl const fn pick(x: Color?) -> i64 => 1
impl const fn pick(x: Color) -> i64 => 2
fn choose(q: bool) -> i64 => pick(if q { .red })
",
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(selected(&checked, "choose"), ["lifted pick(Color)"]);
}
