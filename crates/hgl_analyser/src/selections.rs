//! GEN-5 decisions from the analyser's body pass, before any rendering.
//! Locations and types use the same representation as the typed program.

use crate::{Role, Signature, Type};
use hgl_diagnostics::Location;

/// One use of an operator outside a generic body.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    /// The whole expression.
    pub call: Location,
    /// The name or symbol that identifies the use.
    pub operator_at: Location,
    /// The lexical owner (TST-1).
    pub enclosing: Enclosing,
    /// How the operator is used.
    pub form: Form,
    /// Whether a rule introduced this call.
    pub origin: Origin,
    /// The operator declaration (GEN-4).
    pub operator: Identity,
    /// Visibility outside its module.
    pub exported: bool,
    /// The phase in which the call selects.
    pub setting: Setting,
    /// The output requested before inputs are matched (GEN-8).
    pub requested: Option<Requested>,
    /// The decision at selection, before subsequent call checks.
    pub outcome: Outcome,
    /// What settles the call where no one candidate does. Only an
    /// analysis for [`crate::open_calls`] fills it in, and `members`.
    pub basis: Option<Basis>,
    /// Each of the cases of [`Basis::Listed`].
    pub members: Vec<Case>,
}

/// One of the cases of a call that is not decided once.
#[derive(Debug, Clone, PartialEq)]
pub struct Case {
    /// What settles this case where no one candidate does.
    pub basis: Option<Basis>,
    /// The type this case asks for, if known.
    pub requested: Option<Requested>,
    /// The decision for it.
    pub outcome: Outcome,
}

/// What settles a call that is not decided once: most often one of a
/// generic body, which each instance has its own of (GEN-7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    /// The body's `requires` states the call (GEN-16).
    Stated,
    /// A comparison in the condition that selects the branch of a pass over
    /// a pack: a constant expression, which calls no candidate (CTRL-16).
    Constant,
    /// The cases are known: the types of a membership (GEN-3), the kinds of
    /// a pack key (GEN-17), the number of a spread's entries (FN-19), the
    /// domains of a law (GEN-9), or the passes over a struct's fields
    /// (CTRL-12).
    Listed,
    /// A case that no instance is shown to have, as one of a spread's lengths
    /// that a `requires` may exclude. Closed it needs no other proof.
    Supposed,
}

/// A declaration's source identity, including its named test scope (TST-1).
#[derive(Debug, Clone, PartialEq)]
pub struct Identity {
    /// Declaring module path.
    pub module: String,
    /// Named test that owns the declaration.
    pub test: Option<String>,
    /// Declared name.
    pub name: String,
    /// Declaration site.
    pub at: Location,
}

/// Where a call was written.
#[derive(Debug, Clone, PartialEq)]
pub struct Enclosing {
    /// The enclosing name and location.
    pub identity: Identity,
    /// The declaration or body owning the call.
    pub kind: Kind,
    /// Callable role, if any.
    pub role: Option<Role>,
    /// Whether this is a parameter, option or field default.
    pub part: Part,
    /// Signature before substitution, for a callable.
    pub signature: Option<Signature>,
}

/// The declaration or body being checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A function, graph, node or source.
    Function,
    /// An operator implementation.
    Candidate,
    /// A test block.
    Test,
    /// Application statements.
    Application,
    /// Module constant.
    Constant,
    /// Struct field defaults.
    Struct,
    /// The numbers of an enum's members (TYPE-7), for
    /// [`crate::open_calls`] alone.
    Enum,
    /// The operator's own defaults (GEN-6).
    Operator,
}

/// The part of the owner being typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// Executable body or initialiser.
    Body,
    /// Declared default.
    Default,
}

/// The syntax selecting an operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// Called by name.
    Named,
    /// Infix operator.
    Binary,
    /// Prefix operator.
    Unary,
    /// Passed as a function (FN-17).
    Bare,
}

/// Why an operator is called.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Origin {
    /// Present in the source.
    Written,
    /// Introduced by the named rule.
    Implied(&'static str),
}

/// Which candidate roles are considered (GEN-5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    /// Value function or runtime body.
    ValueBody,
    /// Test or application value code (TST-3, UNIT-14).
    ValueCode,
    /// Graph composition.
    Composition,
}

/// Output constraint at the call.
#[derive(Debug, Clone, PartialEq)]
pub struct Requested {
    /// Type requested.
    pub ty: Type,
    /// Supplied explicitly by the call.
    pub written: bool,
}

/// The outcome of GEN-5.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// The unique winner, even if a later check rejects the call.
    Selected(Box<Selected>),
    /// No unique candidate.
    Rejected {
        /// Catalogued operator diagnostic.
        code: &'static str,
        /// Equally preferred declarations, including FMT-5 conversion ties.
        tied: Vec<Candidate>,
        /// Candidates excluded by admission.
        not_admitted: usize,
    },
    /// Insufficient information to decide.
    NotJudged {
        /// Human-readable explanation.
        reason: &'static str,
    },
}

/// A candidate as declared (GEN-4).
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// Declaration site and scope.
    pub identity: Identity,
    /// Original signature.
    pub signature: Signature,
    /// Candidate role.
    pub role: Role,
    /// Whether the implementation is native.
    pub native: bool,
}

/// The candidate and how the call fits it.
#[derive(Debug, Clone, PartialEq)]
pub struct Selected {
    /// Selected declaration.
    pub candidate: Candidate,
    /// The value candidate operates on connections (FN-6).
    pub lifted: bool,
    /// GEN-19f restricts this row slice to candidates from core.
    pub core_slice: bool,
    /// The role GEN-5o prefers for these operands. `None` where only an
    /// instance says whether one is a connection (FN-6).
    pub preferred: Option<Role>,
    /// Candidate bindings in declaration order.
    pub generics: Vec<Generic>,
    /// Result and subsequent reads.
    pub result: Output,
    /// Public parameters in order, then candidate options.
    pub parameters: Vec<Parameter>,
    /// Candidates excluded by A1–A6, before ranking.
    pub not_admitted: usize,
}

/// One candidate binding (GEN-2, GEN-6, GEN-10).
#[derive(Debug, Clone, PartialEq)]
pub struct Generic {
    /// Name in the candidate.
    pub name: String,
    /// Value at this call.
    pub bound: Binding,
    /// The declared type of a value option, and the argument given to it
    /// (GEN-8).
    pub given: Option<(Type, Argument)>,
}

/// A generic binding with its kind.
#[derive(Debug, Clone, PartialEq)]
pub enum Binding {
    /// A type or a callback's absent result (GEN-1).
    Type(Option<Type>),
    /// A generic constant's text.
    Value(String),
    /// Entries in pack order, with a key for a named entry.
    Pack(Vec<(Option<String>, Type)>),
}

/// The result before and after binding.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    /// Candidate's result declaration.
    pub declared: Option<Type>,
    /// Candidate's result with generics supplied.
    pub given: Option<Type>,
    /// How the place uses the result, in order.
    pub reads: Vec<Read>,
}

/// A parameter and the arguments it takes.
#[derive(Debug, Clone, PartialEq)]
pub struct Parameter {
    /// Public parameter name or candidate option name.
    pub name: String,
    /// Only the candidate declares it.
    pub option: bool,
    /// Candidate's declared type.
    pub declared: Type,
    /// Type after substitution.
    pub bound: Type,
    /// Structure of the declared type (GEN-12).
    pub through: Through,
    /// Pack minimum and optional maximum (GEN-10).
    pub pack: Option<(u64, Option<u64>)>,
    /// How the call fills this parameter.
    pub supplied: Supplied,
    /// Arguments in source order.
    pub arguments: Vec<Argument>,
}

/// Shape of a declared parameter type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Through {
    /// No variable.
    Concrete,
    /// A type containing a variable.
    Pattern,
    /// A bare variable.
    Variable,
}

/// Source of a parameter's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Supplied {
    /// At least one supplied argument.
    Argument,
    /// Default value.
    Default,
    /// No entries in a pack.
    EmptyPack,
}

/// An operand's contribution to a selected call.
#[derive(Debug, Clone, PartialEq)]
pub struct Argument {
    /// Expression location.
    pub at: Location,
    /// Written argument name.
    pub name: Option<String>,
    /// Type before reading or widening.
    pub ty: Type,
    /// Whether the argument is a connection (FN-6).
    pub connection: bool,
    /// How it fits the parameter.
    pub taken: Taken,
    /// Payload reads, in order.
    pub reads: Vec<Read>,
    /// Interpretation of a written collection or tuple.
    pub reading: Option<Reading>,
    /// The parameter takes it as the type it has on its own: a literal
    /// written out as the one EXPR-9 reads with nothing expected of it.
    pub as_it_is: bool,
}

/// How a value fits after payload reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    /// No widening.
    Exact,
    /// A specific widening.
    Widened(Widening),
}

/// The fitting operation, independent of its rank step (GEN-5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Widening {
    /// Nullable destination (TYPE-14).
    Nullable,
    /// Nullable payload of a delta (TYPE-16).
    DeltaNullable,
    /// A tuple of its positions' deltas as the tuple's delta (TYPE-16d).
    TupleDelta,
    /// Parent struct (TYPE-6).
    Parent,
    /// The type any (TYPE-8).
    Any,
    /// Integer literal as floating point (EXPR-5).
    LiteralF64,
    /// Written sequence at an unsized list (TYPE-10).
    ListExtent,
    /// A callback result is discarded (FN-17).
    FunctionResult,
    /// A callback takes a widened input (GEN-5m).
    FunctionInput,
}

/// How a payload is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Read {
    /// Raise failure (ERR-15).
    ResultValue,
    /// Failure becomes null (ERR-15).
    ResultNullable,
    /// Read a nullable payload (ERR-12).
    NullableValue,
    /// Supply the success of the operator's result (GEN-5).
    Success,
}

/// The selected aggregate interpretation (EXPR-8, EXPR-9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// List literal.
    List,
    /// Set literal.
    Set,
    /// Dictionary literal.
    Dict,
    /// Tuple literal.
    Tuple,
}
