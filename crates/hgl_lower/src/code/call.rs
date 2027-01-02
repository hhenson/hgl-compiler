//! A call of value code (EXPR-2, EXPR-13, UNIT-8): what it calls, and each
//! argument with the parameter it is for and how the callee takes it.
//!
//! The arguments stand in the order they are evaluated: those written, in
//! the order written, and then the defaults of those left out, in the order
//! of the parameters. A target prints them in that order and gives them in
//! the order of [`Call::order`]. [`Call::hold`] says whether it may nest
//! them in the call, or evaluates each before the next.
//!
//! A call that cannot be bound is a [`Call`] too: [`Call::target`] or
//! [`Call::stop`] says why, and the target reports it in its own words.

use super::{Reads, Value, Values};
use crate::calls::{DefaultValue, LeftOut, changes, left_out, runtime_arguments};
use crate::copies::{Copies, place_of};
use crate::graphs::returning;
use crate::instances::{CallableLimit, Instances, NativePack};
use crate::operations::{OperationId, Operations, provider_order};
use crate::optimise::{constant_with_bytes, reads_no_parameter};
use crate::types::unwidened;
use crate::wire::{anonymous_arguments, anonymous_signature};
use hgl_analyser::StoreKeys;
use hgl_analyser::hir::{
    AnonymousFunction, Argument as Written, Body, Callee, Expr, ExprKind, LocalId, Raise,
    Value as Literal,
};
use hgl_analyser::{
    Argument as GenericArgument, DeclarationKind, Detail, Program, Signature, TestCandidateScope,
    Type,
};
use hgl_diagnostics::Location;
use std::cell::{Cell, RefCell};

/// The callee of a call, resolved (EXPR-19, GEN-5).
#[derive(Debug, Clone)]
pub enum Target {
    /// One of core's natives, by its entry of the checked list (NATIVE-7).
    Operation(OperationId),
    /// A declaration with a body, or a native one of the program's own
    /// (NATIVE-5): its module and its position in it.
    Function(usize, usize),
    /// A function written in place, or given as an argument (FN-14, FN-17).
    Anonymous(Box<AnonymousFunction>),
}

/// Why a call names nothing that can be called.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Open {
    /// GEN-7: what the enclosing declaration requires, which only an
    /// instance selects.
    Required,
    /// FN-17: a function parameter with no function given.
    Parameter,
    /// The analyser selected nothing.
    Unread,
}

impl Target {
    /// What `callee` calls. A native of core that the list has no row for is
    /// a function with no body: a target asks its runtime for it by name.
    pub fn of(operations: &Operations, callee: &Callee) -> Result<Self, Open> {
        if let Some((module, declaration)) = callee.declaration() {
            return Ok(operations
                .get(module, declaration)
                .map_or(Target::Function(module, declaration), Target::Operation));
        }
        match callee {
            Callee::Anonymous(function) => Ok(Target::Anonymous(function.clone())),
            Callee::Required { .. } => Err(Open::Required),
            Callee::Parameter { .. } => Err(Open::Parameter),
            _ => Err(Open::Unread),
        }
    }
}

/// A call and what is known of it before a target prints it.
#[derive(Debug, Clone)]
pub struct Call {
    /// ERR-17.3: the operator symbol or callable name, independent of the
    /// whole expression's span used by conversions and diagnostics.
    pub site: Location,
    /// What it calls.
    pub target: Result<Target, Open>,
    /// The written binary operator symbol, where the call uses infix syntax.
    pub symbol: Option<&'static str>,
    /// The module and the position of the declaration it names, if any.
    pub declaration: Option<(usize, usize)>,
    /// The generic arguments, in the declaration's order (GEN-8).
    pub generics: Vec<GenericArgument>,
    /// The candidates of a test that its selection saw (TST-1).
    pub tests: Option<TestCandidateScope>,
    /// The instance of a generic declaration with a body.
    pub instance: Instance,
    /// The arguments in the order they are evaluated (EXPR-2, EXPR-13).
    pub arguments: Vec<Argument>,
    /// The positions in `arguments` in the order the callee takes them
    /// (FN-18, [`provider_order`]).
    pub order: Vec<usize>,
    /// A parameter is `var`: the call assigns a place (FN-15).
    pub assigns: bool,
    /// It gives a value.
    pub gives: bool,
    /// An argument runs statements of its own or assigns a place, which may
    /// change what another reads.
    pub changing: bool,
    /// CTRL-10: an argument that could not be bound, and so is not in
    /// `arguments`, returns from the enclosing body. The target reports the
    /// call, but the value it stands in is still one that may return.
    pub exits: bool,
    /// What could not be bound, and how many of the arguments precede it.
    pub stop: Option<(usize, Location, Stop)>,
}

/// The instance of a call's callee (GEN-2, FN-17).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Instance {
    /// Its declaration is written once.
    Single,
    /// The position of the instance, as [`Instances::at`] takes it.
    Made(usize),
    /// It was not made, with the limit that declined it, if one did.
    Missing(Option<CallableLimit>),
}

/// Why the arguments of a call end before every parameter has one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// FN-14: a local that the function captures is not in the caller.
    Capture,
    /// GEN-10: an argument that no parameter takes.
    Unplaced,
    /// GEN-10: a pack that nothing expanded.
    Pack,
    /// UNIT-8: a default that calls its own function without that argument.
    Recursive,
    /// UNIT-8: this parameter has no argument and no default.
    Missing(String),
}

/// One argument, given to one parameter.
#[derive(Debug, Clone)]
pub struct Argument {
    /// The parameter's position in the callee's concrete signature.
    pub parameter: usize,
    /// What is evaluated. A place stays typed until its path is lowered.
    pub value: Value,
    /// The written scalar literal after numeric fitting (EXPR-5, EXPR-13).
    pub literal: Option<crate::simple::Simple>,
    /// How the callee takes it.
    pub pass: Pass,
    /// Where it comes from.
    pub source: Source,
    /// The type of the value the callee takes: that of `value`, but for a
    /// copy, a list of entries and a null.
    pub held: Type,
    /// The type it must fit, with the call's generic arguments in place
    /// (TYPE-8). `None` where nothing is converted.
    pub fits: Option<Type>,
    /// EXPR-18: the place of a compound assignment, which the candidate
    /// reads after every other argument is evaluated.
    pub last: bool,
    /// The key of a store operation, which the call checks as it starts,
    /// after every argument (TIME-8, CAP-6).
    pub key: bool,
}

/// Where an argument comes from (UNIT-8).
#[derive(Debug, Clone)]
pub enum Source {
    /// The call.
    Written,
    /// The parameter's default, evaluated with nothing in scope (UNIT-7).
    Default(Box<Scoped>),
    /// The null of a `T?` that has no default.
    Null,
}

/// The scope of a default.
#[derive(Debug, Clone)]
pub struct Scoped {
    /// The locals its expression binds.
    pub body: Body,
    /// UNIT-7. The same lowered, indexed independently of the caller.
    pub locals: Vec<crate::nodes::Local>,
    /// Whose default it is, so that a target can end a default that calls
    /// its own function ([`Pending::expanding`]).
    pub of: Expanding,
    /// ERR-5, ERR-12. Its first read that can raise.
    pub raises: Option<DefaultRead>,
}

impl Scoped {
    /// That of `default`, whose locals are those of `body`.
    fn of(program: &Program, default: &Expr, body: Body, of: Expanding) -> Self {
        Self {
            locals: super::locals(program, &body),
            body,
            of,
            raises: DefaultRead::of(default),
        }
    }
}

/// The most defaults of fields that are lowered inside one. Each construction is written out
/// with its defaults, so a chain of structs that each make two of the one before doubles at
/// each step. No value has more parts than this in the Rust target either. That target counts
/// too: a function written in place is lowered where it is written, apart from what is around it.
pub const MOST_DEFAULTS: usize = 1024;

/// Why the default of a field is not written out (TYPE-5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endless {
    /// It makes a struct that takes this same default, so it has no end.
    Itself,
    /// The defaults inside one another are more than are written out, though they end.
    Count,
}

/// ERR-5, ERR-12. A read in a default that raises a failure or a null.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefaultRead {
    /// Where the value read is.
    pub at: Location,
    /// The function that declares the default gives a `result`, so that the analyser
    /// has the failure as that function's own.
    pub returns: bool,
}

impl DefaultRead {
    /// The first such read in the default `value`. One that is recorded as the declaring
    /// function's own comes before any other.
    pub fn of(value: &Expr) -> Option<Self> {
        let mut first: Option<Self> = None;
        value.walk(&mut |part| {
            let (ExprKind::Raised { raise, .. } | ExprKind::NullRead { raise, .. }) = part.kind
            else {
                return;
            };
            let returns = raise == Raise::Return;
            if first.is_none_or(|first| returns && !first.returns) {
                first = Some(Self {
                    at: part.at,
                    returns,
                });
            }
        });
        first
    }

    /// Whether it is not settled where the failure goes. The caller evaluates the
    /// default, and the analyser has the function that declares it. Where either of the
    /// two gives a `result`, `caller` for the first, these can disagree (ERR-5).
    pub fn unsettled(self, caller: bool) -> bool {
        caller || self.returns
    }
}

/// The module, the declaration and the parameter or field of a default.
pub type Expanding = (usize, usize, usize);

/// How a callee takes an argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    /// A value.
    Value,
    /// TYPE-24, FN-1: a constant given to a `const` parameter, with each
    /// `bytes` in one block.
    Constant,
    /// What a local or a constant holds, or a part of it, which outlives
    /// the call.
    Refer,
    /// FN-15: a copy, since the call changes the place it is read from.
    Copy,
    /// TYPE-10: a fixed list given as a list, which takes its entries.
    Entries,
    /// FN-15: the place itself, looked up after the last argument.
    Place {
        /// Stage its indices in argument order and defer lookup until the call.
        indexed: bool,
        /// Another argument reads the local that the place is in.
        beside: bool,
    },
    /// FN-15: a place under the same local as another `var` argument. The
    /// callee changes a copy, written back in the order of the parameters.
    CopyBack,
    /// TIME-9, FN-14: an endpoint, which the call does not read.
    Endpoint(Lent),
}

/// An endpoint given to a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lent {
    /// The callee is a native function or candidate, which borrows it until it
    /// returns (TIME-9, GEN-6). Any other captures it.
    pub native: bool,
    /// The parameter is `var` (FN-15).
    pub writes: bool,
    /// What it is.
    pub of: Endpoint,
}

/// What an argument names of an endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endpoint {
    /// One that a local holds (ERR-14).
    Held(LocalId),
    /// An input or `out` of the caller.
    Whole(LocalId),
    /// A part of one.
    Part(LocalId),
    /// Any other.
    Other,
}

impl Endpoint {
    fn of(value: &Expr) -> Self {
        match &value.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) => Endpoint::Held(*local),
            ExprKind::EndpointOf(local) => Endpoint::Whole(*local),
            ExprKind::ChildEndpointOf(child) => {
                (child.place_root().local_read()).map_or(Endpoint::Other, Endpoint::Part)
            }
            _ => Endpoint::Other,
        }
    }
}

impl Pass {
    /// The callee may change the place it is given, which is looked up after
    /// the last argument. An endpoint that the callee writes is no such place:
    /// [`Lent::writes`] says so, and it is evaluated in its turn.
    pub fn assigns(self) -> bool {
        matches!(self, Pass::Place { .. } | Pass::CopyBack)
    }
}

/// How a call holds its arguments (EXPR-2). Not stored: [`Call::hold`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// They may be nested in the call: no order shows.
    No,
    /// Each is evaluated before the next.
    InTurn,
    /// Each is evaluated before the next and kept as a value of its own,
    /// since a later one can change what it read.
    AsValue,
}

impl Call {
    /// How its arguments are held. `copied` is true where the target passes
    /// a copy of a place that lowering passes as it is.
    pub fn hold(&self, copied: bool) -> Hold {
        if self.changing {
            return Hold::AsValue;
        }
        let steps = self.arguments.iter().any(|argument| {
            // GEN-20g, EXPR-18: a compound operand checks its nullable
            // receiver after the right operand has been evaluated.
            matches!(
                argument.pass,
                Pass::CopyBack | Pass::Place { indexed: true, .. }
            ) || (argument.last
                && argument
                    .value
                    .expression()
                    .is_some_and(Expr::has_nullable_receiver))
        });
        let fallible = self.arguments.iter().filter(|argument| argument.fails());
        if copied || steps || fallible.count() > 1 {
            Hold::InTurn
        } else {
            Hold::No
        }
    }
}

impl Argument {
    /// Its evaluation can fail, or it is a key: any other that can fail is
    /// then evaluated first, and the call's own check follows them all.
    pub fn fails(&self) -> bool {
        self.key || self.value.fails
    }
}

/// What the first call lowered in a statement takes, and the defaults that
/// are open around it. A target that lowers one expression at a time keeps
/// one for all of them.
#[derive(Debug, Default)]
pub struct Pending {
    /// FN-6: the instance of the call that a lifted helper lifts.
    pub selected: Cell<Option<usize>>,
    /// EXPR-18: the call is a compound assignment's value.
    pub updating: Cell<bool>,
    /// UNIT-8: the defaults being written, outermost first.
    pub expanding: RefCell<Vec<Expanding>>,
    /// TYPE-5: how many defaults of fields enclose what is lowered now.
    open_fields: Cell<usize>,
    /// TYPE-5: how many were lowered inside the outermost of them, with that one.
    field_defaults: Cell<usize>,
    /// EXPR-7: the indexes that the plans of one expression share.
    pub(super) selectors: super::part::Selectors,
}

/// What binding a call reads beside the expression.
#[derive(Clone, Copy)]
pub struct Calls<'a> {
    /// The instances that calls ask for.
    pub instances: &'a Instances,
    /// Core's checked operations.
    pub operations: &'a Operations,
    /// Which local names a part of which place.
    pub copies: &'a Copies,
    /// See [`Pending`].
    pub pending: &'a Pending,
    /// The body is core's recorder, which writes the run's own store key.
    pub recorder: bool,
    /// The body is a graph's: a connection in it is wired, not evaluated.
    pub graph: bool,
    /// An expression whose value the target has written already. It stays
    /// typed, so that the target finds it.
    pub written: Option<&'a Expr>,
}

impl<'a> Calls<'a> {
    /// Bind calls in a value function, node, default or test using the
    /// body's copy analysis.
    pub(crate) fn of(
        instances: &'a Instances,
        operations: &'a Operations,
        copies: &'a Copies,
        pending: &'a Pending,
    ) -> Self {
        Self {
            instances,
            operations,
            copies,
            pending,
            recorder: false,
            graph: false,
            written: None,
        }
    }
}

/// Reads of a default, whose scope has no input (UNIT-7).
/// A test's locals are likewise ordinary values (TST-3).
struct Settled;

impl Reads for Settled {
    fn input(&self, _: LocalId) -> bool {
        false
    }

    fn checked(&self, _: LocalId) -> bool {
        false
    }

    fn plans_parts(&self) -> bool {
        true
    }
}

impl Pending {
    /// UNIT-7. Lower the default with its own locals and copy decisions.
    pub(crate) fn lower_default(
        &self,
        program: &Program,
        instances: &Instances,
        operations: &Operations,
        default: &DefaultValue<'_>,
        recursive: bool,
    ) -> (Body, Value) {
        let body = default.body();
        let copies = Copies::of(program, &body);
        let values = Values::settled(program, &body, instances, operations, &copies, self);
        // The default can be made for this call alone. Its indexes are forgotten before it
        // is dropped, as another expression can then have their addresses.
        let before = self.selectors.open();
        let value = if recursive {
            values.typed(default)
        } else {
            values.value(default)
        };
        self.selectors.close(before);
        (body, value)
    }
}

impl Values<'_> {
    /// UNIT-7. The value of `default`, which is that of the parameter or the field `of`,
    /// with its scope. The flag is true where `of` is being lowered already: the default
    /// then has no end, and its value stays typed.
    pub(super) fn scoped(
        &self,
        default: &DefaultValue<'_>,
        of: Expanding,
    ) -> (Value, Scoped, bool) {
        let program = self.program;
        let expanding = &self.calls.pending.expanding;
        let recursive = expanding.borrow().contains(&of);
        if !recursive {
            expanding.borrow_mut().push(of);
        }
        let (body, value) = self.calls.pending.lower_default(
            program,
            self.calls.instances,
            self.calls.operations,
            default,
            recursive,
        );
        if !recursive {
            expanding.borrow_mut().pop();
        }
        (value, Scoped::of(program, default, body, of), recursive)
    }

    /// UNIT-7, TYPE-5. The same for the default of the field `of`, which a target reads from
    /// its plan alone: the statements of a block in it are lowered too (CTRL-10). It says why
    /// the value stays typed, where no target can write it out.
    pub(super) fn field_scoped(
        &self,
        default: &DefaultValue<'_>,
        of: Expanding,
    ) -> (Value, Scoped, Option<Endless>) {
        let pending = self.calls.pending;
        let open = pending.open_fields.get();
        let count = if open == 0 {
            1
        } else {
            pending.field_defaults.get() + 1
        };
        pending.field_defaults.set(count);
        let endless = if pending.expanding.borrow().contains(&of) {
            Some(Endless::Itself)
        } else {
            (count > MOST_DEFAULTS).then_some(Endless::Count)
        };
        let body = default.body();
        // As in `lower_default`, its indexes are forgotten before it is dropped.
        let before = pending.selectors.open();
        pending.expanding.borrow_mut().push(of);
        pending.open_fields.set(open + 1);
        let value = self.aside(|| {
            let calls = (self.calls.instances, self.calls.operations, pending);
            super::standing_alone(self.program, calls, &body, Some(&default.ty), |lower| {
                let values = lower.values();
                if endless.is_some() {
                    values.typed(default)
                } else {
                    values.value(default)
                }
            })
        });
        pending.open_fields.set(open);
        pending.expanding.borrow_mut().pop();
        pending.selectors.close(before);
        let scope = Scoped::of(self.program, default, body, of);
        (value, scope, endless)
    }
}

impl<'a> Values<'a> {
    /// UNIT-7, TST-3. Use ordinary locals for a default or test. A default
    /// shares the caller's pending expansions to detect recursion (UNIT-8).
    pub(crate) fn settled(
        program: &'a Program,
        body: &'a Body,
        instances: &'a Instances,
        operations: &'a Operations,
        copies: &'a Copies,
        pending: &'a Pending,
    ) -> Self {
        Self {
            program,
            locals: &body.locals,
            reads: &Settled,
            shown: &[],
            selected_empty: false,
            calls: Calls::of(instances, operations, copies, pending),
        }
    }
}

/// `expr` of `body` as value code of its own, with the locals that it can read. Its calls
/// share no choice and no default with another expression.
pub(crate) fn isolated(
    lowered: &crate::Lowered,
    body: &Body,
    expr: &Expr,
) -> (Vec<crate::nodes::Local>, Value) {
    let pending = Pending::default();
    let calls = (&lowered.instances, &lowered.operations, &pending);
    let value = super::standing_alone(lowered.program, calls, body, None, |lower| {
        lower.values().value(expr)
    });
    (super::locals(lowered.program, body), value)
}

/// FN-3, EXPR-3. The statements of `body`, of a graph, as value code of its own, with the
/// locals that they can read and write. They share nothing with another statement.
pub(crate) fn isolated_statements(
    lowered: &crate::Lowered,
    body: &Body,
) -> (Vec<crate::nodes::Local>, super::Block) {
    let pending = Pending::default();
    let calls = (&lowered.instances, &lowered.operations, &pending);
    let block = super::standing_alone(lowered.program, calls, body, None, |lower| {
        lower.block(&body.statements)
    });
    (super::locals(lowered.program, body), block)
}

/// TYPE-10: where `parameter` is an unsized list, or a nullable of one
/// (GEN-5d, TYPE-14), and `argument` a fixed-size one, the list of its
/// entries that the parameter takes. A generic native declaration can name
/// its type parameter in `parameter`; the argument has its concrete element.
pub fn entries_list(parameter: &Type, argument: &Type) -> Option<Type> {
    // GEN-5d: keep the null when both sides are nullable. Only the
    // payload of a present list supplies entries (TYPE-10).
    if let (Type::Nullable(target), Type::Nullable(source)) = (parameter, argument) {
        return entries_list(target, source).map(|list| Type::Nullable(Box::new(list)));
    }
    match (unwidened(parameter), argument) {
        (
            Type::List { size: None, .. },
            Type::List {
                element,
                size: Some(_),
            },
        ) => Some(Type::List {
            element: element.clone(),
            size: None,
        }),
        _ => None,
    }
}

/// Whether `value`, given to a `const` parameter, is evaluated as a constant
/// is, with each `bytes` in one block (TYPE-24, condition 5; FN-1).
fn constant_argument(program: &Program, value: &Expr) -> bool {
    constant_with_bytes(program, value) && reads_no_parameter(value)
}

/// EXPR-2, FN-15. True where evaluating `value` can change what another
/// argument reads: it runs statements, or a call in it has a `var` parameter.
/// A function written in place has none (FN-14). [`Value::changes`] also
/// supposes a write where no declaration is named.
fn changes_another(program: &Program, value: &Expr) -> bool {
    let mut assigns = false;
    value.walk(&mut |part| {
        let ExprKind::Call { callee, .. } = &part.kind else {
            return;
        };
        let declared = callee
            .declaration()
            .and_then(|(module, declaration)| program.modules[module].details.get(declaration));
        if let Some(Detail::Callable(signature)) = declared {
            assigns |= signature.parameters.iter().any(|parameter| parameter.var);
        }
    });
    assigns || changes(value)
}

/// True where `value` reads the local `local` anywhere inside it.
fn reads_local(value: &Expr, local: usize) -> bool {
    let mut found = false;
    value.walk(&mut |expression| {
        found |= expression.local_read() == Some(local);
    });
    found
}

/// The signature a call binds its arguments to, with what maps them to it.
struct Binding<'a> {
    signature: &'a Signature,
    /// The declared signature with the call's generic arguments in place,
    /// where it is not `signature` (TYPE-8).
    specialized: Option<Signature>,
    instance: Option<&'a crate::instances::Instance>,
    pack: Option<&'a NativePack>,
    /// How many of the arguments the call writes. Captures follow them
    /// (FN-14), and are given as the caller holds them.
    explicit: usize,
}

impl Binding<'_> {
    /// The parameter that `argument` is for.
    fn parameter(&self, argument: &Written) -> Option<usize> {
        let slot = match (self.pack, self.instance) {
            (Some(pack), _) => pack.parameter(argument),
            (None, Some(instance)) => instance.parameter(argument),
            (None, None) => argument.parameter.filter(|_| argument.pack.is_none()),
        };
        slot.filter(|&slot| slot < self.signature.parameters.len())
    }

    /// The declaration's parameter, which owns the default of `slot`.
    fn declared(&self, slot: usize) -> usize {
        match (self.pack, self.instance) {
            (Some(pack), _) => pack.original_parameter(slot),
            (None, Some(instance)) => instance.original_parameter(slot),
            (None, None) => slot,
        }
    }

    /// The type that what is given to `slot` must fit. An entry of a native
    /// pack is given as it is.
    fn fits(&self, slot: usize) -> Option<Type> {
        let parameter = match (self.pack, &self.specialized) {
            (Some(_), specialized) => {
                let declared = &specialized.as_ref()?.parameters[self.declared(slot)];
                if declared.pack.is_some() {
                    return None;
                }
                declared
            }
            (None, Some(specialized)) => &specialized.parameters[slot],
            (None, None) => &self.signature.parameters[slot],
        };
        Some(parameter.ty.clone())
    }
}

impl Values<'_> {
    /// An ordinary call with its arguments bound (EXPR-2, FN-15, UNIT-8).
    pub(super) fn call(&self, whole: &Expr, callee: &Callee, arguments: &[Written]) -> Call {
        let program = self.program;
        let pending = self.calls.pending;
        // The first call lowered takes both: those inside it look their
        // instances up and read their arguments in turn.
        let selected = pending.selected.take();
        let updating = pending.updating.take();
        let mut call = Call {
            site: crate::wire::binary_symbol(program, whole).unwrap_or(whole.at),
            target: Target::of(self.calls.operations, callee),
            symbol: whole
                .kind
                .binary()
                .map(|(operator, _, _)| operator.symbol()),
            declaration: callee.declaration(),
            generics: callee.generics().to_vec(),
            tests: callee.test_candidates(),
            instance: Instance::Single,
            arguments: Vec::new(),
            order: Vec::new(),
            assigns: false,
            gives: false,
            changing: false,
            exits: false,
            stop: None,
        };
        // CTRL-10: what an unbound call keeps of the arguments it drops.
        let leaves = || {
            let mut dropped = runtime_arguments(arguments);
            dropped.any(|(_, argument)| returning(Some(&argument.value)))
        };
        match &call.target {
            Err(_) => call.exits = leaves(),
            Ok(Target::Anonymous(function)) => {
                if !function.template.value {
                    call.exits = leaves();
                } else {
                    let signature = anonymous_signature(function);
                    let bound = anonymous_arguments(self.locals, function, arguments);
                    if bound.is_none() {
                        call.stop = Some((0, function.at, Stop::Capture));
                    }
                    let bound = bound.as_deref().unwrap_or(arguments);
                    let binding = Binding {
                        signature: &signature,
                        specialized: None,
                        instance: None,
                        pack: None,
                        explicit: arguments.len(),
                    };
                    self.bind(&mut call, whole, callee, bound, &binding, updating);
                }
            }
            Ok(Target::Operation(_) | Target::Function(..)) => {
                let (module, declaration) = call.declaration.expect("a resolved callee");
                let Some(Detail::Callable(declared)) =
                    program.modules[module].details.get(declaration)
                else {
                    call.target = Err(Open::Unread);
                    call.exits = leaves();
                    return call;
                };
                let instances = self.calls.instances;
                let mut instance = None;
                if instances.instanced_call(program, callee) {
                    let found = match selected {
                        Some(position) => Some(position),
                        None => instances.position(program, callee, arguments),
                    };
                    instance = found.and_then(|position| instances.at(position));
                    let Some(position) = found.filter(|_| instance.is_some()) else {
                        let limit = instances.callable_limit(program, callee, arguments);
                        call.instance = Instance::Missing(limit);
                        call.exits = leaves();
                        return call;
                    };
                    call.instance = Instance::Made(position);
                }
                let pack = NativePack::of(program, callee, arguments);
                let generic = instance.is_none()
                    && !declared.generics.is_empty()
                    && !call.generics.is_empty();
                let specialized = (generic || pack.is_some()).then(|| {
                    let map: Vec<_> = declared
                        .generics
                        .iter()
                        .map(|generic| generic.at)
                        .zip(&call.generics)
                        .collect();
                    let mut specialized = declared.clone();
                    if generic {
                        for parameter in &mut specialized.parameters {
                            parameter.ty = hgl_analyser::substitute_within(&parameter.ty, &map);
                        }
                    }
                    specialized
                });
                let binding = Binding {
                    signature: match (&pack, instance) {
                        (Some(pack), _) => &pack.signature,
                        (None, Some(instance)) => &instance.signature,
                        (None, None) => declared,
                    },
                    specialized,
                    instance,
                    pack: pack.as_ref(),
                    explicit: arguments.len(),
                };
                self.bind(&mut call, whole, callee, arguments, &binding, updating);
            }
        }
        call
    }

    /// Gives `call` the arguments written and then those left out.
    fn bind(
        &self,
        call: &mut Call,
        whole: &Expr,
        callee: &Callee,
        arguments: &[Written],
        binding: &Binding,
        updating: bool,
    ) {
        let signature = binding.signature;
        call.assigns = signature.parameters.iter().any(|parameter| parameter.var);
        call.gives = signature.result.is_some();
        // EXPR-2: a static callable is written, though nothing is evaluated.
        call.changing =
            (arguments.iter()).any(|argument| changes_another(self.program, &argument.value));
        self.written(call, callee, arguments, binding);
        if updating && let Some(first) = call.arguments.first_mut() {
            first.last =
                !first.pass.assigns() && !matches!(first.pass, Pass::Endpoint(lent) if lent.native);
        }
        self.left_out(call, whole.at, callee, binding);
        let candidate = call.declaration.is_some_and(|(module, declaration)| {
            matches!(
                self.program.modules[module].declarations[declaration].kind,
                DeclarationKind::NativeCandidate(..)
            )
        });
        let given = |(slot, _)| {
            let mut given = call.arguments.iter();
            given.rposition(|argument| argument.parameter == slot)
        };
        call.order = provider_order(signature, candidate)
            .filter_map(given)
            .collect();
    }

    /// The arguments that the call writes, in the order written.
    fn written(&self, call: &mut Call, callee: &Callee, arguments: &[Written], binding: &Binding) {
        let (program, locals) = (self.program, self.locals);
        let signature = binding.signature;
        let native = call.declaration.is_some_and(|(module, declaration)| {
            matches!(
                program.modules[module].declarations[declaration].kind,
                DeclarationKind::NativeFunction(_) | DeclarationKind::NativeCandidate(..)
            )
        });
        let store_key = program
            .store_key_argument(callee, arguments)
            .filter(|_| !self.calls.recorder);
        // FN-15: the locals whose places the call may change. An argument
        // read from one of them is a copy.
        let given: Vec<usize> = if call.assigns {
            runtime_arguments(arguments)
                .filter(|(_, argument)| {
                    let slot = binding.parameter(argument);
                    slot.is_some_and(|slot| signature.parameters[slot].var)
                })
                .filter_map(|(_, argument)| place_of(locals, &argument.value))
                .collect()
        } else {
            Vec::new()
        };
        for (index, argument) in runtime_arguments(arguments) {
            let expr = &argument.value;
            let Some(slot) = binding.parameter(argument) else {
                call.stop
                    .get_or_insert((call.arguments.len(), expr.at, Stop::Unplaced));
                call.exits |= returning(Some(expr));
                continue;
            };
            let parameter = &signature.parameters[slot];
            let key = store_key.is_some_and(|key| std::ptr::eq(key, expr));
            let mut held = expr.ty.clone();
            let pass = if let Type::Endpoint(payload) = &parameter.ty {
                if !native {
                    held = (**payload).clone();
                }
                Pass::Endpoint(Lent {
                    native,
                    writes: parameter.var,
                    of: Endpoint::of(expr),
                })
            } else if parameter.var {
                let root = place_of(locals, expr);
                let shares = |root| given.iter().filter(|&&given| given == root).count() > 1;
                if root.is_some_and(shares) {
                    Pass::CopyBack
                } else {
                    Pass::Place {
                        indexed: call.changing
                            || expr.has_nullable_receiver()
                            || self.reads.indexed_may_fail(expr),
                        beside: root.is_some_and(|root| {
                            runtime_arguments(arguments).any(|(_, other)| {
                                !std::ptr::eq(other, argument) && reads_local(&other.value, root)
                            })
                        }),
                    }
                }
            } else if let Some(list) = entries_list(&parameter.ty, &expr.ty) {
                held = list;
                Pass::Entries
            } else if !given.is_empty()
                && (self.calls.copies.places(program, locals, expr).iter())
                    .any(|place| given.contains(place))
            {
                // A generic native has no instance: its own signature says
                // `V`, and what the call fits says the type of this call.
                held = (binding.fits(slot)).unwrap_or_else(|| parameter.ty.clone());
                Pass::Copy
            } else if parameter.constant && constant_argument(program, expr) {
                Pass::Constant
            } else if self.reads.refers(program, locals, expr) {
                Pass::Refer
            } else {
                Pass::Value
            };
            // A place, a captured endpoint and a graph's connection are not
            // read as values.
            let captured = matches!(pass, Pass::Endpoint(lent) if !lent.native);
            let typed = pass.assigns() || captured || (self.calls.graph && expr.is_connection());
            let mut value = if typed {
                self.typed(expr)
            } else {
                self.value(expr)
            };
            // ERR-14: a capture passes the selector and reads no payload.
            value.fails &= !captured;
            if matches!(pass, Pass::Place { .. }) && self.reads.plans_parts() {
                value.part = self.place_inside(expr).map(Box::new);
            }
            call.arguments.push(Argument {
                parameter: slot,
                value,
                literal: crate::simple::fitted_literal(expr),
                pass,
                source: Source::Written,
                held,
                fits: (index < binding.explicit)
                    .then(|| binding.fits(slot))
                    .flatten(),
                last: false,
                key,
            });
        }
    }

    /// The arguments of the parameters that the call leaves out (UNIT-8).
    fn left_out(&self, call: &mut Call, at: Location, callee: &Callee, binding: &Binding) {
        let program = self.program;
        let written = call.arguments.len();
        for (slot, parameter) in binding.signature.parameters.iter().enumerate() {
            if matches!(parameter.ty, Type::Function(_))
                || (call.arguments[..written].iter()).any(|argument| argument.parameter == slot)
            {
                continue;
            }
            let mut stop = |stop: Stop, at| {
                call.stop.get_or_insert((call.arguments.len(), at, stop));
            };
            if parameter.pack.is_some() {
                stop(Stop::Pack, at);
                continue;
            }
            let declared = binding.declared(slot);
            let argument = |value, literal, pass, source, held, fits| Argument {
                parameter: slot,
                value,
                literal,
                pass,
                source,
                held,
                fits,
                last: false,
                key: false,
            };
            let bound = match left_out(program, callee, declared, parameter) {
                Some(LeftOut::Default(default)) => {
                    let (module, declaration) = call.declaration.expect("a named default");
                    let of = (module, declaration, declared);
                    let (value, scope, recursive) = self.scoped(&default, of);
                    if recursive {
                        stop(Stop::Recursive, default.at);
                    }
                    // EXPR-5, TYPE-14, UNIT-8: null takes the selected
                    // nullable parameter's type. Its generic source type
                    // need not be concrete here.
                    let mut held = if matches!(default.kind, ExprKind::Literal(Literal::Null))
                        && matches!(parameter.ty, Type::Nullable(_))
                    {
                        parameter.ty.clone()
                    } else {
                        default.ty.clone()
                    };
                    // UNIT-8, TYPE-10: a nullable fixed default supplies
                    // entries under the same conditions as a written argument.
                    let pass = if let Some(list) = entries_list(&parameter.ty, &held) {
                        held = list;
                        Pass::Entries
                    } else if parameter.constant && constant_argument(program, &default) {
                        Pass::Constant
                    } else {
                        Pass::Value
                    };
                    let source = Source::Default(Box::new(scope));
                    argument(
                        value,
                        crate::simple::fitted_literal(&default),
                        pass,
                        source,
                        held,
                        binding.fits(slot),
                    )
                }
                // UNIT-8: "A parameter whose type is written `T?` needs no
                // default to be omitted: it is taken to have a default of
                // `null`".
                Some(LeftOut::Null) => {
                    let value = Value::null(at, parameter.ty.clone());
                    let held = parameter.ty.clone();
                    argument(
                        value,
                        Some(crate::simple::Simple::Null),
                        Pass::Value,
                        Source::Null,
                        held,
                        None,
                    )
                }
                None => {
                    stop(Stop::Missing(parameter.name.clone()), at);
                    continue;
                }
            };
            call.arguments.push(bound);
        }
    }
}
