//! Borrowed reads, owned values and mutated places as lowering sees them.

use hgl_analyser::hir::{Body, ExprKind, Stmt};

use hgl_lower::copies::{Copies, changed_in_place, changes, fresh, is_place, place_of};

use super::{body, program, returned};

fn local(body: &Body, name: &str) -> usize {
    body.locals
        .iter()
        .position(|local| local.name == name)
        .unwrap_or_else(|| panic!("fixture local {name}"))
}

/// Compiler #151, EXPR-3, FN-13: a `let` is a reference when its source
/// stays stable in scope. Growth before the binding leaves it a loan.
#[test]
fn a_let_refers_to_an_unchanged_place() {
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn read() -> list<i64> {
    var rows = [[1]]
    append(rows[0], 2)
    let view = rows[0]
    return view
}
"#,
    )]);
    let body = body(&program, "m", "read");
    let copies = Copies::of(&program, body);
    let rows = local(body, "rows");
    assert!(changes(&program, &body.locals, &body.statements, rows));
    assert!(!copies.copied(local(body, "view")));
    assert_eq!(
        copies.places(&program, &body.locals, returned(body)),
        [rows]
    );
}

/// Compiler #151, EXPR-3, FN-13, FN-15: growth takes the nested place.
/// If the growth is in the `let`'s scope, the `let` holds its own copy.
#[test]
fn a_let_copies_a_place_that_changes_in_scope() {
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn snapshot_then_grow() -> list<i64> {
    var rows = [[1]]
    let snapshot = rows[0]
    append(rows[0], 2)
    return snapshot
}
"#,
    )]);
    let body = body(&program, "m", "snapshot_then_grow");
    let [_, _, Stmt::Expr(growth), _] = body.statements.as_slice() else {
        panic!(
            "expected declarations, growth, and return: {:?}",
            body.statements
        );
    };
    let ExprKind::Call { arguments, .. } = &growth.kind else {
        panic!("append is a call");
    };
    let rows = local(body, "rows");
    let growing = &arguments[0].value;
    assert_eq!(place_of(&body.locals, growing), Some(rows));
    assert!(changed_in_place(&program, &growing.ty, 0));

    let copies = Copies::of(&program, body);
    assert!(!copies.copied(rows));
    assert!(copies.copied(local(body, "snapshot")));
    let snapshot = returned(body);
    assert!(copies.places(&program, &body.locals, snapshot).is_empty());
    assert!(!copies.elsewhere(&program, &body.locals, snapshot));
}

/// Compiler #151, FN-13: an ordinary parameter and a `let` of it borrow
/// the caller's value. Retention sees that provenance. A value created
/// by the body has no such external owner.
#[test]
fn retention_distinguishes_a_borrowed_parameter_from_a_fresh_value() {
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn retained(items: list<i64>) -> list<i64> {
    let alias = items
    return alias
}
const fn made_here() -> list<i64> {
    let own = [1, 2]
    return own
}
"#,
    )]);
    let borrowed = body(&program, "m", "retained");
    let [
        Stmt::Declare {
            value: Some(items), ..
        },
        ..,
    ] = borrowed.statements.as_slice()
    else {
        panic!("expected the parameter read");
    };
    let copies = Copies::of(&program, borrowed);
    assert!(!is_place(&borrowed.locals, local(borrowed, "items")));
    assert!(!copies.copied(local(borrowed, "alias")));
    for value in [items, returned(borrowed)] {
        assert!(copies.places(&program, &borrowed.locals, value).is_empty());
        assert!(copies.elsewhere(&program, &borrowed.locals, value));
        assert!(!fresh(&program, value));
    }

    let owned = body(&program, "m", "made_here");
    let [
        Stmt::Declare {
            value: Some(literal),
            ..
        },
        ..,
    ] = owned.statements.as_slice()
    else {
        panic!("expected the fresh list");
    };
    let copies = Copies::of(&program, owned);
    assert!(fresh(&program, literal));
    assert!(!copies.copied(local(owned, "own")));
    assert!(!copies.elsewhere(&program, &owned.locals, returned(owned)));
}

/// Compiler #151, FN-13, FN-15: the ordinary argument needs a snapshot
/// only where it reads from the same place the call will change.
#[test]
fn a_var_call_can_distinguish_overlapping_and_independent_reads() {
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn grow(var rows: list<list<i64>>, value: list<i64>) {
    append(rows, value)
}
const fn use_grow() {
    var rows = [[1]]
    var other = [[2]]
    grow(rows, rows[0])
    grow(rows, other[0])
}
"#,
    )]);
    let callee = body(&program, "m", "grow");
    assert!(is_place(&callee.locals, local(callee, "rows")));
    assert!(!is_place(&callee.locals, local(callee, "value")));

    let caller = body(&program, "m", "use_grow");
    let copies = Copies::of(&program, caller);
    let rows = local(caller, "rows");
    let other = local(caller, "other");
    let [_, _, Stmt::Expr(overlap), Stmt::Expr(independent)] = caller.statements.as_slice() else {
        panic!("expected two calls of grow");
    };
    for (call, read_root) in [(overlap, rows), (independent, other)] {
        let ExprKind::Call { arguments, .. } = &call.kind else {
            panic!("expected a call of grow");
        };
        assert_eq!(place_of(&caller.locals, &arguments[0].value), Some(rows));
        assert_eq!(
            copies.places(&program, &caller.locals, &arguments[1].value),
            [read_root]
        );
    }
}

/// Compiler #3437, EXPR-3, CTRL-10: a write in a block's final expression
/// forces a copy of the list read by a `let` in that block.
#[test]
fn a_let_copies_a_place_changed_by_its_blocks_final_expression() {
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn before(flag: bool) -> i64 {
    var xs = [1]
    let answer = {
        let view = xs
        if flag {
            xs[0] = 9
            view[0]
        } else { view[0] }
    }
    return answer
}
"#,
    )]);
    let body = body(&program, "m", "before");
    assert!(Copies::of(&program, body).copied(local(body, "view")));
}

/// Compiler #151, EXPR-3: mutation after a block does not force a copy
/// of a `let` whose scope ended with that block.
#[test]
fn a_change_after_a_lets_scope_keeps_the_reference() {
    let program = program(&[(
        "m.hgl",
        r#"module m
const fn read_then_grow() -> i64 {
    var rows = [[1]]
    let first = {
        let view = rows[0]
        view[0]
    }
    append(rows[0], 2)
    return first
}
"#,
    )]);
    let body = body(&program, "m", "read_then_grow");
    let rows = local(body, "rows");
    let view = local(body, "view");
    assert!(changes(&program, &body.locals, &body.statements, rows));

    let copies = Copies::of(&program, body);
    assert!(!copies.copied(view));
    let [
        _,
        Stmt::Declare {
            value: Some(block), ..
        },
        ..,
    ] = body.statements.as_slice()
    else {
        panic!("expected the block initializer");
    };
    let ExprKind::Block {
        value: Some(read), ..
    } = &block.kind
    else {
        panic!("expected a block with a final read");
    };
    assert_eq!(copies.places(&program, &body.locals, read), [rows]);
}

/// Compiler #151, EXPR-17, CTRL-17: both loop forms see the sequence
/// before the first pass, even through a block's chain of aliases.
#[test]
fn loops_resolve_block_aliases_before_checking_for_writes() {
    for (write, copied) in [("", false), ("xs[1] = 9", true)] {
        let source = r#"module m
const fn statement() -> list<i64> {
    var xs = [1, 2]
    var seen: list<i64> = []
    for item in ({
        let a = xs
        let b = a
        b
    }) {
        WRITE
        append(seen, item)
    }
    return seen
}
const fn expression() -> list<i64> {
    var xs = [1, 2]
    return [for item in ({
        let a = xs
        let b = a
        b
    }): {
        WRITE
        item
    }]
}
"#
        .replace("WRITE", write);
        let program = program(&[("m.hgl", &source)]);
        let statement = body(&program, "m", "statement");
        let [_, _, Stmt::For { sequence, .. }, _] = statement.statements.as_slice() else {
            panic!("expected a statement loop");
        };
        let expression = body(&program, "m", "expression");
        let ExprKind::ListComprehension { sequence: over, .. } = &returned(expression).kind else {
            panic!("expected a comprehension");
        };
        for (form, body, sequence) in [
            ("statement", statement, sequence),
            ("comprehension", expression, over.as_ref()),
        ] {
            let copies = Copies::of(&program, body);
            assert_eq!(
                copies.places(&program, &body.locals, sequence),
                [local(body, "xs")],
                "{form} {write}"
            );
            assert_eq!(copies.copied(local(body, "item")), copied, "{form} {write}");
        }
    }
}

fn assert_saved_copy(source: &str, names: &[&str], copied: bool, context: &str) {
    let program = program(&[("m.hgl", source)]);
    for name in names {
        let body = body(&program, "m", name);
        let copies = Copies::of(&program, body);
        assert_eq!(
            copies.copied(local(body, "saved")),
            copied,
            "{name} {context}"
        );
    }
}

/// Compiler #151, UNIT-12, CTRL-6: an arm's binding lives as long as
/// one made directly in the surrounding block.
#[test]
fn a_switch_binding_sees_writes_after_the_switch() {
    for (write, copied) in [("", false), ("rows[0][0] = 9", true)] {
        let source = r#"module m
const fn direct() -> i64 {
    var rows = [[1]]
    let saved = rows[0]
    WRITE
    return saved[0] + saved[0]
}
const fn selected(key: i64) -> i64 {
    var rows = [[1]]
    switch key {
        case 0: return 0
        default: let saved = rows[0]
    }
    WRITE
    return saved[0] + saved[0]
}
const fn nested(key: i64) -> i64 {
    var rows = [[1]]
    let answer = {
        switch key {
            case 1: switch key {
                case 1: let saved = rows[0]
                default: return 0
            }
            default: rows[0][0] = 8
                return 0
        }
        WRITE
        saved[0]
    }
    rows[0][0] = 7
    return answer
}
"#
        .replace("WRITE", write);
        // The nested case skips the sibling arm and ends at the block.
        assert_saved_copy(&source, &["direct", "selected", "nested"], copied, write);
    }
}

/// Compiler #151, CTRL-5, CTRL-6: only a write before the return can
/// change the list while the returning arm's binding is in scope.
#[test]
fn a_returning_switch_arm_ignores_writes_after_the_switch() {
    for (inside, after, copied) in [("", "xs[0] = n", false), ("xs[0] = 9", "", true)] {
        let returning =
            format!("let saved = xs\n            {inside}\n            return saved[0] + saved[0]");
        let source = format!(
            r#"module m
const fn by_case(key: i64, var xs: list<i64>) -> i64 {{
    switch key {{
        case 0: {returning}
        default: let n = 9
    }}
    {after}
    return xs[0]
}}
const fn by_default(key: i64, var xs: list<i64>) -> i64 {{
    switch key {{
        case 0: let n = 9
        default: {returning}
    }}
    {after}
    return xs[0]
}}
"#
        );
        assert_saved_copy(&source, &["by_case", "by_default"], copied, inside);
    }
}

/// Compiler #151, CTRL-5, CTRL-6, CTRL-10: a missing case fails with
/// `switch.unmatched`. Only a matching case can reach the later write.
#[test]
fn a_partial_switch_continues_only_through_a_matching_arm() {
    let returning = "return saved[0] + saved[0]";
    let both_return = "if saved[0] == 0 { return 0 } else { return 1 }";
    let one_returns = "if saved[0] == 0 { return 0 }";
    for (before, matched, after, copied) in [
        ("", returning, "xs[0] = n", false),
        ("xs[0] = 9", returning, "", true),
        ("", "n = saved[0]", "xs[0] = n", true),
        ("", both_return, "xs[0] = n", false),
        ("", one_returns, "xs[0] = n", true),
    ] {
        let source = format!(
            r#"module m
const fn read(key: i64, flag: bool, var xs: list<i64>) -> i64 {{
    var n = 0
    switch key {{
        case 0: let saved = xs
            {before}
            switch flag {{ case true: {matched} }}
        default: n = 9
    }}
    {after}
    return xs[0]
}}
"#
        );
        assert_saved_copy(
            &source,
            &["read"],
            copied,
            &format!("{before} {matched} {after}"),
        );
    }
}
