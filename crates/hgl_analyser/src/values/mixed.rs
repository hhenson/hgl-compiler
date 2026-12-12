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
        super::required(
            tree.bridge
                .site_of(&tree.store, owner, node)
                .or_else(|| tree.bridge.locate_site(node)),
        )
    }

    /// Resolve the use in this read's owner first. Two inputs can share a
    /// parsed tree (#1469). A nested declaration can own the node itself.
    pub(super) fn use_in_read(&self, node: &SyntaxNode) -> Option<(OwnerId, Use)> {
        let tree = self.env.tree();
        let owner = self.env.read_root().owner;
        tree.bridge
            .use_of(&tree.store, owner, node)
            .map(|used| (owner, used))
            .or_else(|| tree.bridge.locate_node(&tree.store, node))
    }

    /// Materialize the node for a family that still takes one.
    pub(super) fn written_node(&self, site: Site) -> &SyntaxNode {
        super::required(self.env.tree().bridge.node_of_site(site))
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

use super::Written;
use crate::types::Type;

impl<'a> Typer<'a> {
    /// Resolve an operand while the caller still holds a parser node.
    pub(super) fn operand_node(&self, node: &SyntaxNode) -> Written<'a> {
        let (owner, used) = super::required(self.use_in_read(node));
        self.env.program.operand_use(owner, used)
    }

    /// Expression dispatch moves in C4.
    pub(super) fn expression_use(&mut self, value: Written<'_>, expected: Option<&Type>) -> Expr {
        self.expression(&self.written_node(value.site()).clone(), expected)
    }
}

use crate::constant::{Fault, Typed};
use crate::program::{Declaration, Program};
use crate::types::{Argument, ConstantValue, GenericParameter, Parameter};
use hgl_source::FileId;

/// The spelling unconverted call readers retain in a constant argument.
pub(super) fn constant_text(node: &SyntaxNode) -> String {
    node.text().to_string().trim().to_owned()
}

/// Materialize a GEN-2 default for a caller still taking a node.
pub(super) fn generic_default(
    program: &Program,
    declaration: &Declaration,
    generic: &GenericParameter,
) -> Option<SyntaxNode> {
    let value = super::constants::generic_default(program, declaration, generic)?;
    program
        .typing_tree()
        .bridge
        .node_of_site(value.site())
        .cloned()
}

/// Materialize an omitted argument for an unconverted candidate reader.
pub(super) fn default_at(
    program: &Program,
    declaration: &Declaration,
    parameter: &Parameter,
) -> Option<SyntaxNode> {
    let value = super::constants::default_at(program, declaration, parameter)?;
    program
        .typing_tree()
        .bridge
        .node_of_site(value.site())
        .cloned()
}

impl<'a> Typer<'a> {
    fn in_file(&self, file: FileId, node: &SyntaxNode) -> Result<Written<'a>, Fault> {
        let (owner, _, used) =
            crate::syntax::use_of(self.env.program, file, node).ok_or(Fault::NotConstant)?;
        Ok(self.env.program.operand_use(owner, used))
    }

    /// A constant in its defining scope.
    pub(super) fn typed_in(
        &self,
        file: FileId,
        node: &SyntaxNode,
        expected: Option<&Type>,
    ) -> Result<Typed, Fault> {
        self.typed_value(self.in_file(file, node)?, expected)
    }

    /// A constant fitted to its place.
    pub(super) fn read_in(
        &self,
        file: FileId,
        node: &SyntaxNode,
        expected: Option<&Type>,
    ) -> Result<ConstantValue, Fault> {
        self.read_value(self.in_file(file, node)?, expected)
    }

    /// The current file supplies the constant.
    pub(super) fn read_constant(
        &self,
        node: &SyntaxNode,
        expected: Option<&Type>,
    ) -> Result<ConstantValue, Fault> {
        self.read_in(self.env.file, node, expected)
    }

    /// The public operator supplies a default to a candidate.
    pub(super) fn read_instance_default(
        &self,
        file: FileId,
        node: &SyntaxNode,
        expected: &Type,
        args: (&[GenericParameter], &[Argument]),
    ) -> Result<ConstantValue, Fault> {
        self.instance_default_value(self.in_file(file, node)?, expected, args)
    }
}
