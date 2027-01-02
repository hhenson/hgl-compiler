//! The analyser against the rules on the bodies of temporal functions:
//! a payload read in a node needs admission (TIME-1), composition reads
//! none (TIME-2), its configuration included (EXPR-14), and a hook's and
//! a graph's expressions are held to what a value function's are. Each
//! test cites its rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{Checked, module};
use hgl_analyser::hir::ValueCategory;

/// No lines.
const NONE: [&str; 0] = [];

/// The locals of the function `name` of module `m`, its parameters
/// first, as `local: type`, with ` (connection)` after one that is a
/// connection of a graph.
fn locals(checked: &Checked, name: &str) -> Vec<String> {
    let module = checked.program.module("m").expect("module m exists");
    let index = module
        .declarations
        .iter()
        .position(|declaration| declaration.name == name)
        .expect("the declaration exists");
    module.bodies[index]
        .as_ref()
        .expect("it has a body")
        .locals
        .iter()
        .map(|local| {
            let connection = match local.category {
                ValueCategory::Connection => " (connection)",
                _ => "",
            };
            format!("{}: {}{connection}", local.name, local.ty)
        })
        .collect()
}

// ---- TIME-1: a payload read needs admission ----

/// TIME-1: "A payload read requires admission/readability; metadata may
/// observe an invalid endpoint." Under `valid([])` and in `stop`, where
/// nothing admits `value`, its validity, its modification, when it last
/// published and whether it is active are observed with no guard. Its
/// payload is read where a header or a guard admits it.
#[test]
fn metadata_observes_an_invalid_endpoint() {
    let checked = module(concat!(
        "fn observed(value: i64, probe: bool) -> bool {\n",
        "    when modified(probe) && valid([]) {\n",
        "        let ticked = modified(value)\n",
        "        let at = last_modified(value)\n",
        "        let active = is_active(value)\n",
        "        return valid(value) || ticked || active || at == null\n",
        "    }\n",
        "    stop {\n",
        "        let at = last_modified(value)\n",
        "    }\n",
        "}\n",
        "fn admitted(a: i64, b: i64) -> i64 {\n",
        // The default admits every input; `valid(a)` admits `a`, and a
        // guard `b` where it holds.
        "    when modified(a, b) { return a + b }\n",
        "    when valid(a) {\n",
        "        if valid(b) { return a + b }\n",
        "        return a\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
}

/// TIME-1: "A payload read requires admission/readability". Where
/// nothing admits a read it rejects: under manual admission with no
/// guard (`payload.unguarded`, TIME-4), in `stop` with none (TIME-5), in
/// `start` and a `state`'s initializer, which run before any input has
/// a value (TIME-5), and in a `cache`'s initializer, which runs on
/// every start (TIME-6). The catalogue has separate codes for those
/// initializers, `state.input_read` and `cache.input_read`.
#[test]
fn a_payload_read_needs_admission() {
    let checked = module(concat!(
        "fn read(value: i64) -> i64 {\n",
        "    state seen: i64 = value\n",
        "    cache kept: i64 = value + 1\n",
        "    cache counted: i64 = 0\n",
        "    start { counted = value }\n",
        "    when valid([]) { return value }\n",
        "    stop { seen = value }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:23 phase/state.input_read TIME-5",
            "m.hgl:4:23 phase/cache.input_read TIME-5",
            "m.hgl:6:23 phase/input.lifecycle TIME-5",
            "m.hgl:7:29 phase/payload.unguarded TIME-4",
            "m.hgl:8:19 phase/payload.unguarded TIME-5",
        ]
    );
}

/// FN-19: a constant key selects a packed input whose payload needs
/// the same admission and lifecycle checks as an ordinary input
/// (TIME-4, TIME-5).
#[test]
fn a_packed_input_payload_read_needs_admission() {
    let checked = module(concat!(
        "fn read(trigger: i64, values: ...i64) -> i64 {\n",
        "    state seen: i64 = values[0]\n",
        "    cache kept: i64 = values[0]\n",
        "    cache counted: i64 = 0\n",
        "    start { counted = values[0] }\n",
        "    when modified(trigger) && valid([]) { return values[0] }\n",
        "    stop { seen = values[0] }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:23 phase/state.input_read TIME-5",
            "m.hgl:4:23 phase/cache.input_read TIME-5",
            "m.hgl:6:23 phase/input.lifecycle TIME-5",
            "m.hgl:7:50 phase/payload.unguarded TIME-4",
            "m.hgl:8:19 phase/payload.unguarded TIME-5",
        ]
    );
}

/// FN-19, TYPE-9 and TYPE-11: a packed input reads as its ordinary
/// payload in a hook. Composition supplies the original endpoint type.
#[test]
fn packed_hook_inputs_read_their_payload_types() {
    let checked = module(concat!(
        "fn atomic_read(items: ...atomic<list<i64>>) -> list<i64> {\n",
        "    when { return items[0] }\n",
        "}\n",
        "fn window_read(items: ...rolling_window<i64, 2, 1>) -> list<i64> {\n",
        "    when { return items[0] }\n",
        "}\n",
        "fn scalar_read(items: ...i64) -> i64 {\n",
        "    when { return items[0] }\n",
        "}\n",
        "fn atomic_control(item: atomic<list<i64>>) -> list<i64> {\n",
        "    when { return item }\n",
        "}\n",
        "fn window_control(item: rolling_window<i64, 2, 1>) -> list<i64> {\n",
        "    when { return item }\n",
        "}\n",
        "fn atomic_entry(a: atomic<list<i64>>, b: atomic<list<i64>>) -> list<i64> => atomic_read(a, b)\n",
        "fn window_entry(a: rolling_window<i64, 2, 1>, b: rolling_window<i64, 2, 1>) -> list<i64> => window_read(a, b)\n",
        "fn scalar_entry(a: i64, b: i64) -> i64 => scalar_read(a, b)\n",
        "fn window_connection(items: ...rolling_window<i64, 2, 1>) -> rolling_window<i64, 2, 1> => items[0]\n",
        "fn forwarded_window(a: rolling_window<i64, 2, 1>) -> rolling_window<i64, 2, 1> => window_connection(a)\n",
    ));
    assert_eq!(checked.summary(), NONE);
}

/// FN-12, FN-19, TYPE-9 and TYPE-11: a hook's spread of an input pack
/// gives each entry's payload, as an index of it does: a window's list
/// and an atomic's value, to a function's and an operator's ordinary
/// parameter (#1899). A scalar entry is its value either way.
#[test]
fn a_hooks_spread_reads_each_entrys_payload() {
    let checked = module(concat!(
        "const fn filled(xs: list<i64>) -> bool => true\n",
        "const fn sum(x: i64, y: i64) -> i64 => x + y\n",
        "operator mix(x: list<i64>) -> bool\n",
        "impl const fn mix(x: list<i64>) -> bool => true\n",
        "fn collect(reading: i64) -> rolling_window<i64, 3, 2> {\n",
        "    when { return reading }\n",
        "}\n",
        "fn spread<...Ts>(tick: i64, items: ...Ts) -> bool {\n",
        "    when modified(tick) { return filled(...items) }\n",
        "}\n",
        "fn mixed<...Ts>(tick: i64, items: ...Ts) -> bool {\n",
        "    when modified(tick) { return mix(...items) }\n",
        "}\n",
        "fn summed<...Ts>(tick: i64, items: ...Ts) -> i64 {\n",
        "    when modified(tick) { return sum(...items) }\n",
        "}\n",
        "fn atomic_spread(items: ...atomic<list<i64>>) -> bool {\n",
        "    when { return filled(...items) }\n",
        "}\n",
        "fn window_spread(items: ...rolling_window<i64, 2, 1>) -> bool {\n",
        "    when { return mix(...items) }\n",
        "}\n",
        "fn made(tick: i64, x: i64, y: i64) -> bool => spread(tick, collect(x))\n",
        "fn made_mixed(tick: i64, x: i64) -> bool => mixed(tick, collect(x))\n",
        "fn made_summed(tick: i64, x: i64, y: i64) -> i64 => summed(tick, x, y)\n",
        "fn made_atomic(a: atomic<list<i64>>) -> bool => atomic_spread(a)\n",
        "fn made_window(a: rolling_window<i64, 2, 1>) -> bool => window_spread(a)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-19c, TIME-4: a hook's spread of an input pack is a payload read of
/// each entry, so a spread to an operator's or a function's ordinary
/// parameter needs the same guard as `items[0]` does. Under `valid([])`
/// nothing admits the read; `valid(items[0])` guards it.
#[test]
fn a_hooks_spread_to_an_operator_needs_a_guard() {
    let checked = module(concat!(
        "const fn filled(xs: list<i64>) -> bool => true\n",
        "operator mix(x: list<i64>) -> bool\n",
        "impl const fn mix(x: list<i64>) -> bool => true\n",
        "operator mix2(x: list<i64>, y: list<i64>) -> bool\n",
        "impl const fn mix2(x: list<i64>, y: list<i64>) -> bool => true\n",
        "fn indexed(items: ...rolling_window<i64, 2, 1>) -> bool {\n",
        "    when valid([]) { return mix(items[0]) }\n",
        "}\n",
        "fn window_spread(items: ...rolling_window<i64, 2, 1>) -> bool {\n",
        "    when valid([]) { return mix(...items) }\n",
        "}\n",
        "fn function_spread(items: ...rolling_window<i64, 2, 1>) -> bool {\n",
        "    when valid([]) { return filled(...items) }\n",
        "}\n",
        "fn guarded_spread(items: ...rolling_window<i64, 2, 1>) -> bool {\n",
        "    when valid(items[0]) { return mix(...items) }\n",
        "}\n",
        "fn made_window(a: rolling_window<i64, 2, 1>) -> bool =>\n",
        "    indexed(a) && window_spread(a) && function_spread(a) && guarded_spread(a)\n",
        // A guard proves only its own entry: the spread reads entry 1 too.
        "fn guarded_pair(items: ...rolling_window<i64, 2, 1>) -> bool {\n",
        "    when valid(items[0]) { return mix2(...items) }\n",
        "}\n",
        "fn made_pair(a: rolling_window<i64, 2, 1>, b: rolling_window<i64, 2, 1>) -> bool =>\n",
        "    guarded_pair(a, b)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:33 phase/payload.unguarded TIME-4",
            "m.hgl:20:19 phase/payload.unguarded TIME-4",
            "m.hgl:20:39 phase/payload.unguarded TIME-4",
            "m.hgl:25:5 phase/payload.unguarded TIME-4",
        ],
        "{}",
        checked.report
    );
}

/// FN-19, TIME-1 and TYPE-9: an atomic's value is read whole, and an
/// `atomic<V>` has no children to be all valid (TYPE-9). A hook's spread
/// of an atomic pack whose V is a struct, a tuple or a fixed list reads
/// each entry whole under any `when`, as an index of it does.
#[test]
fn a_hooks_spread_reads_an_atomic_whole() {
    let checked = module(concat!(
        "struct Point {\n",
        "    x: i64\n",
        "    y: i64\n",
        "}\n",
        "const fn px(p: Point) -> i64 => p.x\n",
        "const fn first(t: tuple<i64, i64>) -> i64 => t[0]\n",
        "const fn head(l: list<i64, 3>) -> i64 => l[0]\n",
        "fn points(items: ...atomic<Point>) -> i64 {\n",
        "    when { return px(...items) }\n",
        "}\n",
        "fn guarded_points(items: ...atomic<Point>) -> i64 {\n",
        "    when valid(items[0]) { return px(...items) }\n",
        "}\n",
        "fn pairs(items: ...atomic<tuple<i64, i64>>) -> i64 {\n",
        "    when { return first(...items) }\n",
        "}\n",
        "fn triples(items: ...atomic<list<i64, 3>>) -> i64 {\n",
        "    when { return head(...items) }\n",
        "}\n",
        "fn made(a: atomic<Point>, b: atomic<tuple<i64, i64>>, c: atomic<list<i64, 3>>) -> i64 =>\n",
        "    points(a) + guarded_points(a) + pairs(b) + triples(c)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-19 and TIME-9: a hook's spread to an endpoint parameter borrows
/// each entry's own endpoint, of the input's type: a window's and an
/// atomic's, and not their payloads' (FN-12).
#[test]
fn a_hooks_spread_borrows_each_entrys_own_endpoint() {
    let checked = module(concat!(
        "struct Point {\n",
        "    x: i64\n",
        "    y: i64\n",
        "}\n",
        "native const fn held(input: endpoint<rolling_window<i64, 2, 1>>) -> bool\n",
        "native const fn whole(input: endpoint<atomic<Point>>) -> bool\n",
        "fn windows(items: ...rolling_window<i64, 2, 1>) -> bool {\n",
        "    when { return held(...items) }\n",
        "}\n",
        "fn atomics(items: ...atomic<Point>) -> bool {\n",
        "    when { return whole(...items) }\n",
        "}\n",
        "fn made(w: rolling_window<i64, 2, 1>, a: atomic<Point>) -> bool => windows(w) && atomics(a)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TIME-1 and FN-19: guard the child of the selected entry as a child
/// of any temporal input. A guard on one packed input proves only its path.
#[test]
fn a_packed_child_needs_its_own_guard() {
    let checked = module(concat!(
        "fn ordinary(items: list<i64>) -> i64 {\n",
        "    when { return items[0] }\n",
        "}\n",
        "fn unguarded(items: ...list<i64>) -> i64 {\n",
        "    when { return items[0][0] }\n",
        "}\n",
        "fn guarded(items: ...list<i64>) -> i64 {\n",
        "    when valid(items[0][0]) { return items[0][0] }\n",
        "}\n",
        "fn wrong_entry(items: ...list<i64>) -> i64 {\n",
        "    when valid(items[0][0]) { return items[1][0] }\n",
        "}\n",
        "fn atomic_value(items: ...atomic<list<i64>>) -> i64 {\n",
        "    when { return items[0][0] }\n",
        "}\n",
        "fn window_value(items: ...rolling_window<i64, 2, 1>) -> i64 {\n",
        "    when { return items[0][0] }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:19 phase/payload.unguarded TIME-1",
            "m.hgl:6:19 phase/payload.unguarded TIME-1",
            "m.hgl:12:38 phase/payload.unguarded TIME-1",
        ]
    );
}

/// TIME-9 and GEN-7: core's activity query rejects the fitted child at
/// the call. It reports the same reason as for an ordinary input's child.
#[test]
fn activity_rejects_a_selected_pack_child_in_its_instance() {
    let checked = module(concat!(
        "use core as c\n",
        "fn packed<...As>(items: ...As) -> bool {\n",
        "    when modified(items[0][0]) { return c::is_active<i64>(input: (items[0][0])) }\n",
        "}\n",
        "fn fitted(items: list<i64>) -> bool => packed(items)\n",
        "fn ordinary(items: list<i64>) -> bool {\n",
        "    when modified(items[0]) { return is_active(items[0]) }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:40 phase/endpoint.argument TIME-9",
            "m.hgl:8:48 phase/endpoint.argument TIME-9",
        ],
        "{}",
        checked.report
    );
    assert_eq!(checked.findings[0].message, checked.findings[1].message);
}

/// TIME-1, TIME-9 and GEN-7a: an unguarded delta read rejects in its
/// declaration. Fitting checks whether a time read names an endpoint.
#[test]
fn fitted_pack_child_observations_keep_the_ordinary_checks() {
    let checked = module(concat!(
        "fn raw_delta<...As>(trigger: bool, items: ...As) -> i64 {\n",
        "    when modified(trigger) && valid([]) { return delta_value(items[0][0]) }\n",
        "}\n",
        "fn normal_raw_delta(trigger: bool, items: list<i64>) -> i64 {\n",
        "    when modified(trigger) && valid([]) { return delta_value(items[0]) }\n",
        "}\n",
        "fn fitted_raw_delta(trigger: bool, items: list<i64>) -> i64 => raw_delta(trigger, items)\n",
        "\n",
        "fn last<...As>(trigger: bool, items: ...As) -> datetime? {\n",
        "    when modified(trigger) && valid([]) { return last_modified(items[0][0]) }\n",
        "}\n",
        "fn ordinary_last(trigger: bool, item: atomic<list<i64>>) -> datetime? {\n",
        "    when modified(trigger) && valid([]) { return last_modified(item[0]) }\n",
        "}\n",
        "fn fitted_last(trigger: bool, item: atomic<list<i64>>) -> datetime? => last(trigger, item)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:62 phase/payload.unguarded TIME-1",
            "m.hgl:6:62 phase/payload.unguarded TIME-1",
            "m.hgl:14:64 phase/endpoint.argument TIME-9",
            "m.hgl:16:72 phase/endpoint.argument TIME-9",
        ],
        "{}",
        checked.report
    );
}

/// FN-19, TIME-1 and TIME-7: returning a fitted fixed-list entry to
/// a matching result passes on its delta under ordinary admission.
#[test]
fn a_packed_fixed_list_passes_on_under_ordinary_admission() {
    let checked = module(concat!(
        "fn read_pack<...As>(items: ...As) -> list<i64, 2> {\n",
        "    when { return items[0] }\n",
        "}\n",
        "fn via_pack(first: list<i64, 2>) -> list<i64, 2> => read_pack(first)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// FN-19, TIME-1 and TIME-7: a mutable copy reads the whole fixed list
/// once the entry's type is supplied by the call.
#[test]
fn a_packed_whole_list_needs_all_valid_admission() {
    let checked = module(concat!(
        "fn copy_pack<...As>(items: ...As) -> list<i64, 2> {\n",
        "    when {\n",
        "        var copy = items[0]\n",
        "        return copy\n",
        "    }\n",
        "}\n",
        "fn via_pack(first: list<i64, 2>) -> list<i64, 2> => copy_pack(first)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:8:53 phase/payload.unguarded TIME-1"],
        "{}",
        checked.report
    );
}

/// TIME-1 with TIME-6: a cache is "initialized on every start using
/// available restored state". Its initializer reads the node's state and
/// its `const` configuration, which have values then; core's
/// `total_from_initial_state` case reads its state so.
#[test]
fn a_cache_is_initialized_from_state_and_configuration() {
    let checked = module(concat!(
        "fn total(value: i64, const seed: i64) -> i64 {\n",
        "    state opening: i64 = seed\n",
        "    cache running: i64 = opening * 2 + seed\n",
        "    when {\n",
        "        running += value\n",
        "        return running\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
}

/// TIME-1 and TIME-5 with FN-14: "An anonymous function's scope is the
/// scope around it plus its parameters". A temporal input it reads is
/// read where it is written, and held to the admission there: the
/// temporal-model chapter's rejections, each with the read in an
/// anonymous function called on the spot, `return value + 1` under
/// `valid([])`, `start { last = value }`, `stop { last = value }`, and a
/// `state`'s and a `cache`'s initializer. A call of what such a call
/// gives is read too, though a function is no result (FN-17).
#[test]
fn an_anonymous_function_reads_where_it_is_written() {
    let checked = module(concat!(
        "fn manual_forward(value: i64) -> i64 {\n",
        "    when valid([]) { return (fn() => value + 1)() }\n",
        "}\n",
        "fn started(value: i64) -> i64 {\n",
        "    state last: i64 = 0\n",
        "    start { last = (fn() { return value })() }\n",
        "    when { return value }\n",
        "}\n",
        "fn stopped(value: i64) -> i64 {\n",
        "    state last: i64 = 0\n",
        "    when { return value }\n",
        "    stop { last = (fn() => value)() }\n",
        "}\n",
        "fn initialized(value: i64) -> i64 {\n",
        "    state last: i64 = (fn() => value)()\n",
        "    cache kept: i64 = (fn() => value)()\n",
        "    when { return last + kept }\n",
        "}\n",
        "fn curried(value: i64) -> i64 {\n",
        "    when valid([]) { return (fn(a) => fn(b) => a + b + value)(1)(2) }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:38 phase/payload.unguarded TIME-4",
            "m.hgl:7:35 phase/input.lifecycle TIME-5",
            "m.hgl:13:28 phase/payload.unguarded TIME-5",
            "m.hgl:16:32 phase/state.input_read TIME-5",
            "m.hgl:17:32 phase/cache.input_read TIME-5",
            "m.hgl:21:39 type/function.value FN-17",
            "m.hgl:21:56 phase/payload.unguarded TIME-4",
        ]
    );
}

/// TIME-4, TIME-5 with FN-14: "An anonymous function's scope is the
/// scope around it plus its parameters". The callee of a call is an
/// expression like any other, read where it is written: an anonymous
/// function chosen by an `if` or taken from a list reads the node's
/// input under the admission there, as one called on the spot does.
/// The temporal-model chapter's rejections: `return value + 1` under
/// `valid([])` (TIME-4: "A payload read under manual admission must be
/// dominated by a successful guard"), `start { last = value }` (TIME-5:
/// "`start` reads no temporal input"), a `state`'s initializer (TIME-5:
/// "State initializers cannot read current temporal inputs") and
/// `stop { last = value }` (TIME-5: "each payload read is dominated by a
/// guard"). The branch and the entry are value places, which take no
/// function (FN-17).
#[test]
fn a_callee_is_read_where_it_is_written() {
    let checked = module(concat!(
        "fn chosen(value: i64, const c: bool) -> i64 {\n",
        "    when valid([]) { return (if c { fn() => value + 1 } else { fn() => 0 })() }\n",
        "}\n",
        "fn indexed(value: i64) -> i64 {\n",
        "    when valid([]) { return [fn() => value + 1][0]() }\n",
        "}\n",
        "fn started(value: i64) -> i64 {\n",
        "    state last: i64 = 0\n",
        "    start { last = (if true { fn() => value } else { fn() => 0 })() }\n",
        "    when { return value }\n",
        "}\n",
        "fn initialized(value: i64) -> i64 {\n",
        "    state last: i64 = [fn() => value][0]()\n",
        "    when { return last }\n",
        "}\n",
        "fn stopped(value: i64) -> i64 {\n",
        "    state last: i64 = 0\n",
        "    when { return value }\n",
        "    stop { last = (if true { fn() => value } else { fn() => 0 })() }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:37 type/function.value FN-17",
            "m.hgl:3:45 phase/payload.unguarded TIME-4",
            "m.hgl:3:64 type/function.value FN-17",
            "m.hgl:6:30 type/function.value FN-17",
            "m.hgl:6:38 phase/payload.unguarded TIME-4",
            "m.hgl:10:31 type/function.value FN-17",
            "m.hgl:10:39 phase/input.lifecycle TIME-5",
            "m.hgl:10:54 type/function.value FN-17",
            "m.hgl:14:24 type/function.value FN-17",
            "m.hgl:14:32 phase/state.input_read TIME-5",
            "m.hgl:20:30 type/function.value FN-17",
            "m.hgl:20:38 phase/payload.unguarded TIME-5",
            "m.hgl:20:53 type/function.value FN-17",
        ]
    );
}

/// FN-7: "Anonymous functions obtain their parameter/result context
/// from their accepting form; inference does not create a general
/// callable value type." A value of a type is no function, and a call
/// of one rejects (`type.mismatch`): what a value function returns, an
/// element of a list, the value of an `if`, a sum and a local. The
/// callee is read first, for what it reads (TIME-4: "A payload read
/// under manual admission must be dominated by a successful guard").
/// An anonymous function is called where it is written. What one returns
/// is a value, and so no function (FN-17).
#[test]
fn a_call_of_what_is_no_function_is_rejected() {
    let checked = module(concat!(
        "const fn plus_one(x: i64) -> i64 => x + 1\n",
        "fn called_result(value: i64) -> i64 {\n",
        "    when valid([]) { return plus_one(value)() }\n",
        "}\n",
        "fn called_element(value: i64) -> i64 {\n",
        "    when valid([]) { return [value][0]() }\n",
        "}\n",
        "fn called_if(value: i64, const c: bool) -> i64 {\n",
        "    when valid([]) { return (if c { value } else { 0 })() }\n",
        "}\n",
        "const fn called_literal() -> i64 => (1 + 2)()\n",
        "const fn called_local(n: i64) -> i64 {\n",
        "    let twice = n * 2\n",
        "    return twice()\n",
        "}\n",
        "const fn called_functions(n: i64) -> i64 {\n",
        "    let added = (fn(x) => x + n)(1)\n",
        "    return added + (fn() => fn() => n)()()\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:29 type/type.mismatch FN-7",
            "m.hgl:4:38 phase/payload.unguarded TIME-4",
            "m.hgl:7:29 type/type.mismatch FN-7",
            "m.hgl:7:30 phase/payload.unguarded TIME-4",
            "m.hgl:10:29 type/type.mismatch FN-7",
            "m.hgl:10:37 phase/payload.unguarded TIME-4",
            "m.hgl:12:37 type/type.mismatch FN-7",
            "m.hgl:15:12 type/type.mismatch FN-7",
            "m.hgl:19:29 type/function.value FN-17",
        ]
    );
}

/// FN-7, FN-17, TYPE-8: a function parameter can be called, and
/// an ordinary parameter cannot, even when it is typed `any`.
/// TYPE-14, EXPR-9: calling supplies no type to null or an empty list.
/// UNIT-10: a missing name produces its own diagnostic once.
#[test]
fn a_callee_reports_its_value_type_or_its_own_error() {
    let checked = module(concat!(
        "const fn call(f: const fn() -> i64) -> i64 => f()\n",
        "const fn boxed(value: any) { value() }\n",
        "const fn integer(value: i64) { value() }\n",
        "const fn absent() { null() }\n",
        "const fn empty() { []() }\n",
        "const fn unresolved() { missing() }\n",
    ));
    let findings: Vec<_> = checked
        .findings
        .iter()
        .map(|finding| (finding.primary.as_str(), finding.code.as_str()))
        .collect();
    assert_eq!(
        findings,
        [
            ("value", "type/type.mismatch"),
            ("value", "type/type.mismatch"),
            ("null", "type/null.context_type"),
            ("[]", "type/sequence.context_type"),
            ("missing", "name/name.unknown"),
        ]
    );
}

/// EXPR-1, FN-17: each grouping preserves the named call's result type.
#[test]
fn a_grouped_named_callee_has_the_same_result_type() {
    let checked = module(concat!(
        "const fn ident(x: i64) -> i64 => x\n",
        "const fn calls() -> i64 {\n",
        "    let direct = ident(1)\n",
        "    let grouped = (ident)(1)\n",
        "    let twice = ((ident))(1)\n",
        "    return direct + grouped + twice\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        locals(&checked, "calls"),
        ["direct: i64", "grouped: i64", "twice: i64"]
    );
}

/// TIME-4 with FN-14: what proves an input valid where an anonymous
/// function is written proves it in the function's body, and so does a
/// guard in the body itself. An input's validity does not change within
/// an evaluation, so a function written under a guard reads under it.
/// One written where nothing proves the input valid reads it there,
/// though what it gives is used under a guard.
#[test]
fn an_anonymous_function_reads_under_the_admission_where_it_is_written() {
    let checked = module(concat!(
        "fn admitted(value: i64) -> i64 {\n",
        "    when { return (fn(x: i64) -> i64 => x + value)(1) }\n",
        "}\n",
        "fn inside(value: i64) -> i64 {\n",
        "    when valid([]) { return (fn() => if valid(value) { value } else { 0 })() }\n",
        "}\n",
        "fn outside(value: i64) -> i64 {\n",
        "    when valid([]) {\n",
        "        if valid(value) {\n",
        "            let added = (fn(x) => x + value)(1)\n",
        "            return added\n",
        "        }\n",
        "        return 0\n",
        "    }\n",
        "}\n",
        "fn unproved(value: i64) -> i64 {\n",
        "    when valid([]) {\n",
        "        let read = (fn() => value)()\n",
        "        if valid(value) { return read }\n",
        "        return 0\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:19:29 phase/payload.unguarded TIME-4"]
    );
}

/// FN-7, CTRL-5 and ERR-5: the anonymous function has its own result
/// type for `return` and for a failure its body raises, including in a
/// node's `when`, `start` or `stop` hook. A result written `-> Base`
/// takes the branches of an `if` that are two of its children (TYPE-3).
/// Capturing `out` still rejects at the capture (FN-14).
#[test]
fn an_anonymous_function_does_not_publish_to_the_enclosing_node() {
    let checked = module(concat!(
        "abstract struct Base {\n",
        "    id: i64\n",
        "}\n",
        "struct Left : Base {\n",
        "}\n",
        "struct Right : Base {\n",
        "}\n",
        "fn hooked(value: i64) -> i64 {\n",
        "    inject out\n",
        "    start {\n",
        "        let first = (fn(x: result<i64, str>) -> result<i64, str> { let n: i64 = x\n",
        "            return ok(n) })(ok(1))\n",
        "        let written = (fn() => out)()\n",
        "    }\n",
        "    when {\n",
        "        let each = (fn(x: result<i64, str>) -> result<i64, str> { let n: i64 = x\n",
        "            return ok(n + value) })(ok(1))\n",
        "        let pick = (fn(c: bool, a: Left, b: Right) -> Base => if c { a } else { b })(true, Left(id: 1), Right(id: 2))\n",
        "        return value\n",
        "    }\n",
        "    stop {\n",
        "        let last = (fn(x: result<i64, str>) -> result<i64, str> { let n: i64 = x\n",
        "            return ok(n) })(ok(1))\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), ["m.hgl:14:32 name/name.captured FN-14"]);
}

/// TIME-7: "`out` is read in a `when` and in `stop` ... `start` neither
/// reads nor writes it". A `state`'s and a `cache`'s initializer give
/// them their first values on every start (TIME-6), before the node has
/// published: `out` read there is `out.lifecycle`.
#[test]
fn out_is_not_read_in_an_initializer() {
    let checked = module(concat!(
        "fn kept(value: i64) -> i64 {\n",
        "    inject out\n",
        "    state first: i64 = out\n",
        "    cache again: i64 = out + 1\n",
        "    when { return value + first + again }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:24 phase/out.lifecycle TIME-7",
            "m.hgl:5:24 phase/out.lifecycle TIME-7",
        ]
    );
}

// ---- TIME-2: composition reads no live payload ----

/// TIME-2: "Composition describes a typed graph without reading live
/// payloads." In a graph a connection is wired, and a lifted call takes
/// it as an input (FN-6). Where the graph needs a value while it is
/// built, a connection is rejected (`connection.as_constant`): a
/// `const` parameter, a `switch` label and a `while` condition (FN-3,
/// CTRL-15), a call on the store (FN-9), a symbol's configuration
/// (EXPR-14). An endpoint operation is given no input there (TIME-9).
#[test]
fn composition_reads_no_live_payload() {
    let checked = module(concat!(
        "const fn scaled(value: f64, const by: f64) -> f64 => value * by\n",
        // Wired: a lifted call, a constant given to `by`.
        "fn wired(price: f64, factor: f64) -> f64 => scaled(price * factor, 2.0)\n",
        "fn read(price: f64, factor: f64, side: i64, label: i64, open: bool) -> f64 {\n",
        "    inject global_state\n",
        "    put(global_state, \"price\", price)\n",
        "    var running = scaled(price, factor)\n",
        "    switch side {\n",
        "        case label: running = price\n",
        "    }\n",
        "    while open { running = price }\n",
        "    if price =={abs: factor} 0.0 { running = price }\n",
        "    return running\n",
        "}\n",
        "fn observed(price: f64) -> bool => valid(price)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:32 phase/connection.as_constant FN-9",
            "m.hgl:7:33 phase/connection.as_constant FN-3",
            "m.hgl:9:14 phase/connection.as_constant FN-3",
            "m.hgl:11:11 phase/connection.as_constant FN-3",
            "m.hgl:12:22 phase/connection.as_constant EXPR-14",
            "m.hgl:15:42 phase/endpoint.argument TIME-9",
        ]
    );
}

// ---- EXPR-14: configuration introduces no temporal input ----

/// EXPR-14: "Scalar operator configuration binds during graph
/// construction in temporal composition. In a value function or runtime
/// hook, evaluate it for the current invocation." The expressions-and-
/// bindings chapter's fragments: `a =={abs: 1e-9, rel: 1e-6} b`, and a
/// tolerance "bound during graph construction", here a `const`
/// parameter. In a value function and a hook the tolerance is a value of
/// the invocation. The named call binds the same configuration slot.
/// A temporal candidate's ordinary parameter can receive a connection (FN-6).
#[test]
fn configuration_binds_where_the_graph_is_built() {
    let checked = module(concat!(
        "fn written(a: f64, b: f64) -> bool => a =={abs: 1e-9, rel: 1e-6} b\n",
        "fn configured(a: f64, b: f64, const tolerance: f64) -> bool =>\n",
        "    a =={abs: tolerance} b\n",
        "fn named(a: f64, b: f64, const tolerance: f64) -> bool => eq_{abs: tolerance}(a, b)\n",
        "const fn valued(a: f64, b: f64, tolerance: f64) -> bool => a =={abs: tolerance} b\n",
        "fn hooked(a: f64, b: f64, tolerance: f64) -> bool {\n",
        "    when { return a =={abs: tolerance} b }\n",
        "}\n",
        "struct Price {\n",
        "    value: f64\n",
        "}\n",
        "impl fn eq_(lhs: Price, rhs: Price, abs: f64 = 0.0) -> bool {\n",
        // TIME-1: a field is read where it is admitted.
        "    when all_valid(lhs) && all_valid(rhs) { return lhs.value - rhs.value < abs }\n",
        "}\n",
        "fn near(a: Price, b: Price, tolerance: f64) -> bool => a =={abs: tolerance} b\n",
    ));
    assert_eq!(checked.summary(), NONE);
}

/// EXPR-14: "Configuration must not silently introduce a temporal
/// input: time-varying temporal configuration requires a signature
/// explicitly admitting that input." The chapter's deliberate
/// rejection: "binding a time-series tolerance to the built-in scalar
/// `abs` option". Core's candidate of `eq_` for two `f64`s is a value
/// candidate, which the graph lifts (FN-6): a connection given to its
/// option by the symbol's configuration is rejected
/// (`connection.as_constant`), whichever entry it is.
#[test]
fn configuration_introduces_no_temporal_input() {
    let checked = module(concat!(
        "fn close(a: f64, b: f64, tolerance: f64) -> bool => a =={abs: tolerance} b\n",
        "fn mixed(a: f64, const b: f64, tolerance: f64) -> bool =>\n",
        "    a =={rel: 1e-6, abs: tolerance * 2.0} b\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:63 phase/connection.as_constant EXPR-14",
            "m.hgl:4:26 phase/connection.as_constant EXPR-14",
        ]
    );
}

/// EXPR-14 and GEN-7: an argument that becomes a connection in an
/// instance is still held to its selected configuration slot.
#[test]
fn instances_check_the_category_of_braced_configuration() {
    let checked = module(concat!(
        "operator helper<T>(input: T) -> f64\n",
        "impl const fn helper<T>(input: T) -> f64 => 0.1\n",
        "impl fn helper(input: i64) -> f64 { when { return 0.1 } }\n",
        "fn braced<T>(const input: T, a: f64, b: f64) -> bool =>\n",
        "    a =={abs: helper(input)} b\n",
        "fn named_braced<T>(const input: T, a: f64, b: f64) -> bool =>\n",
        "    eq_{abs: helper(input)}(a, b)\n",
        "const fn near{abs: f64}(a: f64, b: f64) -> bool => a =={abs: abs} b\n",
        "fn named<T>(const input: T, a: f64, b: f64) -> bool =>\n",
        "    near{abs: helper(input)}(a, b)\n",
        "fn already_reported<T>(const input: T, a: f64, b: f64, abs: f64) -> bool {\n",
        "    let unused = helper(input)\n",
        "    return a =={abs: abs} b\n",
        "}\n",
        "fn live(a: f64, b: f64) -> bool => braced(1, a, b)\n",
        "fn live_named_braces(a: f64, b: f64) -> bool => named_braced(1, a, b)\n",
        "fn ordinary(a: f64, b: f64) -> bool => braced(\"s\", a, b)\n",
        "fn live_function(a: f64, b: f64) -> bool => named(1, a, b)\n",
        "fn source_once(a: f64, b: f64, abs: f64) -> bool => already_reported(1, a, b, abs)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:22 phase/connection.as_constant EXPR-14",
            "m.hgl:16:36 phase/connection.as_constant EXPR-14",
            "m.hgl:17:49 phase/connection.as_constant EXPR-14",
            "m.hgl:19:45 phase/connection.as_constant EXPR-14",
        ],
        "{}",
        checked.report
    );
    for instance in ["braced<i64>", "named_braced<i64>", "named<i64>"] {
        assert!(checked.report.contains(instance), "{}", checked.report);
    }
}

// ---- A hook's and a graph's expressions ----

/// The value rules hold in a node's hook, which is read as value code
/// (FN-3), and in a graph, where a lifted call gives a connection of
/// what the call gives (FN-6). EXPR-2: "named arguments come in any
/// order, and a parameter that may be omitted may be left out." EXPR-5:
/// "An integer literal is an `f64` where one is expected". EXPR-10: an
/// entry of a symbol's configuration is a named argument of its call.
/// EXPR-11: "`<=>` ... returns core's `CmpResult`". EXPR-12: "core
/// division's `zero` policy selects f64 or `result<f64, error>`".
#[test]
fn a_temporal_bodys_expressions_have_a_value_functions_types() {
    let checked = module(concat!(
        "const fn f(a: i64, b: i64 = 1) -> i64 => a + b\n",
        "fn hooked(x: i64, a: f64, b: f64) -> i64 {\n",
        "    when {\n",
        "        let named = f(b: 2, a: x)\n",
        "        let left = f(x)\n",
        "        let widened: f64 = 1\n",
        "        let near = a =={abs: 1e-9} b\n",
        "        let outcome = a <=> b\n",
        "        let ratio = a /{zero: .error} b\n",
        "        let plain = a /{zero: .nan} b\n",
        "        return named + left\n",
        "    }\n",
        "}\n",
        "fn wired(x: i64, a: f64, b: f64) -> CmpResult {\n",
        "    let named = f(b: 2, a: x)\n",
        "    let near = a =={abs: 1e-9} b\n",
        "    let ratio = a /{zero: .error} b\n",
        "    let plain = a /{zero: .nan} b\n",
        "    return a <=> b\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
    assert_eq!(
        locals(&checked, "hooked")[3..],
        [
            "named: i64",
            "left: i64",
            "widened: f64",
            "near: bool",
            "outcome: CmpResult",
            "ratio: result<f64, error>",
            "plain: f64",
        ]
    );
    assert_eq!(
        locals(&checked, "wired")[3..],
        [
            "named: i64 (connection)",
            "near: bool (connection)",
            "ratio: result<f64, error> (connection)",
            "plain: f64 (connection)",
        ]
    );
}

/// What a value function rejects, a hook and a graph reject: EXPR-2,
/// "reject duplicates, unknown names, missing required arguments, and
/// wrong types"; EXPR-5, "A value that has a type is not converted by
/// its place"; EXPR-10, "Reject empty configuration, duplicate options
/// ... and an option that no candidate for the operands declares";
/// EXPR-11, an outcome is no bool; EXPR-12, division under `.error` is a
/// result and no `f64`.
#[test]
fn a_temporal_body_rejects_what_a_value_function_does() {
    let checked = module(concat!(
        "const fn f(a: i64, b: i64 = 1) -> i64 => a + b\n",
        "fn hooked(x: i64, a: f64, b: f64) -> i64 {\n",
        "    when {\n",
        "        let twice = f(x, a: 1)\n",
        "        let unknown = f(x, c: 2)\n",
        "        let missing = f(b: 2)\n",
        "        let surplus = f(1, 2, 3)\n",
        "        let text: str = x\n",
        "        let repeated = a =={abs: 1.0, abs: 2.0} b\n",
        "        let option = a =={nope: 1.0} b\n",
        "        let flag: bool = a <=> b\n",
        "        let ratio: f64 = a /{zero: .error} b\n",
        "        return x\n",
        "    }\n",
        "}\n",
        "fn wired(x: i64, a: f64, b: f64) -> i64 {\n",
        "    let twice = f(x, a: 1)\n",
        "    let unknown = f(x, c: 2)\n",
        "    let missing = f(b: 2)\n",
        "    let surplus = f(1, 2, 3)\n",
        "    let text: str = x\n",
        "    let repeated = a =={abs: 1.0, abs: 2.0} b\n",
        "    let option = a =={nope: 1.0} b\n",
        "    let flag: bool = a <=> b\n",
        "    let ratio: f64 = a /{zero: .error} b\n",
        "    return x\n",
        "}\n",
    ));
    // The hook's, then the graph's: the same rejections, plus in the graph
    // a connection of `result<f64, error>` does not fit `f64` (ERR-15, GEN-5c).
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:26 name/argument.duplicate EXPR-2",
            "m.hgl:6:28 name/argument.unknown EXPR-2",
            "m.hgl:7:23 type/argument.missing EXPR-2",
            "m.hgl:8:31 type/argument.unexpected EXPR-2",
            "m.hgl:9:25 type/type.mismatch EXPR-5",
            "m.hgl:10:39 name/argument.duplicate EXPR-10",
            "m.hgl:11:27 name/argument.unknown EXPR-10",
            "m.hgl:12:28 operator/operator.no_candidate OPS-2",
            "m.hgl:18:22 name/argument.duplicate EXPR-2",
            "m.hgl:19:24 name/argument.unknown EXPR-2",
            "m.hgl:20:19 type/argument.missing EXPR-2",
            "m.hgl:21:27 type/argument.unexpected EXPR-2",
            "m.hgl:22:21 type/type.mismatch EXPR-5",
            "m.hgl:23:35 name/argument.duplicate EXPR-10",
            "m.hgl:24:23 name/argument.unknown EXPR-10",
            "m.hgl:25:24 operator/operator.no_candidate OPS-2",
            "m.hgl:26:24 operator/operator.no_candidate OPS-1",
        ]
    );
}

/// FN-19 and TYPE-9: iterating an atomic pack reads each atomic whole,
/// even when its payload is a struct, tuple or fixed list.
#[test]
fn a_homogeneous_pack_loop_admits_atomics_before_projecting_the_payload() {
    let checked = module(
        "struct Point { x: i64 }
fn points(items: ...atomic<Point>) -> i64 {
    when {
        var total = 0
        for point in items { total += point.x }
        return total
    }
}
fn pairs(items: ...atomic<tuple<i64, i64>>) -> i64 {
    when {
        var total = 0
        for pair in items { total += pair[0] }
        return total
    }
}
fn fixed(items: ...atomic<list<i64, 2>>) -> i64 {
    when {
        var total = 0
        for row in items { total += row[0] }
        return total
    }
}
fn spread(items: ...atomic<Point>) -> i64 => points(...items)
fn made(a: atomic<Point>, b: atomic<tuple<i64, i64>>, c: atomic<list<i64, 2>>) -> i64 =>
    points(a) + spread(a) + pairs(b) + fixed(c)
",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TIME-1 and TIME-4: a pack loop still needs ordinary admission for
/// atomic endpoints and whole-read admission for structural endpoints.
#[test]
fn a_homogeneous_pack_loop_checks_the_endpoint_admission() {
    for (ty, guard, rule) in [
        ("atomic<list<i64, 2>>", "valid([])", "TIME-4"),
        ("list<i64, 2>", "", "TIME-1"),
    ] {
        let checked = module(&format!(
            "fn sum(items: ...{ty}) -> i64 {{
                when {guard} {{
                    var total = 0
                    for row in items {{ total += row[0] }}
                    return total
                }}
            }}
            fn used(row: {ty}) -> i64 => sum(row)
"
        ));
        assert!(
            checked.findings.iter().any(|finding| {
                finding.code == "phase/payload.unguarded" && finding.rule == rule
            }),
            "{}",
            checked.report
        );
    }
}
