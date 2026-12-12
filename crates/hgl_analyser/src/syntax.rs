//! Reads of the parser's syntax tree that the analyser's passes share.
//!
//! The parser's tree (`hgl_parser`) is lossless: whitespace and comments
//! are tokens in it too. These answer the small questions every pass
//! asks of a node: the tokens directly inside it, its first child of a
//! kind, the name it uses, and what it is inside its parentheses.

use hgl_lexer::literal::decode_string;
use hgl_parser::{HasSpan, SyntaxKind, SyntaxNode, SyntaxToken};
use hgl_source::Span;

/// EXPR-9: the written entries of a list, set or keyed collection.
pub(crate) fn is_collection_literal(node: &SyntaxNode) -> bool {
    matches!(
        node.kind(),
        SyntaxKind::SequenceExpr | SyntaxKind::SetExpr | SyntaxKind::KeyedExpr
    )
}

/// EXPR-9: an empty literal needs its member types from its place.
pub(crate) fn is_empty_collection_literal(node: &SyntaxNode) -> bool {
    let node = ungrouped(node.clone());
    is_collection_literal(&node) && node.children().next().is_none()
}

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

/// EXPR-9, TYPE-5: only one unquoted word can also be a field label.
pub(crate) fn keyed_field_name(key: &SyntaxNode) -> Option<SyntaxToken> {
    if key.children().next().is_some() {
        return None;
    }
    let token = tokens(key).next()?;
    (key.kind() == SyntaxKind::NameExpr
        || matches!(
            token.kind(),
            SyntaxKind::KwTrue | SyntaxKind::KwFalse | SyntaxKind::KwNull
        ))
    .then_some(token)
}

pub(crate) fn is_keyed_field_name(key: &SyntaxNode) -> bool {
    let Some(pair) = key.parent() else {
        return false;
    };
    pair.kind() == SyntaxKind::SequencePair
        && pair.children().next().as_ref() == Some(key)
        && pair
            .parent()
            .is_some_and(|literal| literal.kind() == SyntaxKind::KeyedExpr)
        && keyed_field_name(key).is_some()
}

/// The tokens directly inside `node`, without whitespace and comments.
pub(crate) fn tokens(node: &SyntaxNode) -> impl Iterator<Item = SyntaxToken> {
    node.children_with_tokens()
        .filter_map(|element| element.into_token())
        .filter(|token| !token.kind().is_trivia())
}

/// Whether a declaration acknowledges a warning by its code (ERR-10).
pub(crate) fn suppresses_warning(node: &SyntaxNode, code: &str) -> bool {
    node.children()
        .filter(|annotation| annotation.kind() == SyntaxKind::WarningAnnotation)
        .filter_map(|annotation| tokens(&annotation).find(|token| token.kind() == SyntaxKind::Str))
        .any(|string| decode_string(string.text()).is_ok_and(|value| value == code))
}

/// True when a token of `kind` is directly inside `node`.
pub(crate) fn has_token(node: &SyntaxNode, kind: SyntaxKind) -> bool {
    tokens(node).any(|token| token.kind() == kind)
}

/// The bare left name of a less-than expression (GEN-14).
pub(crate) fn name_before_less_than(node: &SyntaxNode) -> Option<SyntaxNode> {
    if node.kind() != SyntaxKind::BinaryExpr || !has_token(node, SyntaxKind::Lt) {
        return None;
    }
    node.children()
        .next()
        .filter(|left| left.kind() == SyntaxKind::NameExpr)
}

/// The identifier a name uses: of `alias::name` the one after the `::`,
/// otherwise its first identifier. That is the token the resolver
/// recorded the use at.
pub(crate) fn name_token(node: &SyntaxNode) -> Option<SyntaxToken> {
    let identifiers = |node: &SyntaxNode| {
        tokens(node)
            .filter(|token| token.kind() == SyntaxKind::Ident)
            .collect::<Vec<_>>()
    };
    match child(node, SyntaxKind::QualifiedName) {
        Some(qualified) => identifiers(&qualified).into_iter().nth(1),
        None => identifiers(node).into_iter().next(),
    }
}

/// The two bare names of a pack member in either parser representation (GEN-17).
pub(crate) fn pack_member_names(node: &SyntaxNode) -> Option<(SyntaxToken, SyntaxToken)> {
    if node.kind() == SyntaxKind::PackMemberType {
        let mut identifiers = tokens(node).filter(|token| token.kind() == SyntaxKind::Ident);
        return Some((identifiers.next()?, identifiers.next()?));
    }
    let mut operands = node.children();
    let bare_name = |operand: SyntaxNode| {
        if operand.kind() == SyntaxKind::NameExpr && operand.children().next().is_none() {
            name_token(&operand)
        } else {
            None
        }
    };
    Some((bare_name(operands.next()?)?, bare_name(operands.next()?)?))
}

/// The call of the pack key form `arg_keys(Ps)`, before checking its argument (GEN-17).
pub(crate) fn is_arg_keys_call(node: &SyntaxNode) -> bool {
    node.kind() == SyntaxKind::CallExpr
        && node.children().next().is_some_and(|callee| {
            callee.kind() == SyntaxKind::NameExpr
                && tokens(&callee)
                    .next()
                    .is_some_and(|name| name.text() == "arg_keys")
        })
}

/// The first enclosing node that does more than group this expression (EXPR-1).
pub(crate) fn parent_outside_grouping(node: &SyntaxNode) -> Option<SyntaxNode> {
    node.ancestors()
        .skip(1)
        .find(|parent| parent.kind() != SyntaxKind::ParenExpr)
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

/// TST-1's test-local declarations use the module's declaration syntax.
pub(crate) fn is_test_declaration(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::FnDecl
            | SyntaxKind::ConstantDecl
            | SyntaxKind::StructDecl
            | SyntaxKind::EnumDecl
            | SyntaxKind::OperatorDecl
    )
}

/// The statements of a test's block. Its declarations are checked separately.
pub(crate) fn test_statements(test: &SyntaxNode) -> impl Iterator<Item = SyntaxNode> {
    child(test, SyntaxKind::Block)
        .into_iter()
        .flat_map(|block| block.children())
        .filter(|node| !is_test_declaration(node.kind()))
}

/// True when the `inject` `node` stands among the first statements of
/// its test's block, before any that is no `inject` (TST-17).
pub(crate) fn leads_its_test(node: &SyntaxNode) -> bool {
    let in_block = node.parent().is_some_and(|block| {
        block.kind() == SyntaxKind::Block
            && block
                .parent()
                .is_some_and(|test| test.kind() == SyntaxKind::TestDecl)
    });
    let mut before = node.prev_sibling();
    while let Some(statement) = before {
        if statement.kind() != SyntaxKind::InjectDecl && !is_test_declaration(statement.kind()) {
            return false;
        }
        before = statement.prev_sibling();
    }
    in_block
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

/// [`crate::laws::predicate`] of the use `node` lowered to.
pub(crate) fn law_predicate(
    program: &crate::Program,
    node: &SyntaxNode,
) -> Option<(crate::laws::Law, String)> {
    let (_, body, used) = written_use(program, node)?;
    crate::laws::predicate(body, used)
}

/// [`crate::laws::query`] of the use `node` lowered to, written in a
/// declaration of `module`.
pub(crate) fn law_query(
    program: &crate::Program,
    module: &crate::Module,
    node: &SyntaxNode,
) -> Option<(crate::laws::Law, String)> {
    let (owner, body, used) = written_use(program, node)?;
    crate::laws::query(module, (owner, body), used)
}

/// [`crate::laws::default_parameter`] of the use the generic default
/// `node` lowered to.
pub(crate) fn law_default_parameter(
    program: &crate::Program,
    signature: &crate::types::Signature,
    node: &SyntaxNode,
) -> Option<usize> {
    let (_, body, used) = written_use(program, node)?;
    crate::laws::default_parameter(signature, body, used)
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
/// [`constant_read`] finds it.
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

/// True when `node` is the integer literal 2^63 (LEX-7), which only a
/// minus before it makes an `i64`.
pub(crate) fn is_least_magnitude(node: &SyntaxNode) -> bool {
    node.kind() == SyntaxKind::Literal
        && tokens(node).next().is_some_and(|token| {
            // A literal the lexer rejected has been reported there.
            token.kind() == SyntaxKind::Int
                && hgl_lexer::literal::decode_integer(token.text())
                    == Ok(hgl_lexer::literal::MAX_INTEGER_MAGNITUDE)
        })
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
