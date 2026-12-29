//! ERR-12, TYPE-9: null tests on atomic connections in the graph analyser.

use crate::common::{body, module, monomorphise};
use hgl_analyser::hir::{Body, walk_statements};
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
