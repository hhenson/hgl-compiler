//! CTRL-6: the store of a program in which a `return` before a label ends
//! before the name `case`. The parser kept the label that the name then begins
//! (`hgl_parser::with_return_ended`). Only the file that holds it is built
//! again.

use std::sync::Arc;

use hgl_diagnostics::Location;
use hgl_parser::{Comparisons, HasSpan, SyntaxNode, with_return_ended};
use hgl_source::Span;
use rowan::{NodeOrToken, TextRange};

use super::{BodyStore, Builder};
use crate::ParsedFile;

impl BodyStore {
    /// This store with the `return` that takes the name at `name` ended before
    /// it. `files` are what the store was built from, in any order.
    ///
    /// Owners keep their IDs, and every byte its position.
    pub fn with_return_ended(&self, files: &[ParsedFile], name: Location) -> BodyStore {
        let parsed = files.iter().find(|file| file.file == name.file);
        let parsed = parsed.expect("a `return` stands in a file of the program");
        let mut builder = Builder::default();
        let mut owners = self.owners.as_slice();
        for (index, header) in self.files.iter().enumerate() {
            let count = owners.partition_point(|owner| owner.key.file as usize <= index);
            let (own, later) = owners.split_at(count);
            owners = later;
            if header.file == name.file {
                builder.file(index as u32, &file_with_ended(parsed, name.span));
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

/// `parsed` and its examples with the `return` that takes `name` ended.
fn file_with_ended(parsed: &ParsedFile, name: Span) -> ParsedFile {
    let mut ended = parsed.clone();
    ended.root = with_return_ended(&parsed.root, &[&parsed.comparisons], name);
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
        let fence = with_return_ended(&fence, &readings, name);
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
        .expect("only a `switch` changes")
}
