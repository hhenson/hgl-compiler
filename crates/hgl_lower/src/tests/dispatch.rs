//! GEN-39 (GEN-39e to GEN-39g): a call of a dispatch as a switch over the number of
//! the implementation, with what each program can choose there.

use hgl_analyser::{DeclarationKind, Detail, Program};
use hgl_diagnostics::Diagnostics;

use super::{PASSES, declaration, program};
use crate::Lowered;
use crate::check::{self, Rule, Scope};
use crate::instances::CallableLimits;
use crate::selection::{Graph, Step};
use crate::services::BodyId;
use crate::sinks::each_call;
use crate::wire::{Arm, Call, Dispatched, Operand, Plan, Wired};

const LIMITS: CallableLimits = CallableLimits {
    size: 128,
    total: usize::MAX,
    depth: 16,
    growth: 16,
};

const TYPES: &str = r#"module m
abstract struct Instrument { id: str }
struct Share : Instrument {}
abstract struct Derivative : Instrument { strike: f64 }
struct Option : Derivative {}
struct Future : Derivative {}
"#;

fn with_lowered(rest: &str, then: impl FnOnce(&Lowered)) {
    let source = format!("{TYPES}{rest}");
    let program = program(&[("m.hgl", &source)]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    then(&lowered);
}

/// The position of module `m`.
fn unit(program: &Program) -> usize {
    program.module_index("m").expect("module m")
}

fn body<'a>(lowered: &'a Lowered, id: (usize, usize)) -> &'a Graph {
    let lowering = lowered.graphs.body(BodyId::Declared(id)).expect("a graph");
    &lowering.as_ref().expect("a lowered graph").graph
}

fn graph<'a>(lowered: &'a Lowered, name: &str) -> &'a Graph {
    let module = unit(lowered.program);
    let index = declaration(&lowered.program.modules[module], name);
    body(lowered, (module, index))
}

/// The graph of the candidate whose selector is an `atomic` of `taken`.
fn candidate<'a>(lowered: &'a Lowered, taken: &str) -> &'a Graph {
    let module = unit(lowered.program);
    let declared = &lowered.program.modules[module];
    let taken = format!("atomic<{taken}>");
    let index = (0..declared.declarations.len())
        .find(|&index| {
            matches!(
                declared.declarations[index].kind,
                DeclarationKind::Implementation(..)
            ) && matches!(&declared.details[index], Detail::Callable(signature)
                if signature.positional_parameters().next()
                    .is_some_and(|(_, parameter)| parameter.ty.to_string() == taken))
        })
        .expect("the candidate");
    body(lowered, (module, index))
}

/// The calls of a dispatch wired in `graph`, in order.
fn calls(lowered: &Lowered, graph: &Graph) -> Vec<Call> {
    let mut found = Vec::new();
    let mut graph = graph.clone();
    each_call(
        lowered.program,
        &lowered.instances,
        &mut graph,
        &mut |call| {
            if call.dispatch.is_some() {
                found.push(call.clone());
            }
        },
    );
    found
}

fn dispatched(lowered: &Lowered, graph: &Graph) -> Dispatched {
    let mut found = calls(lowered, graph);
    assert_eq!(found.len(), 1);
    *found.remove(0).dispatch.expect("a dispatch call")
}

/// The type that the arm which `name` takes writes for the selector.
fn taken(dispatched: &Dispatched, plan: &Plan, name: &str) -> String {
    let (_, number) = plan
        .structs
        .iter()
        .find(|(ty, _)| ty.to_string() == name)
        .expect("a struct of the program");
    selector(dispatched, &plan.arms[*number])
}

fn selector(dispatched: &Dispatched, arm: &Arm) -> String {
    arm.inputs[dispatched.selector].ty.to_string()
}

/// GEN-39a.4, GEN-39d: no implementation is needed to type this call.
#[test]
fn an_empty_plan_keeps_the_public_inputs() {
    with_lowered(
        r#"
abstract struct Item { id: str }
dispatch amount(x: atomic<Item>, tick: i64) -> i64
fn read(tick: i64, x: atomic<Item>) -> i64 => amount(tick: tick, x: x)
test quiet { assert eval read(tick: [1], x: [_]) == [] }
"#,
        |lowered| {
            let call = dispatched(lowered, graph(lowered, "read"));
            assert_eq!(call.inputs[0].to_string(), "atomic<Item>");
            assert_eq!(call.inputs[1].to_string(), "i64");
            let plan = call.plan((unit(lowered.program), Some(0))).expect("a plan");
            assert!(plan.arms.is_empty());
            assert_eq!(plan.otherwise, None);
        },
    );
}

const RUNS: &str = r#"
dispatch runs(what: atomic<Instrument>, spot: f64) -> i64 {
    state count: i64 = 0
    when valid(spot) {
        count += 1
        return count
    }
}
impl fn runs(what: atomic<Derivative>, spot: f64) -> i64 {
    state count: i64 = 10
    when valid(spot) {
        count += 1
        return count
    }
}
fn any_kind(what: atomic<Instrument>, spot: f64) -> i64 => runs(what, spot)
fn a_share(what: atomic<Share>, spot: f64) -> i64 => runs(what, spot)
test state_goes_on {
    assert eval any_kind(what: [Share(id: "a")], spot: [1.0]) == [1]
}
test before_a_value {
    assert eval a_share(what: [_, Share(id: "a")], spot: [1.0, 2.0]) == [1, 2]
}
"#;

/// GEN-39e.1–4: an option and a future have one number, so the candidate goes
/// on from one to the other. The connection is handed on as it is.
#[test]
fn an_abstract_selector_switches_by_number() {
    with_lowered(RUNS, |lowered| {
        let module = unit(lowered.program);
        let [call]: [Call; 1] = calls(lowered, graph(lowered, "any_kind"))
            .try_into()
            .expect("one call");
        let dispatched = call.dispatch.as_deref().expect("a dispatch call");
        assert_eq!(dispatched.name, "runs");
        assert_eq!(dispatched.result.as_ref().unwrap().to_string(), "i64");
        assert_eq!(dispatched.given.to_string(), "Instrument");
        assert!(matches!(
            call.inputs[dispatched.selector].from,
            Ok(Operand::Local { local: 0 })
        ));
        let plan = dispatched.plan((module, Some(0))).expect("a plan");
        assert!(plan.plain((module, Some(0))).is_none());
        assert_eq!(plan.arms.len(), 2);
        assert_eq!(plan.structs.len(), 3);
        for name in ["Option", "Future"] {
            assert_eq!(taken(dispatched, plan, name), "atomic<Derivative>");
        }
        assert_eq!(taken(dispatched, plan, "Share"), "atomic<Instrument>");
        // GEN-39f.1: the block takes a struct that the program does not know.
        let block = &plan.arms[plan.otherwise.expect("the block")];
        assert_eq!(selector(dispatched, block), "atomic<Instrument>");
        assert_eq!(block.callee.declaration(), call.callee.declaration());
        assert!(plan.rounds.is_empty());
    });
}

/// GEN-39e.5: with a concrete struct nothing is left to choose, and its
/// connection is not first taken as one of the declared parent.
#[test]
fn a_concrete_selector_is_a_plain_call() {
    with_lowered(RUNS, |lowered| {
        let program = (unit(lowered.program), Some(1));
        let [call]: [Call; 1] = calls(lowered, graph(lowered, "a_share"))
            .try_into()
            .expect("one call");
        let dispatched = call.dispatch.as_deref().expect("a dispatch call");
        assert_eq!(dispatched.given.to_string(), "Share");
        assert!(matches!(
            call.inputs[dispatched.selector].from,
            Ok(Operand::Local { local: 0 })
        ));
        let plan = dispatched.plan(program).expect("a plan");
        let only = plan.plain(program).expect("a plain call");
        assert_eq!(only.callee.declaration(), call.callee.declaration());
        assert_eq!(plan.otherwise, None);
    });
}

/// GEN-39f.2, GEN-39c.1: without a block nothing takes an unknown struct.
/// GEN-39d.1, 7: each program has the structs of its own.
#[test]
fn each_program_chooses_among_its_structs() {
    let source = r#"
dispatch fee(what: atomic<Instrument>) -> i64
impl fn fee(what: atomic<Share>) -> i64 => 1
impl fn fee(what: atomic<Derivative>) -> i64 => 2
fn charged(what: atomic<Instrument>) -> i64 => fee(what)
test plain { assert eval charged(what: [Share(id: "a")]) == [1] }
test one_more {
    struct Swap : Derivative {}
    assert eval charged(what: [Share(id: "a")]) == [1]
}
test uncalled { assert true }
"#;
    with_lowered(source, |lowered| {
        let module = unit(lowered.program);
        let dispatched = dispatched(lowered, graph(lowered, "charged"));
        let first = dispatched.plan((module, Some(0))).expect("a plan");
        let second = dispatched.plan((module, Some(1))).expect("a plan");
        assert_eq!(first.otherwise, None);
        assert_eq!((first.structs.len(), second.structs.len()), (3, 4));
        assert_eq!(taken(&dispatched, second, "Swap"), "atomic<Derivative>");
        assert!(dispatched.plan((module, Some(2))).is_none());
    });
}

/// GEN-39g.2–4, 6: the calls on a part are on a round, one with a concrete
/// struct too, and a `switch` each. The call that leads into the round is not
/// on it, and neither is one with a struct that leads nowhere.
#[test]
fn a_call_on_a_part_is_on_a_round() {
    let source = r#"
struct Lent : Instrument { on: atomic<Instrument?> = null }
struct Note : Instrument { inner: atomic<Note?> = null }
struct Warrant : Instrument { on: atomic<Share> }
dispatch worth(what: atomic<Instrument>, spot: f64) -> f64 { return spot }
fn share_worth(leg: atomic<Share>, spot: f64) -> f64 => worth(leg, spot)
impl fn worth(what: atomic<Lent>, spot: f64) -> f64 => worth(not_null(what.on), spot) - 1.0
impl fn worth(what: atomic<Note>, spot: f64) -> f64 {
    let inner = not_null(what.inner)
    return worth(inner, spot) - 1.0
}
impl fn worth(what: atomic<Warrant>, spot: f64) -> f64 => share_worth(what.on, spot) / 10.0
fn book(what: atomic<Instrument>, spot: f64) -> f64 => worth(what, spot)
test parts {
    assert eval book(what: [Lent(id: "b", on: Share(id: "a"))], spot: [5.0]) == [4.0]
}
"#;
    with_lowered(source, |lowered| {
        let program = (unit(lowered.program), Some(0));
        let rounds = |graph: &Graph| {
            let found = dispatched(lowered, graph);
            let plan = found.plan(program).expect("a plan");
            (
                plan.chooses,
                plan.rounds.contains(&program),
                plan.plain(program).is_some(),
            )
        };
        assert_eq!(rounds(candidate(lowered, "Lent")), (true, true, false));
        assert_eq!(rounds(candidate(lowered, "Note")), (false, true, false));
        assert_eq!(rounds(graph(lowered, "share_worth")), (false, false, true));
        assert_eq!(rounds(graph(lowered, "book")), (true, false, false));
        // GEN-39g.6: only the call that leads into the round opens a table.
        let enters = |graph: &Graph| {
            let found = dispatched(lowered, graph);
            let plan = found.plan(program).expect("a plan");
            plan.enters.contains(&program)
        };
        assert!(enters(graph(lowered, "book")));
        assert!(!enters(candidate(lowered, "Note")));
        assert!(!enters(graph(lowered, "share_worth")));
        // GEN-39g.4: the printed form is what the call is, not what its
        // argument alone would make of it.
        let printed = crate::print::graphs(lowered, Some(program.0));
        assert_eq!(printed.matches(" switch on a round in [").count(), 2);
        assert_eq!(printed.matches(" switch entering a round in [").count(), 1);
        assert_eq!(printed.matches(" plain in [").count(), 1);
    });
}

/// GEN-39g.3–4, 6, TIME-12: a fixed store key is checked in each caller,
/// but neither a declared body nor a generic instance specializes on it.
#[test]
fn a_fixed_store_key_preserves_the_entry_and_the_round() {
    let source = r#"
struct Note : Instrument { inner: atomic<Note?> = null }
fn mark(const key: str, spot: f64) -> f64 {
    inject global_state
    when valid(spot) {
        put(global_state, key, spot)
        return spot
    }
}
dispatch worth{const key: str = "worth"}(what: atomic<Instrument>, spot: f64) -> f64 {
    return mark(key, spot)
}
impl fn worth{const key: str}(what: atomic<Note>, spot: f64) -> f64 {
    let inner = not_null(what.inner)
    return worth{key: key}(inner, mark(key, spot)) - 1.0
}
fn book{const key: str = "worth"}(what: atomic<Note>, spot: f64) -> f64 =>
    worth{key: key}(what, mark(key, spot))
fn priced<T>{const key: str = "worth"}(what: atomic<T>, spot: f64) -> f64
    requires T == Note => worth{key: key}(what, mark(key, spot))
test parts {
    assert eval book(what: [Note(id: "a")], spot: [5.0]) == [5.0]
    assert eval priced<Note>(what: [Note(id: "b")], spot: [6.0]) == [6.0]
}
"#;
    with_lowered(source, |lowered| {
        let module = unit(lowered.program);
        let program = (module, Some(0));
        let priced = declaration(&lowered.program.modules[module], "priced");
        let [made] = lowered.instances.declared(module, priced) else {
            panic!("one instance of priced");
        };
        let body = lowered.graphs.body(BodyId::Instance(made.position()));
        let body = body.expect("a graph").as_ref().expect("a lowered graph");
        for caller in [graph(lowered, "book"), &body.graph] {
            let entry = dispatched(lowered, caller);
            let entry = entry.plan(program).expect("the call into the round");
            assert_eq!(entry.enters, [program]);
            assert!(entry.rounds.is_empty());
            assert!(entry.plain(program).is_some());
        }

        let inner = dispatched(lowered, candidate(lowered, "Note"));
        let inner = inner.plan(program).expect("the call on the round");
        assert_eq!(inner.rounds, [program]);
        assert!(inner.enters.is_empty());
        assert!(!inner.chooses && inner.arms.len() == 1);
        assert!(inner.plain(program).is_none());
    });
}

const STORE_ROUND: &str = r#"
struct Note : Instrument { inner: atomic<Note?> = null }
dispatch worth(what: atomic<Instrument>, spot: f64) -> f64 => spot
impl fn worth(what: atomic<Note>, spot: f64) -> f64 {
    let inner = not_null(what.inner)
    return worth(inner, spot) - 1.0
}

fn log_spot(const key: str, const pattern: str, spot: f64) -> f64 {
    inject global_state
    when valid(spot) {
        put(global_state, key, format(pattern, spot))
        return spot
    }
}
operator label<T>{const pattern: str = "{}"}(value: T) -> str
impl const fn label{const pattern: str}(value: i64) -> str => pattern
impl const fn label{const pattern: str}(value: f64) -> str => format(pattern, value)
const fn save<T>(store: GlobalState, const key: str, value: T)
    requires label{pattern: str}(T) -> str {
    put(store, key, label{pattern: key}(value))
}
fn saved(const key: str, spot: f64) -> f64 {
    inject global_state
    when valid(spot) {
        save(global_state, key, 1)
        return spot
    }
}
"#;

/// GEN-39g.6, FMT-3, TIME-12: a formatting pattern can have different
/// store proofs in the two passes. A conditional pattern can be read
/// solely for its store proof once the i64 implementation is selected.
#[test]
fn store_proofs_do_not_change_which_call_enters_a_round() {
    let source = r#"
fn mixed{const key: str = "price", const pattern: str = "{}"}(
    what: atomic<Note>, spot: f64
) -> f64 => worth(what, log_spot(key, pattern, spot))
fn selected{const key: str = "count"}(what: atomic<Note>, spot: f64) -> f64 =>
    worth(what, saved(key, spot))
test parts {
    assert eval mixed(what: [Note(id: "a")], spot: [5.0]) == [5.0]
    assert eval selected(what: [Note(id: "b")], spot: [6.0]) == [6.0]
}
"#;
    with_lowered(&[STORE_ROUND, source].concat(), |lowered| {
        let module = unit(lowered.program);
        let program = (module, Some(0));
        for (name, retained) in [("mixed", 1), ("selected", 0)] {
            let index = declaration(&lowered.program.modules[module], name);
            let [made] = lowered.instances.declared(module, index) else {
                panic!("one instance of {name}");
            };
            assert_eq!(made.key().constants.len(), retained);
            // The checked instance has an extra fixed input. Its store
            // route proves only the key, never the separate pattern.
            {
                let checked = lowered.program.instances();
                let ids = checked.of_declaration((module, index));
                assert!(ids.iter().any(|&id| {
                    let inputs = &checked.get(id).key().constants;
                    inputs.len() == retained + 1
                        && inputs.iter().filter(|entry| entry.store_fixed).count() == 1
                }));
            }
            let caller = lowered
                .program
                .dispatch_tables
                .iter()
                .flat_map(|table| &table.entries)
                .filter_map(|(key, _)| key.as_ref())
                .find(|key| key.declaration == (module, index))
                .expect("the caller in the round table");
            assert_eq!(caller.constants.len(), retained);
            if let [pattern] = caller.constants.as_slice() {
                assert_eq!(pattern.key, "str:2:{}");
                assert!(!pattern.store_fixed);
            }
            let body = lowered.graphs.body(BodyId::Instance(made.position()));
            let body = body.expect("a graph").as_ref().expect("a lowered graph");
            let call = dispatched(lowered, &body.graph);
            let plan = call.plan(program).expect("a call into the round");
            assert_eq!(plan.enters, [program], "{name}");
            assert!(plan.rounds.is_empty() && plan.plain(program).is_some());
        }
    });
}

/// GEN-39b.6, GEN-39g.6, FMT-3, TIME-12: the dispatch formats with
/// second and stores under first. Its implementation reverses the options
/// and selects formatting only for first through the f64 use of save. It
/// does so also where the dispatch reads neither option.
#[test]
fn the_implementation_selects_its_own_const_inputs_on_entry_to_a_round() {
    let source = r#"
fn logged(const key: str, spot: f64) -> f64 {
    inject global_state
    when valid(spot) {
        save(global_state, key, spot)
        return spot
    }
}
dispatch quote{const first: str = "first {}", const second: str = "second {}"}(
    what: atomic<Instrument>, spot: f64
) -> f64 => BLOCK
impl fn quote{const second: str, const first: str}(what: atomic<Note>, spot: f64) -> f64 =>
    worth(what, saved(second, logged(first, spot)))
fn book(what: atomic<Note>, spot: f64) -> f64 => quote(what, spot)
test parts {
    assert eval book(what: [Note(id: "a")], spot: [5.0]) == [5.0]
}
"#;
    for block in ["log_spot(first, second, spot)", "spot"] {
        let source = source.replace("BLOCK", block);
        with_lowered(&[STORE_ROUND, &source].concat(), |lowered| {
            let program = (unit(lowered.program), Some(0));
            let call = dispatched(lowered, graph(lowered, "book"));
            let plan = call.plan(program).expect("the call of quote");
            let arm = plan.plain(program).expect("the Note implementation");
            let position = arm.instance.expect("the quote instance");
            let made = lowered.instances.at(position).expect("the implementation");
            let [pattern] = made.key().constants.as_slice() else {
                panic!("only the f64 pattern specializes quote");
            };
            assert_eq!(made.signature.parameters[pattern.slot].name, "first");
            let body = lowered.graphs.body(BodyId::Instance(position));
            let body = body.expect("a graph").as_ref().expect("a lowered graph");
            let entry = dispatched(lowered, &body.graph);
            let plan = entry.plan(program).expect("the call of worth");
            assert_eq!(plan.enters, [program]);
            assert!(plan.rounds.is_empty() && plan.plain(program).is_some());
        });
    }
}

/// Lowers a round of `quote` whose implementation for `Half` formats with
/// `first`. `block` is the rest of the declaration of the dispatch, which does
/// not read the option. Checks the calls that lead in and the one on the round.
fn an_option_of_the_implementation_keeps_its_round(block: &str) {
    let source = r#"
struct Half : Instrument { inner: atomic<Half?> = null }
const fn checked(const pattern: str, spot: f64) -> f64 {
    let text = format(pattern, spot)
    if text == "none" { return 0.0 }
    return spot
}
dispatch quote{const first: str = "first {}"}(what: atomic<Instrument>, spot: f64) -> f64BLOCK
impl fn quote{const first: str}(what: atomic<Half>, spot: f64) -> f64 {
    let inner = not_null(what.inner)
    return quote(inner, checked(first, spot)) * 0.5
}
fn desk(what: atomic<Half>, spot: f64) -> f64 => quote(what, spot)
fn other(what: atomic<Half>, spot: f64) -> f64 => quote{first: "other {}"}(what, spot)
test parts {
    assert eval desk(what: [Half(id: "a")], spot: [5.0]) == [_]
    assert eval other(what: [Half(id: "a")], spot: [5.0]) == [_]
}
"#;
    with_lowered(&source.replace("BLOCK", block), |lowered| {
        let program = (unit(lowered.program), Some(0));
        // The option's value, and whether the call in that instance is on the
        // round. The call that gives another value stands before the round.
        for (name, pattern, on) in [
            ("desk", "str:8:first {}", true),
            ("other", "str:8:other {}", false),
        ] {
            let call = dispatched(lowered, graph(lowered, name));
            let plan = call.plan(program).expect("the call of quote");
            assert_eq!(plan.enters.contains(&program), on, "{name}");
            assert!(plan.rounds.is_empty(), "{name}");
            let arm = plan.plain(program).expect("the Half implementation");
            let position = arm.instance.expect("the quote instance");
            let made = lowered.instances.at(position).expect("the implementation");
            let [read] = made.key().constants.as_slice() else {
                panic!("the pattern specializes quote");
            };
            assert!(read.key.ends_with(pattern), "{}", read.key);
            let body = lowered.graphs.body(BodyId::Instance(position));
            let body = body.expect("a graph").as_ref().expect("a lowered graph");
            let inner = dispatched(lowered, &body.graph);
            let plan = inner.plan(program).expect("the call in quote");
            assert_eq!(plan.rounds.contains(&program), on, "{name}");
            assert_eq!(plan.enters.contains(&program), !on, "{name}");
            // GEN-39g.4: on the round a concrete selector is a switch too.
            assert_eq!(plan.plain(program).is_none(), on, "{name}");
        }
    });
}

/// GEN-39g.4, GEN-39g.6, FMT-3: the block does not read the option.
#[test]
fn a_block_that_does_not_read_an_option_keeps_the_round() {
    an_option_of_the_implementation_keeps_its_round(" => spot");
}

/// GEN-39g.4, GEN-39g.6, FMT-3: the dispatch has no block to read the option.
#[test]
fn a_dispatch_with_no_block_keeps_the_round_of_an_option() {
    an_option_of_the_implementation_keeps_its_round(
        r#"
impl fn quote{const first: str}(what: atomic<Share>, spot: f64) -> f64 => spot
impl fn quote{const first: str}(what: atomic<Derivative>, spot: f64) -> f64 => spot"#,
    );
}

/// GEN-39g.6, TIME-12: a store key makes no graph of its own, so a call that
/// gives another key leads into the same round.
#[test]
fn a_store_key_does_not_part_a_round() {
    let source = r#"
dispatch quote{const first: str = "a"}(what: atomic<Instrument>, spot: f64) -> f64 => BLOCK
impl fn quote{const first: str}(what: atomic<Note>, spot: f64) -> f64 {
    let inner = not_null(what.inner)
    return quote(inner, saved(first, spot))
}
fn desk(what: atomic<Note>, spot: f64) -> f64 => quote{first: "b"}(what, spot)
test parts {
    assert eval desk(what: [Note(id: "a")], spot: [5.0]) == [_]
}
"#;
    for block in ["spot", "saved(first, spot)"] {
        let source = source.replace("BLOCK", block);
        with_lowered(&[STORE_ROUND, &source].concat(), |lowered| {
            let program = (unit(lowered.program), Some(0));
            let call = dispatched(lowered, graph(lowered, "desk"));
            let plan = call.plan(program).expect("the call of quote");
            assert_eq!(plan.enters, [program], "{block}");
            let arm = plan.plain(program).expect("the Note implementation");
            let position = arm.instance.expect("the quote instance");
            let body = lowered.graphs.body(BodyId::Instance(position));
            let body = body.expect("a graph").as_ref().expect("a lowered graph");
            let inner = dispatched(lowered, &body.graph);
            let plan = inner.plan(program).expect("the call in quote");
            assert_eq!(plan.rounds, [program], "{block}");
            assert!(plan.enters.is_empty() && plan.plain(program).is_none());
        });
    }
}

/// GEN-39g.2: a function that is given counts as called where it is given,
/// though the helper never calls it. GEN-39g.6: a plain call can lead in.
#[test]
fn a_function_given_and_not_called_leads_on() {
    let source = r#"
struct Note : Instrument { inner: atomic<Note?> = null }
dispatch worth(what: atomic<Instrument>, spot: f64) -> f64 { return spot }
fn ignores(step: fn(f64) -> f64, spot: f64) -> f64 => spot
impl fn worth(what: atomic<Note>, spot: f64) -> f64 {
    let inner = not_null(what.inner)
    return ignores(fn(x: f64) => worth(inner, x), spot)
}
fn book(what: atomic<Note>, spot: f64) -> f64 => worth(what, spot)
test given {
    assert eval book(what: [Note(id: "a")], spot: [5.0]) == [5.0]
}
"#;
    with_lowered(source, |lowered| {
        let program = (unit(lowered.program), Some(0));
        let found = dispatched(lowered, graph(lowered, "book"));
        let plan = found.plan(program).expect("a plan");
        assert_eq!(plan.enters, [program]);
        assert!(plan.rounds.is_empty() && plan.plain(program).is_some());
    });
}

/// GEN-39g.4, 6: one written call is on a round in one instance of its
/// candidate and leads into it from another. Each lowered copy says its own.
#[test]
fn one_call_enters_from_one_instance_and_returns_in_another() {
    let source = r#"
struct Link : Instrument { next: atomic<Link?> = null }
struct Head : Instrument { next: atomic<Link?> = null }
dispatch depth(what: atomic<Instrument>) -> i64 { return 0 }
impl fn depth<T>(what: atomic<T>) -> i64 requires T in {Link, Head} {
    let tail = what.next
    return if tail != null { depth(tail) + 1 } else { 1 }
}
fn measure(what: atomic<Head>) -> i64 => depth(what)
test chain { assert eval measure(what: [Head(id: "a", next: Link(id: "b"))]) == [2] }
"#;
    with_lowered(source, |lowered| {
        let module = unit(lowered.program);
        let program = (module, Some(0));
        let declared = &lowered.program.modules[module].declarations;
        let candidate = declared
            .iter()
            .position(|item| matches!(item.kind, DeclarationKind::Implementation(..)))
            .expect("the candidate");
        let mut found = Vec::new();
        for instance in lowered.instances.declared(module, candidate) {
            let body = BodyId::Instance(instance.position());
            let body = lowered.graphs.body(body).expect("a graph");
            let call = dispatched(lowered, &body.as_ref().expect("a lowered graph").graph);
            let plan = call.plan(program).expect("a plan");
            found.push((
                instance.signature.parameters[0].ty.to_string(),
                plan.rounds.contains(&program),
                plan.enters.contains(&program),
            ));
        }
        found.sort();
        assert_eq!(
            found,
            [
                ("atomic<Head>".to_string(), false, true),
                ("atomic<Link>".to_string(), true, false),
            ]
        );
    });
}

/// GEN-39g.2, 6: a call in a function that a helper runs is wired in the
/// helper's instance, and is on the round there. A run's own call can lead in.
#[test]
fn a_call_in_a_function_that_a_helper_runs_is_on_the_round() {
    let source = r#"
struct Lent : Instrument { on: atomic<Instrument?> = null }
dispatch worth(what: atomic<Instrument>, n: i64) -> i64 => n
fn runs(step: fn(i64) -> i64, n: i64) -> i64 => step(n)
impl fn worth(what: atomic<Lent>, n: i64) -> i64 =>
    runs(fn(i: i64) => worth(not_null(what.on), i), n)
test direct { assert eval worth(what: [Lent(id: "a", on: Share(id: "b"))], n: [1]) == [1] }
"#;
    with_lowered(source, |lowered| {
        let module = unit(lowered.program);
        let program = (module, Some(0));
        let helper = declaration(&lowered.program.modules[module], "runs");
        let [made] = lowered.instances.declared(module, helper) else {
            panic!("one instance of the helper");
        };
        let body = lowered.graphs.body(BodyId::Instance(made.position()));
        let body = body.expect("a graph").as_ref().expect("a lowered graph");
        let plan = dispatched(lowered, &body.graph);
        assert_eq!(plan.plan(program).expect("a plan").rounds, [program]);
        // The eval calls the dispatch itself.
        let (_, evals) = lowered
            .runs
            .tests()
            .find(|(test, _)| *test == (module, 0))
            .expect("the test's runs");
        let (_, run) = &evals[0];
        let run = run.as_ref().expect("a plan").call.as_ref().expect("a call");
        let entry = run.steps.iter().find_map(|step| match step {
            Step::Wire(wire) => match &wire.what {
                Wired::Call { call } => call.dispatch.as_deref(),
                _ => None,
            },
            _ => None,
        });
        let entry = entry.expect("a dispatch call").plan(program);
        assert_eq!(entry.expect("a plan").enters, [program]);
    });
}

/// GEN-39d.1, FN-3: what only one program can choose holds a sink in that
/// program alone.
#[test]
fn one_programs_candidate_marks_no_other() {
    let source = r#"
abstract struct Lot : Instrument {}
fn note(what: atomic<Instrument>) { when { debug_print("{}", what.id) } }
dispatch counted{const size: i64 = 1}(what: atomic<Instrument>) -> i64 => size
impl fn counted{const size: i64}(what: atomic<Lot>) -> i64 {
    note(what)
    switch size { case 1: return 1 }
    return 0
}
fn guarded(open: bool, what: atomic<Instrument>) -> i64 {
    if open { return counted(what) }
    return 0
}
test without { assert eval guarded(open: [true], what: [Share(id: "a")]) == [1] }
test with_one {
    struct Crate : Lot {}
    assert eval guarded(open: [true], what: [Crate(id: "a")]) == [1]
}
"#;
    with_lowered(source, |lowered| {
        let module = unit(lowered.program);
        let guarded = graph(lowered, "guarded");
        let [Step::Selection(selection)] = guarded.body[0].steps.as_slice() else {
            panic!("a selection, not {:?}", guarded.body[0]);
        };
        let open = &selection.branches[0];
        let id = (
            module,
            declaration(&lowered.program.modules[module], "guarded"),
        );
        for (test, chosen) in [(0, false), (1, true)] {
            let program = (module, Some(test));
            assert_eq!(guarded.holds_sink_for(program), chosen);
            assert_eq!(open.body.holds_sink_for(program), chosen);
            let body = BodyId::Declared(id);
            assert!(
                lowered
                    .graphs
                    .dispatch_programs(body)
                    .unwrap()
                    .contains(&program)
            );
            assert_eq!(lowered.graphs.holds_sink_in(body, program), chosen);
        }
        assert!(!guarded.holds_sink && !open.body.holds_sink);
    });
}

/// ERR-10, FN-3, GEN-39e: a dropped call of a dispatch has an effect where its
/// block or a candidate that it can choose holds a sink, and none where
/// neither does (#4168).
#[test]
fn a_dropped_dispatch_call_warns_only_without_a_sink() {
    let source = |block: &str, candidate: &str| {
        format!(
            r#"{TYPES}fn receipt(id: str) {{ when {{ debug_print("{{}}", id) }} }}
dispatch record(what: atomic<Instrument>) -> str {block}
impl fn record(what: atomic<Share>) -> str {{
    {candidate}
    return what.id
}}
fn handle(what: atomic<Instrument>) -> str {{
    record(what)
    return "ok"
}}
test one {{ assert eval handle(what: [Share(id: "a")]) == ["ok"] }}
"#
        )
    };
    let silent = "{ return what.id }";
    let sends = "{\n    receipt(what.id)\n    return what.id\n}";
    for (block, candidate, warns) in [
        (silent, "", true),
        (sends, "", false),
        (silent, "receipt(what.id)", false),
    ] {
        let text = source(block, candidate);
        let program = program(&[("m.hgl", &text)]);
        let mut diagnostics = Diagnostics::new();
        crate::check_program(&program, LIMITS, PASSES, &mut diagnostics);
        let reports = diagnostics.as_slice().iter();
        let codes: Vec<_> = reports.map(|report| report.code.as_str()).collect();
        let expected: &[&str] = if warns { &["statement.no_effect"] } else { &[] };
        assert_eq!(codes, expected, "{text}\n{diagnostics:?}");
    }
}

/// GEN-39a.2, ERR-7: with no block a dispatch has no instance to say what
/// crosses a capture, and each entry of its pack crosses by itself.
#[test]
fn a_captured_dispatch_needs_no_block() {
    let source = r#"
dispatch total<T>(what: atomic<Instrument>, first: T, xs: ...f64) -> T
impl fn total<T>(what: atomic<Instrument2>, first: T, xs: ...f64) -> T => first
fn held(what: atomic<Instrument>, a: f64, b: f64) -> i64 => capture(total, what, 3, a, b).value
test captured {
    assert eval held(what: [Bond(id: "a")], a: [1.0], b: [2.0]) == [3]
}
"#;
    let types = "abstract struct Instrument2 : Instrument {}
struct Bond : Instrument2 {}
";
    // Every concrete struct of these tests is to be covered (GEN-39d.2).
    let rest = "impl fn total<T>(what: atomic<Share>, first: T, xs: ...f64) -> T => first
                impl fn total<T>(what: atomic<Derivative>, first: T, xs: ...f64) -> T => first
";
    with_lowered(&format!("{types}{source}{rest}"), |lowered| {
        let program = (unit(lowered.program), Some(0));
        let found = calls(lowered, graph(lowered, "held"));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].inputs.len(), 4);
        let dispatched = found[0].dispatch.as_deref().expect("a dispatch call");
        let plan = dispatched.plan(program).expect("a plan");
        assert_eq!(plan.arms.len(), 3);
        for arm in &plan.arms {
            assert_eq!(arm.inputs[1].ty.to_string(), "i64");
            assert_eq!(arm.inputs.len(), 4);
        }
    });
}

/// GEN-39c.7: a concrete struct that a candidate takes cannot reach the
/// default block, so nothing asks for the block's instance.
#[test]
fn an_unreachable_block_has_no_instance() {
    let source = r#"
dispatch kept<T>(what: atomic<Instrument>, v: T) -> T => v
impl fn kept<T>(what: atomic<Share>, v: T) -> T => v
fn a_share(what: atomic<Share>, v: i64) -> i64 => kept(what, v)
fn any_kind(what: atomic<Instrument>, v: f64) -> f64 => kept(what, v)
test both {
    assert eval a_share(what: [Share(id: "a")], v: [1]) == [1]
    assert eval any_kind(what: [Share(id: "a")], v: [1.0]) == [1.0]
}
"#;
    with_lowered(source, |lowered| {
        let module = unit(lowered.program);
        let block = declaration(&lowered.program.modules[module], "kept");
        let made = lowered.instances.declared(module, block);
        let results: Vec<_> = made
            .iter()
            .map(|made| made.signature.parameters[1].ty.to_string())
            .collect();
        assert_eq!(results, ["f64"]);
    });
}

/// GEN-39g.6: the ordinary values that a call gives tell its layouts apart.
#[test]
fn a_call_names_the_values_of_its_layout() {
    let source = r#"
dispatch sized{const size: i64 = 1}(what: atomic<Instrument>, spot: f64) -> i64 => size
fn both(what: atomic<Instrument>, spot: f64) -> i64 => sized{size: 2}(what, spot)
test values { assert eval both(what: [Share(id: "a")], spot: [1.0]) == [2] }
"#;
    with_lowered(source, |lowered| {
        let found = calls(lowered, graph(lowered, "both"));
        let values: Vec<_> = found[0].layout_values().collect();
        assert_eq!(values.len(), 1);
        assert!(matches!(values[0].from, Ok(Operand::Value { .. })));
    });
}

/// GEN-39e.6: two equal calls have a graph each, so they are two steps.
/// GEN-2, GEN-39b.6, FN-18: an arm is the instance for the call's generic
/// arguments, and takes the options by name in its own order.
#[test]
fn an_arm_is_an_instance_with_its_own_order() {
    let source = r#"
dispatch scaled<T>{rate: f64 = 1.0, lift: i64 = 0}(what: atomic<Instrument>, v: T) -> T => v
impl fn scaled<T>{lift: i64, rate: f64}(what: atomic<Share>, v: T) -> T
    requires add_(T, T) -> T => v + v
fn whole(what: atomic<Instrument>, v: i64) -> i64 => scaled(what, v) + scaled(what, v)
fn real(what: atomic<Instrument>, v: f64) -> f64 => scaled{rate: 2.0}(what, v)
test both {
    assert eval whole(what: [Share(id: "a")], v: [1]) == [4]
    assert eval real(what: [Share(id: "a")], v: [1.0]) == [2.0]
}
"#;
    with_lowered(source, |lowered| {
        let program = (unit(lowered.program), Some(0));
        let mut instances = Vec::new();
        for (name, count) in [("whole", 2), ("real", 1)] {
            let found = calls(lowered, graph(lowered, name));
            assert_eq!(found.len(), count);
            let dispatched = found[0].dispatch.as_deref().expect("a dispatch call");
            let plan = dispatched.plan(program).expect("a plan");
            let share = plan
                .structs
                .iter()
                .find(|(ty, _)| ty.to_string() == "Share");
            let arm = &plan.arms[share.expect("a share").1];
            let instance = arm.instance.and_then(|index| lowered.instances.at(index));
            let instance = instance.expect("the candidate's instance");
            let public = &lowered.program.modules[program.0];
            let Detail::Callable(public) = &public.details[declaration(public, "scaled")] else {
                panic!("a dispatch has a signature");
            };
            for (input, declared) in arm.inputs.iter().zip(&public.parameters) {
                let parameter = &instance.signature.parameters[input.parameter];
                assert_eq!(parameter.name, declared.name);
                assert_eq!(parameter.ty, input.ty);
            }
            assert_eq!(arm.result, instance.signature.result);
            instances.push(instance.position());
        }
        assert_ne!(instances[0], instances[1]);
    });
}

/// GEN-39e.7, FN-3: a call holds a sink where one of its arms does.
#[test]
fn a_call_holds_the_sink_of_an_arm() {
    let source = r#"
fn note(what: atomic<Instrument>) { when { debug_print("{}", what.id) } }
dispatch picked{const choice: i64 = 1}(what: atomic<Instrument>) -> i64 => choice
impl fn picked{const choice: i64}(what: atomic<Share>) -> i64 {
    switch choice { case 1: return 1 }
    return 0
}
impl fn picked{const choice: i64}(what: atomic<Derivative>) -> i64 {
    note(what)
    return 2
}
fn any_kind(what: atomic<Instrument>) -> i64 => picked(what)
fn a_share(what: atomic<Share>) -> i64 => picked(what)
test chosen {
    assert eval any_kind(what: [Share(id: "a")]) == [1]
    assert eval a_share(what: [Share(id: "a")]) == [1]
}
"#;
    with_lowered(source, |lowered| {
        let program = (unit(lowered.program), Some(0));
        assert!(graph(lowered, "any_kind").holds_sink_for(program));
        assert!(!graph(lowered, "a_share").holds_sink_for(program));
    });
}

/// GEN-39e.7, FN-3, CTRL-5: wiring evaluates each candidate that a call can
/// choose, so what follows a returning selection makes the calls of them all once.
#[test]
fn a_candidates_store_call_is_made_once_in_each_copy() {
    let source = r#"
const fn kept(store: GlobalState) -> i64 {
    put(store, "k", 1)
    return 2
}
dispatch stores(what: atomic<Instrument>) -> i64 => 1
impl fn stores(what: atomic<Derivative>) -> i64 {
    inject global_state
    return kept(global_state)
}
dispatch plain(what: atomic<Instrument>) -> i64 => 1
impl fn plain(what: atomic<Derivative>) -> i64 => 2
fn after(a: bool, b: bool, what: atomic<Instrument>) -> i64 {
    if a { if b { return 0 } }
    return stores(what)
}
fn quiet(a: bool, b: bool, what: atomic<Instrument>) -> i64 {
    if a { if b { return 0 } }
    return plain(what)
}
test both {
    assert eval after(a: [false], b: [false], what: [Share(id: "a")]) == [1]
    assert eval quiet(a: [false], b: [false], what: [Share(id: "a")]) == [1]
}
"#;
    with_lowered(source, |lowered| {
        for (name, shared) in [("after", true), ("quiet", false)] {
            let graph = graph(lowered, name);
            let [Step::Selection(selection)] = graph.body[0].steps.as_slice() else {
                panic!("a selection, not {:?}", graph.body[0]);
            };
            assert_eq!(selection.shared.is_some(), shared, "{name}");
        }
    });
}

/// GEN-39e: the checker finds a struct whose number no arm has.
#[test]
fn a_number_without_an_arm_is_found() {
    with_lowered(RUNS, |lowered| {
        let mut broken = graph(lowered, "any_kind").clone();
        let scope = Scope {
            locals: 2,
            inputs: 0,
        };
        assert!(check::graph(&broken, scope).is_ok());
        each_call(
            lowered.program,
            &lowered.instances,
            &mut broken,
            &mut |call| {
                let dispatched = call.dispatch.as_mut().expect("a dispatch call");
                dispatched.plans[0].structs[0].1 = 2;
            },
        );
        let found = check::graph(&broken, scope).expect_err("a broken plan");
        assert!(found.iter().any(|broken| broken.rule == Rule::Dispatched));
    });
}

/// GEN-39c,e: one candidate with a distinct binding for each child.
#[test]
fn many_generic_dispatch_bindings_keep_first_use_order() {
    use hgl_analyser::hir::{ExprKind, walk_statements};
    use hgl_analyser::{DispatchArm, DispatchTarget};

    let mut source =
        String::from("module m\nabstract struct Item {}\nabstract struct Group : Item {}\n");
    for i in 0..200 {
        source.push_str(&format!("struct Child{i} : Group {{}}\n"));
    }
    source.push_str(
        "dispatch tag(x: atomic<Item>) -> i64
impl fn tag<T>(x: atomic<T>) -> i64 requires T is Group => 1
fn apply(x: atomic<Item>) -> i64 => tag(x)
test one { assert eval apply(x: [Child0()]) == [1] }
",
    );
    let program = program(&[("m.hgl", &source)]);
    let table = &program.dispatch_tables[0];
    DispatchTarget::take_comparisons();
    let implementations = table.implementations();
    assert_eq!(DispatchTarget::take_comparisons(), 0);
    assert_eq!(implementations.len(), 200);
    for (target, (_, choice)) in implementations.iter().zip(&table.choices) {
        assert_eq!(*target, choice);
    }

    // GEN-39c,e: calibrate the counter on the former prefix search for
    // distinct targets, then the full membership search up to each hit.
    DispatchTarget::take_comparisons();
    for (i, target) in implementations.iter().enumerate() {
        assert!(!implementations[..i].contains(target));
    }
    assert_eq!(DispatchTarget::take_comparisons(), 19_900);
    for target in &implementations {
        assert!(implementations.contains(target));
    }
    assert_eq!(DispatchTarget::take_comparisons(), 20_100);

    let instances = super::typed(&program, LIMITS);
    let mut plans = Vec::new();
    walk_statements(
        &super::body(&program, "m", "apply").statements,
        &mut |expr| {
            if let ExprKind::Call {
                callee, arguments, ..
            } = &expr.kind
            {
                DispatchTarget::take_comparisons();
                let chosen = instances.chosen(&program, callee, arguments);
                assert_eq!(DispatchTarget::take_comparisons(), 0);
                assert_eq!(chosen.len(), 1);
                assert_eq!(chosen[0].bodies.len(), 200);

                DispatchArm::take_comparisons();
                plans.extend(hgl_analyser::dispatch_choices(&program, callee, arguments));
                assert_eq!(DispatchArm::take_comparisons(), 0);
            }
        },
    );
    assert_eq!(plans.len(), 1);
    let plan = &plans[0];
    assert_eq!(plan.arms.len(), 200);
    assert!(plan.structs.iter().map(|(_, slot)| *slot).eq(0..200));
    // The former arm numbering searched all earlier arms for each binding.
    for (i, arm) in plan.arms.iter().enumerate() {
        assert!(!plan.arms[..i].contains(arm));
    }
    assert_eq!(DispatchArm::take_comparisons(), 19_900);
}
