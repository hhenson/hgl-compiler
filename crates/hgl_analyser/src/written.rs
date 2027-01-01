//! Source views of the analysed program for documentation and run overrides.
//! The frozen store supplies written sites. Typed constructions distinguish
//! struct labels from dictionary keys. All spans are in the
//! record's file. Use the declaration's or test's `written_slice` for
//! spelling, including trivia and the SDOC-9 mapping of runnable examples.

mod names;

use std::cell::LazyCell;

use hgl_diagnostics::Location;
use hgl_source::{FileId, Span};

use crate::body::origin::Origin;
use crate::body::terms::{Binder, Head, Primitive, Role, Use};
use crate::body::{OriginId, OwnerBody, OwnerId, OwnerRole, Slot, Term, TokenRole, WrittenForm};
use crate::{Program, RUN_CONFIG, program};

/// A declaration's written interface (SDOC-4).
#[derive(Debug, PartialEq, Eq)]
pub struct Declaration {
    /// The declaration itself.
    pub item: Item,
    /// Generic parameters in source order.
    pub generics: Vec<Parameter>,
    /// Configuration parameters in source order.
    pub configuration: Vec<Parameter>,
    /// Ordinary parameters in source order.
    pub parameters: Vec<Parameter>,
    /// The whole return annotation, including the arrow.
    pub result: Option<Span>,
    /// The whole requirement clause, including its keyword.
    pub requires: Option<Span>,
    /// Each `expect` line, from its keyword to its code, in the order
    /// written (FN-20).
    pub expects: Vec<Span>,
    /// Operator property clauses in source order (GEN-9).
    pub properties: Vec<Span>,
    /// Whether the declaration is an abstract struct (TYPE-6).
    pub abstract_struct: bool,
    /// Struct fields, enum members or native properties in source order.
    pub members: Vec<Member>,
}

/// A declaration, member or test as displayed by SDOC-4.
#[derive(Debug, PartialEq, Eq)]
pub struct Item {
    /// From the first non-trivia token up to the body or member list.
    pub header: Span,
    /// Names in the header, in source order. Empty in the view of
    /// [`WrittenUnclassified`].
    pub names: Vec<Name>,
    /// The attached documentation comment, including delimiters (SDOC-1).
    pub comment: Option<Span>,
    /// The initializer, including one recovered after `>=` (LEX-17).
    pub initializer: Option<Span>,
}

/// A name in an SDOC-4 header, possibly qualified.
#[derive(Debug, PartialEq, Eq)]
pub struct Name {
    /// The entire spelling, including internal trivia.
    pub span: Span,
    /// Concatenate these spans for lookup without trivia, retaining dots and `::`.
    pub parts: Vec<Span>,
    /// How documentation treats the name.
    pub class: NameClass,
}

/// A name's role in an SDOC-4 signature, before link resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameClass {
    /// A possible link in the source scope.
    Reference,
    /// The documented binding, a name kept local to this header, or a
    /// contextual word that names nothing (LEX-10).
    Binder,
    /// A name before a labelling colon.
    Label,
    /// A member after a standalone dot.
    Member,
}

/// A parameter of any of the three lists (SDOC-4).
#[derive(Debug, PartialEq, Eq)]
pub struct Parameter {
    /// The parameter's name.
    pub at: Location,
    /// The whole parameter.
    pub span: Span,
    /// The written default, including one recovered after `>=` (LEX-17).
    pub default: Option<Span>,
}

/// A field, enum member or native property (SDOC-4).
#[derive(Debug, PartialEq, Eq)]
pub struct Member {
    /// The member's name.
    pub at: Location,
    /// The whole member, including its comment.
    pub span: Span,
    /// Its signature, comment and default.
    pub item: Item,
}

/// A named test or an SDOC-9 example (whose header is synthetic).
#[derive(Debug, PartialEq, Eq)]
pub struct Test {
    /// The test's written interface.
    pub item: Item,
}

/// A module or application file (SDOC-1, UNIT-14).
#[derive(Debug, PartialEq, Eq)]
pub struct ModuleFile {
    /// The written module path, falling back to the file on recovery.
    pub path: Location,
    /// The comment attached to the module or application line.
    pub comment: Option<Span>,
    /// Codes declared in this file, in source order (ERR-16).
    pub error_codes: Vec<ErrorCode>,
}

/// An entry of an ERR-16 block.
#[derive(Debug, PartialEq, Eq)]
pub struct ErrorCode {
    /// The code literal.
    pub at: Location,
    /// Its attached documentation comment (SDOC-1).
    pub comment: Option<Span>,
}

/// A store statement's contribution to run configuration (RUN-6).
#[derive(Debug, PartialEq, Eq)]
pub struct StoreStatement {
    /// Present only for an injection of `run_config`.
    pub run_config: Option<RunConfig>,
}

/// The written injection, before command-line replacements (RUN-6).
#[derive(Debug, PartialEq, Eq)]
pub struct RunConfig {
    /// Insertion point immediately after the name.
    pub name_end: u32,
    /// The entire braced list when written, even if empty.
    pub braces: Option<Span>,
    /// Written defaults in source order.
    pub entries: Vec<ConfigEntry>,
}

/// A default in the application's run configuration (RUN-6).
#[derive(Debug, PartialEq, Eq)]
pub struct ConfigEntry {
    /// Field name.
    pub label: Span,
    /// The entire value expression.
    pub value: Span,
}

/// The source view of a record of the program. A trait, as the records are
/// types of `hgl_program` and this reading of them is a later layer's.
pub trait WrittenView {
    /// What the view holds.
    type View;

    /// Reads this record's view from its containing program: SDOC-4 for a
    /// declaration and a test, SDOC-1 for a file, RUN-6 for a store statement.
    fn written(&self, program: &Program) -> Self::View;
}

/// The view of a declaration or test for a reader that shows no signature.
/// It is [`WrittenView`]'s with every [`Item::names`] empty. Classifying a
/// header reads the scopes and the typed values of its defaults, which this
/// leaves out.
pub trait WrittenUnclassified: WrittenView {
    /// Reads the record's view without the names of its headers.
    fn written_unclassified(&self, program: &Program) -> Self::View;
}

/// The spelling of a span of a record's [`WrittenView`] view.
pub trait WrittenSlice {
    /// Reads a span from this record's written view. For an SDOC-9 example
    /// and a helper declared inside one, this returns the synthetic test
    /// header and mapped code at offsets where [`Program::slice`] reads the
    /// original Markdown.
    fn written_slice<'a>(&self, program: &'a Program, span: Span) -> Option<&'a str>;
}

// SDOC-9 keeps file offsets even for the synthetic test header. Slice
// within the owner's spelling so nested helpers see mapped margins too.
fn written_slice(program: &Program, owner: OwnerId, span: Span) -> Option<&str> {
    let body = program.body_tree.owner(owner);
    let file = &program.body_tree.files[body.key.file as usize];
    let whole = body.span();
    let start = span.start.checked_sub(whole.start)?;
    let end = span.end.checked_sub(whole.start)?;
    file.spelling(owner, whole)
        .get(start as usize..end as usize)
}

impl WrittenSlice for program::Declaration {
    fn written_slice<'a>(&self, program: &'a Program, span: Span) -> Option<&'a str> {
        written_slice(program, self.owner?, span)
    }
}

impl WrittenView for program::Declaration {
    type View = Declaration;

    fn written(&self, program: &Program) -> Declaration {
        let owner = self.owner.expect("published declaration");
        // Only a keyed literal needs the typed reading. Share one walk
        // of this declaration's values across the header and its members.
        let constructors = LazyCell::new(|| names::constructions(program, owner, self));
        declaration(
            self,
            program,
            Some(&|span: Span| constructors.contains(&span)),
        )
    }
}

impl WrittenUnclassified for program::Declaration {
    fn written_unclassified(&self, program: &Program) -> Declaration {
        declaration(self, program, None)
    }
}

/// Whether the braces at a span construct a struct (EXPR-9), which only the
/// classification of names asks. `None` where no name is classified.
type Constructs<'a> = Option<&'a dyn Fn(Span) -> bool>;

/// Both views of a declaration.
fn declaration(
    record: &program::Declaration,
    program: &Program,
    constructs: Constructs<'_>,
) -> Declaration {
    let owner = record.owner.expect("published declaration");
    let body = program.body_tree.owner(owner);
    let descriptor = &body.declaration;
    let file = record.at.file;
    let parameters = |list: &[Binder]| {
        list.iter()
            .filter_map(|binder| {
                Some(Parameter {
                    at: Location::new(file, binder.parameter_name()?.span),
                    span: body.origin(binder.at).span,
                    default: binder
                        .default
                        .and_then(|value| expression_span(body, value.at)),
                })
            })
            .collect()
    };
    let members = descriptor
        .members
        .iter()
        // GEN-9 operator properties belong to their clauses.
        .filter(|_| descriptor.role != OwnerRole::Operator)
        .filter_map(|member| {
            let binding = member.name.as_ref()?.span;
            Some(Member {
                at: Location::new(file, binding),
                span: body.origin(member.at).span,
                item: item(body, member.at, binding, member.default, constructs),
            })
        })
        .collect();
    Declaration {
        item: item(
            body,
            body.at,
            record.at.span,
            body.root(Slot::Value),
            constructs,
        ),
        generics: parameters(&descriptor.generics),
        configuration: parameters(&descriptor.configuration),
        parameters: parameters(&descriptor.parameters),
        result: descriptor.result_at.map(|id| body.origin(id).span),
        // The requirement root points inside the clause, past its keyword.
        requires: body.root(Slot::Requires).and_then(|_| {
            children(body, body.at)
                .find(|child| child.form == WrittenForm::RequiresClause)
                .map(|child| child.span)
        }),
        expects: children(body, body.at)
            .filter(|child| child.form == WrittenForm::ExpectClause)
            .map(|child| child.span)
            .collect(),
        properties: descriptor
            .properties
            .iter()
            .map(|p| body.origin(p.at).span)
            .collect(),
        abstract_struct: descriptor.abstract_struct,
        members,
    }
}

impl WrittenSlice for program::Test {
    fn written_slice<'a>(&self, program: &'a Program, span: Span) -> Option<&'a str> {
        written_slice(program, self.owner, span)
    }
}

impl WrittenView for program::Test {
    type View = Test;

    fn written(&self, program: &Program) -> Test {
        test(self, program, Some(&|_: Span| false))
    }
}

impl WrittenUnclassified for program::Test {
    fn written_unclassified(&self, program: &Program) -> Test {
        test(self, program, None)
    }
}

fn test(test: &program::Test, program: &Program, constructs: Constructs<'_>) -> Test {
    let body = program.body_tree.owner(test.owner);
    // SDOC-9: the example's diagnostic location is the opening
    // fence. Its synthetic header binds the name in the descriptor.
    let binding = body
        .declaration
        .name
        .as_ref()
        .map_or(test.at.span, |name| name.span);
    Test {
        item: item(body, body.at, binding, None, constructs),
    }
}

// A child's written count includes all its descendants, even nested owners.
fn children(body: &OwnerBody, at: OriginId) -> impl Iterator<Item = &Origin> {
    let mut next = body.origin(at).source_order + 1;
    body.written_subtree(at).filter_map(move |(_, origin)| {
        if origin.source_order < next {
            return None;
        }
        next = origin.source_order + origin.written_node_count;
        Some(origin)
    })
}

// ERR-9: Recovered retains the entire expression, including grouping.
// Only Missing stands for an insertion point.
fn expression_span(body: &OwnerBody, at: OriginId) -> Option<Span> {
    let origin = body.origin(at);
    (origin.form != WrittenForm::Missing).then_some(origin.span)
}

// LEX-17: the recorded value covers a glued assignment as well as a
// separate equals token, for both constants and member defaults.
fn item(
    body: &OwnerBody,
    at: OriginId,
    binding: Span,
    initializer: Option<Use>,
    constructs: Constructs<'_>,
) -> Item {
    use WrittenForm as F;
    let origin = body.origin(at);
    let end = match origin.form {
        F::FnDecl | F::NativeFnDecl | F::TestDecl => children(body, at)
            .find(|child| matches!(child.form, F::ArrowBody | F::Block | F::NativeContractBody))
            .map(|child| child.span.start),
        F::StructDecl | F::EnumDecl | F::NativeTypeDecl => origin
            .tokens
            .iter()
            .find(|(role, token)| *role == TokenRole::Open && token.text.as_ref() == "{")
            .map(|(_, token)| token.span.start),
        _ => None,
    }
    .unwrap_or(origin.span.end);
    let (header, names) = match constructs {
        Some(constructs) => names::header(body, at, binding, end, constructs),
        None => (names::span(body, at, end), Vec::new()),
    };
    Item {
        header,
        names,
        comment: body.comment(at).map(|token| token.span),
        initializer: initializer.and_then(|value| expression_span(body, value.at)),
    }
}

impl WrittenView for program::ModuleFile {
    type View = ModuleFile;

    fn written(&self, program: &Program) -> ModuleFile {
        let store = &program.body_tree;
        let file = &store.files[self.header];
        let line = file.module.as_ref();
        let path = file.origin(line.and_then(|line| line.path_at).unwrap_or(file.root));
        let error_codes = file
            .items
            .iter()
            .map(|&owner| store.owner(owner))
            .filter(|body| body.declaration.role == OwnerRole::ErrorCodes)
            .flat_map(|body| codes(body, self.file))
            .collect();
        ModuleFile {
            path: Location::new(self.file, path.span),
            comment: line
                .and_then(|line| file.comment(line.at))
                .map(|token| token.span),
            error_codes,
        }
    }
}

fn codes(body: &OwnerBody, file: FileId) -> impl Iterator<Item = ErrorCode> {
    body.roots.iter().filter_map(move |(slot, used)| {
        if !matches!(slot, Slot::ErrorCode(_)) {
            return None;
        }
        let (_, literal) = body
            .origin(used.at)
            .tokens
            .iter()
            .find(|(_, token)| token.is_string())?;
        Some(ErrorCode {
            at: Location::new(file, literal.span),
            comment: body.comment(used.at).map(|token| token.span),
        })
    })
}

impl WrittenView for program::StoreStatement {
    type View = StoreStatement;

    fn written(&self, program: &Program) -> StoreStatement {
        StoreStatement {
            run_config: run_config(program.body_tree.owner(self.owner)),
        }
    }
}

fn run_config(body: &OwnerBody) -> Option<RunConfig> {
    let root = body.root(Slot::Body)?;
    let Term::Apply {
        head: Head::Primitive(Primitive::Capability),
        inputs,
    } = body.term(root.term)
    else {
        return None;
    };
    let mut inputs = inputs.iter();
    let (binder, name_end) = inputs.find_map(|input| {
        let Term::Bind { binder } = body.term(input.value.term) else {
            return None;
        };
        let name = binder.name.as_ref()?;
        (input.role == Role::Binder && name.text.as_ref() == RUN_CONFIG)
            .then_some((input.value.term, name.span.end))
    })?;
    let braces = body
        .run_configurations
        .get(&binder)
        .map(|&at| body.origin(at).span);
    // RUN-6: entries belong to the preceding injection name.
    let entries = inputs
        .take_while(|input| input.role != Role::Binder)
        .filter_map(|input| {
            let Role::Configuration(label) = &input.role else {
                return None;
            };
            Some(ConfigEntry {
                label: label.span,
                value: expression_span(body, body.origin(input.at).wrapped?)?,
            })
        })
        .collect();
    Some(RunConfig {
        name_end,
        braces,
        entries,
    })
}
