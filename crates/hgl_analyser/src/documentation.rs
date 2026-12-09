//! Checks documentation keys (SDOC-3) after signatures are read and
//! projects the checked interface for documentation (SDOC-4, SDOC-9).
//!
//! The parser attaches each `/** ... */` to the declaration after it
//! (SDOC-1): the comment is that declaration's first token. This pass
//! reads its text as SDOC-2 lays it out, finds the sections SDOC-3
//! names, and checks that each key of an `Args:` or a `Type Args:`
//! section names a parameter or a generic parameter of the declaration.
//!
//! SDOC-6: "Documentation-only changes do not affect execution,
//! overload resolution, or provider semantics." The documentation views
//! are built on demand by the documentation stage.

mod comment;
mod signature;

use std::collections::HashMap;

use hgl_diagnostics::{Category, Diagnostics, Location};
use hgl_parser::ast::AstNode;
use hgl_parser::documentation::{Comment, attached};
use hgl_parser::{HasSpan, SyntaxKind, SyntaxNode};
use hgl_source::{FileId, Span};

use crate::program::{Declaration, ModuleFile, Program, Test};
use crate::types::Detail;
use crate::{codes, error};

pub use comment::{CommentDocumentation, Entry, Example, Fence, Markdown, Section};
pub use signature::{SignaturePart, WrittenSignature};

/// The written parts of a declaration's analysed interface (SDOC-4).
pub struct DeclarationDocumentation {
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
pub struct ItemDocumentation {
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
pub struct WrittenParameter {
    /// The written parameter annotation.
    pub text: String,
    /// The written default expression, when present.
    pub default: Option<String>,
}

impl Declaration {
    /// Gives the SDOC-4 view of this declaration and its analysed detail.
    pub fn documentation(&self, detail: Option<&Detail>) -> DeclarationDocumentation {
        let node = &self.syntax;
        let mut view = DeclarationDocumentation {
            item: ItemDocumentation::read(node, self.at.span),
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
}

impl Test {
    /// Gives an authored test's signature and comment (SDOC-4).
    pub fn documentation(&self) -> ItemDocumentation {
        ItemDocumentation::read(&self.syntax, self.at.span)
    }
}

impl ModuleFile {
    /// Gives the module or application header location and attached comment (SDOC-4).
    pub fn documentation(&self) -> (Location, Option<CommentDocumentation>) {
        let header = self
            .syntax
            .module_decl()
            .map(|head| (head.syntax().clone(), head.path()))
            .or_else(|| {
                self.syntax
                    .application_decl()
                    .map(|head| (head.syntax().clone(), head.path()))
            });
        let span = header
            .as_ref()
            .and_then(|(_, path)| path.as_ref())
            .map_or_else(|| self.syntax.syntax().span(), |path| path.syntax().span());
        (
            Location::new(self.file, span),
            header.and_then(|(node, _)| comment::read(&node)),
        )
    }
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

/// The names a declaration's documentation may key its sections by.
/// `None` where this pass does not check that section.
struct Keys<'a> {
    /// Its parameters, for `Args:`.
    parameters: Option<Vec<&'a str>>,
    /// Its generic parameters, for `Type Args:`.
    generics: Option<Vec<&'a str>>,
}

impl Keys<'_> {
    /// A declaration that has neither parameters nor generic
    /// parameters: a module, an enum and its members, a struct field,
    /// a native type and its properties, a constant, a test.
    fn none() -> Keys<'static> {
        Keys {
            parameters: Some(Vec::new()),
            generics: Some(Vec::new()),
        }
    }
}

/// Checks the documentation of every declaration of the program.
pub(crate) fn check(program: &Program, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        // The `module` line of each file.
        for file in &module.files {
            let root = file.syntax.syntax();
            if let Some(line) = root
                .children()
                .find(|node| node.kind() == SyntaxKind::ModuleDecl)
            {
                documented(&line, file.file, &Keys::none(), diagnostics);
            }
        }
        for (index, declaration) in module.declarations.iter().enumerate() {
            let file = module.files[declaration.file].file;
            let keys = match module.details.get(index) {
                Some(Detail::Callable(signature)) => Keys {
                    parameters: Some(
                        signature
                            .parameters
                            .iter()
                            .map(|parameter| parameter.name.as_str())
                            .collect(),
                    ),
                    generics: Some(
                        signature
                            .generics
                            .iter()
                            .map(|generic| generic.name.as_str())
                            .collect(),
                    ),
                },
                // A struct has fields and no parameters, and SDOC-3
                // does not say whether `Args:` may key its fields,
                // which its construction is given by name (TYPE-5):
                // that section is not checked.
                Some(Detail::Struct(fields)) => Keys {
                    parameters: None,
                    generics: Some(
                        fields
                            .generics
                            .iter()
                            .map(|generic| generic.name.as_str())
                            .collect(),
                    ),
                },
                Some(Detail::Enum(_) | Detail::Native(_) | Detail::Constant(_)) => Keys::none(),
                // A signature that could not be read says nothing of
                // what its documentation names (ERR-9).
                _ => Keys {
                    parameters: None,
                    generics: None,
                },
            };
            documented(&declaration.syntax, file, &keys, diagnostics);
            // A struct field, enum member or native property (SDOC-1).
            for member in declaration.syntax.descendants().filter(|node| {
                matches!(
                    node.kind(),
                    SyntaxKind::StructMember | SyntaxKind::EnumMember | SyntaxKind::NativeProperty
                )
            }) {
                documented(&member, file, &Keys::none(), diagnostics);
            }
        }
        for test in &module.tests {
            let file = module.files[test.file].file;
            documented(&test.syntax, file, &Keys::none(), diagnostics);
        }
    }
}

/// Checks the documentation comment of `node`, when it has one, against
/// what `keys` says the declaration has.
fn documented(node: &SyntaxNode, file: FileId, keys: &Keys, diagnostics: &mut Diagnostics) {
    let Some(comment) = attached(node) else {
        return;
    };
    for section in Comment::read(&comment).sections() {
        let (heading, names, what) = match section.heading() {
            Some(heading @ "Args:") => (heading, &keys.parameters, "parameter"),
            Some(heading @ "Type Args:") => (heading, &keys.generics, "generic parameter"),
            // The spelling of requirement and property keys is unspecified.
            _ => continue,
        };
        let Some(names) = names else {
            continue;
        };
        for entry in section.entries() {
            let key = entry.name;
            if names.contains(&key) {
                continue;
            }
            diagnostics.emit(
                error(
                    Category::Name,
                    codes::DOC_UNKNOWN_KEY,
                    Location::new(file, entry.span),
                    format!(
                        "`{heading}` names `{key}`, and what it documents has no {what} `{key}`"
                    ),
                    "SDOC-3",
                )
                .with_note(
                    "a structured key names a real parameter, generic parameter, requirement or \
                     property domain of the declaration",
                ),
            );
        }
    }
}
