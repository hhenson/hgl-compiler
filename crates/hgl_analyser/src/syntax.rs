//! Reads of the parser's syntax tree that the analyser's passes share.
//!
//! The parser's tree (`hgl_parser`) is lossless: whitespace and comments
//! are tokens in it too. These answer the small questions every pass
//! asks of a node: the tokens directly inside it, its first child of a
//! kind, the name it uses, and what it is inside its parentheses.

use hgl_parser::{HasSpan, SyntaxKind, SyntaxNode, SyntaxToken};
use hgl_source::Span;

/// The first child node of `node` of kind `kind`.
pub(crate) fn child(node: &SyntaxNode, kind: SyntaxKind) -> Option<SyntaxNode> {
    node.children().find(|child| child.kind() == kind)
}

/// Branches checked only when a pack-key condition selects them (CTRL-16).
pub(crate) fn pack_key_branches(root: &SyntaxNode) -> impl Iterator<Item = SyntaxNode> {
    root.descendants()
        .filter(is_pack_key_if)
        .flat_map(|node| node.children().skip(1))
}

/// A conditional whose guard directly tests membership in a pack (CTRL-16).
pub(crate) fn is_pack_key_if(node: &SyntaxNode) -> bool {
    node.kind() == SyntaxKind::IfExpr
        && node
            .children()
            .next()
            .is_some_and(|guard| ungrouped(guard).kind() == SyntaxKind::PackKeyMembership)
}

/// The tokens directly inside `node`, without whitespace and comments.
pub(crate) fn tokens(node: &SyntaxNode) -> impl Iterator<Item = SyntaxToken> {
    node.children_with_tokens()
        .filter_map(|element| element.into_token())
        .filter(|token| !token.kind().is_trivia())
}

/// True when a token of `kind` is directly inside `node`.
pub(crate) fn has_token(node: &SyntaxNode, kind: SyntaxKind) -> bool {
    tokens(node).any(|token| token.kind() == kind)
}

/// What `node` is with the parentheses around it taken off. EXPR-1:
/// "parentheses group", so `((a))` is `a`.
pub(crate) fn ungrouped(mut node: SyntaxNode) -> SyntaxNode {
    while node.kind() == SyntaxKind::ParenExpr {
        match node.children().next() {
            Some(inner) => node = inner,
            None => break,
        }
    }
    node
}

/// TYPE-18: the innermost `NameExpr` or `NamedType` node covering `span`
/// within `root`.
pub(crate) fn name_node_for_span(root: &SyntaxNode, span: Span) -> Option<SyntaxNode> {
    let mut current = root.clone();
    let mut found = None;
    loop {
        if matches!(current.kind(), SyntaxKind::NameExpr | SyntaxKind::NamedType) {
            found = Some(current.clone());
        }
        let next = current.children().find(|child| {
            let child_span = child.span();
            child_span.start <= span.start && span.end <= child_span.end
        });
        match next {
            Some(child) => current = child,
            None => return found,
        }
    }
}

// ---- Law queries for the readers of the parser's tree ----
//
// The law readers (`crate::laws`) read the body tree. A reader that
// still holds a node, until its slice of #1254 converts it, hands them
// the use the node lowered to, through the bridge (body-tree design,
// "Mixed readers").

/// The owner `node` is written in, its body and the use it lowered to.
pub(crate) fn written_use<'p>(
    program: &'p crate::Program,
    node: &SyntaxNode,
) -> Option<(
    crate::body::OwnerId,
    &'p crate::body::OwnerBody,
    crate::body::Use,
)> {
    let tree = program.body_tree.as_ref()?;
    let (owner, used) = tree.bridge.locate_node(&tree.store, node)?;
    Some((owner, tree.store.owner(owner), used))
}

// ---- The constant reader, for the readers of the parser's tree ----
//
// The constant reader (`crate::constant`) reads the body tree (slice 4,
// #1440). A typing reader that still holds a node, until its slice of
// #1254 converts it, hands it the use the node lowered to, through the
// bridge (body-tree design, "Mixed readers").

/// Locate a constant in the requested input. Two headers can share a
/// parsed tree (#1469), even when UNIT-14 discards one application.
pub(crate) fn use_of<'p>(
    program: &'p crate::Program,
    file: hgl_source::FileId,
    node: &SyntaxNode,
) -> Option<(
    crate::body::OwnerId,
    &'p crate::body::OwnerBody,
    crate::body::Use,
)> {
    let tree = program.body_tree.as_ref()?;
    // Only a shared tree needs a search for another input header.
    let (owner, body, used) = written_use(program, node)?;
    if tree.store.files[body.key.file as usize].file == file {
        return Some((owner, body, used));
    }
    let header = tree
        .store
        .files
        .iter()
        .position(|input| input.file == file)?;
    let owner = tree.bridge.site_in_file(&tree.store, header, node)?.owner;
    Some((
        owner,
        tree.store.owner(owner),
        tree.bridge.use_of(&tree.store, owner, node)?,
    ))
}

/// [`crate::constant::read`] of the constant expression `node`. A node
/// that is no term's use, an argument or a binder, is no constant
/// expression.
#[cfg(test)]
pub(crate) fn constant_read(
    node: &SyntaxNode,
    expected: Option<&crate::types::Type>,
    scope: &crate::constant::Scope,
) -> Result<crate::types::ConstantValue, crate::constant::Fault> {
    let (owner, _, used) =
        use_of(scope.program, scope.file, node).ok_or(crate::constant::Fault::NotConstant)?;
    crate::constant::read((owner, used), expected, scope)
}

/// [`crate::constant::typed`] of the constant expression `node`, as
/// found by [`use_of`].
pub(crate) fn constant_typed(
    node: &SyntaxNode,
    expected: Option<&crate::types::Type>,
    scope: &crate::constant::Scope,
) -> Result<crate::constant::Typed, crate::constant::Fault> {
    let (owner, _, used) =
        use_of(scope.program, scope.file, node).ok_or(crate::constant::Fault::NotConstant)?;
    crate::constant::typed((owner, used), expected, scope)
}

/// [`crate::constant::is_unevaluated_type_query_use`] of the name
/// `node` (TYPE-18).
pub(crate) fn is_unevaluated_type_query_use(
    program: &crate::Program,
    file: hgl_source::FileId,
    node: &SyntaxNode,
) -> bool {
    let Some((owner, body, used)) = use_of(program, file, node) else {
        return false;
    };
    crate::constant::is_unevaluated_type_query_use(program, owner, body, used)
}

/// The literal the literal token `token` writes, as the builder makes
/// its atom.
pub(crate) fn literal_atom(token: &SyntaxToken) -> Option<crate::body::terms::Literal> {
    use crate::body::terms::Literal;
    let text: Box<str> = token.text().into();
    Some(match token.kind() {
        SyntaxKind::Int => Literal::Integer(text),
        SyntaxKind::Float => Literal::Float(text),
        SyntaxKind::Str => Literal::String(text),
        SyntaxKind::KwTrue => Literal::Bool(true),
        SyntaxKind::KwFalse => Literal::Bool(false),
        SyntaxKind::KwNull => Literal::Null,
        SyntaxKind::Duration => Literal::Duration(text),
        SyntaxKind::Tenor => Literal::Tenor(text),
        SyntaxKind::Temporal => Literal::Temporal(text),
        _ => return None,
    })
}

/// [`crate::constant::literal`] of the literal token `token`.
pub(crate) fn literal(token: &SyntaxToken) -> Option<(crate::hir::Value, crate::types::Scalar)> {
    crate::constant::literal(&literal_atom(token)?)
}

// ---- Written types, for the readers of the parser's tree ----
//
// The type reader (`crate::read`) reads the body tree (slice 4, #1440).
// These read the same written forms of a node for the readers not yet
// converted.

/// True for a node that is a type.
pub(crate) fn is_type(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::ScalarType
            | SyntaxKind::NamedType
            | SyntaxKind::PackMemberType
            | SyntaxKind::StripNullType
            | SyntaxKind::TupleType
            | SyntaxKind::ListType
            | SyntaxKind::SetType
            | SyntaxKind::DictType
            | SyntaxKind::RollingWindowType
            | SyntaxKind::EndpointType
            | SyntaxKind::SignalType
            | SyntaxKind::AtomicType
            | SyntaxKind::ResultType
            | SyntaxKind::ErrorType
            | SyntaxKind::DeltaType
            | SyntaxKind::NullableType
    )
}

/// The first child node of `node` that is a type.
pub(crate) fn type_child(node: &SyntaxNode) -> Option<SyntaxNode> {
    node.children().find(|child| is_type(child.kind()))
}

/// The default of a parameter or struct member: its first child node
/// after the `=`.
pub(crate) fn default_of(node: &SyntaxNode) -> Option<SyntaxNode> {
    node.children_with_tokens()
        .skip_while(|element| element.kind() != SyntaxKind::Eq)
        .find_map(|element| element.into_node())
}

/// The member that writes the initializer of `field`, identified by its
/// first token.
pub(crate) fn field_initializer(
    declaration: &SyntaxNode,
    field: &crate::types::Field,
) -> Option<SyntaxNode> {
    declaration
        .children()
        .filter(|member| member.kind() == SyntaxKind::StructMember)
        .find(|member| {
            tokens(member)
                .next()
                .is_some_and(|name| name.span().start == field.at.span.start)
        })
        .and_then(|member| default_of(&member))
}

/// The parameters a function, an operator or a native function
/// declares, as written.
pub(crate) fn parameters(declaration: &SyntaxNode) -> Vec<SyntaxNode> {
    declaration
        .children()
        .filter(|list| {
            matches!(
                list.kind(),
                SyntaxKind::ConfigParamList | SyntaxKind::ParamList
            )
        })
        .flat_map(|list| list.children())
        .filter(|parameter| parameter.kind() == SyntaxKind::Param)
        .collect()
}

/// [`crate::read::bare_struct_generic_defaults`], each default as the
/// node it was made at (GEN-2).
pub(crate) fn bare_struct_generic_defaults(
    program: &crate::Program,
    module: usize,
    declaration: usize,
) -> Option<(hgl_source::FileId, Vec<SyntaxNode>)> {
    let (file, owner, defaults) =
        crate::read::bare_struct_generic_defaults(program, module, declaration)?;
    let tree = program.body_tree.as_ref()?;
    let nodes = defaults
        .into_iter()
        .map(|used| tree.bridge.node_of_use(&tree.store, owner, used).cloned())
        .collect::<Option<Vec<SyntaxNode>>>()?;
    Some((file, nodes))
}
