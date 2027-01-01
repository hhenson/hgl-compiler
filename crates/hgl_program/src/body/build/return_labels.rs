//! CTRL-6: the store of a program in which some `return`s before a label end
//! before the name `case`. The parser kept the label that the name then begins
//! (`hgl_parser::with_returns_ended`). Only files that hold one are built again.

use std::collections::HashMap;
use std::sync::Arc;

use hgl_diagnostics::Location;
use hgl_parser::{Comparisons, HasSpan, SyntaxNode, with_returns_ended};
use hgl_source::{FileId, Span};
use rowan::{NodeOrToken, TextRange};

use super::{BodyStore, Builder};
use crate::ParsedFile;

impl BodyStore {
    /// This store with each `return` that takes a name of `ended` ended before
    /// it. `files` are what the store was built from, in any order. One owner
    /// has at most one of the names: two in one `switch` change one another.
    ///
    /// Owners keep their IDs, and every byte its position.
    pub fn with_returns_ended(&self, files: &[ParsedFile], ended: &[Location]) -> BodyStore {
        let mut names: HashMap<FileId, Vec<Span>> = HashMap::new();
        for name in ended {
            names.entry(name.file).or_default().push(name.span);
        }
        let parsed: HashMap<FileId, &ParsedFile> =
            files.iter().map(|file| (file.file, file)).collect();
        let mut builder = Builder::default();
        let mut owners = self.owners.as_slice();
        for (index, header) in self.files.iter().enumerate() {
            let count = owners.partition_point(|owner| owner.key.file as usize <= index);
            let (own, later) = owners.split_at(count);
            owners = later;
            if let Some(names) = names.get(&header.file) {
                builder.file(index as u32, &file_with_ended(parsed[&header.file], names));
            } else {
                builder.files.push(header.clone());
                builder.owners.extend(own.iter().map(Arc::clone));
            }
        }
        debug_assert_eq!(builder.owners.len(), self.owners.len());
        BodyStore {
            files: builder.files,
            owners: builder.owners,
        }
    }
}

/// `parsed` and its examples with the `return`s that take `names` ended.
fn file_with_ended(parsed: &ParsedFile, names: &[Span]) -> ParsedFile {
    let mut ended = parsed.clone();
    ended.root = with_returns_ended(&parsed.root, &[&parsed.comparisons], names);
    // SDOC-9: the examples of a file stand in one tree beside its own.
    let fence = parsed
        .examples
        .first()
        .and_then(|example| example.test.parent());
    if let Some(fence) = fence {
        let readings: Vec<&Comparisons> = parsed
            .examples
            .iter()
            .map(|example| &example.comparisons)
            .collect();
        let fence = with_returns_ended(&fence, &readings, names);
        for example in &mut ended.examples {
            example.test = same_node(&fence, &example.test);
            example.owner = same_node(&ended.root, &example.owner);
        }
    }
    ended
}

/// The node of `root` that stands where `node` does in the tree it was made
/// from.
fn same_node(root: &SyntaxNode, node: &SyntaxNode) -> SyntaxNode {
    let span = node.span();
    let inner = match root.covering_element(TextRange::new(span.start.into(), span.end.into())) {
        NodeOrToken::Node(inner) => Some(inner),
        NodeOrToken::Token(token) => token.parent(),
    };
    inner
        .and_then(|inner| {
            inner
                .ancestors()
                .find(|found| found.kind() == node.kind() && found.span() == span)
        })
        .expect("only a `switch` is replaced")
}
