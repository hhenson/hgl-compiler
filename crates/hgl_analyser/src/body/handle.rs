//! The parse handle (#1554): what a record of the program keeps of the
//! parser's tree, opaque to a converted pass (body-tree design,
//! "Records"; #1443 names it the parse handle).
//!
//! The bridge gives one for an owner's own node, a file's root and an
//! `errors` block ([`super::Bridge::handle`], `file_handle`,
//! `error_codes_handle`), and a record keeps it as it is: `Declaration`,
//! `Test`, `RunStatement`, `StoreStatement` and `ModuleFile` in their
//! `syntax` field, and `Module` in `instantiations` and `error_blocks`.
//! A converted pass attaches it and cannot read it. The handle converts
//! into nothing, and its one reader, [`ParseHandle::syntax_node`], is a
//! name the syntax-access check forbids as a token (`boundary`), however
//! it is called: a method, a path such as `ParseHandle::syntax_node(&h)`,
//! or across spaces and lines. So neither
//! `bridge.handle(owner).descendants()` nor a node taken by inference
//! from a record compiles or passes the check. A reader not yet
//! converted opens it with `syntax_node`.

use hgl_parser::SyntaxNode;

/// A node of the parser's tree, held for the readers not yet converted.
/// Its field is private: [`ParseHandle::syntax_node`] is the one way in.
/// Its `Debug` prints no part of the node (below).
#[derive(Clone)]
pub(crate) struct ParseHandle<T = SyntaxNode>(T);

// Written by hand: a derived `Debug` would print the node, and rowan's
// alternate form (`{:#?}`) prints its whole subtree, text included, so a
// pass could read the tree through a record's debug output (#1554
// review).
impl<T> std::fmt::Debug for ParseHandle<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ParseHandle(..)")
    }
}

impl<T> ParseHandle<T> {
    /// The handle of `node`. The bridge makes them; a reader not yet
    /// converted makes one for a stand-in no owner holds (a written type
    /// query). Making one reads nothing.
    pub(crate) fn new(node: T) -> Self {
        ParseHandle(node)
    }

    /// The node, for a reader not yet converted to the store. A converted
    /// file may not name it (`boundary::FORBIDDEN_TOKENS`).
    pub(crate) fn syntax_node(&self) -> &T {
        &self.0
    }
}
