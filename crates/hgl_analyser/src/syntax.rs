//! Test-only bridge checks for the constant reader during migration (#1443).

use hgl_parser::SyntaxNode;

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
