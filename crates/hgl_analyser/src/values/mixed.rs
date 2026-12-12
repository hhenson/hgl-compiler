//! Temporary adapters for typing families still holding parser nodes.
//! Resolve their exact occurrences before handing a read to the shared typer.
//! Lookups in the opposite direction use the indexed site chosen by that typer.

use hgl_diagnostics::Location;
use hgl_parser::{HasSpan, SyntaxKind, SyntaxNode, SyntaxToken};

use super::{Construct, SourceUse, Typer, Written};
use crate::body::{OwnerId, Site, TokenSite, Use};
use crate::constant::Fault;
use crate::hir::{EndpointOperation, Expr, ExprKind};
use crate::types::{CallArguments, ConstantValue, Type};
use hgl_source::FileId;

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

impl<'a> Typer<'a> {
    fn in_file(&self, file: FileId, node: &SyntaxNode) -> Result<Written<'a>, Fault> {
        let (owner, _, used) =
            crate::syntax::use_of(self.env.program, file, node).ok_or(Fault::NotConstant)?;
        Ok(self.env.program.operand_use(owner, used))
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
}

impl<'a> Typer<'a> {
    /// The declarations a name is bound to, when it names declarations
    /// of a module and not a local.
    pub(super) fn declarations(&self, name: &SyntaxToken) -> Option<(usize, &'a [usize])> {
        let mut node = name.parent()?;
        if node.kind() == SyntaxKind::QualifiedName {
            node = node.parent()?;
        }
        let (owner, used) = self.use_in_read(&node)?;
        self.named_declarations(&self.env.program.operand_use(owner, used).retain())
    }
}

/// The callable expression, as it is written before the arguments.
pub(super) fn call_callee(node: &SyntaxNode) -> Option<SyntaxNode> {
    if node.kind() == SyntaxKind::CallExpr {
        node.children().next()
    } else {
        None
    }
}

impl Typer<'_> {
    /// Recover the C3/C4 dispatch input only for the duration of that read.
    pub(super) fn dispatch_node(&self, value: &SourceUse) -> SyntaxNode {
        self.written_node(value.site()).clone()
    }
    /// The unconverted reader takes a list, where the call family keeps the application.
    pub(super) fn dispatch_list(&self, call: &SourceUse) -> SyntaxNode {
        self.written_node(call.list_site().unwrap_or_else(|| call.site()))
            .clone()
    }
    /// The keyword or name a remaining reader takes as a token.
    pub(super) fn dispatch_name(&self, value: &SourceUse, token: &TokenSite) -> SyntaxToken {
        self.written_node(value.site())
            .token_at_offset(token.span.start.into())
            .right_biased()
            .filter(|part| part.span() == token.span)
            .expect("the call's written token")
    }
    /// C3, C4: an argument list's application.
    pub(super) fn application(&self, list: &SyntaxNode) -> SourceUse {
        self.operand_node(&list.parent().expect("argument list's call"))
            .retain()
            .construction()
    }
    /// C3: parameters in the expected callback's scope.
    pub(super) fn callback_parameters(
        &mut self,
        function: &SourceUse,
    ) -> Vec<(TokenSite, Option<Type>)> {
        self.anonymous_parameters(&self.dispatch_node(function))
            .into_iter()
            .map(|(name, ty)| (TokenSite::of(&name), ty))
            .collect()
    }
    /// C3: read the written callback result.
    pub(super) fn callback_result(&mut self, function: &SourceUse) -> Option<Type> {
        let annotation =
            crate::syntax::child(&self.dispatch_node(function), SyntaxKind::ReturnType)?;
        self.anonymous_type(&annotation)
    }
    /// C3: hand back the parameter tokens expected by the callback reader.
    pub(super) fn callback_definition(
        &mut self,
        function: &SourceUse,
        parameters: Vec<(TokenSite, Option<Type>)>,
        result: (Option<&Type>, bool),
        temporal: bool,
    ) -> Option<super::anonymous::AnonymousDefinition> {
        let parameters = parameters
            .into_iter()
            .map(|(name, ty)| (self.dispatch_name(function, &name), ty))
            .collect();
        self.anonymous_definition(&self.dispatch_node(function), parameters, result, temporal)
    }
    /// C3: an immediately invoked function.
    pub(super) fn invoke_anonymous(
        &mut self,
        function: &SourceUse,
        keyword: &TokenSite,
        list: &SourceUse,
        expected: Option<&Type>,
        at: Location,
    ) -> (ExprKind, Type) {
        self.call_anonymous(
            &self.dispatch_node(function),
            &self.dispatch_name(function, keyword),
            &self.dispatch_list(list),
            expected,
            at,
        )
    }
    /// TST-4: the trace reader moves with evaluation in C4.
    pub(super) fn gives_trace_use(&self, value: &SourceUse) -> bool {
        self.gives_trace(&self.dispatch_node(value))
    }
    /// TST-4: compare traces without operator selection.
    pub(super) fn compare_trace_uses(
        &mut self,
        operator: crate::hir::BinaryOperator,
        left: &SourceUse,
        right: &SourceUse,
    ) -> (ExprKind, Type) {
        self.trace_comparison(
            operator,
            &self.dispatch_node(left),
            &self.dispatch_node(right),
        )
    }
    /// C4: endpoint dispatch.
    pub(super) fn invoke_endpoint(
        &mut self,
        operation: EndpointOperation,
        name: &TokenSite,
        list: &SourceUse,
    ) -> (ExprKind, Type) {
        self.endpoint(
            operation,
            &self.dispatch_name(list, name),
            &self.dispatch_list(list),
        )
    }
    /// C4: written generic arguments of a scheduled endpoint.
    pub(super) fn scheduled_inputs(&mut self, node: &SourceUse, name: &TokenSite) {
        self.scheduled_generics(&self.dispatch_node(node), &self.dispatch_name(node, name))
    }
    /// C4: written generic arguments of other endpoints.
    pub(super) fn endpoint_inputs(
        &mut self,
        call: &SourceUse,
        name: &TokenSite,
        given: Option<&CallArguments>,
        kind: &ExprKind,
    ) {
        self.endpoint_generics(&self.dispatch_name(call, name), given, kind)
    }
    /// C4: an activity query over a pack.
    pub(super) fn activity_input(
        &mut self,
        call: &SourceUse,
        name: &TokenSite,
        arg: &SourceUse,
        given: Option<&CallArguments>,
    ) -> Option<(ExprKind, Type)> {
        self.packed_activity(
            &self.dispatch_name(call, name),
            &self.dispatch_node(arg),
            given,
        )
    }
    /// C4: an endpoint passed by name.
    pub(super) fn endpoint_value(&mut self, node: &SourceUse, defer: bool) -> Expr {
        self.read_endpoint_given(&self.dispatch_node(node), defer)
    }
    /// C4: expression dispatch with the trial's fit.
    pub(super) fn fitted_input(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        value_use: super::control::ValueUse,
        fit: super::expressions::ExpressionFit,
    ) -> Expr {
        self.expression_with_fit_read(&self.dispatch_node(node), expected, value_use, fit)
    }
    /// C4: recovery dispatch for an unplaced argument.
    pub(super) fn unknown_input(&mut self, node: &SourceUse) -> Expr {
        self.unknown_operand(&self.dispatch_node(node))
    }
    /// C4: a function passed by name.
    pub(super) fn named_function(&self, node: &SourceUse) -> Option<(usize, usize)> {
        self.function_name(&self.dispatch_node(node))
    }
}
