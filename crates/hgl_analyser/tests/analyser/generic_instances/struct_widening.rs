//! How a field of an abstract parent widens the struct that another field
//! of a constructor decided, where one of them settles in the graph
//! instance (GEN-1c, GEN-2e, GEN-7, #2384).

use super::{NONE, body, called, instance_called_by, module, walk_statements};
use hgl_analyser::hir::{ExprKind, Stmt};

/// GEN-1c, GEN-2e: a later field of an abstract parent widens what an
/// earlier one decided, also where that one settles in the graph instance.
#[test]
fn a_field_that_settles_late_is_widened_by_a_later_one() {
    for made in [
        "Pair(first: chosen, second: as_base())",
        "Pair(second: as_base(), first: chosen)",
    ] {
        let checked = module(&format!(
            r#"operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => false
impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}
abstract struct Base {{ count: i64 }}
struct Child : Base {{}}
struct Pair<U> {{
    first: U
    second: U
}}
const fn as_base() -> Base => Child(count: 2)

fn wide<T>(const input: T) -> i64 {{
    let chosen = if predicate(input) {{ Child(count: 1) }}
    let pair = {made}
    return 0
}}

fn widened() -> i64 => wide(1)"#
        ));
        assert_eq!(checked.summary(), NONE, "{made}: {}", checked.report);
        let instance = instance_called_by(&checked, body(&checked, "widened"));
        assert_eq!(instance.locals[2].ty.to_string(), "Pair<Base>", "{made}");
    }
}

/// GEN-1c, GEN-2e, GEN-7: a field whose type settles in the graph instance
/// widens what an earlier one decided, whichever is written first. Where it
/// does not, the parameter is what the earlier one decided.
#[test]
fn a_field_that_settles_late_widens_an_earlier_one() {
    for (chosen, made, result) in [
        (
            "as_base()",
            "Pair(second: chosen, first: Child(count: 1))",
            "Pair<Base>",
        ),
        (
            "as_base()",
            "Pair(first: Child(count: 1), second: chosen)",
            "Pair<Base>",
        ),
        (
            "Child(count: 2)",
            "Pair(first: Child(count: 1), second: chosen)",
            "Pair<Child>",
        ),
        (
            "as_base()",
            "Three(a: Child(count: 1), b: chosen, c: Child(count: 3))",
            "Three<Base>",
        ),
        (
            "Child(count: 2)",
            "Three(a: Child(count: 1), b: chosen, c: as_base())",
            "Three<Base>",
        ),
    ] {
        let source = |chosen: &str, made: &str| {
            format!(
                r#"operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => false
impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}
abstract struct Base {{ count: i64 }}
struct Child : Base {{}}
struct Other {{ count: i64 }}
struct Pair<U> {{
    first: U
    second: U
}}
struct Three<U> {{
    a: U
    b: U
    c: U
}}
const fn as_base() -> Base => Child(count: 2)

fn wide<T>(const input: T) -> i64 {{
    let chosen = if predicate(input) {{ {chosen} }}
    let made = {made}
    return 0
}}

fn widened() -> i64 => wide(1)"#
            )
        };
        let checked = module(&source(chosen, made));
        assert_eq!(
            checked.summary(),
            NONE,
            "{chosen} {made}: {}",
            checked.report
        );
        let instance = instance_called_by(&checked, body(&checked, "widened"));
        assert_eq!(instance.locals[2].ty.to_string(), result, "{chosen} {made}");

        // A field that settles as an unrelated struct is still reported.
        let checked = module(&source("Other(count: 2)", made));
        assert!(
            checked.findings.len() == 1 && checked.findings[0].code == "type/type.mismatch",
            "{made}: {}",
            checked.report
        );
    }
}

/// A graph whose construction `made` has a field `chosen` that settles in
/// the instance `widened` calls. `chosen` is what that field settles as.
fn late_field_program(chosen: &str, made: &str) -> String {
    format!(
        r#"operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => false
impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}
abstract struct Base {{ count: i64 }}
struct Child : Base {{}}
struct Other : Base {{}}
abstract struct Wide : Base {{}}
struct Leaf : Wide {{}}
abstract struct Unrelated {{ count: i64 }}
struct Foreign : Unrelated {{}}
struct Box<V> : Base {{ value: V }}
struct Three<U> {{
    a: U
    b: U
    c: U
}}
struct NullableThree<U> {{
    a: U
    b: U?
    c: U
}}
const fn as_base() -> Base => Child(count: 2)
const fn as_wide() -> Wide => Leaf(count: 2)
const fn as_box() -> Box<f64> => Box<f64>(count: 1, value: 1.5)
const fn no_box() -> Box<i64?> => Box<i64?>(count: 1, value: null)

fn wide<T>(const input: T, const outcome: result<i64, error>, const flag: bool, const held: i64?) -> i64 {{
    let count = 7
    let chosen = if predicate(input) {{ {chosen} }}
    let made = {made}
    return 0
}}

fn widened(const outcome: result<i64, error>, const flag: bool, const held: i64?) -> i64 => wide(1, outcome, flag, held)"#
    )
}

/// GEN-1c, GEN-7, TYPE-5: while a later field can still widen the struct
/// that an earlier one decided, the others are read as that struct, and
/// again as the one the instance decides. A keyed literal takes its fields
/// from it, though a local has the name of one, and a constructor its
/// generic arguments.
#[test]
fn a_field_takes_the_struct_that_a_late_field_can_widen() {
    let found = |chosen: &str, made: &str| {
        let checked = module(&late_field_program(chosen, made));
        let codes: Vec<String> = checked
            .findings
            .iter()
            .map(|finding| finding.code.clone())
            .collect();
        if !codes.is_empty() {
            return codes.join(" ");
        }
        let instance = instance_called_by(&checked, body(&checked, "widened"));
        let mut made = instance.locals.iter().filter(|local| local.name == "made");
        made.next().unwrap().ty.to_string()
    };
    for (chosen, made, result) in [
        (
            "Child(count: 2)",
            "Three(a: Child(count: 1), b: {count: 3}, c: chosen)",
            "Three<Child>",
        ),
        (
            "Child(count: 2)",
            "Three(c: chosen, b: {count: 3}, a: Child(count: 1))",
            "Three<Child>",
        ),
        (
            "Child(count: 2)",
            "Three(a: Child(count: 1), b: chosen, c: {count: 3})",
            "Three<Child>",
        ),
        (
            "as_box()",
            "Three(a: as_box(), b: Box(count: 1, value: 1), c: chosen)",
            "Three<Box<f64>>",
        ),
        (
            "as_base()",
            "Three(a: as_box(), b: Box(count: 1, value: 1), c: chosen)",
            "Three<Base>",
        ),
        (
            "as_base()",
            "Three(a: as_box(), b: Box(count: 1, value: \"x\"), c: chosen)",
            "Three<Base>",
        ),
        (
            "no_box()",
            "Three(a: no_box(), b: Box(count: 1, value: null), c: chosen)",
            "Three<Box<i64?>>",
        ),
        (
            "as_base()",
            "Three(a: Child(count: 1), b: Other(count: 3), c: chosen)",
            "Three<Base>",
        ),
        // CTRL-10: the value of a block with statements waits likewise.
        (
            "as_base()",
            "Three(a: Child(count: 1), b: { let n = 3\n Other(count: n) }, c: chosen)",
            "Three<Base>",
        ),
        (
            "as_base()",
            "Three(c: chosen, b: { let n = 3\n Other(count: n) }, a: Child(count: 1))",
            "Three<Base>",
        ),
        (
            "as_base()",
            "Three(a: Child(count: 1), b: chosen, c: { let n = 3\n Other(count: n) })",
            "Three<Base>",
        ),
        (
            "as_base()",
            "Three(a: as_box(), b: { let n = 3\n Box(count: n, value: \"x\") }, c: chosen)",
            "Three<Base>",
        ),
        (
            "as_box()",
            "Three(a: as_box(), b: { let n = 3\n Box(count: n, value: 1) }, c: chosen)",
            "Three<Box<f64>>",
        ),
        (
            "Child(count: 2)",
            "Three(a: Child(count: 1), b: { let n = 3\n {count: n} }, c: chosen)",
            "Three<Child>",
        ),
        (
            "Child(count: 2)",
            "Three(a: Child(count: 1), b: { let n = 3\n Other(count: n) }, c: chosen)",
            "type/type.mismatch",
        ),
        (
            "as_base()",
            "Three(a: Child(count: 1), b: { let n = 3\n n }, c: chosen)",
            "type/type.mismatch",
        ),
        // CTRL-10: each branch at the block's tail waits for the settled
        // struct, which can take both (#2533).
        (
            "as_base()",
            "Three(a: Child(count: 1), b: {\n let n = 3\n if flag { Child(count: n) } else { Other(count: n) }\n }, c: chosen)",
            "Three<Base>",
        ),
        (
            "as_base()",
            "Three(a: Child(count: 1), b: {\n let n = 3\n if flag { Other(count: n) } else { Child(count: n) }\n }, c: chosen)",
            "Three<Base>",
        ),
        (
            "as_base()",
            "Three(c: chosen, b: { let n = 3\n if flag { Child(count: n) } else { if n > 2 { Other(count: n) } else { Child(count: 4) } } }, a: Child(count: 1))",
            "Three<Base>",
        ),
        (
            "as_base()",
            "Three(a: Child(count: 1), b: if flag { Child(count: 3) } else { Other(count: 3) }, c: chosen)",
            "Three<Base>",
        ),
        (
            "Child(count: 2)",
            "Three(a: Child(count: 1), b: { let n = 3\n if flag { Child(count: n) } else { Other(count: n) } }, c: chosen)",
            "type/type.mismatch",
        ),
        (
            "Child(count: 2)",
            "Three(a: Child(count: 1), b: { let n = 3\n if flag { Other(count: n) } else { Child(count: n) } }, c: chosen)",
            "type/type.mismatch",
        ),
        (
            "as_base()",
            "Three(a: Child(count: 1), b: { let n = 3\n if flag { Child(count: n) } else { n } }, c: chosen)",
            "type/type.mismatch",
        ),
        // Each branch is judged in the settled field: one that fits does not
        // hide one that has another parent.
        (
            "as_base()",
            "Three(a: Child(count: 1), b: { let n = 3\n if flag { Other(count: n) } else { Foreign(count: n) } }, c: chosen)",
            "type/type.mismatch",
        ),
        (
            "as_base()",
            "Three(a: Child(count: 1), b: { let n = 3\n if flag { Foreign(count: n) } else { Other(count: n) } }, c: chosen)",
            "type/type.mismatch",
        ),
        (
            "as_base()",
            "Three(a: Child(count: 1), b: { let n = 3\n if flag { Child(count: n) } else { Foreign(count: n) } }, c: chosen)",
            "type/type.mismatch",
        ),
        (
            "as_base()",
            "Three(a: Child(count: 1), b: { let n = 3\n if flag { Foreign(count: n) } else { Child(count: n) } }, c: chosen)",
            "type/type.mismatch",
        ),
        (
            "as_base()",
            "Three(a: Child(count: 1), b: { let n = 3\n if flag { Child(count: n) } else { if n > 2 { Other(count: n) } else { Foreign(count: n) } } }, c: chosen)",
            "type/type.mismatch",
        ),
        (
            "as_wide()",
            "Three(a: Leaf(count: 1), b: { let n = 3\n if flag { as_wide() } else { Foreign(count: n) } }, c: chosen)",
            "type/type.mismatch",
        ),
        (
            "as_wide()",
            "Three(a: Leaf(count: 1), b: { let n = 3\n if flag { Foreign(count: n) } else { as_wide() } }, c: chosen)",
            "type/type.mismatch",
        ),
        // GEN-2e, TYPE-14: the struct found first gives the tail its generic
        // argument, and the field keeps that struct.
        (
            "no_box()",
            "Three(a: no_box(), b: { let n = 3\n Box(count: n, value: null) }, c: chosen)",
            "Three<Box<i64?>>",
        ),
        // GEN-2e: declared first, the literal decides, and is a dictionary.
        (
            "Child(count: 2)",
            "Three(b: Child(count: 1), a: {count: 3}, c: chosen)",
            "type/type.mismatch type/type.mismatch",
        ),
        // TYPE-3, CTRL-10: the wider struct is abstract, including
        // where a keyed literal takes it from the place of a block.
        (
            "as_base()",
            "Three(a: Child(count: 1), b: {count: 3}, c: chosen)",
            "type/struct.abstract",
        ),
        (
            "as_base()",
            "Three(a: Child(count: 1), b: { let n = 3\n {count: n} }, c: chosen)",
            "type/struct.abstract",
        ),
        (
            "as_base()",
            "NullableThree(a: Child(count: 1), b: { let n = 3\n {count: n} }, c: chosen)",
            "type/struct.abstract",
        ),
        // ERR-3: guarding an ordinary result proves the success projection.
        (
            "as_base()",
            "Three(a: Child(count: 1), b: { let n = 3\n if is_ok(outcome) { {count: outcome.value} } else { {count: n} } }, c: chosen)",
            "type/struct.abstract type/struct.abstract",
        ),
        (
            "as_base()",
            "Three(c: chosen, b: { let n = 3\n { let m = n\n {count: m} } }, a: Child(count: 1))",
            "type/struct.abstract",
        ),
        (
            "as_base()",
            "Three(a: Child(count: 1), b: { let n = 3\n {count: n} }, c: as_base())",
            "type/struct.abstract",
        ),
        (
            "as_base()",
            "Three<Base>(a: Child(count: 1), b: { let n = 3\n {count: n} }, c: chosen)",
            "type/struct.abstract",
        ),
        (
            "Child(count: 2)",
            "Three(a: Child(count: 1), b: Other(count: 3), c: chosen)",
            "type/type.mismatch",
        ),
        (
            "Child(count: 2)",
            "Three(a: Child(count: 1), b: 3, c: chosen)",
            "type/type.mismatch",
        ),
    ] {
        assert_eq!(found(chosen, made), result, "{chosen}: {made}");
    }
    // GEN-2e, TYPE-14: once the field is widened, a tail whose generic argument
    // came from the earlier struct rejects as under a written `Base` (#2533).
    for block in [
        "{\n let n = 3\n Box(count: n, value: null)\n }",
        "{ let n = 3\n if flag { no_box() } else { Box(count: n, value: null) } }",
        "{ let n = 3\n Box(count: { let m = n\n m }, value: null) }",
    ] {
        // Also where the first field is a block, so that none is kept (#5256).
        for first in ["no_box()", "{ let k = 1\n no_box() }"] {
            let given = format!("(a: {first}, b: {block}, c: chosen)");
            let inferred = found("as_base()", &format!("Three{given}"));
            let written = found("as_base()", &format!("Three<Base>{given}"));
            assert!(written.starts_with("type/"), "{given}: {written}");
            assert_eq!(inferred, written, "{given}");
        }
    }
}

/// The type of each `Box` constructed in the instance of
/// [`late_field_program`], and of its `value`.
fn constructed_boxes(chosen: &str, made: &str) -> Vec<String> {
    let checked = module(&late_field_program(chosen, made));
    assert_eq!(checked.summary(), NONE, "{made}: {}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "widened"));
    // The statements of a block are read once.
    let inner = instance.locals.iter().filter(|local| local.name == "m");
    assert!(inner.count() <= 1, "{made}");
    let mut found = Vec::new();
    walk_statements(&instance.statements, &mut |value| {
        if let ExprKind::Construct { arguments, .. } = &value.kind
            && value.ty.to_string().starts_with("Box<")
        {
            // A value placed as a `T?` can keep the type `T`.
            let given = arguments[1].value.ty.to_string();
            found.push(format!("{} {}", value.ty, given.trim_end_matches('?')));
        }
    });
    found
}

/// GEN-2e, EXPR-5, CTRL-10: a block tail is read again in the widened field
/// also where each settled field is a block with statements, so that the
/// construction keeps no whole field to read again (#5256).
#[test]
fn a_block_tail_is_read_again_where_each_settled_field_is_a_block() {
    let first = "{ let k = 1\n as_box() }";
    for tail in [
        "Box(count: n, value: 1)",
        "{ let m = n\n Box(count: m, value: 1) }",
        "if flag { as_box() } else { Box(count: n, value: 1) }",
        "Box(count: { let m = n\n m }, value: 1)",
    ] {
        let block = format!("{{ let n = 3\n {tail} }}");
        for made in [
            format!("Three(a: {first}, b: {block}, c: chosen)"),
            format!("Three(c: chosen, b: {block}, a: {first})"),
            format!("Three(a: {first}, b: chosen, c: {block})"),
            // The control: this first field is kept whole.
            format!("Three(a: as_box(), b: {block}, c: chosen)"),
        ] {
            assert_eq!(constructed_boxes("as_base()", &made), ["Box<i64> i64"]);
            assert_eq!(constructed_boxes("as_box()", &made), ["Box<f64> f64"]);
        }
    }
}

/// GEN-2e, EXPR-5, CTRL-10: once a late field has widened the struct, a
/// constructor at the tail of a block with statements takes the generic
/// arguments that the same constructor written directly takes (#5202). What
/// its branch proves still holds there (ERR-12).
#[test]
fn a_block_tail_takes_its_arguments_from_the_widened_field() {
    let boxes = |first: &str, chosen: &str, field: &str| {
        constructed_boxes(chosen, &format!("Three(a: {first}, b: {field}, c: chosen)"))
    };
    for (first, direct, block, widened, kept) in [
        (
            "as_box()",
            "Box(count: 1, value: 1)",
            "{ let n = 3\n Box(count: n, value: 1) }",
            &["Box<i64> i64"][..],
            &["Box<f64> f64"][..],
        ),
        (
            "as_box()",
            "(Box(count: 1, value: 1))",
            "{ let n = 3\n { let m = n\n Box(count: m, value: 1) } }",
            &["Box<i64> i64"][..],
            &["Box<f64> f64"][..],
        ),
        (
            "as_box()",
            "if flag { as_box() } else { Box(count: 1, value: 1) }",
            "{ let n = 3\n if flag { as_box() } else { Box(count: n, value: 1) } }",
            &["Box<i64> i64"][..],
            &["Box<f64> f64"][..],
        ),
        (
            "no_box()",
            "if held != null { Box(count: 1, value: held) } else { Box(count: 1, value: 1) }",
            "{ let n = 3\n if held != null { Box(count: n, value: held) } else { Box(count: n, value: 1) } }",
            &["Box<i64> i64", "Box<i64> i64"][..],
            &["Box<i64?> i64", "Box<i64?> i64"][..],
        ),
        // The statements in an operand stay, and only the tail is read again
        // (#5229).
        (
            "as_box()",
            "Box(count: 1, value: 1)",
            "{ let n = 3\n Box(count: { let m = n\n m }, value: 1) }",
            &["Box<i64> i64"][..],
            &["Box<f64> f64"][..],
        ),
        (
            "as_box()",
            "Box(count: 1, value: 1)",
            "{ let n = 3\n Box(count: { var m = n\n m = m + 1\n m }, value: 1) }",
            &["Box<i64> i64"][..],
            &["Box<f64> f64"][..],
        ),
    ] {
        for field in [direct, block] {
            assert_eq!(boxes(first, "as_base()", field), widened, "{field}");
            assert_eq!(boxes(first, first, field), kept, "{field}");
        }
    }
}

/// CTRL-10, GEN-7: a tail read again in the widened field reads the binding
/// that its checked statements declare, and no other.
#[test]
fn a_replayed_block_tail_reads_its_checked_binding() {
    let field = "{ let n = 3\n Box(count: { let m = n\n m }, value: 1) }";
    let made = format!("Three(a: as_box(), b: {field}, c: chosen)");
    let checked = module(&late_field_program("as_base()", &made));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    let instance = instance_called_by(&checked, body(&checked, "widened"));
    let mut read = Vec::new();
    walk_statements(&instance.statements, &mut |value| {
        if let ExprKind::Construct { arguments, .. } = &value.kind
            && value.ty.to_string().starts_with("Box<")
            && let ExprKind::Block {
                statements,
                value: Some(tail),
                ..
            } = &arguments[0].value.kind
            && let [Stmt::Declare { local, .. }] = statements.as_slice()
        {
            assert_eq!(tail.named_local(), Some(*local));
            read.push(instance.locals[*local].name.clone());
        }
    });
    assert_eq!(read, ["m"]);
}

/// GEN-2e, CTRL-10: branches that are different structs are read again in the
/// settled field, with statements before the `if` or without (#5230). A
/// constructor takes the arguments of its own struct alone from there, so a
/// `Box<i64>` is no `Base<f64>`.
#[test]
fn branches_of_two_structs_are_read_in_the_settled_field() {
    let found = |chosen: &str, field: &str| {
        let checked = module(&format!(
            r#"operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => false
impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}
abstract struct Base<V> {{ value: V }}
struct Box<V> : Base<V> {{}}
struct Other<V> : Base<V> {{}}
struct Three<U> {{
    a: U
    b: U
    c: U
}}
const fn as_box() -> Box<f64> => Box<f64>(value: 1.5)
const fn as_base() -> Base<f64> => as_box()

fn wide<T>(const input: T, const flag: bool) -> i64 {{
    let chosen = if predicate(input) {{ {chosen} }}
    let made = Three(a: as_box(), b: {field}, c: chosen)
    return 0
}}

fn widened(const flag: bool) -> i64 => wide(1, flag)"#
        ));
        let mut found: Vec<String> = (checked.findings.iter())
            .map(|finding| finding.code.clone())
            .collect();
        if found.is_empty() {
            let instance = instance_called_by(&checked, body(&checked, "widened"));
            walk_statements(&instance.statements, &mut |value| {
                let ty = value.ty.to_string();
                if matches!(value.kind, ExprKind::Construct { .. }) && !ty.starts_with("Three<") {
                    found.push(ty);
                }
            });
        }
        found
    };
    // `Other` fits a `Base<f64>` in each row, so that only `Box` can reject there.
    for (chosen, value, expected) in [
        ("as_base()", "1.5", &["Box<f64>", "Other<f64>"][..]),
        ("as_base()", "1", &["type/type.mismatch"][..]),
        ("as_box()", "1.5", &["type/type.mismatch"][..]),
    ] {
        let branches = |other: &str| {
            format!("if flag {{ Box(value: {value}) }} else {{ Other(value: {other}) }}")
        };
        let direct = branches("1.5");
        let block = format!("{{ let n = 1.5\n {} }}", branches("n"));
        for field in [direct, block] {
            assert_eq!(found(chosen, &field), expected, "{chosen}: {field}");
        }
    }
}

/// GEN-2b, GEN-2e: a constructor, or a call, given to a parameter an
/// earlier argument decided takes its generic arguments from it (#2277).
#[test]
fn a_constructor_takes_the_struct_an_earlier_argument_decided() {
    let declarations = concat!(
        "struct Box<T> { value: T }\n",
        "abstract struct Shape { id: i64 }\n",
        "struct Round : Shape { radius: f64 }\n",
        "const fn same<T>(a: T, b: T) -> T => a\n",
        "const fn last<T>(a: T, items: ...T) -> T => a\n",
        "const fn make<T>(a: T) -> Box<T> => Box<T>(value: a)\n",
    );
    for (held, given) in [
        ("f64", "same(p, Box(value: 1))"),
        ("f64", "same(p, (Box(value: 1)))"),
        ("f64", "same(p, make(1))"),
        ("f64", "last(p, Box(value: 1), Box(value: 2))"),
        ("i64?", "same(p, Box(value: 1))"),
        ("any", "same(p, Box(value: 1))"),
        ("set<i64>", "same(p, Box(value: {1, 2}))"),
        ("Shape", "same(p, Box(value: round))"),
        ("i64", "same(p, Box(value: held))"),
    ] {
        let checked = module(&format!(
            "{declarations}const fn uses(p: Box<{held}>, round: Round, held: i64?) {{\n    \
             let kept = {given}\n}}\n"
        ));
        assert_eq!(
            checked.summary(),
            NONE,
            "{held} {given}: {}",
            checked.report
        );
    }
    for given in ["Box(value: \"a\")", "Box(value: count)", "other"] {
        let checked = module(&format!(
            "{declarations}const fn uses(p: Box<f64>, other: Box<i64>, count: i64) {{\n    \
             let kept = same(p, {given})\n}}\n"
        ));
        assert!(
            checked.findings.len() == 1 && checked.findings[0].code == "type/type.mismatch",
            "{given}: {}",
            checked.report
        );
    }
}

/// GEN-5h, GEN-7: each instance ranks a constructor by its fields again,
/// whatever the generic body's provisional candidate took it as (#2277).
#[test]
fn a_constructor_operand_is_ranked_in_each_instance() {
    for (real, whole, given) in [
        ("Box<f64>", "Box<i64>", "Box(value: 1)"),
        (
            "Box<Box<f64>>",
            "Box<Box<i64>>",
            "Box(value: Box(value: 1))",
        ),
        (
            "tuple<Box<f64>, str>",
            "tuple<Box<i64>, str>",
            "(Box(value: 1), \"x\")",
        ),
    ] {
        let checked = module(&format!(
            "struct Box<T> {{ value: T }}\n\
             operator both<A, B>(a: A, b: B) -> i64\n\
             impl const fn both(a: i64, b: {real}) -> i64 => 1\n\
             impl const fn both(a: f64, b: {real}) -> i64 => 2\n\
             impl const fn both(a: f64, b: {whole}) -> i64 => 3\n\
             const fn mixed<T>(t: T) -> i64 requires T in {{i64, f64}} => both(t, {given})\n\
             const fn first() -> i64 => mixed(1)\n\
             const fn second() -> i64 => mixed(1.5)\n"
        ));
        assert_eq!(checked.summary(), NONE, "{given}: {}", checked.report);
        for (caller, selected) in [
            ("first", format!("both(i64, {real})")),
            ("second", format!("both(f64, {whole})")),
        ] {
            let instance = instance_called_by(&checked, body(&checked, caller));
            assert_eq!(called(&checked, &instance), [selected], "{given}");
        }
    }
}

/// GEN-1c, GEN-2e, TYPE-3: the abstract payload wins in either
/// declaration order and either spelling of the named arguments.
#[test]
fn atomic_fields_widen_the_inferred_payload() {
    for fields in ["a: r, b: s", "b: s, a: r", "a: s, b: r", "b: r, a: s"] {
        let checked = module(&format!(
            r#"abstract struct Shape {{ id: i64 }}
struct Round : Shape {{ radius: i64 }}
struct Pair<T> {{
    a: atomic<T>
    b: atomic<T>
}}
fn pair_of(r: atomic<Round>, s: atomic<Shape>) -> i64 {{
    let pair = Pair({fields})
    return 0
}}"#
        ));
        assert_eq!(checked.summary(), NONE, "{fields}: {}", checked.report);
        let graph = body(&checked, "pair_of");
        assert_eq!(graph.locals[2].ty.to_string(), "Pair<Shape>", "{fields}");
    }
}

/// GEN-1c, GEN-2b.6, GEN-2e.4, CTRL-10, ERR-2, TYPE-3: once a later argument or
/// field widens the parameter, a keyed literal is read at the struct that is
/// settled, wherever it stands in its own argument or field. The abstract one
/// rejects as it does where the call or the constructor writes `<Base>`.
#[test]
fn a_keyed_literal_within_a_value_takes_the_widened_struct() {
    let found = |body: &str| {
        let checked = module(&format!(
            r#"operator predicate<T>(input: T) -> bool
impl const fn predicate<T>(input: T) -> bool => false
impl fn predicate(input: i64) -> bool {{ when {{ return input > 0 }} }}
abstract struct Base {{ count: i64 }}
struct Child : Base {{}}
struct Tagged<U> {{
    a: U
    b: result<U, error>
    c: U
}}
struct Paired<U> {{
    a: U
    b: tuple<U, i64>
    c: U
}}
struct Listed<U> {{
    a: U
    b: list<U>
    c: U
}}
struct Spare<U> {{
    a: U
    b: U?
    c: U
}}
const fn as_base() -> Base => Child(count: 2)
const fn take<U>(a: U, b: U, c: U) -> i64 => 0
const fn take_tagged<U>(a: U, b: result<U, error>, c: U) -> i64 => 0
const fn take_paired<U>(a: U, b: tuple<U, i64>, c: U) -> i64 => 0

{body}"#
        ));
        let codes = checked.findings.iter().map(|finding| finding.code.clone());
        codes.collect::<Vec<_>>().join(" ")
    };
    // The type is settled as the call is read, or in the instance of a graph.
    let codes = |settled: &str, made: &str| {
        let read = format!(
            "const fn early(flag: bool) -> i64 {{
    let chosen = {settled}
    let made = {made}
    return 0
}}"
        );
        let late = format!(
            "fn wide<T>(const input: T, const flag: bool) -> i64 {{
    let chosen = if predicate(input) {{ {settled} }}
    let made = {made}
    return 0
}}

fn widened(const flag: bool) -> i64 => wide(1, flag)"
        );
        [read, late].map(|body| found(&body))
    };
    let keyed = "{ let n = 3\n {count: n} }";
    let branches = format!("if flag {{ {keyed} }} else {{ {{count: 2}} }}");
    let mut wrong = Vec::new();
    for (name, value) in [
        ("take", keyed.to_owned()),
        ("take", branches.clone()),
        ("take_tagged", format!("ok({keyed})")),
        ("take_tagged", format!("ok({branches})")),
        ("take_paired", format!("({keyed}, 0)")),
        ("Tagged", "ok({count: 3})".to_owned()),
        ("Tagged", format!("ok({keyed})")),
        ("Tagged", format!("ok({branches})")),
        ("Paired", "({count: 3}, 0)".to_owned()),
        ("Paired", format!("({keyed}, 0)")),
        ("Paired", format!("({branches}, 0)")),
        ("Listed", format!("[{keyed}]")),
    ] {
        let made =
            |generic: &str| format!("{name}{generic}(a: Child(count: 1), b: {value}, c: chosen)");
        // The literal is a `Child` where nothing widens the parameter.
        let plain = codes("Child(count: 2)", &made(""));
        if plain != ["", ""] {
            wrong.push(format!("{} with a Child: {plain:?}", made("")));
        }
        let inferred = codes("as_base()", &made(""));
        let written = codes("as_base()", &made("<Base>"));
        let rejected = |codes: &String| codes.contains("type/struct.abstract");
        if inferred != written || !inferred.iter().all(rejected) {
            wrong.push(format!("{}: {inferred:?}, written {written:?}", made("")));
        }
    }
    // A constructor that names its concrete struct is a value of the base.
    for (name, value) in [
        ("take", "Child(count: 3)"),
        ("take_tagged", "ok(Child(count: 3))"),
        ("take_paired", "(Child(count: 3), 0)"),
        ("Tagged", "ok(Child(count: 3))"),
        ("Paired", "(Child(count: 3), 0)"),
        ("Listed", "[Child(count: 3)]"),
        // So is what takes its type from the field alone.
        ("Spare", "null"),
        ("Listed", "[]"),
        ("Tagged", "err(error(message: \"none\"))"),
    ] {
        let made = format!("{name}(a: Child(count: 1), b: {value}, c: chosen)");
        let named = codes("as_base()", &made);
        if named != ["", ""] {
            wrong.push(format!("{made}: {named:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
