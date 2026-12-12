//! Temporary adapters for typing families still holding parser nodes.
//! Resolve their exact occurrences before handing a read to the shared typer.
//! Lookups in the opposite direction use the indexed site chosen by that typer.

use hgl_diagnostics::Location;
use hgl_parser::{HasSpan, SyntaxNode};

use super::{Construct, Typer};
use crate::body::{OwnerId, Site, Use};
use crate::hir::Expr;

impl Typer<'_> {
    /// The source location an unconverted reader attaches to HIR.
    pub(super) fn at(&self, node: &SyntaxNode) -> Location {
        Location::new(self.env.file, node.span())
    }

    /// Preserve the identity of a node even when a wrapper shares its span.
    pub(super) fn written_site(&self, node: &SyntaxNode) -> Site {
        let tree = self.env.tree();
        let owner = self.env.read_root().owner;
        tree.bridge
            .site_of(&tree.store, owner, node)
            .or_else(|| tree.bridge.locate_site(node))
            .expect("a written construct has a site")
    }

    /// Resolve the use in this read's owner first. Two inputs can share a
    /// parsed tree (#1469). A nested declaration can own the node itself.
    pub(super) fn use_in_read(&self, node: &SyntaxNode) -> Option<(OwnerId, Use)> {
        let tree = self.env.tree();
        let owner = self.env.read_root().owner;
        tree.bridge
            .use_of(owner, node)
            .map(|used| (owner, used))
            .or_else(|| tree.bridge.locate_node(node))
    }

    /// Materialize the node for a family that still takes one.
    pub(super) fn written_node(&self, site: Site) -> &SyntaxNode {
        self.env
            .tree()
            .bridge
            .node_of_site(site)
            .expect("a written site has a node")
    }

    /// Start a statement's budget at the exact occurrence handed to the reader.
    pub(super) fn begin_written_construct(&mut self, node: &SyntaxNode) -> Option<Construct> {
        self.begin_construct(self.written_site(node))
    }

    /// The outermost node with this location in the current scope.
    pub(super) fn node_at(&self, at: Location) -> Option<SyntaxNode> {
        self.site_at(at).map(|site| self.written_node(site).clone())
    }

    /// The outermost written node at the expression's location.
    pub(super) fn syntax_of(&self, expression: &Expr) -> Option<SyntaxNode> {
        self.node_at(expression.at)
    }
}
