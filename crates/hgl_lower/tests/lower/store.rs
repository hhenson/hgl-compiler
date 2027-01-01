//! Store-key projection from analysed node bodies (CAP-6, TIME-8).

use hgl_analyser::hir::{Expr, ExprKind, Value};
use hgl_analyser::{Detail, Program};

use hgl_lower::instances::{CallableLimits, Instances};
use hgl_lower::store::Keys;

use super::{declaration, program, typed};

const SOURCE: &str = r#"
module m

const known: str = "known.key"

fn source_keys() {
    inject global_state
    when {
        put(global_state, "literal.key", 1)
        put(global_state, known, 1)
    }
}

fn configured(const unused: str, const direct_key: str) {
    inject global_state
    when { put(global_state, direct_key, 1) }
}

const fn save(store: GlobalState, const key: str) { put(store, key, 1) }
const fn relay(store: GlobalState, const forwarded: str) { save(store, forwarded) }

fn one_helper(const one_key: str) {
    inject global_state
    when { save(global_state, one_key) }
}

fn two_helpers(const unused: str, const two_key: str) {
    inject global_state
    stop { relay(global_state, two_key) }
    when {}
}

const fn save_with_suffix(store: GlobalState, const prefix: str, const suffix: str = ".suffix") {
    put(store, prefix + suffix, 1)
}

fn defaulted(const key_prefix: str) {
    inject global_state
    when { save_with_suffix(global_state, key_prefix) }
}

const fn grow(store: GlobalState, depth: i64, const key: str) {
    if depth == 0 { put(store, key, 1) }
    else { grow(store, depth - 1, key + ".next") }
}

fn changing_in_cycle(const key: str) {
    inject global_state
    when { grow(global_state, 2, key) }
}

const fn cycle_first(store: GlobalState, depth: i64, const steady: str, const changing: str) {
    put(store, steady, 1)
    put(store, changing, 1)
    if depth > 0 { cycle_second(store, depth - 1, steady, changing + ".next") }
}

const fn cycle_second(store: GlobalState, depth: i64, const kept: str, const grown: str) {
    cycle_first(store, depth, kept, grown)
}

fn cyclic(const fixed_key: str, const moving_key: str) {
    inject global_state
    when { cycle_first(global_state, 2, fixed_key, moving_key) }
}

fn record(const own_key: str) {
    inject global_state
    when { put(global_state, own_key, 1) }
}
"#;

fn keys(program: &Program, instances: &Instances, module: usize, name: &str) -> Keys {
    let unit = &program.modules[module];
    let index = declaration(unit, name);
    let Detail::Callable(signature) = &unit.details[index] else {
        panic!("fixture {name} is callable");
    };
    Keys::of(
        program,
        instances,
        module,
        index,
        signature,
        unit.bodies[index].as_ref().expect("fixture body"),
    )
}

fn assert_setting(key: &Expr, slot: usize, spelling: &str) {
    assert!(matches!(key.kind, ExprKind::Local(found) if found == slot));
    assert_eq!(&SOURCE[key.at.span.range()], spelling);
}

// CAP-6, TIME-8: source-known keys need no attachment check. A const
// setting gives the projection its slot and source location, including
// when one or two value helpers forward it to the operation.
#[test]
fn projects_const_settings_through_helpers() {
    let program = program(&[("m.hgl", SOURCE)]);
    let instances = typed(&program, CallableLimits::default());
    let module = program.module_index("m").unwrap();
    assert!(
        keys(&program, &instances, module, "source_keys")
            .values
            .is_empty()
    );
    for (name, slot, spelling) in [
        ("configured", 1, "direct_key"),
        ("one_helper", 0, "one_key"),
        ("two_helpers", 1, "two_key"),
    ] {
        let plan = keys(&program, &instances, module, name);
        let [key] = plan.values.as_slice() else {
            panic!("{name} must project one key");
        };
        assert_setting(key, slot, spelling);
    }
}

// CAP-6, TIME-8, UNIT-7: the omitted suffix is part of the projected
// expression, alongside the setting that supplies the prefix.
#[test]
fn uses_a_helpers_default_in_a_projected_key() {
    let program = program(&[("m.hgl", SOURCE)]);
    let instances = typed(&program, CallableLimits::default());
    let module = program.module_index("m").unwrap();
    let plan = keys(&program, &instances, module, "defaulted");
    let [key] = plan.values.as_slice() else {
        panic!("the defaulted call must project one key");
    };
    assert_eq!(&SOURCE[key.at.span.range()], "prefix + suffix");
    let mut leaves = Vec::new();
    key.walk(&mut |part| match &part.kind {
        ExprKind::Local(_) => {
            assert_setting(part, 0, "key_prefix");
            leaves.push("key_prefix");
        }
        ExprKind::Literal(Value::Str(text)) if text == ".suffix" => leaves.push(".suffix"),
        _ => {}
    });
    assert_eq!(leaves, ["key_prefix", ".suffix"]);
}

// CAP-6, TIME-12: keys that change in a direct or mutual recursion are
// checked by their operations. The same route can still fix a key.
#[test]
fn leaves_changing_keys_to_the_operation() {
    let program = program(&[("m.hgl", SOURCE)]);
    let instances = typed(&program, CallableLimits::default());
    let module = program.module_index("m").unwrap();
    assert!(
        keys(&program, &instances, module, "changing_in_cycle")
            .values
            .is_empty()
    );
    let plan = keys(&program, &instances, module, "cyclic");
    let [key] = plan.values.as_slice() else {
        panic!("only the key the cycle preserves is projected");
    };
    assert_setting(key, 0, "fixed_key");
}

// CAP-6, CRUN-8: only core's recorder is exempt from key checks.
#[test]
fn identifies_the_core_recorder() {
    let program = program(&[("m.hgl", SOURCE)]);
    let instances = typed(&program, CallableLimits::default());
    let core = keys(&program, &instances, program.core().unwrap(), "record");
    assert!(core.recorder);
    assert!(core.values.is_empty());

    let module = program.module_index("m").unwrap();
    let user = keys(&program, &instances, module, "record");
    assert!(!user.recorder);
    let [key] = user.values.as_slice() else {
        panic!("a user function named record still checks its key");
    };
    assert_setting(key, 0, "own_key");
}
