//! The SDOC-4 view of a declaration, a test and a module file: their
//! written signatures, comments, parameters and initializers, read after
//! analysis for the model (`crate::extract`).

mod comment;
mod signature;

use std::collections::HashMap;

use hgl_analyser::written::{WrittenSlice, WrittenUnclassified, WrittenView};
use hgl_analyser::{Declaration, DeclarationKind, ModuleFile, Program, Test, written};
use hgl_diagnostics::Location;
use hgl_source::Span;

use crate::links::{self, Site};
use crate::{LinkContext, probe};

pub(crate) use comment::{CommentDocumentation, Fence, Markdown, Section};
pub(crate) use signature::{SignaturePart, WrittenSignature};

/// Whether a view builds the SDOC-4 signature with its reference sites,
/// for which the analyser classifies the names of each header. Only the
/// HTML site renders a signature; the JSON model drops it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Signatures {
    /// Leave each signature empty.
    Skip,
    /// Split each signature into text and reference sites.
    Project,
}

impl Signatures {
    /// Reads the view of `record`, its names classified only for a signature.
    fn view<R: WrittenUnclassified>(self, program: &Program, record: &R) -> R::View {
        match self {
            Signatures::Skip => record.written_unclassified(program),
            Signatures::Project => {
                probe::classified();
                record.written(program)
            }
        }
    }
}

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
    /// The written `expect` lines, in order (FN-20).
    pub expects: Vec<String>,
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
    fn read<'a>(
        item: &written::Item,
        slice: impl Fn(Span) -> &'a str + Copy,
        is_struct: bool,
        signatures: Signatures,
        resolve: impl Fn(&str, Span) -> Option<Location>,
    ) -> Self {
        Self {
            signature: match signatures {
                Signatures::Skip => Vec::new(),
                Signatures::Project => {
                    probe::projected();
                    signature::read(item, slice, resolve)
                }
            },
            comment: item
                .comment
                .map(|span| comment::read(slice(span), span.start, is_struct)),
            initializer: item
                .initializer
                .map(|span| line_endings(slice(span).trim())),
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

/// Gives the written SDOC-4 interface, keyed by the same locations as
/// the analysed parameters and members used by the documentation model.
pub(crate) fn declaration(
    program: &Program,
    module: &str,
    declaration: &Declaration,
    signatures: Signatures,
) -> DeclarationDocumentation {
    let view = signatures.view(program, declaration);
    let slice = |span| {
        declaration
            .written_slice(program, span)
            .expect("declaration span")
    };
    let text = |span| line_endings(slice(span).trim());
    // UNIT-10: the parts of the signature where a name can be a parameter.
    let clauses: Vec<Span> = view
        .generics
        .iter()
        .chain(&view.configuration)
        .chain(&view.parameters)
        .filter_map(|parameter| parameter.default)
        .chain(view.requires)
        .chain(view.expects.iter().copied())
        .collect();
    let parameters = view
        .generics
        .into_iter()
        .chain(view.configuration)
        .chain(view.parameters)
        .map(|parameter| {
            (
                parameter.at,
                WrittenParameter {
                    text: text(parameter.span),
                    default: parameter.default.map(text),
                },
            )
        })
        .collect();
    let clauses = &clauses;
    let resolve = |at| {
        move |name: &str, span: Span| {
            let in_clause = clauses
                .iter()
                .any(|clause| clause.start <= span.start && span.end <= clause.end);
            let site = if in_clause {
                Site::Clause
            } else {
                Site::Header
            };
            links::signature(program, LinkContext { module, at }, name, site)
        }
    };
    let members = view
        .members
        .into_iter()
        .map(|member| {
            (
                member.at,
                ItemDocumentation::read(&member.item, slice, false, signatures, resolve(member.at)),
            )
        })
        .collect();
    DeclarationDocumentation {
        item: ItemDocumentation::read(
            &view.item,
            slice,
            matches!(declaration.kind, DeclarationKind::Struct),
            signatures,
            resolve(declaration.at),
        ),
        parameters,
        result: view.result.map(text),
        requires: view.requires.map(text),
        expects: view.expects.into_iter().map(text).collect(),
        properties: view.properties.into_iter().map(text).collect(),
        abstract_struct: view.abstract_struct,
        members,
    }
}

/// Gives an authored test's signature and comment (SDOC-4).
pub(crate) fn test(
    program: &Program,
    module: &str,
    test: &Test,
    signatures: Signatures,
) -> ItemDocumentation {
    ItemDocumentation::read(
        &signatures.view(program, test).item,
        |span| test.written_slice(program, span).expect("test span"),
        false,
        signatures,
        |name, _| {
            links::signature(
                program,
                LinkContext {
                    module,
                    at: test.at,
                },
                name,
                Site::Header,
            )
        },
    )
}

fn file_comment(program: &Program, part: &ModuleFile, span: Span) -> CommentDocumentation {
    let text = program
        .slice(Location::new(part.file, span))
        .expect("file comment");
    comment::read(text, span.start, false)
}

/// Reads the part and its ERR-16 comments from one SDOC-4 file view.
pub(crate) fn module_file(
    program: &Program,
    part: &ModuleFile,
    private: bool,
    codes: &mut HashMap<Location, CommentDocumentation>,
) -> (Location, Option<CommentDocumentation>) {
    probe::file_read();
    let view = part.written(program);
    if private {
        for code in view.error_codes {
            if let Some(span) = code.comment {
                codes.insert(code.at, file_comment(program, part, span));
            }
        }
    }
    (
        view.path,
        view.comment.map(|span| file_comment(program, part, span)),
    )
}

fn line_endings(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}
