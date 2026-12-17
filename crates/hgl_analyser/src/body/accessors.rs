//! The syntax a record of the program keeps, for the callers outside the
//! analyser: `hgl_doc`'s views and the driver's configuration
//! replacement. They are here because a signature that names a parser
//! type belongs to the builder module (body-tree design, #1653). No
//! analyser pass calls them.

use hgl_parser::SyntaxNode;

use crate::program::{Declaration, ModuleFile, StoreStatement, Test};

impl Declaration {
    /// The declaration's syntax tree.
    pub fn syntax_node(&self) -> &SyntaxNode {
        self.syntax.syntax_node()
    }
}

impl Test {
    /// The test's syntax tree.
    pub fn syntax_node(&self) -> &SyntaxNode {
        self.syntax.syntax_node()
    }
}

impl ModuleFile {
    /// The file's syntax tree: its root, a `SourceFile`.
    pub fn syntax_node(&self) -> &SyntaxNode {
        self.syntax.syntax_node()
    }
}

impl StoreStatement {
    /// The statement's syntax tree, exposed for CLI configuration replacement.
    pub fn syntax_node(&self) -> &SyntaxNode {
        self.syntax.syntax_node()
    }
}
