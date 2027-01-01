//! Negative indices on tuples, positional packs, and temporal child guards
//! (EXPR-7, EXPR-3, GEN-17a condition 5, FN-19 condition 1, TIME-4, TYPE-16f;
//! hgl-compiler#2934).

use hgl_analyser::hir::{ExprKind, Node, Value, walk_statement_nodes};

use super::common::{Checked, body, check, module};

fn messages(checked: &Checked) -> Vec<&str> {
    checked
        .findings
        .iter()
        .map(|finding| finding.message.as_str())
        .collect()
}

fn accepts(source: &str) {
    let checked = check(&[("m.hgl", source)]);
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

fn rejects(source: &str, code: &str) {
    let checked = check(&[("m.hgl", source)]);
    assert!(
        checked.findings.iter().any(|finding| finding.code == code),
        "expected {code}, got:\n{}",
        checked.report
    );
}

/// EXPR-7, EXPR-3, FN-1, UNIT-13: negative constant indices on tuples count
/// from the end across value code, constant expressions, module constants,
/// graphs, hooks, `state`, `out`, and `atomic<tuple<...>>`.
#[test]
fn tuple_negative_indices_work_in_value_graph_hook_and_atomic_places() {
    let checked = module(concat!(
        "const LAST: i64 = -1\n",
        "const PAIR: tuple<i64, str> = (1, \"a\")\n",
        "const TAIL: str = PAIR[-1]\n",
        "const HEAD: i64 = PAIR[-2]\n",
        "const fn swapped(pair: tuple<i64, str>) -> tuple<i64, str> {\n",
        "    var next = pair\n",
        "    next[-2] += 1\n",
        "    next[-1] = \"b\"\n",
        "    return next\n",
        "}\n",
        "const fn shifted(pair: tuple<i64, str>) -> i64 => pair[1 - 3]\n",
        "const fn by_const(pair: tuple<i64, str>) -> str => pair[LAST]\n",
        "const fn by_generic<const N: i64>(pair: tuple<i64, str>) -> str => pair[N]\n",
        "const fn generic_call() -> str => by_generic<-1>((1, \"a\"))\n",
        "fn name_of(price: f64, name: str) -> str => (price, name)[-1]\n",
        "fn renamed(pair: tuple<i64, str>, name: str) -> tuple<i64, str> {\n",
        "    var next = pair\n",
        "    next[-1] = name\n",
        "    return next\n",
        "}\n",
        "fn on_state(v: str) -> str {\n",
        "    state seen: tuple<i64, str> = (0, \"\")\n",
        "    when {\n",
        "        seen[-1] = v\n",
        "        return seen[-1]\n",
        "    }\n",
        "}\n",
        "fn on_out(v: str) -> tuple<i64, str> {\n",
        "    inject out\n",
        "    when {\n",
        "        out[-1] = v\n",
        "    }\n",
        "}\n",
        "fn atomic_read(pair: atomic<tuple<i64, str>>) -> str => pair[-1]\n",
        "fn atomic_first(pair: atomic<tuple<i64, str>>) -> i64 => pair[-2]\n",
        "fn atomic_assign(pair: atomic<tuple<i64, str>>, name: str) -> atomic<tuple<i64, str>> {\n",
        "    var next = pair\n",
        "    next[-1] = name\n",
        "    return next\n",
        "}\n",
        "fn tail<T>(x: T) -> str requires T in {atomic<tuple<i64, str>>} => x[-1]\n",
        "fn atomic_settled(pair: atomic<tuple<i64, str>>) -> str => tail(pair)\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);

    // Downstream stages must see only non-negative literal positions `0..len`.
    for (name, expected) in [("shifted", vec![0i64]), ("by_const", vec![1i64])] {
        let hir = body(&checked, name);
        let mut positions = Vec::new();
        walk_statement_nodes(&hir.statements, &mut |node| {
            if let Node::Expression(expr) = node
                && let ExprKind::Index { index, .. } = &expr.kind
                && let ExprKind::Literal(Value::Int(position)) = index.kind
            {
                positions.push(position);
            }
        });
        assert_eq!(positions, expected, "folded positions in `{name}`");
    }
}

/// EXPR-7: out-of-range negative tuple indices still reject with `tuple.index`,
/// with the valid range shown for non-empty tuples and a clean empty message.
/// On `atomic<tuple<i64, str>>`, `pair[-1]` is a `str`, so typing it against
/// `i64` rejects with `type.mismatch` rather than `tuple.index` (#2067).
#[test]
fn tuple_negative_index_rejections_and_messages() {
    let checked = module(concat!(
        "const fn too_low(pair: tuple<i64, str>) -> i64 => pair[-3]\n",
        "const fn empty_low() -> i64 => ()[-1]\n",
        "fn atomic_wrong(pair: atomic<tuple<i64, str>>) -> i64 => pair[-1]\n",
        "fn atomic_low(pair: atomic<tuple<i64, str>>) -> i64 => pair[-3]\n",
        "fn atomic_write_wrong(pair: atomic<tuple<i64, str>>, n: i64) -> atomic<tuple<i64, str>> {\n",
        "    var next = pair\n",
        "    next[-1] = n\n",
        "    return next\n",
        "}\n",
        "fn atomic_write_low(pair: atomic<tuple<i64, str>>, s: str) -> atomic<tuple<i64, str>> {\n",
        "    var next = pair\n",
        "    next[-3] = s\n",
        "    return next\n",
        "}\n",
        "fn tail<T>(x: T) -> str requires T in {atomic<tuple<str, i64>>} => x[-1]\n",
        "fn settled_wrong(pair: atomic<tuple<str, i64>>) -> str => tail(pair)\n",
        "fn low3<T>(x: T) -> str requires T in {atomic<tuple<i64, str>>} => x[-3]\n",
        "fn settled_low(pair: atomic<tuple<i64, str>>) -> str => low3(pair)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:56 type/tuple.index EXPR-7",
            "m.hgl:3:35 type/tuple.index EXPR-7",
            "m.hgl:4:58 type/type.mismatch EXPR-5",
            "m.hgl:5:61 type/tuple.index EXPR-7",
            "m.hgl:8:16 type/type.mismatch EXPR-5",
            "m.hgl:13:10 type/tuple.index EXPR-7",
            "m.hgl:17:59 type/type.mismatch EXPR-5",
            "m.hgl:18:68 operator/operator.no_candidate GEN-7, GEN-19",
        ],
        "{}",
        checked.report
    );
    let msgs = messages(&checked);
    assert_eq!(
        msgs[0],
        "a tuple's index is a constant, here one of -2 to 1: it selects the element's type"
    );
    assert_eq!(
        msgs[1],
        "the empty tuple has no elements; no index selects one"
    );
    assert_eq!(
        msgs[3],
        "a tuple's index is a constant, here one of -2 to 1: it selects the element's type"
    );
}

/// EXPR-7, GEN-10: negative indices on tuples containing type packs select
/// fixed-length and guaranteed tail elements, and reject undetermined positions.
#[test]
fn tuple_pack_negative_indices() {
    accepts(concat!(
        "module m\n",
        "struct P { x: i64 }\n",
        "const fn need_struct<T>(x: T) -> bool requires T in struct => true\n",
        "const fn fixed_last<...Ts{2}>(value: tuple<...Ts>) -> bool {\n",
        "    let y = value[-1]\n",
        "    return true\n",
        "}\n",
        "const fn tail_last<T, ...Ts>(value: tuple<...Ts, T>) -> T => value[-1]\n",
        "const fn universal_last<...Us{1:*}>(x: tuple<...Us>) -> bool\n",
        "    requires each U in types(Us) { U in struct } => need_struct(x[-1])\n",
        "test t {\n",
        "    assert fixed_last((1, \"a\"))\n",
        "    assert tail_last((1, 2, \"a\")) == \"a\"\n",
        "    assert tail_last((\"only\",)) == \"only\"\n",
        "    assert universal_last((P(x: 1), P(x: 2)))\n",
        "}\n",
    ));
    rejects(
        "module m\nconst fn fixed_low<...Ts{2}>(value: tuple<...Ts>) -> bool { let y = value[-3]\n return true }",
        "type/tuple.index",
    );
    rejects(
        "module m\nconst fn open_last<...Ts>(value: tuple<...Ts>) -> bool { let y = value[-1]\n return true }",
        "type/tuple.index",
    );
    rejects(
        "module m\nconst fn before_tail<T, ...Ts>(value: tuple<...Ts, T>) -> T => value[-2]",
        "type/tuple.index",
    );
}

/// GEN-17a condition 5, FN-19 condition 1: positional packs (`...T` and `...Ts`)
/// count negative indices from the end; out-of-range (including empty pack)
/// rejects with `pack.name`; key membership `-1 in arg_keys(Ts)` stays false.
#[test]
fn positional_pack_negative_indices() {
    let accepted = module(concat!(
        "const LAST: i64 = -1\n",
        "const fn latest(values: ...i64) -> i64 => values[-1]\n",
        "const fn first_from_end(values: ...i64) -> i64 => values[-2]\n",
        "const fn aliased(values: ...i64) -> i64 {\n",
        "    let kept = values\n",
        "    return kept[-1]\n",
        "}\n",
        "const fn hetero_last<...Ts>(values: ...Ts) -> Ts[LAST] => values[-1]\n",
        "const fn pick<const K: i64, ...Ts>(values: ...Ts) -> Ts[K] => values[K]\n",
        "const fn no_negative_key<...Ts>(values: ...Ts) -> bool\n",
        "    requires !(LAST in arg_keys(Ts)) => true\n",
        "fn node_latest(xs: ...i64) -> i64 {\n",
        "    when valid(xs[-1]) { return xs[-1] }\n",
        "}\n",
        "fn node_equiv(xs: ...i64) -> i64 {\n",
        "    when valid(xs[1]) { return xs[-1] }\n",
        "}\n",
        "fn wire(a: i64, b: i64) -> i64 => node_latest(a, b) + node_equiv(a, b)\n",
        "test ok {\n",
        "    assert latest(4, 5) == 5\n",
        "    assert first_from_end(4, 5) == 4\n",
        "    assert aliased(4, 5) == 5\n",
        "    assert hetero_last(1, \"a\") == \"a\"\n",
        "    assert pick<-1>(1, \"a\") == \"a\"\n",
        "    assert pick<-2>(1, \"a\") == 1\n",
        "    assert no_negative_key(1, \"a\")\n",
        "}\n",
    ));
    assert!(accepted.summary().is_empty(), "{}", accepted.report);

    let rejected = module(concat!(
        "const fn latest(values: ...i64) -> i64 => values[-1]\n",
        "const fn too_low(values: ...i64) -> i64 => values[-3]\n",
        "const fn pick<const K: i64, ...Ts>(values: ...Ts) -> Ts[K] => values[K]\n",
        "test empty { assert latest() == 0 }\n",
        "test low { assert too_low(4, 5) == 0 }\n",
        "test hetero_low { assert pick<-3>(1, \"a\") == 1 }\n",
    ));
    assert_eq!(
        rejected.summary(),
        [
            "m.hgl:5:21 type/pack.name GEN-17",
            "m.hgl:6:19 type/pack.name GEN-17",
            "m.hgl:7:26 type/pack.name GEN-17",
        ],
        "{}",
        rejected.report
    );
    assert_eq!(
        messages(&rejected),
        [
            "pack `values` has no member under `-1`",
            "pack `values` has no member under `-3`",
            "pack `Ts` has no member under `-3`",
        ]
    );
}

/// GEN-17a and TYPE-1: a negative position counts the expanded members,
/// including when a projection supplies a set key or a delta's fields.
#[test]
fn negative_type_pack_indices_wait_for_forwarded_entries() {
    accepts(
        r#"module m
struct Pick<const K: i64, ...Ts> { value: Ts[K] }
const fn check_keys<...Us{2}>(s: set<Pick<-2, f64, ...Us>>) -> i64 => 0
const fn projected<...Us{2}>(s: Pick<-2, f64, ...Us>) -> i64 => s.value
const fn changes<...Us{2}>(s: delta<Pick<-2, Type, ...Us>>) -> i64 => 0
const fn use_keys(s: set<Pick<-2, f64, i64, bool>>) -> i64 => check_keys<i64, bool>(s)
const fn use_projected(s: Pick<-2, f64, i64, bool>) -> i64 => projected<i64, bool>(s)
const fn use_changes(s: delta<Pick<-2, Type, i64, bool>>) -> i64 => changes<i64, bool>(s)
"#,
    );
    rejects(
        r#"module m
struct Pick<const K: i64, ...Ts> { value: Ts[K] }
const fn bad(s: set<Pick<-2, i64, f64, bool>>) -> i64 => 0
"#,
        "type/key.unstable",
    );
}

/// GEN-17a condition 5: a pack declared with braces (`...{...}` or
/// `...{As for f}`) or made by a loop (FN-19a) never counts negative indices
/// from the end, even when given only positional arguments: a key stays a key.
#[test]
fn braced_and_loop_packs_still_refuse_negative_keys() {
    let checked = module(concat!(
        "const LAST: i64 = -1\n",
        "const fn braced_hetero<...As>(args: ...{As}) -> i64 => args[-1]\n",
        "const fn braced_type<...As>(args: ...{As}) -> As[LAST] => args[LAST]\n",
        "const fn target(a: i64, b: i64) -> i64 => a + b\n",
        "const fn dependent<...As>(f: const fn(...{As}) -> i64, args: ...{As for f}) -> i64 => args[-1]\n",
        "const fn dependent_type<...As>(f: const fn(...{As}) -> i64, args: ...{As for f}) -> As[LAST] => args[LAST]\n",
        "const fn looped<...Ts>(values: ...Ts) -> i64 {\n",
        "    let made = {for k in arg_keys(Ts): values[k]}\n",
        "    return made[-1]\n",
        "}\n",
        "test t {\n",
        "    assert braced_hetero(a: 1, b: 2) == 2\n",
        "    assert braced_type(a: 1, b: 2) == 2\n",
        "    assert dependent(target, 1, 2) == 2\n",
        "    assert dependent_type(target, 1, 2) == 2\n",
        "    assert looped(1, 2) == 2\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:13:12 type/pack.name GEN-17",
            "m.hgl:14:12 type/pack.name GEN-17",
            "m.hgl:15:12 type/pack.name GEN-17",
            "m.hgl:16:12 type/pack.name GEN-17",
            "m.hgl:17:12 type/pack.name GEN-17",
        ],
        "{}",
        checked.report
    );
}

/// TIME-4: for a tuple or a fixed-length list `list<T, N>`, a negative constant
/// index maps to the same guard key as its non-negative position. For a growing
/// list `list<T>` or a dictionary, `xs[2]` and `xs[-1]` are not one position
/// and must still reject with `payload.unguarded`.
#[test]
fn guard_keys_normalize_negative_positions_for_tuples_and_fixed_lists_only() {
    let accepted = module(concat!(
        "fn fixed_pos_then_neg(xs: list<i64, 3>) -> i64 {\n",
        "    when valid(xs[2]) { return xs[-1] }\n",
        "}\n",
        "fn fixed_neg_then_pos(xs: list<i64, 3>) -> i64 {\n",
        "    when valid(xs[-1]) { return xs[2] }\n",
        "}\n",
        "fn fixed_modified(xs: list<i64, 3>) -> i64 {\n",
        "    when modified(xs[-3]) { return xs[0] }\n",
        "}\n",
        "fn tuple_three(t: tuple<i64, i64, i64>) -> i64 {\n",
        "    when valid(t[2]) { return t[-1] }\n",
        "}\n",
        "fn last_change(pair: tuple<i64, i64>) -> i64 {\n",
        "    when modified(pair[-1]) { return pair[1] }\n",
        "}\n",
        "fn bound_alias(pair: tuple<i64, i64>) -> i64 {\n",
        "    when valid(pair[-1]) {\n",
        "        let second = pair[1]\n",
        "        return second\n",
        "    }\n",
        "}\n",
        "fn growing_same_written(xs: list<i64>) -> i64 {\n",
        "    when valid(xs[-1]) { return xs[-1] }\n",
        "}\n",
        "fn dict_same_written(d: dict<i64, i64>) -> i64 {\n",
        "    when valid(d[-1]) { return d[-1] }\n",
        "}\n",
        "fn deferred_child<...Ts>(items: ...Ts) -> i64 {\n",
        "    when valid(items[0][2]) { return items[0][-1] }\n",
        "}\n",
        "fn wire_fixed(xs: list<i64, 3>) -> i64 => deferred_child(xs)\n",
        "fn wire_tuple(t: tuple<i64, i64, i64>) -> i64 => deferred_child(t)\n",
    ));
    assert!(accepted.summary().is_empty(), "{}", accepted.report);

    let rejected = module(concat!(
        "fn growing_pos_then_neg(xs: list<i64>) -> i64 {\n",
        "    when valid(xs[2]) { return xs[-1] }\n",
        "}\n",
        "fn growing_neg_then_pos(xs: list<i64>) -> i64 {\n",
        "    when valid(xs[-1]) { return xs[2] }\n",
        "}\n",
        "fn fixed_wrong_pos(xs: list<i64, 3>) -> i64 {\n",
        "    when valid(xs[1]) { return xs[-1] }\n",
        "}\n",
        "fn tuple_wrong_pos(pair: tuple<i64, i64>) -> i64 {\n",
        "    when valid(pair[0]) { return pair[-1] }\n",
        "}\n",
        "fn dict_diff_key(d: dict<i64, i64>) -> i64 {\n",
        "    when valid(d[1]) { return d[-1] }\n",
        "}\n",
        "fn pack_wrong_len(xs: ...i64) -> i64 {\n",
        "    when valid(xs[1]) { return xs[-1] }\n",
        "}\n",
        "fn wire_three(a: i64, b: i64, c: i64) -> i64 => pack_wrong_len(a, b, c)\n",
        "fn deferred_child<...Ts>(items: ...Ts) -> i64 {\n",
        "    when valid(items[0][2]) { return items[0][-1] }\n",
        "}\n",
        "fn wire_growing(xs: list<i64>) -> i64 => deferred_child(xs)\n",
    ));
    assert_eq!(
        rejected.summary(),
        [
            "m.hgl:3:32 phase/payload.unguarded TIME-1",
            "m.hgl:6:33 phase/payload.unguarded TIME-1",
            "m.hgl:9:32 phase/payload.unguarded TIME-1",
            "m.hgl:12:34 phase/payload.unguarded TIME-1",
            "m.hgl:15:31 phase/payload.unguarded TIME-1",
            "m.hgl:20:49 phase/payload.unguarded TIME-4",
            "m.hgl:24:42 phase/payload.unguarded TIME-1",
        ],
        "{}",
        rejected.report
    );
}

/// TYPE-16f condition 4: a position used as a dictionary key in a delta stays
/// refused when below zero.
#[test]
fn delta_negative_positions_stay_refused() {
    let checked = module(concat!(
        "const fn growing() -> delta<list<i64>> => delta<list<i64>>(updated: {-1: 5})\n",
        "const fn fixed() -> delta<list<i64, 3>> => delta<list<i64, 3>>(updated: {-1: 5})\n",
        "const fn removed_tuple() -> delta<tuple<i64, str>> => delta<tuple<i64, str>>(removed: {-1,})\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:70 type/delta.index_bounds TYPE-16",
            "m.hgl:3:74 type/delta.index_bounds TYPE-16",
            "m.hgl:4:88 type/delta.index_bounds TYPE-16",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7a, TIME-1: opposite-sign deferred child steps only defer when a
/// representable positive `i64` length `pos - neg` exists.
#[test]
fn impossible_opposite_sign_deferred_child_lengths_reject_at_declaration() {
    let checked = module(concat!(
        "fn huge<...Ts>(items: ...Ts) -> i64 {\n",
        "    when valid(items[0][9223372036854775807]) && valid([]) {\n",
        "        return items[0][-9223372036854775808]\n",
        "    }\n",
        "}\n",
        "fn min_bound<...Ts>(items: ...Ts) -> i64 {\n",
        "    when valid(items[0][0]) && valid([]) {\n",
        "        return items[0][-9223372036854775808]\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:16 phase/payload.unguarded TIME-1",
            "m.hgl:9:16 phase/payload.unguarded TIME-1",
        ],
        "{}",
        checked.report
    );
}

/// FN-19, TIME-4: a negative positional pack entry keeps its relative selector
/// before fitting for both homogeneous collection packs and heterogeneous packs.
#[test]
fn negative_pack_entry_guards_work_before_and_after_fitting() {
    let accepted = module(concat!(
        "fn homo_decl(items: ...list<i64, 3>) -> i64 {\n",
        "    when valid(items[-1][2]) { return items[-1][-1] }\n",
        "}\n",
        "fn homo_one(xs: list<i64, 3>) -> i64 => homo_decl(xs)\n",
        "fn hetero_one<...Ts>(items: ...Ts) -> i64 {\n",
        "    when valid(items[-1][0]) && valid([]) { return items[0][0] }\n",
        "}\n",
        "fn wire_one(xs: list<i64, 3>) -> i64 => hetero_one(xs)\n",
    ));
    assert!(accepted.summary().is_empty(), "{}", accepted.report);

    let rejected = module(concat!(
        "fn homo_bad(items: ...list<i64, 3>) -> i64 {\n",
        "    when valid(items[-1][1]) { return items[-1][-1] }\n",
        "}\n",
        "fn hetero_two<...Ts>(items: ...Ts) -> i64 {\n",
        "    when valid(items[-1][0]) && valid([]) { return items[0][0] }\n",
        "}\n",
        "fn wire_two(xs: list<i64, 3>, ys: list<i64, 3>) -> i64 => hetero_two(xs, ys)\n",
        "fn hetero_wrong_child<...Ts>(items: ...Ts) -> i64 {\n",
        "    when valid(items[-1][0]) && valid([]) { return items[0][1] }\n",
        "}\n",
    ));
    assert_eq!(
        rejected.summary(),
        [
            "m.hgl:3:39 phase/payload.unguarded TIME-1",
            "m.hgl:8:59 phase/payload.unguarded TIME-1",
            "m.hgl:10:52 phase/payload.unguarded TIME-1",
        ],
        "{}",
        rejected.report
    );
}

/// GEN-7a/7l, TIME-4: opposite-sign child guards on a generic fixed-length list
/// `list<T, N>` defer to the instance, accepting `N = 3` and rejecting `N = 4`.
#[test]
fn generic_fixed_list_size_defers_opposite_sign_guard_to_instance() {
    let accepted = module(concat!(
        "fn pos_then_neg<N>(xs: list<i64, N>) -> i64 {\n",
        "    when valid(xs[2]) { return xs[-1] }\n",
        "}\n",
        "fn neg_then_pos<N>(xs: list<i64, N>) -> i64 {\n",
        "    when valid(xs[-1]) { return xs[2] }\n",
        "}\n",
        "fn ok3(xs: list<i64, 3>) -> i64 => pos_then_neg(xs) + neg_then_pos(xs)\n",
    ));
    assert!(accepted.summary().is_empty(), "{}", accepted.report);

    let rejected = module(concat!(
        "fn pos_then_neg<N>(xs: list<i64, N>) -> i64 {\n",
        "    when valid(xs[2]) { return xs[-1] }\n",
        "}\n",
        "fn neg_then_pos<N>(xs: list<i64, N>) -> i64 {\n",
        "    when valid(xs[-1]) { return xs[2] }\n",
        "}\n",
        "fn same_sign<N>(xs: list<i64, N>) -> i64 {\n",
        "    when valid(xs[0]) { return xs[1] }\n",
        "}\n",
        "fn bad4_a(xs: list<i64, 4>) -> i64 => pos_then_neg(xs)\n",
        "fn bad4_b(xs: list<i64, 4>) -> i64 => neg_then_pos(xs)\n",
    ));
    assert_eq!(
        rejected.summary(),
        [
            "m.hgl:9:32 phase/payload.unguarded TIME-1",
            "m.hgl:11:39 phase/payload.unguarded TIME-1",
            "m.hgl:12:39 phase/payload.unguarded TIME-1",
        ],
        "{}",
        rejected.report
    );
}

/// TIME-7: `out[-1]` on a tuple with a variable-length pack keeps its tail
/// relative until concrete instantiation, avoiding spurious invalidation errors
/// while still rejecting genuinely aliasing concrete instances.
#[test]
fn invalidated_tuple_out_with_pack_marker_defers_to_concrete_instance() {
    let accepted = module(concat!(
        "fn no_alias<...Ts{2:*}>(x: tuple<...Ts>) -> tuple<...Ts, i64> {\n",
        "    inject out\n",
        "    when {\n",
        "        invalidate(out[1])\n",
        "        out[-1] = 7\n",
        "    }\n",
        "}\n",
        "fn call_ok(pair: tuple<i64, i64>) -> tuple<i64, i64, i64> => no_alias(pair)\n",
    ));
    assert!(accepted.summary().is_empty(), "{}", accepted.report);

    let rejected = module(concat!(
        "fn maybe_alias<...Ts{1:*}>(x: tuple<...Ts>) -> tuple<...Ts> {\n",
        "    inject out\n",
        "    when all_valid(x) {\n",
        "        invalidate(out[0])\n",
        "        out[-1] = x[-1]\n",
        "    }\n",
        "}\n",
        "fn ok_two(pair: tuple<i64, i64>) -> tuple<i64, i64> => maybe_alias(pair)\n",
        "fn bad_one(single: tuple<i64>) -> tuple<i64> => maybe_alias(single)\n",
    ));
    assert_eq!(
        rejected.summary(),
        ["m.hgl:10:49 phase/out.write_after_invalidate TIME-7"],
        "{}",
        rejected.report
    );
}

/// EXPR-7, GEN-10, GEN-17a: a tuple position `x[-1]` on `tuple<...Us>` stays
/// guaranteed even when `Us` also backs a named argument pack `args: ...{Us}`,
/// while `args[-1]` still rejects with `pack.name`.
#[test]
fn tuple_tail_proof_survives_named_pack_while_named_pack_refuses_negative_key() {
    let accepted = module(concat!(
        "struct P { x: i64 }\n",
        "const fn need_struct<T>(x: T) -> bool requires T in struct => true\n",
        "const fn both<...Us{1:*}>(x: tuple<...Us>, args: ...{Us}) -> bool\n",
        "    requires each U in types(Us) { U in struct } => need_struct(x[-1])\n",
        "test ok {\n",
        "    assert both((P(x: 1), P(x: 2)), a: P(x: 1), b: P(x: 2))\n",
        "}\n",
    ));
    assert!(accepted.summary().is_empty(), "{}", accepted.report);

    let rejected = module(concat!(
        "struct P { x: i64 }\n",
        "const fn need_struct<T>(x: T) -> bool requires T in struct => true\n",
        "const fn bad_named<...Us{1:*}>(x: tuple<...Us>, args: ...{Us}) -> bool\n",
        "    requires each U in types(Us) { U in struct } => need_struct(args[-1])\n",
        "test bad {\n",
        "    assert bad_named((P(x: 1), P(x: 2)), a: P(x: 1), b: P(x: 2))\n",
        "}\n",
    ));
    assert_eq!(
        rejected.summary(),
        ["m.hgl:7:12 type/pack.name GEN-17"],
        "{}",
        rejected.report
    );
}

/// EXPR-7 (#3068): `tuple.index` reports the expanded length for fixed-length
/// `Type::Expansion` packs and the empty message for zero-length expansions.
#[test]
fn tuple_expansion_index_reports_expanded_bounds() {
    let checked = module(concat!(
        "const fn fixed_exp<...Ts{2}>(xs: tuple<...list<Ts>>) -> bool {\n",
        "    let y = xs[-3]\n",
        "    return true\n",
        "}\n",
        "const fn empty_exp<...Ts{0}>(xs: tuple<...list<Ts>>) -> bool {\n",
        "    let y = xs[-1]\n",
        "    return true\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:16 type/tuple.index EXPR-7",
            "m.hgl:7:16 type/tuple.index EXPR-7",
        ],
        "{}",
        checked.report
    );
    assert_eq!(
        messages(&checked),
        [
            "a tuple's index is a constant, here one of -2 to 1: it selects the element's type",
            "the empty tuple has no elements; no index selects one",
        ]
    );
}

/// FN-19, TIME-1, TIME-4: a read of `items[-1]` keeps its relative selector
/// where no guard of the pack can match it, whichever side is written from the
/// end: a pack of two entries has no entry that is both first and last.
#[test]
fn a_pack_entry_from_the_end_is_admitted_only_where_a_length_matches() {
    let accepted = module(concat!(
        "fn hetero_one<...Ts{1}>(items: ...Ts) -> i64 {\n",
        "    when valid(items[0][0]) && valid([]) { return items[-1][0] }\n",
        "}\n",
        "fn wire_one(xs: list<i64, 3>) -> i64 => hetero_one(xs)\n",
        "fn hetero_any<...Ts>(items: ...Ts) -> i64 {\n",
        "    when valid(items[0][0]) && valid([]) { return items[-1][0] }\n",
        "}\n",
        "fn wire_any(xs: list<i64, 3>) -> i64 => hetero_any(xs)\n",
        "fn whole_entry<...Ts{1}>(items: ...Ts) -> i64 {\n",
        "    when all_valid(items[0]) && valid(items[0][1]) { return items[-1][0] }\n",
        "}\n",
        "fn wire_whole(xs: list<i64, 3>) -> i64 => whole_entry(xs)\n",
        "fn second_of_two<...Ts{2}>(items: ...Ts) -> i64 {\n",
        "    when valid(items[1][0]) && valid([]) { return items[-1][0] }\n",
        "}\n",
    ));
    assert!(accepted.summary().is_empty(), "{}", accepted.report);

    let rejected = module(concat!(
        "fn hetero_two<...Ts{2}>(items: ...Ts) -> i64 {\n",
        "    when valid(items[0][0]) && valid([]) { return items[-1][0] }\n",
        "}\n",
        "fn reversed_two<...Ts{2}>(items: ...Ts) -> i64 {\n",
        "    when valid(items[-1][0]) && valid([]) { return items[0][0] }\n",
        "}\n",
        "fn homo_two(items: ...i64{2}) -> i64 {\n",
        "    when valid(items[0]) && valid([]) { return items[-1] }\n",
        "}\n",
        "fn nothing_guards<...Ts>(items: ...Ts) -> i64 {\n",
        "    when valid([]) { return items[-1][0] }\n",
        "}\n",
    ));
    assert_eq!(
        rejected.summary(),
        [
            "m.hgl:3:51 phase/payload.unguarded TIME-4",
            "m.hgl:6:52 phase/payload.unguarded TIME-4",
            "m.hgl:9:48 phase/payload.unguarded TIME-4",
            "m.hgl:12:29 phase/payload.unguarded TIME-4",
        ],
        "{}",
        rejected.report
    );
}

/// GEN-7a, TIME-1, TIME-4: a guard written from the other end waits for the
/// instance only where one set of lengths meets every step of the path at once.
#[test]
fn dependent_positions_need_one_length_that_meets_every_step() {
    let accepted = module(concat!(
        "fn ends<...Ts{1:*}>(xs: tuple<...Ts>) -> i64 {\n",
        "    when valid(xs[0]) { return one(xs[-1]) }\n",
        "}\n",
        "fn call_ends(xs: tuple<i64>) -> i64 => ends(xs)\n",
        "fn square<const N: i64>(xs: list<list<i64, N>, N>) -> i64 {\n",
        "    when valid(xs[1][2]) { return xs[-2][-1] }\n",
        "}\n",
        "fn call_square(xs: list<list<i64, 3>, 3>) -> i64 => square(xs)\n",
        "fn apart<const N: i64, const M: i64>(xs: list<list<i64, N>, M>) -> i64 {\n",
        "    when valid(xs[1][2]) { return xs[-2][-2] }\n",
        "}\n",
        "fn call_apart(xs: list<list<i64, 4>, 3>) -> i64 => apart(xs)\n",
        "fn stepped<const N: i64>(xs: list<list<i64, N + 1>, N>) -> i64 {\n",
        "    when valid(xs[1][2]) { return xs[-2][-2] }\n",
        "}\n",
        "fn call_stepped(xs: list<list<i64, 4>, 3>) -> i64 => stepped<3>(xs)\n",
        "fn same_path<const N: i64>(xs: list<list<i64, N>, N>) -> i64 {\n",
        "    when valid(xs[1][-2]) { return xs[1][-2] }\n",
        "}\n",
        "const fn one<T>(value: T) -> i64 => 1\n",
    ));
    assert!(accepted.summary().is_empty(), "{}", accepted.report);

    let rejected = module(concat!(
        "fn ends<...Ts>(xs: tuple<i64, ...Ts, i64>) -> i64 {\n",
        "    when valid(xs[0]) { return xs[-1] }\n",
        "}\n",
        "fn ends_reversed<...Ts>(xs: tuple<i64, ...Ts, i64>) -> i64 {\n",
        "    when valid(xs[-1]) { return xs[0] }\n",
        "}\n",
        "fn at_least_two<...Ts{2:*}>(xs: tuple<...Ts>) -> i64 {\n",
        "    when valid(xs[0]) { return one(xs[-1]) }\n",
        "}\n",
        "fn square<const N: i64>(xs: list<list<i64, N>, N>) -> i64 {\n",
        "    when valid(xs[1][2]) { return xs[-2][-2] }\n",
        "}\n",
        "fn stepped<const N: i64>(xs: list<list<i64, N + 1>, N>) -> i64 {\n",
        "    when valid(xs[1][2]) { return xs[-2][-1] }\n",
        "}\n",
        "fn outside<const N: i64>(xs: list<list<i64, N>, N>) -> i64 {\n",
        "    when valid(xs[5][2]) { return xs[5][-1] }\n",
        "}\n",
        "fn whole<const N: i64>(xs: list<list<list<i64, 2>, N>, N>) -> i64 {\n",
        "    when all_valid(xs[1][2]) { return xs[-2][-2][0] }\n",
        "}\n",
        "fn summed<const N: i64, const M: i64>(xs: list<list<i64, N + M>, M + N>) -> i64 {\n",
        "    when valid(xs[1][2]) { return xs[-2][-2] }\n",
        "}\n",
        "fn packed<const N: i64>(xs: ...list<list<i64, N>, N>) -> i64 {\n",
        "    when valid(xs[0][1][2]) && valid([]) { return xs[-1][-2][-2] }\n",
        "}\n",
        "const fn one<T>(value: T) -> i64 => 1\n",
    ));
    assert_eq!(
        rejected.summary(),
        [
            "m.hgl:3:32 phase/payload.unguarded TIME-1",
            "m.hgl:6:33 phase/payload.unguarded TIME-1",
            "m.hgl:9:36 phase/payload.unguarded TIME-1",
            "m.hgl:12:35 phase/payload.unguarded TIME-1",
            "m.hgl:15:35 phase/payload.unguarded TIME-1",
            "m.hgl:18:35 phase/payload.unguarded TIME-1",
            "m.hgl:21:39 phase/payload.unguarded TIME-1",
            "m.hgl:24:35 phase/payload.unguarded TIME-1",
            "m.hgl:27:51 phase/payload.unguarded TIME-1",
        ],
        "{}",
        rejected.report
    );
}

/// GEN-7a, TIME-1, TIME-4: lengths are whole numbers. A path whose lengths
/// only a fraction would meet, in one sum or across two, rejects at the
/// declaration.
#[test]
fn dependent_positions_need_whole_number_lengths() {
    let accepted = module(concat!(
        "fn halves<const N: i64, const M: i64, const K: i64>(\n",
        "    xs: list<list<i64, N + M + M + K + K>, N>) -> i64 {\n",
        "    when valid(xs[1][2]) { return xs[-2][-1] }\n",
        "}\n",
        "fn coprime<const N: i64, const M: i64, const K: i64>(\n",
        "    xs: list<list<i64, N + 2 * M + 3 * K>, N>) -> i64 {\n",
        "    when valid(xs[1][2]) { return xs[-2][-2] }\n",
        "}\n",
        "fn parity<const N: i64, const M: i64, const K: i64>(\n",
        "    xs: list<list<i64, M + M + N>, K + K + N>) -> i64 {\n",
        "    when valid(xs[1][2]) { return xs[-2][-1] }\n",
        "}\n",
    ));
    assert!(accepted.summary().is_empty(), "{}", accepted.report);

    let rejected = module(concat!(
        "fn halves<const N: i64, const M: i64, const K: i64>(\n",
        "    xs: list<list<i64, N + M + M + K + K>, N>) -> i64 {\n",
        "    when valid(xs[1][2]) { return xs[-2][-2] }\n",
        "}\n",
        "fn thirds<const N: i64, const M: i64, const K: i64>(\n",
        "    xs: list<list<i64, N + 6 * M - 9 * K>, N>) -> i64 {\n",
        "    when valid(xs[1][2]) { return xs[-2][-2] }\n",
        "}\n",
        "fn parity<const N: i64, const M: i64, const K: i64>(\n",
        "    xs: list<list<i64, M + M + N>, K + K + N>) -> i64 {\n",
        "    when valid(xs[1][2]) { return xs[-2][-2] }\n",
        "}\n",
    ));
    assert_eq!(
        rejected.summary(),
        [
            "m.hgl:4:35 phase/payload.unguarded TIME-1",
            "m.hgl:8:35 phase/payload.unguarded TIME-1",
            "m.hgl:12:35 phase/payload.unguarded TIME-1",
        ],
        "{}",
        rejected.report
    );
}

/// EXPR-7, GEN-10, GEN-17, GEN-17a (#3191 item 1): on positional type packs,
/// `t[k]` on `tuple<...Ts>` agrees with `Ts[k]` (both variable-length and
/// fixed-count, including `requires` subtype/equality constraints), while a
/// pack keyed by name (`args: ...{Us}`) keeps positional tuple selection
/// distinct from keyed pack lookup `Us[k]`.
#[test]
fn tuple_positions_agree_with_positional_pack_members_and_reject_named_pack_confusion() {
    let accepted = module(concat!(
        "const ZERO: i64 = 0\n",
        "const ONE: i64 = 1\n",
        "const LAST: i64 = -1\n",
        "abstract struct Base { id: i64 }\n",
        "struct Child : Base {}\n",
        "const fn first<...Ts{1:*}>(t: tuple<...Ts>) -> Ts[ZERO] => t[0]\n",
        "const fn tail<...Ts{1:*}>(t: tuple<...Ts>) -> Ts[LAST] => t[-1]\n",
        "const fn tail_two<...Ts{2}>(t: tuple<...Ts>) -> Ts[LAST] => t[-1]\n",
        "const fn same_slot<...Ts{2}>(a: Ts[LAST]) -> Ts[ONE] => a\n",
        "const fn local_bind<...Ts{1:*}>(t: tuple<...Ts>) -> tuple<Ts[ZERO], Ts[LAST]> {\n",
        "    let head: Ts[ZERO] = t[0]\n",
        "    let end: Ts[LAST] = t[-1]\n",
        "    return (head, end)\n",
        "}\n",
        "const fn upcast_head<...Ts{1:*}>(t: tuple<...Ts>) -> Base\n",
        "    requires Ts[ZERO] is Base => t[0]\n",
        "const fn upcast_fixed_tail<...Ts{2}>(t: tuple<...Ts>) -> Base\n",
        "    requires Ts[LAST] is Base => t[1]\n",
        "const fn pick_equated<const K: i64, ...Ts{2}>(t: tuple<...Ts>) -> Ts[K]\n",
        "    requires K == -1 => t[-1]\n",
        "const fn tightened_one<...Ts{0:1}>(t: tuple<...Ts>) -> Ts[LAST]\n",
        "    requires any T in types(Ts) { T == str } => t[-1]\n",
        // GEN-10a, GEN-17a: the upper bound can come from an input.
        "const fn bounded_input<...Ts>(t: tuple<...Ts>, items: ...Ts{0:1}) -> Ts[LAST]\n",
        "    requires any T in types(Ts) { T == str } => t[-1]\n",
        // GEN-8: the same length applies inside explicit call arguments.
        "const fn keep<T>(x: T) -> T => x\n",
        "const fn bounded_call<...Ts{0:1}>(t: tuple<...Ts>) -> Ts[LAST]\n",
        "    requires any T in types(Ts) { T == str } => keep<Ts[LAST]>(t[-1])\n",
        "test ok {\n",
        "    assert first((7, \"a\")) == 7\n",
        "    assert tail((7, \"a\")) == \"a\"\n",
        "    assert tail_two((7, \"a\")) == \"a\"\n",
        "    assert same_slot<i64, str>(\"a\") == \"a\"\n",
        "    assert local_bind((7, \"a\")) == (7, \"a\")\n",
        "    assert upcast_head((Child(id: 3), \"a\")).id == 3\n",
        "    assert upcast_fixed_tail((\"a\", Child(id: 9))).id == 9\n",
        "    assert pick_equated<-1, i64, str>((7, \"a\")) == \"a\"\n",
        "    assert tightened_one((\"only\",)) == \"only\"\n",
        "    assert bounded_input((\"only\",), \"item\") == \"only\"\n",
        "    assert bounded_call((\"only\",)) == \"only\"\n",
        "}\n",
    ));
    assert!(accepted.summary().is_empty(), "{}", accepted.report);

    let rejected = module(concat!(
        "const ZERO: i64 = 0\n",
        "const LAST: i64 = -1\n",
        "const fn bad_named_zero<...Us{2}>(x: tuple<...Us>, args: ...{Us}) -> Us[ZERO] => x[0]\n",
        "const fn bad_named_last<...Us{2}>(x: tuple<...Us>, args: ...{Us}) -> Us[LAST] => x[-1]\n",
    ));
    assert_eq!(
        rejected.summary(),
        [
            "m.hgl:4:82 type/type.mismatch EXPR-5",
            "m.hgl:5:82 type/type.mismatch EXPR-5",
        ],
        "{}",
        rejected.report
    );
}

/// TIME-1, TIME-4, FN-19 (#3191 item 2): direct `valid(items[-1])`,
/// `all_valid(items[-1])`, and `modified(items[-1])` keep their relative
/// `FromEnd` selector instead of degrading to a wildcard `DeferredPackGuard`.
#[test]
fn direct_negative_pack_entry_guards_do_not_admit_unrelated_entries() {
    let accepted = module(concat!(
        "const fn one<T>(x: T) -> i64 => 1\n",
        "fn homo_match(items: ...i64{2}) -> i64 {\n",
        "    when valid(items[-1]) && valid([]) {\n",
        "        return items[1] + items[-1]\n",
        "    }\n",
        "}\n",
        "fn homo_child_match(items: ...list<i64, 2>{2}) -> i64 {\n",
        "    when all_valid(items[-1]) && valid([]) {\n",
        "        return items[1][0]\n",
        "    }\n",
        "}\n",
        "fn header_order_ok(items: ...i64{2}) -> i64 {\n",
        "    when items[-1] > 0 && valid(items[-1]) && valid([]) {\n",
        "        return items[1]\n",
        "    }\n",
        "}\n",
        "fn hetero_one<...Ts>(items: ...Ts) -> i64 {\n",
        "    when valid(items[-1]) && valid([]) {\n",
        "        return one(items[0])\n",
        "    }\n",
        "}\n",
        "fn call_one(a: i64) -> i64 => hetero_one(a)\n",
    ));
    assert!(accepted.summary().is_empty(), "{}", accepted.report);

    let rejected = module(concat!(
        "const fn one<T>(x: T) -> i64 => 1\n",
        "fn homo_reversed_two(items: ...i64{2}) -> i64 {\n",
        "    when valid(items[-1]) && valid([]) {\n",
        "        return items[0]\n",
        "    }\n",
        "}\n",
        "fn homo_child_reversed(items: ...list<i64>{2}) -> i64 {\n",
        "    when all_valid(items[-1]) && valid([]) {\n",
        "        return items[0][0]\n",
        "    }\n",
        "}\n",
        "fn homo_modified_reversed(items: ...i64{2}) -> i64 {\n",
        "    when modified(items[-1]) && valid([]) {\n",
        "        return items[0]\n",
        "    }\n",
        "}\n",
        "fn header_order_bad(items: ...i64{2}) -> i64 {\n",
        "    when items[0] > 0 && valid(items[-1]) && valid([]) {\n",
        "        return items[-1]\n",
        "    }\n",
        "}\n",
        "fn braced_neg_guard<...As>(args: ...{As}) -> i64 {\n",
        "    when valid(args[-1]) && valid([]) {\n",
        "        return one(args[\"a\"])\n",
        "    }\n",
        "}\n",
        "fn hetero_two<...Ts>(items: ...Ts) -> i64 {\n",
        "    when valid(items[-1]) && valid([]) {\n",
        "        return one(items[0])\n",
        "    }\n",
        "}\n",
        "fn call_two(a: i64, b: i64) -> i64 => hetero_two(a, b)\n",
    ));
    assert_eq!(
        rejected.summary(),
        [
            "m.hgl:5:16 phase/payload.unguarded TIME-4",
            "m.hgl:10:16 phase/payload.unguarded TIME-1",
            "m.hgl:15:16 phase/payload.unguarded TIME-4",
            "m.hgl:19:10 phase/payload.unguarded TIME-4",
            "m.hgl:25:20 phase/payload.unguarded TIME-4",
            "m.hgl:33:39 phase/payload.unguarded TIME-4",
        ],
        "{}",
        rejected.report
    );
}

/// GEN-10, GEN-17a, TYPE-1, TYPE-12, TYPE-16, TYPE-18, SVC-41 (#3191 item 3):
/// generic struct positional type-pack projections `Ts[key]` resolve negative
/// keys from the end across field access, construction, key stability, delta
/// storage, ordinary-type checks, and channel checks.
#[test]
fn generic_struct_positional_type_packs_resolve_negative_keys() {
    let accepted = module(concat!(
        "struct Pick<const key: i64, ...Ts{1:*}> {\n",
        "    value: Ts[key]\n",
        "}\n",
        "const fn read_last(p: Pick<-1, i64, str>) -> str => p.value\n",
        "const fn read_penult(p: Pick<-2, i64, str>) -> i64 => p.value\n",
        "const fn stable_set() -> i64 {\n",
        "    let s: set<Pick<-1, f64, i64>> = {Pick<-1, f64, i64>(value: 7),}\n",
        "    return len(s)\n",
        "}\n",
        "fn ok_delta(d: delta<Pick<-1, Type, i64>>) -> i64 => 0\n",
        "test ok {\n",
        "    assert read_last(Pick<-1, i64, str>(value: \"hi\")) == \"hi\"\n",
        "    assert read_penult(Pick<-2, i64, str>(value: 42)) == 42\n",
        "    assert stable_set() == 1\n",
        "}\n",
    ));
    assert!(accepted.summary().is_empty(), "{}", accepted.report);

    let rejected = module(concat!(
        "struct Pick<const key: i64, ...Ts{1:*}> {\n",
        "    value: Ts[key]\n",
        "}\n",
        "const fn float_in_set() -> i64 {\n",
        "    let s: set<Pick<-1, i64, f64>> = {,}\n",
        "    return 0\n",
        "}\n",
        "fn type_in_delta(d: delta<Pick<-1, i64, Type>>) -> i64 => 0\n",
        "const fn window_in_const(const p: Pick<-1, i64, rolling_window<f64, 3>>) -> i64 => 0\n",
        "export channel window_in_channel(p: Pick<-1, i64, rolling_window<f64, 3>>)\n",
        "const fn wrong_type(p: Pick<-1, i64, str>) -> i64 => p.value\n",
    ));
    assert_eq!(
        rejected.summary(),
        [
            "m.hgl:6:16 type/key.unstable TYPE-1",
            "m.hgl:9:21 shape/delta.unsupported_shape TYPE-16",
            "m.hgl:10:35 type/type.not_ordinary FN-1",
            "m.hgl:11:37 local:type/channel.type SVC-41",
            "m.hgl:12:54 type/type.mismatch EXPR-5",
        ],
        "{}",
        rejected.report
    );
}
