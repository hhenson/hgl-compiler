//! ERR-12, ERR-15: what a place in a graph takes of a connection. A place
//! reads no connection: it takes one as ERR-15's table has it, or rejects.

use crate::common::{as_annotated, marked, module, selected};

/// What is found in a program with nothing to report.
const NONE: [&str; 0] = [];

/// Nodes and functions the programs below call.
const PRICES: &str = r#"module m

struct Leg { price: i64 }

fn quote(x: i64) -> result<i64, error> { when { return ok(x) } }
fn find(x: i64) -> result<i64?, error> { when { return ok(x) } }
fn maybe(x: i64) -> i64? { when { return x } }
const fn checked(x: i64) -> result<i64, error> => ok(x)

fn use_price(price: i64) -> i64 { when { return price } }
fn unread(main: i64, other: i64) -> i64 { when modified(main) { return main } }
const fn doubled(price: i64) -> i64 => price * 2
fn relayed(price: i64) -> i64 => price
fn packed(prices: ...i64{2}) -> i64 { when { return 1 } }
fn keep(r: result<i64, error>) -> result<i64, error> => r
fn keep_nullable(r: result<i64?, error>) -> result<i64?, error> => r
fn shown(p: i64?) -> i64? => p
"#;

/// Checks `text` below [`PRICES`] against its `# expect-error` lines.
#[track_caller]
fn annotated(text: &str) {
    as_annotated("m.hgl", &format!("{PRICES}{text}"));
}

/// ERR-12, ERR-15, FN-11: each place that expects a T rejects a connection
/// of a `T?` or of a result, "though no failure or null would ever be
/// published", and whether or not anything reads it. The binding that holds
/// one is accepted, and the use rejects.
#[test]
fn a_place_of_a_value_rejects_a_connection_of_a_nullable_or_a_result() {
    annotated(
        r#"
fn argument(x: i64) -> i64 {
    # expect-error(type, "type.mismatch")
    return use_price(quote(x))
}
fn held(x: i64) -> i64 {
    let r = quote(x)
    # expect-error(type, "type.mismatch")
    return use_price(r)
}
fn returned(x: i64) -> i64 {
    # expect-error(type, "type.mismatch")
    return quote(x)
}
fn of_a_lifted_call(x: i64) -> i64 {
    # expect-error(type, "type.mismatch")
    return checked(x)
}
fn nullable(p: i64?) -> i64 {
    # expect-error(type, "type.mismatch")
    return p
}
fn nullable_success(x: i64) -> i64 {
    # expect-error(type, "type.mismatch")
    return find(x)
}
fn half(x: i64) -> i64? {
    when { return if x > 0 { x } else { null } }
}
fn whole_null(x: i64) -> i64 {
    # expect-error(type, "type.mismatch")
    return half(x)
}
fn passive(main: i64, other: i64?) -> i64 {
    # expect-error(type, "type.mismatch")
    return unread(main, other)
}
fn captured(main: i64, other: i64?) -> i64 {
    # expect-error(type, "type.mismatch")
    let seen = capture(unread, main, other)
    return seen.value
}
fn lifted(p: i64?) -> i64 {
    # expect-error(type, "type.mismatch")
    return doubled(p)
}
fn to_a_graph(p: i64?) -> i64 {
    # expect-error(type, "type.mismatch")
    return relayed(p)
}
fn in_a_pack(x: i64, p: i64?) -> i64 {
    # expect-error(type, "type.mismatch")
    return packed(x, p)
}
fn typed_local(x: i64) -> i64 {
    # expect-error(type, "type.mismatch")
    let price: i64 = quote(x)
    return x
}
fn assigned(x: i64, p: i64?) -> i64 {
    var price: i64 = x
    # expect-error(type, "type.mismatch")
    price = p
    return price
}
fn field(p: i64?) -> i64 {
    # expect-error(type, "type.mismatch")
    let leg = Leg(price: p)
    return 1
}
fn condition(b: bool?) -> i64 {
    # expect-error(type, "type.mismatch")
    return if b { 1 } else { 0 }
}
fn failing_condition(b: result<bool, error>) -> i64 {
    # expect-error(type, "type.mismatch")
    return if b { 1 } else { 0 }
}
"#,
    );
}

/// ERR-15's table: a T or a result where a `T?` is expected, and a T or a
/// `T?` made a success, at an argument, a binding and a return.
#[test]
fn a_connection_is_taken_as_the_table_has_it() {
    annotated(
        r#"
fn as_nullable(x: i64) -> i64? => quote(x)
fn from_nullable_success(x: i64) -> i64? => find(x)
fn widened(x: i64) -> i64? => x
fn to_nullable(x: i64) -> i64? => shown(quote(x))
fn success(x: i64) -> result<i64, error> => x
fn success_argument(x: i64) -> result<i64, error> => keep(x)
fn success_binding(x: i64) -> result<i64, error> {
    let r: result<i64, error> = x
    return r
}
fn nullable_success(p: i64?) -> result<i64?, error> => p
fn nullable_argument(p: i64?) -> result<i64?, error> => keep_nullable(p)
fn tested(r: result<i64?, error>) -> bool => r == null
fn nested(r: result<i64, error>) -> result<result<i64, error>, error> => r
fn relay<T>(r: result<result<T, error>, error>) -> result<result<T, error>, error> => r
fn nested_argument(r: result<i64, error>) -> result<result<i64, error>, error> => relay(r)
fn explicit(p: i64?) -> result<i64?, error> => ok(p)

# TYPE-13: a result of another error is no `result<T, error>` itself, so it is
# the payload, whole.
fn holds<T>(r: result<T, error>) -> bool { when { return true } }
fn holds_nested<T>(r: result<result<T, error>, error>) -> bool { when { return true } }
operator kept<A>(r: A) -> bool
impl fn kept<T>(r: result<T, error>) -> bool { when { return true } }
fn other_error(r: result<i64, str>) -> bool => holds(r)
fn other_error_within(r: result<result<i64, str>, error>) -> bool => holds_nested(r)
fn other_error_candidate(r: result<i64, str>) -> bool => kept(r)

# "A connection of T given where `result<T?, error>` is expected is not
# widened first and then made a success."
fn widened_first(x: i64) -> result<i64?, error> {
    # expect-error(type, "type.mismatch")
    return x
}
fn narrowed(p: i64?) -> result<i64, error> {
    # expect-error(type, "type.mismatch")
    return p
}
fn narrowed_payload(p: i64?) -> result<i64, error> {
    # expect-error(type, "type.mismatch")
    return ok(p)
}
fn other_payload(r: result<i64, error>) -> result<i64?, error> {
    # expect-error(type, "type.mismatch")
    return r
}
fn nested_payload(r: result<i64, error>) -> result<result<i64?, error>, error> {
    # expect-error(type, "type.mismatch")
    return r
}
# TYPE-16: an `i64` is a value of a `delta<i64?>`, and is not that type.
fn widened_delta(x: i64) -> result<delta<i64?>, error> {
    # expect-error(type, "type.mismatch")
    return x
}
operator change<A>(p: A) -> i64
impl const fn change(p: result<delta<i64?>, error>) -> i64 => 1
fn widened_candidate(x: i64) -> i64 {
    # expect-error(operator, "operator.no_candidate")
    return change(x)
}
"#,
    );
}

/// ERR-12: a null test proves a connection a T. ERR-15: an ordinary value,
/// one of a handler or of the graph's building among them, is still read.
#[test]
fn a_proved_connection_and_an_ordinary_value_are_given_as_a_value() {
    annotated(
        r#"
fn guarded(p: i64?) -> i64 => if p != null { use_price(p) } else { 0 }
fn returned_early(p: i64?) -> i64 {
    if p == null { return 0 }
    return use_price(p)
}
fn beside(p: i64?) -> bool => p != null && p > 3
fn otherwise(p: i64?) -> bool => p == null || doubled(p) > 3
fn grouped(b: bool, p: i64?) -> bool => (b && !(p == null)) && p > 3
fn in_a_group(b: bool, p: i64?) -> bool => p != null && (b || p > 3)
fn through_a_let(p: i64?) -> bool => p != null && ({
    let price = p
    price > 3
})
fn in_a_handler(r: result<i64, error>, p: i64?) -> i64 {
    when {
        let price: i64 = p
        return price + doubled(r)
    }
}
fn built(const p: i64?) -> i64 {
    let price: i64 = p
    return use_price(price)
}
"#,
    );
}

/// TIME-9, ERR-15: a child selected through a nullable is a connection of its
/// own, and its selection reads nothing. A result has no child.
#[test]
fn a_child_is_selected_through_a_nullable_and_not_through_a_result() {
    annotated(
        r#"
fn child(leg: Leg?) -> i64 => leg.price
fn position(rows: list<i64, 2>?) -> i64 => rows[0]
fn of_a_result(leg: result<Leg, error>) -> i64 {
    # expect-error(type, "type.mismatch")
    return leg.price
}
"#,
    );
}

/// Checks `read_of`, which picks a `given` of `value` and goes on with `body`
/// to give a `result`. The pick is an ordinary value in the instance that
/// `ordinary` calls and a connection in the one that `temporal` calls (GEN-7).
/// `told` is what each of the two calls reports, as [`marked`] has it, or
/// nothing.
#[track_caller]
fn in_either_instance(
    declarations: &str,
    (given, value): (&str, &str),
    (result, body): (&str, &str),
    told: [&str; 2],
) {
    let [ordinary, temporal] = told.map(|mark| match mark {
        "" => String::new(),
        mark => format!(" #! {mark}"),
    });
    let source = format!(
        r#"module m
struct Leg {{ price: i64 }}
operator pick<T>(items: T) -> {given}
impl const fn pick(items: list<i64>) -> {given} => {value}
impl fn pick(items: list<f64>) -> {given} {{ when valid(items) {{ return {value} }} }}
{declarations}
fn read_of<T>() -> {result} requires pick(list<T>) -> {given} {{
    let items: list<T> = []
    let picked = pick(items)
    {body}
}}
fn ordinary() -> {result} => read_of<i64>(){ordinary}
fn temporal() -> {result} => read_of<f64>(){temporal}
"#
    );
    marked(&[("m.hgl", &source)]);
}

/// ERR-9, GEN-19e, ERR-15: a read of an element, a property, a field or a
/// position of a connection that has none gets one report, where it is
/// written and at the call whose instance makes the base a connection
/// (GEN-7). The element and the property keep the report of their own read.
#[test]
fn a_read_of_a_part_of_a_connection_gets_one_report() {
    for (wrapper, value, read, result, rule) in [
        ("str?", "\"ab\"", "[0]", "str", "GEN-19"),
        ("result<str, error>", "ok(\"ab\")", "[0]", "str", "GEN-19"),
        ("date?", "@2026-01-02", ".month", "i64", "GEN-19"),
        (
            "result<Leg, error>",
            "ok(Leg(price: 1))",
            ".price",
            "i64",
            "ERR-15",
        ),
        (
            "result<tuple<i64, str>, error>",
            "ok((1, \"a\"))",
            "[0]",
            "i64",
            "ERR-15",
        ),
    ] {
        let report = format!("type/type.mismatch {rule}");
        in_either_instance(
            &format!("fn direct(given: {wrapper}) -> {result} => given{read} #! {report}"),
            (wrapper, value),
            (result, &format!("return picked{read}")),
            ["", &report],
        );
    }
}

/// GEN-7, ERR-15: what an operation the graph requires gives is a connection
/// in one instance and an ordinary value in another. Each instance fits it:
/// a place makes a success of the connection, and of no ordinary value.
#[test]
fn a_success_is_made_where_an_instance_gives_a_connection() {
    for (given, place) in [
        ("i64", "result<i64, error>"),
        ("i64?", "result<i64?, error>"),
    ] {
        let keep = format!("fn keep(r: {place}) -> {place} => r");
        let held = format!("let held: {place} = picked\n    return held");
        for (declarations, body) in [
            ("", "return picked"),
            ("", held.as_str()),
            (keep.as_str(), "return keep(picked)"),
        ] {
            in_either_instance(
                declarations,
                (given, "1"),
                (place, body),
                ["type/type.mismatch EXPR-5", ""],
            );
        }
    }
}

/// GEN-5c, GEN-5d, GEN-7e: an operator given such a value selects in each
/// instance. A candidate that takes a success, or whose result its place
/// makes one, takes the connection and not the ordinary value.
#[test]
fn an_operator_given_what_may_be_a_connection_selects_in_each_instance() {
    let no_candidate = "operator/operator.no_candidate GEN-5";
    in_either_instance(
        "operator keep<A>(r: A) -> i64\n\
         impl const fn keep(r: result<i64, error>) -> i64 => 1",
        ("i64", "1"),
        ("i64", "return keep(picked)"),
        [no_candidate, ""],
    );
    in_either_instance(
        "operator price<A>(r: A) -> i64\n\
         impl const fn price(r: i64) -> i64 => r",
        ("i64", "1"),
        ("result<i64, error>", "return price(picked)"),
        [no_candidate, ""],
    );
    // ERR-12: the ordinary `i64?` is read, and the connection made a success.
    in_either_instance(
        "operator cost<A>(r: A) -> i64\n\
         impl const fn cost(r: i64) -> i64 => 1\n\
         impl const fn cost(r: result<i64?, error>) -> i64 => 2",
        ("i64?", "1"),
        ("i64", "return cost(picked)"),
        ["", ""],
    );
    // GEN-5c, GEN-5e: the place admits the first candidate for the connection
    // alone, and there the two cross.
    in_either_instance(
        "operator price<A, B, O>(a: A, b: B) -> O\n\
         impl const fn price(a: i64, b: i64?) -> i64 => a\n\
         impl const fn price(a: i64?, b: i64) -> result<i64, error> => ok(b)",
        ("i64", "1"),
        ("result<i64, error>", "return price(picked, picked)"),
        ["", "operator/operator.ambiguous GEN-5"],
    );
}

/// GEN-7e, GEN-7g: where the instances select candidates of different results,
/// a local that takes the call's type has the one its instance gives.
#[test]
fn a_local_has_the_type_that_its_instance_selects() {
    let cost = "operator cost<A, O>(r: A) -> O\n\
                impl const fn cost(r: i64) -> i64 => r\n\
                impl const fn cost(r: result<i64?, error>) -> str => \"none\"";
    let body = "let y = cost(picked)\n    return y";
    let mismatch = "type/type.mismatch EXPR-5";
    for (result, told) in [("i64", ["", mismatch]), ("str", [mismatch, ""])] {
        in_either_instance(cost, ("i64?", "1"), (result, body), told);
    }
}

/// GEN-7, ERR-15: a `T?` takes an ordinary `result<T?, error>` as its T, and a
/// connection of one as the `T?`, so neither instance rejects.
#[test]
fn a_nullable_takes_a_nullable_success_in_either_instance() {
    in_either_instance(
        "",
        ("result<i64?, error>", "ok(1)"),
        ("i64?", "return picked"),
        ["", ""],
    );
}

/// GEN-5c, GEN-5d: a connection that does not fit rules the candidate out,
/// by an argument (A5) or by what its place asks of the result (A4), before
/// the rest are ranked.
#[test]
fn an_unfit_connection_drops_the_candidate_and_not_the_call() {
    let checked = module(
        "operator cost<A, B>(r: A, p: B) -> i64\n\
         impl const fn cost(r: result<i64, error>, p: i64) -> i64 => 1\n\
         impl const fn cost(r: i64?, p: i64?) -> i64 => 2\n\
         fn wired(r: result<i64, error>, p: i64?) -> i64 => cost(r, p)\n\
         fn read(r: result<i64, error>, p: i64?) -> i64 { when { return cost(r, p) } }\n\
         operator made<T>(x: i64) -> T\n\
         impl fn made(x: i64) -> i64? { when { return x } }\n\
         impl fn made(x: i64) -> f64 { when { return 1.0 } }\n\
         fn asked(x: i64) -> f64 => made(x)\n",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        selected(&checked, "wired"),
        ["lifted cost(i64?, i64?)"],
        "{}",
        checked.report
    );
    assert_eq!(
        selected(&checked, "read"),
        ["cost(result<i64, error>, i64)"]
    );
}

/// GEN-5c, condition 3, and GEN-5d: with no candidate left the call rejects
/// as the operator's, not at the argument or the place.
#[test]
fn a_call_with_no_fitting_candidate_rejects() {
    annotated(
        r#"
operator ra<L, R, O>(lhs: L, rhs: R) -> O
impl fn ra<L, R>(lhs: L, rhs: R) -> L requires L == R { when valid(lhs) { return lhs } }
fn beside_a_nullable(l: i64, r: i64?) -> i64 {
    # expect-error(operator, "operator.no_candidate")
    return ra(l, r)
}
fn beside_a_result(l: i64, r: result<i64, error>) -> i64 {
    # expect-error(operator, "operator.no_candidate")
    return ra(l, r)
}

# OPS-9, TADD-2: two operands of one type, though `Amount` has the arithmetic.
struct Amount { size: i64 }
impl const fn add_(lhs: Amount, rhs: Amount) -> Amount => rhs
impl const fn sub_(lhs: Amount, rhs: Amount) -> Amount => rhs
impl const fn neg_(value: Amount) -> Amount => value
fn sum_with_a_nullable(l: Amount, r: Amount?) {
    # expect-error(operator, "operator.no_candidate")
    let combined = l +{invalid: .identity} r
}
fn sum_of_a_nullable(r: Amount, l: Amount?) {
    # expect-error(operator, "operator.no_candidate")
    let combined = l +{invalid: .identity} r
}
fn difference_with_a_nullable(l: Amount, r: Amount?) {
    # expect-error(operator, "operator.no_candidate")
    let combined = l -{invalid: .identity} r
}
fn difference_of_a_nullable(r: Amount, l: Amount?) {
    # expect-error(operator, "operator.no_candidate")
    let combined = l -{invalid: .identity} r
}

# EXPR-12: a checked division gives a `result<f64, error>`.
fn divided(a: f64, b: f64) -> f64 {
    # expect-error(operator, "operator.no_candidate")
    return a /{zero: .error} b
}
fn divided_by_name(a: f64, b: f64) -> f64 {
    # expect-error(operator, "operator.no_candidate")
    return div_(a, b, zero: .error)
}
# GEN-7b: a listed option with no candidate rejects where it is declared.
fn divided_as_listed<const z: ZeroPolicy>(a: f64, b: f64) -> f64
    requires z in {.ieee, .error} {
    # expect-error(operator, "operator.no_candidate")
    return a /{zero: z} b
}
fn named_as_listed<const z: ZeroPolicy>(a: f64, b: f64) -> f64
    requires z in {.ieee, .error} {
    # expect-error(operator, "operator.no_candidate")
    return div_(a, b, zero: z)
}
fn divided_as_a_nullable<const z: ZeroPolicy>(a: f64, b: f64) -> f64?
    requires z in {.ieee, .error} {
    return a /{zero: z} b
}

operator wrap<P, A>(arg: A) -> P
impl fn wrap<T>(arg: T) -> T? { when { return null } }
fn written(x: i64) -> i64 {
    # expect-error(operator, "operator.no_candidate")
    return wrap<i64>(x)
}
fn placed(x: i64) -> i64 {
    # expect-error(operator, "operator.no_candidate")
    return wrap(x)
}

# ERR-12: only a direct test of the binding against null proves it.
fn other_binding(x: i64?, y: i64?) -> bool {
    # expect-error(operator, "operator.no_candidate")
    return x != null && y > 3
}
fn wrong_side(x: i64?) -> bool {
    # expect-error(operator, "operator.no_candidate")
    return x == null && x > 3
}
fn against_an_option<const missing: i64?>(x: i64?) -> bool {
    # expect-error(operator, "operator.no_candidate")
    return x != missing && x > 3
}
"#,
    );
}

/// GEN-5l, condition 1: the type an argument is, or its nullable, stands
/// before a success made of it.
#[test]
fn a_connection_made_a_success_ranks_last() {
    let checked = module(
        "operator fee<A>(p: A) -> i64\n\
         impl const fn fee(p: i64?) -> i64 => 3\n\
         impl const fn fee(p: result<i64, error>) -> i64 => 4\n\
         operator toll<A>(p: A) -> i64\n\
         impl const fn toll<T>(p: T) -> i64 => 1\n\
         impl const fn toll(p: result<i64, error>) -> i64 => 4\n\
         operator either<T>(value: T) -> i64\n\
         impl const fn either(value: i64?) -> i64 => 1\n\
         impl const fn either(value: result<i64?, error>) -> i64 => 2\n\
         operator told<T>(value: T) -> i64\n\
         impl const fn told(value: result<i64?, error>) -> i64 => 1\n\
         fn bill(x: i64) -> i64 => fee(x)\n\
         fn whole(r: result<i64, error>) -> i64 => fee(r)\n\
         fn passed(x: i64) -> i64 => toll(x)\n\
         fn exact(p: i64?) -> i64 => either(p)\n\
         fn wrapped(p: i64?) -> i64 => told(p)\n",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (function, candidate) in [
        ("bill", "lifted fee(i64?)"),
        ("whole", "lifted fee(result<i64, error>)"),
        ("passed", "lifted toll(T)"),
        ("exact", "lifted either(i64?)"),
        ("wrapped", "lifted told(result<i64?, error>)"),
    ] {
        assert_eq!(selected(&checked, function), [candidate], "{function}");
    }
}

/// GEN-5f, condition 4, and GEN-5e, condition 3: a result made the success of
/// another is given whole and counts as no read, so candidates that are each
/// better at one argument are ambiguous.
#[test]
fn a_result_made_a_success_is_no_read() {
    annotated(
        r#"
operator pair<A, B>(r: A, p: B) -> i64
impl const fn pair(r: result<result<i64, error>, error>, p: i64) -> i64 => 1
impl const fn pair(r: result<i64, error>, p: i64?) -> i64 => 2
fn crossed(r: result<i64, error>, x: i64) -> i64 {
    # expect-error(operator, "operator.ambiguous")
    return pair(r, x)
}
"#,
    );
}

/// GEN-7, D1: a generic graph is judged where it is declared, for every type
/// its parameter can be: a `list<T>?` is no `list<T>`.
#[test]
fn a_generic_graph_rejects_where_it_is_declared() {
    annotated(
        r#"
fn first_of<T>(xs: list<T>?) -> list<T> {
    # expect-error(type, "type.mismatch")
    return xs
}
fn success<T>(x: T) -> result<T, error> => x
fn made(x: i64) -> result<i64, error> => success(x)
"#,
    );
}

// PROBE-BEGIN
fn probe(declarations: &str, given: &str, result: &str, body: &str) {
    let source = format!(
        "operator pick<T>(items: T) -> {given}\n\
         impl const fn pick(items: list<i64>) -> {given} => 1\n\
         impl fn pick(items: list<f64>) -> {given} {{ when valid(items) {{ return 1 }} }}\n\
         {declarations}\n\
         fn read_of<T>() -> {result} requires pick(list<T>) -> {given} {{\n\
         let items: list<T> = []\n let picked = pick(items)\n {body}\n}}\n\
         fn ordinary() -> {result} => read_of<i64>()\n\
         fn temporal() -> {result} => read_of<f64>()\n"
    );
    let found = module(&source).summary().join(",");
    panic!(
        "{}",
        found
            .replace("m.hgl:", "")
            .replace("operator/operator.", "")
            .replace("GEN-", "G")
    );
}
const CROSS: &str = "operator price<A, B, O>(a: A, b: B) -> O\n\
    impl const fn price(a: i64, b: i64?) -> i64 => a\n\
    impl const fn price(a: i64?, b: i64) -> result<i64, error> => ok(b)";
#[test]
fn a() {
    probe(
        "operator keep<A>(r: A) -> i64\nimpl const fn keep(r: result<i64, error>) -> i64 => 1",
        "i64",
        "i64",
        "return keep(picked)",
    );
}
#[test]
fn b() {
    probe(
        "operator price<A>(r: A) -> i64\nimpl const fn price(r: i64) -> i64 => r",
        "i64",
        "result<i64, error>",
        "return price(picked)",
    );
}
#[test]
fn c() {
    probe(
        "operator cost<A>(r: A) -> i64\nimpl const fn cost(r: i64) -> i64 => 1\nimpl const fn cost(r: result<i64?, error>) -> i64 => 2",
        "i64?",
        "i64",
        "return cost(picked)",
    );
}
#[test]
fn d() {
    probe(
        CROSS,
        "i64",
        "result<i64, error>",
        "return price(picked, picked)",
    );
}
#[test]
fn e() {
    let found = module(&format!(
        "{CROSS}\nfn wired(x: i64) -> result<i64, error> => price(x, x)\n"
    ))
    .summary()
    .join(",");
    panic!("{}", found.replace("m.hgl:", ""));
}
#[test]
fn f() {
    let found = module(&format!(
        "{CROSS}\nfn plain() -> result<i64, error> {{\n let x: i64 = 1\n return price(x, x)\n}}\n"
    ))
    .summary()
    .join(",");
    panic!("{}", found.replace("m.hgl:", ""));
}
// PROBE-END
