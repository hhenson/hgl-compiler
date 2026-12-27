//! GEN-7e, GEN-19d: how the analyser binds a written index in each instance.

#[path = "analyser/common/mod.rs"]
mod common;

use hgl_analyser::Type;
use hgl_analyser::hir::{Callee, ExprKind, Node, Value, ValueCategory, walk_statement_nodes};

/// GEN-19d: list instances read element 1 even if a program candidate
/// would return 0. A scalar instance still calls that candidate.
#[test]
fn a_list_instance_reads_the_element() {
    let checked = common::marked(&[(
        "m.hgl",
        r#"module m
impl const fn getitem_<C>(container: C, key: i64) -> i64 => 0
const fn second<C>(xs: C) -> i64 => getitem_(xs, 1)
fn wired<C>(xs: C) -> i64 => getitem_(xs, 1)
const fn value(xs: list<i64>) -> i64 => second(xs)
const fn scalar(x: i64) -> i64 => second(x)
fn graph(xs: list<i64, 2>) -> i64 => wired(xs)
"#,
    )]);
    let program = &checked.program;
    common::monomorphise(program);
    let module = program.module_index("m").unwrap();
    for (name, category, calls) in [
        ("second", ValueCategory::Value, 1),
        ("wired", ValueCategory::Connection, 0),
    ] {
        let declaration = program.modules[module]
            .declarations
            .iter()
            .position(|d| d.name == name)
            .unwrap();
        let mut indices = Vec::new();
        let mut candidates = 0;
        for &id in program.instances().of_declaration((module, declaration)) {
            let instance = program.instance(id);
            walk_statement_nodes(&instance.body().statements, &mut |node| {
                if let Node::Expression(value) = node {
                    match &value.kind {
                        ExprKind::Index { base, index } => {
                            assert!(matches!(base.ty, Type::List { .. }));
                            assert!(matches!(index.kind, ExprKind::Literal(Value::Int(1))));
                            indices.push(value.category);
                        }
                        ExprKind::Call {
                            callee: Callee::Candidate { .. },
                            ..
                        } => {
                            assert_eq!(instance.signature().parameters[0].ty.to_string(), "i64");
                            candidates += 1;
                        }
                        _ => {}
                    }
                }
            });
        }
        assert_eq!(indices, [category], "{name}");
        assert_eq!(candidates, calls, "{name}");
    }
}

/// GEN-7e, GEN-19d, EXPR-7: a program candidate cannot hide a list's
/// bounds or element type, even with a named key or a late graph operand.
#[test]
fn list_reads_are_checked_at_the_making_call() {
    common::marked(&[(
        "m.hgl",
        r#"module m
impl const fn getitem_<C>(container: C, key: i64) -> i64 => 0
const fn second<C>(xs: C) -> i64 => getitem_<C, i64, i64>(key: 1, container: xs)
fn wired<C>(xs: C) -> i64 => getitem_(xs, 1)
const fn value(xs: list<i64, 1>) -> i64 => second(xs) #! type/list.index EXPR-7
fn graph(xs: list<i64, 1>) -> i64 => wired(xs) #! type/list.index EXPR-7
const fn wrong(xs: list<str>) -> i64 => second(xs) #! type/type.mismatch EXPR-5
fn text(xs: list<str, 2>) -> i64 => wired(xs) #! type/type.mismatch EXPR-5
operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => true
impl fn predicate(input: i64) -> bool { when { return input > 0 } }
fn settled<T>(const input: T, const rows: list<i64, 1>) -> i64 {
    let chosen = if predicate(input) { rows }
    return getitem_(chosen, 1)
}
fn late(const rows: list<i64, 1>) -> i64 => settled(1, rows) #! type/list.index EXPR-7
"#,
    )]);
}

/// GEN-7b: a list at one call cannot justify an unrestricted declaration.
#[test]
fn no_candidate_rejects_an_open_use() {
    common::marked(&[(
        "m.hgl",
        r#"module m
const fn second<C>(xs: C) -> i64 => getitem_(xs, 1) #! operator/operator.no_candidate GEN-5
fn wired<C>(xs: C) -> i64 => getitem_(xs, 1) #! operator/operator.no_candidate GEN-5
const fn value(xs: list<i64>) -> i64 => second(xs)
fn graph(xs: list<i64, 2>) -> i64 => wired(xs)
const fn known<T>(xs: list<T>) -> T => getitem_(xs, 1)
fn fixed<T>(xs: list<T, 2>) -> T => getitem_(xs, 1)
const fn used(xs: list<i64>) -> i64 => known(xs)
fn connected(xs: list<i64, 2>) -> i64 => fixed(xs)
"#,
    )]);
}
