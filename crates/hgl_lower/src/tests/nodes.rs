//! Which locals of a node are its inputs, its `ref` inputs and its `out`,
//! read from the kind the analyser records and the parameter's position
//! (FN-3, FN-16, TIME-8).

use hgl_analyser::hir::EndpointOperation;
use hgl_analyser::{Injectable, LocalKind};
use hgl_diagnostics::Diagnostics;

use crate::code::{
    Block, Change, Changes, Collection, Effect, Endless, Over, Source, Statement, StatementKind,
    Step, Value, ValueKind,
};
use crate::nodes::{Timer, Work, is_input, is_out, is_reference};
use crate::references::follow::Path;

use super::{LIMITS, PASSES, body, declaration, program, signature};

/// FN-3: "a temporal parameter" is an input and a `const` one is not;
/// FN-16: a `ref` input is a reference. A parameter is the local at its
/// position, whatever the locals are called; a local of the kind
/// `Parameter` past the signature's parameters, as a removed function or
/// pack parameter leaves behind, is none. TIME-8: `out` and the timers
/// are read from the injected kind.
#[test]
fn a_local_is_an_input_by_its_position_and_out_by_its_kind() {
    let program = program(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "fn node(plain: i64, const fixed: i64, ref held: i64) -> i64 {\n",
            "    inject out, scheduler\n",
            "    when { return plain + fixed }\n",
            "}\n",
        ),
    )]);
    let body = body(&program, "m", "node");
    let signature = signature(&program, "m", "node");
    let parameters = signature.parameters.len();
    let signature = Some(signature);
    let named = |name: &str| {
        body.locals
            .iter()
            .position(|local| local.name == name)
            .unwrap_or_else(|| panic!("fixture local {name}"))
    };
    let (plain, fixed, held) = (named("plain"), named("fixed"), named("held"));
    assert_eq!(
        [
            is_input(&body.locals, signature, plain),
            is_input(&body.locals, signature, fixed),
            is_input(&body.locals, signature, held),
        ],
        [true, false, true]
    );
    assert_eq!(
        [
            is_reference(&body.locals, signature, plain),
            is_reference(&body.locals, signature, fixed),
            is_reference(&body.locals, signature, held),
        ],
        [false, false, true]
    );
    // A signature absent, as a test's or a module's store has none.
    assert!(!is_input(&body.locals, None, plain));
    assert!(!is_reference(&body.locals, None, held));
    // A parameter past the signature's, left by one removed.
    let mut locals = body.locals.clone();
    let mut extra = locals[plain].clone();
    extra.name = "removed".to_string();
    locals.push(extra);
    let removed = locals.len() - 1;
    assert_eq!(locals[removed].kind, LocalKind::Parameter);
    assert!(removed >= parameters);
    assert!(!is_input(&locals, signature, removed));
    assert!(!is_reference(&locals, signature, removed));
    // `out` and the timer, by kind and not by name.
    let out = named("out");
    assert!(is_out(&body.locals, out));
    assert!(!is_out(&body.locals, plain));
    let scheduler = named("scheduler");
    assert!(body.locals[scheduler].kind.injected().and_then(Timer::of) == Some(Timer::Scheduler));
    assert_eq!(body.locals[out].kind, LocalKind::Inject(Injectable::Out));
    // A name does not make a local `out`.
    let mut renamed = body.locals.clone();
    renamed[plain].name = "out".to_string();
    assert!(!is_out(&renamed, plain));
}

/// EXPR-7, TYPE-11: an element of a window's held list, and of an ordinary one,
/// lowers to just the list, index and evaluation plan. EXPR-2: a key written
/// first is evaluated first, one that is not constant in a block around the
/// read. TIME-1: a child of a temporal list has no plan.
#[test]
fn an_element_of_a_held_list_has_a_plan() {
    let program = program(&[(
        "m.hgl",
        "module m
fn window(w: rolling_window<i64, 2>, i: i64) -> i64 { when { return w[i] } }
fn keyed(w: rolling_window<i64, 2>, i: i64) -> i64 {
    when { return getitem_(key: i, container: w) }
}
fn first(w: rolling_window<i64, 2>) -> i64 {
    when { return getitem_(key: 0, container: w) }
}
fn child(xs: list<i64, 2>) -> i64 { when all_valid(xs) { return xs[0] } }
",
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.module_index("m").unwrap();
    let returned = |name: &str| -> &Value {
        let id = (module, declaration(&program.modules[module], name));
        let Work::Handlers(handlers) = &lowered.nodes.declared(id, None)[0].work else {
            panic!("a node with handlers")
        };
        match &handlers[0].body.code.statements[0].kind {
            StatementKind::Publish {
                change: Change::Whole(value),
                ..
            } => value,
            other => panic!("{other:?}"),
        }
    };
    let element = |value: &Value| {
        let ValueKind::Element(element) = &value.kind else {
            panic!("{value:?}");
        };
        assert_eq!(element.list.local(), Some(0));
        (element.index.local(), element.index_first)
    };
    assert_eq!(element(returned("window")), (Some(1), false));
    assert_eq!(element(returned("first")), (None, true));
    let ValueKind::Do(block, Some(read), _) = &returned("keyed").kind else {
        panic!("a block that binds the key");
    };
    let StatementKind::Let { local, value, .. } = &block.statements[0].kind else {
        panic!("the key bound first");
    };
    assert_eq!(value.local(), Some(1));
    assert_eq!(element(read).0, Some(*local));
    assert!(matches!(returned("child").kind, ValueKind::Typed(_)));
}

/// EXPR-2, EXPR-7. Both inner reads can fail. Hold the row before
/// looking up the column, with no typed subtree for either operand.
#[test]
fn nested_elements_lower_both_operands() {
    let program = program(&[(
        "m.hgl",
        "module m
const fn pick(rows: list<list<i64>>, cols: list<i64>, i: i64) -> i64 => rows[i][cols[i]]
",
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.module_index("m").unwrap();
    let dump = crate::print::functions(&lowered, Some(module));
    assert!(
        dump.starts_with("=== functions 1 typed statements 0 values 0"),
        "{dump}"
    );
    assert_eq!(dump.matches("element Borrow").count(), 1, "{dump}");
    assert_eq!(dump.matches("element Inline").count(), 2, "{dump}");
}

/// EXPR-2, EXPR-7, FN-15. A call in the index can replace the list
/// through a var parameter without a statement block at the call site.
#[test]
fn an_index_that_writes_the_list_requires_a_snapshot() {
    let program = program(&[(
        "m.hgl",
        "module m
const fn replace(var items: list<i64>, by: i64) -> i64 {
    items = [by]
    return by
}
const fn pick(var items: list<i64>) -> i64 => items[replace(items, 0)]
",
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.module_index("m").unwrap();
    let id = (module, declaration(&program.modules[module], "pick"));
    let function = lowered.functions.get(id, None).unwrap();
    let StatementKind::Give(Some(value)) = &function.body.statements[0].kind else {
        panic!("expected a return");
    };
    let ValueKind::Element(of) = &value.kind else {
        panic!("expected an element read");
    };
    assert!(of.index.changes);
    assert_eq!(of.hold, crate::code::ElementHold::Own);
}

/// EXPR-7: an index inside an index of a local is lowered once, and both plans of the
/// read share it. Lowered once for each, 30 levels would take 2^30 steps (#5296).
#[test]
fn a_nested_index_of_a_local_is_lowered_once() {
    const LEVELS: usize = 30;
    let read = (0..LEVELS).fold("i".to_string(), |index, _| format!("zs[{index}].f"));
    let source = format!(
        "module m
struct S {{
    f: i64
    g: i64
}}
const fn n(ys: list<S, 2>, i: i64) -> i64 {{
    let zs = ys
    return {read}
}}
"
    );
    super::on_sized_stack(|| {
        let program = program(&[("m.hgl", &source)]);
        let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
        let module = program.module_index("m").unwrap();
        let id = (module, declaration(&program.modules[module], "n"));
        let function = lowered.functions.get(id, None).unwrap();
        let last = function.body.statements.last().unwrap();
        let StatementKind::Give(Some(value)) = &last.kind else {
            panic!("expected a return");
        };
        let mut value = value;
        for _ in 0..LEVELS {
            let part = value.part.as_ref().unwrap();
            let [Step::Position(index), Step::Member(0)] = part.path.as_slice() else {
                panic!("{:?}", part.root);
            };
            let ValueKind::Element(element) = &value.member.as_ref().unwrap().of.kind else {
                panic!("expected an element read");
            };
            assert!(std::sync::Arc::ptr_eq(index, &element.index));
            value = index;
        }
        assert!(value.local().is_some());
    });
}

/// TIME-1, TIME-9, TYPE-5, EXPR-2: a read and a question of a part of an input
/// have the way to it beside the typed leaf, and a value put together its parts in
/// the order written. A field left to its default follows them, with the scope of that.
#[test]
fn a_part_and_a_construction_have_plans() {
    let program = program(&[(
        "m.hgl",
        "module m
struct Quote {
    bid: f64
    ask: f64 = 1.0
}
fn read(p: tuple<bool, list<Quote, 2>>, i: i64) -> f64 {
    when all_valid(p) { return p[1][i].ask }
}
fn asked(q: Quote) -> bool { when { return valid(q.ask) } }
fn made(x: f64) -> Quote { when { return Quote(ask: x, bid: 2.0) } }
fn short(x: f64) -> Quote { when { return Quote(bid: x) } }
",
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.module_index("m").unwrap();
    let returned = |name: &str| -> &Value {
        let id = (module, declaration(&program.modules[module], name));
        let Work::Handlers(handlers) = &lowered.nodes.declared(id, None)[0].work else {
            panic!("a node with handlers")
        };
        let StatementKind::Publish {
            change: Change::Whole(value),
            ..
        } = &handlers[0].body.code.statements[0].kind
        else {
            panic!("a publication");
        };
        assert!(matches!(value.kind, ValueKind::Typed(_)), "{value:?}");
        value
    };
    let part = returned("read").part.as_ref().unwrap();
    assert_eq!((part.root, part.asks), (0, None));
    let [Step::Member(1), Step::Position(index), Step::Member(1)] = part.path.as_slice() else {
        panic!("{part:?}");
    };
    assert_eq!(index.local(), Some(1));
    let part = returned("asked").part.as_ref().unwrap();
    assert_eq!(part.asks, Some(EndpointOperation::Valid));
    assert!(matches!(part.path.as_slice(), [Step::Member(1)]));
    let make = returned("made").make.as_ref().unwrap();
    let places: Vec<_> = make.parts.iter().map(|(place, _)| *place).collect();
    assert_eq!(places, [1, 0]);
    let make = returned("short").make.as_ref().unwrap();
    assert!(matches!(make.parts.as_slice(), [(0, _)]));
    let [field] = make.left_out.as_slice() else {
        panic!("{make:?}");
    };
    assert_eq!((field.place, field.endless), (1, None));
    assert!(matches!(field.source, Source::Default(_)));
}

/// The value that the function `name` of the module `m` gives.
fn given<'l>(lowered: &'l crate::Lowered<'_>, name: &str) -> &'l Value {
    let module = lowered.program.module_index("m").unwrap();
    let id = (module, declaration(&lowered.program.modules[module], name));
    let function = lowered.functions.get(id, None).unwrap();
    let StatementKind::Give(Some(value)) = &function.body.statements[0].kind else {
        panic!("a value");
    };
    value
}

/// TYPE-5, UNIT-7, CTRL-10: the statements of a block in the default of a field are lowered.
#[test]
fn a_block_in_a_field_default_is_lowered() {
    let program = program(&[(
        "m.hgl",
        "module m
struct Lot {
    size: i64 = {
        let half = 2
        half + 1
    }
}
const fn lot() -> Lot => Lot()
",
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let [size] = given(&lowered, "lot").make().unwrap().left_out.as_slice() else {
        panic!("one field");
    };
    let ValueKind::Do(block, Some(_), _) = &size.value.kind else {
        panic!("{size:?}");
    };
    assert!(matches!(
        block.statements[0].kind,
        StatementKind::Let { .. }
    ));
}

/// How many defaults of fields `value` holds, and whether one of them is over the count.
fn defaults(value: &Value) -> (usize, bool) {
    let mut found = (0, false);
    let mut add = |(count, over): (usize, bool)| {
        found.0 += count;
        found.1 |= over;
    };
    if let ValueKind::Call(call) = &value.kind {
        let arguments = call.arguments.iter();
        arguments.for_each(|argument| add(defaults(&argument.value)));
    }
    if let Some(member) = value.member() {
        add(defaults(&member.of));
    }
    let left_out = value.make().map(|make| make.left_out.as_slice());
    for field in left_out.unwrap_or_default() {
        add((1, field.endless == Some(Endless::Count)));
        add(defaults(&field.value));
    }
    found
}

/// TYPE-5: each struct makes two of the one before, so the defaults double at each step. A
/// short chain is lowered whole, and a long one stops at a count.
#[test]
fn the_defaults_inside_one_another_are_bounded() {
    let mut source = String::from("module m\nstruct A0 { x: i64 = 1 }\n");
    for step in 1..=14 {
        let of = step - 1;
        source += &format!("struct A{step} {{ x: i64 = A{of}().x + A{of}().x }}\n");
    }
    source += "const fn short() -> i64 => A3().x\nconst fn long() -> i64 => A14().x\n";
    let program = program(&[("m.hgl", &source)]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    assert_eq!(defaults(given(&lowered, "short")), (15, false));
    let (count, over) = defaults(given(&lowered, "long"));
    assert!(over && (1024..1100).contains(&count), "{count}");
}

/// TYPE-5, TYPE-7, EXPR-17, IDX-8, UNIT-7: a construction that leaves fields out, a list made
/// by a loop, a property of a scalar and a member made from a number or a name have plans
/// beside the typed leaves.
#[test]
fn the_other_forms_of_value_code_have_plans() {
    let program = program(&[(
        "m.hgl",
        "module m
enum Side { buy, sell }
struct Quote {
    bid: i64
    note: str?
    tags: list<i64> = [for i in 0..<2: i]
}
const fn made() -> Quote => Quote(bid: 1)
const fn listed(n: i64) -> list<i64> => [for i in 0..<n: i * n]
const fn fixed(d: dict<str, i64>) -> list<list<i64, 2>> => [for k, v in d: [for i in 0..<2: v]]
const fn three() -> list<i64> => [for i in 0..<3: i]
const fn year(d: date) -> i64 => d.year
const fn numbered(n: i64) -> Side => Side(n)
",
    )]);
    let mut diagnostics = Diagnostics::new();
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let given = |name: &str| -> &Value {
        let value = given(&lowered, name);
        assert!(matches!(value.kind, ValueKind::Typed(_)), "{value:?}");
        value
    };
    let make = given("made").make().unwrap();
    let [note, tags] = make.left_out.as_slice() else {
        panic!("{make:?}");
    };
    assert!(note.place == 1 && note.value.null_only && matches!(note.source, Source::Null));
    // The name of the loop is a local of the default alone.
    let Source::Default(scope) = &tags.source else {
        panic!("{tags:?}");
    };
    assert_eq!((tags.place, scope.locals.len()), (2, 1));
    assert!(matches!(tags.value.collection(), Some(Collection::Each(_))));

    let each = |value: &Value| match value.collection() {
        Some(Collection::Each(each)) => (**each).clone(),
        other => panic!("{other:?}"),
    };
    let listed = each(given("listed"));
    assert!(matches!(listed.over, Over::Range { .. }));
    assert_eq!((listed.names.len(), listed.passes), (1, None));
    assert_eq!(each(given("three")).passes, Some(3));
    let rows = each(given("fixed"));
    assert!(matches!(rows.over, Over::Values { .. }));
    assert_eq!((rows.names.len(), rows.passes), (2, None));
    assert_eq!(each(&rows.entry).passes, Some(2));

    let year = given("year").member().unwrap();
    assert!(year.of.local() == Some(0) && matches!(year.step, Step::Member(0)));
    assert_eq!(given("numbered").enum_from().unwrap().local(), Some(0));
}

/// TIME-8, TIME-9, END-5, CAP-4, CAP-8: what a hook asks of its run has a plan beside the
/// typed form, and the node says what it uses, through a value function too.
#[test]
fn what_a_hook_asks_of_its_run_has_a_plan() {
    use crate::capabilities::Uses;
    use crate::code::Waking;
    let program = program(&[(
        "m.hgl",
        "module m
const fn late(scheduler: Scheduler, clock: Clock) { schedule(scheduler, clock.now) }
fn asks(x: i64) -> bool {
    inject scheduler
    when valid([]) {
        passivate(x)
        schedule(scheduler, 1us)
        if valid(x) { schedule(scheduler, 2us) }
        let pending = scheduler.is_scheduled
        return scheduled()
    }
}
fn lends(x: i64) -> i64 {
    inject scheduler, clock
    when { late(scheduler, clock)
        return x }
}
",
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.module_index("m").unwrap();
    let node = |name: &str| {
        let id = (module, declaration(&program.modules[module], name));
        &lowered.nodes.declared(id, None)[0]
    };
    let Work::Handlers(handlers) = &node("asks").work else {
        panic!("a node has handlers");
    };
    let [switch, call, choice, pending, asked, ..] = &*handlers[0].body.code.statements else {
        panic!("five statements");
    };
    let Some(StatementKind::Do { value, .. }) = switch.plan.as_deref() else {
        panic!("{switch:?}");
    };
    assert_eq!(value.waking, Some(Waking::Switch(false, vec![0])));
    assert!(matches!(
        call.plan.as_deref(),
        Some(StatementKind::Do {
            effect: Effect::Void,
            ..
        })
    ));
    let StatementKind::If(choice) = &choice.kind else {
        panic!("{choice:?}");
    };
    assert!(choice.then.statements[0].plan.is_some());
    let StatementKind::Let { value, .. } = &pending.kind else {
        panic!("{pending:?}");
    };
    let property = value.member.as_ref().unwrap();
    assert_eq!(property.of.local(), Some(1));
    assert!(matches!(property.step, Step::Member(1)));
    let StatementKind::Publish {
        change: Change::Whole(value),
        ..
    } = &asked.kind
    else {
        panic!("{asked:?}");
    };
    assert_eq!(value.waking, Some(Waking::Scheduled));
    assert_eq!(node("asks").uses, Uses::default());
    let all = Uses {
        dated: true,
        clocked: true,
    };
    assert_eq!(node("lends").uses, all);
}

/// What the first handler of the node `name` of the module `m` does.
fn hook_statements<'l>(lowered: &'l crate::Lowered<'_>, name: &str) -> &'l [Statement] {
    let module = lowered.program.module_index("m").unwrap();
    let id = (module, declaration(&lowered.program.modules[module], name));
    let Work::Handlers(handlers) = &lowered.nodes.declared(id, None)[0].work else {
        panic!("a node with handlers")
    };
    &handlers[0].body.code.statements
}

/// What the first statement of that handler publishes.
fn published<'l>(lowered: &'l crate::Lowered<'_>, name: &str) -> &'l Value {
    match &hook_statements(lowered, name)[0].kind {
        StatementKind::Publish {
            change: Change::Whole(value),
            ..
        } => value,
        other => panic!("{other:?}"),
    }
}

/// The C++ writer reads each of `statements` as it is typed, beside its plan.
fn stay_typed(statements: &[&Statement]) {
    for statement in statements {
        assert!(matches!(statement.kind, StatementKind::Typed(_)));
    }
}

/// The block that the plan of a typed statement runs for its effect.
fn planned_block(statement: &Statement) -> &Block {
    stay_typed(&[statement]);
    match statement.plan.as_deref() {
        Some(StatementKind::Do { value, .. }) => match &value.kind {
            ValueKind::Do(block, None, _) => block,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// FN-7, CTRL-5, CTRL-10: a call and a block that stand as statements of a hook have a
/// plan beside the typed form, as the tail of a branch and a tail with a value do.
#[test]
fn a_call_and_a_block_of_a_hook_have_a_plan() {
    let program = program(&[(
        "m.hgl",
        "module m
fn noted(x: i64) -> i64 {
    when {
        write(\"a\")
        { write(\"b\")
            12 // x }
        if x > 1 { write(\"c\") }
        return x
    }
}
",
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let [call, block, choice, ..] = hook_statements(&lowered, "noted") else {
        panic!("three statements");
    };
    let calls = |statement: &Statement| {
        stay_typed(&[statement]);
        assert!(matches!(
            statement.plan.as_deref(),
            Some(StatementKind::Do { value, effect: Effect::Void })
                if matches!(value.kind, ValueKind::Call(_))
        ));
    };
    calls(call);
    let [inside, tail] = planned_block(block).statements.as_slice() else {
        panic!("{block:?}");
    };
    calls(inside);
    // The value of a tail is dropped, and its failure is not.
    stay_typed(&[tail]);
    assert!(matches!(
        tail.plan.as_deref(),
        Some(StatementKind::Do { value, effect: Effect::Drop }) if value.fails
    ));
    let StatementKind::If(choice) = &choice.kind else {
        panic!("{choice:?}");
    };
    calls(&choice.then.statements[0]);
}

/// CTRL-10, CTRL-16, FN-7: a block that stands as a statement of a value function, each
/// pass of an unrolled loop among them, has a plan beside the typed form. So has the
/// tail of one that is no call.
#[test]
fn a_block_of_a_value_function_has_a_plan() {
    let program = program(&[(
        "m.hgl",
        "module m
struct Point {
    x: i64
    y: i64
}
const fn plain(x: i64) -> i64 {
    var n = x
    {
        n = n + 1
        { n += 2 }
        n
    }
    { return n }
}
const fn fields(p: Point) -> i64 {
    var n = 0
    for name, v in p { n += v }
    return n
}
const fn bound(x: i64) -> i64 {
    { let y: i64 = { return x } }
    return 0
}
",
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.module_index("m").unwrap();
    let body = |name: &str| {
        let id = (module, declaration(&program.modules[module], name));
        &lowered.functions.get(id, None).unwrap().body
    };
    let [_, block, leaving] = body("plain").statements.as_slice() else {
        panic!("three statements");
    };
    let [set, inner, tail] = planned_block(block).statements.as_slice() else {
        panic!("{block:?}");
    };
    // What has a lowered form keeps it, and has no second one.
    assert!(matches!(set.kind, StatementKind::Set { .. }) && set.plan.is_none());
    let [added] = planned_block(inner).statements.as_slice() else {
        panic!("{inner:?}");
    };
    assert!(!matches!(added.kind, StatementKind::Typed(_)) && added.plan.is_none());
    stay_typed(&[tail]);
    assert!(matches!(
        tail.plan.as_deref(),
        Some(StatementKind::Do {
            effect: Effect::Drop,
            ..
        })
    ));
    // CTRL-10. The plan says which of the blocks can return from the function.
    let flow = |statement: &Statement| match statement.plan.as_deref() {
        Some(StatementKind::Do { value, .. }) => match &value.kind {
            ValueKind::Do(_, None, flow) => *flow,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    };
    assert!(matches!(flow(block), crate::code::Flow::Statements));
    assert!(matches!(flow(leaving), crate::code::Flow::Returning(false)));
    // CTRL-5. What follows a block that always returns is not reached.
    assert!(matches!(
        planned_block(leaving).statements[0].kind,
        StatementKind::Give(_)
    ));
    let leaves = |statement: &Statement| {
        let statements = vec![statement.clone()];
        Block { statements }.leaves()
    };
    assert!(leaves(leaving) && !leaves(block));
    // The typed form decides that, and it does not look into a `let`: what hgraph writes
    // after such a block is not changed by the plan.
    let bound = &body("bound").statements[0];
    planned_block(bound);
    assert!(!leaves(bound));
    // A target that asks what it does is still given the plan.
    assert!(matches!(bound.action(), StatementKind::Do { .. }));

    let [_, each, _] = body("fields").statements.as_slice() else {
        panic!("three statements");
    };
    let passes = planned_block(each).statements.iter();
    let passes = passes.filter(|pass| matches!(pass.kind, StatementKind::Typed(_)));
    let passes: Vec<_> = passes.map(planned_block).collect();
    assert_eq!(passes.len(), 2);
    // CTRL-12. Each pass binds the name and the value of its field.
    for pass in passes {
        let [name, value, ..] = pass.statements.as_slice() else {
            panic!("{pass:?}");
        };
        stay_typed(&[name, value]);
        for binding in [name, value] {
            let plan = binding.plan.as_deref();
            assert!(matches!(plan, Some(StatementKind::Let { .. })), "{plan:?}");
        }
    }
}

/// EXPR-3, CTRL-6, TIME-6: a `switch` of a hook, and an assignment to a part of a
/// cell or a `var`, have a plan too. That of a part of `out` stays a publication.
#[test]
fn a_switch_and_a_part_of_a_cell_have_a_plan() {
    let program = program(&[(
        "m.hgl",
        "module m
enum Side { buy, sell }
fn signed(side: Side, x: i64) -> i64 {
    state seen: list<i64> = [0, 0]
    when {
        seen[0] = x
        seen[1] += x
        switch side {
            case .buy: { return seen[0] }
            case .sell: { return seen[1] }
        }
    }
}
fn kept(k: str, x: i64) -> dict<str, i64> {
    inject out
    when { out[k] = x }
}
",
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let statements = |name: &str| hook_statements(&lowered, name);
    let [set, update, switch] = statements("signed") else {
        panic!("three statements");
    };
    stay_typed(&[set, update, switch]);
    let part = |statement: &Statement| match statement.plan.as_deref() {
        Some(StatementKind::SetPart { updates, .. }) => updates.is_some(),
        other => panic!("{other:?}"),
    };
    assert_eq!((part(set), part(update)), (false, true));
    let Some(StatementKind::Switch { cases, .. }) = switch.plan.as_deref() else {
        panic!("{switch:?}");
    };
    assert_eq!(cases.len(), 2);
    for (_, arm) in cases {
        // CTRL-5. The braces of an arm are a block that stands as a statement.
        let last = planned_block(&arm.statements[0]).statements.last().unwrap();
        assert!(matches!(last.kind, StatementKind::Leave));
    }
    assert!(matches!(
        statements("kept")[0].plan.as_deref(),
        Some(StatementKind::Publish { .. })
    ));
}

/// EXPR-3, CTRL-12: a `var` of a hook, what assigns it and a loop have a plan beside
/// the typed statement. An update of `out` has none.
#[test]
fn a_statement_of_a_hook_has_a_plan() {
    let program = program(&[(
        "m.hgl",
        "module m
fn total(xs: list<f64, 3>) -> f64 {
    when all_valid(xs) {
        var sum = 0.0
        for x in xs { sum += x }
        return sum
    }
}
fn kept(x: i64) -> i64 {
    inject out
    when valid(x, out) { out += x }
}
fn summed(x: i64) -> i64 {
    state sum: i64 = 7
    when { sum += x
        return sum }
}
",
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.module_index("m").unwrap();
    let statements = |name: &str| hook_statements(&lowered, name);
    let [first, each, ..] = statements("total") else {
        panic!("a variable and a loop");
    };
    stay_typed(&[first, each]);
    assert!(matches!(
        first.plan.as_deref(),
        Some(StatementKind::Var { value: Some(_), .. })
    ));
    let Some(StatementKind::For { body, .. }) = each.plan.as_deref() else {
        panic!("{each:?}");
    };
    assert!(matches!(
        body.statements[0].plan.as_deref(),
        Some(StatementKind::Do {
            effect: Effect::Store(_),
            ..
        })
    ));
    assert!(statements("kept")[0].plan.is_none());
    // TIME-6: a cell is assigned as a `var` is, and has its first value lowered.
    assert!(matches!(
        statements("summed")[0].plan.as_deref(),
        Some(StatementKind::Do {
            effect: Effect::Store(_),
            ..
        })
    ));
    let summed = (module, declaration(&program.modules[module], "summed"));
    let cells = &lowered.nodes.declared(summed, None)[0].cells;
    assert!(cells[0].initial.is_some());
}

/// TIME-7, TYPE-16, EXPR-2, CTRL-12: a write of a part of an entry has the way to it,
/// from its key on. A read of a part of an ordinary value in a local and a struct's
/// change have plans too, but for a change that names what it removes.
#[test]
fn the_parts_of_an_entry_have_plans() {
    let program = program(&[(
        "m.hgl",
        "module m
struct Row {
    sizes: list<i64, 2>
    tag: i64
}
fn kept(k: str, i: i64, x: i64) -> dict<str, Row> {
    inject out
    when { out[k].sizes[i] = x }
}
fn tagged(k: str, x: i64) -> dict<str, Row> {
    when { return delta<dict<str, Row>>(updated: {k: delta<Row>(tag: x)}) }
}
fn cut(k: str, x: i64) -> dict<str, Row> {
    when { return delta<dict<str, Row>>(updated: {k: delta<Row>(tag: x, removed: {\"sizes\",})}) }
}
fn total(book: dict<str, Row>) -> i64 {
    when {
        var sum = 0
        for key, row in book { sum = row.tag }
        return sum
    }
}
",
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.module_index("m").unwrap();
    let statements = |name: &str| {
        let id = (module, declaration(&program.modules[module], name));
        let Work::Handlers(handlers) = &lowered.nodes.declared(id, None)[0].work else {
            panic!("a node with handlers")
        };
        &handlers[0].body.code.statements
    };
    let Some(StatementKind::Publish {
        to,
        change: Change::Whole(value),
    }) = statements("kept")[0].plan.as_deref()
    else {
        panic!("a write with a plan");
    };
    let [Step::Key(key), Step::Member(0), Step::Position(index)] = to.path.as_slice() else {
        panic!("{to:?}");
    };
    assert_eq!(
        (key.local(), index.local(), value.local()),
        (Some(0), Some(1), Some(2))
    );

    // The change of the one entry that the function publishes.
    let entry = |name: &str| -> &Value {
        let StatementKind::Publish {
            change: Change::Whole(value),
            ..
        } = &statements(name)[0].kind
        else {
            panic!("a publication");
        };
        let Some(Collection::Delta(properties)) = value.collection.as_deref() else {
            panic!("{value:?}");
        };
        let [(Changes::Given, updated)] = properties.as_slice() else {
            panic!("{properties:?}");
        };
        match updated.collection.as_deref() {
            Some(Collection::Dict(entries)) => &entries[0].1,
            other => panic!("{other:?}"),
        }
    };
    let made = entry("tagged").make.as_ref().unwrap();
    assert!(matches!(made.parts.as_slice(), [(1, value)] if value.local() == Some(1)));
    assert!(entry("cut").make.is_none());

    let Some(StatementKind::For { body, .. }) = statements("total")[1].plan.as_deref() else {
        panic!("a loop with a plan");
    };
    let Some(StatementKind::Set { value, .. }) = body.statements[0].plan.as_deref() else {
        panic!("{body:?}");
    };
    let part = value.part.as_ref().unwrap();
    assert!(matches!(part.path.as_slice(), [Step::Member(1)]));
}

/// END-3, TYPE-16d: what an input of any type but a window published, and a change that names
/// positions or what it takes away, have plans beside the typed leaves.
#[test]
fn a_delta_of_any_type_has_a_plan() {
    use crate::code::Move;
    let program = program(&[(
        "m.hgl",
        "module m
struct Quote {
    bid: i64
    ask: i64
}
fn scalar(x: i64) -> i64 { when { return delta_value(x) } }
fn parts(q: Quote) -> Quote { when { return delta_value(q) } }
fn window(w: rolling_window<i64, 2>) -> i64 { when modified(w) { return delta_value(w) } }
fn placed(i: i64, x: i64) -> list<i64, 2> {
    when { return delta<list<i64, 2>>(removed: {1,}, updated: {i: x}) }
}
fn cut(x: i64) -> Quote { when { return delta<Quote>(ask: x, removed: {\"bid\",}) } }
fn kept(x: i64) -> Quote { when { return delta<Quote>(ask: x) } }
",
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let published = |name: &str| published(&lowered, name);
    for name in ["scalar", "parts"] {
        let plan = published(name).collection.as_deref();
        assert!(matches!(plan, Some(Collection::Received(0))), "{plan:?}");
    }
    assert!(published("window").collection.is_none());
    let Some(Collection::Moves(moves)) = published("placed").collection.as_deref() else {
        panic!("a change with a plan");
    };
    let [Move::Lost(_), Move::Element(position, given)] = moves.as_slice() else {
        panic!("{moves:?}");
    };
    assert_eq!((position.local(), given.local()), (Some(0), Some(1)));
    let cut = published("cut");
    assert!(cut.make.is_none());
    assert!(matches!(
        cut.collection.as_deref(),
        Some(Collection::Moves(moves)) if matches!(moves.as_slice(), [Move::Part(1, _), Move::Lost(_)])
    ));
    let kept = published("kept");
    assert!(kept.make.is_some() && kept.collection.is_none());
}

/// TIME-7, TYPE-16, END-6, END-8, END-11: a write and an `invalidate` of an entry of
/// `out`, a read and a question of one of an input, a change and what an input published have plans beside the typed
/// leaves. A property that is read of a change has none yet.
#[test]
fn a_collection_has_plans() {
    let program = program(&[(
        "m.hgl",
        "module m
fn kept(k: str, x: i64) -> dict<str, i64> {
    inject out
    when {
        out[k] = x
        invalidate(out[k])
        if x > 1 { invalidate(out) }
        return delta<dict<str, i64>>(removed: {k,})
    }
}
fn read(book: dict<str, i64>, k: str) -> i64 { when { return book[k] } }
fn since(book: dict<str, i64>, k: str) -> bool {
    when { return last_modified(book[k]) == null }
}
fn passed(ids: set<str>) -> atomic<set<str>> { when { return delta_value(ids).added } }
fn whole(k: str) -> set<str> { when { return {k,} } }
fn cleared(x: i64) -> i64 {
    inject out
    when { invalidate(out) }
}
",
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let statements = |name: &str| hook_statements(&lowered, name);
    let published = |name: &str| published(&lowered, name);
    let [write, clear, choice, change, ..] = statements("kept") else {
        panic!("four statements");
    };
    assert!(matches!(write.kind, StatementKind::Typed(_)));
    let Some(StatementKind::Publish {
        to,
        change: Change::Whole(value),
    }) = write.plan.as_deref()
    else {
        panic!("{write:?}");
    };
    let [Step::Key(key)] = to.path.as_slice() else {
        panic!("{to:?}");
    };
    assert!(to.root.is_some());
    assert_eq!((key.local(), value.local()), (Some(0), Some(1)));
    let cleared = |plan: Option<&StatementKind>| {
        let Some(StatementKind::Do { value, .. }) = plan else {
            panic!("{plan:?}");
        };
        match value.collection.as_deref() {
            Some(Collection::Invalidate(key)) => key.as_deref().and_then(Value::local),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(cleared(clear.plan.as_deref()), Some(0));
    assert_eq!(cleared(statements("cleared")[0].plan.as_deref()), None);
    let StatementKind::If(choice) = &choice.kind else {
        panic!("{choice:?}");
    };
    assert_eq!(cleared(choice.then.statements[0].plan.as_deref()), None);
    let StatementKind::Publish {
        change: Change::Whole(value),
        ..
    } = &change.kind
    else {
        panic!("{change:?}");
    };
    let Some(Collection::Delta(properties)) = value.collection.as_deref() else {
        panic!("{value:?}");
    };
    let [(Changes::Removed, keys)] = properties.as_slice() else {
        panic!("{properties:?}");
    };
    assert!(matches!(
        keys.collection.as_deref(),
        Some(Collection::Set(members)) if members.len() == 1
    ));

    let part = published("read").part.as_ref().unwrap();
    assert!(matches!(part.path.as_slice(), [Step::Key(key)] if key.local() == Some(1)));
    let ValueKind::TestNull(asked, true, _) = &published("since").kind else {
        panic!("a test against null");
    };
    let part = asked.part.as_ref().unwrap();
    assert_eq!(part.asks, Some(EndpointOperation::LastModified));
    assert!(published("passed").collection.is_none());
    assert!(matches!(
        published("whole").collection.as_deref(),
        Some(Collection::Set(_))
    ));
}

/// FMT-2, FMT-7, FMT-9. Repeated places share a held argument, with a
/// separate mark and specifier per place. Only operands can still be typed.
#[test]
fn format_is_an_operation_in_the_function_dump() {
    use crate::code::{FormatInput, FormatOption, FormatPart};
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn show(x: Marked<i64>) -> str =>
    format{ticked: "!"}("{*n:04x}{n}{wall_time:%S}", n: x)
"#,
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.module_index("m").unwrap();
    let id = (module, declaration(&program.modules[module], "show"));
    let function = lowered.functions.get(id, None).unwrap();
    let StatementKind::Give(Some(value)) = &function.body.statements[0].kind else {
        panic!()
    };
    let plan = value.format().unwrap();
    assert_eq!(plan.arguments.len(), 2);
    assert!(matches!(plan.ticked, FormatOption::Given(0)));
    assert!(matches!(plan.not_valid, FormatOption::Default(_)));
    assert!(matches!(plan.arguments[1].input, FormatInput::Marked(_)));
    assert_eq!(plan.arguments[1].value.local(), Some(0));
    assert_eq!(
        plan.parts,
        [
            FormatPart::Field {
                argument: 1,
                marked: true,
                specifier: "04x".into()
            },
            FormatPart::Field {
                argument: 1,
                marked: false,
                specifier: String::new()
            },
            FormatPart::Clock {
                name: "wall_time".into(),
                specifier: "%S".into()
            },
        ]
    );
    let dump = crate::print::functions(&lowered, Some(module));
    assert!(
        dump.starts_with("=== functions 1 typed statements 0 values 0"),
        "{dump}"
    );
    assert!(
        dump.contains(&format!("format {:?}", plan.pattern)),
        "{dump}"
    );
}

/// FMT-8, FMT-9. The private renderer borrows its input and takes the
/// injected clock. Both indices exclude the pattern.
#[test]
fn format_binds_the_graph_clock_and_endpoint() {
    use crate::code::{FormatInput, FormatOption, FormatPart};
    let program = program(&[(
        "render.hgl",
        r#"module core part render_test
fn render_input(x: i64) -> str {
    inject clock
    when { return _format{not_valid: "_"}("{engine_time:%S}{*}", clock, x) }
}
"#,
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.core().unwrap();
    let id = (
        module,
        declaration(&program.modules[module], "render_input"),
    );
    let Work::Handlers(handlers) = &lowered.nodes.declared(id, None)[0].work else {
        panic!("a node with handlers")
    };
    let StatementKind::Publish {
        change: Change::Whole(value),
        ..
    } = &handlers[0].body.code.statements[0].kind
    else {
        panic!()
    };
    let plan = value.format().unwrap();
    assert!(matches!(plan.not_valid, FormatOption::Given(0)));
    assert_eq!(plan.clock, Some(1));
    assert!(matches!(plan.arguments[2].input, FormatInput::Endpoint(_)));
    assert!(matches!(
        plan.parts[1],
        FormatPart::Field {
            argument: 2,
            marked: true,
            ..
        }
    ));
}

/// TIME-7, END-11. Fixed positions keep their expressions beside the
/// typed statements so each target can evaluate them once.
#[test]
fn an_output_position_has_a_write_and_a_clear_plan() {
    let program = program(&[(
        "m.hgl",
        "module m
fn edit(i: i64, j: i64) -> list<f64, 4> {
    inject out
    when {
        out[i] = 1.0
        invalidate(out[j])
    }
}
",
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.module_index("m").unwrap();
    let id = (module, declaration(&program.modules[module], "edit"));
    let Work::Handlers(handlers) = &lowered.nodes.declared(id, None)[0].work else {
        panic!("a node with handlers")
    };
    let statements = &handlers[0].body.code.statements;
    let Some(StatementKind::Publish { to, .. }) = statements[0].plan.as_deref() else {
        panic!("a planned write")
    };
    assert!(matches!(&to.path[..], [Step::Position(i)] if i.local() == Some(0)));
    let Some(StatementKind::Do { value, .. }) = statements[1].plan.as_deref() else {
        panic!("a planned invalidation")
    };
    let part = value.part.as_ref().unwrap();
    assert_eq!(Some(part.root), to.root);
    assert_eq!(part.asks, Some(EndpointOperation::Invalidate));
    assert!(matches!(&part.path[..], [Step::Position(j)] if j.local() == Some(1)));
}

/// FN-16, TIME-10. What designates has a plan beside its typed statement: the input and the
/// path, with the key that this statement evaluates. A `return` leaves, and `out =` does not.
/// The node lists each path once.
#[test]
fn a_designation_has_a_plan() {
    let program = program(&[(
        "m.hgl",
        "module m
fn pick(k: str, ref low: i64, high: i64, book: dict<str, i64>) -> ref i64 {
    inject out
    when {
        out = high
        out = book[k]
        let other = low
        out = high
        return other
    }
}
",
    )]);
    let lowered = crate::lower(&program, LIMITS, PASSES, &mut Diagnostics::new());
    let module = program.module_index("m").unwrap();
    let id = (module, declaration(&program.modules[module], "pick"));
    let node = &lowered.nodes.declared(id, None)[0];
    let paths: Vec<_> = node
        .designates
        .iter()
        .map(|made| (made.local, &made.path))
        .collect();
    assert_eq!(
        paths,
        [(2, &Path::Whole), (3, &Path::Key(())), (1, &Path::Sample)]
    );
    let statements = hook_statements(&lowered, "pick");
    let plans: Vec<_> = statements
        .iter()
        .map(|statement| {
            assert!(matches!(statement.kind, StatementKind::Typed(_)));
            match statement.plan.as_deref() {
                Some(StatementKind::Designate {
                    local,
                    path,
                    leaves,
                }) => {
                    let key = match path {
                        Path::Key(key) => key.local(),
                        _ => None,
                    };
                    (*local, key, *leaves)
                }
                other => panic!("{other:?}"),
            }
        })
        .collect();
    assert_eq!(
        plans,
        [
            (2, None, false),
            (3, Some(0), false),
            (2, None, false),
            (1, None, true),
        ]
    );
}
