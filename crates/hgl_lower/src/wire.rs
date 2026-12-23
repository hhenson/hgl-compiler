//! Graph expressions in lowering (FN-3, EXPR-2). A run is flat: only
//! operands name earlier steps. Its names are local to that run, including
//! when a selection starts a separate run in each of its children.

mod anonymous;
mod calls;
mod capture;
mod children;
mod comprehension;
mod inputs;
mod lifting;
mod mapping;
pub mod readers;
mod reads;

pub use calls::unwritten_interface;
pub use capture::{Capture, CaptureInput, CaptureSource};
pub use children::{Follow, Parts, Replacement, SavedParents, Selector};
pub use lifting::{Admits, Lifted, lifted};
pub use mapping::{Binding, KeyedMap, MapInput, MapSource, Parent, Reduction};
pub use reads::{Read, ReadKind, null_test, watches_failure};

pub use anonymous::{anonymous_arguments, anonymous_signature};
pub(crate) use calls::default_operand;
pub use inputs::{Reading, reader_inner, reader_operand};

use std::borrow::Cow;

use crate::reasons::{self, Reason, SELECTION};
use crate::selection::{self, Output, Site, Step};
use hgl_analyser::hir::{
    Argument, Callee, DefaultExpr, Expr, ExprKind, LocalId, ReceivingForm, Stmt,
};
use hgl_analyser::{LocalKind, Program, Role, Type};
use hgl_diagnostics::Location;

/// One step gives this connection and one later operand takes it.
/// Its number is the step's position in this run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Temp(pub u32);

/// Something available before the step. Only value code and forms
/// awaiting their move to lowering retain expressions.
#[derive(Debug, Clone)]
pub enum Operand {
    /// The current binding, including a rebound variable (CTRL-14).
    #[non_exhaustive]
    Local {
        /// A local in the enclosing body.
        local: LocalId,
    },
    /// The connection a previous step made.
    #[non_exhaustive]
    Temp {
        /// Its single-use name.
        name: Temp,
    },
    /// A child or harness input already supplied by its caller.
    #[non_exhaustive]
    Input {
        /// Position among supplied arguments followed by supplied defaults.
        index: usize,
    },
    /// Ordinary code evaluated during composition (FN-3, FN-9).
    #[non_exhaustive]
    Value {
        /// The expression in the caller's scope.
        value: Box<Expr>,
    },
    /// A default is evaluated in its own enclosing scope (UNIT-7).
    #[non_exhaustive]
    Default {
        /// Parameter before pack expansion.
        parameter: usize,
        /// The checked default with this call's generic arguments in place (GEN-2).
        value: Box<DefaultExpr>,
    },
    /// An omitted nullable ordinary parameter (UNIT-8).
    #[non_exhaustive]
    Null {},
    /// An ordinary conditional or a block with statements awaiting the graph walk.
    #[non_exhaustive]
    Hir {
        /// Its analysed form.
        value: Box<Expr>,
    },
}

/// What a graph declaration introduces (EXPR-15, ERR-7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Declaration {
    /// A local whose connection has the declared type.
    Local(LocalKind),
    /// A boundary declared directly by a capture initializer.
    Capture,
}

/// A connection made or named in a graph.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Wire {
    /// The source of this step.
    pub at: Location,
    /// What to wire.
    pub what: Wired,
    /// None for a call standing alone.
    pub gives: Option<Output>,
    /// EXPR-2: hold the arguments in evaluation order before calling.
    pub sequenced: bool,
    /// EXPR-15, CTRL-14: a declaration introduces storage, an assignment reuses it.
    pub declares: Option<Declaration>,
    /// EXPR-3, CTRL-14: the whole assignment that this producer completes.
    /// Its location survives lowering even when the producer has its own.
    pub(crate) assignment: Option<Location>,
    /// FN-7: a call standing alone can give a result that is ignored.
    pub discarded: bool,
}

/// The operation of a wire, independent of a target.
#[derive(Debug, Clone)]
pub enum Wired {
    /// A value helper over temporal inputs (FN-6, FN-11).
    #[non_exhaustive]
    Lifted {
        /// The call, admission policy and ordinary evaluation body.
        lifted: Box<Lifted>,
    },
    /// A connection selected from another connection (EXPR-7, TIME-9).
    #[non_exhaustive]
    Child {
        /// The parent's type before selection (TYPE-9).
        parent: Type,
        /// The parent connection.
        of: Result<Operand, Unwritten>,
        /// How the child is selected.
        by: Box<Selector>,
    },
    /// A structural connection assembled from its parts (EXPR-9, EXPR-15).
    #[non_exhaustive]
    Made {
        /// The resulting aggregate type.
        ty: Type,
        /// Entries or a replacement in a previous aggregate.
        parts: Box<Parts>,
    },
    /// A read with its own node (ERR-4, ERR-12, ERR-15).
    #[non_exhaustive]
    Read {
        /// The physical connection or the refusal at this input.
        of: Result<Operand, Unwritten>,
        /// Operations on its payload, in order.
        reads: Vec<Read>,
        /// OPS-2: the other connection for a nullable comparison.
        other: Option<Result<Operand, Unwritten>>,
    },
    /// A temporal error boundary (ERR-7).
    #[non_exhaustive]
    Capture {
        /// Inputs and the graph inside the boundary.
        capture: Box<Capture>,
    },
    /// One of the boundary's two connections (ERR-7).
    #[non_exhaustive]
    Captured {
        /// The error boundary.
        capture: Operand,
        /// True for the error connection, false for the value.
        error: bool,
    },
    /// Bind, rebind or return an existing connection.
    #[non_exhaustive]
    Alias {
        /// The existing connection or the refusal at its source.
        of: Result<Operand, Unwritten>,
    },
    /// A temporal function, candidate or anonymous graph (GEN-5, FN-17).
    #[non_exhaustive]
    Call {
        /// The resolved call.
        call: Box<Call>,
    },
    /// What the channel call of the graph's adaptor sends, given beside the
    /// temporal child in which the call stands (SVC-25, SVC-40). It gives
    /// nothing.
    #[non_exhaustive]
    Send {
        /// The channel: its module and its declaration there.
        channel: (usize, usize),
        /// What is sent.
        of: Result<Operand, Unwritten>,
    },
    /// An ordinary value offered as a connection (FN-3).
    #[non_exhaustive]
    Constant {
        /// The value at composition.
        value: Operand,
        /// The connection's type.
        ty: Type,
    },
    /// An omitted temporal input that never ticks (UNIT-8).
    #[non_exhaustive]
    Silent {
        /// The parameter's type.
        ty: Type,
    },
    /// The same publications seen as nullable or as a signal (TYPE-14, TYPE-12).
    #[non_exhaustive]
    View {
        /// The producer or its refusal, checked after the view itself.
        of: Result<Operand, Unwritten>,
        /// The type through which it is observed.
        ty: Type,
    },
}

/// A temporal call with its runtime inputs settled.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Call {
    /// The selected declaration or anonymous graph, including reference mode (FN-16).
    pub callee: Callee,
    /// The concrete position in Instances (GEN-2).
    pub instance: Option<usize>,
    /// Runtime inputs in parameter order.
    pub inputs: Vec<Input>,
    /// ERR-12, ERR-15: the variant of a node with contextual input reads.
    pub variant: Option<usize>,
    /// ERR-15: reads the producer performs before publication.
    pub publishes: Vec<Read>,
    /// SVC-3: the `path` a call of a service writes, a compile-time
    /// constant. It says which instance the call names
    /// ([`Services::called`](crate::services::Services::called)).
    pub path: Option<Box<Expr>>,
    /// SVC-16: the form in which a channel call receives, where it is written
    /// in one: `burst(wire(x))`, `conflate(wire(x))`.
    pub received: Option<Box<Receiving>>,
}

/// How a channel call receives its arrivals (SVC-16).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Receiving {
    /// The form.
    pub form: ReceivingForm,
    /// The `max_burst` of a `burst`: value code that may read the adaptor's
    /// options. Without one a cycle takes all that is pending.
    pub max_burst: Option<Expr>,
}

impl Call {
    /// EXPR-2: written arguments first, then defaults in parameter order.
    /// Each index addresses the corresponding slot of the runtime call.
    pub fn evaluation_order(&self) -> Vec<(usize, &Input)> {
        let mut order: Vec<_> = self.inputs.iter().enumerate().collect();
        // Stable sorting keeps the omitted inputs in declaration order.
        order.sort_by_key(|(_, input)| input.written.unwrap_or(usize::MAX));
        order
    }
}

/// What supplies one runtime parameter.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Input {
    /// Position in the expanded signature.
    pub parameter: usize,
    /// The connection or ordinary value taken, or its refusal. The target
    /// visits this result in written order only if it can wire the callee.
    pub from: Result<Operand, Unwritten>,
    /// ERR-12, ERR-15: reads the consumer makes of this physical input.
    pub reads: Vec<Read>,
    /// Source position, absent for defaults (EXPR-2).
    pub written: Option<usize>,
    /// The ordinary type to hold for a const parameter (EXPR-2).
    pub constant: Option<(Type, Location)>,
    /// TYPE-10: a fixed list passed to an unsized ordinary parameter gives its entries.
    pub entries: Option<(Type, Location)>,
}

/// Ordered steps of one expression and the connection they leave.
#[derive(Debug, Clone)]
pub struct Run {
    /// Producers precede their consumers.
    pub steps: Vec<Step>,
    /// The last use in the run.
    pub result: Operand,
}

/// A statement of a graph during the transition from the HIR walk.
#[derive(Debug)]
pub enum Statement {
    /// Reserve a local until its first assignment on each path (CTRL-14).
    Reserve(LocalId),
    /// A run ending in a binding, return or standalone call.
    Steps(Vec<Step>),
}

/// A refusal with any detail needed to identify the call.
#[derive(Debug, Clone)]
pub struct Unwritten {
    /// Where the failure arose.
    pub at: Location,
    /// The catalogued form.
    pub reason: &'static Reason,
    /// The missing parameter (UNIT-8) or a guarded operator (OPS-5).
    pub parameter: Option<String>,
    /// A specialization whose limit the target can report (FN-17).
    pub instance: Option<Box<(Callee, Vec<Argument>)>>,
}

impl Unwritten {
    fn new(at: Location, reason: &'static Reason) -> Self {
        Self {
            at,
            reason,
            parameter: None,
            instance: None,
        }
    }
}

/// Input positions the enclosing run has already evaluated (CEVAL-1, CRUN-8).
#[derive(Default)]
pub struct Held<'a> {
    /// Written argument positions.
    pub given: &'a [usize],
    /// Declaration parameter positions.
    pub defaults: &'a [usize],
    /// Arguments that still need their consumer's read (ERR-12).
    pub raw: &'a [usize],
}

/// A connection used without any further conversion.
pub fn value(site: &Site, expr: &Expr) -> Result<Run, Unwritten> {
    let mut builder = Builder::new(site);
    let run = builder.port(expr).map(|result| Run {
        steps: builder.steps,
        result,
    });
    crate::check::debug_run(&run, site, 0);
    run
}

/// A value or connection taken as a connection of the requested type (FN-3).
pub fn connection(site: &Site, expr: &Expr, ty: &Type) -> Result<Run, Unwritten> {
    let mut builder = Builder::new(site);
    let run = builder.connection(expr, ty).map(|result| Run {
        steps: builder.steps,
        result,
    });
    crate::check::debug_run(&run, site, 0);
    run
}

/// A call made by a harness or by a child with inputs held already.
pub fn held_call(site: &Site, expr: &Expr, held: Held) -> Result<Run, Unwritten> {
    let mut builder = Builder::new(site);
    let inputs = held.given.len() + held.defaults.len();
    let result = if let Some(result) = builder.mapping(expr, &held) {
        result
    } else {
        builder.call(expr, held)
    };
    let run = result.map(|result| Run {
        steps: builder.steps,
        result,
    });
    crate::check::debug_run(&run, site, inputs);
    run
}

/// CTRL-14, EXPR-15, FN-7: lower a binding, assignment, composition return
/// or call statement. Returns inside an ordinary expression belong to it.
pub fn statement(site: &Site, stmt: &Stmt, in_value: bool) -> Result<Option<Statement>, Unwritten> {
    let lowered = lower_statement(site, stmt, in_value);
    crate::check::debug_statement(&lowered, site);
    lowered
}

fn lower_statement(
    site: &Site,
    stmt: &Stmt,
    in_value: bool,
) -> Result<Option<Statement>, Unwritten> {
    let mut builder = Builder::new(site);
    let mut declares = None;
    let mut discarded = false;
    let (at, source, gives) = match stmt {
        Stmt::Declare { local, value } if (site.is_connection)(*local) => {
            let Some(value) = value else {
                return Ok(Some(Statement::Reserve(*local)));
            };
            let declared = &site.locals[*local];
            // ERR-7: decide before an empty block is stripped from its tail.
            declares = Some(if matches!(value.kind, ExprKind::Capture(_)) {
                Declaration::Capture
            } else {
                Declaration::Local(declared.kind)
            });
            (
                declared.at,
                builder.connection(value, &declared.ty)?,
                Some(Output::Var(*local)),
            )
        }
        Stmt::Assign {
            local, value, at, ..
        } if (site.is_connection)(*local) => (
            *at,
            builder.connection(value, &site.locals[*local].ty)?,
            Some(Output::Var(*local)),
        ),
        Stmt::AssignPlace {
            place,
            operator,
            value,
            at,
        } => {
            let (ExprKind::Local(local) | ExprKind::Narrowed(local)) = place.place_root().kind
            else {
                return Ok(None);
            };
            if !(site.is_connection)(local) {
                return Ok(None);
            }
            (
                *at,
                builder.rebound_place(place, operator.is_some(), value, *at),
                Some(Output::Var(local)),
            )
        }
        Stmt::Return {
            value: Some(value),
            at,
        } if !in_value => {
            let result = site
                .result
                .ok_or_else(|| Unwritten::new(*at, &reasons::WIRE_RETURN))?;
            (
                *at,
                builder.connection(value, result)?,
                Some(Output::Returned(result.clone())),
            )
        }
        // SVC-25: what a channel call sends from outside its child
        // (`crate::services::AdaptorBody`). Analysis leaves no other.
        Stmt::Output {
            interface,
            value,
            at,
        } => {
            let ty = match value.widened {
                true => Type::Nullable(Box::new(value.ty.clone())),
                false => value.ty.clone(),
            };
            let of = builder.connection(value, &ty);
            builder.steps.push(Step::Wire(Wire {
                at: *at,
                what: Wired::Send {
                    channel: *interface,
                    of,
                },
                gives: None,
                sequenced: false,
                declares: None,
                assignment: None,
                discarded: false,
            }));
            return Ok(Some(Statement::Steps(builder.steps)));
        }
        Stmt::Expr(value) => {
            let called = match &value.kind {
                // SVC-16: a call of a channel in a receiving form.
                ExprKind::Receive { call, .. } => call,
                _ => value,
            };
            let ExprKind::Call { callee, .. } = &called.kind else {
                return Ok(None);
            };
            if !value.is_lifted() && !temporal(site.program, callee) {
                return Ok(None);
            }
            discarded = callee.has_result(site.program) == Some(true);
            (value.at, builder.port(value)?, None)
        }
        Stmt::Inject { at, .. } => return Err(Unwritten::new(*at, &reasons::WIRE_INJECT)),
        _ => return Ok(None),
    };
    let assignment = match stmt {
        // UNIT-12: a hoisted switch declaration is initialized by a
        // synthetic assignment at the declaration site. It still defines
        // the initial binding, which the analysis saw before hoisting.
        Stmt::Assign { at, local, .. } if *at != site.locals[*local].at => Some(*at),
        _ => None,
    };
    // Give the last producer its destination directly. A bare local or
    // a selection with other outputs needs an alias for this use.
    if let Operand::Temp { name } = source
        && let Step::Wire(wire) = &mut builder.steps[name.0 as usize]
    {
        wire.gives = gives;
        wire.declares = declares;
        wire.assignment = assignment;
        wire.discarded = discarded;
    } else {
        builder.steps.push(Step::Wire(Wire {
            at,
            what: Wired::Alias { of: Ok(source) },
            gives,
            sequenced: false,
            declares,
            assignment,
            discarded,
        }));
    }
    Ok(Some(Statement::Steps(builder.steps)))
}

fn temporal(program: &Program, callee: &Callee) -> bool {
    matches!(callee, Callee::Anonymous(function) if !function.template.value)
        || callee.declaration().is_some_and(|(module, declaration)| {
            program.modules[module].declarations[declaration]
                .kind
                .role()
                == Some(Role::Temporal)
        })
}

struct Builder<'a, 'p> {
    site: &'a Site<'p>,
    // EXPR-2: a run can bind additional locals between arguments.
    bound: Cow<'p, [LocalId]>,
    steps: Vec<Step>,
    // GEN-21e.3: the compound left operand's members, leaf to root.
    save_parents: Vec<Location>,
}

impl<'a, 'p> Builder<'a, 'p> {
    fn new(site: &'a Site<'p>) -> Self {
        Self {
            site,
            bound: Cow::Borrowed(site.bound),
            steps: Vec::new(),
            save_parents: Vec::new(),
        }
    }

    fn next(&self) -> Temp {
        Temp(u32::try_from(self.steps.len()).expect("graph run fits in a source file"))
    }

    fn push(&mut self, at: Location, what: Wired, ty: &Type, sequenced: bool) -> Operand {
        let name = self.next();
        self.steps.push(Step::Wire(Wire {
            at,
            what,
            gives: Some(Output::Value {
                name,
                ty: ty.clone(),
            }),
            sequenced,
            declares: None,
            assignment: None,
            discarded: false,
        }));
        Operand::Temp { name }
    }

    // EXPR-15: preserve the initializer's refusal until its use, so the
    // declaration still reaches the target for a separate type check.
    fn refused(&mut self, value: &Expr, error: Unwritten) -> Operand {
        self.push(value.at, Wired::Alias { of: Err(error) }, &value.ty, false)
    }

    fn connection(&mut self, expr: &Expr, ty: &Type) -> Result<Operand, Unwritten> {
        // TYPE-14: a `T` taken where a `T?` is, which the analyser records.
        // A caller that asks for the `T` itself (a keyed map's key set) takes
        // it as it is.
        if expr.widened
            && let Type::Nullable(payload) = ty
        {
            // FN-3, TYPE-9: an ordinary value given to an `atomic<V>?` is the
            // constant of an `atomic<V>`, not of a structural V.
            let taken = match &**payload {
                Type::Atomic(_) => payload,
                _ => &expr.ty,
            };
            let of = self.connection_value(expr, taken);
            // CTRL-5, TYPE-14: a refused selection has no result to widen.
            // Keep capture refusals deferred until the target checks the view.
            if let Err(error) = &of
                && SELECTION.contains(&error.reason)
            {
                return of;
            }
            return Ok(self.push(expr.at, Wired::View { of, ty: ty.clone() }, ty, false));
        }
        self.connection_value(expr, ty)
    }

    /// [`Builder::connection`] of the value itself, with no widening.
    fn connection_value(&mut self, expr: &Expr, ty: &Type) -> Result<Operand, Unwritten> {
        // CTRL-15: a child can take a loop key as a connection.
        if expr.is_connection()
            || matches!(expr.kind, ExprKind::Local(local) | ExprKind::Narrowed(local) if (self.site.is_connection)(local))
        {
            return self.port(expr);
        }
        let value = Operand::Value {
            value: Box::new(expr.clone()),
        };
        Ok(self.push(
            expr.at,
            Wired::Constant {
                value,
                ty: ty.clone(),
            },
            ty,
            false,
        ))
    }

    fn port(&mut self, expr: &Expr) -> Result<Operand, Unwritten> {
        // EXPR-2: a refused operand can remain beside successful siblings.
        // Discard its partial producers and bindings along with its result.
        let start = self.steps.len();
        let bound = self.bound.len();
        let result = self.lower_port(expr);
        if result.is_err() {
            self.steps.truncate(start);
            if self.bound.len() > bound {
                self.bound.to_mut().truncate(bound);
            }
        }
        result
    }

    fn lower_port(&mut self, expr: &Expr) -> Result<Operand, Unwritten> {
        let site = self.site;
        if !expr.is_lifted()
            && let Some(result) = self.mapping(expr, &Held::default())
        {
            return result;
        }
        match &expr.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) if (site.is_connection)(*local) => {
                // ERR-12: a refined local still holds its declared connection.
                let declared = &site.locals[*local].ty;
                if expr.is_narrowed() {
                    return Ok(self.refined(expr, *local, declared));
                }
                Ok(Operand::Local { local: *local })
            }
            ExprKind::Call { .. } if expr.is_lifted() => {
                self.lift(expr, &[], &[], Some(&expr.ty), None)
            }
            ExprKind::Field { .. } | ExprKind::Index { .. } => self
                .child(expr)
                .ok_or_else(|| Unwritten::new(expr.at, &reasons::WIRE_CHILD)),
            ExprKind::ListComprehension {
                composition: true,
                names,
                sequence,
                entry,
                ..
            } => Ok(self.comprehension(expr, names, sequence, entry)),
            ExprKind::Sequence(entries) => self
                .list(expr, entries)
                .ok_or_else(|| Unwritten::new(expr.at, &reasons::WIRE_SEQUENCE)),
            ExprKind::Capture(call) => self.capture(expr, call),
            ExprKind::Captured { capture, error } => {
                let capture = match capture.kind {
                    ExprKind::Local(id) | ExprKind::Narrowed(id) if (site.is_connection)(id) => {
                        Operand::Local { local: id }
                    }
                    ExprKind::Capture(_) => self.port(capture)?,
                    _ => return Err(Unwritten::new(capture.at, &reasons::CAPTURE_READ)),
                };
                Ok(self.push(
                    expr.at,
                    Wired::Captured {
                        capture,
                        error: *error,
                    },
                    &expr.ty,
                    false,
                ))
            }
            ExprKind::Block {
                statements,
                value: Some(tail),
            } if statements.is_empty() => self.connection(tail, &expr.ty),
            ExprKind::Call { callee, .. } if temporal(site.program, callee) => {
                self.call(expr, Held::default())
            }
            ExprKind::Receive {
                form,
                max_burst,
                call,
            } => {
                let received = Receiving {
                    form: *form,
                    max_burst: max_burst.as_deref().cloned(),
                };
                self.receive(expr, received, call)
            }
            _ => {
                if let Some(read) = self.read(expr) {
                    return read;
                }
                let name = self.next();
                if let Some(selection) = selection::named_value(site, &self.bound, expr, name) {
                    self.steps.push(Step::Selection(
                        selection.map_err(|e| Unwritten::new(e.at, e.reason))?,
                    ));
                    return Ok(Operand::Temp { name });
                }
                // CTRL-1, CTRL-10: only these two forms await the graph walk.
                let reason = match &expr.kind {
                    ExprKind::If { condition, .. } if !condition.is_connection() => {
                        return Ok(Operand::Hir {
                            value: Box::new(expr.clone()),
                        });
                    }
                    ExprKind::Block { statements, .. } if !statements.is_empty() => {
                        return Ok(Operand::Hir {
                            value: Box::new(expr.clone()),
                        });
                    }
                    ExprKind::Block { .. } => &reasons::WIRE_BLOCK,
                    ExprKind::Call { .. } => &reasons::WIRE_NATIVE,
                    ExprKind::Construct { .. } | ExprKind::Tuple(_) => &reasons::WIRE_SEQUENCE,
                    ExprKind::Widen(_) => &reasons::WIRE_WIDEN,
                    _ => &reasons::WIRE_CONNECTION,
                };
                Ok(self.refused(expr, Unwritten::new(expr.at, reason)))
            }
        }
    }
}
