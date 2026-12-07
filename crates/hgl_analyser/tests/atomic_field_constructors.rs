//! Constructors, keyed literals and field reads for composite `atomic<...>`
//! struct fields (TYPE-4, TYPE-5, TYPE-6, TYPE-9, EXPR-5, FN-3).
//!
//! A finding is written `file:line:column category/code rule`.

mod common;

use common::module;

const NONE: [&str; 0] = [];

const FIXTURE: &str = concat!(
    "struct Node {\n",
    "    value: i64\n",
    "    next: atomic<Node?> = null\n",
    "}\n",
    "struct Tree {\n",
    "    children: atomic<list<Tree>> = []\n",
    "}\n",
    "struct Lines {\n",
    "    lines: atomic<list<i64>>\n",
    "}\n",
    "struct Opt {\n",
    "    lines: atomic<list<i64>?>\n",
    "}\n",
);

/// TYPE-4, TYPE-5, TYPE-6, TYPE-9: a constructor and its keyed literal take
/// an ordinary value of `V` for a field of `atomic<V>` (and `null` for
/// `atomic<W?>` or `atomic<V>?`), and reading the field on an ordinary value
/// reads that payload.
#[test]
fn constructors_and_keyed_literals_take_ordinary_values_for_atomic_fields() {
    let checked = module(&format!(
        "{FIXTURE}\
struct MaybeLines {{
    lines: atomic<list<i64>>? = null
}}
const fn n1() -> Node => Node(value: 1, next: null)
const fn n2() -> Node => Node(value: 1, next: Node(value: 2))
const fn t1() -> Tree => Tree(children: [Tree()])
const fn l1() -> Lines => Lines(lines: [1, 2])
const fn o1() -> Opt => Opt(lines: [1, 2])
const fn o2() -> Opt => Opt(lines: null)
const fn o4(given: list<i64>?) -> Opt => Opt(lines: given)
const fn m1() -> MaybeLines => MaybeLines(lines: [1, 2])
const fn m2() -> MaybeLines => MaybeLines(lines: null)

const fn kn1() -> Node => {{value: 1, next: null}}
const fn kn2() -> Node => {{value: 1, next: {{value: 2}}}}
const fn kt1() -> Tree => {{children: [{{children: []}}]}}
const fn kl1() -> Lines => {{lines: [1, 2]}}
const fn ko1() -> Opt => {{lines: [1, 2]}}
const fn ko2() -> Opt => {{lines: null}}

const fn read_n2_next_val() -> i64 => n2().next.value
const fn read_n1_next_null() -> bool => n1().next == null
const fn read_t1_children() -> list<Tree> => t1().children
const fn read_l1_lines() -> list<i64> => l1().lines
const fn read_o1_lines() -> list<i64>? => o1().lines
const fn read_o1_eq() -> bool => o1().lines == [1, 2]
const fn read_o2_null() -> bool => o2().lines == null
const fn read_m1_lines() -> list<i64>? => m1().lines
const fn read_m2_null() -> bool => m2().lines == null

test value_reads {{
    assert n2().next.value == 2
    assert n1().next == null
    assert l1().lines == [1, 2]
    assert o1().lines == [1, 2]
    assert o2().lines == null
    assert o4([3, 4]).lines == [3, 4]
    assert o4(null).lines == null
    assert kn2().next.value == 2
    assert kl1().lines == [1, 2]
    assert ko1().lines == [1, 2]
    assert ko2().lines == null
}}
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TYPE-5, TYPE-9, FN-3: in a graph, an ordinary value given to a composite
/// `atomic<...>` field (including constant `null` for `atomic<T?>`) is
/// accepted, as is an `atomic<...>` connection of that field's type.
#[test]
fn graph_constructors_accept_ordinary_values_and_atomic_connections() {
    let checked = module(&format!(
        "{FIXTURE}\
struct Box<T> {{
    items: atomic<T>
}}
struct OptBox<T> {{
    items: atomic<T?>
}}
fn g_n1(v: i64) -> Node => Node(value: v, next: null)
fn g_n2(v: i64) -> Node => Node(value: v, next: Node(value: 2))
fn g_kn2(v: i64) -> Node => {{value: v, next: {{value: 2}}}}
fn g_t1() -> Tree => Tree(children: [Tree()])
fn g_l1() -> Lines => Lines(lines: [1, 2])
fn g_o1() -> Opt => Opt(lines: [1, 2])
fn g_o2() -> Opt => Opt(lines: null)
fn g_o4(const given: list<i64>?) -> Opt => Opt(lines: given)
fn g_atomic_conn(xs: atomic<list<i64>>) -> Lines => Lines(lines: xs)
fn g_atomic_opt_conn(xs: atomic<list<i64>?>) -> Opt => Opt(lines: xs)
fn g_atomic_if(c: bool, a: atomic<list<i64>>, b: atomic<list<i64>>) -> Lines =>
    Lines(lines: if c {{ a }} else {{ b }})
fn g_const_if(const c: bool) -> Opt =>
    Opt(lines: if c {{ [1, 2] }} else {{ null }})
fn g_box_val() -> Box<list<i64>> => Box(items: [1, 2])
fn g_opt_box_val() -> OptBox<list<i64>> => OptBox(items: [1, 2])
fn g_opt_box_null() -> OptBox<list<i64>> => OptBox<list<i64>>(items: null)
fn g_box_conn(xs: atomic<list<i64>>) -> Box<list<i64>> => Box(items: xs)
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// EXPR-5: a structural connection given to an `atomic<...>` field in a graph
/// rejects with `type.mismatch`: an expected type cannot erase
/// structural/atomic boundaries.
#[test]
fn graph_constructors_reject_structural_connections_for_atomic_fields() {
    let checked = module(&format!(
        "{FIXTURE}\
struct Box<T> {{
    items: atomic<T>
}}
fn conn_list(xs: list<i64>) -> Lines => Lines(lines: xs)
fn conn_opt_list(xs: list<i64>?) -> Opt => Opt(lines: xs)
fn conn_elem_list(x: i64) -> Lines => Lines(lines: [x])
fn conn_node(n: Node) -> Node => Node(value: 1, next: n)
fn keyed_conn_list(xs: list<i64>) -> Lines => {{lines: xs}}
fn generic_conn_list(xs: list<i64>) -> Box<list<i64>> => Box<list<i64>>(items: xs)
fn erase_field_read(opt: Opt) -> list<i64>? => opt.lines
"
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:18:54 type/type.mismatch EXPR-5",
            "m.hgl:19:55 type/type.mismatch EXPR-5",
            "m.hgl:20:52 type/type.mismatch EXPR-5",
            "m.hgl:21:55 type/type.mismatch EXPR-5",
            "m.hgl:22:55 type/type.mismatch EXPR-5",
            "m.hgl:23:80 type/type.mismatch EXPR-5",
            "m.hgl:24:48 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-4, TYPE-5, TYPE-14: `null` given to a non-optional `atomic<Node>` or
/// `atomic<list<i64>>` field rejects in named constructors, keyed literals and
/// graphs.
#[test]
fn null_for_non_optional_atomic_field_rejects() {
    let checked = module(&format!(
        "{FIXTURE}\
struct Required {{
    next: atomic<Node>
}}
const fn null_required() -> Required => Required(next: null)
const fn null_lines() -> Lines => Lines(lines: null)
const fn keyed_null_required() -> Required => {{next: null}}
fn graph_null_required() -> Required => Required(next: null)
"
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:18:56 type/type.mismatch TYPE-14",
            "m.hgl:19:48 type/type.mismatch TYPE-14",
            "m.hgl:20:54 type/type.mismatch TYPE-14",
            "m.hgl:21:56 type/type.mismatch TYPE-14",
        ],
        "{}",
        checked.report
    );
}

/// TIME-1, TIME-4, TIME-9, TYPE-9, TYPE-16: in a node hook, reading an
/// `atomic<...>` child field of a temporal input keeps child admission,
/// endpoint naming (`all_valid` rejects it as atomic), and `delta_value`
/// typing intact, while unwrapping the payload when read as a value.
#[test]
fn hook_reads_and_endpoint_ops_on_atomic_fields_keep_their_boundaries() {
    let checked = module(&format!(
        "{FIXTURE}\
fn ok_opt(opt: Opt) -> bool {{
    when valid(opt.lines) {{
        return opt.lines == null
    }}
}}
fn ok_lines(l: Lines) -> i64 {{
    when valid(l.lines) {{
        return l.lines[0]
    }}
}}
fn ok_delta_lines(l: Lines) -> list<i64> {{
    when valid(l.lines) {{
        return delta_value(l.lines)
    }}
}}
fn ok_delta_opt(opt: Opt) -> delta<atomic<list<i64>?>> {{
    when valid(opt.lines) {{
        return delta_value(opt.lines)
    }}
}}
fn unguarded(opt: Opt) -> bool {{
    when valid([]) {{
        return opt.lines == null
    }}
}}
fn bad_all_valid_lines(l: Lines) -> bool {{
    when all_valid(l.lines) {{
        return true
    }}
}}
fn bad_all_valid_opt(opt: Opt) -> bool {{
    when all_valid(opt.lines) {{
        return true
    }}
}}
"
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:37:16 phase/payload.unguarded TIME-1",
            "m.hgl:41:20 phase/endpoint.argument TIME-9",
            "m.hgl:46:20 phase/endpoint.argument TIME-9",
        ],
        "{}",
        checked.report
    );
}
