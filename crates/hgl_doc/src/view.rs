//! The SDOC-4 view of a declaration, a test and a module file: their
//! written signatures, comments, parameters and initializers, read after
//! analysis for the model (`crate::extract`).
//!
//! Each view reads the syntax a record keeps, through the record's
//! `syntax_node` accessor. #1653 V2 retires that route.

mod comment;
#[cfg(test)]
mod comparison;
mod signature;

use std::collections::HashMap;

use hgl_analyser::{Declaration, Detail, Module, ModuleFile, Test};
use hgl_diagnostics::Location;
use hgl_parser::ast::{AstNode, SourceFile};
use hgl_parser::{HasSpan, SyntaxKind, SyntaxNode};
use hgl_source::Span;

pub(crate) use comment::{CommentDocumentation, Fence, Markdown};
pub(crate) use signature::{SignaturePart, WrittenSignature};

/// The written parts of a declaration's analysed interface (SDOC-4).
pub(crate) struct DeclarationDocumentation {
    /// The declaration's signature, comment and initializer.
    pub item: ItemDocumentation,
    /// Configuration, ordinary and generic parameters by their name location.
    pub parameters: HashMap<Location, WrittenParameter>,
    /// The written result annotation.
    pub result: Option<String>,
    /// The written requirement clause.
    pub requires: Option<String>,
    /// Written operator property clauses in source order.
    pub properties: Vec<String>,
    /// Whether the struct is marked abstract.
    pub abstract_struct: bool,
    /// Written fields, enum members or properties by their name location.
    pub members: HashMap<Location, ItemDocumentation>,
}

/// The display text for a declaration, member or test (SDOC-4).
pub(crate) struct ItemDocumentation {
    /// The written header with reference sites.
    pub signature: WrittenSignature,
    /// The attached SDOC comment, when present.
    pub comment: Option<CommentDocumentation>,
    /// The written initializer expression, when present.
    pub initializer: Option<String>,
}

impl ItemDocumentation {
    fn read(node: &SyntaxNode, binding: Span) -> Self {
        Self {
            signature: signature::read(node, binding),
            comment: comment::read(node),
            initializer: initializer(node),
        }
    }
}

/// One parameter as written in the source (SDOC-4).
pub(crate) struct WrittenParameter {
    /// The written parameter annotation.
    pub text: String,
    /// The written default expression, when present.
    pub default: Option<String>,
}

/// Gives the SDOC-4 view of a declaration and its analysed detail.
pub(crate) fn declaration(
    declaration: &Declaration,
    detail: Option<&Detail>,
) -> DeclarationDocumentation {
    let node = declaration.syntax_node();
    let mut view = DeclarationDocumentation {
        item: ItemDocumentation::read(node, declaration.at.span),
        parameters: HashMap::new(),
        result: child(node, SyntaxKind::ReturnType).map(|node| written(&node)),
        requires: child(node, SyntaxKind::RequiresClause).map(|node| written(&node)),
        properties: children(node, SyntaxKind::OperatorProperties)
            .map(|node| written(&node))
            .collect(),
        abstract_struct: node.kind() == SyntaxKind::StructDecl
            && node
                .children_with_tokens()
                .any(|item| item.kind() == SyntaxKind::KwAbstract),
        members: HashMap::new(),
    };
    let generics = match detail {
        Some(Detail::Callable(signature)) => {
            for (kind, configuration) in [
                (SyntaxKind::ConfigParamList, true),
                (SyntaxKind::ParamList, false),
            ] {
                view.parameters.extend(parameters(
                    node,
                    kind,
                    SyntaxKind::Param,
                    signature
                        .parameters
                        .iter()
                        .filter(|parameter| parameter.configuration == configuration)
                        .map(|parameter| parameter.at),
                ));
            }
            signature.generics.as_slice()
        }
        Some(Detail::Struct(shape)) => {
            view.members = members(
                node,
                SyntaxKind::StructMember,
                shape.fields.iter().map(|field| field.at),
            );
            &shape.generics
        }
        Some(Detail::Enum(shape)) => {
            view.members = members(
                node,
                SyntaxKind::EnumMember,
                shape.members.iter().map(|member| member.at),
            );
            &[]
        }
        Some(Detail::Native(shape)) => {
            view.members = members(
                node,
                SyntaxKind::NativeProperty,
                shape.properties.iter().map(|property| property.at),
            );
            &[]
        }
        _ => &[],
    };
    view.parameters.extend(parameters(
        node,
        SyntaxKind::GenericParams,
        SyntaxKind::GenericParam,
        generics.iter().map(|generic| generic.at),
    ));
    view
}

/// Gives an authored test's signature and comment (SDOC-4).
pub(crate) fn test(test: &Test) -> ItemDocumentation {
    ItemDocumentation::read(test.syntax_node(), test.at.span)
}

/// Gives the module or application header location and attached comment (SDOC-4).
pub(crate) fn module_file(part: &ModuleFile) -> (Location, Option<CommentDocumentation>) {
    let node = part.syntax_node();
    let file = SourceFile::cast(node.clone());
    let header = file
        .as_ref()
        .and_then(SourceFile::module_decl)
        .map(|head| (head.syntax().clone(), head.path()))
        .or_else(|| {
            file.as_ref()
                .and_then(SourceFile::application_decl)
                .map(|head| (head.syntax().clone(), head.path()))
        });
    let span = header
        .as_ref()
        .and_then(|(_, path)| path.as_ref())
        .map_or_else(|| node.span(), |path| path.syntax().span());
    (
        Location::new(part.file, span),
        header.and_then(|(node, _)| comment::read(&node)),
    )
}

/// Gives each declared error code's attached documentation comment (SDOC-1, ERR-16).
pub(crate) fn error_codes(module: &Module) -> HashMap<Location, CommentDocumentation> {
    let Some(first) = module.error_codes.first() else {
        return HashMap::new();
    };
    let part = &module.files[first.file];
    let mut nodes = Vec::new();
    for block in children(part.syntax_node(), SyntaxKind::ErrorCodesDecl) {
        nodes.extend(children(&block, SyntaxKind::ErrorCode));
    }
    module
        .error_codes
        .iter()
        .filter_map(|entry| {
            let node = nodes.iter().find(|node| encloses(node, entry.at.span))?;
            Some((entry.at, comment::read(node)?))
        })
        .collect()
}

fn parameters(
    node: &SyntaxNode,
    list: SyntaxKind,
    kind: SyntaxKind,
    locations: impl Iterator<Item = Location>,
) -> impl Iterator<Item = (Location, WrittenParameter)> {
    let nodes: Vec<_> =
        child(node, list).map_or_else(Vec::new, |list| children(&list, kind).collect());
    locations.filter_map(move |at| {
        let node = nodes.iter().find(|node| encloses(node, at.span))?;
        Some((
            at,
            WrittenParameter {
                text: written(node),
                default: initializer(node),
            },
        ))
    })
}

fn members(
    node: &SyntaxNode,
    kind: SyntaxKind,
    locations: impl Iterator<Item = Location>,
) -> HashMap<Location, ItemDocumentation> {
    let nodes: Vec<_> = children(node, kind).collect();
    locations
        .filter_map(|at| {
            let node = nodes.iter().find(|node| encloses(node, at.span))?;
            Some((at, ItemDocumentation::read(node, at.span)))
        })
        .collect()
}

fn encloses(node: &SyntaxNode, at: Span) -> bool {
    let span = node.span();
    span.start <= at.start && at.end <= span.end
}

fn children(parent: &SyntaxNode, kind: SyntaxKind) -> impl Iterator<Item = SyntaxNode> {
    parent.children().filter(move |item| item.kind() == kind)
}

fn child(parent: &SyntaxNode, kind: SyntaxKind) -> Option<SyntaxNode> {
    children(parent, kind).next()
}

/// The child after the assignment, where a declaration permits a default.
fn initializer(node: &SyntaxNode) -> Option<String> {
    node.children_with_tokens()
        .skip_while(|item| item.kind() != SyntaxKind::Eq)
        .find_map(|item| item.into_node())
        .map(|node| written(&node))
}

/// Authored annotations and expressions kept intact except for LEX-15 line breaks.
fn written(node: &SyntaxNode) -> String {
    line_endings(node.text().to_string().trim())
}

fn line_endings(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}
