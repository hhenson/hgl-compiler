//! The words a writer says a program's facts with: types, constants and
//! literals, and what a declaration is made of. Part of lowering's
//! interface: a transpiler takes them from here and not from the analyser.
//!
//! An expression, a statement, a body and a callee of the analysed program
//! are no words of a writer and are not here: lowering reads those, and says
//! what follows from them in its own forms ([`crate::code`], [`crate::wire`]).

/// Where a thing is written.
pub use hgl_diagnostics::Location;

/// Types and what they hold: a type's arguments and its constants.
pub use hgl_analyser::{Argument, Constant, ConstantValue, NamedKind, Scalar, Type};

/// What a declaration is made of, as [`crate::facts::Facts`] gives it.
pub use hgl_analyser::{
    DeclarationKind, EnumMember, GenericKind, GenericParameter, InterfaceKind, Member, OperatorRef,
    Pack, Parameter, Role, Signature,
};

/// The locals of a body, by position, and the operations on an endpoint (TIME-9).
pub use hgl_analyser::hir::{EndpointOperation, LocalId};

/// A literal and the parts it writes (LEX-11, LEX-28). The analyser calls the
/// first `Value`, which is the name of a lowered value here.
pub use hgl_analyser::hir::{CalendarDate, ClockTime, Temporal, Tenor, Value as Literal};
