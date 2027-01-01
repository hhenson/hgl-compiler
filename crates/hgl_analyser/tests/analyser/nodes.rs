//! The analyser against the rules on a node's hooks. Each test cites
//! its rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{body, module};
use hgl_analyser::hir::{EndpointOperation, ExprKind, Hook, Stmt};

/// No lines.
const NONE: [&str; 0] = [];

/// FN-3: "In a hook a temporal parameter is a value of its declared
/// type, read as in a value function". FN-2: a node's body is its
/// declarations and then its hooks. TIME-9: "The operations on an
/// endpoint are intrinsics of the language ... each takes a temporal
/// input of the enclosing function by its name, or `out`". TIME-7: "`out`
/// is read in a `when` and in `stop`, and written only in a `when`".
/// FN-7: a `return` with no value "ends the evaluation and publishes
/// nothing itself".
#[test]
fn a_hook_is_read_as_value_code() {
    let checked = module(concat!(
        "fn counted(value: i64, const step: i64) -> i64 {\n",
        "    state seen: i64 = 0\n",
        "    cache scale: i64 = step * 2\n",
        "    inject out, scheduler\n",
        "    start { }\n",
        "    when modified() && valid(value) {\n",
        "        seen += value * scale\n",
        "        if seen > 100 {\n",
        "            invalidate(out)\n",
        "            return\n",
        "        }\n",
        "        let published = delta_value(value)\n",
        "        let when_last = last_modified(value)\n",
        "        out = seen\n",
        "    }\n",
        "    when scheduled() && valid([]) { return seen }\n",
        "    stop { let last = out }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    let body = body(&checked, "counted");
    let locals: Vec<String> = body
        .locals
        .iter()
        .map(|local| format!("{}: {}", local.name, local.ty))
        .collect();
    assert_eq!(
        locals,
        [
            "value: i64",
            "step: i64",
            "seen: i64",
            "scale: i64",
            "out: i64",
            "scheduler: Scheduler",
            "published: i64",
            "when_last: datetime?",
            "last: i64",
        ]
    );
    // Its declarations and then its hooks.
    let shape: Vec<String> = body
        .statements
        .iter()
        .map(|statement| match statement {
            Stmt::Declare { local, .. } => format!("declare {}", body.locals[*local].name),
            Stmt::Inject { local, .. } => format!("inject {}", body.locals[*local].name),
            Stmt::Hook { hook, .. } => hook.as_str().to_string(),
            other => panic!("a declaration or a hook: {other:?}"),
        })
        .collect();
    assert_eq!(
        shape,
        [
            "declare seen",
            "declare scale",
            "inject out",
            "inject scheduler",
            "start",
            "when",
            "when",
            "stop",
        ]
    );
    // `valid([])`: the endpoints named, here none.
    let Stmt::Hook {
        hook: Hook::When,
        condition: Some(condition),
        ..
    } = &body.statements[6]
    else {
        panic!("a `when` with a condition");
    };
    let (_, _, right) = condition.kind.binary().expect("`&&`");
    assert_eq!(
        right.kind,
        ExprKind::Endpoint {
            operation: EndpointOperation::Valid,
            inputs: Some(Vec::new()),
        }
    );
}

/// TIME-9: an endpoint operation "takes a temporal input of the
/// enclosing function by its name, or `out`". TIME-7: "`start` neither
/// reads nor writes it, and a `return` with a value stands in neither
/// `start` nor `stop`." FN-3: "A runtime hook can call value helpers but
/// cannot silently construct a temporal child call."
#[test]
fn a_hook_rejects_what_its_phase_has_not() {
    let checked = module(concat!(
        "fn doubled(value: i64) -> i64 => value\n",
        "fn bad(value: i64, other: f64, const step: i64) -> i64 {\n",
        "    state seen: i64 = 0\n",
        "    inject out\n",
        "    start {\n",
        "        let first = out\n",
        "        return 1\n",
        "    }\n",
        // A state, a `const` parameter and an expression are no
        // endpoints.
        "    when valid(seen) && modified(step) {\n",
        "        let late = delta_value(value + 1)\n",
        // A sequence is a selector's form: `delta_value` takes one
        // endpoint by its name.
        "        let both = delta_value([value, other])\n",
        "        let none = last_modified([])\n",
        "        return other\n",
        "    }\n",
        // SOURCE-1 rejects the anonymous function's `yield`. It cannot
        // classify the enclosing node as a source (FN-2, FN-14).
        "    when {\n",
        "        (fn() { yield 0s: 1 })()\n",
        "        return doubled(value)\n",
        "    }\n",
        "    stop {\n",
        "        out = 2\n",
        "        invalidate(out)\n",
        "        let last = valid(out)\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:21 phase/out.lifecycle TIME-7",
            "m.hgl:8:16 phase/out.lifecycle TIME-7",
            "m.hgl:10:16 phase/endpoint.argument TIME-9",
            "m.hgl:10:34 phase/endpoint.argument TIME-9",
            "m.hgl:11:32 phase/endpoint.argument TIME-9",
            "m.hgl:12:32 phase/endpoint.argument TIME-9",
            "m.hgl:13:34 phase/endpoint.argument TIME-9",
            "m.hgl:14:16 type/type.mismatch EXPR-5",
            "m.hgl:17:17 phase/yield.outside_source SOURCE-1",
            "m.hgl:18:16 function-kind/call.role FN-3",
            "m.hgl:21:9 phase/out.lifecycle TIME-7",
            "m.hgl:22:9 phase/out.lifecycle TIME-7",
        ]
    );
}

/// TIME-3: "`valid()` requires all temporal inputs to be valid;
/// `valid(a, b)` requires both named inputs, and similarly for more
/// inputs. Omitting either selector uses the same default as its
/// zero-argument form. `valid([])` requires no inputs to be valid. A
/// selector sets
/// subscription or admission when it stands alone in the header or
/// appears as a top-level conjunct. Selectors under negation or
/// disjunction leave the default in place." TIME-4: "A payload read
/// under manual admission must be dominated by a successful guard. A
/// guard is a test of `valid(input)`, on the input by its name, that
/// holds where the read stands: in the branch it holds for, in the
/// right operand of the `&&` it guards, and after a branch that
/// returns".
#[test]
fn a_payload_is_read_where_its_input_is_admitted_or_guarded() {
    let checked = module(concat!(
        // The temporal chapter's `manual_forward`, with a second input.
        "fn manual(value: i64, other: i64) -> i64 {\n",
        "    inject out\n",
        "    when modified() && valid([]) {\n",
        "        if valid(value) { return value }\n",
        "        if !valid(other) {\n",
        "            invalidate(out)\n",
        "            return\n",
        "        }\n",
        "        return other\n",
        "    }\n",
        "}\n",
        // The default: every input is valid.
        "fn defaulted(value: i64, other: i64) -> i64 {\n",
        "    when modified(value) { return value + other }\n",
        "}\n",
        // A selector that names its inputs admits those.
        "fn named(a: i64, b: i64, c: i64) -> i64 {\n",
        "    when valid(a, b) && a > 0 { return a + b }\n",
        "}\n",
        // Under a negation the default stays in place.
        "fn negated(value: i64, flag: bool) -> i64 {\n",
        "    when !valid(flag) || value > 0 { return value }\n",
        "}\n",
        // A top-level selector admits its input for the whole header,
        // whatever order the conjuncts are written in.
        "fn ordered(value: i64) -> i64 {\n",
        "    when value > 0 && valid(value) { return value }\n",
        "}\n",
        // A name a declaration binds is a call of it, and no selector:
        // the default stays in place.
        "const fn ready() -> bool => true\n",
        "fn helped(value: i64) -> i64 {\n",
        "    when ready() { return value }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
}

/// TIME-3: "`valid(a, b)` requires both named inputs", and "Omitting the
/// validity selector requires all temporal inputs to be valid". `out` is
/// no input: `valid(out)` names none, and the default stands beside it
/// (hgl-compiler#2392). One that names an input beside `out` sets the
/// admission, as `valid([])` does.
#[test]
fn a_selector_of_out_alone_leaves_the_default_admission() {
    for header in [
        "valid(out)",
        "(valid(out))",
        "modified(a) && valid(out)",
        "valid(out) && a > 0",
        "a > 0 && valid(out)",
        "valid(out) && valid(out)",
        "valid(out) && valid()",
        "valid(out) && valid(a, b)",
        "valid(a, out, b)",
        "!valid(out)",
        "all_valid(out)",
        "scheduled() && valid(out)",
    ] {
        let result = if header == "all_valid(out)" {
            ("list<i64, 1>", "[a + b]")
        } else {
            ("i64", "a + b")
        };
        let checked = module(&format!(
            "fn total(a: i64, b: i64) -> {} {{\n    inject out, scheduler\n    \
             when {header} {{ return {} }}\n}}\n",
            result.0, result.1
        ));
        assert_eq!(checked.summary(), NONE, "{header}");
    }
    for header in [
        "valid(out) && valid([])",
        "valid([]) && valid(out)",
        "valid(out) && valid(a)",
        "valid(out, a)",
    ] {
        let checked = module(&format!(
            "fn total(a: i64, b: i64) -> i64 {{\n    inject out\n    \
             when {header} {{ return b }}\n}}\n"
        ));
        let column = 20 + header.len();
        assert_eq!(
            checked.summary(),
            [format!("m.hgl:4:{column} phase/payload.unguarded TIME-4")],
            "{header}"
        );
    }
}

/// TIME-3, FN-19: `out` beside an entry of a pack is held as the entry
/// is, and the entry sets the admission (hgl-compiler#2392).
#[test]
fn a_selector_of_out_and_a_pack_entry_sets_the_admission() {
    let checked = module(concat!(
        "fn first(args: ...i64) -> i64 {\n",
        "    inject out\n",
        "    when valid(out, args[0]) { return args[0] }\n",
        "    when valid(out, args[0]) { return args[1] }\n",
        "    when valid(out) { return args[1] }\n",
        "}\n",
        "fn both(a: i64, b: i64) -> i64 => first(a, b)\n",
    ));
    // `args[1]` under the second header, which names `args[0]`.
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:39 phase/payload.unguarded TIME-4"]
    );
}

/// TIME-9: a selector is the language's `valid`, the name nothing
/// binds. Where a module declares the name, a call of it is a call of
/// that declaration: it sets no admission, and the default stands.
/// (TIME-9 also has the name not taken by a declaration, which is not
/// reported yet: only the reads are looked at here.)
#[test]
fn a_declared_name_is_a_call_and_sets_no_admission() {
    let checked = module(concat!(
        "const fn valid() -> bool => true\n",
        "fn helped(value: i64) -> i64 {\n",
        "    when valid() { return value }\n",
        "}\n",
    ));
    let unguarded: Vec<String> = checked
        .summary()
        .into_iter()
        .filter(|line| line.contains("payload.unguarded"))
        .collect();
    assert_eq!(unguarded, NONE);
}

/// TIME-4: an unguarded payload read under manual admission rejects. "A
/// saved bool proves nothing." TIME-5: "State initializers cannot read
/// current temporal inputs."
#[test]
fn an_unguarded_payload_read_is_rejected() {
    let checked = module(concat!(
        "fn unguarded(value: i64) -> i64 {\n",
        "    when valid([]) { return value + 1 }\n",
        "}\n",
        // `b` is not among those the header admits.
        "fn partial(a: i64, b: i64) -> i64 {\n",
        "    when valid(a) { return a + b }\n",
        "}\n",
        "fn saved(value: i64) -> i64 {\n",
        "    when valid([]) {\n",
        "        let on = valid(value)\n",
        "        if on { return value }\n",
        "        return 0\n",
        "    }\n",
        "}\n",
        // The header's own condition is read under its admission.
        "fn header(value: i64) -> i64 {\n",
        "    when valid([]) && value > 0 { return 1 }\n",
        "}\n",
        "fn seeded(value: i64, const first: i64) -> i64 {\n",
        "    state kept: i64 = first\n",
        "    state seen: i64 = value\n",
        "    when { return seen + kept }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:29 phase/payload.unguarded TIME-4",
            "m.hgl:6:32 phase/payload.unguarded TIME-4",
            "m.hgl:11:24 phase/payload.unguarded TIME-4",
            "m.hgl:16:23 phase/payload.unguarded TIME-4",
            "m.hgl:20:23 phase/state.input_read TIME-5",
        ]
    );
}

/// TIME-5: "`start` reads no temporal input and gives none to an
/// endpoint operation: it runs before any has a value. `stop` reads a
/// temporal input under manual admission, as a `when` under
/// `valid([])` does: no header stands over it, so each payload read is
/// dominated by a guard (TIME-4)."
#[test]
fn start_reads_no_input_and_stop_reads_one_under_a_guard() {
    let checked = module(concat!(
        "fn last_seen(value: i64, other: i64) -> i64 {\n",
        "    state last: i64 = 0\n",
        "    state seen: bool = false\n",
        "    start {\n",
        // A read, and an endpoint operation.
        "        last = value\n",
        "        seen = valid(value)\n",
        "    }\n",
        "    when { return value }\n",
        "    stop {\n",
        // Under its guard, and after a guard that returns.
        "        if valid(value) { last = value }\n",
        "        if valid(value) && valid(other) { last = value + other }\n",
        // No guard, and the guard of another input.
        "        last = value\n",
        "        if valid(value) { last = other }\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:16 phase/input.lifecycle TIME-5",
            "m.hgl:7:16 phase/input.lifecycle TIME-5",
            "m.hgl:13:16 phase/payload.unguarded TIME-5",
            "m.hgl:14:34 phase/payload.unguarded TIME-5",
        ]
    );
}

/// TIME-3: "`modified(a, b)` subscribes to both named inputs, and
/// similarly for more inputs ... `valid(a, b)` requires both named
/// inputs, and similarly for more inputs ... `valid([])` requires no
/// inputs to be valid." TIME-9: an endpoint operation takes a temporal
/// input "by its name". So a sequence that names inputs is no form of a
/// selector. TIME-4: an input the selector does not name needs its
/// guard, and a guard names several as a header does.
#[test]
fn a_selector_names_its_inputs_each_by_its_name() {
    let checked = module(concat!(
        "fn three(a: i64, b: i64, c: i64) -> i64 {\n",
        "    when valid(a, b, c) { return a + b + c }\n",
        "    when valid(a, b) {\n",
        // `c` is not among those named.
        "        return a + c\n",
        "    }\n",
        "    when valid([]) {\n",
        "        if valid(a, b) { return a + b }\n",
        "    }\n",
        // A subscription to the inputs named: validity is the default,
        // every input.
        "    when modified(a, b) { return a + c }\n",
        // Forms the chapter does not have: a sequence that names
        // inputs.
        "    when valid([a, b]) { return a }\n",
        "    when modified([a]) { return a }\n",
        // A constant, and a name given twice, among those named.
        "    when valid(a, 1) { return a }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:20 phase/payload.unguarded TIME-4",
            "m.hgl:11:16 phase/endpoint.argument TIME-9",
            "m.hgl:12:19 phase/endpoint.argument TIME-9",
            "m.hgl:13:19 phase/endpoint.argument TIME-9",
        ]
    );
}

/// TIME-3: "`modified([])` subscribes to no input: the node's scheduler
/// or alarm is then what wakes the handler. Where the node injects
/// neither, or its `start` does not use the one it injects, nothing
/// wakes it: the node is dormant, and the selector is warned of
/// (`node.no_activation`, ERR-10). Any use in `start` counts; what a
/// function given the capability does with it is not followed. A node
/// that is dormant by design acknowledges the warning." ERR-1: "A
/// warning does not reject valid source."
#[test]
fn a_dormant_node_is_warned_of() {
    let checked = module(concat!(
        // The chapter's `sampled`.
        "fn sampled(a: f64, const every: duration = 1s) -> f64 {\n",
        "    inject scheduler\n",
        "    start { schedule(scheduler, every) }\n",
        "    when modified([]) && valid([]) {\n",
        "        schedule(scheduler, every)\n",
        "        if valid(a) { return a }\n",
        "    }\n",
        "}\n",
        // Any use in `start` counts: an alarm in a branch, a local the
        // scheduler is bound to, a function it is given to, and with
        // `start` written after the handler.
        "fn alarmed(a: f64) -> f64 {\n",
        "    inject alarm\n",
        "    start {\n",
        "        if true { schedule((alarm), 1s) }\n",
        "    }\n",
        "    when modified([]) { return a }\n",
        "}\n",
        "fn renamed(a: f64) -> f64 {\n",
        "    inject scheduler\n",
        "    start { let timer = scheduler }\n",
        "    when modified([]) { return a }\n",
        "}\n",
        "const fn armed(scheduler: Scheduler) -> i64 => 0\n",
        "fn helped(a: f64) -> f64 {\n",
        "    inject scheduler\n",
        "    when modified([]) { return a }\n",
        "    start { armed(scheduler) }\n",
        "}\n",
        // Nothing injected that wakes it.
        "fn dormant(a: f64) -> f64 {\n",
        "    when modified([]) && valid([]) { return 0.0 }\n",
        "}\n",
        // Injected, and no `start`.
        "fn unstarted(a: f64) -> f64 {\n",
        "    inject scheduler\n",
        "    when modified([]) { return a }\n",
        "}\n",
        // A `start` that does not use it: the scheduler is used only in
        // the handler it would wake.
        "fn idle(a: f64) -> f64 {\n",
        "    inject scheduler, logger\n",
        "    start { log_info(logger, \"up\") }\n",
        "    when modified([]) {\n",
        "        schedule(scheduler, 1s)\n",
        "        return a\n",
        "    }\n",
        "}\n",
        // Dormant by design: as core's `null_sink` is.
        "@suppress_warning(\"node.no_activation\")\n",
        "fn discarded(a: f64) {\n",
        "    when modified([]) { }\n",
        "}\n",
        // Another warning's name acknowledges nothing of this one.
        "@suppress_warning(\"statement.no_effect\")\n",
        "fn other(a: f64) {\n",
        "    when modified([]) { }\n",
        "}\n",
        // The string's value names the warning, however it is spelled.
        "@suppress_warning(\"node\\u{2e}no_activation\")\n",
        "fn escaped(a: f64) {\n",
        "    when modified([]) { }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:29:10 warning/node.no_activation TIME-3",
            "m.hgl:33:10 warning/node.no_activation TIME-3",
            "m.hgl:38:10 warning/node.no_activation TIME-3",
            "m.hgl:49:10 warning/node.no_activation TIME-3",
        ]
    );
    // Each is accepted: a warning rejects nothing.
    assert!(!checked.rejected);
}

/// TIME-3: "A selector sets subscription or admission when it stands
/// alone in the header or appears as a top-level conjunct. Selectors
/// under negation or disjunction leave the default in place." Read "as a
/// bool ... in another body or under a negation or a disjunction, it is
/// true in a cycle where no temporal input was modified": no selector,
/// so the handler subscribes to every input ("A handler with no
/// `modified` selector subscribes to every temporal input"), which wakes
/// it, and the node is not dormant. A selector alone and as a top-level
/// conjunct is warned of (`node.no_activation`).
#[test]
fn an_empty_selection_that_is_no_selector_leaves_the_node_awake() {
    let checked = module(concat!(
        "fn negated(a: f64) -> bool {\n",
        "    when !modified([]) { return true }\n",
        "}\n",
        "fn in_body(a: f64) -> bool {\n",
        "    when { return modified([]) }\n",
        "}\n",
        "fn either(a: f64) -> bool {\n",
        "    when modified([]) || modified(a) { return true }\n",
        "}\n",
        "fn guarded(a: f64) -> bool {\n",
        "    when {\n",
        "        if modified([]) { return false }\n",
        "        return true\n",
        "    }\n",
        "}\n",
        // The control: a selector, alone and as a top-level conjunct.
        "fn alone(a: f64) -> bool {\n",
        "    when modified([]) { return true }\n",
        "}\n",
        "fn conjunct(a: f64) -> bool {\n",
        "    when valid(a) && modified([]) { return true }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:18:10 warning/node.no_activation TIME-3",
            "m.hgl:21:22 warning/node.no_activation TIME-3",
        ]
    );
}

/// What the first `when` of `name` requires valid, as the hook's record
/// of its header (`hir::Header`) has it, by the inputs' names.
fn required(checked: &common::Checked, name: &str) -> Vec<String> {
    let body = body(checked, name);
    body.statements
        .iter()
        .find_map(|statement| match statement {
            Stmt::Hook {
                header: Some(header),
                ..
            } => Some(
                header
                    .required
                    .iter()
                    .map(|local| body.locals[*local].name.clone())
                    .collect(),
            ),
            _ => None,
        })
        .expect("the node has a `when`")
}

/// TIME-9: "`modified` and `valid` are selectors in a `when` header
/// (TIME-3): there they are forms of the language, which set
/// subscription and admission." Core's `valid` is that selector however
/// it is named: `c::valid(a)`, with `use core as c`, admits `a` as
/// `valid(a)` does, and no other input (TIME-4: "A payload read under
/// manual admission must be dominated by a successful guard"). The
/// body's reads are judged by the hook's record of its header, which
/// the target follows: one decision.
#[test]
fn a_selector_named_through_an_alias_is_the_selector() {
    let checked = module(concat!(
        "use core as c\n",
        "fn qualified(a: i64, b: i64) -> i64 {\n",
        "    when c::valid(a) { return a + b }\n",
        "}\n",
        "fn plain(a: i64, b: i64) -> i64 {\n",
        "    when valid(a) { return a + b }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:35 phase/payload.unguarded TIME-4",
            "m.hgl:7:32 phase/payload.unguarded TIME-4",
        ]
    );
    assert_eq!(required(&checked, "qualified"), ["a"]);
    assert_eq!(required(&checked, "plain"), ["a"]);
}

/// TIME-3: "A selector sets subscription or admission when it stands
/// alone in the header or appears as a top-level conjunct ... Omitting
/// the validity selector requires all temporal inputs to be valid." A
/// configured `&&{...}` is the call of the candidate of core's `and_`
/// that its configuration selects (OPS-5, GEN-5), which need not be a
/// conjunction: nothing under it is a top-level conjunct, and the
/// default stands, as in a header with no selector. The body's reads
/// are judged by the hook's record, which the target follows.
#[test]
fn a_selector_under_a_configured_operator_sets_nothing() {
    let checked = module(concat!(
        "impl const fn and_(lhs: bool, rhs: bool, strict: bool) -> bool => lhs && rhs\n",
        "fn configured(a: i64, b: bool, d: i64) -> i64 {\n",
        "    when valid(a) &&{strict: true} b { return a + d }\n",
        "}\n",
        "fn unselected(a: i64, b: bool, d: i64) -> i64 {\n",
        "    when b { return a + d }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(required(&checked, "configured"), ["a", "b", "d"]);
    assert_eq!(required(&checked, "unselected"), ["a", "b", "d"]);
}

/// TIME-8 forbids capability captures even under an operator
/// configuration that is itself rejected.
#[test]
fn a_nested_function_cannot_capture_an_enclosing_capability_alias() {
    let checked = module(concat!(
        "fn holds(value: bool) -> bool {\n",
        "    inject clock\n",
        "    when {\n",
        "        let alias = clock\n",
        "        let reader = fn() => fn() => true &&{strict: alias} false\n",
        "        return value\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            // FN-17: a function is no local and no result.
            "m.hgl:6:22 type/function.value FN-17",
            "m.hgl:6:30 type/function.value FN-17",
            // EXPR-10: core's `and_` declares no option.
            "m.hgl:6:46 name/argument.unknown EXPR-10",
            "m.hgl:6:54 injectable/capability.as_value TIME-8",
        ]
    );
}

/// TIME-8: "A capability is used within the node that injects it and is
/// not retained: it is not the value of a `state` or a `cache`, an entry
/// of a tuple, list, set, dictionary, or struct, what a function
/// returns, what a node publishes, or a capture of an anonymous function
/// (FN-14). Binding one to a `let` and giving one to a parameter of its
/// type are uses." TIME-7: `out` is the node's result, read as a value.
#[test]
fn a_capability_is_used_and_not_retained() {
    let checked = module(concat!(
        "struct Kept { value: i64 }\n",
        "const fn stamped(at: datetime, value: i64) -> i64 => value\n",
        "fn uses(value: i64) -> i64 {\n",
        "    state held: i64 = 0\n",
        "    inject clock, logger, scheduler, out\n",
        "    start { schedule(scheduler, 0s) }\n",
        "    when {\n",
        // Uses: a property, an argument, a `let`.
        "        log_info(logger, \"tick\")\n",
        "        let now = (clock).evaluation_time\n",
        "        let last = stamped(clock.evaluation_time, out)\n",
        "        let bound = clock\n",
        "        let count = get<i64>(logger, \"count\")\n",
        // Retained: in a tuple, a list, a dictionary, a struct, a
        // `state`, and what is published.
        "        let pair = (scheduler, value)\n",
        "        let listed = [clock]\n",
        "        let keyed: dict<str, i64> = {\"at\": (clock)}\n",
        "        let entry = Kept(value: logger)\n",
        "        held = clock\n",
        "        out = scheduler\n",
        // A local a capability is bound to is that capability: the
        // pinned core gives none a type, and it is one all the same.
        "        let again = bound\n",
        "        let stored = [again]\n",
        "        var moving = if value > 0 { clock } else { bound }\n",
        "        let moved = (moving, 1)\n",
        // FN-14 lets an anonymous function use a `let` around it: one
        // a capability is bound to is a capture of the capability.
        "        let reader = (fn() => again)()\n",
        "        return clock\n",
        "    }\n",
        "}\n",
        // One node injects `alarm` or `scheduler`, not both.
        "fn both(value: i64) -> i64 {\n",
        "    inject scheduler, alarm\n",
        "    when { return value }\n",
        "}\n",
    ));
    let capability: Vec<String> = checked
        .summary()
        .into_iter()
        .filter(|finding| finding.contains("injectable/"))
        .collect();
    assert_eq!(
        capability,
        [
            "m.hgl:14:21 injectable/capability.as_value TIME-8",
            "m.hgl:15:23 injectable/capability.as_value TIME-8",
            "m.hgl:16:45 injectable/capability.as_value TIME-8",
            "m.hgl:17:33 injectable/capability.as_value TIME-8",
            "m.hgl:18:16 injectable/capability.as_value TIME-8",
            "m.hgl:19:15 injectable/capability.as_value TIME-8",
            "m.hgl:21:23 injectable/capability.as_value TIME-8",
            "m.hgl:23:22 injectable/capability.as_value TIME-8",
            "m.hgl:24:31 injectable/capability.as_value TIME-8",
            "m.hgl:25:16 injectable/capability.as_value TIME-8",
            "m.hgl:29:23 injectable/inject.alarm_and_scheduler TIME-8",
        ]
    );
}

/// TIME-9: "`scheduled()` is the handler selector for a wake by the
/// node's scheduler or alarm. In a node that injects `scheduler` it is
/// the scheduler's `is_scheduled_now` ... In a node that injects
/// `alarm` it holds where the node is evaluated and no temporal input
/// has ticked. A node that injects neither rejects it
/// (`inject.no_scheduler`)." Core's CAP-4: `is_scheduled_now` is a
/// `bool` property of the scheduler, read in a body too.
#[test]
fn scheduled_asks_the_scheduler_or_the_alarm_the_node_injects() {
    let checked = module(concat!(
        "fn sampled(price: f64, const every: duration = 1s) -> f64 {\n",
        "    state last: f64 = 0.0\n",
        "    inject scheduler\n",
        "    start { schedule(scheduler, every) }\n",
        "    when modified(price) && valid(price) { last = price }\n",
        "    when scheduled() {\n",
        "        schedule(scheduler, every)\n",
        "        return last\n",
        "    }\n",
        "}\n",
        "fn polled(const every: duration = 1s) -> bool {\n",
        "    inject alarm\n",
        "    start { schedule(alarm, every) }\n",
        "    when scheduled() { return true }\n",
        "}\n",
        // The property the selector is, read as a value.
        "fn due(price: f64) -> bool {\n",
        "    inject scheduler\n",
        "    start { schedule(scheduler, 1s) }\n",
        "    when { return scheduler.is_scheduled_now }\n",
        "}\n",
        // Neither is injected: in a header, and in a body.
        "fn neither(price: f64) -> f64 {\n",
        "    inject clock\n",
        "    when scheduled() { return price }\n",
        "    when {\n",
        "        if !scheduled() { return price }\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:24:10 injectable/inject.no_scheduler TIME-9",
            "m.hgl:26:13 injectable/inject.no_scheduler TIME-9",
        ]
    );
}

/// TIME-9: "`scheduled()` is the handler selector for a wake by the
/// node's scheduler or alarm ... A node that injects neither rejects it
/// (`inject.no_scheduler`)". SOURCE-1: a source is "a node" that
/// injects "not `out`, `scheduler`, or `alarm`", and a node's `state`
/// initializer is its own. FN-9: "A value function injects none", and
/// TIME-9: it "has no output or schedule of its own"; a graph is no
/// node either: "Constructed nodes own their own output and
/// scheduler". The selector in a value function or a graph rejects
/// with `scheduled.outside_node`.
#[test]
fn scheduled_is_a_selector_of_a_node_alone() {
    let checked = module(concat!(
        "fn in_source() -> bool {\n",
        "    yield 1s: scheduled()\n",
        "}\n",
        "const fn in_value_function() -> bool => scheduled()\n",
        "fn in_graph(value: i64) -> bool => scheduled()\n",
        "fn in_initializer(value: i64) -> bool {\n",
        "    state woken: bool = scheduled()\n",
        "    when { return woken }\n",
        "}\n",
        // The control: a node's hook.
        "fn in_node(value: i64) -> bool {\n",
        "    when { return scheduled() }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:15 injectable/inject.no_scheduler TIME-9",
            "m.hgl:5:41 phase/scheduled.outside_node FN-9",
            "m.hgl:6:36 phase/scheduled.outside_node FN-9",
            "m.hgl:8:25 injectable/inject.no_scheduler TIME-9",
            "m.hgl:12:19 injectable/inject.no_scheduler TIME-9",
        ]
    );
}

/// EXPR-3: "The place's root is a `var`, a `state`, a `cache`, or, in a
/// `when`, `out` (TIME-7)." TIME-7: "`out` is read in a `when` and in
/// `stop`, and written only in a `when`". TIME-8: a capability is not
/// "an entry of a tuple, list, set, dictionary, or struct".
#[test]
fn a_place_of_a_state_or_of_out_is_assigned() {
    let checked = module(concat!(
        "struct Point {\n",
        "    x: f64\n",
        "    y: f64\n",
        "}\n",
        "fn tracked(price: f64) -> Point {\n",
        "    inject out, clock\n",
        "    state kept: Point = Point(x: 0.0, y: 0.0)\n",
        "    cache seen: list<f64> = [0.0]\n",
        "    start {\n",
        "        kept.x = 1.0\n",
        "        out.x = 1.0\n",
        "    }\n",
        "    when {\n",
        "        kept.x = price\n",
        "        seen[0] += price\n",
        "        out.y = price\n",
        // A parameter of a node is a temporal input: no place of it
        // is assigned. A capability given to an element is retained.
        "        price.x = 1.0\n",
        "        seen[0] = clock\n",
        "        return kept\n",
        "    }\n",
        "    stop {\n",
        "        out.x = 0.0\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:9 phase/out.lifecycle TIME-7",
            "m.hgl:18:9 name/binding.immutable EXPR-3",
            "m.hgl:18:15 name/member.unknown EXPR-7",
            "m.hgl:19:19 injectable/capability.as_value TIME-8",
            "m.hgl:19:19 type/type.mismatch EXPR-5",
            "m.hgl:23:9 phase/out.lifecycle TIME-7",
        ]
    );
}

/// EXPR-18: "Elsewhere than in a `when` it rejects, as a write of `out`
/// does (`out.lifecycle`, TIME-7)." One use draws one rejection: the
/// place is named rather than read, so `start`'s own read message is not
/// added (#1578).
#[test]
fn a_compound_assignment_to_out_in_start_is_reported_once() {
    let checked = module(concat!(
        "fn compound(price: f64) -> f64 {\n",
        "    inject out\n",
        "    start {\n",
        "        out += 1.0\n",
        "    }\n",
        "    when {\n",
        "        out = price\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), ["m.hgl:5:9 phase/out.lifecycle TIME-7"]);
    assert_eq!(
        checked.findings[0].message,
        "`out` is written only in a `when`, and this is `start`"
    );
}

/// EXPR-18 and TYPE-9: an atomic output's operator works on the payload
/// and publishes the whole result.
#[test]
fn compound_assignments_publish_atomic_payloads() {
    let checked = module(concat!(
        "struct Meter { total: f64 }\n",
        "impl const fn add_(lhs: Meter, rhs: Meter) -> Meter => lhs\n",
        "impl const fn add_(lhs: list<i64>, rhs: i64) -> list<i64> => lhs\n",
        "fn metered(x: atomic<Meter>) -> atomic<Meter> {\n",
        "    inject out\n",
        "    when {\n",
        "        if valid(out) {\n",
        "            out += x\n",
        "            out += ({total: 1.0})\n",
        "        } else { out = x }\n",
        "    }\n",
        "}\n",
        "fn listed(x: atomic<list<i64>>) -> atomic<list<i64>> {\n",
        "    inject out\n",
        "    when { if valid(out) { out += 1 } else { out = x } }\n",
        "}\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// TYPE-18, TIME-9, FN-9: a cold query in a test has no node body in
/// which to look for an injected scheduler.
#[test]
fn scheduled_in_a_cold_test_query() {
    let checked = module("test probe { let v = getattr_(0, type(scheduled())) }\n");
    assert_eq!(
        checked.summary(),
        ["m.hgl:2:39 phase/scheduled.outside_node FN-9"]
    );
}

/// GEN-19b, GEN-19c: in a hook `getattr_(quote, "bid")` is the read
/// `quote.bid`, a child: it is admitted, named as an endpoint, bound and
/// designated as the dot is, the name of a field loop's pass among the
/// constants, and a generic value parameter in each instance.
#[test]
fn a_written_member_read_in_a_hook_reads_the_child() {
    let declared = "struct Quote {\n    bid: i64\n    ask: i64\n}\n";
    let checked = module(&format!(
        "{declared}{}",
        concat!(
            "fn guarded(quote: Quote) -> i64 {\n",
            "    when valid(quote.bid) { return getattr_(quote, \"bid\") }\n",
            "}\n",
            "fn typed(quote: Quote) -> i64 {\n",
            "    when valid(quote.bid) { return getattr_<Quote, i64>((quote), \"bid\") }\n",
            "}\n",
            "fn ticked(quote: Quote) -> i64 {\n",
            "    when modified(quote.bid) { return getattr_(quote, \"bid\") }\n",
            "}\n",
            "fn named(quote: Quote) -> i64 {\n",
            "    when valid(getattr_(quote, \"bid\")) && modified(getattr_(quote, \"bid\")) {\n",
            "        return delta_value(getattr_(quote, \"bid\"))\n",
            "    }\n",
            "}\n",
            "fn aliased(quote: Quote) -> i64 {\n",
            "    when valid(quote) {\n",
            "        let e = getattr_(quote, \"bid\")\n",
            "        if valid(e) { return e }\n",
            "    }\n",
            "}\n",
            "fn chosen(ref quote: Quote) -> ref i64 {\n",
            "    when { return getattr_(quote, \"bid\") }\n",
            "}\n",
            "fn total(quote: Quote) -> i64 {\n",
            "    when valid(quote) {\n",
            "        var sum = 0\n",
            "        for name in quote {\n",
            "            if valid(getattr_(quote, name)) { sum += getattr_(quote, name) }\n",
            "        }\n",
            "        return sum\n",
            "    }\n",
            "}\n",
            "fn nested(rows: list<Quote, 2>, i: i64) -> i64 {\n",
            "    when valid(rows) && valid(i) { return getattr_(rows[i], \"bid\") }\n",
            "}\n",
            "fn generic<const f: str>(quote: Quote) -> i64 {\n",
            "    when valid(getattr_(quote, f)) { return getattr_(quote, f) }\n",
            "}\n",
            "fn wired(quote: Quote) -> i64 => generic<\"bid\">(quote)\n",
        )
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let checked = module(&format!(
        "{declared}{}",
        concat!(
            "fn other(quote: Quote) -> i64 {\n",
            "    when valid(quote.bid) { return getattr_(quote, \"ask\") }\n",
            "}\n",
            "fn generic<const f: str>(quote: Quote) -> i64 {\n",
            "    when valid(quote.bid) { return getattr_(quote, f) }\n",
            "}\n",
            "fn wired(quote: Quote) -> i64 => generic<\"ask\">(quote)\n",
        )
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:36 phase/payload.unguarded TIME-1",
            "m.hgl:12:34 phase/payload.unguarded TIME-1",
        ],
        "{}",
        checked.report
    );
}

/// CTRL-12, CTRL-15, TIME-1: `for name in quote` in a hook takes the
/// names from the type and reads nothing of `quote`, so the loop needs no
/// guard. Each field its body reads needs its own.
#[test]
fn a_loop_over_field_names_in_a_hook_reads_no_field() {
    let declared = concat!(
        "struct Quote {\n    bid: i64\n    ask: i64\n}\n",
        "struct Book {\n    quote: Quote\n    last: atomic<Quote>\n}\n",
    );
    // A loop with no guard over it, on each way a struct is named.
    let accepted = [
        ("quote: Quote", "quote"),
        ("quote: Quote", "(quote)"),
        ("ref quote: Quote", "quote"),
        ("quote: atomic<Quote>", "quote"),
        ("book: Book", "book.quote"),
        ("book: Book", "book.last"),
        ("book: Book", "getattr_(book, \"quote\")"),
        ("rows: list<Quote, 2>", "rows[0]"),
        ("rows: list<Quote, 2>, const i: i64", "rows[i]"),
        ("rows: dict<str, Quote>", "rows[\"a\"]"),
    ];
    for (input, over) in accepted {
        let checked = module(&format!(
            "{declared}fn names({input}, tick: i64) -> str {{\n    when valid(tick) {{\n        \
             var text = \"\"\n        for name in {over} {{ text += name }}\n        \
             return text\n    }}\n}}\n"
        ));
        assert!(checked.summary().is_empty(), "{over}: {}", checked.report);
    }
    let checked = module(&format!(
        "{declared}{}",
        concat!(
            "fn unguarded(quote: Quote) -> i64 {\n",
            "    when valid(quote.bid) {\n",
            "        var sum = 0\n",
            "        for name in quote { sum += getattr_(quote, name) }\n",
            "        return sum\n",
            "    }\n",
            "}\n",
            // A second name binds each field's value.
            "fn paired(quote: Quote) -> i64 {\n",
            "    when valid(quote) {\n",
            "        var sum = 0\n",
            "        for name, value in quote { sum += value }\n",
            "        return sum\n",
            "    }\n",
            "}\n",
            // A list's elements are read, whatever the loop names.
            "fn elements(rows: list<i64, 2>) -> i64 {\n",
            "    when valid(rows) {\n",
            "        var sum = 0\n",
            "        for row in rows { sum += row }\n",
            "        return sum\n",
            "    }\n",
            "}\n",
        )
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:13:36 phase/payload.unguarded TIME-1",
            "m.hgl:20:28 phase/payload.unguarded TIME-1",
            "m.hgl:27:20 phase/payload.unguarded TIME-1",
        ],
        "{}",
        checked.report
    );
}

/// CTRL-12, FN-16, TIME-5: what a loop over field names in a hook still
/// rejects: an index on the way to the struct with no guard, any loop over
/// an input in `start`, and a second name over a `ref` parameter.
#[test]
fn a_loop_over_field_names_in_a_hook_reads_its_index_and_no_input_in_start() {
    let declared = "struct Quote {\n    bid: i64\n    ask: i64\n}\n";
    let looped = |input: &str, head: &str, names: &str| {
        module(&format!(
            "{declared}fn f({input}, tick: i64) -> str {{\n    when valid(tick) {{\n        \
             var text = \"\"\n        for {names} in {head} {{ text += name }}\n        \
             return text\n    }}\n}}\n"
        ))
        .summary()
    };
    assert_eq!(
        looped("rows: list<Quote, 2>, i: i64", "rows[i]", "name"),
        ["m.hgl:9:26 phase/payload.unguarded TIME-4"]
    );
    assert_eq!(
        looped("ref quote: Quote", "quote", "name, value"),
        ["m.hgl:9:28 phase/ref.read FN-16"]
    );
    let checked = module(&format!(
        "{declared}fn f(quote: Quote) -> i64 {{\n    state n: i64 = 0\n    start {{\n        \
         for name in quote {{ n += 1 }}\n    }}\n    when valid(quote.bid) {{ return n }}\n}}\n"
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:9:21 phase/input.lifecycle TIME-5"],
        "{}",
        checked.report
    );
}

/// GEN-8c, TIME-9, TIME-5, FN-16: with a name each instance gives, the
/// written call is a child only where its base has children, and what holds
/// of every child is judged where the function is declared.
#[test]
fn a_member_an_instance_names_is_judged_as_a_child_where_it_is_declared() {
    let declared = concat!(
        "struct Quote {\n    bid: i64\n    ask: i64\n}\n",
        "enum Side { buy, sell }\n",
        "impl const fn getattr_(value: Side, const name: str) -> bool => value == Side.buy\n",
    );
    let given = |input: &str, body: &str| {
        module(&format!(
            "{declared}fn f<const f: str>({input}) -> i64 {{\n    {body}\n}}\n"
        ))
        .summary()
    };
    for operation in ["valid", "modified"] {
        for input in ["x: Side", "x: atomic<Quote>"] {
            assert_eq!(
                given(
                    input,
                    &format!("when {operation}(getattr_(x, f)) {{ return 1 }}")
                )
                .iter()
                .filter(|report| report.contains("phase/endpoint.argument TIME-9"))
                .count(),
                1,
                "{operation} of a {input}"
            );
        }
        assert!(
            given(
                "x: Quote",
                &format!("when {operation}(getattr_(x, f)) {{ return 1 }}")
            )
            .is_empty(),
            "{operation}"
        );
    }
    assert_eq!(
        given(
            "x: Quote",
            "start { let a = valid(getattr_(x, f)) }\n    when valid(x) { return 1 }"
        ),
        ["m.hgl:9:21 phase/input.lifecycle TIME-5"]
    );
    for read in ["getattr_(x, f)", "delta_value(getattr_(x, f))"] {
        let found = given(
            "ref x: Quote",
            &format!("when {{ let a: i64 = {read}\n        return 1 }}"),
        );
        assert!(
            matches!(found.as_slice(), [report] if report.contains("phase/ref.read FN-16")),
            "{read}: {found:?}"
        );
    }
    assert!(
        given(
            "x: list<Quote, 2>, i: i64",
            "when valid(x) && valid(i) {\n        let e = getattr_(x[i], f)\n        \
             if valid(e) { return e }\n    }"
        )
        .is_empty()
    );
}

/// GEN-8, TIME-1, FN-16: written generic arguments leave the read of a
/// child what the dot's is, so its admission is judged, a nullable field's
/// too, and a `ref` parameter's child is not read.
#[test]
fn a_member_read_with_written_generics_is_admitted_as_the_dot_is() {
    let declared = "struct Quote {\n    bid: i64?\n    ask: result<i64, error>\n}\n";
    let read = |input: &str, guard: &str, call: &str| {
        module(&format!(
            "{declared}fn f({input}) -> i64 {{\n    when {guard}{{\n        let a = {call}\n        \
             return 1\n    }}\n}}\n"
        ))
        .summary()
    };
    for (types, name) in [
        ("Quote, i64?", "bid"),
        ("Quote, result<i64, error>", "ask"),
        ("Quote?, i64?", "bid"),
    ] {
        let call = format!("getattr_<{types}>(x, \"{name}\")");
        assert!(
            read("x: Quote", &format!("valid(x.{name}) "), &call).is_empty(),
            "{call}"
        );
        assert_eq!(
            read("x: Quote, t: i64", "valid(t) ", &call),
            read("x: Quote, t: i64", "valid(t) ", &format!("x.{name}")),
            "{call}"
        );
        assert_eq!(
            read("ref x: Quote", "", &call),
            read("ref x: Quote", "", &format!("x.{name}")),
            "{call}"
        );
    }
    // V is the field's type: a result is not converted (GEN-8).
    for (types, name) in [("Quote, i64", "bid"), ("Quote, i64", "ask")] {
        assert_eq!(
            read(
                "x: Quote, t: i64",
                "valid(t) ",
                &format!("getattr_<{types}>(x, \"{name}\")")
            ),
            ["m.hgl:8:17 type/type.mismatch EXPR-5"]
        );
    }
}

/// TIME-3: `modified([])` is warned of where the node "uses the one it
/// injects neither in `start` nor in a handler whose header subscribes to an
/// input and has no `scheduled()` alone or as a top-level conjunct". The
/// header's selectors alone are read: neither admission nor the rest of
/// the condition is followed (#1583).
#[test]
fn a_wake_asked_for_in_a_handler_an_input_runs_keeps_a_node_awake() {
    let warned = |inputs: &str, handler: &str| {
        let checked = module(&format!(
            "fn f({inputs}) -> i64 {{\n    inject scheduler\n    {handler}\n    \
             when modified([]) && valid([]) {{ return 1 }}\n}}\n"
        ));
        assert!(!checked.rejected, "{handler}: {}", checked.report);
        let found = checked.summary();
        assert!(
            found.is_empty()
                || found.len() == 1 && found[0].ends_with(" warning/node.no_activation TIME-3"),
            "{handler}: {}",
            checked.report
        );
        !found.is_empty()
    };
    for (handler, expected) in [
        ("when modified(a) { schedule(scheduler, 1s) }", false),
        ("when { schedule(scheduler, 1s) }", false),
        ("when valid(a) { schedule(scheduler, 1s) }", false),
        (
            "when modified(a) {\n schedule(scheduler, 1s, tag: \"t\")\n un_schedule(scheduler, tag: \"t\")\n }",
            false,
        ),
        (
            "when scheduled() || modified(a) { schedule(scheduler, 1s) }",
            false,
        ),
        (
            "when modified(a) && false { schedule(scheduler, 1s) }",
            false,
        ),
        ("when scheduled() { schedule(scheduler, 1s) }", true),
        (
            "when scheduled() && modified(a) { schedule(scheduler, 1s) }",
            true,
        ),
        ("stop { un_schedule(scheduler) }", true),
    ] {
        assert_eq!(warned("a: i64", handler), expected, "{handler}");
    }
    // No temporal input: no input's wake runs the first handler.
    assert!(warned("", "when { schedule(scheduler, 1s) }"));
}

/// GEN-19b, TIME-9: the instance resolves the field position, but the
/// declaration already knows that the read names an input child.
#[test]
fn a_generic_field_name_selects_an_input_endpoint() {
    let checked = module(
        "struct Quote {\n    bid: i64\n    ask: i64\n}\n\
         fn count<S>(quote: S) -> i64 requires S in struct {\n\
             when valid(quote) {\n\
                 var n = 0\n\
                 for name in quote {\n\
                     if valid(getattr_(quote, name)) { n += 1 }\n\
                 }\n\
                 return n\n\
             }\n\
         }\n\
         fn counted(q: Quote) -> i64 => count(q)\n",
    );
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// CTRL-12, EXPR-17, TIME-1: neither form reads the payload of a
/// constant-index child just to obtain names from its generic layout.
#[test]
fn a_generic_child_needs_no_guard_to_name_its_fields() {
    let checked = module(
        "struct Quote { bid: i64 }\n\
         fn count<S>(rows: list<S, 2>, tick: i64) -> i64 requires S in struct {\n\
             when valid(tick) {\n\
                 var n = 0\n\
                 for name in rows[0] {\n\
                     if valid(getattr_(rows[0], name)) { n += 1 }\n\
                 }\n\
                 return n\n\
             }\n\
         }\n\
         fn names<S>(rows: list<S, 2>, tick: i64) -> list<str> requires S in struct {\n\
             when valid(tick) { return [for name in rows[0]: name] }\n\
         }\n\
         fn counted(rows: list<Quote, 2>, tick: i64) -> i64 => count(rows, tick)\n\
         fn labels(rows: list<Quote, 2>, tick: i64) -> list<str> => names(rows, tick)\n",
    );
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// EXPR-17, TIME-1: naming the fields reads no payload. Binding the
/// values reads the whole input and needs all_valid.
#[test]
fn field_comprehensions_in_hooks_use_the_statement_guards() {
    let read = |guard: &str, ty: &str, entry: &str| {
        module(&format!(
            "struct Quote {{\n    bid: i64\n    ask: i64\n}}\n\
             fn fields(quote: Quote, tick: i64) -> list<{ty}, 2> {{\n\
                 when {guard} {{ return [for {entry}] }}\n\
             }}\n"
        ))
        .summary()
    };
    assert!(read("valid(tick)", "str", "name in quote: name").is_empty());
    let values = "name, value in quote: value";
    assert!(read("all_valid(quote)", "i64", values).is_empty());
    let errors = read("valid(quote)", "i64", values);
    assert!(
        matches!(errors.as_slice(), [error] if error.contains("payload.unguarded")),
        "{errors:?}"
    );
}

/// TIME-3, EXPR-6: only validity selectors precede the ordered guards.
#[test]
fn output_validity_keeps_its_place_in_the_condition() {
    let checked = module(
        "fn total(a: i64, const fixed: i64, b: i64, c: i64) -> i64 {
    inject out
    when { return a + b + c + fixed }
    when 12 // a > 0 && valid(out) && valid(out) { return out + a + b + c }
    when valid(out, a) { return a }
}
",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let headers: Vec<_> = body(&checked, "total")
        .statements
        .iter()
        .filter_map(|statement| match statement {
            Stmt::Hook { header, .. } => header.as_ref(),
            _ => None,
        })
        .collect();
    assert_eq!(headers.len(), 3);
    assert_eq!(headers[0].required, [0, 2, 3]);
    assert_eq!(headers[1].required, headers[0].required);
    assert!(!headers[1].asks_valid);
    assert_eq!(headers[1].conditions, [0, 1, 2]);
    assert!(headers[2].asks_valid);
    assert_eq!(headers[2].required, [4, 0]);
    assert!(headers[2].conditions.is_empty());
}

/// GEN-7 D1, TIME-1: a whole value argument needs all_valid where the
/// declaration already proves a struct shape.
#[test]
fn a_requirement_can_make_a_whole_read_require_all_valid() {
    for bound in ["S in struct", "S == Quote", "S in {Quote}"] {
        let source = format!(
            "struct Quote {{ bid: i64
    ask: i64 }}
const fn copy_value<V>(x: V) -> V => x
fn entire<S>(a: S) -> S requires {bound} {{
    when valid(a) {{ return copy_value(a) }}
}}
"
        );
        for source in [
            source.clone(),
            format!("{source}fn use_it(q: Quote) -> Quote => entire(q)\n"),
        ] {
            let checked = module(&source);
            assert_eq!(
                checked.summary(),
                ["m.hgl:6:39 phase/payload.unguarded TIME-1"],
                "{}",
                checked.report
            );
            let guarded = module(&source.replace("when valid(a)", "when all_valid(a)"));
            assert_eq!(guarded.summary(), NONE, "{}", guarded.report);
        }
    }
}

/// GEN-7 I9, TIME-1: a mixed bound leaves whole admission to the
/// instance. The scalar call succeeds and the struct call rejects.
#[test]
fn a_mixed_requirement_leaves_whole_admission_to_the_call() {
    let checked = module(
        "struct Quote { bid: i64
    ask: i64 }
const fn copy_value<V>(x: V) -> V => x
fn entire<S>(a: S) -> S requires S in {i64, Quote} {
    when valid(a) { return copy_value(a) }
}
fn price(p: i64) -> i64 => entire(p)
fn quote(q: Quote) -> Quote => entire(q)
",
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    let finding = &checked.findings[0];
    assert_eq!(finding.code, "phase/payload.unguarded");
    assert!(finding.at.starts_with("m.hgl:9:"), "{}", checked.report);
}

/// CTRL-12, EXPR-17, TIME-1: binding the value reads the entire
/// generic child even when the entry uses only its name.
#[test]
fn a_second_field_binding_requires_the_whole_generic_child() {
    let read = |guard: &str| {
        module(&format!(
            "fn names<S>(rows: list<S, 2>) -> list<str> requires S in struct {{\n\
                 when {guard} {{ return [for name, value in rows[0]: name] }}\n\
             }}\n"
        ))
        .summary()
    };
    let errors = read("valid(rows[0])");
    assert!(
        matches!(errors.as_slice(), [error] if error.contains("payload.unguarded")),
        "{errors:?}"
    );
    assert_eq!(read("all_valid(rows[0])"), NONE);
}

/// TIME-3, TIME-4, TIME-9: a pulse admits a validity probe even when
/// the selected row from a map has no valid children.
#[test]
fn a_row_validity_probe_requires_only_its_pulse() {
    let checked = module(
        "fn row_valid(xs: list<i64>, pulse: i64) -> bool {
    when modified(pulse) && valid(pulse) { return valid(xs) }
}
",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let [
        Stmt::Hook {
            header: Some(header),
            ..
        },
    ] = body(&checked, "row_valid").statements.as_slice()
    else {
        panic!("expected one when handler");
    };
    assert_eq!(header.subscribed, [1]);
    assert_eq!(header.required, [1]);
}
