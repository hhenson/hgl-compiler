//! The analyser against the rules on a child of a type with children
//! (TIME-1, TIME-4, TIME-9, END-8, ERR-14), trace cells written whole or
//! as a delta (TST-5), and the list's delta (TYPE-16). Each test cites
//! its rule.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{Checked, body, check};
use hgl_analyser::hir::{
    AnonymousFunction, BinaryOperator, Body, Callee, EndpointOperation, Expr, ExprKind, Stmt,
    walk_statements,
};

/// No lines.
const NONE: [&str; 0] = [];

/// A core that declares the endpoint operations as TIME-9 has core
/// declare them, with the operators the tests' symbols need.
const CORE: &str = concat!(
    "module core\n",
    "export native const fn valid<T>(input: endpoint<T>) -> bool\n",
    "export native const fn all_valid<T>(input: endpoint<T>) -> bool\n",
    "export native const fn modified<T>(input: endpoint<T>) -> bool\n",
    "export native const fn delta_value<T>(input: endpoint<T>) -> T\n",
    "export native const fn last_modified<T>(input: endpoint<T>) -> datetime?\n",
    "export native const fn is_active<T>(input: endpoint<T>) -> bool\n",
    "export operator add_<L, R, O>(lhs: L, rhs: R) -> O\n",
    "native impl const fn add_(lhs: i64, rhs: i64) -> i64\n",
    "export operator neg_<T, O>(value: T) -> O\n",
    "native impl const fn neg_(value: i64) -> i64\n",
);

/// Checks the core above with one file, `m.hgl`, of module `m`. The
/// `module` line is added, so the text given starts on line 2.
fn module(text: &str) -> Checked {
    check(&[("core.hgl", CORE), ("m.hgl", &format!("module m\n{text}"))])
}

/// The value the first `return` of `name`'s first hook gives.
fn returned<'a>(checked: &'a Checked, name: &str) -> &'a Expr {
    hook_returned(body(checked, name), name)
}

/// [`returned`], of the one instance the program makes of `name`.
fn instance_returned(checked: &Checked, name: &str) -> Expr {
    common::monomorphise(&checked.program);
    let program = &checked.program;
    let module = program.module_index("m").expect("module m exists");
    let declaration = program.modules[module]
        .declarations
        .iter()
        .position(|declaration| declaration.name == name)
        .expect("the declaration exists");
    let made = program
        .instances()
        .of_declaration((module, declaration))
        .to_vec();
    let [made] = made[..] else {
        panic!("`{name}` has one instance");
    };
    hook_returned(program.instance(made).body(), name).clone()
}

/// The value the first `return` of the first hook of `body` gives, `name`'s.
fn hook_returned<'a>(body: &'a Body, name: &str) -> &'a Expr {
    let Some(Stmt::Hook { body, .. }) = body
        .statements
        .iter()
        .find(|statement| matches!(statement, Stmt::Hook { .. }))
    else {
        panic!("`{name}` has a hook");
    };
    body.iter()
        .find_map(|statement| match statement {
            Stmt::Return {
                value: Some(value), ..
            } => Some(value),
            _ => None,
        })
        .expect("the hook returns a value")
}

/// TIME-1: "In a hook, a read of a child's value, or of its
/// `delta_value`, requires that child's admission: `all_valid(parts)`
/// admits every child, `valid(parts[1])` or `valid(quote.bid)` that
/// one, and `valid(parts)` none (TIME-4). Where the read names its child
/// when the program is compiled, at a constant index or a field, one
/// that is not admitted rejects (`payload.unguarded`)." Core's two
/// rejection cases, and the language's `ask_or_zero` without its `if`.
#[test]
fn a_child_named_when_compiled_is_read_where_it_is_admitted() {
    let checked = module(concat!(
        "struct Quote { bid: i64\n ask: i64 }\n",
        "fn second(pair: list<i64, 2>) -> i64 {\n",
        "    when { return pair[1] }\n",
        "}\n",
        "fn bid(quote: Quote) -> i64 {\n",
        "    when { return quote.bid }\n",
        "}\n",
        "fn guarded(pair: list<i64, 2>, quote: Quote) -> i64 {\n",
        "    when {\n",
        "        if valid(pair[1]) && valid(quote.ask) { return pair[1] + quote.ask }\n",
        "        if valid(pair) { return pair[0] }\n",
        "        return 0\n",
        "    }\n",
        "}\n",
        "fn admitted(pair: list<i64, 2>) -> i64 {\n",
        "    when all_valid(pair) { return pair[0] + pair[1] }\n",
        "}\n",
        "fn changed(pair: list<i64, 2>) -> i64 {\n",
        "    when { return delta_value(pair[1]) }\n",
        "}\n",
        "fn keyed(book: dict<str, i64>) -> i64 {\n",
        "    when { return book[\"bid\"] }\n",
        "}\n",
        "fn ended(pair: list<i64, 2>) -> i64 {\n",
        "    inject out\n",
        "    when { return 1 }\n",
        "    stop { if valid(pair[0]) { let last = pair[0] } }\n",
        "}\n",
        "fn nested(grid: list<list<i64, 2>, 2>) -> i64 {\n",
        "    when all_valid(grid) { return grid[0][1] }\n",
        "}\n",
        "fn deeper(grid: list<list<i64, 2>, 2>) -> i64 {\n",
        "    when all_valid(grid[0]) { return grid[0][1] }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:19 phase/payload.unguarded TIME-1",
            "m.hgl:8:19 phase/payload.unguarded TIME-1",
            // `valid(pair)` admits no child.
            "m.hgl:13:33 phase/payload.unguarded TIME-1",
            "m.hgl:21:31 phase/payload.unguarded TIME-1",
            "m.hgl:24:19 phase/payload.unguarded TIME-1",
            // `all_valid(grid)` is one level deep.
            "m.hgl:32:35 phase/payload.unguarded TIME-1",
        ]
    );
}

/// CTRL-16, TIME-1: each field pass gives the child read the selected
/// block as its key. Both children are admitted.
#[test]
fn child_index_keeps_the_selected_block() {
    let checked = module(concat!(
        "struct Pair { a: i64 = 0\n b: i64 = 1 }\n",
        "fn pick(xs: list<i64, 2>) -> i64 {\n",
        "    when valid(xs[0]) && valid(xs[1]) {\n",
        "        let s = Pair()\n",
        "        for name in s {\n",
        "            let entry = xs[if name == \"a\" { 0 } else { 1 }]\n",
        "        }\n",
        "        return 0\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TYPE-12, TIME-9: even in an invalid dictionary type, the endpoint
/// argument is checked at the whole key, including its parentheses.
#[test]
fn child_index_keeps_the_grouped_endpoint_argument() {
    let checked = module(concat!(
        "fn bad(d: dict<endpoint<i64>, i64>) -> i64 {\n",
        "    when all_valid(d) {\n",
        "        return d[(0)]\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:16 type/endpoint.position TYPE-12",
            "m.hgl:4:18 phase/endpoint.argument TIME-9",
        ]
    );
}

/// TIME-1: "Elsewhere, `parts[i]`, it is checked when it runs". ERR-14:
/// "Where the place expects `result<T, error>`, T the child's type, it
/// gives `ok` of the child's value, or, for a child that is not valid,
/// `err`". EXPR-5: the place contextualizes "a child of a type with
/// children read where that is checked when it runs". The language's `at`
/// and `checked_at`.
#[test]
fn a_child_known_when_it_runs_is_checked_then() {
    let checked = module(concat!(
        "fn at(parts: list<i64, 2>, slot: i64) -> i64 {\n",
        "    when { return parts[slot] }\n",
        "}\n",
        "fn checked_at(parts: list<i64, 2>, slot: i64) -> result<i64, error> {\n",
        "    when { return parts[slot] }\n",
        "}\n",
        "fn constant(parts: list<i64, 2>) -> result<i64, error> {\n",
        "    when all_valid(parts) { return parts[0] }\n",
        "}\n",
        "fn nullable_result(parts: list<i64, 2>, slot: i64) -> result<i64, error>? {\n",
        "    when { return parts[slot] }\n",
        "}\n",
    ));
    // A child read at a constant index is no read checked when it runs,
    // and its place does not make it a result.
    assert_eq!(checked.summary(), ["m.hgl:9:36 type/type.mismatch EXPR-5"]);
    let at = returned(&checked, "at");
    assert!(
        matches!(at.kind, ExprKind::CheckedChild { result: false, .. }),
        "{at:?}"
    );
    assert_eq!(at.ty.to_string(), "i64");
    let checked_at = returned(&checked, "checked_at");
    assert!(
        matches!(checked_at.kind, ExprKind::CheckedChild { result: true, .. }),
        "{checked_at:?}"
    );
    assert_eq!(checked_at.ty.to_string(), "result<i64, error>");
    // ERR-14, ERR-15 (#2294): the outer nullable holds the checked result.
    let nullable_result = returned(&checked, "nullable_result");
    assert!(matches!(
        nullable_result.kind,
        ExprKind::CheckedChild { result: true, .. }
    ));
    assert_eq!(nullable_result.ty.to_string(), "result<i64, error>");
}

/// ERR-14 (#2258): `all_valid` of a dictionary or an unsized list does not
/// show that it holds a constant key or position, so that read is checked
/// when it runs. Its own `valid` does, and nothing admits it unguarded.
#[test]
fn a_constant_child_that_may_be_absent_is_checked_when_it_runs() {
    let checked = module(concat!(
        "fn entry(d: dict<str, i64>) -> i64 {\n",
        "    when all_valid(d) { return d[\"a\"] }\n",
        "}\n",
        "fn position(xs: list<i64>) -> result<i64, error> {\n",
        "    when all_valid(xs) { return xs[3] }\n",
        "}\n",
        "fn guarded(d: dict<str, i64>) -> i64 {\n",
        "    when valid(d[\"a\"]) { return d[\"a\"] }\n",
        "}\n",
        "fn unguarded(d: dict<str, i64>) -> i64? {\n",
        "    when valid(d) { return d[\"a\"] }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:12:28 phase/payload.unguarded TIME-1"]
    );
    let kind = |name| &returned(&checked, name).kind;
    assert!(matches!(
        kind("entry"),
        ExprKind::CheckedChild { result: false, .. }
    ));
    assert!(matches!(
        kind("position"),
        ExprKind::CheckedChild { result: true, .. }
    ));
    assert!(matches!(kind("guarded"), ExprKind::Index { .. }));
}

/// TIME-9 (#2608): `all_valid` admits every child, one at an index known when
/// the program runs among them. A `when` alone and a guard of another child
/// admit none, and the read says which it is.
#[test]
fn a_checked_child_says_whether_all_valid_admits_it() {
    let checked = module(concat!(
        "struct Book { tags: list<i64?, 2> }\n",
        "fn admitted(xs: list<i64?, 2>, i: i64) -> i64? {\n",
        "    when all_valid(xs) && valid(i) { return xs[i] }\n",
        "}\n",
        "fn nested(b: Book, i: i64) -> i64? {\n",
        "    when all_valid(b.tags) && valid(i) { return b.tags[i] }\n",
        "}\n",
        "fn plain(xs: list<i64?, 2>, i: i64) -> i64? {\n",
        "    when { return xs[i] }\n",
        "}\n",
        "fn sibling(xs: list<i64?, 2>, i: i64) -> i64? {\n",
        "    when valid(xs[0]) && valid(i) { return xs[i] }\n",
        "}\n",
        "fn below(xs: list<list<i64?, 2>, 2>, i: i64) -> i64? {\n",
        "    when all_valid(xs) && valid(i) { return xs[i][i] }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let says = |name| {
        let ExprKind::CheckedChild { admitted, .. } = returned(&checked, name).kind else {
            panic!("`{name}` returns a checked child");
        };
        admitted
    };
    assert!(says("admitted"));
    assert!(says("nested"));
    assert!(!says("plain"));
    assert!(!says("sibling"));
    // `all_valid(xs)` is one level deep.
    assert!(!says("below"));
}

/// FN-14, TIME-1 (#2423): a direct call is given a child that the hook has
/// shown to be there. One that may be absent is read in the body, checked.
#[test]
fn a_direct_call_is_given_only_a_child_that_is_there() {
    let checked = module(concat!(
        "fn entry(d: dict<str, i64>) -> i64 {\n",
        "    when all_valid(d) { return (fn() -> i64 { return d[\"a\"] })() }\n",
        "}\n",
        "fn guarded(d: dict<str, i64>) -> i64 {\n",
        "    when valid(d[\"a\"]) { return (fn() -> i64 { return d[\"a\"] })() }\n",
        "}\n",
        "fn fixed(xs: list<i64, 2>) -> i64 {\n",
        "    when all_valid(xs) { return (fn() -> i64 { return xs[0] })() }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    // The number of children the call is given, and whether its body checks
    // the one it reads.
    let call = |name| {
        let ExprKind::Call {
            callee: Callee::Anonymous(function),
            arguments,
            ..
        } = &returned(&checked, name).kind
        else {
            panic!("`{name}` returns a direct call");
        };
        let [
            Stmt::Return {
                value: Some(value), ..
            },
        ] = function.body.statements.as_slice()
        else {
            panic!("the function in `{name}` returns a value");
        };
        let checks = matches!(value.kind, ExprKind::CheckedChild { .. });
        (arguments.len(), checks)
    };
    assert_eq!(call("entry"), (0, true));
    assert_eq!(call("guarded"), (1, false));
    assert_eq!(call("fixed"), (1, false));
}

/// FN-14, ERR-14 (#2403): a helper that reads a list whole into a `T?`
/// place needs the endpoint its caller has. One that reads it as a T takes
/// its value.
#[test]
fn a_whole_read_checked_in_a_helper_captures_the_endpoint() {
    let checked = module(concat!(
        "fn checked(v: list<i64>) -> list<i64>? {\n",
        "    when { return (fn() -> list<i64>? { return v })() }\n",
        "}\n",
        "fn plain(v: list<i64>) -> list<i64> {\n",
        "    when { return (fn() -> list<i64> { return v })() }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let captured = |name| {
        let ExprKind::Call {
            callee: Callee::Anonymous(function),
            ..
        } = &returned(&checked, name).kind
        else {
            panic!("`{name}` returns a direct call");
        };
        function.capture_type(0).to_string()
    };
    assert_eq!(captured("checked"), "endpoint<list<i64>>");
    assert_eq!(captured("plain"), "list<i64>");
}

/// FN-14, TIME-9 (#3078): a function that asks about a child of an input, or
/// about an entry of a pack, captures the endpoint it asks. TIME-3: `valid` of
/// several holds where each one is valid, `modified` where one is modified.
#[test]
fn an_operation_on_a_child_or_an_entry_in_a_helper_captures_the_endpoint() {
    let checked = module(concat!(
        "fn child(q: list<i64, 2>) -> bool {\n",
        "    when valid([]) { return (fn() -> bool => valid(q[0]))() }\n",
        "}\n",
        "fn nested(q: list<i64, 2>) -> bool {\n",
        "    when valid([]) { return (fn() -> bool => (fn() -> bool => valid(q[0]))())() }\n",
        "}\n",
        "fn every(a: i64, xs: ...i64) -> bool {\n",
        "    when valid([]) { return (fn() -> bool => valid(a, xs[0]))() }\n",
        "}\n",
        "fn some(a: i64, xs: ...i64) -> bool {\n",
        "    when valid([]) { return (fn() -> bool => modified(xs[0], a))() }\n",
        "}\n",
        "fn wired(a: i64, b: i64) -> bool {\n",
        "    let first = every(a, b)\n",
        "    return some(a, b)\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let function = |value: &Expr| match &value.kind {
        ExprKind::Call {
            callee: Callee::Anonymous(function),
            ..
        } => function.clone(),
        other => panic!("a direct call, not {other:?}"),
    };
    let captured = |function: &AnonymousFunction| {
        (0..function.captures.len())
            .map(|index| function.capture_type(index).to_string())
            .collect::<Vec<_>>()
    };
    for name in ["child", "nested"] {
        let called = function(returned(&checked, name));
        assert_eq!(captured(&called), ["endpoint<list<i64, 2>>"], "{name}");
    }
    for (name, joined) in [("every", BinaryOperator::And), ("some", BinaryOperator::Or)] {
        let called = function(&instance_returned(&checked, name));
        assert_eq!(captured(&called), ["endpoint<i64>"; 2], "{name}");
        let [
            Stmt::Return {
                value: Some(value), ..
            },
        ] = called.body.statements.as_slice()
        else {
            panic!("`{name}` returns one value: {:?}", called.body.statements);
        };
        let ExprKind::Binary {
            operator,
            left,
            right,
            ..
        } = &value.kind
        else {
            panic!("`{name}` asks each endpoint: {value:?}");
        };
        assert_eq!(*operator, joined, "{name}");
        for asked in [left, right] {
            let ExprKind::ChildEndpoint { child, .. } = &asked.kind else {
                panic!("`{name}` asks an endpoint: {asked:?}");
            };
            assert!(matches!(child.kind, ExprKind::BoundChild(_)), "{child:?}");
        }
    }
}

/// ERR-14: an inferred `let` takes the endpoint and its uses are read
/// separately. The index in the initializer is evaluated once. Even
/// when it is reassigned, every use names the local's selected child.
#[test]
fn an_inferred_let_holds_a_child_until_its_use() {
    let checked = module(
        "fn probe(parts: list<i64, 2>, slot: i64) -> i64? {
    when {
        var index = slot
        let entry = (parts[index])
        index = 0
        let seen = valid(entry)
        let plain: i64 = entry
        let checked: result<i64, error> = entry
        return entry
    }
}",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let Some(Stmt::Hook { body: hook, .. }) = body(&checked, "probe")
        .statements
        .iter()
        .find(|statement| matches!(statement, Stmt::Hook { .. }))
    else {
        panic!("the node has a hook");
    };
    let [
        Stmt::Declare { local: index, .. },
        Stmt::Declare {
            local: entry,
            value: Some(binding),
        },
        Stmt::Assign { local: changed, .. },
        Stmt::Declare {
            value: Some(seen), ..
        },
        Stmt::Declare {
            value: Some(plain), ..
        },
        Stmt::Declare {
            value: Some(fallible),
            ..
        },
        Stmt::Return {
            value: Some(optional),
            ..
        },
    ] = hook.as_slice()
    else {
        panic!("the hook declares and uses its endpoint local: {hook:?}");
    };
    assert_eq!(changed, index);
    let ExprKind::ChildEndpointOf(child) = &binding.kind else {
        panic!("the initializer holds an endpoint");
    };
    assert!(matches!(&child.kind, ExprKind::Index { index: read, .. }
        if read.kind == ExprKind::Local(*index)));
    assert!(
        matches!(&seen.kind, ExprKind::ChildEndpoint { operation: EndpointOperation::Valid, child }
        if child.kind == ExprKind::BoundChild(*entry))
    );
    let ExprKind::OrNull {
        result: nullable, ..
    } = &optional.kind
    else {
        panic!("the nullable use discards the error");
    };
    for (use_, result) in [(plain, false), (fallible, true), (nullable.as_ref(), true)] {
        assert!(
            matches!(&use_.kind, ExprKind::CheckedChild { read, result: checked, .. }
            if read.kind == ExprKind::BoundChild(*entry) && *checked == result)
        );
        assert!(use_.at.span.start > binding.at.span.end);
    }
}

/// FN-19, TIME-1, ERR-14: a pack entry written as a bare positional
/// argument is the checked whole read that the same entry in parentheses is
/// (#1617).
#[test]
fn packed_whole_read_keeps_the_argument_site() {
    for entry in ["parts[0]", "(parts[0])"] {
        let checked = module(&format!(
            "const fn examine(x: result<list<i64>, error>) -> i64 => 0\n\
             fn guarded(parts: ...list<i64>) -> i64 {{\n    when all_valid(parts[0]) {{ return examine({entry}) }}\n}}\n"
        ));
        assert_eq!(checked.summary(), NONE, "{}", checked.report);
    }
}

/// ERR-3, ERR-14 and TIME-1. A tag proof belongs to the bound child
/// named in the guard. Its payload still reads the selected endpoint.
#[test]
fn a_bound_result_child_requires_its_own_tag_proof_and_validity() {
    let checked = module(
        "fn guarded_success(parts: list<result<i64, error>, 2>) -> i64 {
    when all_valid(parts) {
        let entry = parts[0]
        if is_ok(entry) { return entry.value }
        return 0
    }
}

fn guarded_error(parts: list<result<i64, error>, 2>) -> str {
    when {
        let entry = parts[0]
        if valid(entry) && is_err(entry) { return entry.error.message }
        return \"none\"
    }
}

fn unguarded(parts: list<result<i64, error>, 2>) -> i64 {
    when all_valid(parts) {
        let entry = parts[0]
        return entry.value
    }
}

fn different_binding(parts: list<result<i64, error>, 2>) -> i64 {
    when all_valid(parts) {
        let original = parts[0]
        let entry = parts[0]
        if is_ok(original) { return entry.value }
        return 0
    }
}

fn unchecked_tag(parts: list<result<i64, error>, 2>) -> bool {
    when {
        let entry = parts[0]
        return is_ok(entry)
    }
}",
    );
    for (name, expected_success) in [("guarded_success", true), ("guarded_error", false)] {
        let node = body(&checked, name);
        let entry = node
            .locals
            .iter()
            .position(|local| local.name == "entry")
            .expect("the hook binds the selected endpoint");
        assert_eq!(
            node.locals[entry].ty.to_string(),
            "endpoint<result<i64, error>>"
        );
        let mut reads = 0;
        walk_statements(&node.statements, &mut |value| {
            if let ExprKind::Payload { success, result } = &value.kind {
                assert_eq!(*success, expected_success);
                assert_eq!(result.kind, ExprKind::BoundChild(entry));
                reads += 1;
            }
        });
        assert_eq!(reads, 1);
    }
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:21:22 type/result.required_variant ERR-3",
            "m.hgl:29:43 type/result.required_variant ERR-3",
            "m.hgl:37:22 phase/payload.unguarded TIME-1",
        ],
        "{}",
        checked.report
    );
}

/// ERR-14: an inferred `let` of a whole input "holds the endpoint", which is
/// read, asked or designated (FN-16) where the name is used. A guard of
/// either name admits a read of either, and of a child through either.
#[test]
fn an_inferred_let_of_a_whole_input_holds_its_endpoint() {
    let checked = common::marked(&[
        ("core.hgl", CORE),
        (
            "m.hgl",
            r#"module m
struct Inner { low: i64
    high: i64 }
struct Outer { inner: Inner
    size: i64 }
fn guarded(a: i64) -> i64 {
    when valid([]) {
        let x = a
        if valid(x) { return x }
    }
}
fn guarded_input(a: i64) -> i64 {
    when valid([]) {
        let x = (a)
        let y = x
        if valid(a) { return y }
    }
}
fn asked(a: i64) -> bool {
    when valid([]) {
        let x = a
        return modified(x)
    }
}
fn designated(a: i64, b: i64, first: bool) -> ref i64 {
    when {
        let y = a
        if first { return y }
        return b
    }
}
fn whole(q: list<i64, 2>) -> list<i64, 2> {
    when valid([]) {
        let x = q
        if all_valid(x) { return x }
    }
}
fn whole_designated(q: list<i64, 2>) -> ref list<i64, 2> {
    when valid([]) {
        let x = q
        return x
    }
}
fn child_designated(q: list<i64, 2>) -> ref i64 {
    when valid([]) {
        let x = q
        return x[0]
    }
}
fn entry(d: dict<str, i64>) -> i64 {
    when {
        let w = d
        if valid(w["a"]) { return w["a"] + d["a"] }
    }
}
fn field(o: Outer) -> i64 {
    when all_valid(o.inner) {
        let w = o
        return w.inner.high
    }
}
fn in_function(a: i64) -> bool {
    when valid([]) {
        return (fn() {
            let x = a
            return valid(x)
        })()
    }
}
fn from_outside(a: i64) -> bool {
    when valid([]) {
        let x = a
        return (fn() => valid(x))()
    }
}
fn stopping(a: i64) -> i64 {
    when { return a }
    stop {
        let x = a
        if valid(x) { let y: i64 = x }
    }
}"#,
        ),
    ]);
    let endpoint = returned(&checked, "whole_designated");
    assert_eq!(endpoint.kind, ExprKind::EndpointOf(0));
}

/// ERR-14: a `let` that writes a type and a `var` read the input where they
/// stand, and hold no endpoint for a `ref` result (FN-16). TIME-1, TIME-4: a
/// use of a name that holds one needs the admission the input's own name
/// needs there. EXPR-3: that name is assigned no more than any `let`.
#[test]
fn a_use_of_a_held_input_is_admitted_as_the_input_is() {
    common::marked(&[
        ("core.hgl", CORE),
        (
            "m.hgl",
            r#"module m
struct Inner { low: i64
    high: i64 }
struct Outer { inner: Inner
    size: i64 }
fn typed(a: i64) -> i64 {
    when valid([]) {
        let x: i64 = a #! phase/payload.unguarded TIME-4
        if valid(a) { return x }
    }
}
fn mutable(a: i64) -> i64 {
    when valid([]) {
        var x = a #! phase/payload.unguarded TIME-4
        if valid(a) { return x }
    }
}
fn typed_result(a: i64) -> ref i64 {
    when {
        let x: i64 = a
        return x #! type/type.mismatch FN-16
    }
}
fn mutable_result(a: i64) -> ref i64 {
    when {
        var x = a
        return x #! type/type.mismatch FN-16
    }
}
fn unguarded(a: i64, b: i64) -> i64 {
    when valid([]) {
        let x = a
        if valid(b) { return x } #! phase/payload.unguarded TIME-4
    }
}
fn entry(d: dict<str, i64>) -> i64 {
    when {
        let w = d
        return w["a"] #! phase/payload.unguarded TIME-1
    }
}
fn copied_entry(d: dict<str, i64>) -> i64 {
    when {
        var w = d
        return w["a"]
    }
}
fn nested(o: Outer) -> i64 {
    when all_valid(o) {
        let w = o
        return w.inner.high #! phase/payload.unguarded TIME-1
    }
}
fn assigned(a: i64) -> i64 {
    when {
        let x = a
        x = 3 #! name/binding.immutable EXPR-3
        return x
    }
}
fn part_assigned(q: list<i64, 2>) -> i64 {
    when all_valid(q) {
        let x = q
        x[0] = 3 #! name/binding.immutable EXPR-3
        return x[0]
    }
}"#,
        ),
    ]);
}

/// ERR-14, TIME-5: `start` "reads no temporal input and gives none to an
/// endpoint operation". A `let` that holds an input does neither, and a use
/// of its name that does is reported where it stands.
#[test]
fn start_holds_an_input_and_neither_reads_nor_asks_it() {
    common::marked(&[
        ("core.hgl", CORE),
        (
            "m.hgl",
            r#"module m
fn unused(a: i64, q: list<i64, 2>) -> i64 {
    start {
        let x = a
        let y = x
        let row = q
    }
    when { return a }
}
fn read(a: i64) -> i64 {
    start {
        let x = a
        let y = x
        var z = y #! phase/input.lifecycle TIME-5
    }
    when { return a }
}
fn asked(a: i64) -> i64 {
    start {
        let x = a
        let known = valid(x) #! phase/input.lifecycle TIME-5
    }
    when { return a }
}
fn typed(a: i64) -> i64 {
    start { let x: i64 = a } #! phase/input.lifecycle TIME-5
    when { return a }
}"#,
        ),
    ]);
}

/// ERR-14, FN-16, TYPE-12: an inferred `let` "holds a whole `ref` parameter
/// and a `signal` so too: a use of the name that requires a value rejects at
/// that use, as the parameter's own name does there" (#2463).
#[test]
fn an_inferred_let_holds_a_ref_parameter_and_a_signal() {
    let checked = common::marked(&[
        ("core.hgl", CORE),
        (
            "m.hgl",
            r#"module m
fn ref_whole(ref x: i64, b: i64, first: bool) -> ref i64 {
    when valid(first) {
        let y = x
        if first { return y }
        return b
    }
}
fn ref_only(ref x: i64) -> ref i64 {
    when valid([]) {
        let y = x
        return y
    }
}
fn ref_asked(ref x: i64) -> bool {
    when valid([]) {
        let y = x
        return valid(y)
    }
}
fn ref_child(ref xs: list<i64, 2>) -> ref i64 {
    when valid([]) {
        let y = xs
        return y[0]
    }
}
fn sig_hook(tick: signal, a: i64) -> bool {
    when valid(a) {
        let s = tick
        return modified(s)
    }
}
fn sig_direct(tick: signal) -> i64 {
    when valid(tick) {
        return tick + 1 #! type/type.not_ordinary TYPE-12; operator/operator.no_candidate OPS-1
    }
}
fn sig_read(tick: signal) -> i64 {
    when valid(tick) {
        let s = tick
        return s + 1 #! type/type.not_ordinary TYPE-12; operator/operator.no_candidate OPS-1
    }
}
fn ref_read(ref x: i64) -> i64 {
    when valid([]) {
        let y = x
        return y + 1 #! phase/ref.read FN-16
    }
}
fn ref_typed(ref x: i64) -> bool {
    when valid([]) {
        let y: i64 = x #! phase/ref.read FN-16
        return true
    }
}
fn ref_mutable(ref x: i64) -> bool {
    when valid([]) {
        var y = x #! phase/ref.read FN-16
        return true
    }
}"#,
        ),
    ]);
    assert_eq!(returned(&checked, "ref_only").kind, ExprKind::EndpointOf(0));
}

/// ERR-14, GEN-7: an instance that reads the operand of an operator call
/// again reads a `let` that holds a child as that child, as it reads the
/// child written out, and as a node of one type does (#2454). ERR-12: what a
/// null test of the name proves holds there too.
#[test]
fn an_instance_reads_a_held_child_given_to_an_operator() {
    common::marked(&[
        ("core.hgl", CORE),
        (
            "m.hgl",
            r#"module m
struct Quote<T> { bid: T
    ask: T }
operator pick<T>(xs: list<T>, d: T?) -> T
impl const fn pick<T>(xs: list<T>, d: T?) -> T requires T in {i64, str} => xs[0]
fn direct<T>(a: list<T, 2>) -> T requires T in {i64, str} {
    when all_valid(a) { return pick([a[0]], null) }
}
fn bound<T>(a: list<T, 2>) -> T requires T in {i64, str} {
    when all_valid(a) {
        let x = a[0]
        return pick([x], null)
    }
}
fn again<T>(a: list<T, 2>) -> T requires T in {i64, str} {
    when all_valid(a) {
        let x = a[0]
        let y = x
        return pick([y], null)
    }
}
fn at_index<T>(a: list<T, 2>, i: i64) -> T requires T in {i64, str} {
    when all_valid(a) && valid(i) {
        let x = a[i]
        return pick([x], null)
    }
}
fn field<T>(q: Quote<T>) -> T requires T in {i64, str} {
    when all_valid(q) {
        let x = q.bid
        return pick([x], null)
    }
}
fn present<T>(a: list<T?, 2>) -> T requires T in {i64, str} {
    when all_valid(a) {
        let x = a[0]
        if x != null { return pick([x], null) }
    }
}
fn present_at<T>(a: list<T?, 2>, i: i64) -> T requires T in {i64, str} {
    when all_valid(a) && valid(i) {
        let x = a[i]
        if x != null { return pick([x], null) }
    }
}
fn plain(a: list<i64, 2>) -> i64 {
    when all_valid(a) {
        let x = a[0]
        return pick([x], null)
    }
}
fn direct_one(a: list<i64, 2>) -> i64 => direct(a)
fn bound_one(a: list<i64, 2>) -> i64 => bound(a)
fn bound_text(a: list<str, 2>) -> str => bound(a)
fn again_one(a: list<i64, 2>) -> i64 => again(a)
fn at_index_one(a: list<i64, 2>, i: i64) -> i64 => at_index(a, i)
fn field_one(q: Quote<i64>) -> i64 => field(q)
fn present_one(a: list<i64?, 2>) -> i64 => present(a)
fn present_at_one(a: list<i64?, 2>, i: i64) -> i64 => present_at(a, i)"#,
        ),
    ]);
}

/// ERR-3, ERR-14: the tag of a result is a fact of the name that was tested,
/// and an input and the `let` that holds it are two names.
#[test]
fn a_tag_test_proves_nothing_of_the_other_name_of_an_input() {
    let checked = common::marked(&[
        ("core.hgl", CORE),
        (
            "m.hgl",
            r#"module m
fn of_the_input(r: result<i64, error>) -> i64 {
    when {
        let x = r
        if is_ok(r) { return x.value } #! type/result.required_variant ERR-3
        return 0
    }
}
fn of_the_let(r: result<i64, error>) -> i64 {
    when {
        let x = r
        if is_ok(x) { return r.value } #! type/result.required_variant ERR-3
        return 0
    }
}
fn of_another_let(r: result<i64, error>) -> i64 {
    when {
        let x = r
        let y = x
        if is_ok((x)) { return y.value } #! type/result.required_variant ERR-3
        return 0
    }
}
fn its_own(r: result<i64, error>) -> i64 {
    when {
        let x = r
        if is_ok(x) { return x.value }
        if is_err(r) { return 1 }
        return r.value
    }
}
fn in_function(r: result<i64, error>) -> i64 {
    when {
        let x = r
        return (fn() -> i64 => if is_ok(x) { x.value } else { 0 })()
    }
}"#,
        ),
    ]);
    assert!(
        checked.report.contains("read where `x` is a success"),
        "{}",
        checked.report
    );
}

/// ERR-14, GEN-7: the name is still the input where an instance selects a
/// candidate and reads the operands of the call again.
#[test]
fn a_let_of_a_whole_input_is_the_input_in_an_instance() {
    let checked = module(
        "operator pick<T>(xs: list<T>, d: T?) -> T
impl const fn pick<T>(xs: list<T>, d: T?) -> T requires T in {i64, str} => xs[0]
fn probe<T>(a: T) -> T requires T in {i64, str} {
    when {
        let x = a
        let z = pick([x], null)
        return z
    }
}
fn within<T>(a: T) -> T requires T in {i64, str} {
    when {
        let x = a
        return (fn() -> T => pick([x], null))()
    }
}
fn given(a: i64) -> i64 => probe(a) + within(a)",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// ERR-12, ERR-14 and TIME-1: a direct null guard refines only the
/// alias whose payload it tests, while admission is checked separately.
#[test]
fn a_bound_nullable_child_requires_its_own_null_proof_and_validity() {
    let checked = module(
        "fn guarded(parts: list<i64?, 2>) -> i64 {
    when all_valid(parts) {
        let entry = parts[0]
        if entry != null { return entry }
        return 0
    }
}

fn guarded_runtime(parts: list<i64?, 2>, slot: i64) -> i64 {
    when {
        let entry = parts[slot]
        if null == entry { return 0 }
        if !valid(entry) { return 0 }
        return entry
    }
}

fn unchecked(parts: list<i64?, 2>) -> i64 {
    when {
        let entry = parts[0]
        if entry != null { return entry }
        return 0
    }
}

fn unrefined(parts: list<i64?, 2>) -> i64 {
    when all_valid(parts) {
        let entry = parts[0]
        return entry
    }
}

fn different_binding(parts: list<i64?, 2>) -> i64 {
    when all_valid(parts) {
        let original = parts[0]
        if original != null {
            let entry = original
            return entry
        }
        return 0
    }
}",
    );
    for (name, expected_proved, expected_checked) in [
        ("guarded", 1, 0),
        ("guarded_runtime", 1, 0),
        ("unchecked", 1, 0),
        ("unrefined", 0, 1),
        ("different_binding", 0, 1),
    ] {
        let node = body(&checked, name);
        let entry = node
            .locals
            .iter()
            .position(|local| local.name == "entry")
            .unwrap();
        assert_eq!(node.locals[entry].ty.to_string(), "endpoint<i64?>");
        let mut proved_reads = 0;
        let mut null_reads = 0;
        walk_statements(&node.statements, &mut |value| match &value.kind {
            ExprKind::PresentChild(read) => {
                assert_eq!(value.ty.to_string(), "i64");
                assert_eq!(read.ty.to_string(), "i64?");
                if name == "guarded_runtime" {
                    assert!(
                        matches!(&read.kind, ExprKind::CheckedChild { read, result: false, .. }
                        if read.kind == ExprKind::BoundChild(entry))
                    );
                } else {
                    assert_eq!(read.kind, ExprKind::BoundChild(entry));
                }
                proved_reads += 1;
            }
            ExprKind::NullRead { .. } => null_reads += 1,
            _ => {}
        });
        assert_eq!(proved_reads, expected_proved, "{name}: {}", checked.report);
        assert_eq!(null_reads, expected_checked, "{name}: {}", checked.report);
    }
    assert_eq!(
        checked.summary(),
        ["m.hgl:22:12 phase/payload.unguarded TIME-1"],
        "{}",
        checked.report
    );
}

/// TIME-1, TIME-4, ERR-14: reading a bound static child needs its
/// guard at the use, and a guard of that same child can name the alias.
/// An inferred `var` still needs the value at its initializer.
#[test]
fn a_child_alias_keeps_its_static_admission_rule() {
    let checked = module(
        "fn admitted(parts: list<i64, 2>) -> i64 {
    when {
        let entry = parts[0]
        let alias = entry
        if valid(alias) { return entry }
        return 0
    }
}
fn unguarded(parts: list<i64, 2>) -> i64 {
    when {
        let entry = parts[1]
        return entry
    }
}
fn mutable(parts: list<i64, 2>) -> i64 {
    when {
        var entry = parts[1]
        return entry
    }
}",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:13:16 phase/payload.unguarded TIME-1",
            "m.hgl:18:21 phase/payload.unguarded TIME-1",
        ],
        "{}",
        checked.report,
    );
}

/// TIME-1: "A child of a type with children (TIME-9), an element, a field
/// or an entry, is an endpoint whether or not it is valid". END-8:
/// "`valid`, `modified`, `delta_value` and `last_modified` take it, and
/// `all_valid` where it is a collection". TIME-9: `is_active` operates
/// "on direct temporal inputs"; an `atomic<V>`'s field is computed from
/// the whole value and is no child; `start` gives no input to an
/// endpoint operation (TIME-5).
#[test]
fn a_child_is_given_to_an_endpoint_operation() {
    let checked = module(concat!(
        "struct Quote { bid: i64\n ask: i64 }\n",
        "fn seen(parts: list<i64, 2>, quote: Quote, slot: i64) -> bool {\n",
        "    when {\n",
        "        let first = valid(parts[1]) && modified(quote.bid)\n",
        "        let later = last_modified(parts[slot]) != null\n",
        "        return first && later && valid(parts[slot])\n",
        "    }\n",
        "}\n",
        "fn wrong(parts: list<i64, 2>, whole: atomic<Quote>, rows: list<list<i64, 2>, 2>) -> bool {\n",
        "    when {\n",
        "        let one = is_active(parts[0])\n",
        "        let two = valid(whole.bid)\n",
        "        let three = all_valid(parts[0])\n",
        "        return all_valid(rows[0])\n",
        "    }\n",
        "}\n",
        "fn started(parts: list<i64, 2>) -> i64 {\n",
        "    inject out\n",
        "    start { let early = valid(parts[0]) }\n",
        "    when { return 1 }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:13:29 phase/endpoint.argument TIME-9",
            "m.hgl:14:25 phase/endpoint.argument TIME-9",
            "m.hgl:15:31 phase/endpoint.argument TIME-9",
            "m.hgl:21:25 phase/input.lifecycle TIME-5",
        ]
    );
    let Some(Stmt::Hook { body: hook, .. }) = body(&checked, "seen").statements.first() else {
        panic!("`seen` begins with its `when`");
    };
    let Some(Stmt::Declare {
        value: Some(first), ..
    }) = hook.first()
    else {
        panic!("the `when` begins with a `let`");
    };
    let ExprKind::Binary { left, .. } = &first.kind else {
        panic!("`&&` of two tests");
    };
    assert!(
        matches!(left.kind, ExprKind::ChildEndpoint { .. }),
        "{left:?}"
    );
}

/// TIME-4: "a `when` header that has the test alone or as a top-level
/// conjunct guards its body, `when all_valid(quote)`". A test of a
/// child's `valid` in a header guards its body too, and names no input:
/// the default admission stands with it (TIME-3).
#[test]
fn a_header_test_of_a_child_guards_the_body() {
    let checked = module(concat!(
        "struct Quote { bid: i64\n ask: i64 }\n",
        "fn spread(quote: Quote) -> i64 {\n",
        "    when all_valid(quote) { return quote.ask - quote.bid }\n",
        "}\n",
        "fn bid(quote: Quote, other: i64) -> i64 {\n",
        "    when valid(quote.bid) { return quote.bid + other }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
}

/// TST-5: "Each cell is one cycle's publication, written as a `return`
/// is (TIME-7) ... a T, published whole, or a `delta<T>` (TYPE-16) ...
/// A list, a tuple, a struct and a dictionary are each written either
/// way". The language's `whole_and_delta_cells`.
#[test]
fn a_trace_cell_is_written_whole_or_as_a_delta() {
    let checked = module(concat!(
        "struct Quote { bid: f64\n ask: f64 }\n",
        "fn relayed(quote: Quote) -> Quote {\n",
        "    when all_valid(quote) { return quote }\n",
        "}\n",
        "fn book(prices: dict<str, i64>) -> dict<str, i64> {\n",
        "    when all_valid(prices) { return prices }\n",
        "}\n",
        "fn members(values: set<i64>) -> set<i64> {\n",
        "    when { return values }\n",
        "}\n",
        "test whole_and_delta_cells {\n",
        "    assert eval relayed(quote: [\n",
        "        Quote(bid: 1.0, ask: 2.0),\n",
        "        delta<Quote>(ask: 3.0),\n",
        "    ]) == [Quote(bid: 1.0, ask: 2.0), Quote(bid: 1.0, ask: 3.0)]\n",
        "    assert eval book(prices: [{\"a\": 1}, delta<dict<str, i64>>(removed: {\"a\",})]) ==\n",
        "        [{\"a\": 1}, {\"a\": 1, \"b\": 2}]\n",
        "    assert eval members(values: [{1, 2}, delta<set<i64>>(added: {3,})]) == [{1, 2}, {1, 2, 3}]\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
}

/// TYPE-16: "A `list<V, N>` keeps its bounds: a constant entry past
/// them rejects (`delta.index_bounds`)"; the catalogue's row is "A
/// position below zero, in `updated` or `removed`, or one outside a
/// fixed list, or an `updated` index at or past the size a
/// `size_modified` of the same delta gives". A negative `size_modified`
/// "reduces the list by that count", and an entry past a growing list's
/// end extends it: neither rejects.
#[test]
fn a_constant_position_of_a_list_delta_is_within_its_bounds() {
    let checked = module(concat!(
        "const fn past() -> delta<list<i64, 2>> => delta<list<i64, 2>>(updated: {2: 1})\n",
        "const fn below() -> delta<list<i64>> => delta<list<i64>>(updated: {-1: 1})\n",
        "const fn gone() -> delta<list<i64, 2>> => delta<list<i64, 2>>(removed: {5,})\n",
        "const fn within() -> delta<list<i64, 2>> => delta<list<i64, 2>>(updated: {1: 1})\n",
        "const fn longer() -> delta<list<i64>> => delta<list<i64>>(updated: {7: 1})\n",
        "const fn shorter() -> delta<list<i64>> => delta<list<i64>>(size_modified: -3)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:73 type/delta.index_bounds TYPE-16",
            "m.hgl:3:68 type/delta.index_bounds TYPE-16",
            "m.hgl:4:73 type/delta.index_bounds TYPE-16",
        ]
    );
}

/// TYPE-16: "A delta that names one member, key or position both as
/// added or updated and as removed is malformed. A constant one is
/// rejected (`delta.overlap`)": a constant compared by its value, a
/// negative integer, an enum's member, and two spellings of a `tenor`
/// key (`1Y` and `12M`).
#[test]
fn an_overlap_is_found_by_the_constants_value() {
    let checked = module(concat!(
        "enum Side { buy, sell }\n",
        "const fn negative() -> delta<set<i64>> => delta<set<i64>>(added: {-1,}, removed: {-1,})\n",
        "const fn member() -> delta<set<Side>> => delta<set<Side>>(added: {.buy,}, removed: {.buy,})\n",
        "const fn equivalent() -> delta<dict<tenor, i64>> => delta<dict<tenor, i64>>(updated: {1Y: 1}, removed: {12M,})\n",
        "const fn apart() -> delta<set<Side>> => delta<set<Side>>(added: {.buy,}, removed: {.sell,})\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:3:83 type/delta.overlap TYPE-16",
            "m.hgl:4:85 type/delta.overlap TYPE-16",
            "m.hgl:5:105 type/delta.overlap TYPE-16",
        ]
    );
}

/// TIME-1: "Where the read names its child when the program is
/// compiled ... one that is not admitted rejects". A constant of a
/// module names its child as the literal it is written as does
/// (UNIT-13: "The constant has that one value wherever it is read").
#[test]
fn a_constant_of_a_module_names_a_child_when_compiled() {
    let checked = module(concat!(
        "const KEY: str = \"bid\"\n",
        "fn unguarded(book: dict<str, i64>) -> i64 {\n",
        "    when { return book[KEY] }\n",
        "}\n",
        "fn guarded(book: dict<str, i64>) -> i64 {\n",
        "    when {\n",
        "        if valid(book[\"bid\"]) { return book[KEY] }\n",
        "        return 0\n",
        "    }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:19 phase/payload.unguarded TIME-1"]
    );
}

/// EXPR-1: "Parentheses select grouping": a child named in parentheses
/// is the child named without them, as an endpoint and as a read
/// (TIME-1).
#[test]
fn a_child_in_parentheses_is_the_same_child() {
    let checked = module(concat!(
        "fn grouped(parts: list<i64, 2>, grid: list<list<i64, 2>, 2>) -> i64 {\n",
        "    when {\n",
        "        if valid((parts)[1]) && valid((grid[0])[1]) { return (parts)[1] + (grid[0])[1] }\n",
        "        return 0\n",
        "    }\n",
        "}\n",
        "fn unguarded(parts: list<i64, 2>) -> i64 {\n",
        "    when { return (parts)[1] }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:9:19 phase/payload.unguarded TIME-1"]
    );
}

/// EXPR-1: "Parentheses select grouping", in a `when` header as
/// elsewhere: `valid((quote.bid))` is a guard of a child, as
/// `valid(quote.bid)` is, and names no input, so the default admission
/// stands; `valid((other))` names `other`.
#[test]
fn grouping_never_changes_an_endpoint_argument() {
    let checked = module(concat!(
        "struct Quote { bid: i64\n ask: i64 }\n",
        "fn bid(quote: Quote, other: i64) -> i64 {\n",
        "    when valid((quote.bid)) { return quote.bid + other }\n",
        "}\n",
        "fn named(quote: Quote, other: i64) -> i64 {\n",
        "    when valid((other)) { return other }\n",
        "}\n",
        "fn whole(quote: Quote) -> bool {\n",
        "    when all_valid((quote)) { return valid((quote.ask)) && modified((quote)) }\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE);
}

/// TIME-1: a child named by a constant key is the one its value names:
/// two spellings of the same `i64` (`1` and `0x1`) name one
/// child, so `book[1]` and `book[0x1]` are one child, and an unguarded
/// `book[1]` is named when compiled.
#[test]
fn a_widened_key_names_the_child_its_value_does() {
    let checked = module(concat!(
        "fn guarded(book: dict<i64, i64>) -> i64 {\n",
        "    when {\n",
        "        if valid(book[1]) { return book[0x1] }\n",
        "        return 0\n",
        "    }\n",
        "}\n",
        "fn unguarded(book: dict<i64, i64>) -> i64 {\n",
        "    when { return book[1] }\n",
        "}\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:9:19 phase/payload.unguarded TIME-1"]
    );
}

/// TST-5, TIME-7, TYPE-16: the analyser records whether each cell of a
/// trace and each `yield` of a source is the whole value or a delta, so
/// that a target does not compare types to find out. A `_` cell, a null
/// and a value of the result's own type are whole; `delta<Quote>(...)` is
/// a delta, and where the result is `Quote?` it is the delta of the
/// payload (TYPE-16: "A `delta<V>` is a value where a `delta<V?>` is
/// expected"), and `delta<Quote?>()` the nullable's own.
#[test]
fn a_cell_and_a_yield_record_whole_or_delta() {
    use Publication::{Delta, PayloadDelta, Whole};
    use hgl_analyser::hir::{ExprKind, Node, Publication, Stmt, walk_statement_nodes};
    let checked = module(concat!(
        "struct Quote { bid: f64\n ask: f64 }\n",
        "fn relayed(quote: Quote) -> Quote {\n",
        "    when all_valid(quote) { return quote }\n",
        "}\n",
        "fn maybe(quote: Quote?) -> Quote? {\n",
        "    when all_valid(quote) { return quote }\n",
        "}\n",
        "fn quotes() -> Quote {\n",
        "    yield 1s: Quote(bid: 1.0, ask: 2.0)\n",
        "    yield 1s: delta<Quote>(ask: 3.0)\n",
        "}\n",
        "fn maybes() -> Quote? {\n",
        "    yield 1s: Quote(bid: 1.0, ask: 2.0)\n",
        "    yield 1s: null\n",
        "    yield 1s: delta<Quote>(ask: 3.0)\n",
        "    yield 1s: delta<Quote?>()\n",
        "}\n",
        "test cells {\n",
        "    assert eval relayed(quote: [\n",
        "        Quote(bid: 1.0, ask: 2.0),\n",
        "        _,\n",
        "        delta<Quote>(ask: 3.0),\n",
        "    ]) == [Quote(bid: 1.0, ask: 2.0), _, Quote(bid: 1.0, ask: 3.0)]\n",
        "    assert eval maybe(quote: [\n",
        "        Quote(bid: 1.0, ask: 2.0),\n",
        "        null,\n",
        "        delta<Quote>(ask: 3.0),\n",
        "        delta<Quote?>(),\n",
        "    ]) == [Quote(bid: 1.0, ask: 2.0), null, Quote(bid: 1.0, ask: 3.0), null]\n",
        "}\n",
        "",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let mut cells = Vec::new();
    let module = checked.program.module("m").expect("module m exists");
    let test = module
        .tests
        .iter()
        .position(|test| test.name == "cells")
        .expect("the test exists");
    let block = module.test_bodies[test].as_ref().expect("it has a block");
    walk_statement_nodes(&block.statements, &mut |node| {
        if let Node::Expression(expression) = node
            && let ExprKind::Trace(found) = &expression.kind
        {
            cells.push(
                found
                    .iter()
                    .map(|cell| cell.publication)
                    .collect::<Vec<_>>(),
            );
        }
    });
    // Each trace, the arguments' then the compared one's.
    assert_eq!(
        cells,
        [
            vec![Whole, Whole, Delta],
            vec![Whole, Whole, Whole],
            vec![Whole, Whole, PayloadDelta, Delta],
            vec![Whole, Whole, Whole, Whole],
        ]
    );
    let yields = |name: &str| -> Vec<Publication> {
        common::body(&checked, name)
            .statements
            .iter()
            .filter_map(|statement| match statement {
                Stmt::Yield { publication, .. } => Some(*publication),
                _ => None,
            })
            .collect()
    };
    assert_eq!(yields("quotes"), [Whole, Delta]);
    assert_eq!(yields("maybes"), [Whole, Whole, PayloadDelta, Delta]);
}

/// ERR-12: a read of a nullable binding after a test proved it not null
/// is recorded `ExprKind::Narrowed`, with the payload's type, and any other
/// read of it stays `ExprKind::Local`, with the `T?` it is declared.
#[test]
fn a_read_a_null_test_proved_is_recorded_narrowed() {
    let checked = common::module(concat!(
        "fn tested(value: i64?) -> i64 {\n",
        "    if value != null { return value }\n",
        "    return 0\n",
        "}\n",
        "fn untested(value: i64?) -> i64? {\n",
        "    return value\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let reads = |name: &str| -> Vec<(&'static str, String)> {
        let node = body(&checked, name);
        let value = node
            .locals
            .iter()
            .position(|local| local.name == "value")
            .expect("the parameter exists");
        let mut found = Vec::new();
        walk_statements(&node.statements, &mut |expression| match expression.kind {
            ExprKind::Narrowed(local) if local == value => {
                found.push(("narrowed", expression.ty.to_string()));
            }
            ExprKind::Local(local) if local == value => {
                found.push(("local", expression.ty.to_string()));
            }
            _ => {}
        });
        found
    };
    assert_eq!(
        reads("tested"),
        [
            ("local", "i64?".to_string()),
            ("narrowed", "i64".to_string())
        ]
    );
    assert_eq!(reads("untested"), [("local", "i64?".to_string())]);
}

/// TYPE-14: a `T` taken where a `T?` is, a parameter's argument or a
/// returned value, is recorded `widened`. A `T?` given to a `T?`, and a `T`
/// given to a `T`, are not. The `?` of a temporal input that may be left
/// out is no nullable, so a value given to it is not widened.
#[test]
fn a_value_taken_where_a_nullable_is_taken_is_recorded_widened() {
    let checked = common::module(concat!(
        "fn take(value: i64?) -> i64? => value\n",
        "fn plain(value: i64) -> i64 => value\n",
        "fn widens(x: i64, y: i64?) -> i64? {\n",
        "    let a = take(x)\n",
        "    let b = take(y)\n",
        "    let c = plain(x)\n",
        "    return x\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let node = body(&checked, "widens");
    let (mut arguments, mut returned) = (Vec::new(), None);
    for statement in &node.statements {
        match statement {
            Stmt::Return {
                value: Some(value), ..
            } => returned = Some(value.widened),
            _ => walk_statements(std::slice::from_ref(statement), &mut |expression| {
                if let ExprKind::Call {
                    arguments: given, ..
                } = &expression.kind
                {
                    arguments.extend(given.iter().map(|argument| argument.value.widened));
                }
            }),
        }
    }
    assert_eq!(arguments, [true, false, false]);
    assert_eq!(returned, Some(true));
}

/// TYPE-14, EXPR-5: the value a branch ends in is marked widened where the
/// `if` is the `T?` of a `T` and a `T?`, in either arm order; an integer
/// literal made an `f64` is marked where an `f64?` takes it.
#[test]
fn a_branch_and_a_converted_literal_are_recorded_widened() {
    let checked = common::module(concat!(
        "fn first(b: bool, x: i64, y: i64?) -> i64? {\n",
        "    let z = if b { x } else { y }\n",
        "    return z\n",
        "}\n",
        "fn second(b: bool, x: i64, y: i64?) -> i64? {\n",
        "    let z = if b { y } else { x }\n",
        "    return z\n",
        "}\n",
        "fn nested(b: bool, x: i64, y: i64?) -> i64? {\n",
        "    let z = if b { { x } } else { y }\n",
        "    return z\n",
        "}\n",
        "fn nested_else(b: bool, x: i64, y: i64?) -> i64? {\n",
        "    let z = if b { y } else { { x } }\n",
        "    return z\n",
        "}\n",
        "fn accept(y: i64, x: f64?) -> f64? => x\n",
        "fn literal(y: i64) -> f64? => accept(y, 1)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let marks = |name: &str| -> Vec<(String, bool)> {
        let node = body(&checked, name);
        let mut found = Vec::new();
        walk_statements(&node.statements, &mut |expression| match &expression.kind {
            ExprKind::If {
                then, otherwise, ..
            } => {
                let tail = |branch: &Expr| match &branch.kind {
                    ExprKind::Block {
                        value: Some(tail), ..
                    } => tail.widened,
                    _ => branch.widened,
                };
                found.push(("then".to_string(), tail(then)));
                found.push(("else".to_string(), otherwise.as_deref().is_some_and(tail)));
            }
            ExprKind::Widen(_) => found.push(("widen".to_string(), expression.widened)),
            _ => {}
        });
        found
    };
    assert_eq!(
        marks("first"),
        [("then".to_string(), true), ("else".to_string(), false)]
    );
    assert_eq!(
        marks("second"),
        [("then".to_string(), false), ("else".to_string(), true)]
    );
    // The block a selection strips and the value it holds are both marked.
    let depth = |name: &str| -> Vec<bool> {
        let node = body(&checked, name);
        let mut found = Vec::new();
        walk_statements(&node.statements, &mut |expression| {
            if let ExprKind::If {
                then, otherwise, ..
            } = &expression.kind
            {
                let mut branch: &Expr = if name == "nested" {
                    then
                } else {
                    otherwise.as_deref().expect("an else")
                };
                loop {
                    found.push(branch.widened);
                    let ExprKind::Block {
                        value: Some(tail), ..
                    } = &branch.kind
                    else {
                        break;
                    };
                    branch = tail;
                }
            }
        });
        found
    };
    assert_eq!(depth("nested"), [true, true, true]);
    assert_eq!(depth("nested_else"), [true, true, true]);
    assert_eq!(marks("literal"), [("widen".to_string(), true)]);
}

/// FN-19, TIME-1, ERR-14: the same at each slot, and of each child read
/// whole, for a place that takes `result<T, error>`, T or `T?` (#1617).
#[test]
fn a_bare_pack_entry_reads_as_the_place_takes_it() {
    for (entry, read) in [
        ("list<i64>", "list<i64>"),
        ("rolling_window<i64, 2, 1>", "list<i64>"),
        ("dict<str, i64>", "dict<str, i64>"),
    ] {
        let given = "all_valid(parts[0])";
        for place in [
            format!("result<{read}, error>"),
            read.to_string(),
            format!("{read}?"),
        ] {
            let checked = module(&format!(
                "const fn first(x: {place}) -> i64 => 0\n\
                 const fn second(n: i64, x: {place}) -> i64 => 0\n\
                 fn f(parts: ...{entry}) -> i64 {{\n    when {given} {{ return first(parts[0]) }}\n}}\n\
                 fn g(parts: ...{entry}) -> i64 {{\n    when {given} {{ return second(1, parts[0]) }}\n}}\n"
            ));
            assert_eq!(checked.summary(), NONE, "{place}: {}", checked.report);
        }
    }
}

/// TIME-1, GEN-10: an expansion reads each entry of the pack, so the one
/// that may not be valid is the one named, at the expansion (#783).
#[test]
fn an_expansion_names_the_entry_that_may_not_be_valid() {
    let checked = module(
        "const fn add2(a: i64, b: i64) -> i64 => a + b\n\
         fn f(tick: i64, items: ...i64) -> i64 {\n    when valid(items[0]) { return add2(...items) }\n}\n\
         fn g(tick: i64, a: i64, b: i64) -> i64 => f(tick, a, b)\n",
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    let found = &checked.findings[0];
    assert_eq!(found.code, "phase/payload.unguarded");
    assert!(found.message.contains("`items[1]`"), "{}", found.message);
}

/// GEN-7a, ERR-14, TIME-1, TIME-4: binding an unfitted child names it.
/// Its use still needs a guard on that child, even without a call (#3066).
#[test]
fn a_deferred_child_alias_keeps_its_guard() {
    let checked = common::module(
        r#"fn field<...Ts>(items: ...Ts) -> i64 {
    when valid(items[0].bid) && valid([]) {
        let c = items[0].ask
        return c
    }
}
fn index<...Ts>(items: ...Ts) -> i64 {
    when valid(items[0][0]) && valid([]) {
        let c = items[0][1]
        let alias = c
        return alias
    }
}"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:16 phase/payload.unguarded TIME-1",
            "m.hgl:12:16 phase/payload.unguarded TIME-1",
        ],
        "{}",
        checked.report
    );
}

/// ERR-14, TIME-9, GEN-7: a guard on either name admits the other.
/// The instance checks the fitted path too (#3066).
#[test]
fn a_deferred_child_alias_names_the_same_endpoint() {
    let checked = common::module(
        r#"struct Quote { bid: i64 }
fn field<...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        let c = items[0].bid
        if valid(c) { return c }
        return 0
    }
}
fn index<...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        let c = items[0][1]
        if valid(c) { return items[0][1] }
        if valid(items[0][1]) { return c }
        return 0
    }
}
fn wired(q: Quote) -> i64 => field(q)
fn listed(xs: list<i64, 2>) -> i64 => index(xs)"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TIME-1, TIME-4, TIME-9: a child proves validity up to its own entry,
/// both before and after fitting, without proving all_valid (#3066).
#[test]
fn a_deferred_child_guard_admits_its_parent_collections() {
    let checked = common::module(
        r#"fn whole<...As>(items: ...{As}) -> atomic<dict<str, i64>> {
    when valid(items["b"]["a"]) && valid([]) { return items["b"] }
}
fn nested<...As>(items: ...{As}) -> atomic<dict<str, i64>> {
    when valid(items["b"][0]["a"]) && valid([]) { return items["b"][0] }
}
fn wired(d: dict<str, i64>) -> atomic<dict<str, i64>> => whole(b: d)
fn listed(xs: list<dict<str, i64>>) -> atomic<dict<str, i64>> => nested(b: xs)"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// TYPE-12, TIME-7, ERR-14, SOURCE-1: a computed let holds a value.
/// Only an endpoint binding can keep the window (#3062).
#[test]
fn a_window_in_a_struct_rejects_value_lets_and_source_locals() {
    let checked = common::module(
        r#"struct Recent { w: rolling_window<i64, 3> }
fn bad(c: bool, d: Recent) -> Recent {
    when all_valid(d) {
        let v = if c { d } else { d }
        let xs = [d]
        return v
    }
}
fn src() -> i64 {
    let held: Recent? = null
    let also: list<Recent> = []
    yield 1s: 1
}
fn relay(d: Recent) -> Recent { when all_valid(d) { let v = d
    return v } }
fn child(d: list<Recent>) -> Recent { when all_valid(d[0]) { let v = d[0]
    return v } }"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:17 type/type.not_ordinary TYPE-12",
            "m.hgl:6:19 type/type.not_ordinary TYPE-12",
            "m.hgl:11:15 type/type.not_ordinary TYPE-12",
            "m.hgl:12:15 type/type.not_ordinary TYPE-12",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-11, TYPE-12: T is read as a list for the ordinary field while
/// delta<T> still takes the original window (#3062).
#[test]
fn a_window_argument_used_in_and_outside_a_delta() {
    let checked = common::module(
        r#"struct Both<T> { value: T
    change: delta<T> }
fn copy_both(d: Both<rolling_window<i64, 3>>) -> i64 {
    when all_valid(d) {
        var v = d
        return v.change + v.value[0]
    }
}"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-7a, TIME-1, TIME-4: parent validity admits neither another
/// pack entry nor a whole fixed list. An alias adds no proof (#3066).
#[test]
fn a_deferred_guard_proves_only_the_selected_ancestors_valid() {
    common::marked(&[(
        "m.hgl",
        r#"module m
fn different<...Ts>(items: ...Ts) -> i64 {
    when valid(items[0][0]) && valid([]) {
        return items[1] #! phase/payload.unguarded TIME-4
    }
}
fn fixed(items: ...list<i64, 2>) -> atomic<list<i64, 2>> {
    when valid(items[0][0]) && valid([]) {
        var v = items[0] #! phase/payload.unguarded TIME-1
        return v
    }
}
fn nested<...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        let row = items[0][0]
        let bid = row.bid
        if valid(bid) { return row.ask } #! phase/payload.unguarded TIME-1
        return 0
    }
}
fn change<...Ts>(items: ...Ts) -> i64 {
    when valid(items[0].bid) && valid([]) {
        let c = items[0].ask
        return delta_value(c) #! phase/payload.unguarded TIME-1
    }
}
fn manual<...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        let c = items[0][0]
        return c #! phase/payload.unguarded TIME-4
    }
}"#,
    )]);
}

/// TIME-1, TIME-4, GEN-7a: naming the child for its delta still reads it.
/// An unrelated entry gives it no admission (#3066).
#[test]
fn deferred_delta_needs_admission_at_the_use() {
    common::marked(&[(
        "m.hgl",
        r#"module m
fn missing<...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        let c = items[0].ask
        return delta_value(c) #! phase/payload.unguarded TIME-1
    }
}
fn other<...Ts>(items: ...Ts) -> i64 {
    when valid(items[1].ask) && valid([]) {
        let c = items[0].ask
        return delta_value(c) #! phase/payload.unguarded TIME-1
    }
}
fn seen<...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        let c = items[0].ask
        if valid(c) { return delta_value(c) }
    }
}"#,
    )]);
}

/// GEN-7a, TIME-4: a constant pack position may match a guard until
/// fitting. Its child path still distinguishes bid from ask (#3066).
#[test]
fn deferred_selector_keeps_the_child_path() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Quote { bid: i64
    ask: i64 }
fn same<const K: i64, ...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        let c = items[K].bid
        if valid(c) { return items[0].bid }
        if valid(items[0].bid) { return c }
        return 0
    }
}
fn missing<const K: i64, ...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        let c = items[K].bid
        return c #! phase/payload.unguarded TIME-4
    }
}
fn direct<const K: i64, ...Ts>(items: ...Ts) -> i64 {
    when valid([]) { return items[K].bid } #! phase/payload.unguarded TIME-4
}
fn other<const K: i64, ...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        let c = items[K].bid
        if valid(c) { return items[0].ask } #! phase/payload.unguarded TIME-1
    }
}
fn fitted(q: Quote) -> i64 => same<0>(q)
fn different(q: Quote, p: Quote) -> i64 => same<1>(q, p) #! phase/payload.unguarded TIME-1; phase/payload.unguarded TIME-1
"#,
    )]);
}

/// TIME-4, TIME-9: a join of sibling guards proves only their shared
/// ancestors valid (#3066). The instance checks the ancestor's shape.
#[test]
fn deferred_join_keeps_only_common_ancestors() {
    common::marked(&[(
        "m.hgl",
        r#"module m
fn field<...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        if valid(items[0].bid) || valid(items[0].ask) {
            return items[0].bid #! phase/payload.unguarded TIME-1
        }
    }
}
fn nested<...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        if valid(items[0].q.bid) || valid(items[0].q.ask) {
            return items[0].q.ask #! phase/payload.unguarded TIME-1
        }
    }
}
fn parent<...Ts>(items: ...Ts) -> atomic<dict<str, i64>> {
    when valid([]) {
        if valid(items[0]["bid"]) || valid(items[0]["ask"]) { return items[0] }
    }
}
fn wired(d: dict<str, i64>) -> atomic<dict<str, i64>> => parent(d)
"#,
    )]);
}

/// GEN-7a, TYPE-9: a longer path may project an atomic payload (#806).
/// Evidence of a temporal child rules that shape out (#3066).
#[test]
fn deferred_payload_projection_depends_on_the_fitted_shape() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Quote { bid: i64 }
struct Book { q: atomic<Quote> }
fn read<...Ts>(items: ...Ts) -> i64 {
    when valid(items[0].q) && valid([]) { return items[0].q.bid }
}
fn wired(book: Book) -> i64 => read(book)
fn sibling<...Ts>(items: ...Ts) -> i64 {
    when valid(items[0].q) && valid(items[0].q.ask) && valid([]) {
        return items[0].q.bid #! phase/payload.unguarded TIME-1
    }
}"#,
    )]);
}

/// TIME-1, TIME-9: only the immediate parent admits a sibling (#3066).
#[test]
fn deferred_all_valid_is_one_level_deep() {
    common::marked(&[(
        "m.hgl",
        r#"module m
fn outer<...Ts>(items: ...Ts) -> i64 {
    when all_valid(items[0]) && valid(items[0][0].bid) && valid([]) {
        let c = items[0][0].ask
        return c #! phase/payload.unguarded TIME-1
    }
}
fn inner<...Ts>(items: ...Ts) -> i64 {
    when all_valid(items[0][0]) && valid(items[0][0].bid) && valid([]) {
        let c = items[0][0].ask
        return c
    }
}
fn shallow<...Ts>(items: ...Ts) -> i64 {
    when all_valid(items[0]) && valid(items[0].bid) && valid([]) { return items[0].ask }
}"#,
    )]);
}

/// GEN-19b, ERR-14: a deferred call bound as a child has the dot's
/// written path and reads at its use (#3066).
#[test]
fn deferred_getattr_alias_keeps_its_written_path() {
    common::marked(&[(
        "m.hgl",
        r#"module m
fn missing<...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        let c = getattr_(items[0], "bid")
        return c #! phase/payload.unguarded TIME-4
    }
}
fn other<...Ts>(items: ...Ts) -> i64 {
    when valid(items[0].ask) && valid([]) {
        let c = getattr_(items[0], "bid")
        return c #! phase/payload.unguarded TIME-1
    }
}
fn guarded<...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        let c = getattr_(items[0], "bid")
        if valid(c) { return items[0].bid }
    }
}
struct Quote { bid: i64 }
fn wired(d: Quote) -> i64 => guarded(d)"#,
    )]);
}

/// ERR-14, TYPE-12: a second name of a whole input still holds the
/// endpoint. A computed let made from that alias holds a value (#3062).
#[test]
fn a_window_input_keeps_its_identity_through_aliases() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Recent { w: rolling_window<i64, 3> }
fn relay(d: Recent) -> Recent {
    when all_valid(d) {
        let v = d
        let b = v
        let copy = [b] #! type/type.not_ordinary TYPE-12
        return b
    }
}"#,
    )]);
}

/// TIME-1, TIME-9, TYPE-9: an atomic payload projection can give a value,
/// but cannot name an endpoint whose delta is read (#3066).
#[test]
fn a_deferred_delta_requires_the_endpoint_itself() {
    common::marked(&[(
        "m.hgl",
        r#"module m
fn missing<...Ts>(items: ...Ts) -> i64 {
    when valid(items[0].q) && valid([]) {
        let c = items[0].q.bid
        return delta_value(c) #! phase/payload.unguarded TIME-1
    }
}
fn entry<...Ts>(items: ...Ts) -> i64 {
    when valid(items[0]) && valid([]) {
        let c = items[0].bid
        return delta_value(c) #! phase/payload.unguarded TIME-1
    }
}
fn direct<...Ts>(items: ...Ts) -> i64 {
    when valid(items[0].q) && valid([]) {
        return delta_value(items[0].q.bid) #! phase/payload.unguarded TIME-1
    }
}
fn admitted<...Ts>(items: ...Ts) -> i64 {
    when all_valid(items[0].q) && valid([]) {
        let c = items[0].q.bid
        return delta_value(c)
    }
}"#,
    )]);
}

/// TIME-4, TIME-9: both alternatives prove q has children and admit
/// bid. Only the first admits ask (#3066).
#[test]
fn a_deferred_join_keeps_the_shape_and_common_child() {
    common::marked(&[(
        "m.hgl",
        r#"module m
fn missing<...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        if all_valid(items[0].q) || valid(items[0].q.bid) {
            return items[0].q.ask #! phase/payload.unguarded TIME-1
        }
    }
}
fn admitted<...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        if valid(items[0].q.bid) || all_valid(items[0].q) {
            return items[0].q.bid
        }
    }
}
struct Quote { bid: i64 }
struct Book { q: Quote }
fn wired(book: Book) -> i64 => admitted(book)"#,
    )]);
}

/// GEN-7a, TIME-4: the selector can match across the join. The instance
/// checks both alternatives against its actual entries (#3066).
#[test]
fn a_deferred_join_rechecks_the_selector_when_fitted() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Quote { bid: i64 }
fn read<const K: i64, ...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        if valid(items[K].bid) || valid(items[0].bid) { return items[K].bid }
    }
}
fn same(q: Quote) -> i64 => read<0>(q)
fn other(q: Quote, p: Quote) -> i64 => read<1>(q, p) #! phase/payload.unguarded TIME-1
"#,
    )]);
}

/// TIME-4, GEN-7a/l/p: the common child is possible at K=0. Only
/// the call that separates the selectors gets a report (#3066).
#[test]
fn a_join_rechecks_both_entry_and_child_indices_at_the_call() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Quote { bid: i64 }
struct Book { q: Quote }
fn by_entry<const K: i64, ...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        if all_valid(items[0].q) || valid(items[K].q.bid) { return items[0].q.bid }
    }
}
fn by_child<const K: i64, ...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        if valid(items[0][K]) || valid(items[0][0]) { return items[0][0] }
    }
}
fn same(a: Book, b: Book) -> i64 => by_entry<0>(a, b)
fn apart(a: Book, b: Book) -> i64 => by_entry<1>(a, b) #! phase/payload.unguarded TIME-1
fn first(xs: list<i64, 2>) -> i64 => by_child<0>(xs)
fn second(xs: list<i64, 2>) -> i64 => by_child<1>(xs) #! phase/payload.unguarded TIME-1
"#,
    )]);
}

/// TIME-4, GEN-7a: a possible match on entry or child zero cannot
/// admit a read of entry or child one for any K (#3066).
#[test]
fn a_join_keeps_the_fixed_selector_constraint() {
    common::marked(&[(
        "m.hgl",
        r#"module m
fn other_entry<const K: i64, ...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        if valid(items[K].q.bid) || all_valid(items[0].q) {
            return items[1].q.bid #! phase/payload.unguarded TIME-4
        }
    }
}
fn other_child<const K: i64, ...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        if valid(items[0][0]) || valid(items[0][K]) {
            return items[0][1] #! phase/payload.unguarded TIME-1
        }
    }
}"#,
    )]);
}

/// GEN-7a, TYPE-9: a guard on another possible entry cannot force a
/// particular shape on this one (#3066).
#[test]
fn a_possible_entry_match_leaves_the_atomic_shape_open() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Quote { bid: i64
    ask: i64 }
struct Snapshot { q: atomic<Quote> }
struct Book { q: Quote }
fn read<const K: i64, ...Ts>(items: ...Ts) -> i64 {
    when valid(items[0].q) && valid(items[K].q.ask) && valid([]) {
        return items[0].q.bid
    }
}
fn same_key<const K: i64, ...Ts>(items: ...Ts) -> i64 {
    when valid(items[K].q) && valid(items[K].q.ask) && valid([]) {
        return items[K].q.bid #! phase/payload.unguarded TIME-1
    }
}
fn different(s: Snapshot, b: Book) -> i64 => read<1>(s, b)
fn same(b: Book) -> i64 => read<0>(b) #! phase/payload.unguarded TIME-1
"#,
    )]);
}

/// TIME-1, TYPE-9: an admitted child's own payload needs no second
/// temporal step. An endpoint below it does (#3066).
#[test]
fn deferred_all_valid_counts_temporal_steps() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Quote { bid: i64 }
struct Book { q: atomic<Quote>
    marker: i64 }
fn read<...Ts>(items: ...Ts) -> i64 {
    when all_valid(items[0]) && valid(items[0].marker) && valid([]) {
        return items[0].q.bid
    }
}
fn wired(b: Book) -> i64 => read(b)
fn change<...Ts>(items: ...Ts) -> i64 {
    when all_valid(items[0]) && valid(items[0].marker) && valid([]) {
        let c = items[0].q.bid
        return delta_value(c) #! phase/payload.unguarded TIME-1
    }
}"#,
    )]);
}

/// TIME-1, TIME-7, ERR-14, TYPE-12: a field or index through a whole-input alias
/// selects a child of the same input (#3062).
#[test]
fn whole_window_input_aliases_keep_their_children() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Recent { w: rolling_window<i64, 3> }
struct Outer { r: Recent
    tag: i64 }
fn relay(d: Outer) -> Recent {
    when all_valid(d) && all_valid(d.r) {
        let v = d
        let b = v.r
        return b
    }
}
fn indexed(d: list<Recent, 2>) -> Recent {
    when all_valid(d) && all_valid(d[0]) {
        let v = d
        let b = v[0]
        return b
    }
}
fn admitted(d: Outer) -> Recent {
    when all_valid(d) {
        let v = d
        let b = v.r
        return b
    }
}
fn missing(d: Outer) -> Recent {
    when valid(d) {
        let v = d
        let b = v.r
        return b #! phase/payload.unguarded TIME-1
    }
}"#,
    )]);
}

/// TIME-1, TIME-4, ERR-14: a join may admit a read without proving
/// that a growing collection holds the child (#3066, review 14419).
#[test]
fn a_parent_guard_in_one_alternative_keeps_the_absence_check() {
    for (ty, child) in [("list<i64>", "xs[3]"), ("dict<str, i64>", r#"xs["a"]"#)] {
        for (out, fallible) in [("i64", false), ("result<i64, error>", true)] {
            for header in ["all_valid(xs)", "valid([])"] {
                let checked = common::module(&format!(
                    r#"fn f(xs: {ty}) -> {out} {{
    when {header} {{
        if all_valid(xs) || valid({child}) {{ return {child} }}
    }}
}}"#,
                ));
                assert_eq!(checked.summary(), NONE, "{}", checked.report);
                let mut reads = Vec::new();
                walk_statements(&body(&checked, "f").statements, &mut |value| {
                    if let ExprKind::CheckedChild {
                        result, admitted, ..
                    } = value.kind
                    {
                        reads.push((result, admitted));
                    }
                });
                assert_eq!(reads, [(fallible, true)], "{ty}, {out}, {header}");
            }
        }
    }
}

/// TYPE-9, GEN-7a: the explicitly admitted root can be atomic when
/// only another possible entry has a temporal child (#3066).
#[test]
fn a_possible_entry_match_leaves_an_admitted_root_atomic() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Quote { bid: i64
    ask: i64 }
fn f<const K: i64, ...Ts>(items: ...Ts) -> i64 {
    when valid(items[0]) && valid(items[K].ask) && valid([]) { return items[0].bid }
}
fn separate(a: atomic<Quote>, b: Quote) -> i64 => f<1>(a, b)
fn same(a: Quote) -> i64 => f<0>(a) #! phase/payload.unguarded TIME-1
fn reversed<const K: i64, ...Ts>(items: ...Ts) -> i64 {
    when valid(items[K]) && valid(items[0].ask) && valid([]) { return items[K].bid }
}
fn reversed_separate(a: Quote, b: atomic<Quote>) -> i64 => reversed<1>(a, b)
fn reversed_same(a: Quote) -> i64 => reversed<0>(a) #! phase/payload.unguarded TIME-1
fn known<...Ts>(items: ...Ts) -> i64 {
    when valid(items[0]) && valid(items[0].ask) && valid([]) {
        return items[0].bid #! phase/payload.unguarded TIME-1
    }
}"#,
    )]);
}

/// TIME-1, TIME-7, FN-19, ERR-14, TYPE-12: a homogeneous pack gives the element
/// type needed to follow an alias through its field (#3062).
#[test]
fn a_homogeneous_window_input_keeps_its_origin_before_fitting() {
    let source = r#"module m
struct Recent { w: rolling_window<i64, 3> }
struct Outer { r: Recent
    tag: i64 }
fn relay(d: ...Outer) -> Recent {
    when all_valid(d[0]) && all_valid(d[0].r) {
        let v = d[0]
        let b = v.r
        return b
    }
}
fn wired(a: Outer) -> Recent => relay(a)
fn admitted(d: ...Outer) -> Recent {
    when all_valid(d[0]) {
        let v = d[0]
        let b = v.r
        return b
    }
}
fn missing(d: ...Outer) -> Recent {
    when valid(d[0]) {
        let v = d[0]
        let b = v.r
        return b #! phase/payload.unguarded TIME-1
    }
}
fn guarded_later(d: ...Outer) -> Recent {
    when valid([]) {
        let v = d[0]
        if all_valid(d[0]) {
            let b = v.r
            return b
        }
    }
}
fn unguarded(d: ...Outer) -> Outer {
    when valid([]) {
        let v = d[0]
        return v #! phase/payload.unguarded TIME-4
    }
}"#;
    for index in ["0", "-1"] {
        // ERR-14: the `let` holds the endpoint, and its use is judged (#5218).
        common::marked(&[("m.hgl", &source.replace("[0]", &format!("[{index}]")))]);
    }
}

/// ERR-14, FN-19, TIME-4: an inferred `let` of a whole pack entry holds its
/// endpoint, whatever the entry's type. Nothing is read there, each operation
/// takes the name, and a guard on either name holds for both (#5246).
#[test]
fn an_inferred_let_of_a_pack_entry_holds_its_endpoint() {
    let source = r#"module m
struct Recent { w: rolling_window<i64, 3> }
struct Outer { r: Recent
    tag: i64 }
struct Quote { bid: i64
    ask: i64 }
fn windowed(d: ...Outer) -> Recent {
    when valid([]) {
        let v = d[0]
        if all_valid(v) && all_valid(v.r) { return v.r }
    }
}
fn scalar(d: ...i64) -> i64 {
    when valid([]) {
        let v = d[0]
        if valid(v) { return d[0] }
        if valid(d[0]) { return v }
    }
}
fn whole(d: ...Quote) -> i64 {
    when valid([]) {
        let v = d[0]
        let again = v
        if all_valid(again) {
            let q: Quote = v
            return q.ask
        }
    }
}
fn child(d: ...Quote) -> i64 {
    when valid([]) {
        let v = d[0]
        if valid(v.bid) { return d[0].bid }
        if valid(d[0].bid) { return v.bid }
    }
}
fn asked(d: ...i64) -> bool {
    when valid([]) {
        let v = d[0]
        if is_active(v) && last_modified(v) == null { return modified(v) }
    }
}
fn changed(d: ...i64) -> delta<i64> {
    when valid([]) {
        let v = d[0]
        if valid(v) { return delta_value(v) }
    }
}
fn ticked(d: ...signal) -> bool {
    when valid([]) {
        let v = d[0]
        return modified(v)
    }
}
fn in_function(d: ...i64) -> i64 {
    when valid([]) {
        let v = d[0]
        return (fn() -> i64 {
            if valid(v) { return d[0] }
            return 0
        })()
    }
}
fn present(d: ...i64?) -> i64 {
    when valid(d[0]) {
        let v = d[0]
        if v != null { return v }
        return 0
    }
}
fn unguarded(d: ...i64) -> i64 {
    when valid([]) {
        let v = d[0]
        return v #! phase/payload.unguarded TIME-4
    }
}
fn sibling(d: ...Quote) -> i64 {
    when valid([]) {
        let v = d[0]
        if valid(v.bid) { return v.ask } #! phase/payload.unguarded TIME-1
    }
}
fn no_children(d: ...i64) -> bool {
    when valid([]) {
        let v = d[0]
        return all_valid(v) #! phase/endpoint.argument TIME-9
    }
}
fn starting(d: ...i64) -> i64 {
    start {
        let v = d[0]
        let n: i64 = v #! phase/input.lifecycle TIME-5
    }
    when { return 1 }
}
fn windowed_one(a: Outer) -> Recent => windowed(a)
fn scalar_one(a: i64) -> i64 => scalar(a)
fn whole_one(a: Quote) -> i64 => whole(a)
fn child_one(a: Quote) -> i64 => child(a)
fn asked_one(a: i64) -> bool => asked(a)
fn ticked_one(a: signal) -> bool => ticked(a)
fn in_function_one(a: i64) -> i64 => in_function(a)
fn present_one(a: i64?) -> i64 => present(a)
"#;
    for index in ["0", "-1"] {
        common::marked(&[("m.hgl", &source.replace("[0]", &format!("[{index}]")))]);
    }
}

/// GEN-7, ERR-14, FN-19: the same where only an instance says what the entry
/// is or which one it is. The declaration leaves the entry's shape to it.
#[test]
fn a_held_entry_of_a_type_pack_waits_for_its_instance() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Quote { bid: i64
    ask: i64 }
fn scalar<...Ts>(d: ...Ts) -> i64 {
    when valid([]) {
        let v = d[0]
        if valid(v) { return v }
    }
}
fn child<...Ts>(d: ...Ts) -> i64 {
    when valid([]) {
        let v = d[0]
        if valid(v.bid) { return v.bid }
    }
}
fn bound<...Ts>(d: ...Ts) -> i64 {
    when valid([]) {
        let v = d[0]
        let b = v.bid
        if valid(d[0].bid) { return b }
    }
}
fn named<...Ts>(d: ...{Ts}) -> i64 {
    when valid([]) {
        let v = d["a"]
        if valid(d["a"]) { return v }
    }
}
fn chosen<const K: i64>(d: ...i64{2}) -> i64 {
    when valid([]) {
        let v = d[K]
        if valid(v) { return v }
    }
}
fn sliced(d: ...i64{2}) -> i64 {
    when valid([]) {
        let v = d[1:][0]
        if valid(v) { return v }
    }
}
fn unguarded<...Ts>(d: ...Ts) -> i64 {
    when valid([]) {
        let v = d[0]
        return v #! phase/payload.unguarded TIME-4
    }
}
fn scalar_one(a: i64) -> i64 => scalar(a)
fn child_one(a: Quote) -> i64 => child(a)
fn bound_one(a: Quote) -> i64 => bound(a)
fn named_one(a: i64) -> i64 => named(a: a)
fn chosen_one(a: i64, b: i64) -> i64 => chosen<1>(a, b)
fn sliced_one(a: i64, b: i64) -> i64 => sliced(a, b)
"#,
    )]);
}

/// ERR-14, FN-19: no statement of an instance stands for the `let`, and a use
/// of the name is a read of the entry's own input.
#[test]
fn an_instance_reads_a_held_entry_where_it_is_used() {
    let checked = common::marked(&[(
        "m.hgl",
        r#"module m
fn second(d: ...i64) -> i64 {
    when {
        let v = d[1]
        return v
    }
}
fn wired(a: i64, b: i64) -> i64 => second(a, b)
"#,
    )]);
    assert_eq!(
        instance_returned(&checked, "second").kind,
        ExprKind::Local(1)
    );
}

/// ERR-12, ERR-14, FN-19, TIME-1, TIME-9: after a null test on a `let` that
/// holds a pack entry, an anonymous function reading only a child captures the
/// entry as an endpoint, while one reading the binding itself captures it by
/// value.
#[test]
fn a_narrowed_held_pack_entry_captures_its_endpoint_for_a_child() {
    let checked = common::marked(&[(
        "m.hgl",
        r#"module m
struct Quote {
    bid: f64
    ask: f64
}
struct Book {
    quote: Quote
}
fn read_bid(quotes: ...Quote?) -> f64 {
    when valid(quotes[0]) && valid(quotes[0].bid) {
        let q = quotes[0]
        if q != null {
            return (fn() -> f64 => q.bid)()
        }
    }
}
fn read_whole(books: ...Book?) -> Book {
    when all_valid(books[0]) {
        let q = books[0]
        if q != null {
            return (fn() -> Book => q)()
        }
    }
}
fn wired_bid(q: Quote?) -> f64 => read_bid(q)
fn wired_whole(b: Book?) -> Book => read_whole(b)
"#,
    )]);
    common::monomorphise(&checked.program);
    let capture_type = |name: &str| {
        let program = &checked.program;
        let module = program.module_index("m").expect("module m exists");
        let declaration = program.modules[module]
            .declarations
            .iter()
            .position(|declaration| declaration.name == name)
            .expect("the declaration exists");
        let made = program
            .instances()
            .of_declaration((module, declaration))
            .to_vec();
        let [made] = made[..] else {
            panic!("`{name}` has one instance");
        };
        let mut found = None;
        walk_statements(&program.instance(made).body().statements, &mut |expr| {
            if let ExprKind::Call {
                callee: Callee::Anonymous(function),
                ..
            } = &expr.kind
            {
                assert_eq!(function.captures.len(), 1);
                found = Some(function.capture_type(0).clone());
            }
        });
        found.expect("the hook calls an anonymous function")
    };
    assert!(
        matches!(
            capture_type("read_bid"),
            hgl_analyser::Type::Endpoint(ref inner)
                if matches!(inner.as_ref(), hgl_analyser::Type::Nullable(_))
        ),
        "child read must capture the pack entry's endpoint"
    );
    assert!(
        matches!(capture_type("read_whole"), hgl_analyser::Type::Nullable(_)),
        "whole read must capture the pack entry by value"
    );
}

/// TIME-1, TIME-4 and GEN-7a/l/p: opposite pack positions can guard
/// the same delta in a one-entry pack. Bounds can rule out that match.
#[test]
fn a_deferred_delta_join_checks_opposite_pack_positions() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Quote { bid: i64 }
fn read<...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        if valid(items[-1].bid) || valid(items[0].bid) { return delta_value(items[0].bid) }
    }
}
fn same(a: Quote) -> i64 => read(a)
fn apart(a: Quote, b: Quote) -> i64 => read(a, b) #! phase/payload.unguarded TIME-1

fn exact_two<...Ts{2}>(items: ...Ts) -> i64 {
    when valid([]) {
        if valid(items[-1].bid) || valid(items[0].bid) {
            return delta_value(items[0].bid) #! phase/payload.unguarded TIME-1
        }
    }
}"#,
    )]);
}

/// TIME-4 and GEN-7a: each alternative can admit the same concrete
/// child. Fitting checks both the selected entry and the child's index.
#[test]
fn a_deferred_join_waits_for_matching_entry_and_child_selectors() {
    common::marked(&[(
        "m.hgl",
        r#"module m
fn crossed<const K: i64, ...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        if valid(items[K][0]) || valid(items[0][K]) { return items[K][0] }
    }
}
fn crossed_same(xs: list<i64, 2>) -> i64 => crossed<0>(xs)
fn crossed_apart(xs: list<i64, 2>, ys: list<i64, 2>) -> i64 => crossed<1>(xs, ys) #! phase/payload.unguarded TIME-1

fn opposite<...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        if valid(items[0][0]) || valid(items[0][-1]) { return delta_value(items[0][0]) }
    }
}
fn opposite_same(xs: list<i64, 1>) -> i64 => opposite(xs)
fn opposite_apart(xs: list<i64, 2>) -> i64 => opposite(xs) #! phase/payload.unguarded TIME-1

struct Quote { bid: i64 }
fn all_or_child<const K: i64, ...Ts>(items: ...Ts) -> i64 {
    when valid([]) {
        if all_valid(items[0]) || valid(items[K].bid) { return delta_value(items[0].bid) }
    }
}
fn all_or_child_same(a: Quote) -> i64 => all_or_child<0>(a)
fn all_or_child_apart(a: Quote, b: Quote) -> i64 => all_or_child<1>(a, b) #! phase/payload.unguarded TIME-1

fn pick<const K: i64>(items: ...i64{2}) -> i64 {
    when valid([]) {
        if valid(items[-1]) || valid(items[K]) { return items[-1] }
    }
}
fn pick_same(a: i64, b: i64) -> i64 => pick<1>(a, b)
fn pick_apart(a: i64, b: i64) -> i64 => pick<0>(a, b) #! phase/payload.unguarded TIME-4
"#,
    )]);
}

/// GEN-7, EXPR-7, TIME-1, TIME-9, FN-16: a dependent dot path can name
/// an endpoint. A concrete constraint permits checking admission at declaration.
#[test]
fn dependent_dot_members_name_child_endpoints() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Quote {
    bid: i64
    ask: i64
}
struct Book { quote: Quote }

fn observed<T>(book: T) -> i64 requires T == Book {
    when valid(book.quote.bid) && valid([]) {
        let changed = modified(book.quote.bid)
        let last = last_modified(book.quote.bid)
        let change = delta_value(book.quote.bid)
        return book.quote.bid
    }
}
fn designated<T>(ref quote: T) -> ref i64 requires T in {Quote} {
    when { return quote.bid }
}
fn sibling<T>(quote: T) -> i64 requires T == Quote {
    when valid(quote.bid) && valid([]) { return quote.ask } #! phase/payload.unguarded TIME-1
}
fn unguarded<T>(quote: T) -> i64 requires T == Quote {
    when valid([]) { return quote.bid } #! phase/payload.unguarded TIME-1
}
fn ref_payload<T>(ref quote: T) -> i64 requires T == Quote {
    when { return quote.bid } #! phase/ref.read FN-16
}
fn atomic_property<T>(data: T) -> bool requires T in {bytes} {
    when { return valid(data.is_contiguous) } #! phase/endpoint.argument TIME-9
}

struct Buffer { data: bytes }

fn nested_atomic_property<T>(buffer: T) -> bool requires T == Buffer {
    when { return valid(buffer.data.is_contiguous) } #! phase/endpoint.argument TIME-9
}
fn scalar_all_valid<T>(quote: T) -> bool requires T == Quote {
    when { return all_valid(quote.bid) } #! phase/endpoint.argument TIME-9
}

fn observe(book: Book) -> i64 => observed<Book>(book)
fn designate(quote: Quote) -> i64 => designated<Quote>(quote)
"#,
    )]);
}

/// GEN-7, GEN-19, TIME-1, TIME-9, FN-16: dependent child paths retain
/// brackets, recognize constant member calls, and prove known ancestors.
#[test]
fn dependent_child_paths_keep_selectors_and_ancestor_guards() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Quote { bid: i64 }
struct Book { quotes: list<Quote, 2> }
struct Wrap<T> { item: T }

fn indexed<T>(book: T) -> i64 requires T == Book {
    when valid(book.quotes[0]) && valid(book.quotes[0].bid) && valid([]) {
        return book.quotes[0].bid
    }
}

fn indexed_ref<T>(ref book: T) -> ref Quote requires T == Book {
    when { return book.quotes[0] }
}
fn named<T>(quote: T) -> i64 requires T == Quote {
    when valid(quote.bid) && valid([]) { return getattr_(quote, "bid") }
}
fn ancestor<T>(w: Wrap<T>) -> i64 requires T == Quote {
    when valid(w.item.bid) && valid([]) {
        let change = delta_value(w.item)
        return 1
    }
}

fn read_index(book: Book) -> i64 => indexed<Book>(book)
fn read_reference(book: Book) -> Quote => indexed_ref<Book>(book)
fn read_named(quote: Quote) -> i64 => named<Quote>(quote)
fn read_ancestor(w: Wrap<Quote>) -> i64 => ancestor<Quote>(w)
"#,
    )]);
}

/// ERR-14, FN-14 (#2886): a direct call can compare a guarded child with
/// null using the same read as the hook that calls it.
#[test]
fn guarded_child_can_be_compared_with_null_inside_a_direct_call() {
    for (field, comparison, reversed) in [
        ("list<i64>?", "h.parts == null", false),
        ("list<i64>", "h.parts == null", false),
        ("list<i64>?", "null == h.parts", true),
        ("list<i64>", "null == h.parts", true),
    ] {
        let checked = common::module(&format!(
            r#"
struct Bundle {{ parts: {field} }}
fn direct(h: Bundle) -> bool {{
    when valid(h.parts) {{ return {comparison} }}
}}
fn captured(h: Bundle) -> bool {{
    when valid(h.parts) {{ return (fn() -> bool {{ return {comparison} }})() }}
}}
"#,
        ));
        assert!(checked.summary().is_empty(), "{field}: {}", checked.report);
        let ExprKind::Call {
            callee: Callee::Anonymous(function),
            ..
        } = &returned(&checked, "captured").kind
        else {
            panic!("the hook returns the direct call");
        };
        let [
            Stmt::Return {
                value: Some(captured),
                ..
            },
        ] = function.body.statements.as_slice()
        else {
            panic!("the direct call returns the null comparison");
        };
        for comparison in [returned(&checked, "direct"), captured] {
            let ExprKind::Binary {
                operator: BinaryOperator::Equal,
                left,
                right,
                ..
            } = &comparison.kind
            else {
                panic!("expected a null comparison for {field}: {comparison:?}");
            };
            let child = if reversed { right } else { left };
            assert!(matches!(child.ty, hgl_analyser::Type::Nullable(_)));
        }
    }
}

/// EXPR-1, TIME-4: grouping and expression blocks preserve the field
/// selected by a validity guard.
#[test]
fn guarded_fields_read_through_groups_and_branch_blocks() {
    let checked = module(
        "struct Quote { bid: i64
    ask: i64 }
fn grouped(quote: Quote) -> i64 {
    when valid(quote.bid) { return (quote.bid) + 2 }
}
fn branch(quote: Quote, choose: bool) -> i64 {
    when valid(quote.bid) { return if choose { 5 } else { quote.bid } }
}
",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// ERR-14, GEN-7, TIME-1, TIME-9: the alias guard admits known ancestors
/// even when the instance still has to supply the field's position.
#[test]
fn a_dependent_child_alias_admits_its_known_ancestors() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Quote {
    bid: i64
    ask: i64
}
struct OtherQuote {
    ask: i64
    bid: i64
}
struct Wrap<T> { item: T }

fn held<T>(w: Wrap<T>) -> i64 requires T == Quote {
    when valid([]) {
        let b = w.item.bid
        if valid(b) {
            let change = delta_value(w.item)
            return 1
        }
    }
}
fn open_path<T>(w: Wrap<T>) -> i64 requires T in {Quote, OtherQuote} {
    when valid([]) {
        let b = w.item.bid
        if valid(b) {
            let change = delta_value(w.item)
            return 1
        }
    }
}
fn sibling<T>(w: Wrap<T>) -> i64 requires T == Quote {
    when valid([]) {
        let b = w.item.bid
        if valid(b) { return w.item.ask } #! phase/payload.unguarded TIME-1
    }
}
fn read_held(w: Wrap<Quote>) -> i64 => held<Quote>(w)
fn read_open_path(w: Wrap<OtherQuote>) -> i64 => open_path<OtherQuote>(w)
"#,
    )]);
}

/// GEN-7, GEN-8c, GEN-19b, TIME-9: both the receiver and the name can
/// await fitting. A fitted name still has to identify an existing field.
#[test]
fn a_generic_field_name_on_a_generic_input_names_a_child() {
    let declaration = r#"
struct Quote {
    bid: i64
    f: i64
}
fn by_name<T, const f: str>(q: T) -> i64 requires T in struct {
    when valid(getattr_(q, f)) && valid([]) { return getattr_(q, f) }
}
"#;
    let accepted = common::module(&format!(
        "{declaration}fn use_name(q: Quote) -> i64 => by_name<Quote, \"bid\">(q)\n"
    ));
    assert!(accepted.summary().is_empty(), "{}", accepted.report);

    let rejected = common::module(&format!(
        "{declaration}fn use_name(q: Quote) -> i64 => by_name<Quote, \"missing\">(q)\n"
    ));
    assert!(
        rejected
            .summary()
            .iter()
            .any(|report| report.contains("name/member.unknown EXPR-7")),
        "{}",
        rejected.report
    );
}

/// TYPE-9, TIME-1, TIME-9, ERR-12 (#1605): a `V?` has V's children. A test
/// against null proves no child valid, and needs no `all_valid` itself.
#[test]
fn a_nullable_with_children_is_guarded_as_its_payload() {
    let quote = "struct Quote {\n    bid: i64\n    ask: i64\n}\n";
    let summary = |body: &str| module(&format!("{quote}{body}\n")).summary();
    for accepted in [
        "fn f(q: Quote?) -> i64 { when valid(q.ask) { return q.ask } }",
        "fn f(q: Quote?) -> i64 { when all_valid(q) && q != null { return q.ask } }",
        "fn f(q: Quote?) -> bool { when { return q != null } }",
        "fn f(q: Quote?) -> bool { when { return null == q } }",
        "fn f(q: tuple<i64, i64>?) -> i64 { when valid(q[1]) { return q[1] } }",
        "fn f(q: list<i64>?) -> bool { when all_valid(q) { return true } }",
        "fn f(q: dict<str, i64>?) -> bool { when all_valid(q) { return true } }",
        "fn f(q: list<Quote?, 2>) -> bool { when all_valid(q[0]) {\n var held: Quote? = q[0]\n return held == null } }",
        "fn f(x: i64) -> Quote? { inject out\n when { invalidate(out.bid) } }",
        "fn f<T>(q: T?) -> i64 requires T in struct { when all_valid(q) { return 1 } }\nfn used(q: Quote?) -> i64 => f(q)",
        "fn f<T>(q: T?) -> bool requires T in struct { when { return q == null } }\nfn used(q: Quote?) -> bool => f(q)",
        "fn f<T>(q: T?) -> bool { when { return q == null } }\nfn used(q: Quote?) -> bool => f(q)",
        "fn f<T>(q: T?) -> bool { when {\n var held: T? = q\n return held == null } }\nfn used(q: i64?) -> bool => f(q)",
        // TIME-1, TIME-7: forwarding the nullable endpoint reads no whole value.
        "fn f(q: Quote?) -> Quote? { when { return q } }",
    ] {
        assert_eq!(summary(accepted), NONE, "{accepted}");
    }
    for (rejected, code) in [
        (
            "fn f(q: Quote?) -> i64 { when q != null { return q.ask } }",
            "payload.unguarded",
        ),
        (
            "fn f(q: Quote?) -> i64 { when valid(q.bid) { return q.ask } }",
            "payload.unguarded",
        ),
        (
            "fn f(q: Quote?) -> i64 { when {\n if q == null { return -1 }\n return q.ask } }",
            "payload.unguarded",
        ),
        (
            "fn f(q: Quote?) -> Quote? { when {\n var held = q\n return held\n } }",
            "payload.unguarded",
        ),
        (
            "fn f(q: Quote?) -> bool { when valid([]) { return q == null } }",
            "payload.unguarded",
        ),
        (
            "fn f(q: list<Quote?, 2>) -> bool { when all_valid(q) {\n var held: Quote? = q[0]\n return held == null } }",
            "payload.unguarded",
        ),
        (
            "fn f(q: set<str>?) -> bool { when all_valid(q) { return true } }",
            "endpoint.argument",
        ),
        // GEN-7q.4: the `requires` makes `T?` a type with children, so its
        // declaration is judged.
        (
            "fn f<T>(q: T?) -> bool requires T in struct { when {\n var held: T? = q\n return held == null } }",
            "payload.unguarded",
        ),
        // GEN-7q.3: the instance is judged where nothing says what `T` is.
        (
            "fn f<T>(q: T?) -> bool { when {\n var held: T? = q\n return held == null } }\nfn used(q: Quote?) -> bool => f(q)",
            "payload.unguarded",
        ),
        (
            "fn f<T>(q: dict<str, T?>) -> bool { when all_valid(q) {\n var held: T? = q[\"a\"]\n return held == null } }\nfn used(q: dict<str, Quote?>) -> bool => f(q)",
            "payload.unguarded",
        ),
        // GEN-7q: nothing in the declaration makes `T` a type with children.
        (
            "fn f<T>(q: T?) -> i64 { when all_valid(q) { return 1 } }",
            "endpoint.argument",
        ),
    ] {
        let found = summary(rejected);
        assert!(
            found.len() == 1 && format!("{found:?}").contains(code),
            "{rejected}: {found:?}"
        );
    }
}

/// GEN-7q (I12), TIME-1: "`all_valid(rows)`, one level deep, does not give"
/// the `all_valid` a whole read of a composite child needs. A generic hook
/// cannot say what its child is, so each instance is judged as the node
/// written with that type is, whichever way the child is read.
#[test]
fn a_generic_child_read_whole_is_judged_in_each_instance() {
    let entry = "d: dict<str, T>";
    // The inputs, the guard, the read, and whether it takes a value (ERR-14).
    for (inputs, guard, read, value) in [
        (entry, "all_valid(d)", "var held: T? = d[\"a\"]", true),
        (
            entry,
            "all_valid(d)",
            "let child = d[\"a\"]\n var held: T? = child",
            true,
        ),
        (
            entry,
            "all_valid(d)",
            "var held = (fn() -> T? { return d[\"a\"] })()",
            true,
        ),
        (entry, "valid(d[\"a\"])", "var held: T? = d[\"a\"]", true),
        ("d: list<T>", "all_valid(d)", "var held: T? = d[0]", true),
        ("d: list<T, 2>", "all_valid(d)", "var held: T? = d[0]", true),
        (
            "d: tuple<T, i64>",
            "all_valid(d)",
            "var held: T? = d[0]",
            true,
        ),
        (
            "d: Holder<T>",
            "all_valid(d)",
            "var held: T? = d.item",
            true,
        ),
        // The reproducers of #2923. TIME-7 has such a `return` pass its child
        // on (#2417): only that the instance and the plain node agree is held.
        (entry, "all_valid(d)", "return d[\"a\"]", false),
        ("d: list<T>", "all_valid(d)", "return d[0]", false),
        // The same through an inferred `let`.
        (
            entry,
            "all_valid(d)",
            "let held = d[\"a\"]\n return held",
            false,
        ),
        (
            "d: list<T>",
            "all_valid(d)",
            "let held = d[0]\n return held",
            false,
        ),
    ] {
        let end = if value { "\n return held" } else { "" };
        let body = format!("({inputs}) -> T? {{\n when {guard} {{\n {read}{end}\n }}\n}}\n");
        let structs = "struct Quote { bid: f64\n ask: f64 }\nstruct Holder<T> { item: T }\n";
        for (ty, composite) in [
            ("Quote", true),
            ("tuple<i64, i64>", true),
            ("list<i64, 2>", true),
            ("i64", false),
            ("dict<str, i64>", false),
        ] {
            let given = inputs.replace('T', ty);
            let plain = module(&format!("{structs}fn take{}", body.replace('T', ty)));
            let generic = module(&format!(
                "{structs}fn take<T>{body}fn used({given}) -> {ty}? => take(d)\n"
            ));
            let case = format!(
                "{inputs} {guard} {read} {ty}:\n{}\n{}",
                plain.report, generic.report
            );
            for checked in [&plain, &generic] {
                for report in checked.summary() {
                    assert!(report.ends_with("phase/payload.unguarded TIME-1"), "{case}");
                }
                if value || !composite {
                    assert_eq!(!checked.summary().is_empty(), composite, "{case}");
                }
            }
            assert_eq!(
                plain.summary().is_empty(),
                generic.summary().is_empty(),
                "{case}"
            );
        }
    }
}

/// GEN-7q.3, TIME-1, TIME-9: the nullable mark can come from the
/// declaration or the argument. Only the child's own guard admits it whole.
#[test]
fn a_generic_nullable_composite_child_needs_its_own_all_valid() {
    for payload in ["Quote", "tuple<i64, i64>", "list<i64, 2>"] {
        let nullable = format!("{payload}?");
        for (child, given) in [("T?", payload), ("T", nullable.as_str())] {
            for guarded in [false, true] {
                // GEN-7q.2: the declaration must justify asking all_valid of T.
                let (requires, guard) = if guarded {
                    (format!(" requires T == {given}"), "all_valid(rows[0])")
                } else {
                    (String::new(), "all_valid(rows)")
                };
                let source = format!(
                    "struct Quote {{ bid: f64
    ask: f64 }}
fn take<T>(rows: list<{child}, 2>) -> bool{requires} {{
    when {guard} {{
        var held: {child} = rows[0]
        return true
    }}
}}
fn used(rows: list<{nullable}, 2>) -> bool => take<{given}>(rows)
"
                );
                let checked = module(&source);
                let summary = checked.summary();
                if guarded {
                    assert!(summary.is_empty(), "{source}{}", checked.report);
                } else {
                    assert_eq!(summary.len(), 1, "{source}{}", checked.report);
                    assert!(
                        summary[0].ends_with("phase/payload.unguarded TIME-1"),
                        "{source}{}",
                        checked.report
                    );
                }
            }
        }
    }
}

/// GEN-7q, TIME-9, TIME-1: a hook that only names a generic child reads
/// none, and a read at an index known when it runs is checked then.
#[test]
fn a_generic_child_that_is_named_or_checked_when_it_runs_is_accepted() {
    let checked = module(concat!(
        "struct Quote { bid: f64\n ask: f64 }\n",
        "fn seen<T>(d: dict<str, T>) -> bool {\n",
        "    when {\n",
        "        let held = d[\"a\"]\n",
        "        return valid(held) && modified(d[\"a\"])\n",
        "    }\n",
        "}\n",
        "fn at<T>(xs: list<T>, i: i64) -> T? {\n",
        "    when all_valid(xs) && valid(i) { return xs[i] }\n",
        "}\n",
        "fn seen_quote(d: dict<str, Quote>) -> bool => seen(d)\n",
        "fn quote_at(xs: list<Quote>, i: i64) -> Quote? => at(xs, i)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-7 D1, TIME-1, FN-16.
#[test]
fn dependent_payload_reads_stop_at_the_temporal_child() {
    let checked = common::module(
        r#"export struct Share { id: i64 }
export struct Book {
    share: atomic<Share>
    recent: rolling_window<i64, 3>
}
export fn unguarded_atomic<T>(book: T) -> i64 requires T == Book {
    when valid([]) { return book.share.id }
}
export fn ref_window<T>(ref book: T) -> i64 requires T == Book {
    when valid(book) { return book.recent[0] }
}
"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:29 phase/payload.unguarded TIME-1",
            "m.hgl:11:31 phase/ref.read FN-16"
        ],
        "{}",
        checked.report
    );
}

/// GEN-7b, GEN-19, TIME-9: a struct bound leaves the field to the instance.
#[test]
fn dependent_selectors_name_the_guarded_child() {
    let checked = common::module(
        r#"export struct Quote { bid: i64 }
export struct Book {
    quote: Quote
    quotes: list<Quote, 1>
}
export fn chained_selectors<T>(book: T) -> i64 requires T == Book {
    when valid(getattr_(book.quote, "bid")) && valid(getitem_(book.quotes, 0)) {
        return book.quote.bid
    }
}
export fn open_selector<T>(quote: T) -> bool requires T in struct {
    when { return valid(getattr_(quote, "bid")) }
}
fn quote_has_bid(quote: Quote) -> bool => open_selector(quote)
export fn symmetric_child<T>(book: T) -> i64 requires Book == T {
    when valid(book.quote.bid) { return book.quote.bid }
}
export fn linked_child<T, U>(book: T) -> i64 requires T == U && U == Book {
    when valid(book.quote.bid) { return book.quote.bid }
}
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-7b, GEN-19, TIME-9: naming an endpoint still requires a known getter.
#[test]
fn an_unbounded_selector_rejects_where_declared() {
    let checked = common::module(
        r#"export fn open_selector<T>(quote: T) -> bool {
    when { return valid(getattr_(quote, "bid")) }
}
"#,
    );
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "operator/operator.no_candidate");
}

/// GEN-7, GEN-17, TIME-9.
#[test]
fn all_valid_defers_a_pack_member_until_specialization() {
    let checked = common::module(
        r#"const ZERO: i64 = 0
export struct Holder<U> { inner: U }
export fn pack_child<T, ...Ts{1:*}>(x: T, rest: ...Ts) -> bool requires T == Holder<Ts[ZERO]> {
    when { return all_valid(x.inner) }
}
"#,
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-14, GEN-17, ERR-9.
#[test]
fn invalid_pack_key_in_requirement_finishes() {
    let checked = common::module(
        r#"export struct Holder<U> { inner: U }
export fn pack_child<T, ...Ts{1:*}>(x: T, rest: ...Ts) -> bool requires T == Holder<Ts[0]> {
    when { return all_valid(x.inner) }
}
"#,
    );
    assert!(
        checked
            .summary()
            .iter()
            .any(|line| line.contains("type/generic.argument_kind GEN-14")),
        "{}",
        checked.report
    );
}

/// GEN-7 D1, FN-15, TYPE-24.
#[test]
fn singleton_bytes_properties_are_read_only() {
    let checked = common::module(
        r#"const fn flip(var flag: bool) { flag = !flag }
export const fn touch_bytes<T>(var data: T) requires T == bytes {
    flip(data.is_contiguous)
}
export struct Buffer { data: bytes }
export const fn touch_buffer<T>(var b: T) requires T == Buffer {
    flip(b.data.is_contiguous)
}
"#,
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:10 name/binding.immutable TYPE-24",
            "m.hgl:8:10 name/binding.immutable TYPE-24"
        ],
        "{}",
        checked.report
    );
}

/// GEN-19b, GEN-8c, TIME-9: only the field name awaits the instance.
#[test]
fn concrete_generic_field_name() {
    common::marked(&[(
        "m.hgl",
        r#"module m
struct Quote { bid: i64 }
struct Book {
    quote: Quote
    prices: list<i64, 2>
}
fn concrete_ancestor<const f: str>(q: Quote) -> i64 {
    when valid([]) {
        let b = getattr_(q, f)
        if valid(b) {
            let change = delta_value(q)
            return 1
        }
    }
}
fn concrete_chained<const f: str>(book: Book) -> i64 {
    when valid(getattr_(book, f).bid) && valid([]) {
        return getattr_(book, f).bid
    }
}
fn indexed<const f: str>(book: Book) -> i64 {
    when valid(getattr_(book, f)[0]) && valid([]) { return getattr_(book, f)[0] }
}
fn price(book: Book) -> i64 => indexed<"prices">(book)
fn bid(book: Book) -> i64 => concrete_chained<"quote">(book)
fn ancestor(q: Quote) -> i64 => concrete_ancestor<"bid">(q)
"#,
    )]);
}

/// GEN-19b, GEN-7a, TIME-9: `getattr_(items["q"], "bid")` is the child that
/// `items["q"].bid` is, of a pack entry whose type the instance gives. Either
/// spelling guards the other, and a sibling stays unguarded (#3029).
#[test]
fn a_member_call_on_a_pack_entry_is_guarded_as_its_dot_form() {
    let source = |guard: &str, read: &str, given: &str| {
        format!(
            "struct Quote {{ bid: i64\n ask: i64 }}\n\
             fn f<...As>(items: ...{{As}}) -> i64 {{\n\
             when {guard} {{ return {read} }}\n}}\n\
             fn wired(x: {given}) -> i64 => f(q: x)\n"
        )
    };
    let (call, dot) = ("getattr_(items[\"q\"], \"bid\")", "items[\"q\"].bid");
    for guard in ["valid", "modified"] {
        for (guarded, read) in [(call, call), (call, dot), (dot, call), (dot, dot)] {
            let guard = format!("{guard}({guarded}) && valid({guarded})");
            let checked = common::module(&source(&guard, read, "Quote"));
            assert_eq!(checked.summary(), NONE, "{guard}: {}", checked.report);
        }
    }
    let sibling = common::module(&source(
        &format!("valid({call})"),
        "getattr_(items[\"q\"], \"ask\")",
        "Quote",
    ));
    assert_eq!(
        sibling.summary(),
        ["m.hgl:5:50 phase/payload.unguarded TIME-1"],
        "{}",
        sibling.report
    );
    // The instance judges the entry it selects, as it does for the dot.
    for guarded in [call, dot] {
        let checked = common::module(&source(&format!("valid({guarded})"), "1", "i64"));
        assert_eq!(
            checked.summary(),
            ["m.hgl:7:28 name/member.unknown EXPR-7"],
            "{}",
            checked.report
        );
    }
}

/// TIME-1, GEN-7: "A read at an index not known when the program is compiled
/// is checked when it runs", so one of a pack entry waits for the instance,
/// which knows what the entry is (#2971).
#[test]
fn a_pack_entrys_child_at_a_live_index_waits_for_its_instance() {
    let generic = concat!(
        "fn r<...As>(at: i64, items: ...As) -> i64 {\n",
        "    when valid(at) { return items[0][at] }\n",
        "}\n",
    );
    let accepted = module(&format!(
        "{generic}fn listed(at: i64, x: list<i64>) -> i64 => r(at, x)\n\
         fn fixed(at: i64, x: list<i64, 2>) -> i64 => r(at, x)\n"
    ));
    assert_eq!(accepted.summary(), NONE, "{}", accepted.report);
    for (given, reports) in [
        ("atomic<list<i64>>", &["phase/payload.unguarded TIME-4"][..]),
        ("tuple<i64, i64>", &["type/tuple.index EXPR-7"]),
    ] {
        let checked = module(&format!(
            "{generic}fn wired(at: i64, x: {given}) -> i64 => r(at, x)\n"
        ));
        let found = checked.summary();
        assert_eq!(found.len(), reports.len(), "{}", checked.report);
        for (found, report) in found.iter().zip(reports) {
            assert!(found.ends_with(report), "{}", checked.report);
        }
    }
    // A constant index names its child, which nothing here admits.
    let constant = module(concat!(
        "fn r<...As>(at: i64, items: ...As) -> i64 {\n",
        "    when valid(at) { return items[0][1] }\n",
        "}\n",
        "fn begun<...As>(at: i64, items: ...As) -> i64 {\n",
        "    start { let x = items[0][at] }\n",
        "    when valid(at) { return at }\n",
        "}\n",
    ));
    assert_eq!(
        constant.summary(),
        [
            "m.hgl:3:29 phase/payload.unguarded TIME-4",
            "m.hgl:6:21 phase/input.lifecycle TIME-5",
            "m.hgl:6:30 phase/input.lifecycle TIME-5",
        ],
        "{}",
        constant.report
    );
}
