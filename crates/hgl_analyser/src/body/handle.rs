//! The parse handle (#1554): what a record of the program keeps of the
//! parser's tree, opaque outside this builder module (body-tree design,
//! "Records"; #1443 names it the parse handle).
//!
//! The bridge gives one for an owner's own node, a file's root and an
//! `errors` block ([`super::Bridge::handle`], `file_handle`,
//! `error_codes_handle`). A converted pass attaches it to the record it
//! makes and cannot read it: the handle has no method a pass can call,
//! so `bridge.handle(owner).descendants()` does not compile. It becomes
//! the record's syntax field by `From`, whose target is a parser type a
//! converted file may not name (`boundary`). Slice 7 (#1443) makes the
//! records' fields the handle itself.

use hgl_parser::SyntaxNode;
use hgl_parser::ast::{ErrorCodesDecl, SourceFile};

/// A node of the parser's tree, held for the readers not yet converted.
/// Its field is private: only this module opens it.
#[derive(Debug, Clone)]
pub(crate) struct ParseHandle<T = SyntaxNode>(T);

impl<T> ParseHandle<T> {
    /// The handle of `node`; made by the bridge.
    pub(super) fn new(node: T) -> Self {
        ParseHandle(node)
    }
}

// A record's syntax field is still the parser's type, so each handle
// converts into it. Rust's orphan rule allows `From<ParseHandle<…>>` for
// a foreign type because the handle is this crate's, one impl per type.

impl From<ParseHandle> for SyntaxNode {
    fn from(handle: ParseHandle) -> Self {
        handle.0
    }
}

impl From<ParseHandle<SourceFile>> for SourceFile {
    fn from(handle: ParseHandle<SourceFile>) -> Self {
        handle.0
    }
}

impl From<ParseHandle<ErrorCodesDecl>> for ErrorCodesDecl {
    fn from(handle: ParseHandle<ErrorCodesDecl>) -> Self {
        handle.0
    }
}
