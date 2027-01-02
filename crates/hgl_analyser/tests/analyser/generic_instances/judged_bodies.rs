//! What a generic body may do by what its `requires` states, judged once
//! where it is declared (GEN-3, GEN-7).

use super::{
    Body, Callee, Expr, ExprKind, NONE, Stmt, body, called, common, first_call, instance_called_by,
    module, walk_statements,
};

/// GEN-7, ERR-12 and ERR-15: the selected output is read by the
/// destination, including a null comparison, in its actual form.
#[test]
fn an_instance_reads_the_selected_result_in_its_source_place() {
    let checked = module(
        r#"operator find<T>(value: T) -> i64?
impl const fn find<T>(value: T) -> i64 => 5
impl const fn find(value: i64) -> i64? => null
operator check<T>(value: T) -> result<i64, error>
impl const fn check<T>(value: T) -> i64 => 5
impl const fn check(value: i64) -> result<i64, error> => err(error(message: "checked"))
operator parse<T>(value: T) -> result<i64, error>
impl const fn parse<T>(value: T) -> result<i64, error> => err(error(message: "generic"))
impl const fn parse(value: i64) -> i64 => value

const fn keep<T>(v: T) -> i64? => find(v)
const fn compare<T>(v: T) -> bool => check(v) == null
const fn optional<T>(v: T) -> i64? => parse(v)
fn publish<T>(v: T) -> i64? { when { return check(v) } }
const fn keep_instance() -> i64? => keep(1)
const fn compare_instance() -> bool => compare(1)
const fn optional_instance() -> i64? => optional(1)
fn publish_instance() -> i64? => publish(1)"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    for (name, expected) in [("keep_instance", "i64?"), ("optional_instance", "i64")] {
        let instance = instance_called_by(&checked, body(&checked, name));
        let Some(Stmt::Return {
            value: Some(value), ..
        }) = instance.statements.last()
        else {
            panic!("the instance returns a value");
        };
        assert_eq!(value.ty.to_string(), expected);
        assert!(matches!(value.kind, ExprKind::Call { .. }));
    }
    let instance = instance_called_by(&checked, body(&checked, "compare_instance"));
    let Some(Stmt::Return {
        value: Some(comparison),
        ..
    }) = instance.statements.last()
    else {
        panic!("the instance returns the comparison");
    };
    let ExprKind::Binary { left, .. } = &comparison.kind else {
        panic!("the return is a comparison");
    };
    assert_eq!(left.ty.to_string(), "i64?");
    assert!(matches!(left.kind, ExprKind::OrNull { .. }));

    let instance = instance_called_by(&checked, body(&checked, "publish_instance"));
    let mut nullable_reads = 0;
    walk_statements(&instance.statements, &mut |value| {
        assert!(!matches!(value.kind, ExprKind::Raised { .. }));
        if matches!(value.kind, ExprKind::OrNull { .. }) {
            assert_eq!(value.ty.to_string(), "i64?");
            nullable_reads += 1;
        }
    });
    assert_eq!(nullable_reads, 1);
}

/// GEN-7: "A generic body is checked under its stated requirements;
/// choosing a specialization does not authorize unrelated operations."
/// GEN-3: "under negation/disjunction it only tests already-resolved
/// data": `!(T == i64)` of the candidate `kind_of<T>` is not told of a
/// `U` not given, so no candidate is known to admit `kind_of(value)` in
/// `wrap<U>`, which states nothing of it, and the call is rejected where
/// `wrap` is declared (GEN-5: "No match rejects"), in a value function and
/// in a graph, as `a < b` over a `T` is. GEN-16: under `requires
/// kind_of(U) -> i64`, "its body calls it under that requirement", and a
/// call of `wrap_req` gives the requirement its candidate: `wrap_req(5)`
/// the one for `i64` and `wrap_req(true)` the other (GEN-5: "Concrete
/// types outrank variables"), through a caller that states it again
/// too; and a call for whose types a requirement does not hold is
/// `requires.unmet` (GEN-3). Under a membership, `T in {i64, f64}`, `a <
/// b` is authorised, each of the types having a candidate for it, and
/// each instance selects its own (GEN-3; see
/// `a_membership_authorises_what_each_member_has_a_candidate_for`).
#[test]
fn a_call_in_a_generic_body_is_judged_by_its_stated_requirements() {
    let checked = module(concat!(
        "operator kind_of<T>(value: T) -> i64\n",
        "impl const fn kind_of(value: i64) -> i64 => 1\n",
        "impl const fn kind_of<T>(value: T) -> i64 requires !(T == i64) => 2\n",
        "const fn less<T>(a: T, b: T) -> bool => a < b\n",
        "const fn wrap<U>(value: U) -> i64 => kind_of(value)\n",
        "fn wired<U>(value: U) -> i64 => kind_of(value)\n",
        "const fn wrap_req<U>(value: U) -> i64 requires kind_of(U) -> i64 => kind_of(value)\n",
        "const fn less_num<T>(a: T, b: T) -> bool requires T in {i64, f64} => a < b\n",
        "const fn relay<V>(value: V) -> i64 requires kind_of(V) -> i64 => wrap_req(value)\n",
        "operator only_ints<T>(value: T) -> i64\n",
        "impl const fn only_ints(value: i64) -> i64 => 1\n",
        "const fn needs<U>(value: U) -> i64 requires only_ints(U) -> i64 => only_ints(value)\n",
        "const fn whole() -> i64 => wrap_req(5)\n",
        "const fn other() -> i64 => wrap_req(true)\n",
        "const fn relayed() -> i64 => relay(5)\n",
        "const fn ints() -> i64 => needs(1)\n",
        "const fn bools() -> i64 => needs(true)\n",
        "const fn ordered() -> bool => less_num(1, 2)\n",
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:5:43 operator/operator.no_candidate OPS-2",
            "m.hgl:6:38 operator/operator.no_candidate GEN-5",
            "m.hgl:7:33 operator/operator.no_candidate GEN-5",
            "m.hgl:18:28 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
    // The body selects nothing: the call is of the operation it
    // requires, which each call of it answers.
    assert_eq!(called(&checked, body(&checked, "wrap_req")), ["required"]);
    let instance = |caller: &str| instance_called_by(&checked, body(&checked, caller));
    assert_eq!(called(&checked, &instance("whole")), ["kind_of(i64)"]);
    assert_eq!(called(&checked, &instance("other")), ["kind_of(T) <bool>"]);
    // Under the membership the body selects nothing; the instance does.
    assert_eq!(called(&checked, body(&checked, "less_num")), ["none"]);
    assert_eq!(called(&checked, &instance("ordered")), ["lt_(T, T) <i64>"]);
    // `relay(5)` makes `relay<i64>`, whose call of `wrap_req` makes
    // `wrap_req<i64>`.
    let relayed = instance("relayed");
    assert_eq!(called(&checked, &relayed), ["wrap_req(U) <i64>"]);
    assert_eq!(
        called(&checked, &instance_called_by(&checked, &relayed)),
        ["kind_of(i64)"]
    );
}

/// GEN-6: "A call admits the candidate only where that holds for the
/// parameter's value at the call, a default included." In a generic
/// body the value of an option given a generic value parameter of the
/// body is that parameter's, known there only through what the body's
/// `requires` says of it. GEN-3: "A positive conjunctive equality may
/// bind one unresolved generic from known data": under `requires M ==
/// .slow`, `step(v, mode: M)` is the `.slow` candidate's call, and so is
/// core's division under `requires Z == .nan`; a call of `bound` with
/// another value is `requires.unmet`. Where the body states nothing of
/// the parameter, no candidate is known to admit the call, and it is
/// rejected where the body is declared (GEN-7; GEN-5: "No match
/// rejects"), whatever values a caller gives and whatever default the
/// parameter has: `go`, `later`, and core's division in `ratio`. A
/// membership, `M in {.slow, .fast}`, authorises the call where each of
/// its values selects a candidate, and each instance selects its own;
/// one with a value no candidate admits, `.medium`, rejects at the
/// declaration (GEN-3, proposed: "a membership of a generic value
/// parameter, `requires M in {.fast, .slow}`, authorizes in the body a
/// call that gives M as an option (GEN-6) where each listed value has a
/// candidate that admits it, and each instance selects its own"). Written
/// in place,
/// `step(1, mode: .medium)` is rejected as it was.
#[test]
fn an_option_a_generic_parameter_gives_is_judged_by_its_requirements() {
    let checked = module(concat!(
        "enum Mode { slow, fast, medium }\n",
        "operator step(value: i64) -> i64\n",
        "impl const fn step<const mode: Mode = .slow>(value: i64) -> i64 requires mode == .slow => value + 1\n",
        "impl const fn step<const mode: Mode>(value: i64) -> i64 requires mode == .fast => value + 10\n",
        "const fn go<const M: Mode>(v: i64) -> i64 => step(v, mode: M)\n",
        "const fn later<const M: Mode = .slow>(v: i64) -> i64 => step(v, mode: M)\n",
        "const fn among<const M: Mode>(v: i64) -> i64 requires M in {.slow, .fast} => step(v, mode: M)\n",
        "const fn bound<const M: Mode>(v: i64) -> i64 requires M == .slow => step(v, mode: M)\n",
        "const fn ratio<const Z: ZeroPolicy>(a: f64, b: f64) -> f64 => div_(a, b, zero: Z)\n",
        "const fn quiet<const Z: ZeroPolicy>(a: f64, b: f64) -> f64 requires Z == .nan => div_(a, b, zero: Z)\n",
        "const fn slow() -> i64 => bound<.slow>(1)\n",
        "const fn fast() -> i64 => bound<.fast>(1)\n",
        "const fn nan() -> f64 => quiet<.nan>(1.0, 0.0)\n",
        "const fn direct() -> i64 => step(1, mode: .medium)\n",
        "const fn lacking<const M: Mode>(v: i64) -> i64 requires M in {.slow, .medium} => step(v, mode: M)\n",
        "const fn quick() -> i64 => among<.fast>(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:46 operator/operator.no_candidate GEN-5",
            "m.hgl:7:57 operator/operator.no_candidate GEN-5",
            "m.hgl:10:63 operator/operator.no_candidate GEN-5",
            "m.hgl:13:27 constraint/requires.unmet GEN-3",
            "m.hgl:15:29 operator/operator.no_candidate GEN-5",
            "m.hgl:16:82 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report
    );
    // Selected where the body is read, with the value bound.
    assert_eq!(called(&checked, body(&checked, "bound")), ["step(i64) <M>"]);
    assert_eq!(
        called(&checked, body(&checked, "quiet")),
        ["div_(f64, f64) <Z>"]
    );
    // Under the membership each instance selects.
    assert_eq!(called(&checked, body(&checked, "among")), ["none"]);
    assert_eq!(
        called(
            &checked,
            &instance_called_by(&checked, body(&checked, "quick"))
        ),
        ["step(i64) <M>"]
    );
    let lacking = checked
        .findings
        .iter()
        .position(|finding| finding.at == "m.hgl:16:82")
        .expect("the membership's lacking value is reported");
    assert!(
        checked.report.contains("for `M` = `.medium`"),
        "{lacking}: {}",
        checked.report
    );
}

/// ERR-9: "Required constant failures reject where specified ... Failure
/// during argument evaluation precedes later admission checks." NUM-2:
/// "An unrepresentable i64 result produces an HGL error". GEN-8: what a
/// call gives a generic value parameter is a compile-time constant, and
/// "Any other rejects". A generic argument that an instance works out,
/// and whose evaluation fails there, an `i64` out of range or a division
/// of two `i64` by zero, is rejected where the instance is made, as the
/// same argument written in place is (`constant.failure`): with
/// no `requires` anywhere, through another instance, and in a struct's
/// construction. A call whose callee states a `requires` is judged where
/// the body is declared, by what the body states (GEN-7;
/// hhenson/hgl_spec#144), and there the argument fails for a member the
/// body admits before the callee's `requires` is told: `grows_big` under
/// `M in {4}`. Where it works out, nothing is reported.
#[test]
fn a_generic_argument_that_fails_in_an_instance_rejects() {
    let checked = module(concat!(
        "const fn times<const K: i64>(v: i64) -> i64 => v * K\n",
        "const fn grows<const M: i64>(v: i64) -> i64 => times<(M * 4611686018427387904)>(v)\n",
        "const fn divs<const M: i64>(v: i64) -> i64 => times<(10 // M)>(v)\n",
        "const fn only_eight<const K: i64>(v: i64) -> i64 requires K == 8 => v * K\n",
        "const fn grows_big<const M: i64>(v: i64) -> i64 requires M in {4} => only_eight<(M * 4611686018427387904)>(v)\n",
        "const fn grows_req<const M: i64>(v: i64) -> i64 requires M == 4 => only_eight<(M * 2)>(v)\n",
        "const fn relay<const N: i64>(v: i64) -> i64 => grows<N>(v)\n",
        "struct Sized<const N: i64> { v: i64 }\n",
        "const fn boxed<const M: i64>(v: i64) -> i64 {\n",
        "    let held = Sized<(M * 4611686018427387904)>(v: v)\n",
        "    return held.v\n",
        "}\n",
        "const fn a() -> i64 => grows<4>(1)\n",
        "const fn b() -> i64 => grows<1>(1)\n",
        "const fn c() -> i64 => divs<0>(1)\n",
        "const fn d() -> i64 => divs<5>(1)\n",
        "const fn e() -> i64 => grows_big<4>(1)\n",
        "const fn f() -> i64 => grows_req<5>(1)\n",
        "const fn g() -> i64 => grows_req<4>(1)\n",
        "const fn h() -> i64 => relay<4>(1)\n",
        "const fn k() -> i64 => boxed<4>(1)\n",
        "const fn m() -> i64 => boxed<1>(1)\n",
        "const fn n() -> i64 => times<(4 * 4611686018427387904)>(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:70 type/constant.failure GEN-8",
            "m.hgl:14:24 type/constant.failure GEN-8",
            "m.hgl:16:24 type/constant.failure GEN-8",
            "m.hgl:19:24 constraint/requires.unmet GEN-3",
            "m.hgl:21:24 type/constant.failure GEN-8",
            "m.hgl:22:24 type/constant.failure GEN-8",
            "m.hgl:24:30 type/constant.failure GEN-8",
        ],
        "{}",
        checked.report
    );
    // The instance's report says what fails, and points at the argument
    // in the generic body.
    let grown = checked
        .findings
        .iter()
        .find(|finding| finding.at == "m.hgl:14:24")
        .expect("the instance's argument is reported");
    assert!(
        grown.message.contains("`K` of `times`"),
        "{}",
        grown.message
    );
    assert!(grown.message.contains("fails"), "{}", grown.message);
}

/// UNIT-13: "A constant is read by its name wherever an ordinary value
/// is." GEN-3: a `requires` may use "equalities, the membership of a
/// constant in a set of constants". A module's constant compared with a
/// generic value parameter, `N == C` and `C == N`, among a set, `N in {C,
/// 5}`, and compared with a candidate's option, `mode == FAST`, is that
/// constant: the condition holds where the parameter's value is the
/// constant's, at a call that writes it and for each instance a call
/// makes. One compared with a type parameter, `T == C`, compares a type
/// with a value, and is still no type (`type.not_a_type`).
#[test]
fn a_constant_in_a_requires_is_read_by_its_name() {
    let checked = module(concat!(
        "enum Mode { slow, fast }\n",
        "const C: i64 = 3\n",
        "const FAST: Mode = .fast\n",
        "const fn named_eq<const N: i64>(v: i64) -> i64 requires N == C => v + N\n",
        "const fn named_left<const N: i64>(v: i64) -> i64 requires C == N => v + N\n",
        "const fn named_in<const N: i64>(v: i64) -> i64 requires N in {C, 5} => v + N\n",
        "operator step(value: i64) -> i64\n",
        "impl const fn step<const mode: Mode>(value: i64) -> i64 requires mode == FAST => value + 10\n",
        "impl const fn step<const mode: Mode = .slow>(value: i64) -> i64 requires mode == .slow => value + 1\n",
        "const fn typed<T>(v: T) -> i64 requires T == C => 1\n",
        "const fn pass<const M: i64>(v: i64) -> i64 requires M == C => named_eq<M>(v)\n",
        "const fn a() -> i64 => named_eq<3>(1)\n",
        "const fn b() -> i64 => named_eq<4>(1)\n",
        "const fn c() -> i64 => named_left<3>(1) + named_left<2>(1)\n",
        "const fn d() -> i64 => named_in<3>(1) + named_in<5>(1) + named_in<4>(1)\n",
        "const fn e() -> i64 => step(1, mode: .fast) + step(1)\n",
        "const fn f() -> i64 => pass<3>(1) + pass<4>(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:11:46 type/type.not_a_type UNIT-10",
            "m.hgl:14:24 constraint/requires.unmet GEN-3",
            "m.hgl:15:43 constraint/requires.unmet GEN-3",
            "m.hgl:16:58 constraint/requires.unmet GEN-3",
            "m.hgl:18:37 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
    // The candidate for `FAST` is selected by `.fast`, and the other by
    // its default.
    assert_eq!(
        called(&checked, body(&checked, "e")),
        ["add_(i64, i64)", "step(i64) <.fast>", "step(i64) <.slow>"]
    );
}

/// GEN-13: "Where the instances of one declaration never end when the
/// program is compiled, the program rejects, whatever a run of it would
/// do: an implementation has a bound on the instances of one
/// declaration, and rejects the program where they pass it. Proposed: the
/// code `generic.instance_limit`, at the call that makes the first of
/// them." The bound is `hgl_analyser::INSTANCES`, past which
/// `hgl_lower` makes no instance either. A call that makes exactly that
/// many of one declaration is followed whole, each once, and so is one that makes
/// that many of each of two; one that makes one more of one rejects, and
/// says that its instances do not end within the bound. `climb<N + 1>` in
/// `climb<N>` ends when the program runs, but its instances do not; nor
/// do those of `nest<list<T>>` in `nest<T>`, a type that grows, with no
/// `requires` anywhere.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn the_instances_one_call_makes_are_followed_up_to_one_bound() {
    assert_eq!(hgl_analyser::INSTANCES, 4096);
    // `turn<0>` makes `turn<1>` and on to `turn<size - 1>`, which makes
    // `turn<0>` again: `size` instances in all.
    let turning = |size: usize| {
        format!(
            "const fn need<const N: i64>(v: i64) -> i64 => v\n\
             const fn turn<const N: i64>(v: i64) -> i64 =>\n    \
                 if v <= 0 {{ need<N>(v) }} else {{ turn<((N + 1) % {size})>(v - 1) }}\n\
             const fn a() -> i64 => turn<0>(3)\n"
        )
    };
    assert_eq!(
        module(&turning(hgl_analyser::INSTANCES - 1)).summary(),
        NONE
    );
    assert_eq!(module(&turning(hgl_analyser::INSTANCES)).summary(), NONE);
    // `turn` and `back` call each other, each making as many instances.
    let both = format!(
        "const fn need<const N: i64>(v: i64) -> i64 => v\n\
         const fn turn<const N: i64>(v: i64) -> i64 =>\n    \
             if v <= 0 {{ need<N>(v) }} else {{ back<N>(v - 1) }}\n\
         const fn back<const N: i64>(v: i64) -> i64 => turn<((N + 1) % {})>(v)\n\
         const fn a() -> i64 => turn<0>(3)\n",
        hgl_analyser::INSTANCES
    );
    assert_eq!(module(&both).summary(), NONE);
    // An instance is its arguments' values, a constant inside a type
    // too: `list<i64, ((N + 1) % 4096)>` that comes back to `list<i64,
    // 0>` is the root's instance again.
    let typed = format!(
        "const fn need<const N: i64>(v: i64) -> i64 => v\n\
         const fn turn<T, const N: i64>(v: i64, held: T) -> i64 =>\n    \
             if v <= 0 {{ need<N>(v) }} else {{ turn<list<i64, ((N + 1) % {size})>, ((N + 1) % {size})>(v - 1, []) }}\n\
         const fn a() -> i64 => turn<list<i64, 0>, 0>(3, [])\n",
        size = hgl_analyser::INSTANCES
    );
    assert_eq!(module(&typed).summary(), NONE, "{}", module(&typed).report);
    let past = module(&turning(hgl_analyser::INSTANCES + 1));
    assert_eq!(
        past.summary(),
        ["m.hgl:5:24 type/generic.instance_limit GEN-13"]
    );
    let climb = module(concat!(
        "const fn small<const K: i64>(v: i64) -> i64 => v + K\n",
        "const fn climb<const N: i64>(v: i64) -> i64 =>\n",
        "    if v <= 0 { small<N>(v) } else { climb<N + 1>(v - 1) }\n",
        "const fn a() -> i64 => climb<0>(3)\n",
    ));
    assert_eq!(
        climb.summary(),
        ["m.hgl:5:24 type/generic.instance_limit GEN-13"]
    );
    let message = &climb.findings[0].message;
    assert!(
        message.contains("instances of `climb` this call makes do not end within the 4096"),
        "{message}"
    );
    let nest = module(concat!(
        "const fn nest<T>(x: i64, v: T) -> i64 {\n",
        "    if x <= 0 { return 0 }\n",
        "    return nest<list<T>>(x - 1, [v])\n",
        "}\n",
        "const fn a() -> i64 => nest(3, 1)\n",
    ));
    assert_eq!(
        nest.summary(),
        ["m.hgl:6:24 type/generic.instance_limit GEN-13"]
    );
}

/// GEN-13d, FN-7: an anonymous function called where it is written makes
/// the instances of its body, even though execution stops after three steps.
#[test]
fn an_anonymous_function_cannot_hide_unbounded_instances() {
    let checked = module(concat!(
        "const fn climb<const N: i64>(x: i64) -> i64 {\n",
        "    return if x <= 0 { N } else { (fn(y: i64) => climb<N + 1>(y))(x - 1) }\n",
        "}\n",
        "test endless { assert climb<0>(3) == 3 }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:23 type/generic.instance_limit GEN-13"],
        "{}",
        checked.report
    );
    let finite = module(concat!(
        "const fn turn<const N: i64>(x: i64) -> i64 {\n",
        "    return if x <= 0 { N } else { (fn(y: i64) => turn<((N + 1) % 4)>(y))(x - 1) }\n",
        "}\n",
        "test bounded { assert turn<0>(3) == 3 }\n",
    ));
    assert_eq!(finite.summary(), NONE, "{}", finite.report);
}

/// FN-7, GEN-13d: a test has no lexical caller. The initializer is
/// the only place that starts the unbounded chain of instances.
#[test]
fn a_test_reaches_a_generic_root_in_an_anonymous_function() {
    let checked = module(concat!(
        "const fn climb<const N: i64>(x: i64) -> i64 =>\n",
        "    if x <= 0 { N } else { climb<N + 1>(x - 1) }\n",
        "test endless {\n",
        "    let next = (fn(y: i64) => climb<0>(y))(3)\n",
        "    assert next == 3\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:31 type/generic.instance_limit GEN-13"],
        "{}",
        checked.report
    );
}

/// GEN-13d: the argument doubles until substitution reaches its bound.
/// An unknown type at that point cannot end the walk as a known instance.
#[test]
fn tuple_growth_in_a_generic_call_reports_the_instance_limit() {
    let checked = module(concat!(
        "const fn nest<T>(x: i64, v: T) -> i64 {\n",
        "    if x <= 0 { return 0 }\n",
        "    return nest<tuple<T, T>>(x - 1, (v, v))\n",
        "}\n",
        "const fn a() -> i64 => nest(3, 1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:24 type/generic.instance_limit GEN-13"],
        "{}",
        checked.report
    );
}

/// GEN-3: "A membership of a type parameter in a set of types, `requires
/// T in {i64, f64}`, authorizes in the body (GEN-7) an operation that each
/// listed type has a candidate for, `a < b` there, and each instance
/// selects its own candidate (GEN-5). An operation that a listed type
/// lacks rejects at the declaration." So
/// `kind_of(value)` under `T in {i64, f64}` is accepted and each call
/// selects its own; under `T in {i64, str}` it rejects where it is
/// declared, naming `str`. The same where the membership is joined to
/// another requirement by `&&`, for a membership of one type, and for
/// two type parameters each with a membership, where every combination
/// needs a candidate: `(f64, bool)` has none. A symbol is held alike:
/// core's `<` (OPS-14) takes no `list<i64?>`. A call of the function with a type
/// outside the membership is `requires.unmet` (GEN-3).
#[test]
fn a_membership_authorises_what_each_member_has_a_candidate_for() {
    let checked = module(concat!(
        "operator kind_of<T>(value: T) -> i64\n",
        "impl const fn kind_of(value: i64) -> i64 => 1\n",
        "impl const fn kind_of(value: f64) -> i64 => 2\n",
        "const fn both<T>(value: T) -> i64 requires T in {i64, f64} => kind_of(value)\n",
        "const fn lacking<T>(value: T) -> i64 requires T in {i64, str} => kind_of(value)\n",
        "const fn nested<T>(value: T) -> i64 requires T in {i64, f64} && eq_(T, T) -> bool => kind_of(value)\n",
        "const fn one<T>(value: T) -> i64 requires T in {f64} => kind_of(value)\n",
        "operator pair_of<A, B>(a: A, b: B) -> i64\n",
        "impl const fn pair_of(a: i64, b: str) -> i64 => 1\n",
        "impl const fn pair_of(a: f64, b: str) -> i64 => 2\n",
        "impl const fn pair_of(a: i64, b: bool) -> i64 => 3\n",
        "const fn pairs<A, B>(a: A, b: B) -> i64 requires A in {i64, f64} && B in {str} => pair_of(a, b)\n",
        "const fn gaps<A, B>(a: A, b: B) -> i64 requires A in {i64, f64} && B in {str, bool} => pair_of(a, b)\n",
        "const fn ordered<T>(a: T, b: T) -> bool requires T in {i64, list<i64?>} => a < b\n",
        "const fn c1() -> i64 => both(5)\n",
        "const fn c2() -> i64 => both(1.5)\n",
        "const fn c3() -> i64 => one(2.5)\n",
        "const fn c4() -> i64 => pairs(1.5, \"s\")\n",
        "const fn c5() -> i64 => nested(5)\n",
        "const fn c6() -> i64 => both(\"s\")\n",
    ));
    assert_eq!(
        checked.judged(),
        [
            "m.hgl:6:66 operator/operator.no_candidate GEN-5",
            "m.hgl:14:88 operator/operator.no_candidate GEN-5",
            "m.hgl:15:78 operator/operator.no_candidate OPS-2",
            "m.hgl:21:25 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
    for named in [
        "for `T` = `str`",
        "for `A` = `f64` and `B` = `bool`",
        "for `T` = `list<i64?>`",
    ] {
        assert!(
            checked.report.contains(named),
            "{named}: {}",
            checked.report
        );
    }
    assert_eq!(called(&checked, body(&checked, "both")), ["none"]);
    let instance = |caller: &str| instance_called_by(&checked, body(&checked, caller));
    assert_eq!(called(&checked, &instance("c1")), ["kind_of(i64)"]);
    assert_eq!(called(&checked, &instance("c2")), ["kind_of(f64)"]);
    assert_eq!(called(&checked, &instance("c3")), ["kind_of(f64)"]);
    assert_eq!(called(&checked, &instance("c4")), ["pair_of(f64, str)"]);
    assert_eq!(called(&checked, &instance("c5")), ["kind_of(i64)"]);
}

/// GEN-7b and GEN-7e: each instance selects its candidate with the
/// aggregate operand in place (EXPR-9).
#[test]
fn membership_trials_fit_aggregate_operands() {
    for literal in [r#"{"a": 1}"#, "(1,)", "[1]", r#"["a": 1]"#, "{1,}"] {
        let checked = module(&format!(
            r#"operator pick<T, U>(a: T, b: U) -> i64
impl const fn pick(a: any, b: i64) -> i64 => 2
impl const fn pick(a: any, b: str) -> i64 => 3
const fn late<T>(t: T) -> i64 requires T in {{i64, str}} => pick({literal}, t)
const fn whole() -> i64 => late(3)
const fn word() -> i64 => late("s")
"#
        ));
        assert!(!checked.rejected, "{literal}: {}", checked.report);
        for (caller, candidate) in [("whole", "pick(any, i64)"), ("word", "pick(any, str)")] {
            let instance = instance_called_by(&checked, body(&checked, caller));
            assert_eq!(called(&checked, &instance), [candidate], "{literal}");
        }
    }
}

/// GEN-3b and GEN-7b: an uncalled member still needs a candidate when
/// the operator takes a keyed dictionary.
#[test]
fn a_keyed_dictionary_still_requires_a_candidate_for_each_member() {
    let checked = module(
        r#"operator pick<T, U>(a: T, b: U) -> i64
impl const fn pick(a: any, b: i64) -> i64 => 2
const fn late<T>(t: T) -> i64 requires T in {i64, str} => pick({"a": 1}, t)
const fn whole() -> i64 => late(3)
"#,
    );
    assert!(checked.rejected, "{}", checked.report);
    assert!(
        checked
            .findings
            .iter()
            .any(|f| f.code == "operator/operator.no_candidate"),
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains("for `T` = `str`"),
        "{}",
        checked.report
    );
}

/// The pinned fragments of GEN-3 and GEN-7, as written. GEN-7: "It is
/// judged once, where it is declared, by what its `requires` states, and
/// never again for the generic arguments a call of it gives. A call of
/// an operator in it is admitted where those requirements make a
/// candidate known to take it, and the declaration rejects where they do
/// not (`operator.no_candidate`). They make one known where a candidate
/// takes every generic argument they admit, where a named operator
/// requirement states the call (GEN-16), and, under a membership, where
/// each listed type has one (GEN-3). Each instance then selects its own
/// candidate (GEN-5)." Of the fragment: "the instances that `less(1, 2)`
/// and `less(1.5, 2.0)` make each select their own"; "`wrap(7)` is 1,
/// its instance selecting the first candidate of `kind_of`, and
/// `wrap(true)` is 2, selecting the second". Under OPS-12, `==` needs
/// its operation stated: Core's guarded native fallback and its `compare_`
/// default do not each take every `T` (GEN-7).
#[test]
fn the_fragments_judged_where_they_are_declared_are_accepted() {
    let checked = module(concat!(
        "const fn less<T>(a: T, b: T) -> bool requires T in {i64, f64} => a < b\n",
        "operator kind_of<V>(value: V) -> i64\n",
        "impl const fn kind_of(value: i64) -> i64 => 1\n",
        "impl const fn kind_of<T>(value: T) -> i64 requires !(T == i64) => 2\n",
        "const fn wrap<U>(value: U) -> i64 requires kind_of(U) -> i64 => kind_of(value)\n",
        "const fn same<T>(a: T, b: T) -> bool requires eq_(T, T) -> bool => a == b\n",
        "const fn ints() -> bool => less(1, 2)\n",
        "const fn floats() -> bool => less(1.5, 2.0)\n",
        "const fn seven() -> i64 => wrap(7)\n",
        "const fn yes() -> i64 => wrap(true)\n",
        "const fn same_ints() -> bool => same(1, 2)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = |caller: &str| instance_called_by(&checked, body(&checked, caller));
    assert_eq!(called(&checked, &instance("ints")), ["lt_(T, T) <i64>"]);
    assert_eq!(called(&checked, &instance("floats")), ["lt_(T, T) <f64>"]);
    assert_eq!(called(&checked, &instance("seven")), ["kind_of(i64)"]);
    assert_eq!(called(&checked, &instance("yes")), ["kind_of(T) <bool>"]);
    // The stated operation admits the body. GEN-7 selects in the instance.
    assert_eq!(called(&checked, body(&checked, "same")), ["required"]);
    assert_eq!(
        called(&checked, &instance("same_ints")),
        ["eq_(f64, f64, i64, i64)"]
    );
}

/// GEN-7's deliberate rejections, "each at its declaration, whatever its
/// calls give (`operator.no_candidate`): `less` with no `requires`, as no
/// candidate of `<` takes every `T`; `less` with `requires T in {i64,
/// Point}`, for a `struct Point { x: f64 }` that `<` has no candidate for;
/// and `wrap` with no `requires`, as the two candidates of `kind_of`
/// between them take every `U` and neither takes every one." Each is
/// rejected though no call of it is written, and though a call of it
/// gives a type a candidate takes.
#[test]
fn the_fragments_rejected_at_their_declaration() {
    let checked = module(concat!(
        "struct Point { x: f64 }\n",
        "const fn less<T>(a: T, b: T) -> bool => a < b\n",
        "const fn points<T>(a: T, b: T) -> bool requires T in {i64, Point} => a < b\n",
        "operator kind_of<V>(value: V) -> i64\n",
        "impl const fn kind_of(value: i64) -> i64 => 1\n",
        "impl const fn kind_of<T>(value: T) -> i64 requires !(T == i64) => 2\n",
        "const fn wrap<U>(value: U) -> i64 => kind_of(value)\n",
        "const fn ints() -> bool => less(1, 2)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:43 operator/operator.no_candidate OPS-2",
            "m.hgl:4:72 operator/operator.no_candidate OPS-2",
            "m.hgl:8:38 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains("for `T` = `Point`"),
        "{}",
        checked.report
    );
}

/// GEN-3, proposed: "a membership of a generic value parameter, `requires
/// M in {.fast, .slow}`, authorizes in the body a call that gives M as an
/// option (GEN-6) where each listed value has a candidate that admits it,
/// and each instance selects its own." Of the proposed fragment, with the
/// candidates of `ratio`: "The first candidate admits each listed value,
/// and the instance that `ratio_in(a, b, z: .nan)` makes selects it.
/// Deliberate rejections, at the declaration (`operator.no_candidate`):
/// the same with no `requires`, as no candidate admits every `z`. In a graph
/// the `.error` candidate gives a connection of a `result<f64, error>`, which
/// meets no request for an `f64` (GEN-5c, condition 3), so a listed `.error`
/// rejects at the declaration too (GEN-7b), though nothing calls it.
#[test]
fn the_proposed_option_fragment_is_held_to_its_words() {
    let checked = module(concat!(
        "export enum Zero { ieee, nan, error }\n",
        "operator ratio<L, R, O>(lhs: L, rhs: R) -> O\n",
        "native impl fn ratio<const zero: Zero = .ieee>(lhs: f64, rhs: f64) -> f64\n",
        "    requires zero in {.ieee, .nan}\n",
        "native impl fn ratio<const zero: Zero>(lhs: f64, rhs: f64) -> result<f64, error>\n",
        "    requires zero == .error\n",
        "fn ratio_in<const z: Zero>(lhs: f64, rhs: f64) -> f64\n",
        "    requires z in {.ieee, .nan} => ratio(lhs, rhs, zero: z)\n",
        "fn bare<const z: Zero>(lhs: f64, rhs: f64) -> f64 => ratio(lhs, rhs, zero: z)\n",
        "fn erring<const z: Zero>(lhs: f64, rhs: f64) -> f64\n",
        "    requires z in {.ieee, .error} => ratio(lhs, rhs, zero: z)\n",
        "fn wired(a: f64, b: f64) -> f64 => ratio_in(a, b, z: .nan)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:54 operator/operator.no_candidate GEN-5",
            "m.hgl:12:38 operator/operator.no_candidate GEN-5",
        ],
        "{}",
        checked.report
    );
    assert_eq!(called(&checked, body(&checked, "ratio_in")), ["none"]);
    let (module, declaration, generics, requirements) = first_call(body(&checked, "wired"));
    let (_, instance) = crate::common::instance(
        &checked.program,
        (module, declaration),
        &generics,
        &requirements,
        hgl_analyser::InstanceInputs::default(),
    )
    .expect("`ratio_in` has a body");
    assert_eq!(called(&checked, &instance), ["ratio(f64, f64) <z>"]);
}

/// GEN-7: the requirements "make one known where a candidate takes every
/// generic argument they admit". GEN-5: "Concrete types outrank
/// variables; structurally constrained variables outrank unconstrained
/// ones." A candidate for `list<T>` with no condition takes every
/// `list<U>`, and outranks one for any `T` whatever that one's condition
/// comes to: the list candidate admits `kind(value)` in
/// `wrap<U>(value: list<U>)` at the declaration, with nothing stated.
/// GEN-7b: so does `tied`, whose first candidate takes every `U`, though
/// the other is as specific. An instance both take rejects at the call
/// that makes it (GEN-7e, GEN-6h).
#[test]
fn a_candidate_that_outranks_every_one_not_told_is_known() {
    let checked = module(concat!(
        "operator kind<V>(value: V) -> i64\n",
        "impl const fn kind<T>(value: list<T>) -> i64 => 1\n",
        "impl const fn kind<T>(value: T) -> i64 requires !(T == list<i64>) => 2\n",
        "const fn wrap<U>(value: list<U>) -> i64 => kind(value)\n",
        "operator tied<V>(value: V) -> i64\n",
        "impl const fn tied<T>(value: T) -> i64 => 1\n",
        "impl const fn tied<T>(value: T) -> i64 requires !(T == i64) => 2\n",
        "const fn level<U>(value: U) -> i64 => tied(value)\n",
        "const fn lists(values: list<i64>) -> i64 => wrap(values)\n",
        "const fn one() -> i64 => level(1)\n",
        "const fn both() -> i64 => level(\"a\")\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:8:15 warning/operator.candidates_tie GEN-6",
            "m.hgl:12:27 operator/operator.ambiguous GEN-5",
        ],
        "{}",
        checked.report
    );
    assert_eq!(called(&checked, body(&checked, "wrap")), ["none"]);
    let instance = instance_called_by(&checked, body(&checked, "lists"));
    assert_eq!(called(&checked, &instance), ["kind(list<T>) <i64>"]);
}

/// GEN-7: a generic body "is judged once, where it is declared, by what
/// its `requires` states, and never again for the generic arguments a
/// call of it gives". hhenson/hgl_spec#144: a call in it of another
/// generic function whose `requires` the body's own stated requirements
/// do not make known to hold rejects where the body is declared; it is
/// admitted where the body states enough. So `outer<Y> => inner(v)`, with
/// `inner` under `X in {i64, f64}`, rejects unless `outer` states that
/// membership or a subset of it; a superset rejects, naming the member
/// `inner` does not admit. A value parameter passed on needs the value:
/// `one_only<Y>` under `X == 1.0` holds under `requires Y == 1.0`, and not
/// under `Y == 2.0`. A named operator requirement is answered by the
/// body's own (GEN-16). With two parameters, every combination of their
/// members. In a graph as in a value function. A call of the body itself
/// is then held to the body's `requires` (GEN-3).
#[test]
fn a_call_of_another_generic_function_is_judged_by_what_the_body_states() {
    let checked = module(concat!(
        "const fn inner<X>(v: X) -> X requires X in {i64, f64} => v\n",
        "const fn outer<Y>(v: Y) -> Y => inner(v)\n",
        "const fn stated<Y>(v: Y) -> Y requires Y in {i64, f64} => inner(v)\n",
        "const fn subset<Y>(v: Y) -> Y requires Y in {i64} => inner(v)\n",
        "const fn superset<Y>(v: Y) -> Y requires Y in {i64, f64, str} => inner(v)\n",
        "const fn one_only<const X: f64>(v: f64) -> f64 requires X == 1.0 => v * X\n",
        "const fn valued<const Y: f64>(v: f64) -> f64 requires Y == 1.0 => one_only<Y>(v)\n",
        "const fn other<const Y: f64>(v: f64) -> f64 requires Y == 2.0 => one_only<Y>(v)\n",
        "const fn added<X>(v: X) -> X requires add_(X, X) -> X => v + v\n",
        "const fn adds<Y>(v: Y) -> Y requires add_(Y, Y) -> Y => added(v)\n",
        "const fn unadded<Y>(v: Y) -> Y => added(v)\n",
        "const fn pair<A, B>(x: A, y: B) -> A requires A in {i64} && B in {str} => x\n",
        "const fn pairs<P, Q>(p: P, q: Q) -> P requires P in {i64} && Q in {str} => pair(p, q)\n",
        "const fn gaps<P, Q>(p: P, q: Q) -> P requires P in {i64} && Q in {str, bool} => pair(p, q)\n",
        "fn wired<Y>(v: Y) -> Y => inner(v)\n",
        "const fn a() -> i64 => stated(1) + subset(2) + adds(3)\n",
        "const fn b() -> f64 => valued<1.0>(2.0)\n",
        "const fn c() -> str => stated(\"s\")\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:33 constraint/requires.unmet GEN-7",
            "m.hgl:6:66 constraint/requires.unmet GEN-7",
            "m.hgl:9:66 constraint/requires.unmet GEN-7",
            // GEN-7c, condition 6: `unadded` states nothing of what `added`
            // asks of `add_`, and `adds` need not (GEN-16i).
            "m.hgl:11:38 warning/requires.unused GEN-16i",
            "m.hgl:15:81 constraint/requires.unmet GEN-7",
            "m.hgl:16:27 constraint/requires.unmet GEN-7",
            "m.hgl:19:24 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report
    );
    for named in [
        "for `Y` = `str`",
        "`P` = `i64` and `Q` = `bool`",
        "under what the `requires` of `outer` states",
        "the body of `adds` has no use of `add_` that this requirement states",
        "does not hold for this call with what the `requires` of `other` binds",
    ] {
        assert!(
            checked.report.contains(named),
            "{named}: {}",
            checked.report
        );
    }
}

/// GEN-7c: every stated type of a forwarded value parameter must satisfy
/// the callee. Type evidence supplies no value, and GEN-14 still checks
/// the argument kind when the caller leaves the parameter unmarked.
#[test]
fn a_call_can_use_the_stated_type_of_a_value_parameter() {
    let checked = module(concat!(
        "const fn configuration<N>() -> bool requires type(N) in {i64, str} => true\n",
        "const fn one_type<M>() -> bool requires type(M) == i64 => true\n",
        "const fn stated<N>() -> bool requires type(N) in {i64, str} => configuration<N>()\n",
        "const fn renamed<K>() -> bool requires type(K) in {i64, str} => configuration<K>()\n",
        "const fn subset<N>() -> bool requires type(N) in {i64} => configuration<N>()\n",
        "const fn narrow<N>() -> bool requires type(N) == i64 => configuration<N>()\n",
        "const fn equal<N>() -> bool requires type(N) == i64 => one_type<N>()\n",
        "const fn marked<const N: i64>() -> bool requires type(N) in {i64, str} => configuration<N>()\n",
        "const fn of_type<T>() -> bool requires T in {i64, str} => true\n",
        "const fn stated_type<U>() -> bool requires U in {i64, str} => of_type<U>()\n",
        "const fn one_only<const X: f64>() -> bool requires X == 1.0 => true\n",
        "const fn outer<const Y: f64>() -> bool requires Y == 1.0 => one_only<Y>()\n",
        "const fn wider<N>() -> bool requires type(N) in {i64, f64} => configuration<N>()\n",
        "const fn bare<N>() -> bool => configuration<N>()\n",
        "const fn type_only<const Y: f64>() -> bool requires type(Y) == f64 => one_only<Y>()\n",
        "const fn overlap<N>() -> bool requires type(N) in {i64, str} && type(N) in {i64, f64} => one_type<N>()\n",
        "const fn disjoint<N>() -> bool requires type(N) == i64 && type(N) == str => one_type<N>()\n",
        "const fn either<N>() -> bool requires type(N) == i64 || type(N) == f64 => one_type<N>()\n",
        "test concrete_types {\n",
        "    assert stated<1>() && stated<\"a\">() && renamed<1>()\n",
        "    assert subset<1>() && narrow<1>() && equal<1>() && marked<1>()\n",
        "    assert stated_type<i64>() && stated_type<str>() && outer<1.0>()\n",
        "}\n",
        "const fn bad_instance() -> bool => stated<1.5>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:63 constraint/requires.unmet GEN-7",
            "m.hgl:15:45 type/generic.argument_kind GEN-14",
            "m.hgl:16:71 constraint/requires.unmet GEN-7",
            "m.hgl:18:77 constraint/requires.unmet GEN-7",
            "m.hgl:19:75 constraint/requires.unmet GEN-7",
            "m.hgl:25:36 constraint/requires.unmet GEN-3",
        ],
        "{}",
        checked.report,
    );
}

/// GEN-3, ERR-9: a call whose `requires` names `type(N)` and does not hold
/// is reported once. Its callee's body, which calls another declaration
/// with the same `requires`, is not read for the rejected call (#1688).
#[test]
fn a_rejected_call_reports_its_unmet_requires_once() {
    let checked = module(concat!(
        "const fn configuration<N>() -> bool requires type(N) in {i64, str} => true\n",
        "const fn stated<N>() -> bool requires type(N) in {i64, str} => configuration<N>()\n",
        "const fn bad_instance() -> bool => stated<1.5>()\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:36 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report,
    );
}

/// GEN-3, TYPE-16: two struct applications written in one annotation are
/// admitted each by its own arguments. The unmet `requires` of
/// `OnlyInt<str>` does not drop the instance `Holder<Type>`, whose field
/// type is still judged, and so is an admitted application of the struct
/// rejected beside it (#1688).
#[test]
fn an_unmet_application_leaves_its_neighbour_checked() {
    let checked = module(concat!(
        "struct OnlyInt<T> requires T == i64 { value: T }\n",
        "struct Holder<T> { value: delta<T>? }\n",
        "const fn check(value: tuple<OnlyInt<str>, Holder<Type>>) {}\n",
        // One struct twice: the rejected `Gate<i64>` leaves `Gate<Type>`.
        "struct Gate<T> requires T != i64 { value: delta<T>? }\n",
        "const fn gates(value: tuple<Gate<i64>, Gate<Type>>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:23 constraint/requires.unmet GEN-3",
            "m.hgl:4:23 shape/delta.unsupported_shape TYPE-16",
            "m.hgl:6:23 constraint/requires.unmet GEN-3",
            "m.hgl:6:23 shape/delta.unsupported_shape TYPE-16",
        ],
        "{}",
        checked.report,
    );
}

/// GEN-3, ERR-9: two rejected applications written in one annotation
/// share its location. The second's report is left out as a repeat, but
/// it is rejected all the same and makes no instance: `delta<Type>?` is
/// not read for `Gate<Type>` (#1688).
#[test]
fn two_rejected_applications_in_one_annotation_make_no_instance() {
    let checked = module(concat!(
        "struct Gate<T> requires T != i64 && T != Type { value: delta<T>? }\n",
        "const fn check(value: tuple<Gate<i64>, Gate<Type>>) {}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:23 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report,
    );
}

/// GEN-3, GEN-18, ERR-9: a call rejected by the law its static function
/// argument does not declare makes no instance. The rejection is the one
/// made with the function given, so `delta<Type>?` in the body is not read
/// for it (#1688).
#[test]
fn a_call_rejected_by_a_function_law_reads_no_instance() {
    let checked = module(concat!(
        "const fn ordinary(a: i64, b: i64) -> i64 => a + b\n",
        "const fn gate<T>(f: const fn(i64, i64) -> i64) -> i64\n",
        "    requires associative(f) {\n",
        "    let d: delta<T>? = null\n",
        "    return 1\n",
        "}\n",
        "const fn bad() -> i64 => gate<Type>(ordinary)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:8:26 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report,
    );
}

/// GEN-3, ERR-9: a call of a pack-forwarding body rejected by its own
/// `requires` makes no forwarding instance, so the branch it would select
/// is not read for it (#1688).
#[test]
fn a_rejected_pack_call_reads_no_forwarding_instance() {
    let checked = module(concat!(
        "const First: i64 = 0\n",
        "const fn pick<...Ps>(items: ...Ps) -> i64\n",
        "    requires each T in types(Ps) { T == i64 } =>\n",
        "        if First in arg_keys(Ps) { \"wrong\" } else { 0 }\n",
        "const fn bad() -> i64 => pick(\"s\")\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:26 constraint/requires.unmet GEN-3"],
        "{}",
        checked.report,
    );
}

/// GEN-7c: trials use the same type for two callee slots supplied by one
/// source parameter, and independently try each distinct parameter.
#[test]
fn type_trials_follow_the_forwarded_value_parameter_identity() {
    let checked = module(concat!(
        "const fn matched<A, B>() -> bool requires type(A) in {i64, str} && type(B) in {i64, str} && type(A) == type(B) => true\n",
        "const fn same<N>() -> bool requires type(N) in {i64, str} => matched<N, N>()\n",
        "const fn different<N, M>() -> bool requires type(N) in {i64, str} && type(M) in {i64, str} => matched<N, M>()\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:95 constraint/requires.unmet GEN-7"],
        "{}",
        checked.report,
    );
}

/// GEN-7c and GEN-13: a marked receiver reads its declared type,
/// including after promotion to nullable.
#[test]
fn type_trials_respect_the_receiving_mark() {
    let checked = module(concat!(
        "enum Mode { slow, fast }\n",
        "const fn enum_slot<const M: Mode>() -> bool requires type(M) == Mode => true\n",
        "const fn good_enum<const N: Mode>() -> bool requires type(N) == Mode => enum_slot<N>()\n",
        "const fn float_slot<M>() -> bool requires type(M) == f64 => true\n",
        "const fn good_float<const N: f64>() -> bool requires type(N) == f64 => float_slot<N>()\n",
        "const fn int_slot<const M: i64>() -> bool requires type(M) == i64 => true\n",
        "const fn narrowed<const N: i64>() -> bool requires type(N) in {i64, str} => int_slot<N>()\n",
        "const fn nullable_slot<const M: i64?>() -> bool requires type(M) != i64? => true\n",
        "const fn widened<const N: i64>() -> bool requires type(N) == i64 => nullable_slot<N>()\n",
        "const fn mixed<N>() -> bool requires type(N) in {i64, str} => int_slot<N>()\n",
        "const fn list_slot<M>() -> bool requires type(M) == list<i64> => true\n",
        "const fn list_value<const N: list<i64>>() -> bool requires type(N) == list<i64> => list_slot<N>()\n",
        "const fn ignores<const M: i64, Q>() -> bool requires type(Q) == i64 => true\n",
        "const fn missing<N, Q>() -> bool requires type(Q) == i64 && (type(N) == i64 || type(N) == str) => ignores<N, Q>()\n",
        "const fn no_condition<const M: i64>() -> bool => true\n",
        "const fn unasked<N>() -> bool requires type(N) in {i64, str} => no_condition<N>()\n",
        "test plain { assert good_enum<.fast>() && good_float<1>() && narrowed<1>() }\n",
    ));
    // A stated type that is not the marked slot's rejects at the argument
    // (EXPR-5, #1699), before the callee's `requires` is judged.
    let findings = checked.summary();
    let (unmet, mismatch) = (
        "constraint/requires.unmet GEN-7",
        "type/type.mismatch EXPR-5",
    );
    let wanted = [
        (10, unmet),
        (11, mismatch),
        (13, unmet),
        (15, unmet),
        (17, mismatch),
    ];
    assert_eq!(findings.len(), wanted.len(), "{}", checked.report);
    for (finding, (line, code)) in findings.iter().zip(wanted) {
        assert!(
            finding.starts_with(&format!("m.hgl:{line}:")) && finding.ends_with(code),
            "{}",
            checked.report
        );
    }
}

/// GEN-7c (hgl_spec#491): the plain scalar or enum type a signature
/// declares for a value parameter proves a callee's `type(N)`
/// requirement without a `requires` clause on the caller (#1641, #1710).
#[test]
fn declared_plain_value_type_proves_callee_requirements_without_requires() {
    let checked = module(concat!(
        "enum Mode { slow, fast }\n",
        "const fn configuration<N>() -> bool requires type(N) in {i64, str} => true\n",
        "const fn typed<const N: i64>() -> bool => configuration<N>()\n",
        "const fn wide<const N: f64>() -> bool => configuration<N>()\n",
        "const fn enum_slot<M>() -> bool requires type(M) == Mode => true\n",
        "const fn enum_only<const N: Mode>() -> bool => enum_slot<N>()\n",
        "const fn with_unrelated_requires<T, const N: i64>() -> bool requires T == bool => configuration<N>()\n",
        "const fn any_only<const N: any>() -> bool => configuration<N>()\n",
        "const fn list_only<const N: list<i64>>() -> bool => configuration<N>()\n",
        "test declared {\n",
        "    assert typed<3>() && enum_only<.fast>() && with_unrelated_requires<bool, 1>()\n",
        "}\n",
    ));
    let findings = checked.summary();
    assert_eq!(findings.len(), 3, "{}", checked.report);
    for (finding, line) in findings.iter().zip([5, 9, 10]) {
        assert!(
            finding.starts_with(&format!("m.hgl:{line}:")),
            "{}",
            checked.report
        );
        assert!(
            finding.ends_with("constraint/requires.unmet GEN-7"),
            "{}",
            checked.report
        );
    }
}

/// GEN-3d and GEN-7c: only written plain alternatives supply a domain.
/// GEN-3d, GEN-7c, GEN-13b: a type function is read as the type it gives, and
/// an equality in either order. Each alternative has to meet the callee.
#[test]
fn type_trials_read_each_written_alternative() {
    let checked = module(concat!(
        "const fn only_str<M>() -> bool requires type(M) == str => true\n",
        "const fn equal<N>() -> bool requires type(N) == strip_null(str?) => only_str<N>()\n",
        "const fn member<N>() -> bool requires type(N) in {str, strip_null(str?)} => only_str<N>()\n",
        "const fn narrows<N>() -> bool requires type(N) == strip_null(str?) && type(N) in {i64, str} => only_str<N>()\n",
        "const fn reversed<N>() -> bool requires str == type(N) => only_str<N>()\n",
        "const fn direct<N>() -> bool requires type(N) == str && type(N) in {strip_null(i64?), str} => only_str<N>()\n",
        "const fn wider<N>() -> bool requires type(N) in {str, strip_null(i64?)} => only_str<N>()\n",
        "const fn other<N>() -> bool requires strip_null(i64?) == type(N) => only_str<N>()\n",
        "test written_types { assert direct<\"a\">() && equal<\"a\">() && reversed<\"a\">() }\n",
    ));
    let findings = checked.summary();
    assert_eq!(findings.len(), 2, "{}", checked.report);
    for (finding, line) in findings.iter().zip([8, 9]) {
        assert!(
            finding.starts_with(&format!("m.hgl:{line}:"))
                && finding.ends_with("constraint/requires.unmet GEN-7"),
            "{}",
            checked.report
        );
    }
}

/// GEN-3d and GEN-7c: joining a value query to an ordinary parameter
/// cannot discard i64 from a direct domain that also admits str.
#[test]
fn combined_trials_do_not_discard_normalized_alternatives() {
    let checked = module(concat!(
        "const fn only_str<M>() -> bool requires type(M) == str => true\n",
        "const fn bad<T, N>(x: T) -> bool\n",
        "    requires T in {strip_null(i64?), str} && type(N) == T && type(N) in {i64, str}\n",
        "    => only_str<N>()\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:8 constraint/requires.unmet GEN-7"],
        "{}",
        checked.report,
    );
}

/// GEN-3: a membership "authorizes in the body (GEN-7) an operation that
/// each listed type has a candidate for". A one-entry list written in the
/// argument, `score([value])`, is that operation as much as the same list
/// held in a typed local, `list<T, 1>`: each alternative reads it as the
/// fixed list its candidate takes, and each instance selects its own
/// candidate (GEN-5). An alternative with no candidate rejects the
/// declaration, naming it (#1015). The readings of `[value]` are kept by
/// the alternative being tried among the rest (#1039): one kept for `i64`
/// does not stand for `f64`.
#[test]
fn a_membership_authorises_a_dependent_inline_list_argument() {
    let checked = module(concat!(
        "operator score<T>(value: T) -> i64\n",
        "impl const fn score(value: list<i64, 1>) -> i64 => 1\n",
        "impl const fn score(value: list<f64, 1>) -> i64 => 2\n",
        "const fn inline<T>(value: T) -> i64 requires T in {i64, f64} => score([value])\n",
        "const fn typed<T>(value: T) -> i64 requires T in {i64, f64} {\n",
        "    let items: list<T, 1> = [value]\n",
        "    return score(items)\n",
        "}\n",
        "const fn bound<T>(value: T) -> i64 requires T in {i64, f64} {\n",
        "    let held = value\n",
        "    return score([held])\n",
        "}\n",
        "const fn lacking<T>(value: T) -> i64 requires T in {i64, f64, str} => score([value])\n",
        "const fn c1() -> i64 => inline(7)\n",
        "const fn c2() -> i64 => inline(8.0)\n",
        "const fn c3() -> i64 => bound(8.0)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:14:71 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains("for `T` = `str`"),
        "{}",
        checked.report
    );
    let instance = |caller: &str| instance_called_by(&checked, body(&checked, caller));
    assert_eq!(called(&checked, &instance("c1")), ["score(list<i64, 1>)"]);
    assert_eq!(called(&checked, &instance("c2")), ["score(list<f64, 1>)"]);
    assert_eq!(called(&checked, &instance("c3")), ["score(list<f64, 1>)"]);
}

/// GEN-3, FN-17: the same inline list read in an anonymous function given
/// to an operator. The callback's template, `fn(i64) -> i64`, is the same
/// for each member of `T`; what its body reads is not. A callback's
/// reading is kept by the alternative being tried among the rest (#1039),
/// so each member selects its own candidate, and `str` none.
#[test]
fn a_membership_reads_a_callback_for_each_alternative() {
    let checked = module(concat!(
        "operator score<T>(value: T) -> i64\n",
        "impl const fn score(value: list<i64, 1>) -> i64 => 1\n",
        "impl const fn score(value: list<f64, 1>) -> i64 => 2\n",
        "operator visit<R>(f: fn(i64) -> R, a: i64) -> R\n",
        "impl fn visit<R>(f: fn(i64) -> R, a: i64) -> R => f(a)\n",
        "fn inline<T>(value: T) -> i64 requires T in {i64, f64} =>\n",
        "    visit(fn(x) => score([value]) + x, 1)\n",
        "fn lacking<T>(value: T) -> i64 requires T in {i64, f64, str} =>\n",
        "    visit(fn(x) => score([value]) + x, 1)\n",
        "fn c1() -> i64 => inline(7)\n",
        "fn c2() -> i64 => inline(8.0)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:20 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
    assert!(
        checked.report.contains("for `T` = `str`"),
        "{}",
        checked.report
    );
    // Each instance's callback selects its own member's candidate.
    let in_callback = |caller: &str| {
        let instance = instance_called_by(&checked, body(&checked, caller));
        callback_bodies(&instance)
            .iter()
            .flat_map(|callback| called(&checked, callback))
            .collect::<Vec<_>>()
    };
    assert_eq!(in_callback("c1"), ["add_(i64, i64)", "score(list<i64, 1>)"]);
    assert_eq!(in_callback("c2"), ["add_(i64, i64)", "score(list<f64, 1>)"]);
}

/// The bodies of the anonymous functions given as arguments in `body`.
fn callback_bodies(body: &Body) -> Vec<Body> {
    let mut found = Vec::new();
    walk_statements(&body.statements, &mut |value: &Expr| {
        if let ExprKind::StaticCallable(callee) = &value.kind
            && let Callee::Anonymous(function) = callee.as_ref()
        {
            found.push(function.body.clone());
        }
    });
    found
}

/// GEN-7, CTRL-14, FN-15: the same local is writable in its own branch
/// and outside the entry scope of a nested temporal branch. Only the
/// inner write rejects, once at the making call.
#[test]
fn nested_graph_branches_keep_their_own_entry_locals() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: i64) -> bool { when { return input > 0 } }\n",
        "const fn bump(var output: i64) { output = 1 }\n",
        "fn nested<T>(const input: T) -> i64 {\n",
        "    if predicate(input) {\n",
        "        var output = 0\n",
        "        bump(output)\n",
        "        if predicate(input) { bump(output) }\n",
        "        bump(output)\n",
        "    }\n",
        "    return 0\n",
        "}\n",
        "fn ordinary() -> i64 => nested(\"s\")\n",
        "fn bad() -> i64 => nested(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:16:20 type/binding.category CTRL-14"],
        "{}",
        checked.report
    );
}

/// ERR-9 and GEN-7: a selecting call inside a recovered group is read in
/// the declared body as the same call written without the extra token,
/// so its provisional result stays unsettled there (#1645).
#[test]
fn a_recovered_selecting_call_reads_as_written() {
    let findings = |value: &str| {
        common::check_broken(&[(
            "m.hgl",
            &format!(
                "module m\n\
                 operator predicate<T>(input: T) -> bool\n\
                 impl const fn predicate<T>(input: T) -> bool => true\n\
                 impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}\n\
                 fn through<T>(const input: T) -> bool => {value}\n\
                 fn ordinary() -> bool => through(1)\n"
            ),
        )])
        .summary()
    };
    for (recovered, written) in [
        ("(predicate(input) 1)", "(predicate(input))"),
        ("{ (predicate(input) 1) }", "{ (predicate(input)) }"),
        ("(predicate(input) + 1 2)", "(predicate(input) + 1)"),
    ] {
        assert_eq!(findings(recovered), findings(written), "{recovered}");
    }
    assert_eq!(
        findings("(predicate(input) + 1 2)"),
        ["m.hgl:5:60 operator/operator.no_candidate OPS-1"]
    );
}

/// TIME-7, TYPE-16, GEN-5: a source's `yield` is a delta or the whole as
/// the instance's types say, not as the generic reading said where they
/// were `T`: `delta<atomic<T>>` is a delta there, and at `T = Quote` it is
/// the `Quote` that arrives; `delta<T>` of a `T?` result is the nullable's
/// own delta at `T = Quote?`, and no delta at `T = i64`, where it is the
/// `i64`.
#[test]
fn an_instance_of_a_generic_source_decides_each_yield_again() {
    use Publication::{Delta, Whole};
    use hgl_analyser::hir::{Publication, Stmt};
    let checked = module(concat!(
        "struct Quote { bid: f64\n ask: f64 }\n",
        "fn win<T>(const first: T, const second: delta<atomic<T>>) -> rolling_window<T, 3> {\n",
        "    yield 1s: first\n",
        "    yield 2s: second\n",
        "}\n",
        "fn mix<T>(const whole: T, const change: delta<T>) -> T? {\n",
        "    yield 1s: whole\n",
        "    yield 2s: change\n",
        "}\n",
        "fn one<T>(const change: delta<T>) -> T? {\n",
        "    yield 1s: change\n",
        "}\n",
        "fn quotes() -> rolling_window<Quote, 3> => win(Quote(bid: 1.0, ask: 2.0), Quote(bid: 2.0, ask: 3.0))\n",
        "fn numbers() -> i64? => mix(1, 2)\n",
        "fn empty() -> tuple<>? => one<tuple<>>(())\n",
        "fn maybe() -> Quote? => one<Quote?>(delta<Quote?>())\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let yields = |caller: &str| -> Vec<Publication> {
        instance_called_by(&checked, body(&checked, caller))
            .statements
            .iter()
            .filter_map(|statement| match statement {
                Stmt::Yield { publication, .. } => Some(*publication),
                _ => None,
            })
            .collect()
    };
    assert_eq!(yields("quotes"), [Whole, Whole]);
    assert_eq!(yields("numbers"), [Whole, Whole]);
    assert_eq!(yields("empty"), [Whole]);
    assert_eq!(yields("maybe"), [Delta]);
}

/// ERR-12, GEN-5: a read a null test proved not null is `Narrowed` where
/// the instance's local is a `T?` of the read's `T`. A `V?` of a `V` that
/// is itself `i64?` is `i64?`, the test narrows nothing there, and the read
/// is the local's.
#[test]
fn an_instance_where_a_nullable_collapses_narrows_no_read() {
    let checked = module(concat!(
        "fn first<V>(zero: V?) -> V? {\n",
        "    if zero != null { return zero }\n",
        "    return null\n",
        "}\n",
        "fn plain() -> i64? => first(1)\n",
        "fn collapsed() -> i64? => first<i64?>(1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let reads = |caller: &str| -> Vec<&'static str> {
        let instance = instance_called_by(&checked, body(&checked, caller));
        let mut found = Vec::new();
        walk_statements(
            &instance.statements,
            &mut |expression: &Expr| match expression.kind {
                ExprKind::Narrowed(_) => found.push("narrowed"),
                ExprKind::Local(_) => found.push("local"),
                _ => {}
            },
        );
        found
    };
    assert_eq!(reads("plain"), ["local", "narrowed"]);
    assert_eq!(reads("collapsed"), ["local", "local"]);
}

/// TYPE-14, GEN-5: a `T` the generic body takes where a `T?` is, is marked
/// widened. An instance that makes `T` a nullable itself has the same
/// `T?` there, and the mark is gone.
#[test]
fn an_instance_where_a_nullable_collapses_widens_no_value() {
    let checked = module(concat!(
        "fn widen<T>(x: T) -> T? => x\n",
        "fn plain() -> i64? => widen(1)\n",
        "fn collapsed(x: tuple<i64, i64>?) -> tuple<i64, i64>? => widen<tuple<i64, i64>?>(x)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let marks = |caller: &str| -> Vec<bool> {
        let instance = instance_called_by(&checked, body(&checked, caller));
        let mut found = Vec::new();
        for statement in &instance.statements {
            if let Stmt::Return {
                value: Some(value), ..
            } = statement
            {
                found.push(value.widened);
            }
        }
        found
    };
    assert_eq!(marks("plain"), [true]);
    assert_eq!(marks("collapsed"), [false]);
}

/// TYPE-14, CTRL-13: a conditional that settles after its generic
/// instance is made marks the branch that is a `T` where it is a `T?`.
#[test]
fn a_settled_conditional_marks_the_branch_widened_to_it() {
    let checked = module(concat!(
        "operator predicate<T>(input: T) -> bool\n",
        "impl const fn predicate<T>(input: T) -> bool => true\n",
        "impl fn predicate(input: f64) -> bool { when { return input > 0.0 } }\n",
        "fn choose<T>(const input: T, b: bool, x: i64) -> i64? {\n",
        "    let z = if b { if predicate(input) { 1 } } else { x }\n",
        "    return z\n",
        "}\n",
        "fn chosen(b: bool, x: i64) -> i64? => choose(1, b, x)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "chosen"));
    let mut tails = Vec::new();
    walk_statements(&instance.statements, &mut |expression: &Expr| {
        if let ExprKind::If {
            otherwise: Some(otherwise),
            ..
        } = &expression.kind
        {
            let mut tail: &Expr = otherwise;
            while let ExprKind::Block {
                value: Some(inner), ..
            } = &tail.kind
            {
                tail = inner;
            }
            tails.push(tail.widened);
        }
    });
    assert_eq!(tails, [true]);
}

/// FN-15, GEN-7: a dependent member's type waits for an instance,
/// while the declaration can already check the argument's root place.
#[test]
fn a_dependent_member_argument_requires_a_place_at_declaration() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Counter { count: i64 }
const fn set_count(var n: i64) { n = 1 }

export const fn immutable_base<T>(counter: T) requires T == Counter {
    set_count(counter.count) #! name/binding.immutable FN-15
}
export const fn rvalue_base<T>(var counter: T) requires T == Counter {
    set_count((if true { counter } else { counter }).count) #! type/argument.place FN-15
}
const fn mutable_base<T>(var counter: T) requires T == Counter {
    set_count(counter.count)
}
const fn update(var counter: Counter) { mutable_base<Counter>(counter) }
"#,
    )]);
}

/// EXPR-1, GEN-5, GEN-7: replay a grouped operator once the type of
/// the conditional settles. A valid instance must have a candidate.
#[test]
fn grouped_operators_settle_in_graph_instances() {
    let checked = common::marked(&[(
        "m.hgl",
        r#"module m
operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool { when { return input > 0 } }
fn good<T>(const input: T) -> i64 {
    let chosen = if predicate(input) { 1 }
    return ((add_))(chosen, 1)
}
fn bad<T>(const input: T) -> i64 {
    let chosen = if predicate(input) { 1 }
    return (add_)(chosen, true)
}
fn admitted() -> i64 => good(1)
fn rejected() -> i64 => bad(1) #! operator/operator.no_candidate GEN-5
"#,
    )]);
    let instance = instance_called_by(&checked, body(&checked, "admitted"));
    assert!(called(&checked, &instance).contains(&"add_(i64, i64)".to_string()));
}

/// GEN-7c, GEN-13b: both domains must prove the same call.
#[test]
fn combined_declaration_trials() {
    let checked = module(
        r#"const fn only_pair<T, M>() -> bool requires T == i64 && type(M) == str => true
const fn independent<T, N>(x: T) -> bool requires T in {i64} && type(N) == str => only_pair<T, N>()
const fn wide<T, N>(x: T) -> bool requires T in {i64, f64} && type(N) == str => only_pair<T, N>()
const fn mixed<T, N>(x: T) -> bool requires T in {i64} && type(N) in {str, i64} => only_pair<T, N>()
const fn expects<const M: i64?>() -> bool requires type(M) == i64? => true
const fn fwd<const N: i64>() -> bool requires type(N) == i64 => expects<N>()
const fn used() -> bool => fwd<1>()
const fn use_pair() -> bool => independent<i64, "ok">(1)
"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:81 constraint/requires.unmet GEN-7",
            "m.hgl:5:84 constraint/requires.unmet GEN-7",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7c, FN-19b: a concrete function fixes the reflected pack.
#[test]
fn concrete_declaration_trials() {
    let checked = module(
        r#"const fn need<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R
    requires each k in arg_keys(As) { As[k] == Ps[k] } => f(...args)
const fn plus(a: i64, b: i64) -> i64 => a + b
const fn relay<...As>(args: ...{As}) -> i64 => need(plus, ...args)
const fn same_inputs<...Ps>(f: const fn(...{Ps}) -> i64, args: ...{Ps}) -> i64 => need(f, ...args)
const fn via_parameter<...As>(f: const fn(i64, i64) -> i64, args: ...{As}) -> i64 => need(f, ...args)
const fn nested<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> R
    requires each k in arg_keys(As) { tuple<As[k]> == tuple<Ps[k]> } => f(...args)
const fn via_nested<...As{1}>(args: ...{As}) -> i64 => nested(plus, ...args)
"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:48 constraint/requires.unmet GEN-7",
            "m.hgl:7:86 constraint/requires.unmet GEN-7",
            "m.hgl:10:56 constraint/requires.unmet GEN-7",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7c: a pass leaves only the conjunct naming its key to the instance.
#[test]
fn loop_declaration_trials() {
    let checked = module(
        r#"const fn scaled<const K: str, T>(value: T) -> f64 requires K in {"a", "b"} && T in {i64, f64} => 1.0
const fn scale<T>(value: T) -> f64 requires T in {i64, f64} => 1.0
const fn total<T, ...Ps>(value: T, args: ...{Ps}) -> f64 {
    var sum = 0.0
    for k in arg_keys(Ps) { sum = sum + scaled<k>(value) }
    return sum
}
const fn entries<...Ps>(args: ...{Ps}) -> f64 {
    var sum = 0.0
    for k in arg_keys(Ps) { sum = sum + scale(args[k]) }
    return sum
}
const fn either<const K: str, T>(value: T) -> f64 requires K in {"a"} || T == i64 => 1.0
const fn known<T, ...Ps>(value: T, args: ...{Ps}) -> f64
    requires T in {i64, f64} && each k in arg_keys(Ps) { Ps[k] in {i64, f64} } {
    var sum = 0.0
    for k in arg_keys(Ps) {
        sum = sum + scaled<k>(value)
        sum = sum + scale(args[k])
        sum = sum + either<k>(value)
    }
    return sum
}
"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:41 constraint/requires.unmet GEN-7",
            "m.hgl:11:41 constraint/requires.unmet GEN-7",
        ],
        "{}",
        checked.report
    );
}

/// GEN-10, GEN-29a.3–4: an expansion writes the whole pack.
#[test]
fn expansion_declaration_trials() {
    let checked = module(
        r#"const fn f<...Ts>(items: ...Ts) -> i64 => 1
const fn relay<...Us>(xs: ...Us) -> i64 => f<...Us>(1)
const fn exact<...Us>(xs: ...Us) -> i64 requires tuple<...Us> == tuple<i64, str> => f<...Us>(1, "a")
const fn every<...Us{2}>(xs: ...Us) -> i64 requires each T in types(Us) { T == i64 } => f<...Us>(1, 2)
const fn neg<...Us>(xs: ...Us) -> i64 requires !(tuple<...Us> == tuple<i64, str>) => f<...Us>(1, "a")
const fn either<...Us>(xs: ...Us) -> i64 requires tuple<...Us> == tuple<i64, str> || tuple<...Us> == tuple<> => f<...Us>(1, "a")
const fn empty<...Us>(xs: ...Us) -> i64 requires tuple<...Us> == tuple<> => f<...Us>(1)
const fn extra<...Us>(xs: ...Us) -> i64 requires tuple<...Us> == tuple<str> => f<i64, ...Us>(1, "a")
const fn echo<...Ts>(xs: tuple<...Ts>) -> tuple<...Ts> => xs
const fn pass<...Us>(xs: tuple<...Us>) -> tuple<...Us> => echo<...Us>(xs)
test passed { assert pass((1, "a")) == (1, "a") && pass(()) == () }
"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:53 type/pack.cardinality GEN-29",
            "m.hgl:5:98 type/type.mismatch EXPR-5",
            "m.hgl:5:101 type/type.mismatch EXPR-5",
            "m.hgl:6:95 type/pack.cardinality GEN-29",
            "m.hgl:7:122 type/pack.cardinality GEN-29",
            "m.hgl:8:86 type/pack.cardinality GEN-10",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7c, FN-19b: the witness has to be present in every admitted pack.
#[test]
fn witness_declaration_trials() {
    let checked = module(
        r#"const fn some<...Ts>(xs: ...Ts) -> i64 requires any T in types(Ts) { T == str } => 1
const fn keyed<const n: i64, ...Ts>(head: i64, tail: ...Ts) -> i64 requires any k in arg_keys(Ts) { n == k } => n
const fn guaranteed<...Us{2}>(xs: ...Us) -> i64 requires each k in arg_keys(Us) { k == 0 || Us[k] == str } => some(...xs)
const fn nonempty<...Us{2:3}>(xs: ...Us) -> i64 => keyed(...xs)
const fn empty_tail<...Us{1}>(xs: ...Us) -> i64 => keyed(...xs)
const fn bad<...Us{1}>(xs: ...Us) -> i64 requires each k in arg_keys(Us) { k == 0 || Us[k] == str } => some(...xs)
"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:52 constraint/requires.unmet GEN-3",
            "m.hgl:7:104 constraint/requires.unmet GEN-7",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7c, GEN-13b, EXPR-5: a receiving mark cannot supply a missing
/// size proof, including when the caller gives a known shorter list.
#[test]
fn list_size_declaration_trials() {
    for source in [
        r#"const fn two<const M: list<i64, 2>>() -> bool requires type(M) == list<i64, 2> => true
const fn relay<const N: list<i64>>() -> bool requires type(N) == list<i64> => two<N>()"#,
        r#"const fn two<const M: list<i64, 2>?>() -> bool requires type(M) == list<i64, 2>? => true
const fn known<const N: list<i64>?>() -> bool requires type(N) == list<i64>? && N == [1] => two<N>()"#,
    ] {
        let checked = module(source);
        assert!(checked.rejected, "{source}\n{}", checked.report);
        assert!(
            checked.findings.iter().any(|finding| {
                finding.at.starts_with("m.hgl:3:")
                    && matches!(
                        finding.code.as_str(),
                        "type/type.mismatch" | "constraint/requires.unmet"
                    )
            }),
            "{}",
            checked.report
        );
    }
}

/// GEN-7c, FN-19b: the witness and the forwarded value type hold together.
#[test]
fn value_trials_keep_the_proved_witness() {
    let checked = module(
        r#"const fn some<M, ...Ts>(xs: ...Ts) -> i64 requires any T in types(Ts) { T == str } && type(M) == str => 1
const fn guaranteed<N, ...Us{2}>(xs: ...Us) -> i64 requires type(N) == str && each k in arg_keys(Us) { k == 0 || Us[k] == str } => some<N>(...xs)
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-7c, GEN-13: two ordinary choices fit, but the third needs
/// another 3 × 2^9 value trials. No choice has refuted the requirement.
#[test]
fn value_trials_share_the_ordinary_trial_limit() {
    let names = (0..10).map(|i| format!("N{i}")).collect::<Vec<_>>();
    let bounds = names
        .iter()
        .skip(1)
        .map(|name| format!("type({name}) in {{i64, str}}"))
        .collect::<Vec<_>>()
        .join(" && ");
    let values = names.join(", ");
    let checked = module(&format!(
        "const fn need<T, {values}>(x: T) -> bool requires T in {{i64, str, f64}} && type(N0) in {{i64, str, f64, bool}} && {bounds} => true\n\
         const fn relay<T, {values}>(x: T) -> bool requires T in {{i64, str, f64}} && type(N0) in {{i64, str, f64}} && {bounds} => need<T, {values}>(x)"
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "constraint/requires.unmet");
    assert!(
        checked
            .report
            .contains("limit on combinations of stated requirements"),
        "{}",
        checked.report
    );
}
