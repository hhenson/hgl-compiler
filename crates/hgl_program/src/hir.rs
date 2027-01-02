//! The typed form of a body: what a function does, said without its
//! syntax.
//!
//! The syntax tree says how a body is written. The stages after the
//! analyser need what it means: which local each name is, the type of
//! each expression, where a number is widened. This module is that
//! description. It names no target: a transpiler reads it and writes
//! its own target's code.
//!
//! The analyser fills it in pass by pass. What a pass does not read yet
//! is [`ExprKind::Unread`] or [`Stmt::Unread`]: it is there, its type is
//! not known, and nothing is reported of it (ERR-9).

use hgl_diagnostics::Location;
// A tenor's value is the lexer's: a later stage reads it from here.
pub use hgl_lexer::literal::Tenor;

use crate::program::{LocalKind, OperatorRef, Program};
use crate::types::{Argument as GenericArgument, CallArguments, Constant, Detail, Type};

// The operators live with the body tree, which writes them first; the
// typed tree names them here too, so `hir::BinaryOperator` still holds.
pub use crate::body::operators::{BinaryOperator, UnaryOperator};

/// An application's run statement, typed (RUN-1): "its run statement
/// is `run call` or `eval call`, where the call is of an entry, written
/// as any call is and giving the entry's const arguments. The statement
/// gives no configuration: the run's is supplied to it (RUN-6)." The
/// defaults the application gives it are its `inject run_config`'s
/// ([`Stmt::Inject`], among the store's statements).
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// True for `run`, a run in real time; false for `eval`, a
    /// simulation. RUN-3: "The word of a run statement is its mode."
    pub real_time: bool,
    /// The injected `run_config`, if in scope, and locals declared
    /// inside the entry arguments (RUN-6, UNIT-14).
    pub locals: Vec<Local>,
    /// The call of the entry, with the entry's const arguments.
    pub call: Expr,
    /// Where the statement is written.
    pub at: Location,
}

/// One entry of a run's configuration, `length: 3s`, written in braces
/// after `eval` or `run` in a test or after `run_config` in an `inject`
/// (RUN-6): "Each entry names a field of the configuration, and its value
/// is value code of that field's type". A comparison of traces has its
/// options in the same form, `abs` and `rel` (TST-4).
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigEntry {
    /// The field it names, a property of core's `RunConfig` (core's
    /// CAP-7): `start`, `end` or `length`. Of a comparison, its option.
    pub field: String,
    /// What it gives the field, of the field's type.
    pub value: Expr,
}

/// The body of one function: a value function's, a node's, or a
/// graph's.
#[derive(Debug, Clone, PartialEq)]
pub struct Body {
    /// Its parameters and locals, parameters first, each in the order
    /// it is declared. A [`LocalId`] is a position in this list.
    pub locals: Vec<Local>,
    /// Its statements, in order. An arrow body, `=> value`, is one
    /// [`Stmt::Return`]. A node's are its declarations, [`Stmt::Declare`]
    /// for a `state` or a `cache` and [`Stmt::Inject`], and then its
    /// hooks, each a [`Stmt::Hook`] (FN-2).
    pub statements: Vec<Stmt>,
}

/// The `expect` lines of one declaration, read where it is declared
/// (FN-20), with the locals their conditions read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Expectations {
    /// Each line, in the order written. Empty for a declaration with none.
    pub lines: Vec<Expectation>,
    /// The parameters, first and in order, as in the declaration's
    /// [`Body::locals`], and then what each condition binds of its own,
    /// a block's `let`. A [`LocalId`] of a condition is a position here.
    pub locals: Vec<Local>,
}

impl Expectations {
    /// The lines as one body: the locals, and each condition as a
    /// statement of its own, in the order written. A pass written for a
    /// body, placing an instance's arguments among them, reads the
    /// conditions so.
    pub fn as_body(&self) -> Body {
        Body {
            locals: self.locals.clone(),
            statements: self
                .lines
                .iter()
                .map(|line| Stmt::Expr(line.condition.clone()))
                .collect(),
        }
    }

    /// The lines, each with its condition from the statement of `body`
    /// at its position, and `body`'s locals: `body` is
    /// [`Expectations::as_body`] after a pass. A statement that is no
    /// expression leaves its line's condition as it was.
    pub fn with_body(&self, body: Body) -> Expectations {
        let mut lines = self.lines.clone();
        for (line, statement) in lines.iter_mut().zip(body.statements) {
            if let Stmt::Expr(condition) = statement {
                line.condition = condition;
            }
        }
        Expectations {
            lines,
            locals: body.locals,
        }
    }
}

/// One `expect` line of a declaration, read where it is declared
/// (FN-20): `expect places >= 0 raises "numeric.out_of_range"`.
///
/// Its condition reads its locals by their position in
/// [`Expectations::locals`].
#[derive(Debug, Clone, PartialEq)]
pub struct Expectation {
    /// The condition, a `bool`.
    pub condition: Expr,
    /// The condition as written, its grouping kept (EXPR-1), in the
    /// spelling the parser saw (SDOC-9 margins are spaces). FN-20's error
    /// message is `expect` and this text. Empty where the line wrote no
    /// condition.
    pub written: String,
    /// The code the line lists, an accepted code of the module (ERR-16).
    /// Empty where the line wrote none that could be read.
    pub code: String,
    /// The whole line, from `expect` to the code.
    pub at: Location,
}

/// A checked constant initializer or default and its own locals (UNIT-7, UNIT-13).
#[derive(Debug, Clone, PartialEq)]
pub struct DefaultExpr {
    /// The value computed in the declaration's enclosing scope.
    pub value: Expr,
    /// Locals introduced by blocks in the expression, in local ID order.
    pub locals: Vec<Local>,
}

impl DefaultExpr {
    /// UNIT-8 and EXPR-5: reread an aggregate literal when a selected
    /// parameter supplies a concrete context different from its provisional
    /// type. Scalar literals already fit their selected place directly.
    /// Cold Type queries also need their existing instance-specific read.
    pub fn needs_contextual_specialization(&self, expected: &Type) -> bool {
        self.needs_type_specialization()
            || self.needs_pack_specialization()
            || matches!(
                self.value.kind,
                ExprKind::Sequence(_) | ExprKind::Tuple(_) | ExprKind::Pairs(_)
            ) && self.value.ty != *expected
                && !expected.any_part(
                    &|ty| {
                        matches!(
                            ty,
                            Type::Parameter { .. }
                                | Type::PackMember { .. }
                                | Type::Unknown
                                | Type::Hole
                        )
                    },
                    &|_| false,
                )
    }

    /// UNIT-8, GEN-2: true when the default names a generic parameter
    /// declared at one of `own`, in a type, in a generic argument or type
    /// pack of a call it makes, or as a generic value it reads, including
    /// inside an anonymous function it calls: `helper<T>()`, `Skip || x`,
    /// `apply(fn() -> i64 { return inner<T>() })`. The call that omits it
    /// gives each one, so each instance takes the default with its own
    /// arguments in place.
    pub fn names_generic_parameter(&self, own: &[Location]) -> bool {
        fn names(value: &Expr, own: &[Location]) -> bool {
            let ty = |ty: &Type| crate::type_facts::mentions(ty, own);
            if ty(&value.ty) {
                return true;
            }
            let callee = match &value.kind {
                ExprKind::GenericValue { at, .. } => return own.contains(at),
                ExprKind::Literal(Value::Type(written)) => return ty(written),
                ExprKind::Call { callee, .. } => callee,
                ExprKind::StaticCallable(callee) => callee.as_ref(),
                _ => return false,
            };
            let generic = |argument: &GenericArgument| match argument {
                GenericArgument::Type(argument) => ty(argument),
                GenericArgument::Constant(constant) => constant.value.names_one_of(own),
                GenericArgument::NoResult => false,
            };
            if callee.generics().iter().any(generic)
                || callee.type_packs().iter().any(|pack| {
                    pack.types.iter().any(ty)
                        || pack.forwarded_from.is_some_and(|at| own.contains(&at))
                })
            {
                return true;
            }
            // An anonymous function's body is no part of `walk`: look in
            // it as `needs_type_specialization` does.
            let Callee::Anonymous(function) = callee else {
                return false;
            };
            let mut found = function.body.locals.iter().any(|local| ty(&local.ty));
            walk_statements(&function.body.statements, &mut |inner| {
                found = found || names(inner, own);
            });
            found
        }
        if own.is_empty() {
            return false;
        }
        let mut found = self
            .locals
            .iter()
            .any(|local| crate::type_facts::mentions(&local.ty, own));
        self.value
            .walk(&mut |value| found = found || names(value, own));
        found
    }

    /// UNIT-8: whether the generic arguments of the call or construction
    /// that leaves this default out, whose parameters are declared at
    /// `own`, can decide anything of it: through `place`, the type of the
    /// parameter or the field, or through anything the expression names.
    pub fn depends_on_generics(&self, place: &Type, own: &[Location]) -> bool {
        crate::type_facts::names_parameter(place)
            || crate::type_facts::mentions(place, own)
            || crate::type_facts::type_has_instance_query(place)
            || self.names_generic_parameter(own)
            || self.needs_type_specialization()
            || self.needs_pack_specialization()
    }

    /// TYPE-18: a default can use a cold query directly, or read a field or
    /// call result whose type contains an instance-dependent query. Both
    /// need the defining scope and the arguments of the call that omitted it.
    pub fn needs_type_specialization(&self) -> bool {
        fn depends(value: &Expr) -> bool {
            // GEN-13b: a value parameter of no stated type is of the type
            // its argument has.
            if matches!(value.kind, ExprKind::Literal(Value::Type(_)))
                || matches!(value.kind, ExprKind::GenericValue { .. }) && value.ty.is_untold()
                || crate::type_facts::type_has_instance_query(&value.ty)
            {
                return true;
            }
            let callee = match &value.kind {
                ExprKind::Call { callee, .. } => callee,
                ExprKind::StaticCallable(callee) => callee.as_ref(),
                _ => return false,
            };
            let Callee::Anonymous(function) = callee else {
                return false;
            };
            let mut found = function
                .body
                .locals
                .iter()
                .any(|local| crate::type_facts::type_has_instance_query(&local.ty));
            walk_statements(&function.body.statements, &mut |value| {
                found = found || depends(value);
            });
            found
        }
        let mut found = self
            .locals
            .iter()
            .any(|local| crate::type_facts::type_has_instance_query(&local.ty));
        self.value
            .walk(&mut |value| found = found || depends(value));
        found
    }

    /// CTRL-16 and UNIT-8: an omitted default needs the concrete keys
    /// for a deferred pack operation or an anonymous call containing one.
    pub fn needs_pack_specialization(&self) -> bool {
        fn find(value: &Expr, pending: &mut bool) {
            if *pending {
                return;
            }
            if needs_pack_inputs(value) {
                *pending = true;
                return;
            }
            let callee = match &value.kind {
                ExprKind::Call { callee, .. } => callee,
                ExprKind::StaticCallable(callee) => callee.as_ref(),
                _ => return,
            };
            if let Callee::Anonymous(function) = callee {
                walk_statements(&function.body.statements, &mut |value| find(value, pending));
            }
        }
        let mut pending = false;
        self.value.walk(&mut |value| find(value, &mut pending));
        pending
    }

    /// TST-1: true where evaluating the default may select a candidate, itself
    /// or in what it calls. A literal, a member of an enum, a module constant
    /// and a collection of those select none.
    pub fn may_select(&self) -> bool {
        let mut selects = false;
        self.value.walk(&mut |value| {
            selects |= !matches!(
                value.kind,
                ExprKind::Literal(_)
                    | ExprKind::EnumMember { .. }
                    | ExprKind::Constant { .. }
                    | ExprKind::Widen(_)
                    | ExprKind::Tuple(_)
                    | ExprKind::Sequence(_)
                    | ExprKind::Pairs(_)
            );
        });
        selects
    }

    /// Treat the expression as a body for specialization and analysis of its locals.
    pub fn into_body(self) -> Body {
        Body {
            locals: self.locals,
            statements: vec![Stmt::Expr(self.value)],
        }
    }

    /// Recover a default after processing the body made by `into_body`.
    pub fn from_body(mut body: Body) -> Self {
        let Some(Stmt::Expr(value)) = body.statements.pop() else {
            unreachable!("the default is a single expression");
        };
        Self {
            value,
            locals: body.locals,
        }
    }
}

/// Whether checking an expression needs the instance's concrete pack inputs.
pub fn needs_pack_inputs(value: &Expr) -> bool {
    matches!(
        &value.kind,
        ExprKind::Call {
            callee: Callee::DeferredPackCall,
            ..
        } | ExprKind::DeferredPackRead
            | ExprKind::DeferredPackKeyLoop
            | ExprKind::DeferredPackCondition
    )
}

/// A hook of a node (TIME-3, TIME-5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hook {
    /// `start { ... }`: runs once, when the node starts.
    Start,
    /// `when condition { ... }`: a handler, run when the node is
    /// evaluated and its condition admits it.
    When,
    /// `stop { ... }`: runs once, when the node stops.
    Stop,
}

impl Hook {
    /// The keyword the hook is written with.
    pub fn as_str(self) -> &'static str {
        match self {
            Hook::Start => "start",
            Hook::When => "when",
            Hook::Stop => "stop",
        }
    }
}

/// An operation on an endpoint (TIME-9). Core defines the observations
/// and mutations, and the language defines the handler selectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointOperation {
    /// `valid(input)`: whether the endpoint holds a value.
    Valid,
    /// `all_valid(input)`: whether every element, field or entry of a
    /// list, tuple, struct or dictionary is valid, one level deep
    /// (TIME-9, END-7).
    AllValid,
    /// `modified(input)`: whether it published in this cycle.
    Modified,
    /// `delta_value(input)`: what it published in this cycle.
    DeltaValue,
    /// `last_modified(input)`: when it last published.
    LastModified,
    /// `invalidate(out)`: clears the output.
    Invalidate,
    /// `scheduled()`: the scheduler's handler selector.
    Scheduled,
    /// `activate(input)`: subscribes to the input again.
    Activate,
    /// `passivate(input)`: stops subscribing to it.
    Passivate,
    /// `is_active(input)`: reads whether the direct input is active.
    IsActive,
}

impl EndpointOperation {
    /// Every operation, with the name it is written by.
    pub const ALL: [(&'static str, EndpointOperation); 10] = [
        (Self::Valid.name(), Self::Valid),
        (Self::AllValid.name(), Self::AllValid),
        (Self::Modified.name(), Self::Modified),
        (Self::DeltaValue.name(), Self::DeltaValue),
        (Self::LastModified.name(), Self::LastModified),
        (Self::Invalidate.name(), Self::Invalidate),
        (Self::Scheduled.name(), Self::Scheduled),
        (Self::Activate.name(), Self::Activate),
        (Self::Passivate.name(), Self::Passivate),
        (Self::IsActive.name(), Self::IsActive),
    ];

    /// The operation written `name`, when it is one.
    pub fn named(name: &str) -> Option<EndpointOperation> {
        Self::ALL
            .iter()
            .find(|(written, _)| *written == name)
            .map(|(_, operation)| *operation)
    }

    /// Operations the language recognises directly in a hook. Core's
    /// `is_active` uses ordinary function resolution and argument binding.
    pub fn language_form(name: &str) -> Option<EndpointOperation> {
        Self::named(name).filter(|operation| *operation != Self::IsActive)
    }

    /// The name the operation is written by.
    // `const`, so that `ALL` and the list of reserved names can be made from it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Valid => "valid",
            Self::AllValid => "all_valid",
            Self::Modified => "modified",
            Self::DeltaValue => "delta_value",
            Self::LastModified => "last_modified",
            Self::Invalidate => "invalidate",
            Self::Scheduled => "scheduled",
            Self::Activate => "activate",
            Self::Passivate => "passivate",
            Self::IsActive => "is_active",
        }
    }
}

/// The position of a local in [`Body::locals`].
pub type LocalId = usize;

/// Prefix of a generated local that holds a let-bound pack entry. The
/// prefix cannot occur in a name written in HGL (LEX-1).
pub const PACK_ENTRY_LOCAL_PREFIX: &str = "$pack_entry_";

/// Prefix of a generated local that holds the whole value of a struct loop,
/// or the tuple or list that a slice takes elements of (EXPR-35).
/// No name written in HGL can start with it (LEX-1).
pub const FIELD_LOOP_LOCAL_PREFIX: &str = "$field_loop_";

/// A parameter or a local of a body.
#[derive(Clone, PartialEq)]
pub struct Local {
    /// Its name.
    pub name: String,
    /// Where the name is declared.
    pub at: Location,
    /// What declares it.
    pub kind: LocalKind,
    /// Its type; [`Type::Unknown`] when nothing says.
    pub ty: Type,
    /// Whether it is a connection of a graph or an ordinary value
    /// (EXPR-3: "Initialization fixes a binding's value/connection
    /// category").
    pub category: ValueCategory,
    /// ERR-14: the endpoint this `let` holds, where it holds one.
    pub holds: Option<Held>,
}

/// The endpoint that an inferred `let` of a hook holds (ERR-14). An instance
/// that reads an operand of a call again finds it here (GEN-7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Held {
    /// The whole temporal input declared here, `let x = a`. A use of the name
    /// is a use of that input, so no statement declares the local and no
    /// expression reads it.
    Input(Location),
    /// A child of an input, `let x = a[0]`. The local's type is the endpoint
    /// of the child, and an [`ExprKind::BoundChild`] reads it.
    Child,
    /// A whole entry of a pack of temporal inputs, `let x = d[0]` (FN-19). The
    /// local's type is the one the entry is declared with, and a use of the
    /// name reads that entry, as a plain input is read.
    Entry(HeldEntry),
}

/// The pack entry that a `let` holds ([`Held::Entry`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldEntry {
    /// Where the pack is declared.
    pub pack: Location,
    /// The entry's key. `None` until an instance fits the pack: no statement
    /// declares the local from then on.
    pub key: Option<PackKey>,
    /// Where the entry is selected, the initializer of the `let`.
    pub at: Location,
}

/// As the derived form has it, with [`Local::holds`] only where there is one.
impl std::fmt::Debug for Local {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut shown = f.debug_struct("Local");
        shown
            .field("name", &self.name)
            .field("at", &self.at)
            .field("kind", &self.kind)
            .field("ty", &self.ty)
            .field("category", &self.category);
        if let Some(held) = &self.holds {
            shown.field("holds", held);
        }
        shown.finish()
    }
}

/// What a value of a body is (FN-3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueCategory {
    /// An ordinary value, known while the graph is built. Every local
    /// of a value function and of a hook is one.
    Value,
    /// A connection of a graph: a temporal parameter, or what a
    /// temporal or lifted call gives.
    Connection,
    /// One or the other, which is not known here. What an operation
    /// the graph requires gives when it is given no connection (GEN-7):
    /// a temporal candidate would make it a connection, and a value
    /// candidate a value (GEN-5), and which it is is selected where the
    /// graph's generic parameters are known. And a `var` of a graph
    /// declared with no value, until an assignment gives it one
    /// (EXPR-3). An expression is one while the analyser reads its
    /// body, until it records what it is ([`Expr::category`]).
    Unsettled,
}

/// `bind{max_pending: 10} fix{host: "h"} at "venue.b"` (SVC-11). Each
/// value in it is value code, evaluated once before the run's graph is
/// built.
#[derive(Debug, Clone, PartialEq)]
pub struct Bind {
    /// The adaptor: its module and its declaration there.
    pub adaptor: (usize, usize),
    /// The adaptor applied to the generic arguments and the options the
    /// `bind` writes: a call of it with an argument for each option. Of a
    /// generic binding ([`Bind::generic`]) the callee is not read.
    pub call: Expr,
    /// True for a `bind` of an adaptor with generic parameters that writes
    /// no arguments for them: it binds every instantiation (SVC-3b item 4).
    pub generic: bool,
    /// The path after `at`, a compile-time constant; `None` for the
    /// default instance (SVC-3).
    pub path: Option<Expr>,
    /// The option `max_pending` of `bind` itself (SVC-20).
    pub max_pending: Option<Expr>,
    /// The option `max_status_pending` of `bind` itself (SVC-44).
    pub max_status_pending: Option<Expr>,
    /// Where the statement is written.
    pub at: Location,
}

impl Bind {
    /// The expressions the statement holds, in written order.
    pub fn values(&self) -> impl Iterator<Item = &Expr> {
        self.max_pending
            .iter()
            .chain(&self.max_status_pending)
            .chain(std::iter::once(&self.call))
            .chain(&self.path)
    }

    /// [`Bind::values`], each of which may be changed.
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut Expr> {
        self.max_pending
            .iter_mut()
            .chain(&mut self.max_status_pending)
            .chain(std::iter::once(&mut self.call))
            .chain(&mut self.path)
    }
}

/// One statement.
#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    /// An adaptor's assignment of the output of an interface it serves
    /// (SVC-10 item 4): `ticks = expression`.
    Output {
        /// The interface: its module and its declaration there.
        interface: (usize, usize),
        /// What is assigned, a connection of the output's type (SVC-9).
        value: Expr,
        /// Where the statement is written.
        at: Location,
    },
    /// An adaptor's assignment of the status of a channel it serves
    /// (SVC-49): `wire.status = link`.
    ChannelStatus {
        /// The channel: its module and its declaration there.
        interface: (usize, usize),
        /// What is assigned, a connection of
        /// `result<channel_status, error>`.
        value: Expr,
        /// Where the statement is written.
        at: Location,
    },
    /// A `bind` (SVC-11), the one statement of its body.
    Bind(Box<Bind>),
    /// `let name = value`, `var name: T = value`, `var name: T`: the
    /// local begins, with its first value when one is written.
    Declare {
        /// The local.
        local: LocalId,
        /// Its first value.
        value: Option<Expr>,
    },
    /// `name = value` or `name += value`.
    Assign {
        /// The local assigned.
        local: LocalId,
        /// The operator of a compound assignment: `+` for `+=`.
        operator: Option<BinaryOperator>,
        /// What the local becomes. For a compound assignment, the
        /// symbol with the local's value as its left operand: `name +=
        /// value` assigns what `name + value` is.
        value: Expr,
        /// Where the statement is written.
        at: Location,
    },
    /// `point.x = value`, `row[0] += value`: an assignment to a place
    /// inside a value (EXPR-3).
    AssignPlace {
        /// The place: a chain of fields and elements from a local, read
        /// as the expression it is. Its type is what the place takes.
        place: Expr,
        /// The operator of a compound assignment: `+` for `+=`.
        operator: Option<BinaryOperator>,
        /// What the place becomes. For a compound assignment, the
        /// symbol with the place's value as its left operand.
        value: Expr,
        /// Where the statement is written.
        at: Location,
    },
    /// `inject name`: a capability of a node, one statement for each
    /// name (TIME-8). `out` is the node's result (TIME-7). An
    /// application's or an integration test's `inject run_config{...}`
    /// gives the run's configuration its defaults (RUN-6).
    Inject {
        /// The local that names the capability.
        local: LocalId,
        /// The entries of the configuration in braces after
        /// `run_config`, in the order written; empty for any other name,
        /// and where none is written.
        config: Vec<ConfigEntry>,
        /// Where the name is written.
        at: Location,
    },
    /// `start { ... }`, `when condition { ... }` or `stop { ... }`: a
    /// hook of a node.
    Hook {
        /// Which hook it is.
        hook: Hook,
        /// The condition of a `when`, when it has one.
        condition: Option<Expr>,
        /// What a `when`'s header asks of its node, as the analyser
        /// reads it; `None` for a `start` and a `stop`.
        header: Option<Header>,
        /// Its statements. A temporal parameter is read there as a
        /// value of its declared type (FN-3).
        body: Vec<Stmt>,
        /// Where the hook is written.
        at: Location,
    },
    /// `return`, `return value`, or the value of an arrow body.
    Return {
        /// The value returned.
        value: Option<Expr>,
        /// Where the statement is written.
        at: Location,
    },
    /// `assert condition`, in a test: the condition is a `bool` known
    /// when the test's graph is built (TST-4).
    Assert {
        /// What is asserted.
        condition: Expr,
        /// Where the statement is written.
        at: Location,
    },
    /// `assert raises("code") { ... }`, in a test: the block is expected
    /// to fail with that execution code (TST-10).
    AssertRaises {
        /// The execution code the block is to fail with. `None` where
        /// what is written is no string literal, which is reported.
        code: Option<String>,
        /// The block that is run.
        body: Vec<Stmt>,
        /// Where the statement is written.
        at: Location,
    },
    /// `yield time: value`, in a source: it "writes its output and sets
    /// its next evaluation" (SOURCE-1).
    Yield {
        /// When the value is published.
        time: Expr,
        /// The value published, of the source's result type.
        value: Expr,
        /// Whether the value is the whole result or its delta (TIME-7).
        publication: Publication,
        /// Where the statement is written.
        at: Location,
    },
    /// An expression evaluated for what it does.
    Expr(Expr),
    /// `for item in items { ... }`, or `for key, value in entries { ... }`
    /// (CTRL-12).
    For {
        /// The names the pattern binds: one, or a key and a value.
        names: Vec<LocalId>,
        /// What is looped over.
        sequence: Expr,
        /// The body.
        body: Vec<Stmt>,
        /// Where the statement is written.
        at: Location,
    },
    /// `while condition { ... }` (CTRL-12).
    While {
        /// The condition; `None` for the form with none, which a value
        /// function rejects.
        condition: Option<Expr>,
        /// The body.
        body: Vec<Stmt>,
        /// Where the statement is written.
        at: Location,
    },
    /// `switch selector { case label: ... default: ... }` (CTRL-6).
    Switch {
        /// What is selected on.
        selector: Expr,
        /// The cases, in order.
        cases: Vec<Case>,
        /// CTRL-6: the named cases cover the selector. A written default
        /// is still checked, but its exit cannot reach the next statement.
        covered: bool,
        /// The statements of `default:`, when there is one.
        default: Option<Vec<Stmt>>,
        /// Where the statement is written.
        at: Location,
    },
    /// A statement no pass reads yet.
    Unread {
        /// Where it is written.
        at: Location,
    },
}

impl Stmt {
    /// Where it is written: a declaration where the name it declares is,
    /// which `declared` gives from the locals of the body it stands in.
    /// `None` for a declaration of a local that `declared` does not know.
    pub fn at(&self, declared: impl Fn(LocalId) -> Option<Location>) -> Option<Location> {
        Some(match self {
            Self::Declare { local, .. } => declared(*local)?,
            Self::Assign { at, .. }
            | Self::AssignPlace { at, .. }
            | Self::Inject { at, .. }
            | Self::Hook { at, .. }
            | Self::Return { at, .. }
            | Self::Assert { at, .. }
            | Self::AssertRaises { at, .. }
            | Self::Yield { at, .. }
            | Self::For { at, .. }
            | Self::While { at, .. }
            | Self::Switch { at, .. }
            | Self::Output { at, .. }
            | Self::ChannelStatus { at, .. }
            | Self::Unread { at } => *at,
            Self::Bind(bind) => bind.at,
            Self::Expr(value) => value.at,
        })
    }

    /// SVC-13, FN-17: a synthetic binding for an anonymous function's
    /// channel member. Unlike a written `let`, `bind_captured` gives the
    /// local the location of the member expression itself.
    pub fn channel_capture(&self, locals: &[Local]) -> Option<(LocalId, &Expr)> {
        if let Self::Declare {
            local,
            value: Some(value),
        } = self
            && locals[*local].at == value.at
            && matches!(
                value.kind,
                ExprKind::ServiceMember {
                    member: ServiceMember::Status | ServiceMember::Error,
                    ..
                }
            )
        {
            return Some((*local, value));
        }
        None
    }
}

/// What a `when` header asks of its node (TIME-3, TIME-4), read by the
/// analyser from the typed condition and given to the stages after it,
/// which work none of it out again. TIME-3: "A selector sets subscription or
/// admission when it stands alone in the header or appears as a
/// top-level conjunct. Selectors under negation or disjunction leave
/// the default in place."
#[derive(Debug, Clone, PartialEq)]
pub struct Header {
    /// The inputs whose tick wakes the handler: those its `modified`
    /// selectors name, `modified()` every temporal input and
    /// `modified([])` none; every temporal input where it writes none.
    pub subscribed: Vec<LocalId>,
    /// Additional subscriptions that name an individual parameter-pack entry.
    /// Lowering moves these into `subscribed` after expanding the inputs.
    pub subscribed_entries: Vec<PackEndpointSelection>,
    /// True where the header writes a `modified` selector.
    pub selects: bool,
    /// What the handler requires to be valid: what its `valid`
    /// selectors name (including `out` beside an input), `valid()` every
    /// temporal input and `valid([])` none. Where none of them sets the
    /// admission ([`Header::asks_valid`]), every temporal input beside
    /// what they name, but for a header that is `scheduled()` alone,
    /// which requires none. Of these, the temporal inputs are what the
    /// handler admits.
    pub required: Vec<LocalId>,
    /// Additional validity requirements on individual pack entries. Lowering
    /// moves these into `required` after expanding the inputs.
    pub required_entries: Vec<PackEndpointSelection>,
    /// True where a `valid` selector sets the handler's admission:
    /// `valid(a)`, `valid()` or `valid([])`. With none, "Omitting the
    /// validity selector requires all temporal inputs to be valid"
    /// (TIME-3). `valid(out)` stays in `conditions` in source order.
    pub asks_valid: bool,
    /// True where `scheduled()` stands alone or as a top-level
    /// conjunct: a wake by the node's scheduler or alarm runs it.
    pub scheduled: bool,
    /// Where `modified([])` stands beside a `modified` selector that
    /// names inputs, each a top-level conjunct: the specification does
    /// not say what the two ask together.
    pub beside: Option<Location>,
    /// What is checked when the handler runs, as positions among the
    /// condition's conjuncts ([`Expr::conjuncts`]): each that is no
    /// selector, and each `modified` selector but `modified([])`, a
    /// guard on a publication of what it names.
    pub conditions: Vec<usize>,
}

/// One direct temporal input named through a parameter pack (FN-19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackEndpointSelection {
    /// The pack parameter in the unexpanded signature.
    pub pack: LocalId,
    /// The key, or `None` when the instance must supply its value.
    pub key: Option<PackKey>,
}

/// One `case label: statements` of a `switch`.
#[derive(Debug, Clone, PartialEq)]
pub struct Case {
    /// The label.
    pub label: Expr,
    /// The value the label comes to, where the analyser resolved it
    /// (CTRL-6: "compared by resolved value"): `None` for one it cannot
    /// fold, a generic value parameter among them, whose value only an
    /// instance has (GEN-13).
    pub value: Option<LabelValue>,
    /// Its statements. There is no fallthrough (CTRL-6).
    pub body: Vec<Stmt>,
}

/// The value of a `switch` label, for telling two alike (CTRL-6).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LabelValue {
    /// An integer.
    Int(i64),
    /// `true` or `false`.
    Bool(bool),
    /// A string.
    Str(String),
    /// A member of the selector's enum, by its position.
    Member(usize),
    /// A float, by its bits, with one zero: `-0.0` is `0.0`. A NaN is
    /// equal to nothing (NUM-5), and has no value here.
    Float(u64),
}

impl LabelValue {
    /// The label that the known value `value` matches (CTRL-6); `None` for a
    /// value no label can have.
    pub fn of(value: &Expr) -> Option<LabelValue> {
        match &value.kind {
            ExprKind::Literal(Value::Int(value)) => Some(LabelValue::Int(*value)),
            ExprKind::Literal(Value::Bool(value)) => Some(LabelValue::Bool(*value)),
            ExprKind::Literal(Value::Str(value)) => Some(LabelValue::Str(value.clone())),
            ExprKind::Literal(Value::Float(value)) => LabelValue::float(*value),
            ExprKind::EnumMember { member, .. } => Some(LabelValue::Member(*member)),
            _ => None,
        }
    }

    /// The value of the float `value`; `None` for a NaN, which is equal
    /// to nothing, itself among them (NUM-5).
    pub fn float(value: f64) -> Option<LabelValue> {
        if value.is_nan() {
            return None;
        }
        let one_zero = if value == 0.0 { 0.0 } else { value };
        Some(LabelValue::Float(one_zero.to_bits()))
    }
}

/// CTRL-6: which of `cases` the known value `selector` selects, "compared by
/// resolved value": the position of the first whose label it equals, or
/// `Some(None)` where it equals none, which `default` takes. `None` where that
/// is not known here: the selector is no value a label can have, a NaN among
/// them (NUM-5), or a label before the one selected is not resolved.
pub fn selected_case(selector: &Expr, cases: &[Case]) -> Option<Option<usize>> {
    let value = LabelValue::of(selector)?;
    for (position, case) in cases.iter().enumerate() {
        if *case.value.as_ref()? == value {
            return Some(Some(position));
        }
    }
    Some(None)
}

/// One expression, with its type.
#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    /// What it is.
    pub kind: ExprKind,
    /// Its type; [`Type::Unknown`] when it is not known.
    pub ty: Type,
    /// Where it is written.
    pub at: Location,
    /// Whether it is a connection or an ordinary value where it stands
    /// (FN-3: "There a temporal parameter, and the result of a temporal
    /// or lifted call, is a connection"). The analyser records it on
    /// every expression of the program once the body it stands in is
    /// read, and on an instance's body with the instance's callees in
    /// place (`Program::make_instance`); a stage after the analyser
    /// reads it here and works none of it out again.
    pub category: ValueCategory,
    /// True where the expression is a `T` taken where a `T?` is (TYPE-14:
    /// "a `T` is a value where a `T?` is expected"). The analyser records
    /// it where it fits the value to its place; the type and the kind are
    /// the value's own. A `T?` that only marks a temporal input that may
    /// be left out (`Type::omission_removed`) is no nullable, and sets none.
    pub widened: bool,
}

impl Expr {
    /// An expression whose value category the analyser has not yet settled,
    /// and which no `T?` has yet been given a `T` for (TYPE-14).
    pub fn unsettled(kind: ExprKind, ty: Type, at: Location) -> Expr {
        Expr {
            kind,
            ty,
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        }
    }

    /// True where the expression is a connection ([`Expr::category`]).
    pub fn is_connection(&self) -> bool {
        self.category == ValueCategory::Connection
    }

    /// True where the expression is a read a null test proved not null
    /// ([`ExprKind::Narrowed`]).
    pub fn is_narrowed(&self) -> bool {
        matches!(self.kind, ExprKind::Narrowed(_))
    }

    /// The local this expression reads, narrowed by a test or not
    /// ([`ExprKind::Local`] and [`ExprKind::Narrowed`]).
    pub fn local_read(&self) -> Option<LocalId> {
        match self.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) => Some(local),
            _ => None,
        }
    }

    /// The local this expression names directly, including a read
    /// whose proof of presence waits for instance selection (ERR-12).
    pub fn named_local(&self) -> Option<LocalId> {
        match self.kind {
            ExprKind::Local(local)
            | ExprKind::Narrowed(local)
            | ExprKind::DeferredPresent(local) => Some(local),
            _ => None,
        }
    }

    /// True for a call that is lifted (FN-6): see the `lifted` of
    /// [`ExprKind::Call`].
    pub fn is_lifted(&self) -> bool {
        matches!(self.kind, ExprKind::Call { lifted: true, .. })
    }
}

/// Which branches can supply the deferred type of an `if` with an
/// `else` (CTRL-10, CTRL-13). A branch that returns supplies no value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IfInference {
    /// No inference across two branches. The result may come from its
    /// context, or may have no value or no `else`.
    None,
    /// The value takes the common type of both branches.
    Both,
    /// Only the `then` branch supplies a value. The other one returns.
    Then,
    /// Only the `else` branch supplies a value. The other one returns.
    Otherwise,
}

impl IfInference {
    /// CTRL-5: which of an `if`'s branches give it its value: one that returns
    /// does not. `E` is a shared or a mutable reference to a branch, so a check
    /// and a change of the branches take the same ones.
    pub fn value_branches<E>(self, then: E, otherwise: Option<E>) -> impl Iterator<Item = E> {
        let then = (self != Self::Otherwise).then_some(then);
        let otherwise = otherwise.filter(|_| self != Self::Then);
        then.into_iter().chain(otherwise)
    }
}

/// The members an adaptor reads through an interface's name (SVC-9,
/// SVC-17, SVC-32, SVC-33, SVC-52).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceMember {
    /// `keys` of a `subscribe`: the keys in use, a set.
    Keys,
    /// `requests` of a `request`: the outstanding ones, a dictionary.
    Requests,
    /// What is sent on a channel the adaptor serves, a connection of its
    /// parameter's type (SVC-32), or what the clients of a `publish` it
    /// serves publish, a dictionary by `requestor_id` (SVC-52). It is
    /// written with the parameter's name.
    Sent,
    /// `status` of a channel the adaptor calls: core's `channel_status`.
    Status,
    /// `error` of a channel the adaptor calls: that of the last failure
    /// delivered (SVC-33).
    Error,
}

impl ServiceMember {
    /// The member's name; for [`ServiceMember::Sent`], which each channel
    /// and each `publish` names itself, a word for it.
    pub fn as_str(self) -> &'static str {
        match self {
            ServiceMember::Keys => "keys",
            ServiceMember::Requests => "requests",
            ServiceMember::Sent => "what is sent",
            ServiceMember::Status => "status",
            ServiceMember::Error => "error",
        }
    }
}

/// The forms that take a channel call and say how its arrivals are
/// received (SVC-16). The call alone, one arrival in a cycle, is none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceivingForm {
    /// `burst(wire(x))`: all that is pending, a delta for each arrival.
    Burst,
    /// `conflate(wire(x))`: the pending arrivals merged as one.
    Conflate,
}

impl ReceivingForm {
    /// The form `name` is as the callee of a call in an adaptor's body.
    pub fn of(name: &str) -> Option<Self> {
        match name {
            "burst" => Some(ReceivingForm::Burst),
            "conflate" => Some(ReceivingForm::Conflate),
            _ => None,
        }
    }

    /// The form's name.
    pub fn as_str(self) -> &'static str {
        match self {
            ReceivingForm::Burst => "burst",
            ReceivingForm::Conflate => "conflate",
        }
    }
}

/// What an expression is.
#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    /// A channel call under a receiving form (SVC-16):
    /// `burst{max_burst: 500}(wire(x))`.
    Receive {
        /// The form.
        form: ReceivingForm,
        /// The option `max_burst`, when it is written (SVC-16 item 2).
        max_burst: Option<Box<Expr>>,
        /// The channel call it takes.
        call: Box<Expr>,
    },
    /// A member of an interface an adaptor serves, read in its body
    /// (SVC-10 item 3): `quotes.keys`, `place.requests`.
    ServiceMember {
        /// The interface: its module and its declaration there.
        interface: (usize, usize),
        /// The generic arguments the adaptor's `serves` gives it.
        arguments: Vec<GenericArgument>,
        /// The member.
        member: ServiceMember,
    },
    /// A literal.
    Literal(Value),
    /// A compile-time callable argument (FN-17). It is erased before emission.
    /// Requests share its target, including an anonymous body. A pass that
    /// changes it uses `Arc::make_mut` to copy only a shared target.
    StaticCallable(std::sync::Arc<Callee>),
    /// A constant of a module read by its name (UNIT-13): "The constant
    /// has that one value wherever it is read".
    Constant {
        /// The position of its module in `Program::modules`.
        module: usize,
        /// Its position in that module's declarations.
        declaration: usize,
    },
    /// An operation on an endpoint (TIME-9): `valid(value)`,
    /// `modified()`, `invalidate(out)`.
    Endpoint {
        /// The operation.
        operation: EndpointOperation,
        /// The endpoints it is given: temporal parameters of the node,
        /// or the injected `out`. `None` for one written with no
        /// argument, which in a `when` header stands for every temporal
        /// input (TIME-3); an empty list for `valid([])`.
        inputs: Option<Vec<LocalId>>,
    },
    /// An operation that names at least one direct input through a pack
    /// (FN-19, TIME-9). Lowering resolves these endpoints to input locals.
    PackedEndpoint {
        /// The operation.
        operation: EndpointOperation,
        /// Named inputs: direct endpoints, pack entries, or deferred pack reads.
        inputs: Vec<Expr>,
    },
    /// A parameter or a local. Its type is the local's, or the payload's
    /// where the local is a `T?` that a test against null has proved is
    /// not null there (ERR-12).
    Local(LocalId),
    /// One concrete entry of an argument pack (FN-19). Lowering maps
    /// it to the runtime input created for that key.
    PackEntry {
        /// The local for the pack parameter in the unexpanded signature.
        pack: LocalId,
        /// The entry's original name or position.
        key: PackKey,
        /// Whether this entry supplies an ordinary callback input (FN-1, MAP-7).
        ordinary: bool,
    },
    /// An indexed pack read awaiting the concrete entries and key of an
    /// instance. The source expression is read again there (FN-19).
    DeferredPackRead,
    /// A loop over `arg_keys(Ps)` whose passes exist only in the
    /// instance that supplies the pack's keys (GEN-7, GEN-17). Each
    /// instance rereads the body and unrolls one pass per key.
    DeferredPackKeyLoop,
    /// A membership test, a test of a type, or a branch on one, awaiting its
    /// instance's pack keys or types (CTRL-16, EXPR-34).
    DeferredPackCondition,
    /// An immutable graph binding read where a null test proved its
    /// presence, before the instance has determined its ordinary type (ERR-12).
    DeferredPresent(LocalId),
    /// A read of an immutable nullable binding after a test proved it not
    /// null, as its payload: the read has the payload's type and the
    /// local's declared type is the `T?` (ERR-12: "An immutable nullable
    /// parameter or local may be tested directly against null"). A
    /// transpiler takes the payload from the optional the local holds
    /// where it reads this, and compares no types to find that out. In
    /// every other way it is a read of the local, as [`ExprKind::Local`].
    Narrowed(LocalId),
    /// The endpoint of a temporal input, or of `out`, where a native
    /// value function takes the endpoint and not its payload: the
    /// argument of an `endpoint<T>` parameter (TIME-9). The payload is
    /// not read.
    EndpointOf(LocalId),
    /// An operation on a child of a temporal input, an element, a field
    /// or an entry (TIME-1, TIME-9, END-8): `valid(parts[1])`,
    /// `modified(quote.bid)`, `delta_value(parts[i])`. The child is an
    /// endpoint whether or not it is valid, and is named, not read:
    /// `child` is the [`ExprKind::Index`] or [`ExprKind::Field`] a read
    /// of it is written as, rooted at the input's [`ExprKind::Local`].
    /// `invalidate(out.bid)` is one of a place in the node's own `out`
    /// (END-11).
    ChildEndpoint {
        /// The operation: `valid`, `all_valid`, `modified`,
        /// `delta_value`, `last_modified` or `invalidate`.
        operation: EndpointOperation,
        /// The child.
        child: Box<Expr>,
    },
    /// The endpoint of a child of a temporal input, given to an
    /// `endpoint<T>` parameter or retained by an inferred `let`
    /// (TIME-9, ERR-14). It is named as in [`ExprKind::ChildEndpoint`].
    ChildEndpointOf(Box<Expr>),
    /// The child endpoint held by an inferred `let` (ERR-14). This
    /// names the endpoint selected when the binding was evaluated,
    /// with its payload type. An endpoint operation uses it directly.
    /// It also names a captured parent's endpoint when a value helper
    /// binds a child of that parent (FN-14).
    BoundChild(LocalId),
    /// A read of a child of a type with children that is checked when it
    /// runs (TIME-1, ERR-14): `parts[i]` in a hook, whose child is known
    /// only then. A child that is not valid fails the read with
    /// `value.unset_read`. Where `result` is true the place expects a
    /// `result<T, error>`: the read gives `ok` of the child's value, or
    /// `err` of an `error` with that code, and the expression is of that
    /// result; otherwise it is of the child's T.
    CheckedChild {
        /// The read: an [`ExprKind::Index`] or [`ExprKind::Field`]
        /// rooted at a temporal input, or a [`ExprKind::BoundChild`].
        read: Box<Expr>,
        /// True where the place expects `result<T, error>`.
        result: bool,
        /// True where `all_valid` of the child's parent admits it: an
        /// optional child that is not valid is then null, as it is in the
        /// parent's whole value (TIME-9), and does not fail the read. A
        /// child the parent does not hold fails it either way.
        admitted: bool,
    },
    /// A read of a window's value where its place expects
    /// `result<list<V>, error>` (TYPE-11, ERR-14): `ok` of the `list<V>`
    /// it holds, oldest first, or, where the window is not all valid,
    /// `err` of an `error` whose code is `value.unset_read`. The read is
    /// of a temporal input, of `out`, or of a child of either named when
    /// the program is compiled, typed as the `list<V>` it holds; one at
    /// an index known only when it runs is a
    /// [`ExprKind::CheckedChild`]. The expression is of the result.
    CheckedWindow(Box<Expr>),
    /// An admitted read of a whole dictionary or unsized list into a
    /// `result<T, error>` place (TIME-1, ERR-14). An incomplete valid
    /// entry or a gap without a value gives `err(value.unset_read)`.
    CheckedWhole(Box<Expr>),
    /// A read of what an endpoint published in the cycle, its
    /// `delta_value`, or of what a window lost in it, its
    /// `removed_value`, where its place expects `result<T, error>`, T
    /// what the read gives (ERR-14, TIME-9): `ok` of that, or `err` of an
    /// `error` whose code is `value.unset_read` where the endpoint has
    /// none in the cycle. Only a window of a duration that a value leaves
    /// with none arriving has no delta at a tick (TYPE-11). The read is
    /// an [`ExprKind::Endpoint`], an [`ExprKind::ChildEndpoint`] or the
    /// call of core's `removed_value`; the expression is of the result.
    CheckedDelta(Box<Expr>),
    /// `{ statements }`: a block. Its value is that of its last
    /// statement, when that is an expression (CTRL-10).
    Block {
        /// The statements before the value, or all of them when the
        /// block has no value.
        statements: Vec<Stmt>,
        /// The value.
        value: Option<Box<Expr>>,
        /// Whether every path through it came to a `return` as it was read,
        /// so that a tail it holds is not its value (CTRL-5, CTRL-10). Each
        /// pass of a loop read once for each has blocks of its own (CTRL-16).
        returns: bool,
    },
    /// `if condition { ... } else { ... }` (CTRL-10). A branch is a
    /// [`ExprKind::Block`], or the `If` of an `else if`.
    If {
        /// The condition, a `bool`.
        condition: Box<Expr>,
        /// What is done when it holds.
        then: Box<Expr>,
        /// What is done when it does not.
        otherwise: Option<Box<Expr>>,
        /// Which branches supply the deferred type, as source flow
        /// determined (CTRL-10, CTRL-13).
        inference: IfInference,
    },
    /// A generic value parameter of the declaration: the `N` of
    /// `const fn width<const N: i64>() -> i64 => N`.
    GenericValue {
        /// Its name.
        name: String,
        /// Where it is declared.
        at: Location,
    },
    /// `!value`, and a `-value` not read as a call: see [`Form`].
    Unary {
        /// The operator.
        operator: UnaryOperator,
        /// The operand.
        operand: Box<Expr>,
    },
    /// A unary minus, or a configured `!`, awaiting its operand's type in
    /// a graph.
    DeferredNegation {
        /// The unary form written in source.
        operator: UnaryOperator,
        /// The operator this symbol binds.
        identity: OperatorRef,
        /// The source location of the symbol itself.
        at: Location,
        /// What the original place expects of the operator's result.
        expected: Option<Box<Type>>,
        /// Whether a value function that lifting calls takes the result
        /// (GEN-5c condition 6).
        lifted: bool,
        /// Where the operand was written.
        operand_at: Location,
        /// Configuration entries in written order (EXPR-13).
        configuration: Vec<DeferredOption>,
        /// The operand, already read.
        operand: Box<Expr>,
    },
    /// `left && right`, `left || right`, and each other symbol with
    /// two operands that is not read as a call: see [`Form`].
    Binary {
        /// The operator.
        operator: BinaryOperator,
        /// The left operand.
        left: Box<Expr>,
        /// The right operand.
        right: Box<Expr>,
        /// The test candidates in view where it is read (TST-1): what
        /// `==` of a nullable operand's payload selects is recorded for
        /// them ([`crate::Program::equality`], OPS-2).
        test_candidates: Option<crate::TestCandidateScope>,
    },
    /// A binary symbol awaiting an operand's type in a graph.
    DeferredBinary {
        /// The binary form written in source.
        operator: BinaryOperator,
        /// The operator this symbol binds.
        identity: OperatorRef,
        /// The source location of the symbol itself.
        at: Location,
        /// What the original place expects of the operator's result.
        expected: Option<Box<Type>>,
        /// Whether a value function that lifting calls takes the result
        /// (GEN-5c condition 6).
        lifted: bool,
        /// The source locations of the two written operands.
        operands: [Location; 2],
        /// Configuration entries in written order (EXPR-13).
        configuration: Vec<DeferredOption>,
        /// The left operand, already read in source order.
        left: Box<Expr>,
        /// The right operand, already read in source order.
        right: Box<Expr>,
    },
    /// An `i64` taken as the `f64` of the same number, where an `f64`
    /// is wanted (EXPR-5, NUM-1), or a typed value boxed whole as `any`
    /// (TYPE-8, GEN-5k), or a nullable whose present payload is boxed
    /// for `any?` (TYPE-14), or a struct that a generic value parameter of
    /// its parent's type is given (TYPE-3). The source writes nothing for it.
    Widen(Box<Expr>),
    /// A nullable generic value materialized from its payload or a null
    /// literal (TYPE-14, GEN-8). The expression has the parameter's type.
    NullableValue(Box<Expr>),
    /// `convert<list<B>>(values)`: a list of structs taken as a list of
    /// an abstract struct `B` they inherit from. Core's OPS-6: "it
    /// yields the same elements". The expression's type is the list
    /// asked for; core declares no candidate for it.
    ParentList(Box<Expr>),
    /// A call: `scale(value, factor: 2.0)`.
    Call {
        /// What is called.
        callee: Callee,
        /// The arguments, as they are written.
        arguments: Vec<Argument>,
        /// How the call is written.
        form: Form,
        /// The checked pattern and selected conversions for a native
        /// formatter (FMT-3, FMT-5).
        text: Option<Box<TextCall>>,
        /// Values explicitly supplied in braces (EXPR-10), by source
        /// location, for the instance's wiring-time check (EXPR-14).
        braced: Vec<Location>,
        /// True where the call is lifted (FN-6: "A selected value
        /// helper, a `const fn` or a value candidate of an operator,
        /// with temporal arguments in composition is lifted"): it is
        /// written in a graph's body, it calls a value function or a
        /// value candidate that marks no parameter `var` (FN-15: "A
        /// function or a candidate that declares one is not lifted"),
        /// and an argument is a connection. The arguments that are
        /// connections are the node's inputs, and the rest its
        /// configuration. Recorded with [`Expr::category`]. An
        /// operation the declaration requires (GEN-7) is not, as its
        /// candidate is not known: an instance's body has the
        /// candidate in its place, and says. An eval's call is not
        /// either: the eval wires its target (TST-8).
        lifted: bool,
    },
    /// A struct made from its fields: `Quote(bid: 1.0, ask: 2.0)`. The
    /// expression's type is the struct, with its generic arguments.
    Construct {
        /// The position of the struct's module in `Program::modules`.
        module: usize,
        /// The position of the struct in that module's `declarations`.
        declaration: usize,
        /// The fields given, as they are written. A field's position
        /// is its place among the struct's `members`.
        arguments: Vec<Argument>,
        /// Whether GEN-2 infers the type arguments from these fields.
        /// Explicit arguments and an expected struct type stay fixed.
        infer_types: bool,
        /// Which of the struct's generic arguments, by position, the
        /// construction left to the parameters' own defaults (GEN-2d).
        defaulted: Vec<usize>,
        /// What generic arguments that settle with the graph leave to do.
        pending: PendingFields,
    },
    /// A member of an enum: `Side.buy`, or `.buy` where a `Side` is
    /// expected (TYPE-7).
    EnumMember {
        /// The position of the enum's module in `Program::modules`.
        module: usize,
        /// The position of the enum in that module's `declarations`.
        declaration: usize,
        /// The member's position among the enum's members.
        member: usize,
    },
    /// `Side(1)` or `Side("buy")`: the member of an enum that has the
    /// number, or the name, given (TYPE-7).
    EnumFrom {
        /// The position of the enum's module in `Program::modules`.
        module: usize,
        /// The position of the enum in that module's `declarations`.
        declaration: usize,
        /// The number, an `i64`, or the name, a `str`.
        value: Box<Expr>,
    },
    /// An enum construction whose argument type awaits graph settlement.
    /// The expression's type is already the enum it constructs (TYPE-7).
    DeferredEnumFrom(Box<Expr>),
    /// A field of a struct value, `quote.bid`; a property of a native
    /// value, `clock.now`; a property of a delta that is a type of
    /// its own, `change.added` (TYPE-16); or a property of a scalar,
    /// `trade.year` (TYPE-2, TYPE-24).
    Field {
        /// The value.
        base: Box<Expr>,
        /// The field's position among the struct's `members`, or the
        /// property's among the native type's. For a set's delta, 0 is
        /// `added` and 1 is `removed`; for a dictionary's, 0 is
        /// `updated` and 1 is `removed`; for a nullable's, 0 is
        /// `value`; for a struct's, the position of the field it is
        /// the delta of. For a scalar's, its position among
        /// [`crate::types::Scalar::properties`].
        member: usize,
    },
    /// A member read awaiting the base type (GEN-7) or a name supplied
    /// by a generic value parameter (GEN-8c).
    DeferredMember {
        /// What the member is read from.
        base: Box<Expr>,
        /// The written field name, or the expression that supplies it.
        name: String,
        /// GEN-8c: the field name awaits generic fitting.
        instance_name: Option<crate::types::Constant>,
        /// GEN-5: the output requested of a program candidate.
        expected: Option<Box<Type>>,
        /// GEN-5c: the call being read for a lifted value parameter.
        lifted_call: Option<Location>,
        /// GEN-20e: the outer projection of a plain assignment.
        writing: bool,
        /// Where the member name is written.
        at: Location,
        /// Whether the matching ERR-3 guard holds here if the base
        /// settles to an ordinary result binding.
        variant_proven: bool,
    },
    /// A delta that is a type of its own made from its properties:
    /// `delta<set<i64>>(added: {1, 2}, removed: {3,})`, `delta<i64?>()`,
    /// `delta<Quote>(bid: 1.0)` (TYPE-16). The expression's type is
    /// the delta.
    Delta {
        /// The properties given, as they are written. A property's
        /// position is as [`ExprKind::Field`] has it; one left out is
        /// empty, or null for a nullable's `value` and a struct's
        /// field.
        arguments: Vec<Argument>,
    },
    /// `base[index]`.
    Index {
        /// What is indexed.
        base: Box<Expr>,
        /// The index or key.
        index: Box<Expr>,
    },
    /// `ok(value)` or `err(value)`: a result that owns the payload
    /// (ERR-2). Its type is the result its place expects. It can keep
    /// its checked payload while an inferred constructor field settles.
    Tagged {
        /// True for `ok`, a success; false for `err`, a failure.
        success: bool,
        /// The payload: the T of a success, the E of a failure.
        payload: Box<Expr>,
    },
    /// `is_ok(value)` or `is_err(value)`: a bool (ERR-3).
    TagTest {
        /// True for `is_ok`; false for `is_err`.
        success: bool,
        /// The result tested.
        value: Box<Expr>,
    },
    /// `x is S`: a bool, whether the value given is an S, or of a struct
    /// that inherits from it (EXPR-34).
    StructTest {
        /// The value tested, as it is: a `T?` is not read for its T.
        value: Box<Expr>,
        /// S, the type asked for.
        of: Type,
        /// True where a test that holds proves the binding tested an S.
        proves: bool,
    },
    /// EXPR-34: retain the operand once, returning null if it is no S.
    StructCast {
        /// The value or connection, before any nullable read.
        value: Box<Expr>,
        /// The target S, before wrapping the result.
        of: Type,
        /// EXPR-34.9: evaluate per tick even if TYPE-9 erases the atomic.
        lifted: bool,
    },
    /// EXPR-34.9: a plain connection cast compared with null at graph build.
    CastPresence {
        /// The cast itself or the immutable binding that holds it.
        value: Box<Expr>,
        /// True for `!= null`, false for `== null`.
        present: bool,
    },
    /// `binding.value` or `binding.error`: the payload of a result that
    /// a guard has proved a success, or a failure (ERR-3).
    Payload {
        /// True for `.value`, the T; false for `.error`, the E.
        success: bool,
        /// The result read.
        result: Box<Expr>,
    },
    /// `error(message: text, code: optional_code)` (ERR-4).
    Error {
        /// The message, a `str`.
        message: Box<Expr>,
        /// The code, a `str?`; `None` when it is not written, which is
        /// null.
        code: Option<Box<Expr>>,
    },
    /// `.message`, `.code` or `.context` of an error, or `.node`,
    /// `.phase` or `.evaluation_time` of its context (ERR-4).
    ErrorPart {
        /// The error, or the context, read.
        base: Box<Expr>,
        /// Which of its parts.
        part: ErrorPart,
    },
    /// A result given where its T is expected (ERR-15: "Where it expects
    /// T, it gives a success's value, and a failure's own error is
    /// raised, where raising is admitted (ERR-5)"): what a call gives
    /// whose function, or whose operator's selected candidate, gives a
    /// `result<T, error>`, or what a binding holds; or, in a value
    /// function that gives a `result<U, E>`, a `result<T, E>` of that
    /// same E. The expression is of the T; `raise` says where a failure
    /// goes. An accepted graph has none of a connection, which no place
    /// reads (ERR-15).
    Raised {
        /// The result.
        result: Box<Expr>,
        /// Where a failure is raised.
        raise: Raise,
    },
    /// A result given where its `T?` is expected, `T` not nullable
    /// (ERR-15: "Where it expects `T?`, it gives a success's value, or
    /// null for a failure, whose error is not kept"), a comparison with
    /// `null` among them. The expression is of the `T?`. In composition,
    /// where the result is a connection, `reader` says which node turns
    /// it into a connection of `T?`: false for the node of the call that
    /// gives it ("of `T?`, where a failure publishes null"), true for the
    /// node that reads it, a result a binding holds ("takes that form as
    /// a call's does, in the node that reads it").
    OrNull {
        /// The result.
        result: Box<Expr>,
        /// True where the node that reads a connection of the result
        /// takes its `T?`; false otherwise.
        reader: bool,
    },
    /// A `T?` given where a T is expected (ERR-12: "A `T?` value given
    /// where a T is expected is read as its value: the place tries it,
    /// and a null fails the read with the code `value.null`, an
    /// execution failure raised as a result's failure is (ERR-5)"). The
    /// expression is of the T. A null written there is no such read: it
    /// rejects (TYPE-14). A binding a null test has proved not null is
    /// read as its T, and is not one either. In composition one of a
    /// connection stands only where a child is selected through it (TIME-9)
    /// or a part of an error's context is read (ERR-4): no other place reads
    /// a connection (ERR-15).
    NullRead {
        /// The nullable value read.
        value: Box<Expr>,
        /// Where a null's failure is raised.
        raise: Raise,
        /// The code of the failure a null gives: [`NULL_READ_CODE`].
        code: &'static str,
    },
    /// A nullable bound child's payload on a path that proves this
    /// alias is present (ERR-12). The inner read retains its endpoint
    /// admission and failure checks (ERR-14, TIME-1).
    PresentChild(Box<Expr>),
    /// A read of an immutable binding as the struct that a test has proved
    /// it holds (EXPR-34): the read has that struct's type, and the read
    /// inside it the binding's own.
    ProvedStruct(Box<Expr>),
    /// `capture(callable, args...)`: a temporal error boundary around
    /// the call it holds (ERR-7).
    Capture {
        /// The call, whose own place is the whole application: `capture`
        /// to its `)`.
        call: Box<Expr>,
        /// Where the callable is named, which is where the call fails
        /// (ERR-17.3).
        named: Location,
        /// The optional wiring-time restart policy (ERR-8).
        restart: Option<Box<Expr>>,
    },
    /// `seen.value` or `seen.error`: one of the two connections a
    /// capture is read through (ERR-7).
    Captured {
        /// The capture read: the local it is bound to, or the capture
        /// itself.
        capture: Box<Expr>,
        /// True for `.error`, a connection of `error`; false for
        /// `.value`, the call's own output.
        error: bool,
    },
    /// `(a, b)`.
    Tuple(Vec<Expr>),
    /// The iterable of a loop only (EXPR-16). It does not produce an
    /// ordinary value. Its internal list shape carries the binding type.
    Range {
        /// The first bound evaluated before any passes.
        lower: Box<Expr>,
        /// The exclusive bound evaluated immediately after the first.
        upper: Box<Expr>,
    },
    /// A list made by iterating once for each entry (EXPR-17).
    ListComprehension {
        /// Whether the iteration takes place while a graph is built.
        composition: bool,
        /// The iteration names, scoped to the entry: one, or the key and
        /// the value over a dictionary (CTRL-12).
        names: Vec<LocalId>,
        /// The iterable is evaluated before the first pass.
        sequence: Box<Expr>,
        /// The expression evaluated or composed for each entry.
        entry: Box<Expr>,
        /// The size expected of an ordinary list while the iterable
        /// or entry still awaits its category (EXPR-17).
        ordinary_size: Option<Constant>,
        /// EXPR-17: a constant collection's count when its type omits it.
        /// A generic collection carries a placeholder until its instance
        /// reads the loop again (GEN-7 I6).
        collection_size: Option<Box<Constant>>,
    },
    /// `[a, b]`: a sequence of values. Its type says what it makes.
    Sequence(Vec<Expr>),
    /// `[key: value, ...]`: a sequence of pairs, which the type its
    /// place expects makes a dictionary (EXPR-9). Each pair is its key
    /// and its value.
    Pairs(Vec<(Expr, Expr)>),
    /// `eval target(...)` (TST-5): the call of the target it stands
    /// for, with a trace given to each temporal parameter and
    /// configuration to each `const` one. Its type is a trace of the
    /// target's result, or none for a target with no result (TST-8).
    Eval {
        /// The call the eval takes, with a trace where the function
        /// called takes a temporal input.
        call: Box<Expr>,
        /// The entries of the run's configuration written in braces
        /// after the word, `eval{length: 4s} target(...)`, in the order
        /// written (RUN-6). A field none names is left out.
        config: Vec<ConfigEntry>,
        /// The local an integration test binds `run_config` to, where it
        /// injects it before this eval (TST-17). RUN-6: "a field the
        /// statement does not name is the injected configuration's."
        inherited: Option<LocalId>,
        /// True for `run target(...)` in an integration test (TST-17):
        /// the run is in real time, where an eval's is a simulation
        /// (RUN-3).
        real_time: bool,
    },
    /// A trace as the value a `const fn` is given (TST-16): "for a
    /// result type T a `list<tuple<datetime, delta<T>>>`, one tuple for
    /// each publication, in time order". The expression inside is the
    /// trace.
    Publications(Box<Expr>),
    /// A trace written out (TST-5, TST-7): `[7, _, 9]`, dense, or
    /// `[0s: 7, 2s: 9]`, timed.
    Trace(Vec<Cell>),
    /// `left == right` or `left != right` of two traces (TST-4):
    /// the harness's own comparison of presence, data and length, which
    /// no candidate changes.
    TraceCompare {
        /// The left trace.
        left: Box<Expr>,
        /// Its options, `abs` and `rel`, each an `f64`, in the order
        /// written. They are evaluated between the two traces (EXPR-13).
        within: Vec<ConfigEntry>,
        /// The right trace.
        right: Box<Expr>,
        /// True for `!=`.
        negated: bool,
    },
    /// An expression no pass reads yet, or one that has been reported.
    Unread,
}

/// A part of an error, or of an error's context, that source reads
/// (ERR-4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorPart {
    /// `.message`, a `str`.
    Message,
    /// `.code`, a `str?`.
    Code,
    /// `.context`, the error's provenance: null for a constructed
    /// error, and otherwise a record of the three parts below.
    Context,
    /// `.node` of a context, a `str`: the node that first failed.
    Node,
    /// `.phase` of a context, a `str`: `"evaluate"`, `"start"` or
    /// `"stop"`.
    Phase,
    /// `.evaluation_time` of a context, a `datetime`.
    EvaluationTime,
}

/// The code of the failure a `T?` read where a T is expected gives
/// where it holds null (ERR-12; the catalogue's `value.null`).
pub const NULL_READ_CODE: &str = "value.null";

/// Where a failure raised by a place is raised (ERR-5: "This rule says
/// what raised means"), for a result given where its T is expected
/// ([`ExprKind::Raised`]) and a null read where a T is expected
/// ([`ExprKind::NullRead`]). The analyser decides it from where the
/// expression stands; a target writes what it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Raise {
    /// In a value function that gives a `result<U, E>`: "the function
    /// gives that E as its failure", and nothing after it is evaluated.
    Return,
    /// In a value function whose result is no result, one that gives an
    /// `i64` or gives nothing: "its failure is an execution failure
    /// (ERR-1), as an index outside a list is (EXPR-7)". It fails what
    /// evaluates the function. A constant's value and a default are
    /// read so too.
    Execution,
    /// In a `when`: "the node fails".
    Node,
    /// In a source's body: "its failure fails the source, as it fails a
    /// node in a `when`".
    Source,
    /// In a lifecycle hook, `start` or `stop`, and in a node's `state`
    /// or `cache` initializer, which its start evaluates: "a failure of
    /// that phase (RUN-4)".
    Lifecycle(Hook),
    /// In value code evaluated where a graph is built (ERR-15: "A call
    /// that is evaluated where the graph is built and gives no
    /// connection (FN-6, FN-9) takes its form as value code does"): a
    /// failure of the graph's building.
    Build,
    /// Among a test's statements: a failure of the test.
    Test,
    /// Among an application's statements: a failure of the run.
    Application,
    /// In composition, a connection of a result that a call gives. No place
    /// reads one (ERR-15): the analyser marks it so to reject it.
    CallNode,
    /// In composition, any other connection. Of a result it is rejected as
    /// [`Raise::CallNode`] is. Of a nullable it is the lifted read of a part
    /// of an error's context, which fails for a null (ERR-4), or marks a
    /// child selected through the nullable, which reads nothing (TIME-9).
    Reader,
}

/// Where a required operator call reads its configuration if the selected
/// parameter takes a result's or a nullable value's payload (EXPR-5).
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigurationRead {
    /// Where a read raises an error.
    pub raise: Raise,
    /// The enclosing function's result, for propagation (ERR-5).
    pub result: Option<Type>,
    /// Whether the result belongs to an anonymous function.
    pub anonymous: bool,
}

/// A configuration entry of a graph symbol awaiting candidate selection.
#[derive(Debug, Clone, PartialEq)]
pub struct DeferredOption {
    /// The written option name (EXPR-10).
    pub name: String,
    /// The source expression that gives the option.
    pub at: Location,
    /// The existing reading, absent when the candidate must supply its place.
    pub value: Option<Expr>,
}

/// An operator call whose arguments need the concrete graph instance.
#[derive(Debug, Clone, PartialEq)]
pub struct DeferredOperator {
    /// The bound operator identity (GEN-4).
    pub identity: OperatorRef,
    /// The written argument list or Boolean symbol expression.
    pub list: Location,
    /// What the original place expects of the call's result.
    pub expected: Option<Type>,
    /// The explicit arguments written after the operator name (GEN-8).
    pub generics: Option<CallArguments>,
    /// Which arguments take their type, or a part of it, from a candidate, in
    /// written order.
    pub contextual: Vec<bool>,
    /// Whether this call shares the enclosing `capture`'s argument list.
    pub captured: bool,
    /// Whether a value function that lifting calls takes the result (FN-12,
    /// GEN-5c condition 6).
    pub lifted: bool,
}

/// What a construction leaves to its graph instance where its fields have
/// yet to decide the struct's generic arguments (GEN-2b, GEN-2e, GEN-7).
/// Empty elsewhere.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PendingFields {
    /// The fields to read again once their types are known.
    pub contextual: Vec<ContextualArgument>,
    /// True while the bounds of the pack are still to be judged (GEN-10c).
    pub width: bool,
    /// True while a field that is a block or an `if` can have tails to read
    /// again in its settled type (GEN-2e, CTRL-10). `contextual` does not hold
    /// a block with statements, for those are not read again.
    pub tails: bool,
}

impl PendingFields {
    /// Whether a field, or a tail of one, is still to be read again.
    #[must_use]
    pub fn rereads(&self) -> bool {
        self.tails || !self.contextual.is_empty()
    }
}

/// An argument or a field waiting for a type its graph instance can infer.
#[derive(Debug, Clone, PartialEq)]
pub struct ContextualArgument {
    /// Its index in the call's arguments, in written order.
    pub position: usize,
    /// The argument's source expression.
    pub at: Location,
    /// The local proofs in scope at this read (ERR-3, ERR-12, TIME-4).
    pub facts: Vec<ArgumentFact>,
    /// The callee's type packs, by parameter, that it leaves a type of
    /// unknown whatever the graph settles, so that it decides none of them
    /// even where another argument gave that part a type (GEN-2b.4).
    pub partial: Vec<usize>,
    /// The type it has with nothing expected of it, once its graph values
    /// settle: what it says of the callee's generic parameters (GEN-2).
    pub offers: Option<Type>,
    /// True where it says so only of what no other argument decides: a list
    /// whose entries differ, though they fit the first, has no type where one
    /// may yet be expected of it (EXPR-9).
    pub last: bool,
    /// True where a block with state is among the arguments of the same call:
    /// each argument is then read in its place alone, in written order, and
    /// keeps no reading made before that (CTRL-10). So is one that took its
    /// type from a struct that a later field can still widen (GEN-2e).
    pub ordered: bool,
}

/// A fact about a binding, recorded by declaration location so it can be
/// recovered if an instance inserts hidden parameters before its locals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgumentFact {
    /// An immutable connection proved to have this struct (EXPR-34).
    Struct(Location, Type),
    /// A nullable local is present (ERR-12).
    Present(Location),
    /// An input is valid (TIME-4).
    Valid(Location),
    /// The local is a success (ERR-3).
    Success(Location),
    /// The local is a failure (ERR-3).
    Failure(Location),
}

/// What a call calls.
#[derive(Debug, Clone, PartialEq)]
pub enum Callee {
    /// A value function.
    Function {
        /// The position of its module in `Program::modules`.
        module: usize,
        /// Its position in that module's `declarations`.
        declaration: usize,
        /// What each generic parameter of the function stands for at
        /// this call (GEN-2), in the order declared; `Type::Unknown`
        /// for one nothing resolved. Empty for a function with none,
        /// and for one whose generic parameters this pass does not
        /// resolve.
        generics: Vec<GenericArgument>,
        /// Resolved type packs (GEN-10), in the order of their generic
        /// parameters. A pack has no single type in `generics`.
        type_packs: Vec<TypePackArgument>,
        /// Which of `generics`, by position, the call left to the
        /// parameters' own defaults (GEN-2d).
        defaulted: Vec<usize>,
        /// What answers each requirement the function states, with
        /// `generics` in place: see [`Answer`]. Empty where `generics`
        /// is.
        requirements: Vec<Answer>,
        /// A stated pack-member requirement is still untold (GEN-7).
        /// The call's reflected type arguments stay symbolic in an instance.
        defer_pack_members: bool,
        /// Written arguments whose places still depend on graph instance
        /// inference, by index and source location (GEN-2, EXPR-9, ERR-2).
        contextual: Vec<ContextualArgument>,
        /// The test module whose candidates this call and its callees can use (TST-1).
        test_candidates: Option<crate::TestCandidateScope>,
        /// The options a service is given with where it is given as a
        /// function (SVC-3a item 3). `None` for every other callee, and
        /// for a call, whose options are among its arguments. A `Box`
        /// keeps the common callee small.
        options: Option<Box<ServiceOptions>>,
    },
    /// The value candidate selected for a call of an operator (GEN-5).
    Candidate {
        /// The operator called: the position of its module in
        /// `Program::modules`, and its position in that module's
        /// `declarations`.
        operator: (usize, usize),
        /// GEN-6g: inherited and public-only generic defaults by operator slot.
        operator_defaulted: Box<[usize]>,
        /// The operator's own generic arguments, used to read inherited
        /// configuration defaults in its defining scope (GEN-6, UNIT-7).
        operator_generics: Vec<GenericArgument>,
        /// The public operator's resolved packs, including reflected names
        /// and fixed prefixes used by inherited defaults (GEN-6, GEN-17).
        operator_type_packs: Vec<TypePackArgument>,
        /// The position of the candidate's module in
        /// `Program::modules`.
        module: usize,
        /// The candidate's position in that module's `declarations`.
        declaration: usize,
        /// What each generic parameter of the candidate stands for at
        /// this call (GEN-2), in the order declared. Empty for a
        /// candidate with none.
        generics: Vec<GenericArgument>,
        /// Resolved type packs (GEN-10), in the order of their generic
        /// parameters. A pack has no single type in `generics`.
        type_packs: Vec<TypePackArgument>,
        /// Which of `generics`, by position, the call left to the
        /// parameters' own defaults (GEN-2d).
        defaulted: Vec<usize>,
        /// What answers each requirement the candidate states, with
        /// `generics` in place: see [`Answer`].
        requirements: Vec<Answer>,
        /// The test module whose candidates this call and its callees can use (TST-1).
        test_candidates: Option<crate::TestCandidateScope>,
    },
    /// An operation the enclosing declaration requires of its generic
    /// parameters (GEN-7, GEN-16): the `add_(lhs, rhs)` of a body under
    /// `requires add_(T, T) -> T`. Which candidate it is is selected
    /// where the parameters are known, not here: a call of the
    /// declaration says what answers the requirement there
    /// ([`Answer`]).
    Required {
        /// The operator called: the position of its module in
        /// `Program::modules`, and its position in that module's
        /// `declarations`.
        operator: (usize, usize),
        /// The operator's own generic arguments, for inherited defaults.
        operator_generics: Vec<GenericArgument>,
        /// Public reflected pack metadata retained until this requirement
        /// selects its candidate and inherited defaults (GEN-6, GEN-17).
        operator_type_packs: Vec<TypePackArgument>,
        /// The requirement of the enclosing declaration the call is:
        /// its position among the constraint calls that hold wherever
        /// the declaration's `requires` does, in the order written.
        requirement: usize,
        /// The context of supplied configuration, fitted to the selected
        /// candidate's parameters once the requirement is answered.
        configuration: Option<Box<ConfigurationRead>>,
    },
    /// A call of a function parameter, or that parameter forwarded as
    /// a compile-time argument (FN-17).
    Parameter {
        /// The position of the callable in the enclosing signature.
        parameter: usize,
        /// Whether its template composes a temporal function.
        temporal: bool,
    },
    /// A statically selected anonymous function, with explicit lexical captures.
    Anonymous(Box<AnonymousFunction>),
    /// A named operator awaiting an argument type before selection (GEN-7).
    DeferredOperator(Box<DeferredOperator>),
    /// A call whose arguments or body wait for concrete pack inputs (FN-19, CTRL-16).
    DeferredPackCall,
    /// A deferred operator call whose candidates are all value functions.
    DeferredValue,
    /// An opaque direct anonymous call whose checked result needs a live input.
    UnreadWithConnection,
    /// An opaque direct anonymous call whose checked body gives no result
    /// (FN-7, FN-17c): it is no value.
    UnreadWithoutResult,
    /// No callee: a name left for the prelude, a function that is
    /// itself an expression, or an operator of which no candidate is
    /// selected, by its name or by a symbol.
    Unread,
}

/// What `quotes{path: "venue.b"}` fixes where it is given as a function
/// (SVC-3a item 3). A call of the function has them as its arguments.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ServiceOptions {
    /// MESH-9: configuration arguments supplied on a mesh reference, in source order.
    pub mesh: Vec<(String, Expr)>,
    /// The `path`, a compile-time constant (SVC-3 item 2). It says which
    /// instance the function calls, so it is part of what the function is.
    pub path: Option<Expr>,
    /// The `timeout` of a `request`, which may be known only when the
    /// graph is built (FN-1). It is evaluated once, where the function is
    /// given, and handed on as a value: what takes the function has a
    /// parameter of its own for it, as it has for each capture of an
    /// anonymous function (FN-14).
    pub timeout: Option<Expr>,
}

impl ServiceOptions {
    /// Values carried through a function parameter, in hidden slot order
    /// (SVC-3a item 3, MESH-9, FN-17).
    pub fn captured_values(&self) -> impl Iterator<Item = &Expr> {
        self.timeout
            .iter()
            .chain(self.mesh.iter().map(|(_, value)| value))
    }

    /// Names and mutable values of the captured options, in hidden slot order.
    pub fn captured_options_mut(&mut self) -> impl Iterator<Item = (&str, &mut Expr)> {
        Self::named_captures_mut(&mut self.timeout, &mut self.mesh)
    }

    /// Iterates over the captures with field borrows separate from the path.
    fn named_captures_mut<'a>(
        timeout: &'a mut Option<Expr>,
        mesh: &'a mut [(String, Expr)],
    ) -> impl Iterator<Item = (&'a str, &'a mut Expr)> {
        timeout
            .iter_mut()
            .map(|value| (crate::program::REQUEST_TIMEOUT, value))
            .chain(mesh.iter_mut().map(|(name, value)| (name.as_str(), value)))
    }

    /// The options, in the order an instance takes them.
    fn values(&self) -> impl Iterator<Item = &Expr> {
        self.path.iter().chain(self.captured_values())
    }

    /// [`ServiceOptions::values`], each of which may be changed.
    fn values_mut(&mut self) -> impl Iterator<Item = &mut Expr> {
        self.path.iter_mut().chain(
            Self::named_captures_mut(&mut self.timeout, &mut self.mesh).map(|(_, value)| value),
        )
    }
}

impl Callee {
    /// The options this callee was given with as a function (SVC-3a item 3).
    pub fn service_options(&self) -> Option<&ServiceOptions> {
        match self {
            Self::Function { options, .. } => options.as_deref(),
            _ => None,
        }
    }

    /// [`Callee::service_options`], which may be changed.
    pub fn service_options_mut(&mut self) -> Option<&mut ServiceOptions> {
        match self {
            Self::Function { options, .. } => options.as_deref_mut(),
            _ => None,
        }
    }

    /// Takes the options out of a service that is now called, as the
    /// arguments its call gives (SVC-3a item 2: each call is a client).
    /// MESH-9: a mesh carries its own options. The constant `path` comes last.
    pub fn take_service_options(&mut self, signature: &crate::types::Signature) -> Vec<Argument> {
        let Self::Function { options, .. } = self else {
            return Vec::new();
        };
        let Some(options) = options.take() else {
            return Vec::new();
        };
        let slot = |name: &str| {
            signature
                .parameters
                .iter()
                .position(|parameter| parameter.configuration && parameter.name == name)
        };
        let argument = |name: &str, value: Expr| {
            Some(Argument {
                parameter: Some(slot(name)?),
                pack: None,
                value,
            })
        };
        options
            .mesh
            .into_iter()
            .filter_map(|(name, value)| argument(&name, value))
            .chain(
                options
                    .timeout
                    .and_then(|value| argument(crate::program::REQUEST_TIMEOUT, value)),
            )
            .chain(
                options
                    .path
                    .and_then(|value| argument(crate::program::INTERFACE_PATH, value)),
            )
            .collect()
    }

    /// The test module whose candidates are visible while instantiating this call (TST-1).
    pub fn test_candidates(&self) -> Option<crate::TestCandidateScope> {
        match self {
            Self::Function {
                test_candidates, ..
            }
            | Self::Candidate {
                test_candidates, ..
            } => *test_candidates,
            _ => None,
        }
    }

    /// Whether the selected call gives a result. An indirect or deferred
    /// call still needs its binding to answer this question.
    pub fn has_result(&self, program: &Program) -> Option<bool> {
        if let Self::Anonymous(function) = self {
            return Some(function.template.result.is_some());
        }
        if matches!(self, Self::UnreadWithoutResult) {
            return Some(false);
        }
        let (module, declaration) = self.declaration()?;
        let Detail::Callable(signature) = program.modules[module].details.get(declaration)? else {
            return None;
        };
        Some(signature.result_at_call(self.generics()).is_some())
    }

    /// The function or the candidate the call selected: the position of
    /// its module in `Program::modules` and its position in that
    /// module's `declarations`. `None` for an operation the enclosing
    /// declaration requires, whose candidate is selected where it is
    /// called, and for no callee.
    pub fn declaration(&self) -> Option<(usize, usize)> {
        match self {
            Callee::Function {
                module,
                declaration,
                ..
            }
            | Callee::Candidate {
                module,
                declaration,
                ..
            } => Some((*module, *declaration)),
            Callee::Required { .. }
            | Callee::Parameter { .. }
            | Callee::Anonymous(_)
            | Callee::DeferredOperator(_)
            | Callee::DeferredPackCall
            | Callee::DeferredValue
            | Callee::UnreadWithConnection
            | Callee::UnreadWithoutResult
            | Callee::Unread => None,
        }
    }

    /// What each generic parameter of the function or the candidate
    /// selected stands for at this call, in the order declared. Empty
    /// for a callee that is neither.
    pub fn generics(&self) -> &[GenericArgument] {
        match self {
            Callee::Function { generics, .. } | Callee::Candidate { generics, .. } => generics,
            Callee::Required { .. }
            | Callee::Parameter { .. }
            | Callee::Anonymous(_)
            | Callee::DeferredOperator(_)
            | Callee::DeferredPackCall
            | Callee::DeferredValue
            | Callee::UnreadWithConnection
            | Callee::UnreadWithoutResult
            | Callee::Unread => &[],
        }
    }

    /// What answers each requirement of the function or the candidate
    /// selected (GEN-16). Empty for a callee that is neither.
    pub fn requirements(&self) -> &[Answer] {
        match self {
            Callee::Function { requirements, .. } | Callee::Candidate { requirements, .. } => {
                requirements
            }
            _ => &[],
        }
    }

    /// The concrete type sequences this call binds to generic packs (GEN-10).
    pub fn type_packs(&self) -> &[TypePackArgument] {
        match self {
            Callee::Function { type_packs, .. } | Callee::Candidate { type_packs, .. } => {
                type_packs
            }
            Callee::Required { .. }
            | Callee::Parameter { .. }
            | Callee::Anonymous(_)
            | Callee::DeferredOperator(_)
            | Callee::DeferredPackCall
            | Callee::DeferredValue
            | Callee::UnreadWithConnection
            | Callee::UnreadWithoutResult
            | Callee::Unread => &[],
        }
    }
}

/// The checked body of an anonymous argument and its lexical environment (FN-14, FN-17).
#[derive(Debug, Clone, PartialEq)]
pub struct AnonymousFunction {
    /// Where it is written, for identity and diagnostics.
    pub at: Location,
    /// Its concrete parameter and result template.
    pub template: crate::types::FunctionType,
    /// The inputs come first in the local table, then its captures, then its other locals.
    pub body: Body,
    /// The bindings in the expression's enclosing body that supply those captures.
    pub captures: Vec<LocalId>,
    /// A capture index and its entry key when its binding is an enclosing pack.
    pub pack_captures: Vec<(usize, PackKey)>,
    /// The concrete arguments of the enclosing specialization, if any.
    pub specialization: AnonymousSpecialization,
    /// FN-17: a caller gave it to the instance whose body names it. Its body
    /// is specialized for where it is written, and the instance changes none
    /// of it.
    pub given: bool,
}

/// The enclosing call inputs that can determine an anonymous body's code.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AnonymousSpecialization {
    /// The enclosing declaration's non-pack generic arguments.
    pub generics: Vec<GenericArgument>,
    /// Its type packs, with their keys (GEN-17).
    pub type_packs: Vec<TypePackArgument>,
    /// The shape of its value packs used in forwarding (FN-19).
    pub pack_inputs: Vec<PackInput>,
    /// The original slots and normalized keys of its compile-time const inputs.
    pub const_inputs: Vec<(usize, String)>,
    /// The lexical passes enclosing its body: a computed pack's keys (FN-14,
    /// GEN-17), then the values of the ranges read one pass at a time (CTRL-16).
    pub pack_pass_keys: Vec<PackKey>,
}

impl AnonymousFunction {
    /// Whether its body, or that of a function written in it, still reads a
    /// member of an interface by name (SVC-10). Once an adaptor's body is
    /// typed, each such read is one of `captures` instead.
    pub fn reads_member(&self) -> bool {
        let mut reads = false;
        crate::instance_set::walk_nested_calls(&self.body.statements, &mut |value| {
            reads |= matches!(value.kind, ExprKind::ServiceMember { .. });
        });
        reads
    }

    /// The type of the captured input in this function's local table.
    pub fn capture_type(&self, index: usize) -> &Type {
        &self.body.locals[self.template.parameters.len() + index].ty
    }

    /// The captured entry key, if the enclosing binding is a pack.
    pub fn capture_pack_key(&self, index: usize) -> Option<&PackKey> {
        self.pack_captures
            .iter()
            .find_map(|(capture, key)| (*capture == index).then_some(key))
    }

    /// What a caller passes for this lexical capture (FN-14). A child
    /// selected in the helper still needs its parent's endpoint (ERR-14).
    pub fn capture_value(&self, index: usize, binding: &Local, at: Location) -> Expr {
        let capture = self.captures[index];
        let ty = self.capture_type(index);
        let (kind, ty) = if let Some(key) = self.capture_pack_key(index) {
            let entry = ExprKind::PackEntry {
                pack: capture,
                key: key.clone(),
                ordinary: false,
            };
            let kind = match ty {
                Type::Endpoint(payload) => ExprKind::ChildEndpointOf(Box::new(Expr {
                    kind: entry,
                    ty: payload.as_ref().clone(),
                    at,
                    category: binding.category,
                    widened: false,
                })),
                _ => entry,
            };
            (kind, ty.clone())
        } else if matches!(ty, Type::Endpoint(_)) && !matches!(binding.ty, Type::Endpoint(_)) {
            (ExprKind::EndpointOf(capture), ty.clone())
        } else if matches!(binding.ty, Type::Endpoint(_)) && !matches!(ty, Type::Endpoint(_)) {
            // The enclosing helper holds the endpoint for another of its
            // reads. This one takes the value it has.
            (ExprKind::BoundChild(capture), ty.clone())
        } else {
            (ExprKind::Local(capture), binding.ty.clone())
        };
        Expr {
            kind,
            ty,
            at,
            category: binding.category,
            widened: false,
        }
    }
}

/// The ordered list of types that a call gives one generic type pack.
#[derive(Debug, Clone, PartialEq)]
pub struct TypePackArgument {
    /// Its position among the function's generic parameters.
    pub parameter: usize,
    /// Each type of the pack in binding order, possibly none.
    pub types: Vec<Type>,
    /// The graph's arguments still have to complete this inferred pack.
    /// A pack with written types is already fixed (GEN-8).
    pub infer_from_arguments: bool,
    /// The declaration already held the bounds to this width, for a pack its
    /// graph values have still to give a type (GEN-2b, GEN-10c).
    pub bounds_judged: bool,
    /// The enclosing type pack that supplies the rest of this reflected
    /// parameter pack when the static function argument is known (GEN-17).
    /// A tuple capture retains this pack's marker in `types`, which gives
    /// its splice position among fixed elements (GEN-10).
    pub forwarded_from: Option<Location>,
    /// Every enclosing pack whose marker occurs in a tuple capture's
    /// `types`. `forwarded_from` mirrors the first unresolved source so
    /// existing deferred-instance detection still sees the capture.
    pub tuple_sources: Vec<Location>,
    /// The fixed inputs left out of this reflection, kept for a receiver
    /// whose function type divides the same inputs at another place (GEN-17).
    pub reflected: Option<ReflectedInputs>,
    /// Each type's name or position in the same order (GEN-17).
    pub keys: Vec<PackKey>,
    /// A complete key list supplied by the call while tuple types still
    /// contain a splice marker (GEN-32).
    pub keys_from_arguments: bool,
    /// GEN-17a: the caller pack supplying keys after any fixed inputs. Its types may
    /// already be known from a tuple equality even while the keys depend
    /// on the naming callback. In that case there is no remaining splice.
    pub key_source: Option<Location>,
    /// GEN-17a: entries supplied by a type equality have no keys of
    /// their own. Their positions in `keys` only align passes with types.
    pub pending_keys: Option<Box<PendingPackKeys>>,
}

/// What the declaration knows about keys of a reflected tail (GEN-17a).
#[derive(Debug, Clone, PartialEq)]
pub struct PendingPackKeys {
    /// The fixed inputs before the forwarded tail have their own keys.
    pub start: usize,
    /// Keys proved present by the caller, without assuming their order.
    pub present: Vec<PackKey>,
    /// Keys the caller proves absent from the tail.
    pub absent: Vec<PackKey>,
}

/// The prefix of a function's inputs covered by the fixed part of a template.
#[derive(Debug, Clone, PartialEq)]
pub struct ReflectedInputs {
    /// How many fixed inputs the template specifies (GEN-17).
    pub fixed: usize,
    /// Each fixed input's original key and type. An unapplied template
    /// can leave a name unknown until the static function is supplied.
    pub prefix: Vec<(Option<PackKey>, Type)>,
    /// GEN-17a: a position among the keys is an input's place among all the
    /// inputs reflected, names included, as where a function type does not
    /// name it: `const fn(scale: f64, i64)` has the keys `scale, 1`. Where
    /// false, it is an entry's place in the function's own pack:
    /// `total(scale: f64, values: ...f64)` has the keys `scale, 0`.
    pub numbered_by_place: bool,
    /// The name of the pack the function given forwards, when it forwards
    /// one: what follows the types of this reflection (GEN-17).
    pub forwarded: Option<String>,
}

impl TypePackArgument {
    /// A pack of types given in positional order (GEN-10).
    pub fn positional(parameter: usize, types: Vec<Type>) -> Self {
        let keys = (0..types.len()).map(PackKey::Position).collect();
        Self {
            parameter,
            types,
            infer_from_arguments: false,
            bounds_judged: false,
            forwarded_from: None,
            tuple_sources: Vec::new(),
            reflected: None,
            keys,
            keys_from_arguments: false,
            key_source: None,
            pending_keys: None,
        }
    }

    /// A pack whose types are known with their names or positions (GEN-17).
    pub fn keyed(parameter: usize, entries: Vec<(PackKey, Type)>) -> Self {
        let (keys, types) = entries.into_iter().unzip();
        Self {
            parameter,
            types,
            infer_from_arguments: false,
            bounds_judged: false,
            forwarded_from: None,
            tuple_sources: Vec::new(),
            reflected: None,
            keys,
            keys_from_arguments: false,
            key_source: None,
            pending_keys: None,
        }
    }

    /// Records each enclosing pack that stands among `types`, once and in
    /// their order. `source` gives the pack a type is a marker of (GEN-10).
    pub fn mark_sources(&mut self, source: impl Fn(&Type) -> Option<Location>) {
        for at in self.types.iter().filter_map(source) {
            if !self.tuple_sources.contains(&at) {
                self.tuple_sources.push(at);
            }
        }
        self.forwarded_from = self.tuple_sources.first().copied();
    }

    /// A forwarded pack whose source pack still stands among `types`, as
    /// its marker `Us` or a pattern written for it, `...list<Us>` (GEN-10,
    /// GEN-30). Such a capture is completed from the source's own types.
    pub fn holds_its_source(&self) -> bool {
        self.forwarded_from.is_some_and(|source| {
            self.types.iter().any(|ty| {
                matches!(ty, Type::Parameter { at, .. } | Type::Expansion { pack: at, .. }
                    if *at == source)
            })
        })
    }

    /// GEN-10, GEN-30: the enclosing pack that `ty`, one of `types`, stands
    /// for where it is one's marker, and the type of each element it gives.
    /// The source's bounds say how many there are (GEN-7, GEN-10a): one that
    /// admits none gives no element, even while its marker is symbolic, and
    /// a pattern written for it, `...Pair<Us, i64>`, gives one for each of
    /// its types, the pattern with `Us` one type.
    pub fn element_source<'t>(&self, ty: &'t Type) -> (Option<Location>, &'t Type) {
        let forwarded =
            |at: &Location| self.tuple_sources.contains(at) || self.forwarded_from == Some(*at);
        match ty {
            Type::Parameter { at, .. } if forwarded(at) => (Some(*at), ty),
            Type::Expansion { pack: at, pattern } if forwarded(at) => (Some(*at), &**pattern),
            _ => (None, ty),
        }
    }

    /// The pack's types where an expansion of it is written. A pack of the
    /// enclosing declaration among them stands as its own expansion, so
    /// that a pattern written for it stays an expansion of it (GEN-30).
    pub fn expanded_types(&self) -> Vec<Type> {
        self.types
            .iter()
            .map(|ty| match ty {
                Type::Parameter { at, .. } if self.tuple_sources.contains(at) => Type::Expansion {
                    pack: *at,
                    pattern: Box::new(ty.clone()),
                },
                other => other.clone(),
            })
            .collect()
    }

    /// Types that also matter if this reflection is forwarded to another template.
    pub fn types_with_prefix(&self) -> impl Iterator<Item = &Type> {
        self.types.iter().chain(
            self.reflected
                .iter()
                .flat_map(|inputs| inputs.prefix.iter().map(|(_, ty)| ty)),
        )
    }

    /// Specialize the pack's member types and any fixed inputs it can forward.
    pub fn place_types(&mut self, mut place: impl FnMut(&Type) -> Type) {
        for ty in &mut self.types {
            // A sequence marker is expanded by PackTypes after ordinary
            // type substitution. It must not become the pack's unknown
            // single generic slot in the meantime (GEN-10).
            if !matches!(ty, Type::Parameter { at, .. }
                if self.tuple_sources.contains(at) || Some(*at) == self.forwarded_from)
            {
                *ty = place(ty);
            }
        }
        if let Some(inputs) = &mut self.reflected {
            for (_, ty) in &mut inputs.prefix {
                *ty = place(ty);
            }
        }
    }

    /// GEN-17a: the keys whose positions are known at this call.
    pub fn known_keys(&self) -> &[PackKey] {
        if let Some(pending) = &self.pending_keys {
            &self.keys[..pending.start.min(self.keys.len())]
        } else if self.key_source.is_some() || self.reflected.is_some() && self.holds_its_source() {
            // GEN-17a: the reflected prefix ends at the splice even if
            // a different callback supplies the suffix keys.
            // A named spread may follow explicit arguments (GEN-32).
            let prefix = self
                .types
                .iter()
                .position(|ty| self.element_source(ty).0.is_some())
                .unwrap_or(0);
            &self.keys[..prefix.min(self.keys.len())]
        } else {
            &self.keys
        }
    }

    /// GEN-17a: a stated sequence can still be awaiting callback keys.
    pub fn keys_pending(&self) -> bool {
        self.key_source.is_some() || self.pending_keys.is_some()
    }

    /// GEN-17a/b: what the fixed prefix and the caller prove about a
    /// key while a reflected tail has known types but unresolved names.
    pub fn pending_membership(&self, key: &PackKey) -> Option<bool> {
        let pending = self.pending_keys.as_ref()?;
        if self.known_keys().contains(key) {
            return Some(true);
        }
        if let PackKey::Position(index) = key
            && !(pending.start..self.types.len()).contains(index)
        {
            return Some(false);
        }
        if pending.present.contains(key) {
            return Some(true);
        }
        // Distinct proved keys each occupy one entry (GEN-17c).
        (pending.absent.contains(key)
            || pending.present.len() >= self.types.len().saturating_sub(pending.start))
        .then_some(false)
    }

    /// The type named by a compile-time key (GEN-17).
    pub fn member(&self, key: &crate::types::ConstantValue) -> Option<&Type> {
        use crate::types::ConstantValue;

        let matches = |entry: &PackKey| match (entry, key) {
            (PackKey::Name(name), ConstantValue::Str(given)) => name == given,
            (PackKey::Position(pos), ConstantValue::Int(given)) => {
                usize::try_from(*given) == Ok(*pos)
            }
            _ => false,
        };
        if let Some(index) = self.known_keys().iter().position(matches) {
            return self.types.get(index);
        }
        // GEN-17a/b: a proved integer key specifies its position. A
        // name alone selects a type only if all possible entries agree.
        let pending = self.pending_keys.as_ref()?;
        let entry = pending.present.iter().find(|entry| matches(entry))?;
        match entry {
            PackKey::Position(index) => self.types.get(*index),
            PackKey::Name(_) => {
                // GEN-17a: an entry with an integer key cannot have a name.
                let mut possible = self
                    .types
                    .iter()
                    .enumerate()
                    .skip(pending.start)
                    .filter(|(i, _)| !pending.present.contains(&PackKey::Position(*i)))
                    .map(|(_, ty)| ty);
                let first = possible.next()?;
                possible.all(|ty| ty == first).then_some(first)
            }
        }
    }

    /// GEN-17a, condition 5: in a pack declared by position, a negative
    /// integer index counts from the end; in a named pack, a key is taken
    /// as written.
    pub fn member_at(&self, key: &crate::types::ConstantValue, positional: bool) -> Option<&Type> {
        use crate::types::ConstantValue;

        if positional
            && let ConstantValue::Int(given) = key
            && *given < 0
        {
            let resolved = resolve_index(*given, self.types.len())?;
            return self.member(&ConstantValue::Int(i64::try_from(resolved).ok()?));
        }
        self.member(key)
    }

    /// EXPR-7: the type at an integer position in `self.types` (counting
    /// negative positions from the end), used for tuple positions `tuple<...Us>`
    /// even when the pack's entries are keyed by name.
    pub fn positional_element(&self, key: &crate::types::ConstantValue) -> Option<&Type> {
        let crate::types::ConstantValue::Int(given) = key else {
            return None;
        };
        let resolved = resolve_index(*given, self.types.len())?;
        self.types.get(resolved)
    }
}

/// EXPR-7, GEN-17a: the zero-based position `index` names in a sequence
/// of `length` elements, where a position below zero counts from the end.
pub fn resolve_index(index: i64, length: usize) -> Option<usize> {
    if index >= 0 {
        usize::try_from(index).ok().filter(|&at| at < length)
    } else {
        // Compute the positive distance in `u64` so `i64::MIN` cannot overflow.
        let from_end = usize::try_from(index.unsigned_abs()).ok()?;
        length.checked_sub(from_end)
    }
}

/// EXPR-7: the element of the `str` `text` at `index`, a `str` of one
/// character, a Unicode scalar value. None where `index` is outside it.
pub fn character_at(text: &str, index: i64) -> Option<String> {
    let at = resolve_index(index, text.chars().count())?;
    text.chars().nth(at).map(String::from)
}

/// What answers a requirement a call's callee states (GEN-16).
///
/// A declaration's requirements are the constraint calls that hold
/// wherever its `requires` does: the condition itself, and each side of
/// an `&&`. A call of the declaration has one `Answer` for each, in the
/// order written. With them, what a [`Callee::Required`] of the
/// declaration's body calls is known for that call: under
/// `fn sum<T>(a: T, b: T) -> T requires add_(T, T) -> T`, the call
/// `sum(1.5, 2.5)` answers the requirement with the candidate
/// `add_(f64, f64)`.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// The one most-specific value candidate that takes the types the
    /// requirement is supplied with at this call (GEN-5, GEN-16).
    Candidate {
        /// The operator required: the position of its module in
        /// `Program::modules`, and its position in that module's
        /// `declarations`.
        operator: (usize, usize),
        /// The position of the candidate's module in
        /// `Program::modules`.
        module: usize,
        /// The candidate's position in that module's `declarations`.
        declaration: usize,
        /// What each generic parameter of the candidate stands for
        /// (GEN-2), in the order declared.
        generics: Vec<GenericArgument>,
        /// The types of its generic packs in binding order (GEN-10).
        type_packs: Vec<TypePackArgument>,
        /// GEN-2d: omitted generic arguments by candidate slot.
        defaulted: Vec<usize>,
        /// GEN-6g: inherited and public-only generic defaults by operator slot.
        operator_defaulted: Box<[usize]>,
        /// What answers each requirement the candidate states itself.
        requirements: Vec<Answer>,
    },
    /// A requirement the declaration the call is written in states
    /// itself (GEN-7), which is evidence for the same call: its
    /// position among that declaration's requirements. What answers it
    /// is known where that declaration is called.
    Stated(usize),
    /// Nothing read: a constraint call that is no operator requirement,
    /// one supplied with what is no type, or one for which no one
    /// candidate is told to be selected.
    Unread,
}

/// How a call is written in the source.
///
/// A symbol stands for the operator it binds (the generics chapter's
/// table), so `a + b` is recorded as the call `add_(a, b)` is, marked
/// as written with a symbol. Its arguments are in the order EXPR-13
/// evaluates them: the left operand, the entries of its configuration
/// that are parameters, the right operand; for a symbol before one
/// operand, the entries and then the operand.
///
/// A symbol that is not read as a call is an [`ExprKind::Binary`] or an
/// [`ExprKind::Unary`]: `&&`, `||` and `!`, and a symbol with an operand
/// whose operators are not judged yet. [`ExprKind::binary`] and
/// [`ExprKind::unary`] give the operands of either.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// `name(arguments)`.
    Named,
    /// `x[a:b:c]`: the call of `slice` that brackets are (GEN-19f). In a
    /// graph they wait for what the call by name does not (GEN-21h).
    Slice,
    /// `{a, b}` or `{k: v}`: the call of `make_set_` or `make_dict_` that a
    /// set or a dictionary with a connection is (EXPR-33). Where core's
    /// candidate is selected, or no entry turns out to be a connection, the
    /// analyser puts the literal back.
    Written,
    /// `left + right`: a symbol between two operands.
    Binary(BinaryOperator),
    /// `-value`: a symbol before one operand.
    Unary(UnaryOperator),
}

/// One cell of a trace written out (TST-5): "Each cell is one cycle's
/// publication".
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    /// When it is published, in a timed trace: a `duration` from the
    /// run's start or a `datetime` (TST-7). None in a dense trace, whose
    /// cell stands at its place.
    pub time: Option<Expr>,
    /// What is published. None for `_`, no publication.
    pub value: Option<Expr>,
    /// Whether the value is the whole value of the trace's type or its
    /// delta (TST-5, TYPE-16). [`Publication::Whole`] for `_`.
    pub publication: Publication,
}

/// Whether a value that is published, a cell of a trace or the value of
/// a `yield`, is the whole value of the result's type or the change to
/// it (TIME-7: "A runtime return publishes to its result ... a T,
/// published whole, or a `delta<T>`"; TST-5; TYPE-16). The analyser
/// decides it where it reads the value; a target writes what it says and
/// does not compare types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Publication {
    /// A complete value of the result's type, published whole.
    Whole,
    /// A `delta<T>` of the result `T`, published as that change.
    Delta,
    /// The `delta<V>` of the payload of a nullable result `V?`, which a
    /// value of the result takes where it is given a `delta<V?>`
    /// (TYPE-16: "A `delta<V>` is a value where a `delta<V?>` is
    /// expected").
    PayloadDelta,
}

impl Publication {
    /// True for a change, of the result or of its payload.
    pub fn is_delta(self) -> bool {
        self != Publication::Whole
    }
}

/// Analysed text work carried by a native formatting call.
#[derive(Debug, Clone, PartialEq)]
pub struct TextCall {
    /// The compile-time pattern of `format`.
    pub pattern: String,
    /// FMT-9: the call needs a cycle because no explicit clock supplies its engine time.
    pub needs_cycle: bool,
    /// Selected FMT-5 conversions, indexed by arguments for `format`.
    pub conversions: Box<[Option<Expr>]>,
}

/// One argument of a call or a constructor.
#[derive(Debug, Clone, PartialEq)]
pub struct Argument {
    /// The parameter or field it is given to: its index among the
    /// function's parameters, or among the struct's fields, a parent's
    /// first. `None` when it is given to nothing.
    pub parameter: Option<usize>,
    /// The position or name of an argument captured by that parameter's
    /// pack (FN-8, GEN-10).
    pub pack: Option<PackKey>,
    /// Its value.
    pub value: Expr,
}

/// What identifies a captured argument within a pack (FN-8, GEN-10).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PackKey {
    /// Zero-based position in a positional pack in written order.
    Position(usize),
    /// The supplied source name in a named pack.
    Name(String),
}

impl PackKey {
    /// GEN-17a: a key is a name or a nonnegative position.
    pub fn from_constant(value: &crate::types::ConstantValue) -> Option<Self> {
        use crate::types::ConstantValue;
        match value {
            ConstantValue::Str(name) => Some(Self::Name(name.clone())),
            ConstantValue::Int(position) => usize::try_from(*position).ok().map(Self::Position),
            _ => None,
        }
    }
}

/// One input of an instantiated pack parameter (FN-19).
#[derive(Debug, Clone, PartialEq)]
pub struct PackInput {
    /// The parameter slot before expansion.
    pub parameter: usize,
    /// The key in that parameter's pack.
    pub key: PackKey,
    /// The type of the entry after ordinary argument fitting.
    pub ty: Type,
    /// Whether this entry supplies an ordinary callback input (FN-1, MAP-7).
    pub ordinary: bool,
    /// A normalized MAP-7 const input and its canonical key, when known.
    pub constant: Option<Box<(String, Expr)>>,
    /// FN-17: the function given whole as the entry, known at the call.
    /// `None` for a runtime value. `Arc` shares one copy of its body.
    pub function: Option<std::sync::Arc<Callee>>,
}

impl PackInput {
    /// Read the entry of `pack` as a known function (FN-17), a known
    /// constant (MAP-7, FN-1), or an input of the specialized body.
    pub fn read(&self, pack: LocalId) -> ExprKind {
        match (&self.function, &self.constant) {
            (Some(function), _) => ExprKind::StaticCallable(function.clone()),
            (_, Some(constant)) => constant.1.kind.clone(),
            _ => ExprKind::PackEntry {
                pack,
                key: self.key.clone(),
                ordinary: self.ordinary,
            },
        }
    }
}

/// The value of a literal.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A type, without evaluating the expression that names it (TYPE-18).
    Type(Box<Type>),
    /// An integer.
    Int(i64),
    /// A float.
    Float(f64),
    /// `true` or `false`.
    Bool(bool),
    /// A string: its contents, the escapes read.
    Str(String),
    /// `null`.
    Null,
    /// A duration, in microseconds.
    Duration(i64),
    /// A tenor (LEX-28, TYPE-17): its count of months and of days, or
    /// its count of business days.
    Tenor(Tenor),
    /// A date, a time or another temporal literal: the parts it writes.
    /// Its type says which it is.
    Temporal(Temporal),
}

/// The parts a temporal literal writes (LEX-11): `@2026-09-03T09:30Z` has
/// a date, a time and an offset. Which are there is what the literal's
/// type goes by, and each part's value has been checked where the literal
/// was read: the date exists, and the time is a time of day.
///
/// | Source | date | time | offset | zone | Type |
/// | --- | --- | --- | --- | --- | --- |
/// | `@2026-09-03` | yes | | | | `date` |
/// | `@2026-09-03T09:30` | yes | yes | | | `civil_datetime` |
/// | `@2026-09-03T09:30Z` | yes | yes | yes | | `datetime` |
/// | `@2026-09-03T09:30+01:00[Europe/London]` | yes | yes | yes | yes | `zoned_datetime` |
/// | `@2026-09-03T09:30[Europe/London]` | yes | yes | | yes | `zoned_datetime` |
/// | `@09:30` | | yes | | | `time` |
/// | `@09:30[Europe/London]` | | yes | | yes | `zoned_time` |
/// | `@[Europe/London]` | | | | yes | `timezone` |
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Temporal {
    /// The calendar date, where one is written.
    pub date: Option<CalendarDate>,
    /// The time of day, where one is written.
    pub time: Option<ClockTime>,
    /// The offset from UTC, where one is written: minutes east of UTC,
    /// negative for west, and zero for `Z`.
    pub offset: Option<i16>,
    /// The zone's name without its brackets, where one is written.
    pub zone: Option<String>,
}

impl Temporal {
    /// True for a `zoned_datetime` written without its offset. LEX-12: it
    /// "takes it from its zone, which the provider finds where the literal
    /// is evaluated", so its value "is not known where the program is
    /// compiled".
    pub fn leaves_out_offset(&self) -> bool {
        self.date.is_some() && self.time.is_some() && self.offset.is_none() && self.zone.is_some()
    }
}

/// A date of the Gregorian calendar (TYPE-2: years 1 to 9999).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarDate {
    /// The year, 1 to 9999.
    pub year: u16,
    /// The month, 1 to 12.
    pub month: u8,
    /// The day of the month, 1 to the month's length.
    pub day: u8,
}

/// A time of day, to the microsecond (TYPE-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockTime {
    /// The hour, 0 to 23.
    pub hour: u8,
    /// The minute, 0 to 59.
    pub minute: u8,
    /// The second, 0 to 59: zero where the literal writes none (LEX-11).
    pub second: u8,
    /// The microsecond within the second, 0 to 999,999.
    pub microsecond: u32,
}

impl Expr {
    /// Calls `visit` with this expression and then with every expression
    /// inside it, a statement's among them: each once, an outer one
    /// before those it holds.
    ///
    /// `&mut dyn FnMut` is a reference to any closure that may change
    /// what it has captured, a list it adds to say.
    pub fn walk(&self, visit: &mut dyn FnMut(&Expr)) {
        self.walk_nodes(&mut |node| {
            if let Node::Expression(expression) = node {
                visit(expression);
            }
        });
    }

    /// [`Expr::walk`], which also calls `visit` with every statement
    /// inside the expression, a block's and a loop's among them: each
    /// before what it holds.
    pub fn walk_nodes<'a>(&'a self, visit: &mut dyn FnMut(Node<'a>)) {
        let _: Result<(), ()> = self.walk_nodes_at(1, &mut |node, _| {
            visit(node);
            Ok(true)
        });
    }

    /// Walk an expression and its descendants, starting at `depth`.
    /// Returning `false` omits a node's children, and an error ends the walk.
    pub fn walk_nodes_at<'a, E>(
        &'a self,
        depth: usize,
        visit: &mut dyn FnMut(Node<'a>, usize) -> Result<bool, E>,
    ) -> Result<(), E> {
        if !visit(Node::Expression(self), depth)? {
            return Ok(());
        }
        let child = depth + 1;
        match &self.kind {
            ExprKind::Literal(_)
            | ExprKind::Constant { .. }
            | ExprKind::Endpoint { .. }
            | ExprKind::Local(_)
            | ExprKind::Narrowed(_)
            | ExprKind::PackEntry { .. }
            | ExprKind::DeferredPackRead
            | ExprKind::DeferredPackKeyLoop
            | ExprKind::DeferredPackCondition
            | ExprKind::BoundChild(_)
            | ExprKind::DeferredPresent(_)
            | ExprKind::EndpointOf(_)
            | ExprKind::GenericValue { .. }
            | ExprKind::EnumMember { .. }
            | ExprKind::ServiceMember { .. }
            | ExprKind::Unread => {}
            // SVC-3a item 3: the options are written, and evaluated, here.
            ExprKind::StaticCallable(callee) => {
                for value in callee
                    .service_options()
                    .into_iter()
                    .flat_map(ServiceOptions::values)
                {
                    value.walk_nodes_at(child, visit)?;
                }
            }
            ExprKind::Receive {
                max_burst, call, ..
            } => {
                if let Some(limit) = max_burst {
                    limit.walk_nodes_at(child, visit)?;
                }
                call.walk_nodes_at(child, visit)?;
            }
            ExprKind::PackedEndpoint { inputs, .. } => {
                for input in inputs {
                    input.walk_nodes_at(child, visit)?;
                }
            }
            ExprKind::Block {
                statements, value, ..
            } => {
                walk_statement_nodes_if_at(statements, child, visit)?;
                if let Some(value) = value {
                    value.walk_nodes_at(child, visit)?;
                }
            }
            ExprKind::If {
                condition,
                then,
                otherwise,
                ..
            } => {
                condition.walk_nodes_at(child, visit)?;
                then.walk_nodes_at(child, visit)?;
                if let Some(otherwise) = otherwise {
                    otherwise.walk_nodes_at(child, visit)?;
                }
            }
            ExprKind::DeferredNegation {
                configuration,
                operand,
                ..
            } => {
                for value in configuration
                    .iter()
                    .filter_map(|entry| entry.value.as_ref())
                {
                    value.walk_nodes_at(child, visit)?;
                }
                operand.walk_nodes_at(child, visit)?;
            }
            ExprKind::DeferredBinary {
                left,
                configuration,
                right,
                ..
            } => {
                left.walk_nodes_at(child, visit)?;
                for value in configuration
                    .iter()
                    .filter_map(|entry| entry.value.as_ref())
                {
                    value.walk_nodes_at(child, visit)?;
                }
                right.walk_nodes_at(child, visit)?;
            }
            ExprKind::Capture { call, restart, .. } => {
                if let Some(value) = restart {
                    value.walk_nodes_at(child, visit)?;
                }
                call.walk_nodes_at(child, visit)?;
            }
            ExprKind::Unary { operand: inner, .. }
            | ExprKind::Widen(inner)
            | ExprKind::NullableValue(inner)
            | ExprKind::ParentList(inner)
            | ExprKind::EnumFrom { value: inner, .. }
            | ExprKind::DeferredEnumFrom(inner)
            | ExprKind::Field { base: inner, .. }
            | ExprKind::DeferredMember { base: inner, .. }
            | ExprKind::Tagged { payload: inner, .. }
            | ExprKind::TagTest { value: inner, .. }
            | ExprKind::StructTest { value: inner, .. }
            | ExprKind::StructCast { value: inner, .. }
            | ExprKind::CastPresence { value: inner, .. }
            | ExprKind::Payload { result: inner, .. }
            | ExprKind::ErrorPart { base: inner, .. }
            | ExprKind::Raised { result: inner, .. }
            | ExprKind::OrNull { result: inner, .. }
            | ExprKind::NullRead { value: inner, .. }
            | ExprKind::ProvedStruct(inner)
            | ExprKind::PresentChild(inner)
            | ExprKind::Captured { capture: inner, .. }
            | ExprKind::ChildEndpoint { child: inner, .. }
            | ExprKind::ChildEndpointOf(inner)
            | ExprKind::CheckedChild { read: inner, .. }
            | ExprKind::CheckedWindow(inner)
            | ExprKind::CheckedWhole(inner)
            | ExprKind::CheckedDelta(inner)
            | ExprKind::Publications(inner) => inner.walk_nodes_at(child, visit)?,
            ExprKind::Binary { left, right, .. }
            | ExprKind::Range {
                lower: left,
                upper: right,
            }
            | ExprKind::ListComprehension {
                sequence: left,
                entry: right,
                ..
            }
            | ExprKind::Index {
                base: left,
                index: right,
            } => {
                left.walk_nodes_at(child, visit)?;
                right.walk_nodes_at(child, visit)?;
            }
            ExprKind::TraceCompare {
                left,
                within,
                right,
                ..
            } => {
                left.walk_nodes_at(child, visit)?;
                for entry in within {
                    entry.value.walk_nodes_at(child, visit)?;
                }
                right.walk_nodes_at(child, visit)?;
            }
            ExprKind::Call {
                arguments, text, ..
            } => {
                for argument in arguments {
                    argument.value.walk_nodes_at(child, visit)?;
                }
                if let Some(text) = text {
                    for conversion in text.conversions.iter().flatten() {
                        conversion.walk_nodes_at(child, visit)?;
                    }
                }
            }
            ExprKind::Construct { arguments, .. } | ExprKind::Delta { arguments } => {
                for argument in arguments {
                    argument.value.walk_nodes_at(child, visit)?;
                }
            }
            ExprKind::Error { message, code } => {
                message.walk_nodes_at(child, visit)?;
                if let Some(code) = code {
                    code.walk_nodes_at(child, visit)?;
                }
            }
            ExprKind::Tuple(entries) | ExprKind::Sequence(entries) => {
                for entry in entries {
                    entry.walk_nodes_at(child, visit)?;
                }
            }
            ExprKind::Pairs(entries) => {
                for (key, value) in entries {
                    key.walk_nodes_at(child, visit)?;
                    value.walk_nodes_at(child, visit)?;
                }
            }
            ExprKind::Eval { call, config, .. } => {
                call.walk_nodes_at(child, visit)?;
                for entry in config {
                    entry.value.walk_nodes_at(child, visit)?;
                }
            }
            ExprKind::Trace(cells) => {
                for cell in cells {
                    for part in [&cell.time, &cell.value].into_iter().flatten() {
                        part.walk_nodes_at(child, visit)?;
                    }
                }
            }
        }
        Ok(())
    }
}

impl Expr {
    /// [`Expr::walk`], for a `visit` that may change each expression:
    /// one it replaces is then walked as what it was replaced with.
    pub fn walk_mut(&mut self, visit: &mut dyn FnMut(&mut Expr)) {
        self.walk_nodes_mut(&mut |node| {
            if let NodeMut::Expression(expression) = node {
                visit(expression);
            }
        });
    }

    fn walk_nodes_mut(&mut self, visit: &mut dyn FnMut(NodeMut<'_>)) {
        visit(NodeMut::Expression(self));
        match &mut self.kind {
            ExprKind::Literal(_)
            | ExprKind::Constant { .. }
            | ExprKind::Endpoint { .. }
            | ExprKind::Local(_)
            | ExprKind::Narrowed(_)
            | ExprKind::PackEntry { .. }
            | ExprKind::DeferredPackRead
            | ExprKind::DeferredPackKeyLoop
            | ExprKind::DeferredPackCondition
            | ExprKind::BoundChild(_)
            | ExprKind::DeferredPresent(_)
            | ExprKind::EndpointOf(_)
            | ExprKind::GenericValue { .. }
            | ExprKind::EnumMember { .. }
            | ExprKind::ServiceMember { .. }
            | ExprKind::Unread => {}
            ExprKind::StaticCallable(callee) => {
                for value in std::sync::Arc::make_mut(callee)
                    .service_options_mut()
                    .into_iter()
                    .flat_map(ServiceOptions::values_mut)
                {
                    value.walk_nodes_mut(visit);
                }
            }
            ExprKind::Receive {
                max_burst, call, ..
            } => {
                if let Some(limit) = max_burst {
                    limit.walk_nodes_mut(visit);
                }
                call.walk_nodes_mut(visit);
            }
            ExprKind::PackedEndpoint { inputs, .. } => {
                for input in inputs {
                    input.walk_nodes_mut(visit);
                }
            }
            ExprKind::Block {
                statements, value, ..
            } => {
                walk_statement_nodes_mut(statements, visit);
                if let Some(value) = value {
                    value.walk_nodes_mut(visit);
                }
            }
            ExprKind::If {
                condition,
                then,
                otherwise,
                ..
            } => {
                condition.walk_nodes_mut(visit);
                then.walk_nodes_mut(visit);
                if let Some(otherwise) = otherwise {
                    otherwise.walk_nodes_mut(visit);
                }
            }
            ExprKind::DeferredNegation {
                configuration,
                operand,
                ..
            } => {
                for value in configuration
                    .iter_mut()
                    .filter_map(|entry| entry.value.as_mut())
                {
                    value.walk_nodes_mut(visit);
                }
                operand.walk_nodes_mut(visit);
            }
            ExprKind::DeferredBinary {
                left,
                configuration,
                right,
                ..
            } => {
                left.walk_nodes_mut(visit);
                for value in configuration
                    .iter_mut()
                    .filter_map(|entry| entry.value.as_mut())
                {
                    value.walk_nodes_mut(visit);
                }
                right.walk_nodes_mut(visit);
            }
            ExprKind::Capture { call, restart, .. } => {
                if let Some(value) = restart {
                    value.walk_nodes_mut(visit);
                }
                call.walk_nodes_mut(visit);
            }
            ExprKind::Unary { operand: inner, .. }
            | ExprKind::Widen(inner)
            | ExprKind::NullableValue(inner)
            | ExprKind::ParentList(inner)
            | ExprKind::EnumFrom { value: inner, .. }
            | ExprKind::DeferredEnumFrom(inner)
            | ExprKind::Field { base: inner, .. }
            | ExprKind::DeferredMember { base: inner, .. }
            | ExprKind::Tagged { payload: inner, .. }
            | ExprKind::TagTest { value: inner, .. }
            | ExprKind::StructTest { value: inner, .. }
            | ExprKind::StructCast { value: inner, .. }
            | ExprKind::CastPresence { value: inner, .. }
            | ExprKind::Payload { result: inner, .. }
            | ExprKind::ErrorPart { base: inner, .. }
            | ExprKind::Raised { result: inner, .. }
            | ExprKind::OrNull { result: inner, .. }
            | ExprKind::NullRead { value: inner, .. }
            | ExprKind::ProvedStruct(inner)
            | ExprKind::PresentChild(inner)
            | ExprKind::Captured { capture: inner, .. }
            | ExprKind::ChildEndpoint { child: inner, .. }
            | ExprKind::ChildEndpointOf(inner)
            | ExprKind::CheckedChild { read: inner, .. }
            | ExprKind::CheckedWindow(inner)
            | ExprKind::CheckedWhole(inner)
            | ExprKind::CheckedDelta(inner)
            | ExprKind::Publications(inner) => inner.walk_nodes_mut(visit),
            ExprKind::Binary { left, right, .. }
            | ExprKind::Range {
                lower: left,
                upper: right,
            }
            | ExprKind::ListComprehension {
                sequence: left,
                entry: right,
                ..
            }
            | ExprKind::Index {
                base: left,
                index: right,
            } => {
                left.walk_nodes_mut(visit);
                right.walk_nodes_mut(visit);
            }
            ExprKind::TraceCompare {
                left,
                within,
                right,
                ..
            } => {
                left.walk_nodes_mut(visit);
                for entry in within {
                    entry.value.walk_nodes_mut(visit);
                }
                right.walk_nodes_mut(visit);
            }
            ExprKind::Call {
                arguments, text, ..
            } => {
                for argument in arguments {
                    argument.value.walk_nodes_mut(visit);
                }
                if let Some(text) = text {
                    for conversion in text.conversions.iter_mut().flatten() {
                        conversion.walk_nodes_mut(visit);
                    }
                }
            }
            ExprKind::Construct { arguments, .. } | ExprKind::Delta { arguments } => {
                for argument in arguments {
                    argument.value.walk_nodes_mut(visit);
                }
            }
            ExprKind::Error { message, code } => {
                message.walk_nodes_mut(visit);
                if let Some(code) = code {
                    code.walk_nodes_mut(visit);
                }
            }
            ExprKind::Tuple(entries) | ExprKind::Sequence(entries) => {
                for entry in entries {
                    entry.walk_nodes_mut(visit);
                }
            }
            ExprKind::Pairs(entries) => {
                for (key, value) in entries {
                    key.walk_nodes_mut(visit);
                    value.walk_nodes_mut(visit);
                }
            }
            ExprKind::Eval { call, config, .. } => {
                call.walk_nodes_mut(visit);
                for entry in config {
                    entry.value.walk_nodes_mut(visit);
                }
            }
            ExprKind::Trace(cells) => {
                for cell in cells {
                    for part in [&mut cell.time, &mut cell.value].into_iter().flatten() {
                        part.walk_nodes_mut(visit);
                    }
                }
            }
        }
    }
}

/// A statement or an expression, as a mutable walk visits it.
pub enum NodeMut<'a> {
    /// A statement.
    Statement(&'a mut Stmt),
    /// An expression.
    Expression(&'a mut Expr),
}

/// [`walk_statements`], for a `visit` that may change each expression.
pub fn walk_statements_mut(statements: &mut [Stmt], visit: &mut dyn FnMut(&mut Expr)) {
    walk_statement_nodes_mut(statements, &mut |node| {
        if let NodeMut::Expression(expression) = node {
            visit(expression);
        }
    });
}

/// Remap the local references of a body. A nested anonymous target has
/// its own table, so only its capture list refers to the surrounding body.
pub fn remap_locals(statements: &mut [Stmt], slots: &[LocalId]) {
    let change = |local: &mut LocalId| *local = slots[*local];
    let change_callee = |callee: &mut Callee| {
        if let Callee::Anonymous(function) = callee {
            function.captures.iter_mut().for_each(change);
        }
    };
    walk_statement_nodes_mut(statements, &mut |node| match node {
        NodeMut::Statement(statement) => match statement {
            Stmt::Declare { local, .. }
            | Stmt::Assign { local, .. }
            | Stmt::Inject { local, .. } => change(local),
            Stmt::For { names, .. } => names.iter_mut().for_each(change),
            Stmt::Hook {
                header: Some(header),
                ..
            } => {
                header.subscribed.iter_mut().for_each(change);
                header.required.iter_mut().for_each(change);
                header
                    .subscribed_entries
                    .iter_mut()
                    .chain(&mut header.required_entries)
                    .for_each(|entry| change(&mut entry.pack));
            }
            _ => {}
        },
        NodeMut::Expression(expression) => match &mut expression.kind {
            ExprKind::Local(local)
            | ExprKind::Narrowed(local)
            | ExprKind::EndpointOf(local)
            | ExprKind::BoundChild(local) => change(local),
            ExprKind::PackEntry { pack, .. } => change(pack),
            ExprKind::ListComprehension { names, .. } => names.iter_mut().for_each(change),
            ExprKind::Endpoint {
                inputs: Some(locals),
                ..
            } => locals.iter_mut().for_each(change),
            ExprKind::Eval {
                inherited: Some(local),
                ..
            } => change(local),
            ExprKind::Call { callee, .. } => change_callee(callee),
            ExprKind::StaticCallable(callee) => change_callee(std::sync::Arc::make_mut(callee)),
            _ => {}
        },
    });
}

/// [`walk_statement_nodes`], for a `visit` that may change each statement
/// and expression. A replacement is walked as what it was replaced with.
pub fn walk_statement_nodes_mut(statements: &mut [Stmt], visit: &mut dyn FnMut(NodeMut<'_>)) {
    for statement in statements {
        visit(NodeMut::Statement(statement));
        match statement {
            Stmt::Inject { config, .. } => {
                for entry in config {
                    entry.value.walk_nodes_mut(visit);
                }
            }
            Stmt::Unread { .. } => {}
            Stmt::Declare { value, .. } | Stmt::Return { value, .. } => {
                if let Some(value) = value {
                    value.walk_nodes_mut(visit);
                }
            }
            Stmt::Assign { value, .. }
            | Stmt::Output { value, .. }
            | Stmt::ChannelStatus { value, .. }
            | Stmt::Expr(value) => value.walk_nodes_mut(visit),
            Stmt::Bind(bind) => {
                for value in bind.values_mut() {
                    value.walk_nodes_mut(visit);
                }
            }
            Stmt::Assert { condition, .. } => condition.walk_nodes_mut(visit),
            Stmt::AssignPlace { place, value, .. } => {
                place.walk_nodes_mut(visit);
                value.walk_nodes_mut(visit);
            }
            Stmt::Hook {
                condition, body, ..
            }
            | Stmt::While {
                condition, body, ..
            } => {
                if let Some(condition) = condition {
                    condition.walk_nodes_mut(visit);
                }
                walk_statement_nodes_mut(body, visit);
            }
            Stmt::AssertRaises { body, .. } => walk_statement_nodes_mut(body, visit),
            Stmt::Yield { time, value, .. } => {
                time.walk_nodes_mut(visit);
                value.walk_nodes_mut(visit);
            }
            Stmt::For { sequence, body, .. } => {
                sequence.walk_nodes_mut(visit);
                walk_statement_nodes_mut(body, visit);
            }
            Stmt::Switch {
                selector,
                cases,
                default,
                ..
            } => {
                selector.walk_nodes_mut(visit);
                for case in cases {
                    case.label.walk_nodes_mut(visit);
                    walk_statement_nodes_mut(&mut case.body, visit);
                }
                if let Some(default) = default {
                    walk_statement_nodes_mut(default, visit);
                }
            }
        }
    }
}

/// A statement or an expression, as a walk over both visits them.
#[derive(Debug, Clone, Copy)]
pub enum Node<'a> {
    /// A statement.
    Statement(&'a Stmt),
    /// An expression.
    Expression(&'a Expr),
}

/// Gives `found` the place of the struct construction `expr` is, and of
/// each in the body of an anonymous function it calls or passes on. A
/// keyed literal read as a struct is one, and one read as a dictionary
/// is none (EXPR-9, TYPE-5).
///
/// FN-14, FN-17: the expression walk visits a call or static callback
/// but leaves its anonymous body's statements to the callee.
pub fn constructions_at(expr: &Expr, found: &mut dyn FnMut(Location)) {
    let callee = match &expr.kind {
        ExprKind::Construct { .. } => return found(expr.at),
        ExprKind::StaticCallable(callee) => callee.as_ref(),
        ExprKind::Call { callee, .. } => callee,
        _ => return,
    };
    if let Callee::Anonymous(function) = callee {
        walk_statements(&function.body.statements, &mut |inner| {
            constructions_at(inner, found);
        });
    }
}

/// Calls `visit` with every expression of `statements`, as
/// [`Expr::walk`] does for one expression.
pub fn walk_statements(statements: &[Stmt], visit: &mut dyn FnMut(&Expr)) {
    walk_statement_nodes(statements, &mut |node| {
        if let Node::Expression(expression) = node {
            visit(expression);
        }
    });
}

/// Calls `visit` with every statement of `statements` and every
/// expression of each, as [`Expr::walk_nodes`] does for one expression:
/// each statement before what it holds, a nested statement among them.
pub fn walk_statement_nodes<'a>(statements: &'a [Stmt], visit: &mut dyn FnMut(Node<'a>)) {
    let _: Result<(), ()> = walk_statement_nodes_at(statements, 1, &mut |node, _| {
        visit(node);
        Ok(())
    });
}

/// Walk a block's statements and tail expression. Returning false lets a
/// visitor handle a node's alternatives separately instead of visiting both.
pub fn walk_block_nodes_if<'a>(
    statements: &'a [Stmt],
    tail: Option<&'a Expr>,
    visit: &mut dyn FnMut(Node<'a>) -> bool,
) {
    let mut descend = |node, _| Ok::<_, std::convert::Infallible>(visit(node));
    let _ = walk_statement_nodes_if_at(statements, 1, &mut descend);
    if let Some(tail) = tail {
        let _ = tail.walk_nodes_at(1, &mut descend);
    }
}

/// Walk statements and their descendants in the order of [`walk_statement_nodes`],
/// giving each node's nesting depth. Each root statement starts at `depth`.
/// An error from the visitor stops the walk. Callees own their anonymous bodies
/// separately from this expression and statement tree.
pub fn walk_statement_nodes_at<'a, E>(
    statements: &'a [Stmt],
    depth: usize,
    visit: &mut dyn FnMut(Node<'a>, usize) -> Result<(), E>,
) -> Result<(), E> {
    walk_statement_nodes_if_at(statements, depth, &mut |node, depth| {
        visit(node, depth).map(|()| true)
    })
}

fn walk_statement_nodes_if_at<'a, E>(
    statements: &'a [Stmt],
    depth: usize,
    visit: &mut dyn FnMut(Node<'a>, usize) -> Result<bool, E>,
) -> Result<(), E> {
    let child = depth + 1;
    for statement in statements {
        if !visit(Node::Statement(statement), depth)? {
            continue;
        }
        match statement {
            Stmt::Inject { config, .. } => {
                for entry in config {
                    entry.value.walk_nodes_at(child, visit)?;
                }
            }
            Stmt::Unread { .. } => {}
            Stmt::Declare { value, .. } | Stmt::Return { value, .. } => {
                if let Some(value) = value {
                    value.walk_nodes_at(child, visit)?;
                }
            }
            Stmt::Assign { value, .. }
            | Stmt::Output { value, .. }
            | Stmt::ChannelStatus { value, .. }
            | Stmt::Expr(value) => value.walk_nodes_at(child, visit)?,
            Stmt::Bind(bind) => {
                for value in bind.values() {
                    value.walk_nodes_at(child, visit)?;
                }
            }
            Stmt::Assert { condition, .. } => condition.walk_nodes_at(child, visit)?,
            Stmt::AssignPlace { place, value, .. } => {
                place.walk_nodes_at(child, visit)?;
                value.walk_nodes_at(child, visit)?;
            }
            Stmt::Hook {
                condition, body, ..
            }
            | Stmt::While {
                condition, body, ..
            } => {
                if let Some(condition) = condition {
                    condition.walk_nodes_at(child, visit)?;
                }
                walk_statement_nodes_if_at(body, child, visit)?;
            }
            Stmt::AssertRaises { body, .. } => walk_statement_nodes_if_at(body, child, visit)?,
            Stmt::Yield { time, value, .. } => {
                time.walk_nodes_at(child, visit)?;
                value.walk_nodes_at(child, visit)?;
            }
            Stmt::For { sequence, body, .. } => {
                sequence.walk_nodes_at(child, visit)?;
                walk_statement_nodes_if_at(body, child, visit)?;
            }
            Stmt::Switch {
                selector,
                cases,
                default,
                ..
            } => {
                selector.walk_nodes_at(child, visit)?;
                for case in cases {
                    case.label.walk_nodes_at(child, visit)?;
                    walk_statement_nodes_if_at(&case.body, child, visit)?;
                }
                if let Some(default) = default {
                    walk_statement_nodes_if_at(default, child, visit)?;
                }
            }
        }
    }
    Ok(())
}

impl Expr {
    /// The top-level conjuncts of a condition, left to right: each side
    /// of an `&&` in turn, at any depth, and the condition itself where
    /// it is no `&&`.
    pub fn conjuncts(&self) -> Vec<&Expr> {
        let mut conjuncts = Vec::new();
        // A list of what is still to split stands in for recursion; the
        // right side is pushed first so that the left is split first.
        let mut to_do = vec![self];
        while let Some(part) = to_do.pop() {
            match &part.kind {
                ExprKind::Binary {
                    operator: BinaryOperator::And,
                    left,
                    right,
                    ..
                } => {
                    to_do.push(right);
                    to_do.push(left);
                }
                _ => conjuncts.push(part),
            }
        }
        conjuncts
    }

    /// The root of a place, such as `book` in `book.orders[0]`, even when
    /// a field's position awaits its instance (GEN-7, FN-15).
    /// A struct proof (EXPR-34, FN-15) and a proved-present child (ERR-12)
    /// preserve the binding's place.
    /// GEN-20g permits a projection through an ordinary nullable place.
    pub fn place_root(&self) -> &Expr {
        let mut root = self;
        while let Some(base) = root.projection_base() {
            root = base;
            while let Some(value) = root.ordinary_nullable_base() {
                root = value;
            }
        }
        root
    }

    /// The root of a place that a statement assigns: [`Self::place_root`], also
    /// through a connection of a `T?`, which an assignment in a graph does not
    /// read (GEN-21c, condition 7).
    pub fn assigned_root(&self) -> &Expr {
        let mut root = self.place_root();
        while let ExprKind::NullRead { value, .. } = &root.kind {
            root = value.place_root();
        }
        root
    }

    /// Whether looking up this place checks a nullable receiver (GEN-20g).
    pub fn has_nullable_receiver(&self) -> bool {
        let mut part = self;
        while let Some(base) = part.projection_base() {
            if base.ordinary_nullable_base().is_some() {
                return true;
            }
            part = base;
        }
        false
    }

    fn ordinary_nullable_base(&self) -> Option<&Expr> {
        match &self.kind {
            // A reader of a nullable connection belongs to GEN-21c.
            ExprKind::NullRead { value, raise, .. } if *raise != Raise::Reader => Some(value),
            _ => None,
        }
    }

    fn projection_base(&self) -> Option<&Expr> {
        match &self.kind {
            ExprKind::Field { base, .. }
            | ExprKind::DeferredMember { base, .. }
            | ExprKind::Index { base, .. }
            | ExprKind::PresentChild(base)
            | ExprKind::ProvedStruct(base) => Some(base),
            _ => None,
        }
    }
}

/// EXPR-9: without a known dictionary place the first reading
/// represents key-value entries as a sequence of pairs.
pub fn dictionary_entries(value: &Expr) -> impl Iterator<Item = (&Expr, &Expr)> {
    let (pairs, tuples) = match &value.kind {
        ExprKind::Pairs(entries) => (entries.as_slice(), &[][..]),
        ExprKind::Sequence(entries) => (&[][..], entries.as_slice()),
        _ => (&[][..], &[][..]),
    };
    pairs
        .iter()
        .map(|(key, value)| (key, value))
        .chain(tuples.iter().filter_map(|entry| {
            let ExprKind::Tuple(pair) = &entry.kind else {
                return None;
            };
            let [key, value] = pair.as_slice() else {
                return None;
            };
            Some((key, value))
        }))
}

impl ExprKind {
    /// The values a block or an `if` may come to (CTRL-10): a block's
    /// value, which it may not have, and each branch of an `if`, its
    /// `then` first; `None` for any other expression. A branch is
    /// itself a block, or the `if` of an `else if`.
    pub fn branch_values(&self) -> Option<Vec<&Expr>> {
        match self {
            ExprKind::Block { value, .. } => Some(value.as_deref().into_iter().collect()),
            ExprKind::If {
                then, otherwise, ..
            } => Some(
                std::iter::once(&**then)
                    .chain(otherwise.as_deref())
                    .collect(),
            ),
            _ => None,
        }
    }

    /// GEN-8, TYPE-14. A literal can carry the nullable type of its parameter.
    pub fn placed_literal(&self) -> Option<&Value> {
        match self {
            Self::Literal(value) => Some(value),
            Self::NullableValue(inner) => inner.kind.placed_literal(),
            _ => None,
        }
    }

    /// The operator and operands of a symbol between two operands,
    /// however it is recorded: an [`ExprKind::Binary`], or the call the
    /// symbol stands for.
    pub fn binary(&self) -> Option<(BinaryOperator, &Expr, &Expr)> {
        match self {
            ExprKind::Binary {
                operator,
                left,
                right,
                ..
            }
            | ExprKind::DeferredBinary {
                operator,
                left,
                right,
                ..
            } => Some((*operator, left, right)),
            // The left operand is the first argument and the right the
            // last, with the configuration between (EXPR-13).
            ExprKind::Call {
                form: Form::Binary(operator),
                arguments,
                ..
            } if arguments.len() >= 2 => {
                let (left, right) = (arguments.first()?, arguments.last()?);
                Some((*operator, &left.value, &right.value))
            }
            _ => None,
        }
    }

    /// The operator and operand of a symbol before one operand, however
    /// it is recorded: an [`ExprKind::Unary`], or the call the symbol
    /// stands for.
    pub fn unary(&self) -> Option<(UnaryOperator, &Expr)> {
        match self {
            ExprKind::Unary { operator, operand } => Some((*operator, operand)),
            // "Unary configuration precedes its operand" (EXPR-13).
            ExprKind::Call {
                form: Form::Unary(operator),
                arguments,
                ..
            } => arguments.last().map(|operand| (*operator, &operand.value)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ERR-12, ERR-14, GEN-20g: `place_root` looks through a proved-present
    /// child, both directly and under a projection, without treating that
    /// proof as a runtime nullable receiver check.
    #[test]
    fn place_root_looks_through_present_child() {
        let mut sources = hgl_source::SourceMap::new();
        let file = sources.add("m.hgl", "module m").expect("a short file");
        let at = Location::new(file, hgl_source::Span::new(0, 1));
        let expr = |kind| Expr::unsettled(kind, Type::Unknown, at);

        let entry = expr(ExprKind::PackEntry {
            pack: 0,
            key: PackKey::Position(0),
            ordinary: false,
        });
        let present = expr(ExprKind::PresentChild(Box::new(entry.clone())));
        assert_eq!(present.place_root(), &entry);
        assert!(!present.has_nullable_receiver());

        let field = expr(ExprKind::Field {
            base: Box::new(present),
            member: 0,
        });
        assert_eq!(field.place_root(), &entry);
        assert!(!field.has_nullable_receiver());

        let null_read = expr(ExprKind::NullRead {
            value: Box::new(entry.clone()),
            raise: Raise::Execution,
            code: NULL_READ_CODE,
        });
        let field_through_null = expr(ExprKind::Field {
            base: Box::new(expr(ExprKind::PresentChild(Box::new(null_read)))),
            member: 0,
        });
        assert_eq!(field_through_null.place_root(), &entry);
        assert!(field_through_null.has_nullable_receiver());
    }
}
