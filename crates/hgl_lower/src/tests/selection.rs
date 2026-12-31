//! A graph's `if` and `switch` over a connection, as the selection
//! lowering gives a target (CTRL-2, CTRL-3, CTRL-5, CTRL-6, CTRL-13,
//! CTRL-14, FN-9).

use hgl_analyser::hir::{Body, Expr, ExprKind, LabelValue, Stmt, ValueCategory};
use hgl_analyser::{LocalKind, Program};

use crate::instances::{CallableLimits, Instances};
use crate::reasons;
use crate::selection::{
    self, Form, Key, Output, Selected, Selection, Site, Step, Unwritten, continuation_arms,
};
use crate::statement::{Ordinary, Statement, lower_with_rest as lower};
use crate::wire::{Operand, Wire, Wired};

use super::{body, program, signature, value};

mod bodies;
mod choice;
mod wire;

/// A graph's site before statement `index` of `name`'s body: the locals
/// with a value there are its parameters and what the statements before
/// give one; a connection is a temporal parameter or a local of that
/// category.
struct At<'p> {
    program: &'p Program,
    instances: Instances,
    readers: crate::wire::readers::Collector,
    body: &'p Body,
    bound: Vec<usize>,
    is_connection: Box<dyn Fn(usize) -> bool>,
    result: Option<hgl_analyser::Type>,
}

impl<'p> At<'p> {
    fn new(program: &'p Program, name: &str, index: usize) -> Self {
        Self::of(program, name, index, body(program, "m", name))
    }

    /// The same of another form of the body.
    fn of(program: &'p Program, name: &str, index: usize, body: &'p Body) -> Self {
        let signature = signature(program, "m", name);
        let mut bound: Vec<usize> = (0..body.locals.len())
            .filter(|&local| body.locals[local].kind == LocalKind::Parameter)
            .collect();
        for statement in &body.statements[..index] {
            if let Stmt::Declare {
                local,
                value: Some(_),
            }
            | Stmt::Assign { local, .. }
            | Stmt::Inject { local, .. } = statement
            {
                bound.push(*local);
            }
        }
        let connections: Vec<bool> = (0..body.locals.len())
            .map(|local| {
                signature
                    .parameters
                    .get(local)
                    .is_some_and(|parameter| !parameter.constant)
                    || body.locals[local].category == ValueCategory::Connection
            })
            .collect();
        let instances = crate::tests::typed(
            program,
            CallableLimits {
                size: 128,
                total: usize::MAX,
                depth: 16,
                growth: 16,
            },
        );
        Self {
            program,
            readers: crate::wire::readers::Collector::default(),
            instances,
            body,
            bound,
            is_connection: Box::new(move |local| connections[local]),
            result: signature.result.clone(),
        }
    }

    fn site(&self, unrolled: bool, result: bool) -> Site<'_> {
        Site {
            program: self.program,
            instances: &self.instances,
            locals: &self.body.locals,
            statements: &self.body.statements,
            hoisted: &[],
            bound: &self.bound,
            is_connection: &self.is_connection,
            readers: &self.readers,
            unrolled,
            result: self.result.as_ref().filter(|_| result),
            passes: crate::tests::PASSES,
        }
    }

    fn local(&self, name: &str) -> usize {
        self.body
            .locals
            .iter()
            .position(|local| local.name == name)
            .unwrap_or_else(|| panic!("local {name}"))
    }

    fn locals(&self, names: &[&str]) -> Vec<usize> {
        names.iter().map(|name| self.local(name)).collect()
    }

    /// Statement `index`, lowered where it stands.
    fn lower(&self, index: usize) -> Statement {
        self.lower_with(index, false, true)
    }

    fn lower_with(&self, index: usize, unrolled: bool, result: bool) -> Statement {
        let statements = &self.body.statements;
        statement(
            &self.site(unrolled, result),
            &statements[index],
            &statements[index + 1..],
        )
    }
}

/// A statement of the graph itself, whose `return` is the graph's.
fn statement(site: &Site, statement: &Stmt, rest: &[Stmt]) -> Statement {
    lower(site, statement, rest, false)
}

/// The one step of a statement, and whether what follows is in it.
fn step(walked: Statement) -> (Step, bool) {
    let Ok([step]) = <[Step; 1]>::try_from(walked.steps) else {
        panic!("a statement of one step")
    };
    (step, walked.ends)
}

fn selection(walked: Statement) -> (Selection, bool) {
    match step(walked) {
        (Step::Selection(selection), ends) => (selection, ends),
        _ => panic!("a selection"),
    }
}

fn unwritten(walked: Statement) -> (Unwritten, bool) {
    match step(walked) {
        (Step::Refused { error, .. }, ends) => (
            Unwritten {
                at: error.at,
                reason: error.reason,
            },
            ends,
        ),
        other => panic!("expected refusal, got {other:?}"),
    }
}

/// A statement rewritten with what follows it (CTRL-5).
fn continued(at: &At, index: usize) -> Stmt {
    let (given, ends) = step(at.lower(index));
    assert!(ends && matches!(given, Step::Choice(_) | Step::Block(_)));
    let statements = &at.body.statements;
    match selection::statement(
        &at.site(false, true),
        &statements[index],
        &statements[index + 1..],
        None,
        false,
    ) {
        Some(Selected::Again(statement)) => *statement,
        _ => panic!("expected a rewritten statement"),
    }
}

/// True where the statement is a run of steps that ends in a wire: its
/// returning `if` stays a value.
fn wires(walked: &Statement) -> bool {
    !walked.ends && matches!(walked.steps.last(), Some(Step::Wire(_)))
}

const SOURCE: &str = r#"module m
fn route_of(route: str, left: i64, right: i64, fallback: i64) -> i64 {
    var selected = fallback
    switch route {
        case "left": selected = left
        case "right": selected = right
        default: selected = fallback
    }
    return selected
}
fn unmatched(route: str, value: i64) -> i64 {
    var out = value
    switch route {
        case "a": out = value + 1
    }
    return out
}
fn bypass(open: bool, divisor: f64) -> f64 {
    if open { return divisor }
    return divisor * 2.0
}
fn inside(enabled: bool, value: i64) -> i64 {
    return if enabled { value }
}
fn either(rising: bool, price: i64) -> i64 {
    var chosen: i64
    if rising { chosen = price + 1 } else { chosen = price - 1 }
    return chosen
}
fn configured(open: bool, const scale: i64, value: i64) -> i64 {
    if open { return value * scale }
    return value
}
fn two(open: bool, x: i64, y: i64) -> i64 {
    var a = x
    var b = y
    if open { a = y
        b = x }
    return a + b
}
fn sink(open: bool, value: i64) {
    if open { record(value) }
}
fn record(value: i64) {}
fn skipped(skip: bool, input: i64) {
    if skip { return }
    record(input)
}
fn skipped_rebinds(skip: bool, input: i64) {
    var x = input
    if skip { return }
    x = x + 1
    record(x)
}
fn skipped_counts(skip: bool, input: i64) {
    var n = 1
    if skip { return }
    n = n + 1
    record(input + n)
}
const fn bump(var n: i64) { n = n + 1 }
fn skipped_bumps(skip: bool, input: i64) {
    var n = 1
    if skip { return }
    bump(n)
    record(input + n)
}
fn switched_writes(mode: i64, input: i64) {
    var x = input
    var n = 1
    switch mode {
        case 0: return
        default: let selected = mode
    }
    x = x + n
    bump(n)
    record(x + n)
}
fn early(open: bool, value: i64) -> i64 {
    let v = if open { return value } else { value + 5 }
    return v * 2
}
const fn checked(input: i64) -> result<i64, error> {
    if input < 0 { return err(error(message: "negative", code: "convert.invalid")) }
    return ok(input)
}
fn observed(select: bool, const input: i64) -> i64 {
    if select {
        let value: i64 = checked(input)
        return value
    }
    return 0
}
fn doubled(x: i64) -> i64 => x * 2
fn summed(a: i64, b: i64) -> i64 => a + b
fn nested_return(flag: bool, value: i64) -> i64 {
    return doubled(if flag { return 1 } else { value })
}
fn acting_first(flag: bool, value: i64) -> i64 {
    return summed(doubled(value), if flag { return 1 } else { value })
}
const LIMIT: i64 = 7
fn placed(const zone: timezone, value: i64) -> i64 => value
fn branch_writes(flag: bool, first: i64, other: i64) -> i64 {
    var current = first
    return summed(current, if flag { return 1 } else {
        current = other
        other
    })
}
fn condition_writes(flag: bool, first: i64, other: i64) -> i64 {
    var current = first
    return summed(current, if ({
        current = other
        flag
    }) { return 1 } else { other })
}
fn constant_first(flag: bool, value: i64) -> i64 {
    return summed(LIMIT, if flag { return 1 } else { value })
}
fn zoned_first(flag: bool, value: i64) -> i64 {
    return placed(@[Europe/London], if flag { return 1 } else { value })
}
const fn twice(x: i64) -> i64 => x * 2
fn ordinary_value(flag: bool) -> i64 {
    return twice(if flag { return 1 } else { 7 })
}
fn zoned_after(flag: bool, value: i64) -> i64 {
    return placed(value: if flag { return 1 } else { value }, zone: @[Nowhere/Atlantis])
}
fn zoned(value: i64) -> i64 => placed(@[Nowhere/Atlantis], value)
fn zoned_inside(flag: bool, value: i64) -> i64 {
    return summed(if flag { return 1 } else { value }, zoned(value))
}
fn graph_after(flag: bool, value: i64) -> i64 {
    return summed(if flag { return 1 } else { value }, doubled(value))
}
fn zoned_outer(flag: bool, value: i64) -> i64 {
    return zoned(if flag { return 1 } else { value })
}
fn zoned_around(flag: bool, value: i64) -> i64 {
    return summed(zoned(if flag { return 1 } else { value }), value)
}
fn zoned_continuing(flag: bool, value: i64) -> i64 {
    return doubled(if flag { return 1 } else { placed(@[Nowhere/Atlantis], value) })
}
fn zoned_branch_call(flag: bool, value: i64) -> i64 {
    return doubled(if flag { return 1 } else { zoned(value) })
}
fn zoned_branch_statement(flag: bool, value: i64) -> i64 {
    return doubled(if flag { return 1 } else {
        let placed_value = zoned(value)
        placed_value
    })
}
fn refused_inside(const outer: bool, flag: bool, value: i64) -> i64 {
    if outer { record(summed(doubled(value), if flag { return 1 } else { value })) }
    return value
}
fn hoisted(flag: bool, value: i64) -> i64 {
    return doubled(if flag { return 1 } else {
        let shifted = value + 1
        shifted
    })
}
fn continued_if(const outer: bool, inner: bool, value: i64) -> i64 {
    if outer { if inner { return value } }
    return value + 1
}
fn continued_switch(const outer: i64, inner: bool, value: i64) -> i64 {
    switch outer { case 1: if inner { return value }
        default: record(value) }
    return value + 1
}
fn case_local(route: i64, value: i64) -> i64 {
    switch route { default: let named = value }
    return named
}
fn used_var(enabled: bool, value: i64) -> i64 {
    var outside = value
    return if enabled { outside = value
        value } else { outside }
}
fn stored(pulse: i64) -> i64 {
    inject global_state
    put(global_state, "visits", 1)
    return pulse
}
fn apply_graph(step: fn(i64) -> i64, pulse: i64) -> i64 => step(pulse)
fn store_and_node(enabled: bool, pulse: i64) -> i64 {
    if enabled { return apply_graph(stored, pulse) }
    return pulse
}
fn choose_anonymous(enabled: bool, pulse: i64) -> i64 {
    if enabled { return apply_graph(fn(x: i64) -> i64 {
        inject global_state
        put(global_state, "visits", 1)
        return x
    }, pulse) }
    return pulse
}
fn choose_aliases(enabled: bool, pulse: i64) -> i64 {
    inject global_state
    let first = global_state
    let second = global_state
    if enabled {
        put(first, "visits", 1)
        put(second, "visits", 2)
        return pulse
    }
    return pulse
}
"#;

/// CTRL-6, CTRL-14, CTRL-15: a `switch` that assigns a `var` in each case
/// is a selection that gives it; every branch takes the connections any
/// reads, whole, in the order of the locals (CTRL-7), and gives the `var`
/// as it leaves it.
#[test]
fn a_switch_that_assigns_a_var_gives_it() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "route_of", 1);
    let (selection, ends) = selection(at.lower(1));
    assert!(!ends);
    assert_eq!(selection.form, Form::Switch);
    assert_eq!(selection.gives, [Output::Var(at.local("selected"))]);
    assert_eq!(
        selection.captures.inputs,
        at.locals(&["left", "right", "fallback", "selected"])
    );
    assert!(selection.captures.configured.is_empty());
    let keys: Vec<_> = selection
        .branches
        .iter()
        .map(|branch| match &branch.key {
            Key::Label(..) => "label",
            Key::Default => "default",
            _ => "other",
        })
        .collect();
    assert_eq!(keys, ["label", "label", "default"]);
    for branch in &selection.branches {
        assert!(
            matches!(branch.sources.as_slice(), [Operand::Local { local }] if *local == at.local("selected"))
        );
        assert!(branch.declares.is_empty());
    }
}

/// CTRL-6: "An unmatched selector uses default or fails": a `switch` with
/// no `default` has an unmatched branch last, which composes nothing.
#[test]
fn a_switch_with_no_default_has_an_unmatched_branch() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "unmatched", 1);
    let (selection, _) = selection(at.lower(1));
    let last = selection.branches.last().expect("branches");
    assert!(matches!(last.key, Key::Unmatched));
    assert!(last.body.body.is_empty() && last.declares.is_empty() && last.sources.is_empty());
}

/// CTRL-14: a `return` with no value in a graph with a result gives a
/// connection that never ticks (hgl-compiler#2378).
#[test]
fn a_bare_return_gives_a_silent_result() {
    let program = program(&[(
        "m.hgl",
        "module m\nfn gate(open: bool, x: i64) -> i64 {\n    if open { return }\n    return x\n}\n",
    )]);
    let at = At::new(&program, "gate", 0);
    let (selection, ends) = selection(at.lower(0));
    assert!(ends);
    let result = Output::Returned(at.result.clone().unwrap());
    assert_eq!(selection.gives, std::slice::from_ref(&result));
    let [Statement { steps, .. }] = selection.branches[0].body.body.as_slice() else {
        panic!("{:?}", selection.branches[0].body.body)
    };
    assert!(matches!(
        steps.as_slice(),
        [Step::Wire(crate::wire::Wire {
            what: crate::wire::Wired::Silent { .. },
            gives: Some(given),
            ..
        })] if *given == result
    ));
}

/// CTRL-6, CTRL-11: a `switch` on a `bool` with both labels and no
/// `default` always returns, and a wiring-time one emits no unmatched
/// arm (hgl-compiler#2389).
#[test]
fn a_covering_bool_switch_with_no_default_always_returns() {
    let program = program(&[(
        "m.hgl",
        r#"module m
fn live(b: bool, x: i64) -> i64 {
    switch b {
        case true: return x
        case false: return -x
    }
}
fn fixed(const b: bool, x: i64) -> i64 {
    switch b {
        case true: return x
        case false: return -x
    }
}
fn covered(const b: bool, x: i64) -> i64 {
    switch b {
        case true: return x
        case false: return -x
        default: {}
    }
}
fn partial(open: bool, b: bool, x: i64) -> i64 {
    if open { return x }
    switch b { case true: return x }
    return 0
}
"#,
    )]);
    let at = At::new(&program, "live", 0);
    assert!(crate::graphs::always_returns(&program, &at.body.statements));
    let at = At::new(&program, "fixed", 0);
    assert!(crate::graphs::always_returns(&program, &at.body.statements));
    let lowered = at.lower(0);
    let [Step::Choice(choice)] = lowered.steps.as_slice() else {
        panic!("expected wiring-time switch")
    };
    assert_eq!(choice.arms.len(), 2);
    assert!(
        choice
            .arms
            .iter()
            .all(|arm| matches!(arm.key, Key::Label(..)))
    );
    // CTRL-6: the written default has no selector value left.
    let at = At::new(&program, "covered", 0);
    assert!(crate::graphs::always_returns(&program, &at.body.statements));
    let lowered = at.lower(0);
    let [Step::Choice(choice)] = lowered.steps.as_slice() else {
        panic!("expected wiring-time switch")
    };
    assert_eq!(choice.arms.len(), 2);
    let at = At::new(&program, "partial", 0);
    assert!(!crate::graphs::always_returns(
        &program,
        &at.body.statements[1..2]
    ));
}

/// CTRL-5, CTRL-14 (#4425): what follows a `return` is not reached, so a
/// branch that returns before a dead tail does not go on with what follows.
#[test]
fn a_branch_that_returns_before_a_dead_tail_does_not_go_on() {
    for arm in [
        "return if c {\n return 3\n 0\n } else {\n return 4\n 0\n }",
        "if c {\n return 3\n 0\n } else {\n return 4\n 0\n }",
        "switch c {\n case true: return 3\n case false: return 4\n }\n 0",
    ] {
        let source = format!(
            "module m\nfn guarded(const c: bool, open: bool, x: i64) -> i64 {{\n\
             if open {{\n {arm}\n }}\n return x\n}}\n"
        );
        let program = program(&[("m.hgl", source.as_str())]);
        let at = At::new(&program, "guarded", 0);
        let arms = continuation_arms(&program, &at.body.statements[0]).expect("it returns");
        assert!(crate::graphs::always_returns(&program, &arms[0]), "{arm}");
        assert!(!crate::graphs::always_returns(&program, &arms[1]), "{arm}");
        let (selection, ends) = selection(at.lower(0));
        assert!(ends, "{arm}");
        // The branch has its own statements alone, and the other has `return x`.
        assert_eq!(
            selection.branches[0].body.body.len(),
            arms[0].len(),
            "{arm}"
        );
        assert_eq!(selection.branches[1].body.body.len(), 1, "{arm}");
    }
}

/// CTRL-5, CTRL-14: a `return` in a branch makes the selection the
/// graph's result; each branch goes on with what follows it.
#[test]
fn a_returning_branch_takes_what_follows() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "bypass", 0);
    let (selection, ends) = selection(at.lower(0));
    assert!(ends);
    assert_eq!(selection.form, Form::If);
    assert_eq!(
        selection.gives,
        [Output::Returned(at.result.clone().unwrap())]
    );
    assert!(matches!(selection.branches[1].key, Key::Condition(false)));
    let [
        Statement {
            at: tail, steps, ..
        },
    ] = selection.branches[1].body.body.as_slice()
    else {
        panic!("one statement")
    };
    assert_eq!(
        *tail,
        crate::statement::statement_at(&at.body.statements[1], &at.body.locals)
    );
    assert!(matches!(
        steps.last(),
        Some(Step::Wire(wire)) if matches!(wire.gives, Some(Output::Returned(_)))
    ));
    assert_eq!(selection.captures.inputs, at.locals(&["divisor"]));
}

/// CTRL-5, CTRL-6, CTRL-14 (#1502): a `switch` with no `default` whose
/// resolved labels cover its enum returns on every path. As the tail a
/// returning branch continues with, it closes that branch; as a branch's
/// own end, nothing after it is copied in.
#[test]
fn a_covering_switch_with_no_default_always_returns() {
    let program = program(&[(
        "m.hgl",
        r#"module m
enum Side { buy, sell }
fn tail(open: bool, side: Side, value: i64) -> i64 {
    if open { return value }
    switch side {
        case .buy: return 1
        case .sell: return 2
    }
}
fn early(open: bool, side: Side, value: i64) -> i64 {
    if open {
        switch side {
            case .buy: return 1
            case .sell: return 2
        }
    }
    return value
}
fn partial(open: bool, side: Side, value: i64) -> i64 {
    if open { return value }
    switch side { case .buy: return 1 }
    return 0
}
"#,
    )]);
    // The fallthrough: the `false` branch is the covering switch, in the
    // block that scopes a continuation (UNIT-12), which still returns.
    let at = At::new(&program, "tail", 0);
    let (tail, ends) = selection(at.lower(0));
    assert!(ends);
    let [Step::Block(scoped)] = tail.branches[1].body.body[0].steps.as_slice() else {
        panic!("one continuation block")
    };
    assert_eq!(scoped.body.len(), 1);
    assert!(matches!(
        scoped.body[0].steps.last(),
        Some(Step::Selection(Selection {
            form: Form::Switch,
            ..
        }))
    ));
    assert!(crate::graphs::always_returns(
        &program,
        &at.body.statements[1..]
    ));
    // The early return: the `true` branch ends with the switch alone.
    let at = At::new(&program, "early", 0);
    let (early, _) = selection(at.lower(0));
    let [ended] = early.branches[0].body.body.as_slice() else {
        panic!("one statement")
    };
    assert!(matches!(
        ended.steps.last(),
        Some(Step::Selection(Selection {
            form: Form::Switch,
            ..
        }))
    ));
    // A label short of the enum can reach what follows.
    let at = At::new(&program, "partial", 0);
    assert!(!crate::graphs::always_returns(
        &program,
        &at.body.statements[1..2]
    ));
    assert_eq!(
        crate::graphs::continued(
            &program,
            &at.body.statements[1..2],
            &at.body.statements[2..]
        ),
        at.body.statements[1..]
    );
}

/// CTRL-3, CTRL-13: an `if` over a connection with no `else` whose value
/// is used gives, while false, a connection that never ticks.
#[test]
fn a_used_if_with_no_else_never_ticks_while_false() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "inside", 0);
    let Some(Stmt::Return {
        value: Some(used), ..
    }) = at.body.statements.first()
    else {
        panic!("a return");
    };
    let run = crate::tests::value(&at.site(false, true), used).expect("expressed");
    let [Step::Selection(selection)] = run.steps.as_slice() else {
        panic!("an `if` over a connection")
    };
    assert_eq!(
        selection.gives,
        [Output::Value {
            name: crate::wire::Temp(0),
            ty: used.ty.clone()
        }]
    );
    for (branch, silent) in selection.branches.iter().zip([false, true]) {
        let (Some(last), [source]) = (branch.body.body.last(), branch.sources.as_slice()) else {
            panic!("a branch gives one connection")
        };
        assert_eq!(last.silent(source), silent);
        assert_eq!(branch.idle(), silent);
    }
}

/// CTRL-14: "With none before, every branch that does not return assigns
/// it": a `var` with no value before is declared in each branch.
#[test]
fn a_var_with_no_value_before_is_declared_in_each_branch() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "either", 1);
    let (selection, _) = selection(at.lower(1));
    let chosen = at.local("chosen");
    assert_eq!(selection.gives, [Output::Var(chosen)]);
    assert!(!selection.captures.inputs.contains(&chosen));
    assert!(
        selection
            .branches
            .iter()
            .all(|branch| branch.declares == [chosen])
    );
}

/// An ordinary value a branch reads is its configuration, not an input.
#[test]
fn an_ordinary_value_read_is_configuration() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "configured", 0);
    let (selection, _) = selection(at.lower(0));
    assert_eq!(selection.captures.configured, at.locals(&["scale"]));
    assert_eq!(selection.captures.inputs, at.locals(&["value"]));
}

/// CTRL-3: "An outputless if has no synthetic result".
#[test]
fn branches_that_assign_nothing_give_nothing() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "sink", 0);
    let (selection, ends) = selection(at.lower(0));
    assert!(!ends);
    assert!(selection.gives.is_empty());
}

/// CTRL-10, CTRL-14: a `let` of an `if` a branch of which returns is a
/// selection the graph returns, the `let` given the other's value.
#[test]
fn a_let_of_a_returning_if_is_returned() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "early", 0);
    let (selection, ends) = selection(at.lower(0));
    assert!(ends);
    assert_eq!(
        selection.gives,
        [Output::Returned(at.result.clone().unwrap())]
    );
    let declares = selection.branches[1].body.body[0].steps.last();
    assert!(matches!(
        declares,
        Some(Step::Wire(wire)) if wire.gives == Some(Output::Var(at.local("v")))
    ));
}

/// CTRL-4, CTRL-13, CTRL-14: every arm gives the same ordered outputs.
#[test]
fn bindings_and_consumed_values_have_separate_sources() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "two", 2);
    let (two, ends) = selection(at.lower(2));
    assert!(!ends);
    assert_eq!(
        two.gives,
        [Output::Var(at.local("a")), Output::Var(at.local("b"))]
    );
    for branch in &two.branches {
        assert_eq!(branch.body.gives, two.gives);
        for (source, var) in branch.sources.iter().zip(at.locals(&["a", "b"])) {
            assert!(matches!(source, Operand::Local { local } if *local == var));
        }
        assert_eq!(branch.sources.len(), 2);
    }

    let at = At::new(&program, "used_var", 1);
    let used = super::returned(at.body);
    let mut site = at.site(false, true);
    let run = value(&site, used).unwrap();
    let [Step::Selection(selected)] = run.steps.as_slice() else {
        panic!("the `if` alone")
    };
    assert_eq!(
        selected.gives,
        [
            Output::Value {
                name: crate::wire::Temp(0),
                ty: used.ty.clone()
            },
            Output::Var(at.local("outside"))
        ]
    );
    for branch in &selected.branches {
        assert_eq!(branch.body.gives, selected.gives);
        assert!(
            matches!(branch.sources.as_slice(), [_, Operand::Local { local }] if *local == at.local("outside"))
        );
    }
    site.is_connection = &|_| false;
    assert_eq!(
        value(&site, used).unwrap_err().reason,
        &reasons::ORDINARY_VAR
    );
}

/// What lowering does not express yet is reported where it is, and says
/// whether what follows was taken with it.
#[test]
fn what_is_not_expressed_is_reported() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "bypass", 0);
    let (unrolled, ends) = unwritten(at.lower_with(0, true, true));
    assert!(ends);
    assert_eq!(unrolled.reason, &reasons::UNROLLED_RETURN);
}

/// CTRL-5: in a graph with no result a bare `return` in a branch selected
/// at runtime ends that branch, and the other runs what follows. The
/// selection takes the rest of the body and gives nothing.
#[test]
fn a_graph_with_no_result_returns_from_a_branch() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "skipped", 0);
    let (selected, ends) = selection(at.lower(0));
    assert!(ends);
    assert!(selected.gives.is_empty());
    let [returning, continuing] = selected.branches.as_slice() else {
        panic!("two branches")
    };
    assert!(matches!(
        returning.body.body.as_slice(),
        [Statement { steps, .. }] if matches!(steps.as_slice(), [Step::Leave])
    ));
    // The tail's `record` lands in the other branch.
    let [tail] = continuing.body.body.as_slice() else {
        panic!("the block that scopes the tail")
    };
    let [Step::Block(tail)] = tail.steps.as_slice() else {
        panic!("the block that scopes the tail")
    };
    assert!(matches!(
        tail.body.as_slice(),
        [Statement { steps, .. }]
            if matches!(steps.as_slice(), [Step::Wire(wire)] if wire.gives.is_none())
    ));
}

/// CTRL-5, CTRL-14, FN-15: after a bare `return` the continuation owns
/// what it assigns. A connection it rebinds is no binding the selection
/// gives, and an ordinary `var`, assigned or passed to a `var` parameter,
/// is a writable copy in each branch, after an `if` as after a `switch`.
#[test]
fn a_continuation_with_no_result_keeps_its_writes() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "skipped_rebinds", 1);
    let (selected, _) = selection(at.lower(1));
    assert!(selected.gives.is_empty());
    for branch in &selected.branches {
        assert!(branch.body.gives.is_empty() && branch.sources.is_empty());
    }
    for (name, index) in [
        ("skipped_counts", 1),
        ("skipped_bumps", 1),
        ("switched_writes", 2),
    ] {
        let at = At::new(&program, name, index);
        let (selected, _) = selection(at.lower(index));
        assert!(selected.gives.is_empty(), "{name}");
        for branch in &selected.branches {
            assert!(
                branch.body.gives.is_empty() && branch.sources.is_empty(),
                "{name}"
            );
            assert_eq!(branch.declares, [at.local("n")], "{name}");
        }
    }
}

/// CTRL-5, CTRL-15: both ordinary outer forms pass the continuation to
/// the nested temporal return and to their other arm.
#[test]
fn ordinary_branches_continue_in_each_arm() {
    let program = program(&[("m.hgl", SOURCE)]);
    for name in ["continued_if", "continued_switch"] {
        let at = At::new(&program, name, 0);
        let rewritten = continued(&at, 0);
        let arms = match &rewritten {
            Stmt::Expr(Expr {
                kind:
                    ExprKind::If {
                        then,
                        otherwise: Some(other),
                        ..
                    },
                ..
            }) => [crate::graphs::parts(then).0, crate::graphs::parts(other).0],
            Stmt::Switch {
                cases,
                default: Some(other),
                ..
            } => [cases[0].body.as_slice(), other],
            _ => panic!("rewritten conditional"),
        };
        for arm in arms {
            assert_eq!(arm.last(), at.body.statements.last());
        }
    }
}

/// CTRL-5, CTRL-15, UNIT-12: after copying a continuation into a switch
/// arm, only uses after the temporal switch can escape its child graph.
#[test]
fn a_copied_continuation_checks_uses_after_the_temporal_switch() {
    let source = r#"module m
fn record(value: i64) {}
fn continued_switch(const outer: i64, inner: bool, value: i64) -> i64 {
    switch outer {
        case 1: if inner { return value } else { return value + 2 }
        default: record(value)
    }
    switch inner {
        default:
            let saved = value + 1
            record(saved)
    }
    return RESULT
}
"#;
    for result in ["saved", "value + 1"] {
        let source = source.replace("RESULT", result);
        let program = program(&[("m.hgl", &source)]);
        let at = At::new(&program, "continued_switch", 0);
        let (body, _) = crate::statement::run(&at.site(false, true), &at.body.statements, false);
        let [rewritten] = body.as_slice() else {
            panic!("expected one statement with the copied continuation")
        };
        assert!(rewritten.ends);
        let [Step::Choice(outer)] = rewritten.steps.as_slice() else {
            panic!("expected the outer ordinary switch")
        };
        let default = &outer
            .arms
            .iter()
            .find(|arm| matches!(arm.key, Key::Default))
            .unwrap()
            .body;
        if result == "saved" {
            let [_, switched] = default.as_slice() else {
                panic!("the escaped binding must cut off the copied return")
            };
            let [Step::Refused { error, .. }] = switched.steps.as_slice() else {
                panic!("expected a refusal at the inner switch")
            };
            let Stmt::Switch { at: switch, .. } = &at.body.statements[1] else {
                panic!("expected the original temporal switch")
            };
            assert_eq!(error.at, *switch);
            assert_eq!(error.reason, &reasons::CASE_BINDING);
        } else {
            let [_, switched, returned] = default.as_slice() else {
                panic!("the local read must leave the copied return in place")
            };
            let [Step::Selection(inner)] = switched.steps.as_slice() else {
                panic!("expected the temporal switch to select a child graph")
            };
            let child = inner
                .branches
                .iter()
                .find(|branch| matches!(branch.key, Key::Default))
                .unwrap();
            let recorded = child.body.body.last().unwrap();
            let [
                Step::Wire(Wire {
                    what: Wired::Call { call },
                    ..
                }),
            ] = recorded.steps.as_slice()
            else {
                panic!("expected the child to call record with its local binding")
            };
            assert!(
                matches!(call.inputs[0].from, Ok(Operand::Local { local }) if local == at.local("saved"))
            );
            assert!(matches!(
                returned.steps.last(),
                Some(Step::Wire(Wire {
                    gives: Some(Output::Returned(_)),
                    ..
                }))
            ));
        }
    }
}

/// CTRL-5, EXPR-2: a returning `if` given as an argument stands as a
/// statement. Its returning branch is its own; the other gives the call
/// its value. An argument that acts before it keeps it a value, which
/// lowering refuses where the `if` is.
#[test]
fn a_returning_argument_stands_as_a_statement() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "nested_return", 0);
    let Stmt::Expr(Expr {
        kind: ExprKind::Block { statements, .. },
        ..
    }) = continued(&at, 0)
    else {
        panic!("continued block")
    };
    let [
        Stmt::Expr(Expr {
            kind:
                ExprKind::If {
                    condition,
                    then,
                    otherwise: Some(other),
                    ..
                },
            at: selected,
            ..
        }),
    ] = statements.as_slice()
    else {
        panic!("one `if`")
    };
    assert!(matches!(condition.kind, ExprKind::Local(local) if local == at.local("flag")));
    let Stmt::Return {
        value: Some(written),
        ..
    } = &at.body.statements[0]
    else {
        panic!("return")
    };
    let ExprKind::Call { arguments, .. } = &written.kind else {
        panic!("call")
    };
    // The `if` keeps its own place, not its condition's.
    assert_eq!(*selected, arguments[0].value.at);
    let [
        Stmt::Return {
            value: Some(one), ..
        },
    ] = crate::graphs::parts(then).0
    else {
        panic!("returning branch")
    };
    assert!(matches!(one.kind, ExprKind::Literal(_)));
    let [
        Stmt::Return {
            value: Some(call), ..
        },
    ] = crate::graphs::parts(other).0
    else {
        panic!("continuing branch")
    };
    let ExprKind::Call { arguments, .. } = &call.kind else {
        panic!("call")
    };
    assert!(
        matches!(arguments[0].value.kind, ExprKind::Local(local) if local == at.local("value"))
    );
    assert_eq!(
        continuation_arms(&program, &at.body.statements[0]).map(|arms| arms.len()),
        Some(2)
    );

    let at = At::new(&program, "acting_first", 0);
    assert!(wires(&at.lower(0)));
}

/// CTRL-5, EXPR-2, FN-15, LEX-12, UNIT-13: the `if` stays a value, and
/// refused there, where an argument before it could change or fail: a
/// local a continuing branch or the condition names, a constant, a zoned
/// literal, or a call. So it does where a zoned literal after it, or in a
/// graph a later argument calls (`zoned_inside`), a call around it
/// (`zoned_outer`, `zoned_around`) or the continuing branch
/// (`zoned_continuing`, `zoned_branch_call`, `zoned_branch_statement`),
/// would be checked while the returning branch is selected, and where the
/// continuing value is ordinary, which would leave a lifted call with no
/// connection (CTRL-13, FN-6).
#[test]
fn an_argument_that_could_change_or_fail_keeps_the_if_a_value() {
    let program = program(&[("m.hgl", SOURCE)]);
    for (name, index) in [
        ("acting_first", 0),
        ("branch_writes", 1),
        ("condition_writes", 1),
        ("constant_first", 0),
        ("zoned_first", 0),
        ("zoned_after", 0),
        ("zoned_inside", 0),
        ("zoned_outer", 0),
        ("zoned_around", 0),
        ("zoned_continuing", 0),
        ("zoned_branch_call", 0),
        ("zoned_branch_statement", 0),
        ("ordinary_value", 0),
    ] {
        let at = At::new(&program, name, index);
        assert!(wires(&at.lower(index)), "{name}");
        assert!(
            crate::graphs::argument_arms(&program, &at.body.statements[index]).is_none(),
            "{name}"
        );
    } // A later argument that calls a graph with no such literal goes on.
    let at = At::new(&program, "graph_after", 0);
    continued(&at, 0);
}

/// CTRL-5, CTRL-15: a refused returning argument is no return that an
/// ordinary branch around it continues or counts.
#[test]
fn a_refused_returning_argument_is_not_budgeted() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "refused_inside", 0);
    let Stmt::Expr(Expr {
        kind: ExprKind::If { then, .. },
        ..
    }) = &at.body.statements[0]
    else {
        panic!("if")
    };
    let arm = crate::graphs::alternative_statements(Some(then));
    assert!(!crate::graphs::nested_return(&program, &arm));
    assert!(continuation_arms(&program, &at.body.statements[0]).is_none());
    assert!(matches!(step(at.lower(0)), (Step::Choice(_), false)));
}

/// CTRL-5, UNIT-12: a continuing branch's statements come before the
/// statement given its value, as a `let` given a returning `if` has them.
#[test]
fn a_continuing_branch_runs_its_statements_first() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "hoisted", 0);
    let Stmt::Expr(Expr {
        kind: ExprKind::Block { statements, .. },
        ..
    }) = continued(&at, 0)
    else {
        panic!("continued block")
    };
    let [
        Stmt::Expr(Expr {
            kind:
                ExprKind::If {
                    otherwise: Some(other),
                    ..
                },
            ..
        }),
    ] = statements.as_slice()
    else {
        panic!("one `if`")
    };
    let [
        Stmt::Declare { local, .. },
        Stmt::Return {
            value: Some(call), ..
        },
    ] = crate::graphs::parts(other).0
    else {
        panic!("hoisted statements")
    };
    assert_eq!(*local, at.local("shifted"));
    let ExprKind::Call { arguments, .. } = &call.kind else {
        panic!("call")
    };
    assert!(matches!(arguments[0].value.kind, ExprKind::Local(read) if read == *local));
}

/// CTRL-5, CTRL-13, CTRL-14 and UNIT-12: refuse incomplete child graphs
/// before the target sees one. Truncate or alter valid analysed HIR to
/// exercise the defensive paths that source analysis normally rules out.
#[test]
fn incomplete_branches_report_the_reason_and_location() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "case_local", 0);
    let Stmt::Switch { at: loc, .. } = at.body.statements[0] else {
        panic!("switch")
    };
    assert_eq!(
        unwritten(at.lower(0)),
        (
            Unwritten {
                at: loc,
                reason: &reasons::CASE_BINDING
            },
            true
        )
    );

    let at = At::new(&program, "bypass", 0);
    let Stmt::Expr(expr) = &at.body.statements[0] else {
        panic!("if")
    };
    let site = at.site(false, true);
    assert_eq!(
        unwritten(statement(&site, &at.body.statements[0], &[])),
        (
            Unwritten {
                at: expr.at,
                reason: &reasons::OPEN_RETURN
            },
            true
        )
    );
    let refused = value(&site, expr).unwrap_err();
    assert_eq!(
        (refused.at, refused.reason),
        (expr.at, &reasons::VALUE_RETURN)
    );

    let at = At::new(&program, "either", 1);
    let mut site = at.site(false, true);
    site.is_connection = &|_| false;
    let (refused, ends) = unwritten(statement(
        &site,
        &at.body.statements[1],
        &at.body.statements[2..],
    ));
    assert_eq!(refused.reason, &reasons::ORDINARY_VAR);
    assert!(!ends);

    let at = At::new(&program, "early", 0);
    let mut declaration = at.body.statements[0].clone();
    let Stmt::Declare {
        value:
            Some(Expr {
                kind: ExprKind::If { otherwise, .. },
                at: loc,
                ..
            }),
        ..
    } = &mut declaration
    else {
        panic!("valued if")
    };
    *otherwise = None;
    let loc = *loc;
    let (refused, ends) = unwritten(statement(
        &at.site(false, true),
        &declaration,
        &at.body.statements[1..],
    ));
    assert_eq!(
        refused,
        Unwritten {
            at: loc,
            reason: &reasons::MISSING_VALUE
        }
    );
    assert!(ends);
}

/// FN-9, CRUN-7: a store that a branch names of the graph around it, under each of its
/// names, is no configuration: the branch binds it. One that a graph called in
/// the branch injects is not of the graph around it.
#[test]
fn a_branch_binds_the_store_under_each_name() {
    let program = program(&[("m.hgl", SOURCE)]);
    for (name, index, stores) in [
        ("store_and_node", 0, &[][..]),
        ("choose_anonymous", 0, &[]),
        ("choose_aliases", 3, &["first", "second"]),
    ] {
        let at = At::new(&program, name, index);
        let (selection, _) = selection(at.lower(index));
        assert_eq!(selection.captures.stores, at.locals(stores), "{name}");
        assert!(selection.captures.configured.is_empty(), "{name}");
    }
}

/// FN-3, CTRL-5 (#4096): what follows a returning selection is marked where it
/// makes a call that wiring makes once, and several branches reach it or one
/// after the first that goes on has such a call too. Those are rehearsed in the
/// second case alone. A node, a lifted call and arithmetic make none.
#[test]
fn calls_that_wiring_makes_once_are_ordered() {
    let program = program(&[(
        "m.hgl",
        r#"module m
fn told(n: i64, const k: i64) -> i64 { when { return n * k } }
const fn kept(store: GlobalState) -> i64 {
    put(store, "k", 1)
    return 2
}
fn noted(n: i64) -> i64 {
    inject global_state
    return told(n, kept(global_state))
}
fn nested(b: bool, c: bool, n: i64) -> i64 {
    if b { if c { return n } }
    return noted(n)
}
fn cased(choice: i64, n: i64) -> i64 {
    switch choice {
        case 1: return n
        case 2: let two = 2
        default: let more = 3
    }
    return noted(n)
}
fn valued(b: bool, c: bool, n: i64) -> i64 {
    let from = if b {
        if c { return n }
        n
    } else { noted(n) }
    return noted(from)
}
fn returns_last(b: bool, n: i64) -> i64 {
    if b { let k = 1 } else { return noted(n) }
    return noted(n)
}
fn returns_first(b: bool, n: i64) -> i64 {
    if b { return noted(n) }
    return noted(n)
}
fn given(b: bool, n: i64) -> i64 {
    if b { let k = 1 } else { return noted(n) }
    return apply(noted, n)
}
fn apply(step: fn(i64) -> i64, n: i64) -> i64 => step(n)
fn printed(b: bool, c: bool, n: i64) -> i64 {
    if b { if c { return n } }
    debug_print("after")
    return n
}
fn quiet(b: bool, c: bool, n: i64) -> i64 {
    if b { if c { return n } } else { let k = 6 // 2 }
    return told(n, 3) + n
}
fn harmless(b: bool, c: bool, n: i64, const k: i64?) -> i64 {
    if b { if c { return n } } else { let known = k != null && true }
    return told(n, 3) + n
}
fn boxed(b: bool, n: i64, const x: any, const y: any) -> i64 {
    if b { let k = 1 } else {
        let k = if x == y { 2 } else { 3 }
        return n + k
    }
    debug_print("after")
    return n
}
abstract struct Shape { name: str }
struct Round : Shape { radius: f64 }
fn open_test(b: bool, shape: Shape, n: i64) -> i64 {
    if b { let k = 1 } else {
        if shape is Round { return n }
        return n
    }
    debug_print("after")
    return n
}
fn open_cast(b: bool, shape: Shape, n: i64) -> i64 {
    if b { let k = 1 } else {
        let round = shape as Round
        return n
    }
    debug_print("after")
    return n
}
const fn area(shape: Shape) -> i64 => 1
fn open_lift(b: bool, shape: Shape, n: i64) -> i64 {
    if b { let k = 1 } else { return area(shape) }
    debug_print("after")
    return n
}
fn passed(n: i64) -> i64 => n
fn one_graph_more(b: bool, n: i64) -> i64 {
    if b { let k = 1 } else { return passed(n) }
    debug_print("after")
    return n
}
const d: i64 = 0
fn branch_fails(b: bool, n: i64) -> i64 {
    if b { let k = 1 } else {
        let q = 6 // d
        return n + q
    }
    debug_print("after")
    return n
}
fn tail_fails(b: bool, n: i64) -> i64 {
    if b { let k = 1 } else {
        debug_print("second")
        return n
    }
    let q = 6 // d
    return n + q
}
fn both_can_fail(b: bool, c: bool, n: i64) -> i64 {
    if b { if c { return n } } else { let k = 6 // 2 }
    return told(n, 6 // 3) + n
}
fn unmatched(b: bool, n: i64, const mode: i64) -> i64 {
    if b { let k = 1 } else {
        switch mode { case 1: return n }
        return n
    }
    debug_print("after")
    return n
}
const fn noisy() -> i64 {
    debug_print("default")
    return 2
}
fn by_default(n: i64, const k: i64 = noisy()) -> i64 { when { return n * k } }
fn omitted(b: bool, c: bool, n: i64) -> i64 {
    if b { if c { return n } }
    return by_default(n)
}
fn not_omitted(b: bool, c: bool, n: i64) -> i64 {
    if b { if c { return n } }
    return by_default(n, 3)
}
struct Scale { k: i64 = noisy() }
fn scaled(n: i64, const by: Scale) -> i64 { when { return n * by.k } }
fn omitted_field(b: bool, c: bool, n: i64) -> i64 {
    if b { if c { return n } }
    return scaled(n, Scale())
}
fn labelled(n: i64, const text: str) -> i64 { when { return n } }
fn clocked(b: bool, c: bool, n: i64) -> i64 {
    if b { if c { return n } }
    return labelled(n, format("{wall_time}"))
}
native type Wire { side: i64 }
fn property(b: bool, c: bool, n: i64, const wire: Wire) -> i64 {
    if b { if c { return n } }
    return told(n, wire.side)
}
fn doubled(n: i64) -> i64 => n * 2
fn argument(b: bool, n: i64) -> i64 {
    return doubled(if b { n } else {
        debug_print("second")
        return 1
    })
}
fn argument_followed(b: bool, n: i64) -> i64 {
    let from = doubled(if b { n } else {
        debug_print("second")
        return 1
    })
    debug_print("after")
    return from
}
"#,
    )]);
    for (name, wanted) in [
        ("nested", Some(false)),
        ("cased", Some(false)),
        ("valued", Some(true)),
        ("returns_last", Some(true)),
        ("returns_first", None),
        ("given", Some(true)),
        ("printed", Some(false)),
        ("quiet", Some(true)),
        ("harmless", None),
        ("boxed", Some(true)),
        ("open_test", Some(true)),
        ("open_cast", Some(true)),
        ("open_lift", Some(true)),
        ("one_graph_more", Some(true)),
        ("branch_fails", Some(true)),
        ("tail_fails", Some(true)),
        ("both_can_fail", Some(true)),
        ("unmatched", Some(true)),
        ("omitted", Some(false)),
        ("not_omitted", None),
        ("omitted_field", Some(false)),
        ("clocked", Some(false)),
        ("property", Some(false)),
        ("argument", Some(true)),
        ("argument_followed", Some(true)),
    ] {
        let written = body(&program, "m", name);
        let held = crate::each::expand_returning_loops(&program, written, 128).unwrap();
        let at = At::of(&program, name, 0, &held);
        let mut walked = at.lower(0);
        // An `if` given as an argument stands in a block.
        while let [Step::Block(block)] = walked.steps.as_slice() {
            let ends = walked.ends;
            walked = block.body[0].clone();
            assert_eq!(walked.ends, ends, "{name}");
        }
        let (selection, ends) = selection(walked);
        assert!(ends, "{name}");
        let shared = selection.shared.as_ref();
        assert_eq!(shared.map(|shared| shared.rehearsed), wanted, "{name}");
        // Each branch that goes on ends in a copy, with the mark.
        let marks = selection.branches.iter().filter_map(|branch| {
            match branch.body.body.last()?.steps.last()? {
                Step::Block(block) => block.shared,
                _ => None,
            }
        });
        for mark in marks {
            assert_eq!(Some(mark), shared.map(|shared| shared.mark), "{name}");
        }
    }
}

/// CTRL-14, TIME-9a.1: a binding of a plain abstract struct that the branches give
/// what follows them is one connection there. Where it is reached in more than one
/// way each branch is rehearsed, so that every copy knows the same of its struct.
/// A binding on a path that returns first is none of these (CTRL-5).
#[test]
fn a_binding_that_several_branches_give_is_settled() {
    let program = program(&[(
        "m.hgl",
        r#"module m
abstract struct Shape { name: str }
struct Round : Shape { radius: f64 }
struct Square : Shape { side: f64 }
fn named(shape: Shape) -> str => shape.name
fn outer(b: bool, c: bool, round: Round, square: Square) -> str {
    var shape: Shape = round
    if b { if c { return "r" } } else { shape = square }
    return named(shape)
}
fn inner(b: bool, c: bool, round: Round, square: Square) -> str {
    var shape: Shape = round
    if b { return "r" } else { if c { shape = square } else { if b { return "s" } } }
    return named(shape)
}
fn one_way(b: bool, round: Round, square: Square) -> str {
    var shape: Shape = round
    if b { return "r" } else { shape = square }
    return named(shape)
}
fn unread(b: bool, c: bool, round: Round, square: Square) -> str {
    var shape: Shape = round
    if b { if c { return "r" } } else { shape = square }
    return "s"
}
fn unbound(b: bool, c: bool, round: Round) -> str {
    let shape: Shape = round
    if b { if c { return "r" } }
    return named(shape)
}
fn of_one_struct(b: bool, c: bool, round: Round, other: Round) -> str {
    var shape = round
    if b { if c { return "r" } } else { shape = other }
    return shape.name
}
fn valued(b: bool, c: bool, round: Round, square: Square) -> str {
    let shape: Shape = if b {
        if c { return "r" }
        round
    } else { square }
    return named(shape)
}
fn returned(b: bool, c: bool, round: Round, square: Square) -> str {
    var shape: Shape = round
    if b {
        if c {
            shape = square
            return named(shape)
        }
    }
    return named(shape)
}
fn returned_case(n: i64, b: bool, round: Round, square: Square) -> str {
    var shape: Shape = round
    if b {
        switch n {
            case 1:
                shape = square
                return named(shape)
            default: let k = 1
        }
    }
    return named(shape)
}
fn returned_inside(b: bool, c: bool, round: Round, square: Square) -> str {
    var shape: Shape = round
    if b {
        if c {
            shape = square
            if b { return "r" } else { return "s" }
        }
    }
    return named(shape)
}
fn returned_beside(n: i64, b: bool, round: Round, square: Square) -> str {
    var shape: Shape = round
    var other: Shape = round
    if b {
        switch n {
            case 1:
                other = square
                return named(other)
            default: shape = square
        }
    }
    return named(shape) + named(other)
}
"#,
    )]);
    // The marks of `graph`'s selections, outside in, with the names they settle.
    fn found(statements: &[Statement], body: &Body, into: &mut Vec<(bool, Vec<String>)>) {
        for step in statements.iter().flat_map(|statement| &statement.steps) {
            match step {
                Step::Selection(selection) => {
                    into.extend(selection.shared.iter().map(|shared| {
                        let names = shared.settles.iter();
                        let names = names.map(|&local| body.locals[local].name.clone());
                        (shared.rehearsed, names.collect())
                    }));
                    for branch in &selection.branches {
                        found(&branch.body.body, body, into);
                    }
                }
                Step::Block(block) => found(&block.body, body, into),
                _ => {}
            }
        }
    }
    let shape = || vec!["shape".to_string()];
    for (name, wanted) in [
        ("outer", vec![(true, shape())]),
        ("inner", vec![(true, shape())]),
        ("one_way", vec![]),
        ("unread", vec![]),
        ("unbound", vec![]),
        ("of_one_struct", vec![]),
        ("valued", vec![(true, shape())]),
        ("returned", vec![]),
        ("returned_case", vec![]),
        ("returned_inside", vec![]),
        ("returned_beside", vec![(true, shape())]),
    ] {
        let written = body(&program, "m", name);
        let at = written.statements.iter().position(|statement| {
            matches!(
                statement,
                Stmt::Expr(Expr {
                    kind: ExprKind::If { .. },
                    ..
                })
            ) || matches!(
                statement,
                Stmt::Declare {
                    value: Some(Expr {
                        kind: ExprKind::If { .. },
                        ..
                    }),
                    ..
                }
            )
        });
        let lowered = At::new(&program, name, at.unwrap()).lower(at.unwrap());
        let mut settled = Vec::new();
        found(&[lowered], written, &mut settled);
        assert_eq!(settled, wanted, "{name}");
    }
}

/// FN-3, EXPR-2, CTRL-5: where the second branch of a returning argument has work,
/// the `if` has a `let` before its statement, at each depth and for each such
/// argument, so that the first branch's value, the second branch and the rest of
/// the statement stand in that order. Another keeps its statement as it is.
#[test]
fn a_returning_argument_is_held_where_its_second_branch_has_work() {
    let program = program(&[(
        "m.hgl",
        r#"module m
fn told(n: i64, const k: i64) -> i64 { when { return n * k } }
fn sum(a: i64, b: i64) -> i64 { when { return a + b } }
fn failures(b: bool, n: i64) -> i64 {
    return told(if b { n } else { return told(n, 6 // 2) }, 6 // 3)
}
fn twice(b: bool, c: bool, n: i64) -> i64 {
    return sum(if b { n } else { return told(n, 2) }, if c { n } else { return told(n, 3) })
}
fn second_only(b: bool, c: bool, n: i64) -> i64 {
    return sum(if b { n } else { return 1 }, if c { n } else { return told(n, 3) })
}
fn first_only(b: bool, c: bool, n: i64) -> i64 {
    return sum(if b { n } else { return told(n, 2) }, if c { n } else { return 1 })
}
fn neither(b: bool, c: bool, n: i64) -> i64 {
    return sum(if b { n } else { return 1 }, if c { return 2 } else { n })
}
fn third_only(b: bool, c: bool, n: i64) -> i64 {
    return sum(
        if b { n } else { return 1 },
        sum(if c { return 2 } else { n }, if b { n } else { return told(n, 3) }))
}
fn within(b: bool, c: bool, n: i64) -> i64 {
    return told(if b { told(if c { n } else { return told(n, 3) }, 2) } else { return 1 }, 5)
}
fn refused(b: bool, n: i64) -> i64 {
    return sum(told(n, 2), if b { n } else { return 1 })
}
fn first_returns(b: bool, n: i64) -> i64 {
    return told(if b { return told(n, 6 // 2) } else { n }, 6 // 3)
}
fn no_work(b: bool, n: i64) -> i64 {
    return told(if b { n } else { return 1 }, 6 // 3)
}
fn in_a_block(b: bool, c: bool, n: i64) -> i64 {
    let from = if c { told(if b { n } else { return told(n, 2) }, 3) } else { n }
    return from
}
"#,
    )]);
    let instances = crate::tests::typed(&program, crate::tests::LIMITS);
    let held = |name: &str| {
        let written = body(&program, "m", name);
        let expanded = crate::each::expand_returning_loops(&program, written, 128).unwrap();
        let new = &expanded.locals[written.locals.len()..];
        assert!(new.iter().all(|local| local.kind == LocalKind::Let));
        (expanded.statements.len(), new.len())
    };
    assert_eq!(held("failures"), (2, 1));
    assert_eq!(held("twice"), (3, 2));
    assert_eq!(held("first_returns"), (1, 0));
    assert_eq!(held("no_work"), (1, 0));
    // The block's value: its `let` is in the block.
    assert_eq!(held("in_a_block"), (2, 1));
    // One before it is held with it.
    assert_eq!(held("second_only"), (3, 2));
    assert_eq!(held("first_only"), (2, 1));
    assert_eq!(held("neither"), (1, 0));
    assert_eq!(held("third_only"), (4, 3));

    // The whole graph of each is lowered, with no refusal left in it.
    let refuses = |name: &str| {
        let graph = crate::body::GraphBody::of(
            &program,
            &instances,
            &crate::wire::readers::Collector::default(),
            (signature(&program, "m", name), body(&program, "m", name)),
            crate::tests::PASSES,
        );
        format!("{:?}", graph.expect("within the budget").graph).contains("VALUE_RETURN")
    };
    for name in [
        "failures",
        "twice",
        "second_only",
        "first_only",
        "neither",
        "third_only",
        "first_returns",
        "no_work",
        "in_a_block",
    ] {
        assert!(!refuses(name), "{name}");
    }
    // An argument that acts before the `if`, or a branch that goes on and can also
    // return, keeps the refusal.
    for name in ["refused", "within"] {
        assert!(refuses(name), "{name}");
    }
}

/// FN-3, CTRL-2: each ordinary operation of an arm, one that may fail too, is a
/// step of the arm's own graph, which is wired with the graph around it.
#[test]
fn ordinary_work_in_an_arm_stands_in_its_graph() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "observed", 0);
    let (selection, _) = selection(at.lower(0));
    let steps: Vec<_> = selection
        .branches
        .iter()
        .map(|branch| {
            branch
                .body
                .body
                .iter()
                .flat_map(|statement| &statement.steps)
                .filter(|step| matches!(step, Step::Evaluate(_)))
                .count()
        })
        .collect();
    assert_eq!(steps, [1, 0]);
}

/// CTRL-7, CTRL-15: one pass uses the enclosing locals. Its temporal
/// selection is lowered with both the carried and pass bindings.
#[test]
fn composition_loops_lower_to_passes_in_the_enclosing_graph() {
    use crate::each::{Each, Over};

    let program = program(&[(
        "m.hgl",
        r#"module m
fn folded(open: bool, initial: i64, fixed: list<i64, 2>, const table: dict<str, i64>) -> i64 {
    var total = initial
    for item in fixed { if open { total = total + item } }
    for index in 1..<3 { total = total + index }
    for key, value in table { record(value) }
    return total
}
fn record(value: i64) {}
fn pair(x: i64) -> list<i64, 2> { when { return [x, x] } }
fn nonlocal(x: i64) { for item in pair(x) { record(item) } }
fn unresolved<const N: i64>(items: list<i64, N>) { for item in items { record(item) } }
"#,
    )]);
    let at = At::new(&program, "folded", 1);
    let each = |index| {
        let (Step::Each(each), false) = step(at.lower(index)) else {
            panic!("expected a composition loop");
        };
        let Stmt::For { at: location, .. } = at.body.statements[index] else {
            panic!("expected a for")
        };
        assert_eq!(each.at, location);
        each
    };
    let Each {
        over, names, pass, ..
    } = each(1);
    assert!(
        matches!(over, Over::Positions { list: Ok(Operand::Local { local }), count: 2 } if local == at.local("fixed"))
    );
    assert_eq!(names, at.locals(&["item"]));
    let Ok([branch]) = <[Statement; 1]>::try_from(pass) else {
        panic!("expected the pass's if")
    };
    let (selected, ends) = selection(branch);
    assert!(!ends);
    assert_eq!(selected.gives, [Output::Var(at.local("total"))]);
    assert!(selected.captures.inputs.contains(&at.local("total")));
    assert!(selected.captures.inputs.contains(&at.local("item")));

    let range = each(2);
    assert_eq!(range.names, at.locals(&["index"]));
    assert!(matches!(range.over, Over::Range { lower, upper }
        if matches!(lower.value.kind, ExprKind::Literal(hgl_analyser::hir::Value::Int(1)))
        && matches!(upper.value.kind, ExprKind::Literal(hgl_analyser::hir::Value::Int(3)))));
    let values = each(3);
    assert_eq!(values.names, at.locals(&["key", "value"]));
    assert!(
        matches!(values.over, Over::Values(Ordinary { value: Expr { kind: ExprKind::Local(id), .. }, .. }) if id == at.local("table"))
    );

    // The list is a call's, which precedes the loop.
    let nonlocal = At::new(&program, "nonlocal", 0).lower(0);
    assert!(matches!(
        nonlocal.steps.as_slice(),
        [
            Step::Wire(_),
            Step::Each(Each {
                over: Over::Positions {
                    list: Ok(Operand::Temp { .. }),
                    count: 2
                },
                ..
            })
        ]
    ));
    let (refused, ends) = unwritten(At::new(&program, "unresolved", 0).lower(0));
    assert!(!ends);
    assert_eq!(refused.reason, &reasons::LOOP_SIZE);
}

/// CTRL-5, CTRL-14, CTRL-15: a pass-local capture is distinct from the
/// next pass's declaration. Only the continuing arm gets the remaining
/// pass, its carried assignment, and the graph tail.
#[test]
fn returning_passes_supply_the_selection_continuation() {
    use crate::each::expand_returning_loops;

    let program = program(&[(
        "m.hgl",
        r#"module m
const START: i64 = -1
fn ranged(key: i64, initial: i64) -> i64 {
    var total = initial
    for item in START..<START + 2 {
        let next = total + item
        switch key {
            case 0: return next
            default: total = next
        }
    }
    return total
}
fn huge(key: bool) -> i64 {
    for item in 0..<9223372036854775807 { if key { return item } }
    return 0
}
"#,
    )]);
    let mut at = At::new(&program, "ranged", 1);
    let expanded = expand_returning_loops(&program, at.body, 2).unwrap();
    let [
        _,
        Stmt::Declare {
            local: first,
            value: Some(lo),
        },
        Stmt::Declare { local: next, .. },
        first_switch,
        Stmt::Declare {
            local: second,
            value: Some(hi),
        },
        Stmt::Declare { local: next2, .. },
        Stmt::Switch { .. },
        Stmt::Return { .. },
    ] = expanded.statements.as_slice()
    else {
        panic!("expected two adjacent passes and the tail")
    };
    assert!(matches!(
        lo.kind,
        ExprKind::Literal(hgl_analyser::hir::Value::Int(-1))
    ));
    assert!(matches!(
        hi.kind,
        ExprKind::Literal(hgl_analyser::hir::Value::Int(0))
    ));
    assert_ne!(first, second);
    assert_ne!(next, next2);
    let total = at.local("total");
    at.bound.extend([first, next]);
    let site = Site {
        locals: &expanded.locals,
        is_connection: &|id| expanded.locals[id].category == ValueCategory::Connection,
        ..at.site(false, true)
    };
    let (selection, ends) = selection(statement(&site, first_switch, &expanded.statements[4..]));
    assert!(ends);
    assert!(selection.captures.inputs.contains(next));
    let written = |branch: usize| {
        let body = &selection.branches[branch].body.body;
        body.iter()
            .map(|statement| match statement.steps.last() {
                Some(Step::Wire(wire)) => match &wire.gives {
                    Some(Output::Var(local)) => format!("var {local}"),
                    Some(Output::Returned(_)) => "return".to_string(),
                    other => format!("{other:?}"),
                },
                Some(Step::Evaluate(_)) => "ordinary".to_string(),
                Some(Step::Selection(_)) => format!("selection, ends {}", statement.ends),
                other => format!("{other:?}"),
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(written(0), ["return"]);
    // The next pass's `switch` holds the graph's tail in turn.
    assert_eq!(
        written(1),
        [
            format!("var {total}"),
            "ordinary".to_string(),
            format!("var {next2}"),
            "selection, ends true".to_string(),
        ]
    );
    assert_eq!(
        expand_returning_loops(&program, body(&program, "m", "huge"), 128)
            .unwrap_err()
            .reason,
        &reasons::PASS_EXPANSION_LIMIT
    );
}

/// CTRL-5, CTRL-14, CTRL-15 (#1503): both arms of a guarded pass continue,
/// so selection lowering writes every later pass twice: passes `0..<n`
/// are written `2^n - 1` times. The budget counts written copies, so 7
/// passes (127) fit 128, 8 passes (255) do not, though 8 < 128, and a
/// loop whose passes are written once still fits at 128 passes.
#[test]
fn guarded_passes_charge_every_written_copy() {
    use crate::each::expand_returning_loops;

    let source = r#"module m
fn seven(key: bool, other: bool) -> i64 {
    for item in 0..<7 { if key { if other { return item } } }
    return 0
}
fn eight(key: bool, other: bool) -> i64 {
    var total = 0
    for item in 0..<8 { if key { if other { return item } } }
    return total
}
fn once(key: bool) -> i64 {
    for item in 0..<128 { if key { return item } }
    return 0
}
fn wiring_exit(x: i64, key: bool, const outer: bool, const gate: bool) -> i64 {
    if outer {
        let z = {
            if gate { return x }
            x
        }
    }
    for i in 0..<65 { if key { return i } }
    return x
}
fn sixty_four(key: bool, other: bool) -> i64 {
    for item in 0..<64 { if key { if other { return item } } }
    return 0
}
fn mixed(key: bool, other: bool) -> i64 {
    for first in 0..<8 { if key { if other { return first } } }
    for second in 0..<121 { if key { return second } }
    return 0
}
fn nested(const gate: bool, key: bool) -> i64 {
    if gate { for inner in 0..<7 { if key { return inner } } }
    for tail in 0..<122 { if key { return tail } }
    return 0
}
fn nested_empty(const gate: bool, key: bool) -> i64 {
    if gate {
        for inner in 0..<7 {
            for empty in 0..<0 { if key { return empty } }
        }
    }
    for tail in 0..<122 { if key { return tail } }
    return 0
}
fn nested_bound(const gate: bool, key: bool) -> i64 {
    if gate {
        for outer in 1..<8 {
            for inner in 0..<outer { if key { return inner } }
        }
    }
    for tail in 0..<122 { if key { return tail } }
    return 0
}
fn early(key: bool, other: bool) -> i64 {
    return 0
    for item in 0..<8 { if key { if other { return item } } }
    return 1
}
fn exposed(key: bool, other: bool) -> i64 {
    for item in 0..<8 {
        if key { if other { return item } }
        return item
    }
    return 1
}
fn deep(const gate: bool, key: bool) -> i64 {
    if gate {
        for outer in 2..<9 {
            for middle in 1..<outer {
                for inner in 0..<middle { if key { return inner } }
            }
        }
    }
    for tail in 0..<122 { if key { return tail } }
    return 0
}
fn empty_inner(const gate: bool, key: bool) -> i64 {
    if gate {
        for outer in 1..<8 {
            for inner in outer..<outer { if key { return inner } }
        }
    }
    for tail in 0..<122 { if key { return tail } }
    return 0
}
"#;
    let program = program(&[("m.hgl", source)]);
    let expand = |name| expand_returning_loops(&program, body(&program, "m", name), 128);
    assert!(expand("seven").is_ok());
    assert!(expand("once").is_ok());
    // CTRL-10 (#3833): the wiring-time return does not copy the 65 passes.
    assert!(expand("wiring_exit").is_ok());
    // #1591: a loop whose range alone is past what is left of the budget is
    // the one named. Its passes are not built, so whether they would copy
    // the loops after it is not known. In `mixed` the first loop leaves 120
    // passes. In the others `tail`, met first, leaves 6, and a range inside
    // the refused one, empty in every pass or not, changes nothing.
    for (name, range) in [
        ("eight", "item in 0..<8"),
        ("sixty_four", "item in 0..<64"),
        ("mixed", "second in 0..<121"),
        ("nested", "inner in 0..<7"),
        ("nested_empty", "inner in 0..<7"),
        ("nested_bound", "outer in 1..<8"),
        ("deep", "outer in 2..<9"),
        ("empty_inner", "outer in 1..<8"),
        // The writer goes on past a direct `return`, before the loop or
        // exposed in an expanded pass, so its 255 copies still count.
        ("early", "item in 0..<8"),
        ("exposed", "item in 0..<8"),
    ] {
        let refused = expand(name).unwrap_err();
        assert_eq!(refused.reason, &reasons::PASS_EXPANSION_LIMIT);
        // Reported at the loop's item, as the existing local limit is.
        let declared = source.find(&format!("fn {name}(")).unwrap();
        let expected = declared + source[declared..].find(range).unwrap();
        assert_eq!(refused.at.span.start as usize, expected);
    }
}

/// FN-3, FN-7, FN-9, CTRL-14: a statement that wires nothing is one step,
/// and so is one that holds statements (CTRL-1, CTRL-12).
#[test]
fn a_statement_that_wires_nothing_is_one_step() {
    let program = program(&[(
        "m.hgl",
        "module m
const fn bump(var n: i64) { n = n + 1 }
fn seen(x: f64) {}
fn g(p: f64, const n: i64) {
    inject global_state
    var sum: f64
    var k = n + 1
    k = k + 1
    bump(k)
    var xs = [1, 2]
    xs[0] = k
    if k > 1 { sum = p } else { sum = p + 1.0 }
    while k < 1 { k = k + 1 }
    seen(sum)
    return
}
",
    )]);
    let at = At::new(&program, "g", 0);
    let steps: Vec<_> = (0..at.body.statements.len())
        .map(|index| {
            let (step, ends) = step(at.lower(index));
            assert!(!ends, "statement {index}");
            match step {
                Step::Evaluate(_) => "evaluate",
                Step::Reserve(local) if local == at.local("sum") => "reserve sum",
                Step::Leave => "leave",
                Step::Choice(_) => "choice",
                Step::Each(each) if matches!(each.over, crate::each::Over::While(_)) => "while",
                Step::Wire(_) => "wire",
                other => panic!("statement {index}: {other:?}"),
            }
        })
        .collect();
    assert_eq!(
        steps,
        [
            "evaluate",
            "reserve sum",
            "evaluate",
            "evaluate",
            "evaluate",
            "evaluate",
            "evaluate",
            "choice",
            "while",
            "wire",
            "leave",
        ]
    );
}

/// FN-3: a connection that nothing takes is refused where it stands. A
/// `return` in a value gives that value, not the graph's result.
#[test]
fn a_connection_nothing_takes_is_refused() {
    let program = program(&[(
        "m.hgl",
        "module m
fn g(p: f64, const n: i64) -> f64 {
    p
    return p
}
fn h(p: f64, const n: i64) -> i64 {
    return n
}
",
    )]);
    let at = At::new(&program, "g", 0);
    let (refused, ends) = unwritten(at.lower(0));
    assert!(!ends);
    assert_eq!(refused.reason, &reasons::CONNECTION_HERE);
    assert!(wires(&at.lower(1)));
    let inside = lower(&at.site(false, true), &at.body.statements[1], &[], true);
    assert_eq!(unwritten(inside).0.reason, &reasons::CONNECTION_HERE);

    let at = At::new(&program, "h", 0);
    let inside = lower(&at.site(false, true), &at.body.statements[0], &[], true);
    assert!(matches!(step(inside), (Step::Evaluate(_), false)));
}

/// CTRL-6: a refused `switch` still has its labels evaluated first, so
/// what is wrong with one is reported before it.
#[test]
fn a_refused_switch_keeps_its_labels() {
    let program = program(&[("m.hgl", SOURCE)]);
    let at = At::new(&program, "case_local", 0);
    let (Step::Refused { error, first }, true) = step(at.lower(0)) else {
        panic!("a refused switch")
    };
    assert_eq!(error.reason, &reasons::CASE_BINDING);
    let Stmt::Switch { cases, .. } = &at.body.statements[0] else {
        panic!("a switch")
    };
    let labels: Vec<_> = cases.iter().map(|case| case.label.clone()).collect();
    assert_eq!(first, labels);
}

/// CTRL-5, CTRL-15: a range of no pass costs neither a pass nor a map of the
/// locals around it.
#[test]
fn an_empty_range_that_returns_is_dropped() {
    use crate::each::expand_returning_loops;
    use crate::work::{Work, counted};

    let source = |loops: usize, end: usize| {
        let mut text = "module m\nfn empties(key: bool) -> i64 {\n".to_string();
        for index in 0..loops {
            let end = if index == 0 { end } else { 0 };
            text += &format!("    for i{index} in 0..<{end} {{ if key {{ return i{index} }} }}\n");
        }
        text + "    return 0\n}\n"
    };
    for loops in [32, 64] {
        let program = program(&[("m.hgl", &source(loops, 0))]);
        let written = body(&program, "m", "empties");
        let (expanded, slots) = counted(Work::RemappedLocal, || {
            expand_returning_loops(&program, written, 0).unwrap()
        });
        assert_eq!(slots, 0);
        assert_eq!(expanded.locals, written.locals);
        assert!(matches!(
            expanded.statements.as_slice(),
            [Stmt::Return { .. }]
        ));
    }
    // One pass is over a budget of none, and has an item of its own.
    let program = program(&[("m.hgl", &source(3, 1))]);
    let written = body(&program, "m", "empties");
    let refused = expand_returning_loops(&program, written, 0).unwrap_err();
    assert_eq!(refused.reason, &reasons::PASS_EXPANSION_LIMIT);
    let expanded = expand_returning_loops(&program, written, 1).unwrap();
    assert_eq!(expanded.locals.len(), written.locals.len() + 1);
}

/// CTRL-6, UNIT-13: a label has the value it comes to, also through constants.
#[test]
fn a_label_has_its_resolved_value() {
    let source = "module m
const sum: i64 = 1 + 1
const alias: i64 = sum + 1
const again: i64 = alias
fn numbers(n: i64, x: i64) -> i64 {
    switch n {
        case -7: { return x }
        case sum: { return x }
        case again: { return x }
        default: { return x }
    }
}
";
    let program = program(&[("m.hgl", source)]);
    let (chosen, _) = selection(At::new(&program, "numbers", 0).lower(0));
    let values: Vec<_> = chosen
        .branches
        .iter()
        .filter_map(|branch| match &branch.key {
            Key::Label(_, value) => Some(value.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(values, [-7, 2, 3].map(|value| Some(LabelValue::Int(value))));
}

/// CTRL-6, CTRL-15, SVC-11: selecting a known arm leaves its body
/// as the sole default in the graph, with no labels left to cover it.
#[test]
fn service_planning_keeps_the_selected_body_of_a_covered_switch() {
    let program = program(&[(
        "m.hgl",
        "module m
mesh price(id: str) -> result<i64, error> => ok(1)
fn pick(x: i64) -> i64 {
    switch true {
        case true: return x
        case false: return -x
    }
}
",
    )]);
    let at = At::new(&program, "pick", 0);
    let graph = crate::body::GraphBody::of(
        &program,
        &at.instances,
        &at.readers,
        (signature(&program, "m", "pick"), at.body),
        crate::tests::PASSES,
    )
    .unwrap();
    let [Step::Choice(choice)] = graph.graph.body[0].steps.as_slice() else {
        panic!("expected an ordinary switch")
    };
    let [arm] = choice.arms.as_slice() else {
        panic!("expected only the selected arm")
    };
    assert!(matches!(arm.key, Key::Default));
    assert!(!arm.body.is_empty());
}

/// FN-3, FN-9, CTRL-6: a covered temporal default still wires its
/// ordinary switch, but need not return or initialise the result variable.
#[test]
fn a_covered_temporal_default_wires_without_contributing_an_exit() {
    let program = program(&[(
        "m.hgl",
        "module m
fn pick(b: bool, x: i64, const choice: i64) -> i64 {
    switch b {
        case true: return x
        case false: return x
        default: switch choice { case 1: return x }
    }
}
fn assigned(b: bool, x: i64) -> i64 {
    var y: i64
    switch b {
        case true: y = x
        case false: y = -x
        default: {}
    }
    return y
}
",
    )]);
    let (pick, _) = selection(At::new(&program, "pick", 0).lower(0));
    let last = pick.branches.last().unwrap();
    assert!(matches!(last.key, Key::Default));
    let [Step::Choice(inner)] = last.body.body[0].steps.as_slice() else {
        panic!("expected the default's wiring switch")
    };
    assert!(matches!(inner.arms.last().unwrap().key, Key::Unmatched));
    let at = At::new(&program, "assigned", 1);
    let (assigned, _) = selection(at.lower(1));
    assert_eq!(assigned.gives, [Output::Var(at.local("y"))]);
    let default = assigned.branches.last().unwrap();
    assert!(matches!(default.key, Key::Default));
    assert!(
        default
            .body
            .body
            .last()
            .unwrap()
            .silent(&default.sources[0])
    );
}

/// CTRL-6, CTRL-14, FN-3: a nested default wires its function return
/// even when the outer switch gives nothing or gives a Boolean variable.
#[test]
fn a_nested_covered_return_keeps_the_function_result() {
    for (prefix, other, tail, index) in [
        ("", "{}", "x", 0),
        ("var flag = a", "flag = b", "if flag { x } else { -x }", 1),
    ] {
        let source = format!(
            "module m
fn pick(a: bool, b: bool, x: i64) -> i64 {{
    {prefix}
    switch a {{
        case true: switch b {{
            case true: {{}}
            case false: {{}}
            default: return x
        }}
        case false: {other}
    }}
    return {tail}
}}
"
        );
        let program = program(&[("m.hgl", &source)]);
        let at = At::new(&program, "pick", index);
        let (outer, ends) = selection(at.lower(index));
        assert!(!ends);
        assert_eq!(outer.gives.len(), index);
        let (inner, ends) = selection(outer.branches[0].body.body[0].clone());
        assert!(!ends);
        let default = inner.branches.last().unwrap();
        assert!(matches!(default.key, Key::Default));
        assert_eq!(default.discarded.as_ref().unwrap().result, at.result);
        let Some(Step::Wire(wire)) = default.body.body[0].steps.last() else {
            panic!("expected the default to wire the return");
        };
        assert_eq!(wire.gives, Some(Output::Returned(at.result.unwrap())));
    }
}
