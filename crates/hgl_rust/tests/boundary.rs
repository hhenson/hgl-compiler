//! The boundary between lowering and this transpiler: it reads no expression
//! and no callee of the typed tree, so every decision about them is
//! lowering's (`docs/design/hgl-rust/DESIGN.md` 4). The counter is that of
//! `crates/hgl_hgraph/tests/graph_boundary.rs`, whose counts only fall.

use std::fs;
use std::path::Path;

use proc_macro2::{Spacing, TokenStream, TokenTree};

/// How many paths in `stream`, macro bodies too, start at `ExprKind` or
/// `Callee`. Comments and literals are no such tokens.
fn reads(stream: TokenStream) -> usize {
    let tokens: Vec<_> = stream.into_iter().collect();
    let nested: usize = tokens
        .iter()
        .map(|tree| match tree {
            TokenTree::Group(group) => reads(group.stream()),
            _ => 0,
        })
        .sum();
    let paths = tokens.windows(3).filter(|path| {
        matches!(path,
            [TokenTree::Ident(name), TokenTree::Punct(first), TokenTree::Punct(second)]
                if (name == "ExprKind" || name == "Callee")
                    && first.as_char() == ':' && first.spacing() == Spacing::Joint
                    && second.as_char() == ':'
        )
    });
    nested + paths.count()
}

#[test]
fn no_source_reads_an_expression_or_a_callee() {
    let mut directories = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    let mut seen = 0;
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                directories.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let source = fs::read_to_string(&path).unwrap();
                assert_eq!(reads(source.parse().unwrap()), 0, "{}", path.display());
                seen += 1;
            }
        }
    }
    assert!(seen > 3);
}

#[test]
fn a_path_in_a_macro_counts_and_prose_does_not() {
    let source = r#"
        // Callee::Function
        fn test(x: ExprKind) {
            matches!(x, ExprKind::Call { callee: Callee::Anonymous(_), .. });
            let message = "ExprKind::Local";
        }
    "#;
    assert_eq!(reads(source.parse().unwrap()), 2);
}
