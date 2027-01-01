//! The named operator requirements a declaration states (GEN-7, GEN-16): the
//! calls they allow in its body, the operands they take, and the candidates
//! that answer them where a call selects it. Part of [`super`].

use super::*;

/// GEN-16: answers found while probing a public requirement belong to that probe.
#[test]
fn solver_rollback_discards_public_requirement_answers() {
    let checked = module(concat!(
        "operator inner<T>(x: T) -> T\n",
        "impl const fn inner(x: i64) -> i64 => x\n",
        "operator outer<T>(x: T) -> T requires inner(T) -> T\n",
        "impl const fn outer<T>(x: T) -> T => x\n",
        "operator caller<T>(x: T) -> T\n",
        "impl const fn caller<T>(x: T) -> T requires outer(T) -> T => x\n",
        "const fn checked_call() -> i64 => caller(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-16: a candidate's own requirement must diagnose the negated cycle
/// GEN-16, GEN-24: a requirement tested during a candidate probe that finds no
/// other candidate leaves its cycle report (`requires.cycle`) intact if
/// seen during an earlier, discarded check of its public contract.
#[test]
fn solver_rollback_reports_the_cycle_after_a_public_probe() {
    let checked = module(concat!(
        "operator spin<T>(x: T) -> bool\n",
        "impl const fn spin<T>(x: T) -> bool requires (!spin(T) -> bool) && T == i64 => true\n",
        "operator outer<T>(x: T) -> T requires (spin(T) -> bool) || T == i64\n",
        "impl const fn outer<T>(x: T) -> T requires spin(T) -> bool => x\n",
        "impl const fn outer(x: i64) -> i64 => x\n",
        "operator caller<T>(x: T) -> T\n",
        "impl const fn caller<T>(x: T) -> T requires outer(T) -> T => x\n",
        "const fn rejected() -> i64 => caller(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:9:31 constraint/requires.cycle GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-16: replay pairs the verdicts of committed tests after a public probe.
#[test]
fn solver_rollback_discards_tentative_replay_verdicts() {
    let checked = module(concat!(
        "operator check_a<T>(x: T) -> bool\n",
        "operator check_b<T>(x: T) -> bool requires check_a(T) -> bool\n",
        "impl const fn check_a<T>(x: T) -> bool requires T == i64 && check_b(T) -> bool => true\n",
        "impl const fn check_b<T>(x: T) -> bool requires T == i64 && check_a(T) -> bool => true\n",
        "const fn check_replay() -> bool => check_a(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:36 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

/// ERR-12 and GEN-16: trying a nullable result for a callback's call
/// must leave the enclosing requirement's candidate intact.
#[test]
fn solver_rollback_keeps_the_candidate_during_a_nullable_probe() {
    let checked = module(concat!(
        "operator zero<T>() -> T\n",
        "impl const fn zero() -> i64 => 0\n",
        "operator make<T>() -> T\n",
        "impl const fn make<T>() -> T requires zero() -> T => zero<T>()\n",
        "operator apply<V>(f: const fn(V) -> V, v: V) -> V\n",
        "impl const fn apply<V>(f: const fn(V) -> V, v: V) -> V => f(v)\n",
        "const fn use_it() -> i64 => apply(fn(a: i64) -> i64 => {\n",
        "    let x: i64? = make()\n",
        "    a\n",
        "}, 1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:9:19 type/generic.unresolved GEN-8"],
        "{}",
        checked.report
    );
}

/// GEN-7: "A generic body is checked under its stated requirements".
/// GEN-16: "a named operator requirement tests callability with the
/// supplied types. A result arrow constrains that operator's result
/// type". GEN-15: requirements joined by `&&` all hold. The generics
/// chapter: "A symbol is the call of its identity", so `a + b` is the
/// `add_(a, b)` a requirement names.
#[test]
fn a_generic_body_calls_what_its_requirements_state() {
    let checked = module(concat!(
        "const fn twice<T>(a: T) -> T requires add_(T, T) -> T => add_(a, a)\n",
        "const fn sum<T>(a: T, b: T) -> T requires add_(T, T) -> T => a + b\n",
        "const fn difference<T>(a: T, b: T) -> T\n",
        "    requires sub_(T, T) -> T && (neg_(T) -> T) {\n",
        "    let negated = -b\n",
        "    let whole = sub_(a, b)\n",
        "    return a - negated\n",
        "}\n",
        // A requirement with operands of two types, and of a type that
        // holds the parameter.
        "const fn scaled<T>(a: T, by: f64) -> list<T>\n",
        "    requires mul_(T, f64) -> T && add_(list<T>, list<T>) -> list<T> {\n",
        "    let one = mul_(a, by)\n",
        "    let ones: list<T> = [one]\n",
        // A sequence written out has no type of its own: it is read as
        // the type the requirement supplies in its place.
        "    let pair = [one] + [one]\n",
        "    let joined = add_(rhs: [a], lhs: ones)\n",
        "    return ones + ones\n",
        "}\n",
        // EXPR-2: "Named arguments use the selected public callable's
        // parameter names": the operator's, `lhs` and `rhs`.
        "const fn named<T>(a: T, b: T) -> T requires sub_(T, T) -> T {\n",
        "    let both = sub_(lhs: a, rhs: b)\n",
        "    let mixed = sub_(a, rhs: b)\n",
        "    return sub_(rhs: b, lhs: a)\n",
        "}\n",
        // The parameter may stand in the result alone.
        "operator make<O>() -> O\n",
        "const fn build<T>() -> T requires make() -> T => make()\n",
        // GEN-8: the call may write the operator's generic arguments.
        "const fn built<T>() -> T requires make() -> T => make<T>()\n",
        // With no arrow the requirement says only that the call is
        // admitted: what it gives is not known.
        "const fn loose<T>(a: T) requires add_(T, T) {\n",
        "    let unknown = add_(a, a)\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(callees(&checked, "twice"), ["add_"]);
    assert_eq!(callees(&checked, "sum"), ["add_"]);
    assert_eq!(callees(&checked, "difference"), ["neg_", "sub_", "sub_"]);
    assert_eq!(
        callees(&checked, "scaled"),
        ["mul_", "add_", "add_", "add_"]
    );
    assert_eq!(callees(&checked, "named"), ["sub_", "sub_", "sub_"]);
    assert_eq!(callees(&checked, "build"), ["make"]);
    assert_eq!(callees(&checked, "built"), ["make"]);
    // Each argument is recorded with the operator's parameter it is
    // given to: `sub_(rhs: b, lhs: a)` gives `b` to the second.
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = body(&checked, "named").statements.last()
    else {
        panic!("a return with a value");
    };
    let ExprKind::Call { arguments, .. } = &value.kind else {
        panic!("a call: {:?}", value.kind);
    };
    let given: Vec<Option<usize>> = arguments
        .iter()
        .map(|argument| argument.parameter)
        .collect();
    assert_eq!(given, [Some(1), Some(0)]);
    assert_eq!(
        locals(&checked, "difference")[2..],
        ["negated: T", "whole: T"]
    );
    assert_eq!(
        locals(&checked, "scaled")[2..],
        [
            "one: T",
            "ones: list<T>",
            "pair: list<T>",
            "joined: list<T>"
        ]
    );
    assert_eq!(locals(&checked, "loose")[1..], ["unknown: _"]);
}

/// GEN-7: "choosing a specialization does not authorize unrelated
/// operations". A requirement is the call it names, supplied with the
/// types it names, and no other; one under a disjunction or a negation
/// does not hold for sure (GEN-15). GEN-16: the call is of the type
/// the requirement's arrow states, which is then what is given where
/// another type is expected (EXPR-5).
#[test]
fn a_requirement_is_the_call_it_names_and_no_other() {
    let checked = module(concat!(
        // No requirement.
        "const fn bare<T>(a: T) -> T => add_(a, a)\n",
        // Another operator's.
        "const fn other<T>(a: T) -> T requires sub_(T, T) -> T => add_(a, a)\n",
        // Other types.
        "const fn mixed<T>(a: T, n: i64) -> T requires add_(T, T) -> T => add_(a, n)\n",
        // One of two that may hold.
        "const fn either<T>(a: T) -> T\n",
        "    requires add_(T, T) -> T || sub_(T, T) -> T => add_(a, a)\n",
        // The arrow's type is the call's.
        "const fn wrong<T>(a: T) -> i64 requires add_(T, T) -> T => add_(a, a)\n",
        // Generic arguments the requirement does not agree with.
        "operator make<O>() -> O\n",
        "const fn unlike<T, U>() -> T requires make() -> T => make<U>()\n",
        // Generic arguments that agree in one part and not in another:
        // `make2<T>()` asks for a `tuple<T, _>`.
        "operator make2<A, B>() -> tuple<A, B>\n",
        "const fn parts<T, U>() requires make2() -> tuple<U, T> {\n",
        "    let agreed = make2<U>()\n",
        "    let pair = make2<T>()\n",
        "}\n",
        // A sequence that is not of the type supplied.
        "const fn lists<T>(a: T) -> list<T>\n",
        "    requires add_(list<T>, list<T>) -> list<T> => [a] + [1]\n",
        // A name the operator does not declare is a candidate's option,
        // which the requirement states and leaves out (GEN-7b, condition 5).
        "const fn option<T>(a: T) -> T\n",
        "    requires div_(T, T) -> T => div_(a, a, zero: .fail)\n",
        // A symbol is its call: `+`, `<` and a minus need theirs stated.
        "const fn plus<T>(a: T, b: T) -> T => a + b\n",
        "const fn less<T>(a: T, b: T) -> bool => a < b\n",
        "const fn minus<T>(a: T) -> T => -a\n",
        // OPS-2 gives equality two values of one type. Under OPS-12 its
        // guarded native fallback and `compare_` default do not each take
        // every `T`, so GEN-7 admits this body only with `eq_` stated.
        "const fn same<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool => a == b\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:32 operator/operator.no_candidate GEN-5",
            "m.hgl:3:58 operator/operator.no_candidate GEN-5",
            "m.hgl:4:66 operator/operator.no_candidate GEN-5",
            "m.hgl:6:52 operator/operator.no_candidate GEN-5",
            "m.hgl:7:60 type/type.mismatch EXPR-5",
            "m.hgl:9:54 operator/operator.no_candidate GEN-5",
            "m.hgl:13:16 operator/operator.no_candidate GEN-5",
            "m.hgl:16:55 operator/operator.no_candidate OPS-1",
            "m.hgl:18:33 warning/requires.incomplete GEN-16i",
            "m.hgl:19:40 operator/operator.no_candidate OPS-1",
            "m.hgl:20:43 operator/operator.no_candidate OPS-2",
            "m.hgl:21:33 operator/operator.no_candidate OPS-1",
        ]
    );
}

/// GEN-16: "a named operator requirement tests callability with the
/// supplied types. A result arrow constrains that operator's result
/// type". GEN-5: "Match candidates against the requested output before
/// inputs, then check their conditions." A candidate that requires an
/// operation is admitted for the types that have it.
#[test]
fn a_candidates_requirement_is_tested_with_the_calls_types() {
    let checked = module(concat!(
        "operator total<T>(a: T, b: T) -> T\n",
        "impl const fn total<T>(a: T, b: T) -> T requires add_(T, T) -> T => add_(a, b)\n",
        "operator spread<T>(a: T, b: T) -> T\n",
        "impl const fn spread<T>(a: T, b: T) -> T\n",
        "    requires sub_(T, T) -> T && neg_(T) -> T => sub_(a, neg_(b))\n",
        // The arrow constrains the result: an `i64` less an `i64` is no
        // `duration`, and a `datetime` less a `datetime` is one.
        "operator apart<T>(a: T, b: T) -> duration\n",
        "impl const fn apart<T>(a: T, b: T) -> duration\n",
        "    requires sub_(T, T) -> duration => sub_(a, b)\n",
        "const fn uses(x: f64, n: i64, flag: bool, text: str, at: datetime) {\n",
        "    let real = total(x, x)\n",
        "    let whole = total(n, n)\n",
        "    let words = total(text, text)\n",
        "    let both = spread(n, n)\n",
        "    let gap = apart(at, at)\n",
        // A `bool` is not added, a `str` is not subtracted, and two
        // `i64` are not a `duration` apart.
        "    let bad1 = total(flag, flag)\n",
        "    let bad2 = spread(text, text)\n",
        "    let bad3 = apart(n, n)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:16:16 operator/operator.no_candidate GEN-5",
            "m.hgl:17:16 operator/operator.no_candidate GEN-5",
            "m.hgl:18:16 operator/operator.no_candidate GEN-5",
        ]
    );
    assert_eq!(
        locals(&checked, "uses")[5..10],
        [
            "real: f64",
            "whole: i64",
            "words: str",
            "both: i64",
            "gap: duration",
        ]
    );
}

/// GEN-8: an operator's generic value parameter "takes part in the
/// output requested ... and the default where none of them says." A
/// requirement is tested as the call it names would select: with the
/// operator's default in the output requested, and with what the
/// operator requires of its result.
#[test]
fn a_requirement_is_tested_as_its_call_would_select() {
    let checked = module(concat!(
        "operator window<T, const size: i64 = 3>(value: T) -> list<T, size>\n",
        "impl const fn window(value: f64) -> list<f64, 3> => [value, value, value]\n",
        "impl const fn window(value: f64) -> list<f64, 5> =>\n",
        "    [value, value, value, value, value]\n",
        // With no arrow the default says which list: three.
        "operator framed<T>(a: T) -> T\n",
        "impl const fn framed<T>(a: T) -> T requires window(T) => a\n",
        // The arrow says five.
        "operator wide<T>(a: T) -> T\n",
        "impl const fn wide<T>(a: T) -> T requires window(T) -> list<T, 5> => a\n",
        // No candidate gives four.
        "operator odd<T>(a: T) -> T\n",
        "impl const fn odd<T>(a: T) -> T requires window(T) -> list<T, 4> => a\n",
        // TYPE-14: an arrow that is optional still says which list.
        "operator maybe<T>(a: T) -> T\n",
        "impl const fn maybe<T>(a: T) -> T requires window(T) -> list<T, 4>? => a\n",
        // GEN-13: a default the call would take is of its parameter's
        // type as the types resolve it: `2` is no `str`.
        "operator choose<T, const fallback: T = 2>(value: T) -> T\n",
        "impl const fn choose(value: i64) -> i64 => value\n",
        "impl const fn choose(value: str) -> str => value\n",
        "operator chosen<T>(a: T) -> T\n",
        "impl const fn chosen<T>(a: T) -> T requires choose(T) -> T => a\n",
        // GEN-2: an abstract struct widens what an earlier operand
        // decided.
        "abstract struct Shape { id: i64 }\n",
        "struct Round : Shape { radius: f64 }\n",
        "operator same<T, const mode: i64 = 0>(left: T, right: T) -> T\n",
        "impl const fn same(left: Shape, right: Shape) -> Shape => left\n",
        "operator paired<A, B>(a: A, b: B) -> A\n",
        "impl const fn paired<A, B>(a: A, b: B) -> A requires same(A, B) => a\n",
        // The arrow is held to as well as the default: `count` gives an
        // `i64` whatever its `mode`, and so no `str`.
        "operator count<T, const mode: i64 = 0>(value: T) -> i64\n",
        "impl const fn count(value: bool) -> i64 => 1\n",
        "operator texted<T>(a: T) -> T\n",
        "impl const fn texted<T>(a: T) -> T requires count(T) -> str => a\n",
        "operator counted<T>(a: T) -> T\n",
        "impl const fn counted<T>(a: T) -> T requires count(T) -> i64 => a\n",
        "const fn uses(x: f64, text: str, round: Round, shape: Shape) {\n",
        "    let three = framed(x)\n",
        "    let five = wide(x)\n",
        "    let four = odd(x)\n",
        "    let none = maybe(x)\n",
        "    let whole = chosen(1)\n",
        "    let words = chosen(text)\n",
        "    let widened = paired(round, shape)\n",
        "    let no = texted(true)\n",
        "    let yes = counted(true)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:34:16 operator/operator.no_candidate GEN-5",
            "m.hgl:35:16 operator/operator.no_candidate GEN-5",
            "m.hgl:37:17 operator/operator.no_candidate GEN-5",
            "m.hgl:39:14 operator/operator.no_candidate GEN-5",
        ]
    );
    assert_eq!(
        locals(&checked, "uses")[4..],
        [
            "three: f64",
            "five: f64",
            "four: _",
            "none: _",
            "whole: i64",
            "words: _",
            "widened: Round",
            "no: _",
            "yes: bool",
        ]
    );
}

/// GEN-8: an operator's generic value parameter takes "the default
/// where none of them says", and so takes part in what a call requests.
/// GEN-7: a requirement is the call it names as that call asks: one
/// that gives another output than the call requests is not it.
#[test]
fn a_required_call_requests_what_its_defaults_say() {
    let checked = module(concat!(
        "operator window<T, const size: i64 = 3>(value: T) -> list<T, size>\n",
        // The place says five, and so does the requirement.
        "const fn five<T>(value: T) -> list<T, 5>\n",
        "    requires window(T) -> list<T, 5> => window(value)\n",
        // Nothing says the size: the default, three.
        "const fn three<T>(value: T) requires window(T) -> list<T, 3> {\n",
        "    let got = window(value)\n",
        "    let written = window<T, 3>(value)\n",
        "}\n",
        // The requirement is of five, and the call asks for three.
        "const fn other<T>(value: T) requires window(T) -> list<T, 5> {\n",
        "    let got = window(value)\n",
        "    let asked: list<T, 5> = window(value)\n",
        "}\n",
        // With no arrow the requirement is of the bare call, which asks
        // for the default: three, and not five.
        "const fn bare<T>(value: T) requires window(T) {\n",
        "    let got = window(value)\n",
        "    let wide = window<T, 5>(value)\n",
        "}\n",
        // The same holds where a requirement is evidence for a
        // candidate's: `framed` asks for the bare call.
        "operator framed<T>(a: T) -> T\n",
        "impl const fn framed<T>(a: T) -> T requires window(T) => a\n",
        "const fn by_three<T>(value: T) -> T requires window(T) -> list<T, 3> => framed(value)\n",
        "const fn by_bare<T>(value: T) -> T requires window(T) => framed(value)\n",
        "const fn by_five<T>(value: T) -> T requires window(T) -> list<T, 5> => framed(value)\n",
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:10:15 operator/operator.no_candidate GEN-5",
            "m.hgl:15:16 operator/operator.no_candidate GEN-5",
            "m.hgl:21:72 operator/operator.no_candidate GEN-5",
        ]
    );
    assert_eq!(
        locals(&checked, "three")[1..],
        ["got: list<T, 3>", "written: list<T, 3>"]
    );
    assert_eq!(
        locals(&checked, "other")[1..],
        ["got: _", "asked: list<T, 5>"]
    );
    assert_eq!(
        locals(&checked, "bare")[1..],
        ["got: list<T, 3>", "wide: _"]
    );
}

/// GEN-16b: a graph's requirement is tested against temporal and value
/// candidates, a node's and a value function's against value ones alone.
/// So `pass`, a graph, takes the `i64` that only a node answers, and what a
/// graph states makes known what a node's candidate asks (GEN-7b,
/// condition 6).
#[test]
fn a_graphs_requirement_takes_a_temporal_candidate() {
    let checked = module(concat!(
        "operator tick<V>(value: V) -> V\n",
        // A temporal candidate alone for an `i64`; a value one for an
        // `f64`.
        "impl fn tick(value: i64) -> i64 {\n",
        "    when { return value }\n",
        "}\n",
        "impl const fn tick(value: f64) -> f64 => value\n",
        "operator pass<T>(a: T) -> T\n",
        "impl fn pass<T>(a: T) -> T requires tick(T) -> T => tick(a)\n",
        "fn uses(n: i64, x: f64) -> f64 {\n",
        "    let whole = pass(n)\n",
        "    return pass(x)\n",
        "}\n",
        "operator held<T>(a: T) -> T\n",
        "impl fn held<T>(a: T) -> T requires tick(T) -> T {\n",
        "    when { return tick(a) }\n",
        "}\n",
        "fn stated<T>(a: T) -> T requires tick(T) -> T => held(a)\n",
        "fn unstated<T>(a: T) -> T => held(a)\n",
    ));
    assert_eq!(
        checked.judged(),
        ["m.hgl:18:30 operator/operator.no_candidate GEN-5"]
    );
}

/// GEN-16b, GEN-10e, TYPE-12 (#5146). Both a reflected field and an
/// explicit atomic operand ask for a const candidate taking the payload.
#[test]
fn an_atomic_operand_requires_a_value_candidate_for_its_payload() {
    for (kind, admitted) in [("const fn", true), ("fn", false)] {
        for (guard, input) in [
            (
                "each T in field_types(S) { matches_items(T, T) -> bool }",
                "Row",
            ),
            ("matches_items(atomic<S>, atomic<S>) -> bool", "list<i64>"),
        ] {
            let checked = module(&format!(
                "struct Row {{ items: atomic<list<i64>> }}
operator matches_items<T>(lhs: T, rhs: T) -> bool
impl {kind} matches_items<T>(lhs: list<T>, rhs: list<T>) -> bool => true
operator matches_row<S>(lhs: S, rhs: S) -> bool
impl const fn matches_row<S>(lhs: S, rhs: S) -> bool
    requires {guard} => true
const fn check_row(row: {input}) -> bool => matches_row(row, row)
"
            ));
            checked.assert_operator_admission(admitted);
        }
    }
}

/// GEN-16b, TYPE-12 (#5146). A graph can select a temporal candidate
/// for an atomic endpoint, but cannot give that candidate its payload.
#[test]
fn a_temporal_candidate_takes_the_atomic_endpoint_whole() {
    for (input, admitted) in [("atomic<list<i64>>", true), ("list<i64>", false)] {
        let checked = module(&format!(
            "operator depth<T>(items: T) -> i64
impl fn depth(items: {input}) -> i64 {{ when {{ return 1 }} }}
operator watch<T>(items: T) -> i64
impl fn watch<T>(items: T) -> i64 requires depth(T) -> i64 => 1
fn observe(items: atomic<list<i64>>) -> i64 => watch(items)
"
        ));
        checked.assert_operator_admission(admitted);
    }
}

/// GEN-16b, GEN-8: taking the operator default requests the result V.
/// In the graph body and at admission the endpoint decides V whole.
#[test]
fn a_graphs_stated_default_preserves_the_atomic_result() {
    let checked = module(
        "operator echo<V, const mode: i64 = 0>(x: V) -> V
impl fn echo(x: atomic<list<i64>>) -> atomic<list<i64>> => x
fn forward<T>(x: atomic<list<T>>) -> atomic<list<T>>
    requires echo(atomic<list<T>>) => echo(x)
fn wired(x: atomic<list<i64>>) -> atomic<list<i64>> => forward(x)
",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        selected_in_instances(&checked, "forward"),
        ["temporal echo<>(atomic<list<i64>>)"]
    );
}

/// GEN-16b, condition 5: an anonymous value function of a graph takes a value
/// candidate, whichever kind answers the graph's requirement. An `i64` has
/// both, an `f64` a temporal one alone.
#[test]
fn a_value_function_in_a_graph_takes_a_value_candidate() {
    let checked = module(concat!(
        "operator tick<V>(value: V) -> V\n",
        "impl fn tick(value: i64) -> i64 { when { return value } }\n",
        "impl const fn tick(value: i64) -> i64 => value\n",
        "impl fn tick(value: f64) -> f64 { when { return value } }\n",
        "const fn apply<T>(f: const fn(T) -> T, x: T) -> T => f(x)\n",
        "fn inside<T>(x: T) -> T requires tick(T) -> T => apply(fn(v: T) => tick(v), x)\n",
        "fn outside<T>(x: T) -> T requires tick(T) -> T => tick(x)\n",
        "fn whole(n: i64) -> i64 => inside(n)\n",
        "fn wired(n: i64) -> i64 => outside(n)\n",
        "fn real(x: f64) -> f64 => inside(x)\n",
        "fn wired_real(x: f64) -> f64 => outside(x)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:11:27 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
    assert_eq!(
        selected_in_instances(&checked, "inside"),
        ["value tick<>(i64)"]
    );
    assert_eq!(
        selected_in_instances(&checked, "outside"),
        ["temporal tick<>(i64)", "temporal tick<>(f64)"]
    );
}

/// GEN-7b, condition 5: a call that gives an option the operator itself
/// declares, a generic value parameter or a configuration one, selects its
/// candidate with it in each instance, and not the one that answers the
/// requirement that leaves it out. GEN-16i, condition 2: it is warned of,
/// whatever else a membership lists, and not where one makes it known.
#[test]
fn an_option_of_the_operator_selects_in_each_instance() {
    let checked = module(concat!(
        "enum Mode { fast, slow }\n",
        "operator paced<T, const mode: Mode = .fast>(value: T) -> T\n",
        "impl const fn paced<const mode: Mode>(value: i64) -> i64 requires mode == .fast => value\n",
        "impl const fn paced<const mode: Mode>(value: i64) -> i64 requires mode == .slow => value\n",
        "impl const fn paced<const mode: Mode>(value: f64) -> f64 requires mode == .fast => value\n",
        "const fn named<T>(value: T) -> T requires paced(T) -> T => paced{mode: .slow}(value)\n",
        "const fn placed<T>(value: T) -> T requires paced(T) -> T => paced<T, .slow>(value)\n",
        "const fn exact<T>(value: T) -> T requires paced{mode: .slow}(T) -> T => paced{mode: .slow}(value)\n",
        "const fn beside<T, U>(value: T, u: U) -> T requires paced(T) -> T && U in {i64, str} => paced{mode: .slow}(value)\n",
        "const fn listed<T>(value: T) -> T requires paced(T) -> T && T in {i64} => paced{mode: .slow}(value)\n",
        "const fn plain<T>(value: T) -> T requires paced(T) -> T => paced(value)\n",
        "const fn uses() -> i64 => named(1) + placed(1) + exact(1) + beside(1, 2) + listed(1) + plain(1)\n",
        "const fn lacks() -> f64 => named(1.5)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:60 warning/requires.incomplete GEN-16i",
            "m.hgl:8:61 warning/requires.incomplete GEN-16i",
            "m.hgl:10:89 warning/requires.incomplete GEN-16i",
            "m.hgl:14:28 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report
    );
    for (function, mode) in [
        ("named", "slow"),
        ("placed", "slow"),
        ("exact", "slow"),
        ("beside", "slow"),
        ("listed", "slow"),
        ("plain", "fast"),
    ] {
        assert_eq!(
            selected_in_instances(&checked, function),
            [format!("value paced<Mode.{mode}>(i64)")],
            "{function}"
        );
    }
}

/// GEN-7: a generic body's call of a candidate that requires an
/// operation of its parameter is admitted where the body's own
/// requirements state that operation, and rejected where they do not.
/// GEN-15: "negation binds before conjunction".
#[test]
fn a_requirement_is_met_by_the_callers_own() {
    let checked = module(concat!(
        "operator total<T>(a: T, b: T) -> T\n",
        "impl const fn total<T>(a: T, b: T) -> T requires add_(T, T) -> T => add_(a, b)\n",
        "const fn stated<T>(a: T) -> T requires add_(T, T) -> T => total(a, a)\n",
        "const fn unstated<T>(a: T) -> T => total(a, a)\n",
        // OPS-12 splits equality between complementary `compare_`
        // conditions, so the caller states `eq_` itself (GEN-7).
        "operator alike<T>(a: T, b: T) -> bool\n",
        "impl const fn alike<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool => a == b\n",
        "const fn compared<T>(a: T, b: T) -> bool\n",
        "    requires eq_(T, T) -> bool => alike(a, b)\n",
        // Two candidates told apart by a requirement and its negation.
        "operator describe<T>(a: T) -> str\n",
        "impl const fn describe<T>(a: T) -> str requires add_(T, T) -> T => \"added\"\n",
        "impl const fn describe<T>(a: T) -> str requires !add_(T, T) -> T => \"kept\"\n",
        "const fn uses(n: i64, flag: bool) {\n",
        "    let added = describe(n)\n",
        "    let kept = describe(flag)\n",
        "}\n",
    ));
    assert_eq!(
        checked.judged(),
        ["m.hgl:5:36 operator/operator.no_candidate GEN-5"]
    );
    assert_eq!(callees(&checked, "stated"), ["none"]);
    assert_eq!(callees(&checked, "compared"), ["none"]);
    assert_eq!(callees(&checked, "uses"), ["candidate", "candidate"]);
}

/// FN-18 and GEN-16: a named requirement supplies the ordinary operands;
/// a brace entry is type-checked in its own configuration slot.
#[test]
fn a_required_operator_accepts_well_typed_configuration() {
    let checked = module(concat!(
        "operator pick<T>{fallback: T? = null}(value: T) -> i64\n",
        "impl const fn pick{fallback: i64?}(value: i64) -> i64 => value\n",
        "impl const fn pick{fallback: bool?}(value: bool) -> i64 => 0\n",
        "const fn configured<T>(value: T) -> i64 requires pick(T) -> i64 =>\n",
        "    pick{fallback: value}(value)\n",
        "const fn bad<T>(value: T) -> i64 requires pick(T) -> i64 =>\n",
        "    pick{fallback: 1}(value)\n",
        "const fn one() -> i64 => configured(1)\n",
        "const fn zero() -> i64 => configured(true)\n",
    ));
    assert_eq!(
        checked.judged(),
        ["m.hgl:8:20 type/type.mismatch EXPR-5"],
        "{}",
        checked.report
    );
    // GEN-7b, condition 5: each instance selects with the option.
    assert_eq!(
        selected_in_instances(&checked, "configured"),
        ["value pick<>(i64?, i64)", "value pick<>(bool?, bool)"]
    );
}

/// GEN-16h: a requirement that names a configuration option says that the
/// operator takes it so, whatever type the operator's own parameter has for
/// every `T`. A membership of the parameter says it too (GEN-7b).
#[test]
fn a_named_configuration_option_is_held_to_its_requirement() {
    let checked = module(concat!(
        "operator pick<T>{fallback: T? = null, exact: bool = false}(value: T) -> i64\n",
        "impl const fn pick{fallback: i64?, exact: bool}(value: i64) -> i64 => value\n",
        "const fn named<T>(value: T) -> i64 requires pick{fallback: i64}(T) -> i64 =>\n",
        "    pick{fallback: 1}(value)\n",
        "const fn listed<T>(value: T) -> i64 requires pick(T) -> i64 && T in {i64} =>\n",
        "    pick{fallback: 1}(value)\n",
        // One option is named, and the other is not and does not fit.
        "const fn partly<T>(value: T) -> i64 requires pick{fallback: i64}(T) -> i64 =>\n",
        "    pick{fallback: 1, exact: 2}(value)\n",
        "const fn unnamed<T>(value: T) -> i64 requires pick{exact: bool}(T) -> i64 =>\n",
        "    pick{fallback: 1}(value)\n",
        "const fn uses() -> i64 => named(1) + listed(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:30 type/type.mismatch EXPR-5",
            "m.hgl:11:20 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
    for function in ["named", "listed"] {
        assert_eq!(
            selected_in_instances(&checked, function),
            ["value pick<>(i64?, bool, i64)"]
        );
    }
    // A candidate's own configuration type, where the operator's is generic.
    let checked = module(concat!(
        "operator pick<T, F>{fallback: F = false}(value: T) -> i64\n",
        "impl const fn pick{fallback: i64}(value: bool) -> i64 => fallback\n",
        "const fn forward<T>(value: T) -> i64 requires pick{fallback: i64}(T) -> i64 =>\n",
        "    pick{fallback: 7}(value)\n",
        "const fn uses() -> i64 => forward(true)\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    assert_eq!(
        selected_in_instances(&checked, "forward"),
        ["value pick<>(i64, bool)"]
    );
}

/// GEN-7, FN-3: "Any body calls an operator; in a runtime body or a
/// value function the call selects a value candidate." A node's hook
/// and a graph's body are checked under their declaration's
/// requirements as a value function's is. FN-6: in a graph the
/// operation is lifted where it is given a connection.
#[test]
fn a_node_and_a_graph_are_checked_under_their_requirements() {
    let checked = module(concat!(
        "fn node_sum<T>(lhs: T, rhs: T) -> T requires add_(T, T) -> T {\n",
        "    when { return add_(lhs, rhs) }\n",
        "}\n",
        "fn graph_sum<T>(lhs: T, rhs: T) -> T requires add_(T, T) -> T {\n",
        "    let sum = lhs + rhs\n",
        "    return sum\n",
        "}\n",
        "fn graph_bare<T>(lhs: T, rhs: T) -> T => add_(lhs, rhs)\n",
        // FN-3: a connection given to a `const` parameter of the
        // operation required is rejected, as at any call.
        "operator freeze<T>(const value: T) -> T\n",
        "fn frozen<T>(x: T) -> T requires freeze(T) -> T => freeze(x)\n",
        // Given no connection, what a required operation gives may be
        // a connection or a value: a temporal candidate or a value one
        // (GEN-5). It is not settled here, and is not judged where a
        // constant is required.
        "operator source<O>() -> O\n",
        "operator width<V>(of: V) -> i64\n",
        "fn sized(value: f64, const size: i64) -> f64 => value\n",
        "fn sourced<T>(price: f64, const sample: T) -> f64\n",
        "    requires source() -> T && width(T) -> i64 {\n",
        "    let made = source()\n",
        "    let wide = width(sample)\n",
        "    return sized(price, wide)\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:42 operator/operator.no_candidate GEN-5",
            "m.hgl:11:59 phase/connection.as_constant FN-3",
        ]
    );
    let unsettled: Vec<(&str, ValueCategory)> = body(&checked, "sourced").locals[2..]
        .iter()
        .map(|local| (local.name.as_str(), local.category))
        .collect();
    assert_eq!(
        unsettled,
        [
            ("made", ValueCategory::Unsettled),
            ("wide", ValueCategory::Unsettled),
        ]
    );
    assert_eq!(callees(&checked, "node_sum"), ["add_"]);
    assert_eq!(callees(&checked, "graph_sum"), ["add_"]);
    let sum = &body(&checked, "graph_sum").locals[2];
    assert_eq!(
        (sum.name.as_str(), sum.category),
        ("sum", ValueCategory::Connection)
    );
}

/// GEN-16: "a named operator requirement tests callability with the
/// supplied types ... it is tested against the operator's value
/// candidates, and holds where one most-specific value candidate takes
/// the types supplied (GEN-5)". A call of a declaration records that
/// candidate for each requirement the declaration states, so that what
/// its body requires is known for that call. GEN-15: requirements
/// joined by `&&` all hold, and each has its answer, in the order
/// written.
#[test]
fn a_call_records_what_answers_each_requirement() {
    let checked = module(concat!(
        "operator fuse<L, R, O>(lhs: L, rhs: R) -> O\n",
        "impl const fn fuse(lhs: i64, rhs: i64) -> i64 => lhs\n",
        "impl const fn fuse(lhs: str, rhs: str) -> str => lhs\n",
        "const fn twice<T>(value: T) -> T requires fuse(T, T) -> T => fuse(value, value)\n",
        "const fn whole() -> i64 => twice(1)\n",
        "const fn text() -> str => twice(\"a\")\n",
        // Two requirements, and the body's calls of each.
        "const fn both<T>(value: T) -> T requires neg_(T) -> T && (fuse(T, T) -> T) =>\n",
        "    fuse(neg_(value), value)\n",
        "const fn uses() -> i64 => both(1)\n",
        // A function that states none has none answered.
        "const fn plain(value: i64) -> i64 => value\n",
        "const fn calls() -> i64 => plain(1)\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(answers(&checked, "twice"), ["requirement 0"]);
    assert_eq!(answers(&checked, "whole"), ["fuse(i64, i64)"]);
    assert_eq!(answers(&checked, "text"), ["fuse(str, str)"]);
    // The call of `fuse` is met before its argument's call of `neg_`.
    assert_eq!(
        answers(&checked, "both"),
        ["requirement 1", "requirement 0"]
    );
    assert_eq!(answers(&checked, "uses"), ["neg_(i64), fuse(i64, i64)"]);
    assert_eq!(answers(&checked, "calls"), [""]);
}

/// GEN-16 and ERR-15: named requirements test the supplied whole types.
/// A result or nullable payload is not read to prove `compare_`, whether
/// the type is direct, in a container, or projected by `field_types`.
#[test]
fn named_requirements_keep_result_and_nullable_operands_whole() {
    let checked = module(concat!(
        "struct Box<T> { value: T }\n",
        "struct WithRes { value: result<i64, error> }\n",
        "struct WithNull { value: i64? }\n",
        "struct WithInt { value: i64 }\n",
        "operator direct_cmp<T>(a: T, b: T) -> str\n",
        "impl const fn direct_cmp<T>(a: T, b: T) -> str\n",
        "    requires compare_(T, T) -> CmpResult => \"positive\"\n",
        "impl const fn direct_cmp<T>(a: T, b: T) -> str\n",
        "    requires !compare_(T, T) => \"negative\"\n",
        "operator box_cmp<T>(a: Box<T>, b: Box<T>) -> str\n",
        "impl const fn box_cmp<T>(a: Box<T>, b: Box<T>) -> str\n",
        "    requires compare_(T, T) -> CmpResult => \"positive\"\n",
        "impl const fn box_cmp<T>(a: Box<T>, b: Box<T>) -> str\n",
        "    requires !compare_(T, T) => \"negative\"\n",
        "operator fields_cmp<S>(a: S, b: S) -> str\n",
        "impl const fn fields_cmp<S>(a: S, b: S) -> str\n",
        "    requires S in struct && each F in field_types(S) {\n",
        "        compare_(F, F) -> CmpResult\n",
        "    } => \"positive\"\n",
        "impl const fn fields_cmp<S>(a: S, b: S) -> str\n",
        "    requires S in struct && each F in field_types(S) {\n",
        "        !compare_(F, F) -> CmpResult\n",
        "    } => \"negative\"\n",
        "const fn no_compare<T>(a: T, b: T) -> bool requires !compare_(T, T) => true\n",
        "const fn whole_result(a: result<i64, error>, b: result<i64, error>) {\n",
        "    let equal = a == b\n",
        "    let unequal = a != b\n",
        "}\n",
        "const fn whole_nullable(a: i64?, b: i64?) {\n",
        "    let equal = a == b\n",
        "    let unequal = a != b\n",
        "}\n",
        "const fn direct_result(a: result<i64, error>, b: result<i64, error>) -> str => direct_cmp(a, b)\n",
        "const fn direct_nullable(a: i64?, b: i64?) -> str => direct_cmp(a, b)\n",
        "const fn direct_integer(a: i64, b: i64) -> str => direct_cmp(a, b)\n",
        "const fn box_result(a: result<i64, error>, b: result<i64, error>) -> str =>\n",
        "    box_cmp(Box(value: a), Box(value: b))\n",
        "const fn box_nullable(a: i64?, b: i64?) -> str =>\n",
        "    box_cmp(Box(value: a), Box(value: b))\n",
        "const fn box_integer(a: i64, b: i64) -> str =>\n",
        "    box_cmp(Box(value: a), Box(value: b))\n",
        "const fn fields_result(a: result<i64, error>, b: result<i64, error>) -> str =>\n",
        "    fields_cmp(WithRes(value: a), WithRes(value: b))\n",
        "const fn fields_nullable(a: i64?, b: i64?) -> str =>\n",
        "    fields_cmp(WithNull(value: a), WithNull(value: b))\n",
        "const fn fields_integer(a: i64, b: i64) -> str =>\n",
        "    fields_cmp(WithInt(value: a), WithInt(value: b))\n",
        "const fn function_result(a: result<i64, error>, b: result<i64, error>) -> bool =>\n",
        "    no_compare(a, b)\n",
        "const fn function_nullable(a: i64?, b: i64?) -> bool => no_compare(a, b)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for name in [
        "direct_result",
        "direct_nullable",
        "box_result",
        "box_nullable",
        "fields_result",
        "fields_nullable",
    ] {
        let selected = selected_sources(&checked, name);
        assert_eq!(selected.len(), 1, "{name}");
        assert!(selected[0].contains("\"negative\""), "{name}");
    }
    for name in ["direct_integer", "box_integer", "fields_integer"] {
        let selected = selected_sources(&checked, name);
        assert_eq!(selected.len(), 1, "{name}");
        assert!(selected[0].contains("\"positive\""), "{name}");
    }
}

/// A positive requirement of a generic function is unanswered for whole
/// result and nullable operands; its answer must not select a payload call.
#[test]
fn a_function_comparison_requirement_does_not_read_operands() {
    let checked = module(concat!(
        "const fn has_compare<T>(a: T, b: T) -> bool\n",
        "    requires compare_(T, T) -> CmpResult => true\n",
        "const fn bad_result(a: result<i64, error>, b: result<i64, error>) -> bool =>\n",
        "    has_compare(a, b)\n",
        "const fn bad_nullable(a: i64?, b: i64?) -> bool => has_compare(a, b)\n",
    ));
    assert_eq!(
        checked
            .judging()
            .map(|finding| finding.code.as_str())
            .collect::<Vec<_>>(),
        ["constraint/requires.unmet", "constraint/requires.unmet"],
        "{}",
        checked.report
    );
    assert_eq!(answers(&checked, "bad_result"), ["unread"]);
    assert_eq!(answers(&checked, "bad_nullable"), ["unread"]);
}

/// OPS-12 and GEN-7: a stated `compare_` supplies the Boolean comparison
/// defaults. Its result arrow also answers an unarrowed callability query,
/// including under the negation of the guarded native fallback (GEN-16).
#[test]
fn a_stated_comparison_requirement_admits_boolean_comparisons() {
    let checked = module(concat!(
        "const fn core_eq<T>(a: T, b: T) -> bool\n",
        "    requires compare_(T, T) -> CmpResult => a == b\n",
        "const fn core_ne<T>(a: T, b: T) -> bool\n",
        "    requires compare_(T, T) -> CmpResult => a != b\n",
        "const fn core_eq_no_arrow<T>(a: T, b: T) -> bool\n",
        "    requires compare_(T, T) => a == b\n",
        "operator my_cmp<L, R>(left: L, right: R) -> CmpResult\n",
        "operator my_eq<T>(a: T, b: T) -> str\n",
        "impl const fn my_eq<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => \"positive\"\n",
        "impl const fn my_eq<T>(a: T, b: T) -> str\n",
        "    requires !my_cmp(T, T) => \"negative\"\n",
        "operator my_ne<T>(a: T, b: T) -> str\n",
        "impl const fn my_ne<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => \"positive\"\n",
        "operator my_lt<T>(a: T, b: T) -> str\n",
        "impl const fn my_lt<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => \"positive\"\n",
        "operator my_le<T>(a: T, b: T) -> str\n",
        "impl const fn my_le<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => \"positive\"\n",
        "operator my_gt<T>(a: T, b: T) -> str\n",
        "impl const fn my_gt<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => \"positive\"\n",
        "operator my_ge<T>(a: T, b: T) -> str\n",
        "impl const fn my_ge<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => \"positive\"\n",
        "const fn use_my_eq<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => my_eq(a, b)\n",
        "const fn use_my_ne<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => my_ne(a, b)\n",
        "const fn use_my_lt<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => my_lt(a, b)\n",
        "const fn use_my_le<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => my_le(a, b)\n",
        "const fn use_my_gt<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => my_gt(a, b)\n",
        "const fn use_my_ge<T>(a: T, b: T) -> str\n",
        "    requires my_cmp(T, T) -> CmpResult => my_ge(a, b)\n",
    ));
    assert_eq!(checked.judged(), NONE, "{}", checked.report);
}

/// ERR-12, ERR-15 and GEN-16: a required call cannot materialize implicit
/// reads, so concrete and generic candidates alike take requirement operands
/// whole. A custom error type also keeps ERR-5's propagation check. The probe
/// is the test's own operator, with one candidate for the struct (#1136).
#[test]
fn concrete_requirement_probes_do_not_read_operands() {
    let checked = module(concat!(
        "struct OnlyInt { v: i64 }\n",
        "operator label<T>(value: T) -> str\n",
        "impl const fn label(value: OnlyInt) -> str => \"int\"\n",
        "const fn stringify<T>(x: T) -> str requires label(T) -> str => label(x)\n",
        "const fn nullable(x: OnlyInt?) -> str => stringify(x)\n",
        "const fn fallible(x: result<OnlyInt, error>) -> str => stringify(x)\n",
        "const fn custom_error(x: result<OnlyInt, str>) -> str => stringify(x)\n",
    ));
    assert_eq!(
        checked
            .findings
            .iter()
            .map(|finding| finding.code.as_str())
            .collect::<Vec<_>>(),
        [
            "constraint/requires.unmet",
            "constraint/requires.unmet",
            "constraint/requires.unmet",
        ],
        "{}",
        checked.report
    );
}

/// OPS-12 and GEN-16: concrete and generic `compare_` candidates alike do
/// not read requirement operands. Whole nullable/result equality still uses
/// the native structural fallback, including mixed numbers and custom errors.
#[test]
fn concrete_comparison_requirements_keep_operands_whole() {
    let checked = module(concat!(
        "struct Grade { score: i64 }\n",
        "impl const fn compare_(lhs: Grade, rhs: Grade) -> CmpResult => CmpResult.equivalent\n",
        "const fn no_cmp<T>(a: T, b: T) -> bool requires !compare_(T, T) => true\n",
        "const fn no_cmp_pair<L, R>(a: L, b: R) -> bool requires !compare_(L, R) => true\n",
        "const fn bytes_whole(a: bytes?, b: bytes?) -> tuple<bool, bool> => (a == b, a != b)\n",
        "const fn bytes_result_whole(a: result<bytes, error>, b: result<bytes, error>) -> tuple<bool, bool> => (a == b, a != b)\n",
        "const fn tenor_result_whole(a: result<tenor, error>, b: result<tenor, error>) -> tuple<bool, bool> => (a == b, a != b)\n",
        "const fn grade_whole(a: Grade?, b: Grade?) -> tuple<bool, bool> => (a == b, a != b)\n",
        "const fn grade_result_whole(a: result<Grade, error>, b: result<Grade, error>) -> tuple<bool, bool> => (a == b, a != b)\n",
        "const fn custom_whole(a: result<Grade, str>, b: result<Grade, str>) -> tuple<bool, bool> => (a == b, a != b)\n",
        "const fn numeric_whole(a: i64?, b: f64?) -> tuple<bool, bool> => (a == b, a != b)\n",
        "const fn numeric_result_whole(a: result<i64, error>, b: result<f64, error>) -> tuple<bool, bool> => (a == b, a != b)\n",
        "const fn no_concrete_compare(\n",
        "    bytes_result: result<bytes, error>, grade_result: result<Grade, error>,\n",
        "    octets: bytes?, grade: Grade?, integer: i64?, float: f64?,\n",
        ") -> bool => no_cmp(octets, octets) && no_cmp(bytes_result, bytes_result)\n",
        "    && no_cmp(grade, grade) && no_cmp(grade_result, grade_result)\n",
        "    && no_cmp_pair(integer, float)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let names = [
        "bytes_whole",
        "bytes_result_whole",
        "tenor_result_whole",
        "grade_whole",
        "grade_result_whole",
        "custom_whole",
        "numeric_whole",
        "numeric_result_whole",
    ];
    for name in names {
        let mut equality = 0;
        hgl_analyser::hir::walk_statements(&body(&checked, name).statements, &mut |value| {
            match &value.kind {
                ExprKind::Binary {
                    operator: BinaryOperator::Equal,
                    ..
                } => equality += 1,
                ExprKind::Call {
                    callee:
                        Callee::Candidate {
                            operator,
                            module,
                            declaration,
                            ..
                        },
                    ..
                } if checked.program.modules[operator.0].declarations[operator.1].name == "eq_" => {
                    let selected = &checked.program.modules[*module].declarations[*declaration];
                    let selected_text = checked
                        .program
                        .source(selected.at.file)
                        .expect("analysed file has source text")
                        .slice(selected.span());
                    assert!(
                        selected_text.starts_with("native impl"),
                        "whole equality must select the native fallback: {selected_text}",
                    );
                    equality += 1;
                }
                _ => {}
            }
        });
        assert_eq!(equality, 1, "{name}");
    }
}

/// ERR-5: ordering a result with a custom error still reports the required
/// propagation type, even where a concrete comparison candidate exists.
#[test]
fn concrete_comparisons_keep_custom_result_error_checks() {
    for ty in ["bytes", "i64"] {
        let checked = module(&format!(
            "const fn bad(a: result<{ty}, str>, b: result<{ty}, str>) -> bool => a < b\n"
        ));
        assert!(checked.rejected);
        assert!(
            checked
                .findings
                .iter()
                .all(|finding| finding.code == "type/result.propagation_type"),
            "{}",
            checked.report
        );
    }
}

/// GEN-7: "A generic body is checked under its stated requirements".
/// Where a call's types name a generic parameter of the declaration it
/// is written in, what that declaration states is the answer: which
/// candidate that is, is known where the declaration is called in turn.
/// A candidate that takes any one type answers for a parameter with
/// nothing stated.
#[test]
fn a_call_in_a_generic_body_is_answered_by_what_the_body_states() {
    let checked = module(concat!(
        "operator fuse<L, R, O>(lhs: L, rhs: R) -> O\n",
        "impl const fn fuse(lhs: i64, rhs: i64) -> i64 => lhs\n",
        "const fn twice<T>(value: T) -> T requires fuse(T, T) -> T => fuse(value, value)\n",
        "const fn outer<U>(value: U) -> U requires neg_(U) -> U && fuse(U, U) -> U =>\n",
        "    twice(value)\n",
        "const fn top() -> i64 => outer(2)\n",
        // Nothing stated, and a candidate for any one type.
        "operator show<T>(value: T) -> str\n",
        "impl const fn show<T>(value: T) -> str => \"\"\n",
        "const fn shown<T>(value: T) -> str requires show(T) -> str => show(value)\n",
        "const fn whatever<U>(value: U) -> str => shown(value)\n",
    ));
    assert_eq!(checked.judged(), NONE);
    assert_eq!(answers(&checked, "outer"), ["stated 1"]);
    assert_eq!(answers(&checked, "top"), ["neg_(i64), fuse(i64, i64)"]);
    assert_eq!(answers(&checked, "whatever"), ["show(T)"]);
}

/// GEN-16: the candidate that answers may state a requirement of its
/// own, which is answered with it: a `fuse` of two lists is the
/// candidate for lists, with the `fuse` of their elements.
#[test]
fn a_candidate_that_answers_has_its_own_requirements_answered() {
    let checked = module(concat!(
        "operator fuse<L, R, O>(lhs: L, rhs: R) -> O\n",
        "impl const fn fuse(lhs: i64, rhs: i64) -> i64 => lhs\n",
        "impl const fn fuse<T>(lhs: list<T>, rhs: list<T>) -> list<T>\n",
        "    requires fuse(T, T) -> T => lhs\n",
        "const fn twice<T>(value: T) -> T requires fuse(T, T) -> T => fuse(value, value)\n",
        "const fn lists() -> list<i64> => twice([1])\n",
        "const fn nested() -> list<list<i64>> => twice([[1]])\n",
        // A call of the operator itself selects the candidate, and
        // records what answers that candidate's requirement.
        "const fn direct(a: list<i64>) -> list<i64> => fuse(a, a)\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        answers(&checked, "lists"),
        ["fuse(list<T>, list<T>) [fuse(i64, i64)]"]
    );
    assert_eq!(
        answers(&checked, "nested"),
        ["fuse(list<T>, list<T>) [fuse(list<T>, list<T>) [fuse(i64, i64)]]"]
    );
    assert_eq!(answers(&checked, "direct"), ["fuse(i64, i64)"]);
}

/// GEN-16: "A requirement names a value operation, whatever declares
/// it ... So what a graph requires is what a node or a value function
/// it calls may require." Core's OPS-9: the temporal candidate of `+`
/// under `{invalid: .identity}` requires a value `add_(T, T) -> T`. A
/// graph that states the same answers it, and a call of that graph
/// selects the value candidate.
#[test]
fn a_graph_answers_a_temporal_candidates_requirement() {
    let checked = module(concat!(
        "fn identity_sum<T>(lhs: T, rhs: T) -> T\n",
        "    requires add_(T, T) -> T => lhs +{invalid: .identity} rhs\n",
        "fn wired(a: f64, b: f64) -> f64 => identity_sum(a, b)\n",
        "fn texts(a: str, b: str) -> str => identity_sum(a, b)\n",
    ));
    assert_eq!(checked.judged(), NONE);
    assert_eq!(answers(&checked, "identity_sum"), ["none"]);
    // TYPE-9: `atomic<f64>` normalizes to `f64` before matching, and a `str`'s
    // to `str`. So core's candidates for an `atomic` take both, and are more
    // specific than those that take a bare variable (GEN-12). The one of a
    // literal's type is asked of the `f64`.
    for (caller, expected, selected) in [
        (
            "wired",
            "add_(f64, f64)",
            "literal_operand(f64), sum_unless_null(T, T) [add_(f64, f64)]",
        ),
        (
            "texts",
            "add_(str, str)",
            "same_operand(T), same_operand(T), sum_unless_null(T, T) [add_(str, str)]",
        ),
    ] {
        let Some(Stmt::Return {
            value: Some(value), ..
        }) = body(&checked, caller).statements.last()
        else {
            panic!("a return with a call");
        };
        let ExprKind::Call {
            callee:
                Callee::Function {
                    module,
                    declaration,
                    generics,
                    requirements,
                    ..
                },
            ..
        } = &value.kind
        else {
            panic!("a call of identity_sum");
        };
        assert_eq!(answers(&checked, caller), [expected]);
        let (_, instance) = crate::common::instance(
            &checked.program,
            (*module, *declaration),
            generics,
            requirements,
            hgl_analyser::InstanceInputs::default(),
        )
        .expect("identity_sum has a body");
        assert_eq!(answers_in(&checked, &instance), [selected]);
    }
}

/// GEN-7c, condition 6, GEN-7r: what a callee, a function or a struct, asks
/// of an operator is judged in each instance, whatever the body's
/// membership or equality lists (#2316, #2785). A listed type that every
/// call rejects is warned of, under a negated requirement too (GEN-16i).
#[test]
fn a_listed_type_answers_a_callees_operator_requirement() {
    let checked = module(concat!(
        "const fn twice<T>(a: T) -> T requires add_(T, T) -> T => a + a\n",
        "struct Sum<T> requires add_(T, T) -> T { v: T }\n",
        "operator mark<T>(v: T) -> i64\n",
        "impl const fn mark(v: i64) -> i64 => 1\n",
        "impl const fn mark(v: str) -> i64 => 2\n",
        "const fn marked<T>(a: T) -> i64 requires mark(T) -> i64 => mark(a)\n",
        "const fn unadded<T>(a: T) -> i64 requires !(add_(T, T) -> T) => 1\n",
        "const fn member<T>(a: T) -> T requires T in {i64, f64} => twice(a)\n",
        "const fn equal<T>(a: T) -> T requires T == i64 => twice(a)\n",
        "const fn through<T>(a: T) -> T requires T in {i64, f64} => member(a)\n",
        "const fn own<T>(a: T) -> i64 requires T in {i64, str} => marked(a)\n",
        "const fn held<T>(a: T) -> T requires T in {i64, f64} => Sum<T>(v: a).v\n",
        "fn wired<T>(a: T) -> T requires T in {i64, f64} => twice(a)\n",
        "const fn used() -> i64 => through(2) + equal(2) + own(\"a\") + held(1)\n",
        // Line 16: each is accepted, and a listed type that every call
        // rejects is warned of (GEN-7c, condition 6, GEN-16i).
        "const fn lacks<T>(a: T) -> T requires T in {i64, bool} => twice(a)\n",
        "const fn bare<T>(a: T) -> T => Sum<T>(v: a).v\n",
        "const fn negated<T>(a: T) -> i64 requires T in {i64, f64} => unadded(a)\n",
        // A body that states the negation meets it.
        "const fn states<T>(a: T) -> i64 requires eq_(T, T) -> bool && !(add_(T, T) -> T) => unadded(a)\n",
        "const fn stating() -> i64 => states(true)\n",
        // Line 21: the instance rejects (GEN-7r).
        "const fn no_sum() -> bool => bare(true)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:16:50 warning/requires.excluded GEN-16i",
            "m.hgl:18:49 warning/requires.excluded GEN-16i",
            "m.hgl:18:54 warning/requires.excluded GEN-16i",
            "m.hgl:19:42 warning/requires.unused GEN-16i",
            "m.hgl:21:30 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7b, GEN-16: a candidate that requires a type to lack an operator
/// takes no type the body says nothing of (#2364), by value and in a graph.
/// A listed type that lacks it, a stated call and the stated negation each
/// admit it, and so does a second candidate that takes every type.
#[test]
fn a_candidates_negated_requirement_is_not_known_of_an_open_type() {
    let checked = module(concat!(
        "operator k<T>(v: T) -> i64\n",
        "impl const fn k<T>(v: T) -> i64 requires !(add_(T, T) -> T) => 2\n",
        "operator g<T>(v: T) -> i64\n",
        "impl fn g<T>(v: T) -> i64 requires !(add_(T, T) -> T) => 2\n",
        "operator w<T>(v: T) -> i64\n",
        "impl const fn w<T>(v: T) -> i64 => 1\n",
        "impl const fn w<T>(v: list<T>) -> i64 requires !(add_(T, T) -> T) => 2\n",
        "const fn listed<U>(v: U) -> i64 requires U in {bool} => k(v)\n",
        "const fn stated<U>(v: U) -> i64 requires k(U) -> i64 => k(v)\n",
        "const fn negated<U>(v: U) -> i64 requires !(add_(U, U) -> U) => k(v)\n",
        "const fn general<U>(v: list<U>) -> i64 => w(v)\n",
        "const fn used() -> i64 => listed(true) + stated(true) + negated(true) + general([1])\n",
        // Line 14: each of these rejects.
        "const fn bare<U>(v: U) -> i64 => k(v)\n",
        "fn wired<U>(v: U) -> i64 => g(v)\n",
        "const fn lacks<U>(v: U) -> i64 requires U in {bool, i64} => k(v)\n",
        // Line 17: so does one that comes to `add_` through another operator.
        "operator mark<T>(v: T) -> i64\n",
        "impl const fn mark<T>(v: T) -> i64 requires add_(T, T) -> T => 1\n",
        "operator n<T>(v: T) -> i64\n",
        "impl const fn n<T>(v: T) -> i64 requires !(mark(T) -> i64) => 2\n",
        "const fn nested<U>(v: U) -> i64 => n(v)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:34 operator/operator.no_candidate GEN-5",
            "m.hgl:15:29 operator/operator.no_candidate GEN-5",
            "m.hgl:16:61 operator/operator.no_candidate GEN-5",
            "m.hgl:21:36 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-16: a struct's named operator requirement is told
/// wherever a type that applies it is written: in a function's
/// signature, a struct's field, an operator's and a native function's
/// parameters. GEN-7: where its argument is a generic parameter of the
/// declaration that writes it, it holds where that declaration states
/// it.
#[test]
fn a_structs_operator_requirement_is_told_where_its_type_is_written() {
    let checked = module(concat!(
        "struct Summed<T> requires add_(T, T) -> T { value: T }\n",
        // Each of these holds.
        "const fn whole(held: Summed<i64>) -> i64 => 1\n",
        "const fn stated<U>(held: Summed<U>) -> i64 requires add_(U, U) -> U => 1\n",
        "struct Stated<U> requires add_(U, U) -> U { held: Summed<U> }\n",
        // Line 6: each of these does not, but for the two that name a
        // generic parameter, which an instance judges (GEN-7r, condition 3).
        "const fn flags(held: Summed<bool>) -> i64 => 1\n",
        "const fn unstated<U>(held: Summed<U>) -> i64 => 1\n",
        "struct Holder { held: Summed<bool> }\n",
        "struct Unstated<U> { held: Summed<U> }\n",
        "operator through(held: Summed<bool>) -> bool\n",
        "native const fn outside(held: Summed<bool>) -> bool\n",
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:6:22 constraint/requires.unmet GEN-3",
            "m.hgl:8:23 constraint/requires.unmet GEN-3",
            "m.hgl:10:24 constraint/requires.unmet GEN-3",
            "m.hgl:11:31 constraint/requires.unmet GEN-3",
        ]
    );
}

/// GEN-16, OPS-9: a candidate that gives a `T?` answers no requirement for
/// a type built from the body's parameter, which is never a `?`. So a body
/// that states `add_` of it adds with `.identity` (hgl_core#819, #2771).
#[test]
fn identity_arithmetic_takes_a_type_built_from_the_bodys_parameter() {
    let checked = module(concat!(
        "struct Box<T> { v: T }\n",
        "fn bare<T>(a: T, b: T) -> T\n",
        "    requires add_(T, T) -> T => a +{invalid: .identity} b\n",
        "fn total<T>(a: list<T>, b: list<T>) -> list<T>\n",
        "    requires add_(list<T>, list<T>) -> list<T> => a +{invalid: .identity} b\n",
        "fn boxed<T>(a: Box<T>, b: Box<T>) -> Box<T>\n",
        "    requires add_(Box<T>, Box<T>) -> Box<T> => a +{invalid: .identity} b\n",
    ));
    assert!(!checked.rejected, "{}", checked.report);
}

/// GEN-4, GEN-7b, GEN-16: an operator whose own `requires` is false of the
/// types asked has no candidate for them, whatever the body's parameter
/// stands for, so the negated requirement holds (#2771).
#[test]
fn an_operators_false_requires_refuses_every_candidate_of_an_open_type() {
    let checked = module(concat!(
        "operator mark<A, T>(a: A, v: T) -> i64 requires A in {i64, str}\n",
        "impl const fn mark<A, T>(a: A, v: T) -> i64 => 1\n",
        "const fn need<A, T>(a: A, v: T) -> i64 requires !(mark(A, T) -> i64) => 1\n",
        "const fn relay<U>(v: U) -> i64 => need(true, v)\n",
        "const fn lists<U>(v: list<U>) -> i64 => need(true, v)\n",
        "const fn used() -> i64 => relay(1) + lists([1])\n",
        // Line 8: the operator takes an `i64`, and its candidate every type.
        // The call that makes the instance is rejected (GEN-7r).
        "const fn taken<U>(v: U) -> i64 => need(1, v)\n",
        "const fn asked() -> i64 => taken(true)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:9:28 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-16: a struct's operator requirement that waits for a
/// candidate's own `requires` is told for each instance, and is not
/// refused where the struct is applied with the body's parameter.
#[test]
fn a_structs_requirement_that_waits_for_a_candidate_is_told_per_instance() {
    let checked = module(concat!(
        "operator shown<T>(x: T) -> str\n",
        "impl const fn shown<T>(x: T) -> str requires T == str => \"s\"\n",
        "struct Only<T> requires shown(T) -> str { v: T }\n",
        "struct Outer<T> { held: Only<T>? }\n",
        "const fn holds(held: Outer<str>?) -> i64 => 1\n",
        "const fn lacks(held: Outer<i64>?) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:7:22 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// GEN-16: "a named operator requirement tests callability with the
/// supplied types", and "a requirement supplies types, and no place". A
/// literal supplies a value, not a type, and rejects where the
/// requirement is written.
#[test]
fn a_named_requirement_operand_supplies_a_type_not_a_value() {
    let checked = module(concat!(
        "operator answer<T>(value: T) -> i64\n",
        "impl const fn answer(value: i64) -> i64 => 7\n",
        "const fn check() -> i64 requires answer(7) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:41 constraint/requirement.operand GEN-16"],
        "{}",
        checked.report
    );
    assert!(
        checked.findings[0]
            .message
            .contains("supplies types, and this is a value"),
        "{}",
        checked.report
    );
}

/// GEN-16: a set is no type where a named operator requirement supplies
/// types, and rejects where the requirement is written.
#[test]
fn a_named_requirement_operand_supplies_a_type_not_a_set() {
    let checked = module(concat!(
        "operator answer<T>(value: T) -> i64\n",
        "impl const fn answer(value: i64) -> i64 => 7\n",
        "const fn check() -> i64 requires answer({i64, str}) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:41 constraint/requirement.operand GEN-16"],
        "{}",
        checked.report
    );
    assert!(
        checked.findings[0]
            .message
            .contains("supplies types, and this is a set"),
        "{}",
        checked.report
    );
}

/// GEN-16: a named operator requirement supplies types, so a concrete
/// type, a generic type parameter, a membership over one, and a pack
/// member all stand. The set of a membership is not an operand of the
/// call, and a call that names no operator is a predicate (GEN-18).
#[test]
fn a_named_requirement_operand_of_a_type_is_accepted() {
    let checked = module(concat!(
        "operator answer<T>(value: T) -> i64\n",
        "impl const fn answer(value: i64) -> i64 => 7\n",
        "const fn check() -> i64 requires answer(i64) -> i64 => 1\n",
        "const fn generic<T>(value: T) -> i64 requires answer(T) -> i64 => 1\n",
        "const fn within<T>(value: T) -> i64 requires T in {i64, str} => 1\n",
        "operator describe<T>(value: T) -> str\n",
        "impl const fn describe(value: i64) -> str => \"i\"\n",
        "const fn keyed<...Ts, const key: str = \"item\">(value: tuple<...Ts>) -> str\n",
        "    requires describe(Ts[key]) -> str => \"k\"\n",
    ));
    assert_eq!(checked.judged(), NONE, "{}", checked.report);
}

/// GEN-16 and UNIT-10: an indexed operand built on a name that nothing
/// binds is reported where the name is read, `name.unknown`. The
/// unresolved name supplies nothing, so it is no basis for the second,
/// misleading finding that the operand is a value.
#[test]
fn an_unbound_named_requirement_operand_reports_only_the_unknown_name() {
    let checked = module(concat!(
        "const key: str = \"item\"\n",
        "operator answer<T>(value: T) -> i64\n",
        "impl const fn answer(value: i64) -> i64 => 7\n",
        "const fn check() -> i64 requires answer(Nope[key]) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:41 name/name.unknown UNIT-10"],
        "{}",
        checked.report
    );
}

/// GEN-16: an index built on a name the program binds is a value, and
/// rejects where the requirement is written even though it is written as
/// an index.
#[test]
fn a_named_requirement_operand_that_indexes_a_known_value_is_rejected() {
    let checked = module(concat!(
        "const key: str = \"item\"\n",
        "const size: i64 = 0\n",
        "operator answer<T>(value: T) -> i64\n",
        "impl const fn answer(value: i64) -> i64 => 7\n",
        "const fn check() -> i64 requires answer(size[key]) -> i64 => 1\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:41 constraint/requirement.operand GEN-16"],
        "{}",
        checked.report
    );
}

/// GEN-3 and GEN-16: a well-formed requirement for a concrete type with
/// no candidate that answers it still holds only at the call of the
/// declaration that states it. The declaration is accepted, and the
/// call is `requires.unmet`.
#[test]
fn an_unsatisfied_named_requirement_is_reported_at_the_call() {
    let checked = module(concat!(
        "operator answer<T>(value: T) -> i64\n",
        "impl const fn answer(value: i64) -> i64 => 7\n",
        "const fn check() -> i64 requires answer(str) -> i64 => 1\n",
        "const fn caller() -> i64 => check()\n",
    ));
    assert_eq!(
        checked.judged(),
        ["m.hgl:5:29 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report
    );
}

/// ERR-9: a `requires` that names an operator with a rejected candidate is
/// not reported again where a function, a struct or a candidate has it.
#[test]
fn a_requires_of_a_rejected_candidate_is_reported_once() {
    let checked = module(concat!(
        "operator broken<T>(value: T) -> i64\n",
        "impl const fn broken<...Ts>(a: ...Ts, b: ...Ts) -> i64 => 1\n",
        "const fn needs<T>(v: T) -> i64 requires broken(T) -> i64 => 1\n",
        "struct S<T> requires broken(T) -> i64 { v: T }\n",
        "operator via<T>(v: T) -> i64\n",
        "impl const fn via<T>(v: T) -> i64 requires broken(T) -> i64 => 1\n",
        "const fn called(s: S<i64>) -> i64 => needs(1) + via(1)\n",
    ));
    assert_eq!(
        checked.judged(),
        ["m.hgl:3:39 type/pack.duplicate FN-8"],
        "{}",
        checked.report
    );
}

/// GEN-3, GEN-16: a constraint call "grants no arbitrary function calls":
/// what is neither an operator nor a predicate is rejected where the
/// `requires` is written, and so is an operator's name alone.
#[test]
fn a_requires_that_calls_no_operator_is_rejected_where_it_is_written() {
    let prelude = concat!(
        "struct S { v: i64 }\n",
        "enum Color { red }\n",
        "const C: i64 = 1\n",
        "operator op<T>(v: T) -> i64\n",
        "impl const fn op(v: i64) -> i64 => 1\n",
        "const fn small(n: i64) -> bool => false\n",
        "fn g(n: i64) -> i64 => n\n",
    );
    let rows = [
        ("small(T)", 1, "GEN-16"),
        ("!small(T)", 2, "GEN-16"),
        ("small(T) -> bool", 1, "GEN-16"),
        ("small(7)", 1, "GEN-16"),
        ("g(T)", 1, "GEN-16"),
        ("S(T)", 1, "GEN-16"),
        ("Color(T)", 1, "GEN-16"),
        ("C(T)", 1, "GEN-16"),
        ("T == i64 && small(1) == true", 13, "GEN-3"),
        ("h(T)", 1, "GEN-16"),
    ];
    let mut text = format!("{prelude}operator w<T>(x: T, h: const fn(T) -> bool) -> i64\n");
    let mut rejected = Vec::new();
    for (index, (condition, column, rule)) in rows.into_iter().enumerate() {
        for name in [format!("const fn f{index}"), "impl const fn w".to_string()] {
            let line = text.lines().count() + 2;
            let before = format!("{name}<T>(x: T, h: const fn(T) -> bool) -> i64 requires ");
            text += &format!("{before}{condition} => 1\n");
            rejected.push(format!(
                "m.hgl:{line}:{} local:constraint/requirement.callee {rule}",
                before.len() + column
            ));
        }
    }
    let checked = module(&text);
    assert_eq!(checked.judged(), rejected, "{}", checked.report);
    let checked = module(&format!(
        "{prelude}{}",
        concat!(
            "struct R<T> requires small(T) { v: T }\n",
            "const fn a<const n: i64>() -> i64 requires op(n) => 1\n",
            "const fn b<T>(x: T) -> i64 requires T == i64 || op => 1\n",
            "const fn c<T>(f: const fn(T, T) -> T, x: T) -> i64\n",
            "    requires associative(f) && !commutative(f) && op(T) => 1\n",
        )
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:9:22 local:constraint/requirement.callee GEN-16",
            "m.hgl:10:47 constraint/requirement.operand GEN-16",
            "m.hgl:11:49 type/type.mismatch GEN-3",
        ],
        "{}",
        checked.report
    );
}

/// GEN-16b.2, GEN-1a, TYPE-12: a node asks for a value candidate
/// with the stated types, even when its hook never calls that candidate.
#[test]
fn a_value_requirement_checks_the_instantiated_positions() {
    let declarations = r#"const FIRST: i64 = 0
const SECOND: i64 = 1
operator same<A, B>(value: A) -> B
impl const fn same<T>(value: T) -> T => value
operator taken<V>(value: V) -> bool
impl fn taken<V>(value: V) -> bool
    requires same(V) -> V
{ when valid([]) { return true } }
struct Recent { prices: rolling_window<i64, 2> }
struct History { recent: Recent }
struct Saved { change: delta<Recent> }
struct FirstAndDelta<...Ts> { first: Ts[FIRST]
    change: delta<Ts[SECOND]> }
"#;
    for ty in [
        "rolling_window<i64, 3, 2>",
        "tuple<rolling_window<i64, 3, 2>, i64>",
        "Recent",
        "History",
        "atomic<list<i64>>",
        "tuple<atomic<list<i64>>, i64>",
        "FirstAndDelta<atomic<list<i64>>, i64>",
    ] {
        let checked = module(&format!(
            "{declarations}fn rejected(x: {ty}) -> bool =>\n    taken(x)\n"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:16:5 operator/operator.no_candidate GEN-5"],
            "{ty}: {}",
            checked.report
        );
    }
    // TYPE-16: the operand of a delta is not an ordinary position.
    let checked = module(&format!(
        "{declarations}fn plain(x: list<i64>) -> bool => taken(x)\n\
         fn saved(x: Saved) -> bool => taken(x)\n\
         fn change(x: delta<atomic<list<i64>>>) -> bool => taken(x)\n\
         fn pack(x: FirstAndDelta<i64, atomic<list<i64>>>) -> bool => taken(x)\n\
         fn window_pack(x: FirstAndDelta<i64, rolling_window<i64, 2>>) -> bool => taken(x)\n"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-16b.2, GEN-1a, TYPE-12: a `signal` is no ordinary value type, so no
/// value candidate takes one for a requirement (#4168). Without the
/// requirement the node takes it as its whole input (GEN-7o).
#[test]
fn a_value_requirement_does_not_hold_of_a_signal() {
    let codes = |requires: &str| {
        let checked = module(&format!(
            "operator same<A, B>(value: A) -> B\n\
             impl const fn same<T>(value: T) -> T => value\n\
             fn taken<V>(value: V) -> bool{requires} {{ when valid([]) {{ return modified(value) }} }}\n\
             fn written(tick: signal) -> bool => taken<signal>(tick)\n"
        ));
        let codes: Vec<_> = checked
            .judging()
            .map(|finding| finding.code.clone())
            .collect();
        (codes, checked.report)
    };
    let (found, report) = codes("");
    assert!(found.is_empty(), "{report}");
    let (found, report) = codes(" requires same(V) -> V");
    assert_eq!(found, ["constraint/requires.unmet"], "{report}");
}

/// GEN-16, GEN-17b: the type operand names its position by a constant.
/// The corresponding value access can index by the literal directly.
#[test]
fn a_named_position_supplies_the_first_pack_type() {
    let checked = module(
        r#"const FIRST: i64 = 0
operator render<T>(value: T) -> str
impl const fn render(value: i64) -> str => "integer"
const fn indexed<...As{1:*}>(values: ...As) -> str
    requires render(As[FIRST]) -> str => render(values[0])
test first_entry { assert indexed(7, "other") == "integer" }
"#,
    );
    assert_eq!(checked.judged(), NONE, "{}", checked.report);
}
