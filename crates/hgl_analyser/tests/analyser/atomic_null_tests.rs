//! ERR-12, TYPE-9: null tests on atomic connections in the graph analyser.

use crate::common::{body, call_generics, call_generics_in_instances, module, monomorphise};
use hgl_analyser::hir::{Body, ExprKind, walk_statements};
use hgl_analyser::{Argument, Constant, ConstantValue, Type};

const LEG: &str = "struct Leg { id: str }
fn worth(leg: atomic<Leg>, spot: f64) -> f64 => spot
";

fn proved_reads(body: &Body) -> Vec<String> {
    let mut reads = Vec::new();
    walk_statements(&body.statements, &mut |expr| {
        if expr.is_narrowed() {
            reads.push(expr.ty.to_string());
        }
    });
    reads
}

/// ERR-12, TYPE-9: the same binding keeps its atomic boundary on the
/// non-null path, whether a field bound to a let or a parameter.
#[test]
fn guards_refine_an_atomic_payload() {
    let checked = module(&format!(
        "{LEG}\
struct Held {{
    leg: Leg? = null
    qty: f64
}}
fn field(what: atomic<Held>, spot: f64) -> f64 {{
    let leg = what.leg
    if leg != null {{ return worth(leg, spot) }}
    return 0.0
}}
fn direct(leg: atomic<Leg?>, spot: f64) -> f64 {{
    if leg != null {{ return worth(leg, spot) }}
    return 0.0
}}
fn early(leg: atomic<Leg?>, spot: f64) -> f64 {{
    if leg == null {{ return 0.0 }}
    return worth(leg, spot)
}}
fn other(leg: atomic<Leg?>, spot: f64) -> f64 {{
    if leg == null {{ return 0.0 }} else {{ return worth(leg, spot) }}
}}
fn expression(leg: atomic<Leg?>, spot: f64) -> f64 =>
    if leg != null {{ worth(leg, spot) }} else {{ 0.0 }}
"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    for name in ["field", "direct", "early", "other", "expression"] {
        assert_eq!(
            proved_reads(body(&checked, name)),
            ["atomic<Leg>"],
            "{name}"
        );
    }
}

/// TYPE-9, TYPE-14, ERR-12, FN-12: the inner nullable can be proved
/// even on an optional input. A lifted call receives its held value.
#[test]
fn a_guarded_atomic_can_feed_a_graph_or_a_lifted_call() {
    let checked = module(&format!(
        "{LEG}\
fn take(xs: atomic<list<i64>>) -> i64 => 1
fn items(xs: atomic<list<i64>?>) -> i64 => if xs != null {{ take(xs) }} else {{ 0 }}
fn optional(spot: f64, leg: atomic<Leg?>?) -> f64 =>
    if leg != null {{ worth(leg, spot) }} else {{ 0.0 }}
fn omitted(spot: f64, leg: atomic<Leg>?) -> f64 =>
    if leg != null {{ worth(leg, spot) }} else {{ 0.0 }}
const fn size(leg: Leg) -> i64 => 1
fn lifted(leg: atomic<Leg?>) -> i64 => if leg != null {{ size(leg) }} else {{ 0 }}
"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(proved_reads(body(&checked, "optional")), ["atomic<Leg>"]);
    assert!(proved_reads(body(&checked, "omitted")).is_empty());
}

/// ERR-12, TYPE-9, GEN-2: prove the payload before T is known and
/// instantiate with both a composite and a scalar.
#[test]
fn a_generic_atomic_narrows_before_substitution() {
    let checked = module(
        "struct Leg { id: str }
fn take<T>(x: atomic<T>) -> i64 => 1
fn tested<T>(x: atomic<T?>) -> i64 => if x != null { take<T>(x) } else { 0 }
fn composite(x: atomic<Leg?>) -> i64 => tested<Leg>(x)
fn scalar(x: i64?) -> i64 => tested<i64>(x)
",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(proved_reads(body(&checked, "tested")), ["atomic<T>"]);
    let program = &checked.program;
    monomorphise(program);
    let module = program.module_index("m").expect("the test module");
    let tested = program.modules[module]
        .declarations
        .iter()
        .position(|d| d.name == "tested")
        .expect("the generic graph");
    let mut reads = Vec::new();
    for &id in program.instances().of_declaration((module, tested)) {
        reads.extend(proved_reads(program.instance(id).body()));
    }
    reads.sort();
    assert_eq!(reads, ["atomic<Leg>", "i64"]);
}

/// ERR-12, TYPE-9, TYPE-14, GEN-7d: a struct bound makes the outer
/// suffix omission-only before substitution.
#[test]
fn a_struct_bound_distinguishes_omission_from_atomic_payload_nullability() {
    let checked = module(
        "fn take<T>(x: atomic<T>) -> i64 => 1
fn nullable<T>(x: atomic<T?>?) -> i64 requires T in struct =>
    if x != null { take<T>(x) } else { 0 }
fn omission_only<T>(x: atomic<T>?) -> i64 requires T in struct =>
    if x != null { take<T>(x) } else { 0 }
",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(proved_reads(body(&checked, "nullable")), ["atomic<T>"]);
    assert!(proved_reads(body(&checked, "omission_only")).is_empty());
}

/// ERR-12, TYPE-9, TYPE-14, GEN-7d: the same optional atomic
/// has a nullable scalar instance and an omission-only struct instance.
#[test]
fn an_optional_generic_atomic_refines_only_its_scalar_instance() {
    let checked = module(
        "struct Leg { id: str }
fn take<T>(x: atomic<T>) -> i64 => 1
fn optional<T>(x: atomic<T>?) -> i64 => if x != null { take<T>(x) } else { 0 }
fn composite(x: atomic<Leg>) -> i64 => optional<Leg>(x)
fn scalar(x: i64?) -> i64 => optional<i64>(x)
",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let program = &checked.program;
    monomorphise(program);
    let module = program.module_index("m").expect("the test module");
    let optional = program.modules[module]
        .declarations
        .iter()
        .position(|d| d.name == "optional")
        .expect("the optional graph");
    let instances = program.instances();
    let made = instances.of_declaration((module, optional));
    assert_eq!(made.len(), 2);
    let mut reads: Vec<_> = made
        .iter()
        .map(|&id| proved_reads(program.instance(id).body()))
        .collect();
    reads.sort();
    assert_eq!(reads, [vec![], vec!["i64".to_owned()]]);
}

/// EXPR-34, TYPE-9, TYPE-14, GEN-7d, FN-12: a hook reads the payload
/// of an optional atomic struct input. A binding of the stated parent
/// type can be narrowed in the hook (EXPR-34, condition 5).
#[test]
fn a_hook_proves_the_struct_of_a_bounded_atomic_input() {
    let checked = module(
        "abstract struct Shape { id: str }
struct Round : Shape { radius: f64 }
fn omitted<T>(x: atomic<T>?) -> f64 requires T is Shape {
    when valid(x) {
        let shape: Shape? = x
        if shape is Round { return shape.radius }
        return 0.0
    }
}
fn nullable<T>(x: atomic<T?>?) -> f64 requires T is Shape {
    when valid(x) {
        let shape: Shape? = x
        if shape is Round { return shape.radius }
        return 0.0
    }
}
",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// TYPE-18, ERR-12, ERR-14, TYPE-14, FN-12, GEN-7: replay sees the
/// same payload as a direct query, including through a whole-input alias.
/// GEN-14: the stamp takes a value of type Type.
#[test]
fn a_deferred_query_in_a_hook_captures_the_payload() {
    let checked = module(
        "struct Round { radius: f64 }
struct Stamp<const Kind: Type> { id: i64 }
const ROUND_KIND: Type = type(Round(radius: 0.0))
const INT_KIND: Type = type(1)
operator tag_of<K, X, R>(key: K, val: X) -> R
impl const fn tag_of<K, X>(key: K, val: X) -> X => val
impl const fn tag_of(key: i64, val: Round) -> i64 => 42
operator only_int_stamp<S>(s: S) -> i64
impl const fn only_int_stamp(s: Stamp<INT_KIND>) -> i64 => s.id
fn hook_query<T, K>(const key: K, x: atomic<T?>?) -> i64
    requires T in {Round} && K in {i64}
{
    when valid(x) {
        if x != null {
            let direct: Stamp<ROUND_KIND> = Stamp<type(x)>(id: 1)
            let deferred = Stamp<type(tag_of(key, x))>(id: 2)
            return direct.id + only_int_stamp(deferred)
        }
        return 0
    }
}
fn alias_query<T, K>(const key: K, x: atomic<T>?) -> i64
    requires T in {Round} && K in {i64}
{
    when valid(x) {
        let seen = x
        let direct: Stamp<ROUND_KIND> = Stamp<type(seen)>(id: 1)
        let deferred = Stamp<type(tag_of(key, seen))>(id: 2)
        return direct.id + only_int_stamp(deferred)
    }
}
",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// ERR-12, TYPE-14, TYPE-18, GEN-7d: a direct query sees the guarded
/// type and an instance-dependent query captures the same local type.
#[test]
fn queries_see_the_guarded_atomic_type_under_a_struct_bound() {
    let checked = module(
        "struct Stamp<const Kind: Type> { id: i64 }
operator items<K, R>(key: K, id: i64) -> R
impl const fn items<K>(key: K, id: i64) -> i64 => id
impl const fn items(key: i64, id: i64) -> bool => true
fn nullable<T, K>(key: K, x: atomic<T?>?) -> i64 requires T in struct {
    if x != null {
        let direct = Stamp<type(x)>(id: 1)
        let deferred = Stamp<type(items(key, Stamp<type(x)>(id: 1).id))>(id: 2)
        return direct.id + deferred.id
    }
    return 0
}
fn omission_only<T, K>(key: K, x: atomic<T>?) -> i64 requires T in struct {
    if x != null {
        let direct = Stamp<type(x)>(id: 1)
        let deferred = Stamp<type(items(key, Stamp<type(x)>(id: 1).id))>(id: 2)
        return direct.id + deferred.id
    }
    return 0
}
",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    for (name, read, captured) in [
        ("nullable", "atomic<T>", Some("atomic<T>")),
        ("omission_only", "atomic<T>?", None),
    ] {
        let body = body(&checked, name);
        let kind = |name: &str| {
            let local = body.locals.iter().find(|local| local.name == name).unwrap();
            let Type::Named { arguments, .. } = &local.ty else {
                panic!("expected a Stamp, got {:?}", local.ty);
            };
            let [Argument::Constant(Constant { value, .. })] = arguments.as_slice() else {
                panic!("expected one Type argument, got {arguments:?}");
            };
            value
        };
        let ConstantValue::Type(ty) = kind("direct") else {
            panic!("expected a resolved type query in {name}");
        };
        assert_eq!(ty.to_string(), read, "{name}");
        let ConstantValue::InstanceTypeQuery { bindings, .. } = kind("deferred") else {
            panic!("expected an instance-dependent type query in {name}");
        };
        let x = body.locals.iter().find(|local| local.name == "x").unwrap();
        let local = bindings.iter().find_map(|(at, binding)| match binding {
            Argument::Type(ty) if *at == x.at => Some(ty.to_string()),
            _ => None,
        });
        assert_eq!(local.as_deref(), captured, "{name}");
    }
}

/// ERR-12, TYPE-9: no proof before a guard, after a join or on a var.
/// A proved atomic connection still does not fit a structural parameter.
#[test]
fn only_the_proved_read_loses_its_nullability() {
    let checked = module(&format!(
        "{LEG}\
fn plain(leg: Leg) -> f64 => 1.0
fn bad(leg: atomic<Leg?>, spot: f64) -> f64 {{
    let before = worth(leg, spot)
    if leg != null {{ let wrong = plain(leg) }}
    let after = worth(leg, spot)
    var copy = leg
    if copy != null {{ return worth(copy, spot) }}
    return 0.0
}}
"
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:24 type/type.mismatch EXPR-5",
            "m.hgl:7:40 type/type.mismatch EXPR-5",
            "m.hgl:8:23 type/type.mismatch EXPR-5",
            "m.hgl:10:36 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

const SAME: &str = "struct Quote { bid: i64 }
fn same<T>(x: atomic<T>) -> atomic<T> { when { return x } }
";

/// GEN-2c, TYPE-9 (#4535): an `i64?` place takes an `i64` and an `i64?`, so
/// the argument of an `atomic<T>` decides T, and its `?` is kept. No null is
/// read on the way.
#[test]
fn an_atomic_parameter_infers_a_nullable_argument_whole() {
    let checked = module(&format!(
        "{SAME}\
fn placed(x: i64?) -> i64? => same(x)
fn local(x: i64?) -> i64? {{
    let y: i64? = same(x)
    return y
}}
fn unplaced(x: i64?) -> i64? {{
    let y = same(x)
    return y
}}
fn nested(x: i64?) -> i64? => same(same(x))
fn plain(x: i64) -> i64? => same(x)
fn quote(x: atomic<Quote?>) -> atomic<Quote?> => same(x)
fn entries(x: atomic<list<i64?>>) -> atomic<list<i64?>> => same(x)
fn rows(x: atomic<list<i64>?>) -> atomic<list<i64>?> => same(x)
fn keyed(x: atomic<dict<str, i64?>>) -> atomic<dict<str, i64?>> => same(x)
"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    for (name, expected) in [
        ("placed", vec!["i64?"]),
        ("local", vec!["i64?"]),
        ("unplaced", vec!["i64?"]),
        ("nested", vec!["i64?", "i64?"]),
        ("plain", vec!["i64"]),
        ("quote", vec!["Quote?"]),
        ("entries", vec!["list<i64?>"]),
        ("rows", vec!["list<i64>?"]),
        ("keyed", vec!["dict<str, i64?>"]),
    ] {
        assert_eq!(
            call_generics(&checked, name, "same").concat(),
            expected,
            "{name}"
        );
        walk_statements(&body(&checked, name).statements, &mut |expr| {
            assert!(!matches!(expr.kind, ExprKind::NullRead { .. }), "{name}");
        });
    }
}

/// GEN-2b, FN-11, ERR-15: the first of two arguments decides T, bare or in an
/// atomic. A connection that can be null is then rejected at a T that is not.
/// An `atomic<T?>` still takes the `?` for its own.
#[test]
fn a_nullable_connection_never_meets_a_settled_plain_parameter() {
    for (parameter, result) in [("atomic<T>", "atomic<T>"), ("T", "T")] {
        let checked = module(&format!(
            "fn pair<T>(a: {parameter}, b: {parameter}) -> {result} {{ when {{ return a }} }}
fn one<T>(x: {parameter}) -> {result} {{ when {{ return x }} }}
fn under<T>(x: atomic<T?>) -> bool {{ when {{ return x == null }} }}
fn nullable_first(v: i64, n: i64?) -> i64? => pair(n, v)
fn stripped(n: i64?) -> bool => under(n)
fn plain_first(v: i64, n: i64?) -> i64? => pair(v, n)
fn written(n: i64?) -> i64? => one<i64>(n)
fn placed(n: i64?) -> i64 => one(n)
"
        ));
        assert_eq!(
            checked.summary(),
            [
                "m.hgl:7:52 type/type.mismatch ERR-15",
                "m.hgl:8:41 type/type.mismatch ERR-15",
                "m.hgl:9:34 type/type.mismatch ERR-15",
            ],
            "{parameter}: {}",
            checked.report
        );
        let generics = |caller, callee| call_generics(&checked, caller, callee);
        assert_eq!(generics("nullable_first", "pair"), [["i64?"]]);
        assert_eq!(generics("stripped", "under"), [["i64"]]);
    }
}

/// GEN-2c, GEN-5: a candidate that takes an `atomic<T>` keeps the `?` too.
#[test]
fn an_atomic_candidate_infers_a_nullable_argument_whole() {
    let checked = module(
        "operator keep<P, R>(x: P) -> R
impl fn keep<T>(x: atomic<T>) -> atomic<T> { when { return x } }
fn placed(x: i64?) -> i64? => keep(x)
",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(call_generics(&checked, "placed", "keep"), [["i64?"]]);
}

/// GEN-2b, GEN-5: where no argument makes T nullable, an `i64?` place says the
/// payload, and an integer literal takes it (UNIT-13).
#[test]
fn a_nullable_place_decides_an_atomic_result_no_argument_does() {
    let checked = module(&format!(
        "{SAME}\
fn none<T>(n: i64) -> atomic<T> {{
    inject out
    when {{ if n < 0 {{ invalidate(out) }} }}
}}
operator held<T>(x: atomic<T>) -> atomic<T>
impl fn held<T>(x: atomic<T>) -> atomic<T> {{ when {{ return x }} }}
fn made(n: i64) -> i64? => none(n)
fn literal() -> f64? => same(1)
fn selected() -> f64? => held(1)
fn kept(x: i64?) -> i64? => held(x)
"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    for (caller, callee, expected) in [
        ("made", "none", "i64"),
        ("literal", "same", "f64"),
        ("selected", "held", "f64"),
        ("kept", "held", "i64?"),
    ] {
        assert_eq!(
            call_generics(&checked, caller, callee),
            [[expected]],
            "{caller}"
        );
    }
}

/// GEN-2b, GEN-3: a `requires` that makes T a nullable is no argument. The
/// `i64?` place says `i64` before it, which the requirement then refuses.
#[test]
fn a_requirement_does_not_decide_an_atomic_result_before_its_place() {
    let checked = module(
        "fn listed<T>(xs: list<T>) -> atomic<T> requires T is i64? {
    inject out
    when { invalidate(out) }
}
fn empty() -> i64? => listed([])
",
    );
    let summary = checked.summary();
    assert!(
        matches!(&summary[..], [one] if one.starts_with("m.hgl:6:") && one.contains("requires.unmet")),
        "{}",
        checked.report
    );
}

/// GEN-2b, FN-17: the place types the callback of an operator whose result is
/// an `atomic<T>`, where no argument makes T a nullable.
#[test]
fn a_nullable_place_types_a_callback_beside_an_atomic_result() {
    let checked = module(
        "operator apply<T>(f: const fn(T) -> T, x: atomic<T>) -> atomic<T>
impl fn apply<T>(f: const fn(T) -> T, x: atomic<T>) -> atomic<T> { when { return f(x) } }
fn literal() -> f64? => apply(fn(v) => v, 1)
fn nullable(x: i64?) -> i64? => apply(fn(v) => v, x)
",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(call_generics(&checked, "literal", "apply"), [["f64"]]);
    assert_eq!(call_generics(&checked, "nullable", "apply"), [["i64?"]]);
}

/// GEN-5d, ERR-12: a connection is not read for a candidate's bare `T`. One
/// whose `requires` refuses the nullable is no candidate.
#[test]
fn a_requirement_that_refuses_a_nullable_connection_drops_the_candidate() {
    let checked = module(
        "operator take<P, R>(x: P) -> R
impl fn take<T>(x: T) -> atomic<T> requires T in {i64} { when { return x } }
fn placed(x: i64?) -> i64? => take(x)
",
    );
    let summary = checked.summary();
    assert!(
        matches!(&summary[..], [one] if one.starts_with("m.hgl:4:") && one.contains("operator.no_candidate")),
        "{}",
        checked.report
    );
}

/// GEN-2b, GEN-3, GEN-10: a later argument can say how an earlier tuple splits.
/// The nullable that the split gives T goes before the place too.
#[test]
fn a_tuple_that_a_later_argument_splits_decides_an_atomic_result() {
    const TAKES: &str = "<T, ...As, ...Bs>(whole: tuple<...As, T, ...Bs>, \
                         front: tuple<...As>) -> atomic<T>";
    const BODY: &str = "{\n    inject out\n    when { invalidate(out) }\n}";
    let checked = module(&format!(
        "fn direct{TAKES} {BODY}
operator chosen{TAKES}
impl fn chosen{TAKES} {BODY}
fn by_function(w: tuple<str, i64?, bool>, f: tuple<str>) -> i64? => direct(w, f)
fn by_operator(w: tuple<str, i64?, bool>, f: tuple<str>) -> i64? => chosen(w, f)
"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    for (caller, callee) in [("by_function", "direct"), ("by_operator", "chosen")] {
        let generics = call_generics(&checked, caller, callee);
        assert_eq!(generics.len(), 1, "{caller}");
        assert_eq!(generics[0][0], "i64?", "{caller}");
    }
}

/// GEN-7, TYPE-9: an instance keeps what the declaration settled, though its
/// place `atomic<U?>` is then an `i64?`.
#[test]
fn an_instance_keeps_the_nullable_of_an_atomic_call() {
    let checked = module(&format!(
        "{SAME}\
fn none<T>(n: i64) -> atomic<T> {{
    inject out
    when {{ if n < 0 {{ invalidate(out) }} }}
}}
fn given<U>(x: atomic<U?>) -> atomic<U?> => same(x)
fn made<U>(n: i64) -> atomic<U?> => none(n)
fn plain<U>(n: i64) -> atomic<U> => none(n)
fn use_given(x: i64?) -> i64? => given<i64>(x)
fn use_made(n: i64) -> i64? => made<i64>(n)
fn use_plain(n: i64) -> i64? => plain<i64?>(n)
"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    for (caller, callee) in [("given", "same"), ("made", "none"), ("plain", "none")] {
        let generics = call_generics_in_instances(&checked, caller, callee);
        assert_eq!(generics, [["i64?"]], "{caller}");
    }
}
