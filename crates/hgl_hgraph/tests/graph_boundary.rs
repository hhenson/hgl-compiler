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
    ("graphs.rs", 16, 1),
    ("graphs/children.rs", 0, 0),
    ("lifting.rs", 53, 1),
    ("references.rs", 9, 8),
    ("mapping.rs", 4, 0),
    ("reduction.rs", 4, 0),
    ("lists.rs", 20, 10),
    ("structs.rs", 24, 13),
    ("nullables.rs", 8, 1),
    ("tests.rs", 12, 4),
    ("apps.rs", 1, 0),
    ("control.rs", 4, 1),
    ("each.rs", 1, 0),
    ("keyed.rs", 86, 17),
    ("nodes.rs", 17, 14),
    ("scheduling.rs", 6, 4),
    // N2 starts at 64ef43f29 (#3296).
    ("statements.rs", 24, 19),
    ("statements/hooks.rs", 0, 0),
    ("calls.rs", 27, 25),
    ("expressions.rs", 77, 75),
    ("windows.rs", 25, 21),
    ("types.rs", 0, 0),
    ("composites.rs", 0, 0),
    // TYPE-16 starts at 9105421ef (#3585).
    ("composites/construction.rs", 11, 9),
    ("store.rs", 32, 2),
];

// The two files that classified small values and borrowed fields had
// no expression reads. Track their type matches as well (#3296).
const TYPE_FORMS: &[(&str, usize, usize)] = &[
    ("types.rs", 42, 37),
    ("composites.rs", 60, 48),
    // TYPE-3, TYPE-6 and TYPE-16 start at d28f65e7a, after #3264 (#3286).
    ("composites/layouts.rs", 113, 63),
    // TYPE-16 starts at 9105421ef (#3585).
    ("composites/construction.rs", 70, 28),
];

fn reads(stream: TokenStream, names: &[&str]) -> usize {
    let tokens: Vec<_> = stream.into_iter().collect();
    let nested: usize = tokens
        .iter()
        .map(|tree| match tree {
            TokenTree::Group(group) => reads(group.stream(), names),
            _ => 0,
        })
        .sum();
    nested
        + tokens
            .windows(3)
            .filter(|path| {
                matches!(path,
                    [TokenTree::Ident(name), TokenTree::Punct(first), TokenTree::Punct(second)]
                        if names.iter().any(|&kind| name == kind)
                            && first.as_char() == ':' && first.spacing() == Spacing::Joint
                            && second.as_char() == ':'
                )
            })
            .count()
}

#[test]
fn graph_form_reads_match_the_table() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/emit");
    for (forms, names) in [
        (GRAPH_FORMS, &["ExprKind", "Callee"][..]),
        (TYPE_FORMS, &["Type", "NamedKind", "DeclarationKind"][..]),
    ] {
        for &(file, baseline, expected) in forms {
            let source = std::fs::read_to_string(root.join(file)).unwrap();
            assert_eq!(
                reads(source.parse().unwrap(), names),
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
    assert_eq!(reads(source.parse().unwrap(), &["ExprKind", "Callee"]), 2);
}
