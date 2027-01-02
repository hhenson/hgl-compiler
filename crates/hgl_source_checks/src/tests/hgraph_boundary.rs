//! Guard the boundary between graph lowering and the hgraph printer (#1656).
//! Count paths in code, including macro bodies, ignoring comments and literals.

use proc_macro2::{Spacing, TokenStream, TokenTree};

/// Exact counts on main 9b7672a6 and after each move. Lower the current
/// count with the change that removes a read, even when it reaches zero.
/// The rows of `tests.rs` and `apps.rs`, a run's plan (#1950), start at
/// main e955749b. Those of `control.rs` and `each.rs` start at main 4811b571,
/// before the walk moved (#1657): the one read left names a local that a
/// child takes as configuration. `keyed.rs` is the node family's, held at its
/// count until that moves: its walk names every form, so the two of a test of
/// a value (EXPR-34, #2779) are two more. The node and scheduling rows start at 169cb154 (#3002).
const GRAPH_FORMS: &[(&str, usize, usize)] = &[
    ("graphs.rs", 16, 0),
    ("graphs/children.rs", 0, 0),
    ("lifting.rs", 53, 1),
    ("references.rs", 9, 1),
    ("mapping.rs", 4, 0),
    ("reduction.rs", 4, 0),
    ("lists.rs", 20, 10),
    ("structs.rs", 24, 13),
    // TIME-9 (#1605): a hook reads a child through a nullable, and its null mark.
    ("nullables.rs", 8, 4),
    // TST-4: an assert can compare traces. TST-5: recognize typed null in a delta result.
    ("tests.rs", 12, 6),
    ("apps.rs", 1, 0),
    ("control.rs", 4, 1),
    ("each.rs", 1, 0),
    ("keyed.rs", 86, 17),
    // TIME-9, FN-15: `last_modified` of a part of `out`, and a call that borrows `out`.
    ("nodes.rs", 17, 9),
    ("scheduling.rs", 6, 1),
    // N2 starts at 64ef43f29 (#3296). GEN-20g visits nullable place receivers.
    ("statements.rs", 24, 9),
    // ERR-12, TIME-7: a nullable proved present is passed on as the endpoint it names.
    ("statements/hooks.rs", 0, 1),
    // GEN-20g follows a nullable receiver to check for abstract fields.
    ("calls.rs", 27, 5),
    // Includes the typed leaf for a materialized nullable generic value (GEN-8).
    // A null test names the binding whose mark it asks (TIME-9, #1605).
    ("expressions.rs", 77, 35),
    ("values.rs", 2, 0),
    ("windows.rs", 25, 15),
    ("types.rs", 0, 0),
    ("composites.rs", 0, 0),
    // TYPE-16 starts at 9105421ef (#3585). GEN-20g visits nullable var arguments.
    // TYPE-4, TYPE-5: emit an empty dictionary default with its field type.
    ("composites/construction.rs", 11, 11),
    ("store.rs", 32, 2),
    // Child paths start at 0148ccf85 (#3582). END-3, ERR-14: `delta_value` taken as
    // a `result` names its form and the two that it reads.
    ("endpoints.rs", 38, 19),
];

// N5 at f9069c4ce8 (#3781). Stmt paths in statements.rs fell from 25
// to 23. Track just assertions so value code can move independently.
// Only the two refusals outside a test remain.
const ASSERTIONS: &[(&str, usize, usize)] = &[("tests.rs", 0, 0), ("statements.rs", 4, 2)];

// At 063d53667 hooks already had no expression paths. Count the
// remaining escapes to a typed value in both hook writers too (#3556).
// The observer walk uses handler.typed(body), with an argument.
const TYPED_VALUES: &[(&str, usize, usize)] = &[("statements/hooks.rs", 3, 0), ("nodes.rs", 1, 0)];

// The two files that classified small values and borrowed fields had
// no expression reads. Track their type matches as well (#3296).
const TYPE_FORMS: &[(&str, usize, usize)] = &[
    // CTRL-10, TST-4, TST-16: a trace choice uses the storage type of its sources.
    // TYPE-25: the struct of a key with parts is one of the types it names.
    ("types.rs", 42, 42),
    // TYPE-16a: recognize a delta of a template parameter in a delta property.
    ("composites.rs", 60, 50),
    // TYPE-9: whole atomic outputs use the checked output reader. TIME-1: so
    // does a set `out` (#4702).
    ("endpoints.rs", 32, 13),
    // TYPE-3, TYPE-6 and TYPE-16 start at d28f65e7a, after #3264 (#3286).
    // TYPE-16a: list and dictionary members need their element delta checked
    // when an atomic argument changes how the member is read whole.
    // TYPE-25: a pack can stand in the struct of a key with parts.
    // GEN-10c: a field that forwards the whole pack is recognized by its declared type.
    // GEN-2, UNIT-13: a struct constant, and a value typed by another parameter, are
    // written by the type that the template's parameter declares.
    ("composites/layouts.rs", 113, 92),
    // TYPE-16 starts at 9105421ef (#3585).
    ("composites/construction.rs", 70, 26),
];

/// What [`reads`] counts.
#[derive(Clone, Copy)]
pub(crate) enum Access {
    /// Paths that start at one of these names.
    Path(&'static [&'static str]),
    /// Calls of `.typed()`.
    TypedValue,
    /// The two assertions of `Stmt`.
    Assertion,
}

/// How often `stream` has `access`, in macro bodies too. Comments and literals
/// are no such tokens.
pub(crate) fn reads(stream: TokenStream, access: Access) -> usize {
    let tokens: Vec<_> = stream.into_iter().collect();
    let nested: usize = tokens
        .iter()
        .map(|tree| match tree {
            TokenTree::Group(group) => reads(group.stream(), access),
            _ => 0,
        })
        .sum();
    nested
        + tokens
            .windows(if matches!(access, Access::Assertion) { 4 } else { 3 })
            .filter(|path| match access {
                Access::Assertion => matches!(path,
                    [TokenTree::Ident(name), TokenTree::Punct(first), TokenTree::Punct(second), TokenTree::Ident(kind)]
                        if name == "Stmt" && first.as_char() == ':' && first.spacing() == Spacing::Joint
                            && second.as_char() == ':' && (kind == "Assert" || kind == "AssertRaises")
                ),
                Access::TypedValue => matches!(path,
                    [TokenTree::Punct(dot), TokenTree::Ident(method), TokenTree::Group(args)]
                        if dot.as_char() == '.' && method == "typed" && args.stream().is_empty()
                ),
                Access::Path(names) => matches!(path,
                    [TokenTree::Ident(name), TokenTree::Punct(first), TokenTree::Punct(second)]
                        if names.iter().any(|&kind| name == kind)
                            && first.as_char() == ':' && first.spacing() == Spacing::Joint
                            && second.as_char() == ':'
                ),
            })
            .count()
}

#[test]
fn graph_form_reads_match_the_table() {
    let root = crate::workspace("crates/hgl_hgraph/src/emit");
    for (forms, access) in [
        (TYPED_VALUES, Access::TypedValue),
        (ASSERTIONS, Access::Assertion),
        (GRAPH_FORMS, Access::Path(&["ExprKind", "Callee"])),
        (
            TYPE_FORMS,
            Access::Path(&["Type", "NamedKind", "DeclarationKind"]),
        ),
    ] {
        for &(file, baseline, expected) in forms {
            let source = std::fs::read_to_string(root.join(file)).unwrap();
            assert_eq!(
                reads(source.parse().unwrap(), access),
                expected,
                "{file} (started at {baseline})"
            );
        }
    }
}

#[test]
fn paths_in_groups_count_but_prose_and_single_colons_do_not() {
    let source = r#"
        // Callee::Function
        fn test(x: ExprKind) {
            matches!(x, ExprKind /* gap */ ::Call { callee: Callee::Anonymous(_), .. });
            let message = "ExprKind::Local";
        }
    "#;
    let actions = "(Stmt::Assert, Stmt::AssertRaises, Stmt::Expr, TestStatement::Assert)";
    assert_eq!(reads(actions.parse().unwrap(), Access::Assertion), 2);
    let uses = "value.typed(); handler.typed(body); f(value.typed());";
    assert_eq!(reads(uses.parse().unwrap(), Access::TypedValue), 2);
    assert_eq!(
        reads(
            source.parse().unwrap(),
            Access::Path(&["ExprKind", "Callee"])
        ),
        2
    );
}
