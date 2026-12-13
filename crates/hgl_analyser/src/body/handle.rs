//! Opaque roots for consumers of the completed program (#1554, #1443).
//! Analysis creates empty handles. The builder fills them after all
//! passes finish, so even a stand-in for an ownerless query needs no node.

use hgl_parser::SyntaxNode;

use super::Built;
use crate::{ParsedFile, Program};

/// Only the builder can supply or open a root. There is no conversion to a node.
#[derive(Clone, Default)]
pub(crate) struct ParseHandle(Option<SyntaxNode>);

// A derived Debug would let alternate formatting reveal the whole subtree.
impl std::fmt::Debug for ParseHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ParseHandle(..)")
    }
}

impl ParseHandle {
    /// Whether the result has been connected to its parser input.
    #[cfg(test)]
    pub(super) fn attached(&self) -> bool {
        self.0.is_some()
    }

    /// Only external accessors on the completed program may open a handle.
    pub(super) fn syntax_node(&self) -> &SyntaxNode {
        self.0.as_ref().expect("syntax is attached after analysis")
    }
}

impl Built {
    /// Attach only file and owner roots, by their IDs. No semantic pass
    /// receives the roots or the parser inputs.
    pub(super) fn attach(self, files: &[ParsedFile], program: &mut Program) {
        let handle = |owner: super::OwnerId| ParseHandle(Some(self.roots[owner.index()].clone()));
        for module in &mut program.modules {
            for file in &mut module.files {
                file.syntax = ParseHandle(Some(files[file.header].root.clone()));
            }
            for declaration in &mut module.declarations {
                declaration.syntax = handle(declaration.owner.expect("a published declaration"));
            }
            for test in &mut module.tests {
                test.syntax = handle(test.owner);
            }
            for statement in &mut module.store {
                statement.syntax = handle(statement.owner);
            }
            if let Some(run) = &mut module.run {
                run.syntax = handle(run.owner);
            }
            for ((_, slot), &owner) in module
                .instantiations
                .iter_mut()
                .zip(&module.instantiation_owners)
            {
                *slot = handle(owner);
            }
            for ((_, slot), &owner) in module
                .error_blocks
                .iter_mut()
                .zip(&module.error_block_owners)
            {
                *slot = handle(owner);
            }
        }
    }
}
