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
    ("tests.rs", 12, 9),
    ("apps.rs", 1, 0),
    ("control.rs", 4, 1),
    ("each.rs", 1, 0),
    ("keyed.rs", 86, 17),
    ("nodes.rs", 17, 16),
    ("scheduling.rs", 6, 6),
    ("store.rs", 32, 2),
];

fn reads(stream: TokenStream) -> usize {
    let tokens: Vec<_> = stream.into_iter().collect();
    let nested: usize = tokens
        .iter()
        .map(|tree| match tree {
            TokenTree::Group(group) => reads(group.stream()),
            _ => 0,
        })
        .sum();
    nested
        + tokens
            .windows(3)
            .filter(|path| {
                matches!(path,
                    [TokenTree::Ident(name), TokenTree::Punct(first), TokenTree::Punct(second)]
                        if (name == "ExprKind" || name == "Callee")
                            && first.as_char() == ':' && first.spacing() == Spacing::Joint
                            && second.as_char() == ':'
                )
            })
            .count()
}

#[test]
fn graph_form_reads_match_the_table() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/emit");
    for &(file, baseline, expected) in GRAPH_FORMS {
        let source = std::fs::read_to_string(root.join(file)).unwrap();
        assert_eq!(
            reads(source.parse().unwrap()),
            expected,
            "{file} (started at {baseline})"
        );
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
    assert_eq!(reads(source.parse().unwrap()), 2);
}
