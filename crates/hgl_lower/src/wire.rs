//! Graph expressions in lowering (FN-3, EXPR-2). A run is flat: only
//! operands name earlier steps. Its names are local to that run, including
//! when a selection starts a separate run in each of its children.

mod anonymous;
mod calls;
mod capture;
mod children;
mod comprehension;
pub mod condition;
mod dispatch;
mod inputs;
mod lifting;
mod mapping;
pub mod readers;
mod reads;
pub mod shape;
mod written;

pub use capture::{Capture, CaptureInput, CaptureSource};
pub use children::{Follow, Member, Parts, Position, Replacement, SavedParents, Selector};
pub(crate) use comprehension::extent as comprehension_extent;
pub(crate) use dispatch::programs;
pub use dispatch::{Arm, ArmInput, Dispatched, LAYOUTS, Plan, ProgramId};
pub(crate) use lifting::lifted;
pub use lifting::{Admits, Lifted, binary_symbol};
pub(crate) use mapping::split_set;
pub use mapping::{
    Binding, FixedFold, FixedInput, FixedMap, FixedSource, Join, KeyedMap, MapInput, MapOperand,
    MapSource, Membership, Parent, Reduction,
};
pub use reads::property;
pub use reads::{Read, ReadKind, null_test, watches_failure};

pub use anonymous::{anonymous_arguments, anonymous_signature};
pub(crate) use calls::default_operand;
pub use inputs::{Reading, reader_inner, reader_operand};

use std::borrow::Cow;
use std::rc::Rc;

use crate::body::{GraphBody, Lowering};
use crate::reasons::{self, Reason, SELECTION};
use crate::selection::{self, Output, Site, Step};
use crate::statement::{self, Ordinary};
use hgl_analyser::hir::Local;
use hgl_analyser::hir::{
    Argument, Callee, DefaultExpr, Expr, ExprKind, LocalId, ReceivingForm, Stmt,
};
use hgl_analyser::monomorphise::Chosen;
use hgl_analyser::{Injectable, LocalKind, NamedKind, Program, Role, Signature, Type};
use hgl_diagnostics::Location;

/// One step gives this connection and one later operand takes it.
/// Its number is the step's position in this run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Temp(pub u32);

/// Something available before the step. Only value code retains expressions.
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
        value: Box<Ordinary>,
    },
    /// A default is evaluated in its own enclosing scope (UNIT-7).
    #[non_exhaustive]
    Default {
        /// Parameter before pack expansion.
        parameter: usize,
        /// The checked default with this call's generic arguments in place (GEN-2).
        value: Box<DefaultExpr>,
        /// EXPR-2: as [`Ordinary::after`].
        after: usize,
    },
    /// An omitted nullable ordinary parameter (UNIT-8).
    #[non_exhaustive]
    Null {},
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

/// EXPR-34, TIME-9a: how a graph uses a struct connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StructOp {
    /// A proved connection retains its original children.
    Proved,
    /// Keep the original connection on a match, otherwise wire null.
    Cast,
    /// Inspect the whole value at each tick and publish an atomic nullable.
    LiftedCast,
    /// Inspect the whole value at each tick and publish a boolean.
    LiftedTest,
    /// Ask the connection while the graph is built, for an ordinary `bool`:
    /// the step that ends an [`Inside`](crate::statement::Inside) of value
    /// code, and gives no connection (EXPR-34.8).
    Test,
    /// As [`Self::Test`], whether a cast gave a connection: true for
    /// `!= null` and false for `== null` (EXPR-34.9).
    Presence(bool),
}

/// The operation of a wire, independent of a target.
#[derive(Debug, Clone)]
pub enum Wired {
    /// EXPR-34: inspect one input once, retaining the requested type
    /// separately from the (possibly atomic and nullable) result.
    #[non_exhaustive]
    Struct {
        /// The input connection.
        of: Result<Operand, Unwritten>,
        /// The type of the input connection, before the operation.
        input: Type,
        /// The requested type.
        ty: Type,
        /// Whether this asks the connection or its payload.
        operation: StructOp,
    },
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
    /// An ask of a mesh (MESH-3). It holds its key whether or not its result
    /// is read, so it is never left out, and two equal ones stay two (FN-3).
    #[non_exhaustive]
    Ask {
        /// The mesh, the key, the options and the path.
        ask: Box<Ask>,
    },
    /// An ordinary value offered as a connection (FN-3).
    #[non_exhaustive]
    Constant {
        /// The value at composition.
        value: Operand,
        /// The connection's type.
        ty: Type,
        /// The default of an optional parameter or field left out, whose type
        /// has a null: a null leaves the connection never valid, where that of
        /// any other parameter is published (UNIT-8, TYPE-4, TYPE-5).
        silent_null: bool,
    },
    /// A connection that never ticks: an omitted temporal input (UNIT-8),
    /// or the result where a graph returns no value (CTRL-14).
    #[non_exhaustive]
    Silent {
        /// The parameter's or the result's type.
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
    /// A fixed-size list given to a temporal parameter of an unsized one
    /// (TYPE-10, GEN-5d): a growing list whose positions are its own, each
    /// with its own validity and ticks (TIME-9).
    #[non_exhaustive]
    Unsized {
        /// The fixed-size list's connection, or its refusal.
        of: Result<Operand, Unwritten>,
        /// What is given: `list<T, N>`, or a `?` of it.
        from: Type,
        /// What the parameter takes: `list<T>`, or a `?` of it, to which a
        /// list that is no null is widened in this step too (TYPE-14).
        ty: Type,
    },
}

/// A temporal call with its runtime inputs settled.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Call {
    /// The selected declaration or anonymous graph, including reference mode (FN-16).
    pub callee: Callee,
    /// Where the typed call is, by which a channel's call is found among
    /// those of its body (SVC-13). It is the step's own place, but for a
    /// captured call, which is at the name it calls (ERR-17.3).
    pub site: Location,
    /// ERR-17.3: the operator symbol, call name or captured callable.
    pub operation: Location,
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
    /// SVC-16: the form in which a channel call receives its arrivals.
    /// `None` for one in a cycle, and for any other call.
    pub received: Option<ReceivingForm>,
    /// FN-17: the graph of an anonymous function, which is this call's own.
    /// `None` for any other callee.
    pub graph: Option<Rc<Lowering>>,
    /// GEN-39e: what the call chooses, where its callee is a dispatch. That
    /// has no code of its own: a target runs one of the arms.
    pub dispatch: Option<Box<Dispatched>>,
    /// RED-3, RED-5: what the callee combines, where that is core's own fold over a list
    /// of a fixed size. A target that runs the callee's body does not need it.
    pub fold: Option<Box<FixedFold>>,
    /// MAP-7: what the callee does at each position, where that is core's own map over
    /// lists of a fixed size. A target that runs the callee's body does not need it.
    pub positions: Option<Box<FixedMap>>,
}

impl Call {
    /// FN-17: what this wires where its callee is an anonymous graph, or why that has
    /// no lowered form. `None` for any other callee.
    pub fn anonymous(&self) -> Option<Result<AnonymousGraph<'_>, &selection::Unwritten>> {
        let (Callee::Anonymous(function), Some(lowering)) = (&self.callee, &self.graph) else {
            return None;
        };
        Some(lowering.as_ref().as_ref().map(|graph| AnonymousGraph {
            at: function.at,
            signature: anonymous_signature(function),
            locals: &graph.body(&function.body).locals,
            graph,
        }))
    }

    /// EXPR-2: written arguments first, then defaults in parameter order.
    /// Each index addresses the corresponding slot of the runtime call.
    pub fn evaluation_order(&self) -> Vec<(usize, &Input)> {
        let mut order: Vec<_> = self.inputs.iter().enumerate().collect();
        // Stable sorting keeps the omitted inputs in declaration order.
        order.sort_by_key(|(_, input)| input.written.unwrap_or(usize::MAX));
        order
    }
}

/// The function that a call of an anonymous graph wires (FN-14, FN-17).
#[derive(Debug)]
pub struct AnonymousGraph<'a> {
    /// Where the function is written.
    pub at: Location,
    /// Its parameters, and after them what it captures.
    pub signature: Signature,
    /// The locals that the graph names.
    pub locals: &'a [Local],
    /// The graph.
    pub graph: &'a GraphBody,
}

/// An ask of a mesh, as the graph that it stands in has it. One graph can be
/// called by a member and by an entry, and is written once (MESH-3, condition
/// 1). So whether the ask is in line or from outside is not here, nor which
/// instance one without a path is for: the graph around it says both
/// ([`Stands`](crate::meshes::Stands)).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Ask {
    /// The mesh, with its generic arguments.
    pub callee: Callee,
    /// Where the typed call is, or the mesh where it is given as a function
    /// (MESH-1, condition 5).
    pub site: Location,
    /// The key.
    pub key: Input,
    /// The options in the order declared, each left out with its default
    /// (MESH-9, condition 3). `path` is none of them.
    pub options: Vec<Input>,
    /// The `path` it writes, a compile-time constant.
    pub path: Option<Box<Expr>>,
    /// What each program that it is part of chooses its member from
    /// ([`Meshes::asked`](crate::meshes::Meshes::asked)).
    pub chosen: Vec<Chosen>,
}

impl Ask {
    /// The key and then the options.
    pub fn inputs(&self) -> impl Iterator<Item = &Input> {
        std::iter::once(&self.key).chain(&self.options)
    }

    /// [`Ask::inputs`], each of which may be changed.
    pub(crate) fn inputs_mut(&mut self) -> impl Iterator<Item = &mut Input> {
        std::iter::once(&mut self.key).chain(&mut self.options)
    }

    /// EXPR-2: written arguments first, then defaults in parameter order.
    pub fn evaluation_order(&self) -> Vec<&Input> {
        let mut order: Vec<_> = self.inputs().collect();
        order.sort_by_key(|input| (input.written.unwrap_or(usize::MAX), input.parameter));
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
    /// EXPR-2, TYPE-8: a held configuration has lost its expression by
    /// the time it reaches the parameter. Keep its original type, whether
    /// it can only be null, and the site of the conversion.
    held_value: Option<Box<(Type, bool, Location)>>,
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

/// A refusal with any detail needed to identify the call.
#[derive(Debug, Clone)]
pub struct Unwritten {
    /// Where the failure arose.
    pub at: Location,
    /// The catalogued form.
    pub reason: &'static Reason,
    /// What the reason's text names: a rule, a type or a guarded operator (OPS-5).
    pub parameter: Option<String>,
    /// A specialization whose limit the target can report (FN-17).
    pub instance: Option<Box<(Callee, Vec<Argument>)>>,
}

impl Unwritten {
    pub(crate) fn new(at: Location, reason: &'static Reason) -> Self {
        Self {
            at,
            reason,
            parameter: None,
            instance: None,
        }
    }

    /// A form that a check of `rule` rejects before lowering, so that no
    /// checked program has it ([`reasons::RULED_OUT`]). It is a refusal and no
    /// panic: lowering also reads the body of an instance that is rejected as
    /// it is made (GEN-7), and that rejection is still to be shown.
    pub(crate) fn ruled_out(at: Location, rule: &str) -> Self {
        Self {
            parameter: Some(rule.to_string()),
            ..Self::new(at, &reasons::RULED_OUT)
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
    /// Arguments held as a `T` where the parameter is a `T?` (TYPE-14).
    pub widened: &'a [usize],
    /// ERR-17.3: where a captured call's callable is named, which is where
    /// that call is. Any other call is where its expression is.
    pub named: Option<Location>,
}

/// A call made by a harness or by a child with inputs held already.
pub(crate) fn held_call(site: &Site, expr: &Expr, held: Held) -> Result<Run, Unwritten> {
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

/// EXPR-34.8, EXPR-34.9: what `value`, a test of a plain connection's struct
/// or of a cast of one, asks while the graph is built: the producers of the
/// connection asked, and the question. `None` for any other value.
pub(crate) fn question(site: &Site, value: &Expr) -> Option<Vec<Step>> {
    let (asked, ty, operation) = match &value.kind {
        ExprKind::StructTest { value, of, .. } => (value, of, StructOp::Test),
        ExprKind::CastPresence { value, present } => {
            // The struct cast to, of the `S?` that the cast gives.
            let ty = match &value.ty {
                Type::Nullable(of) => of,
                other => other,
            };
            (value, ty, StructOp::Presence(*present))
        }
        _ => return None,
    };
    let mut builder = Builder::new(site);
    if value.is_connection() || !builder.is_connection_expr(asked) {
        return None;
    }
    let of = builder.port(asked);
    builder.steps.push(Step::Wire(Wire {
        at: value.at,
        what: Wired::Struct {
            of,
            input: asked.ty.clone(),
            ty: ty.clone(),
            operation,
        },
        gives: None,
        sequenced: false,
        declares: None,
        assignment: None,
        discarded: false,
    }));
    Some(builder.steps)
}

/// CTRL-14, EXPR-15, FN-7: lower a binding, assignment, composition return
/// or call statement. Returns inside an ordinary expression belong to it.
/// `None` for a statement that wires nothing.
pub(crate) fn statement(
    site: &Site,
    stmt: &Stmt,
    in_value: bool,
) -> Result<Option<Vec<Step>>, Unwritten> {
    let mut builder = Builder::new(site);
    let mut declares = None;
    let mut discarded = false;
    let (at, source, gives) = match stmt {
        Stmt::Declare { local, value } if (site.is_connection)(*local) => {
            let Some(value) = value else {
                return Ok(Some(vec![Step::Reserve(*local)]));
            };
            let declared = &site.locals[*local];
            // ERR-7: decide before an empty block is stripped from its tail.
            declares = Some(if matches!(value.kind, ExprKind::Capture { .. }) {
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
            let root = place.assigned_root();
            let Some(local) = root.local_read() else {
                return Ok(None);
            };
            if !(site.is_connection)(local) {
                return Ok(None);
            }
            (
                *at,
                builder.rebound_place(place, &root.ty, operator.is_some(), value, *at),
                Some(Output::Var(local)),
            )
        }
        Stmt::Return {
            value: Some(value),
            at,
        } if !in_value => {
            let result = site
                .result
                .ok_or_else(|| Unwritten::ruled_out(*at, "FN-7"))?;
            (
                *at,
                builder.connection(value, result)?,
                Some(Output::Returned(result.clone())),
            )
        }
        // CTRL-14: a `return` with no value in a graph that declares a
        // result publishes nothing while its path is selected.
        Stmt::Return { value: None, at } if !in_value && let Some(result) = site.result => {
            let silent = Wired::Silent { ty: result.clone() };
            (
                *at,
                builder.push(*at, silent, result, false),
                Some(Output::Returned(result.clone())),
            )
        }
        // SVC-16: what a receiving form gives, which nothing reads.
        Stmt::Expr(value) if matches!(value.kind, ExprKind::Receive { .. }) => {
            discarded = true;
            (value.at, builder.port(value)?, None)
        }
        Stmt::Expr(value) => {
            let ExprKind::Call { callee, .. } = &value.kind else {
                return Ok(None);
            };
            if !value.is_lifted() && !temporal(site.program, callee) {
                return Ok(None);
            }
            discarded = callee.has_result(site.program) == Some(true);
            (value.at, builder.port(value)?, None)
        }
        // FN-9: a graph injects the run's store and no other capability.
        Stmt::Inject { local, at, .. }
            if site.locals[*local].kind != LocalKind::Inject(Injectable::GlobalState) =>
        {
            return Err(Unwritten::ruled_out(*at, "FN-9"));
        }
        _ => return Ok(None),
    };
    let assignment = match stmt {
        // UNIT-12: a hoisted switch declaration is initialized by a
        // synthetic assignment at the declaration site. It still defines
        // the initial binding, which the analysis saw before hoisting.
        Stmt::Assign { at, local, .. } if *at != site.locals[*local].at => Some(*at),
        _ => None,
    };
    let last = match source {
        Operand::Temp { name } => Some(&mut builder.steps[name.0 as usize]),
        _ => None,
    };
    // Give the last producer its destination directly. A bare local or
    // a selection with other outputs needs an alias for this use.
    if let Some(Step::Wire(wire)) = last {
        wire.gives = gives;
        wire.declares = declares;
        wire.assignment = assignment;
        wire.discarded = discarded;
    } else if let Some(Step::KeyedMap(map)) = last
        && map.child.gives.is_empty()
    {
        // MAP-10: a map with no result is a statement, as such a call is.
        map.gives = None;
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
    Ok(Some(builder.steps))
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

/// One run while it is lowered.
pub(crate) struct Builder<'a, 'p> {
    site: &'a Site<'p>,
    // EXPR-2: a run can bind additional locals between arguments.
    bound: Cow<'p, [LocalId]>,
    pub(crate) steps: Vec<Step>,
    // GEN-21e.3: the compound left operand's members, leaf to root.
    save_parents: Vec<Location>,
    // EXPR-7: the constants that indices of this run have named.
    positions: children::Positions,
}

impl<'a, 'p> Builder<'a, 'p> {
    pub(crate) fn new(site: &'a Site<'p>) -> Self {
        Self {
            site,
            bound: Cow::Borrowed(site.bound),
            steps: Vec::new(),
            save_parents: Vec::new(),
            positions: children::Positions::new(),
        }
    }

    /// The site, with what this run has bound so far (EXPR-2).
    pub(crate) fn here(&self) -> Site<'_> {
        Site {
            bound: &self.bound,
            ..*self.site
        }
    }

    /// The operand that is the ordinary value `value`.
    fn ordinary(&self, value: &Expr) -> Operand {
        Operand::Value {
            value: Box::new(Ordinary {
                after: self.steps.len(),
                ..statement::ordinary(&self.here(), value)
            }),
        }
    }

    pub(crate) fn next(&self) -> Temp {
        Temp(u32::try_from(self.steps.len()).expect("graph run fits in a source file"))
    }

    pub(crate) fn push(
        &mut self,
        at: Location,
        what: Wired,
        ty: &Type,
        sequenced: bool,
    ) -> Operand {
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
    pub(crate) fn refused(&mut self, value: &Expr, error: Unwritten) -> Operand {
        self.push(value.at, Wired::Alias { of: Err(error) }, &value.ty, false)
    }

    /// `value` as a connection of the type `ty`, or its refusal in its place.
    pub(crate) fn taken(&mut self, value: &Expr, ty: &Type) -> Operand {
        self.connection(value, ty)
            .unwrap_or_else(|error| self.refused(value, error))
    }

    /// A result connection that never ticks (CTRL-13).
    pub(crate) fn silent(&mut self, at: Location, ty: &Type) -> Operand {
        self.push(at, Wired::Silent { ty: ty.clone() }, ty, false)
    }

    /// The key of a selection (CTRL-2, CTRL-15). What it binds is
    /// `selection`'s to work out, for the children and not for this run.
    pub(crate) fn key(&mut self, key: &Expr) -> Operand {
        let bound = self.bound.clone();
        let from = self.taken(key, &key.ty);
        self.bound = bound;
        from
    }

    /// True where `from` is a connection of `atomic<Child>` given where
    /// `atomic<Parent>` is expected, with distinct struct types (TYPE-3,
    /// TYPE-9), or of `atomic<Child?>` where `atomic<Parent?>` is (TYPE-14).
    pub(super) fn widens_atomic_struct(from: &Type, expected: &Type) -> bool {
        let (Type::Atomic(child), Type::Atomic(parent)) =
            (from.omission_removed(), expected.omission_removed())
        else {
            return false;
        };
        let (child, parent) = match (&**child, &**parent) {
            (Type::Nullable(child), Type::Nullable(parent)) => (child, parent),
            _ => (child, parent),
        };
        matches!(
            (&**child, &**parent),
            (
                Type::Named {
                    kind: NamedKind::Struct,
                    ..
                },
                Type::Named {
                    kind: NamedKind::Struct,
                    ..
                }
            ) if child != parent
        )
    }

    /// True where `expr` evaluates to a connection in this graph.
    fn is_connection_expr(&self, expr: &Expr) -> bool {
        expr.is_connection()
            || matches!(expr.kind, ExprKind::Local(local) | ExprKind::Narrowed(local) if (self.site.is_connection)(local))
    }

    pub(crate) fn connection(&mut self, expr: &Expr, ty: &Type) -> Result<Operand, Unwritten> {
        // TYPE-14: a `T` taken where a `T?` is, which the analyser records.
        // A caller that asks for the `T` itself (a keyed map's key set) takes
        // it as it is. TYPE-3: a connection of a struct that inherits from the T is
        // one of it, and is taken so too.
        if let Type::Nullable(payload) = ty
            && (expr.widened
                || self.is_connection_expr(expr)
                    && crate::types::inherits(self.site.program, &expr.ty, payload))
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
        // TYPE-3, TYPE-9: a connection of `atomic<Child>` given where
        // `atomic<Parent>` is expected converts each whole publication.
        if self.is_connection_expr(expr) && Self::widens_atomic_struct(&expr.ty, ty) {
            let target = ty.omission_removed();
            let of = self.port(expr);
            if let Err(error) = &of
                && SELECTION.contains(&error.reason)
            {
                return of;
            }
            return Ok(self.push(
                expr.at,
                Wired::View {
                    of,
                    ty: target.clone(),
                },
                target,
                false,
            ));
        }
        self.connection_value(expr, ty)
    }

    /// [`Builder::connection`] of the value itself, with no widening.
    fn connection_value(&mut self, expr: &Expr, ty: &Type) -> Result<Operand, Unwritten> {
        // CTRL-15: a child can take a loop key as a connection.
        if self.is_connection_expr(expr) {
            return self.port(expr);
        }
        // TIME-9a.1: an ordinary leaf wired to a plain parent starts
        // with its own fields. A node projects them at its boundary.
        let ty = if matches!(
            ty,
            Type::Named {
                kind: NamedKind::Struct,
                ..
            }
        ) && crate::types::inherits(self.site.program, &expr.ty, ty)
        {
            &expr.ty
        } else {
            ty
        };
        let value = self.ordinary(expr);
        Ok(self.push(
            expr.at,
            Wired::Constant {
                value,
                ty: ty.clone(),
                silent_null: false,
            },
            ty,
            false,
        ))
    }

    pub(crate) fn port(&mut self, expr: &Expr) -> Result<Operand, Unwritten> {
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
        if let Some(lifted) = self.lift_written(expr) {
            return lifted;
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
            ExprKind::StructCast { value, of, .. } | ExprKind::StructTest { value, of, .. } => {
                let operation = if matches!(expr.kind, ExprKind::StructTest { .. }) {
                    StructOp::LiftedTest
                } else if matches!(expr.kind, ExprKind::StructCast { lifted: true, .. }) {
                    StructOp::LiftedCast
                } else {
                    StructOp::Cast
                };
                let of_value = self.port(value);
                Ok(self.push(
                    expr.at,
                    Wired::Struct {
                        of: of_value,
                        input: value.ty.clone(),
                        ty: of.clone(),
                        operation,
                    },
                    &expr.ty,
                    false,
                ))
            }
            ExprKind::ProvedStruct(value) => {
                let of = self.port(value);
                Ok(self.push(
                    expr.at,
                    Wired::Struct {
                        of,
                        input: value.ty.clone(),
                        ty: expr.ty.clone(),
                        operation: StructOp::Proved,
                    },
                    &expr.ty,
                    false,
                ))
            }
            ExprKind::Call { .. } if expr.is_lifted() => {
                let guarded = lifting::guarded_logic(site, expr)?;
                let expr = guarded.as_ref().unwrap_or(expr);
                if matches!(expr.kind, ExprKind::If { .. }) {
                    return self.port(expr);
                }
                self.lift(expr, expr.at, &[], &[], Some(&expr.ty), None)
            }
            ExprKind::Field { .. } | ExprKind::Index { .. } if property(expr).is_none() => self
                .child(expr)
                .ok_or_else(|| Unwritten::new(expr.at, &reasons::WIRE_CHILD)),
            ExprKind::ListComprehension {
                composition: true,
                names,
                sequence,
                entry,
                ..
            } => Ok(self.comprehension(expr, names, sequence, entry)),
            ExprKind::Construct { .. }
            | ExprKind::Tuple(_)
            | ExprKind::Sequence(_)
            | ExprKind::Pairs(_) => self
                .made(expr)
                .ok_or_else(|| Unwritten::ruled_out(expr.at, "EXPR-9")),
            ExprKind::Capture {
                call,
                named,
                restart,
            } => self.capture(expr, call, *named, restart.as_deref()),
            ExprKind::Receive { form, call, .. } => self.receive(expr, *form, call),
            ExprKind::Captured { capture, error } => {
                let capture = match capture.kind {
                    ExprKind::Local(id) | ExprKind::Narrowed(id) if (site.is_connection)(id) => {
                        Operand::Local { local: id }
                    }
                    ExprKind::Capture { .. } => self.port(capture)?,
                    _ => return Err(Unwritten::ruled_out(capture.at, "ERR-7")),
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
                ..
            } if statements.is_empty() => self.connection(tail, &expr.ty),
            ExprKind::Call { callee, .. } if temporal(site.program, callee) => {
                self.call(expr, Held::default())
            }
            _ => {
                if let Some(read) = self.read(expr) {
                    return read;
                }
                if let Some(selected) = selection::named_value(self, expr) {
                    return selected.map_err(|error| Unwritten::new(error.at, error.reason));
                }
                let reason = match &expr.kind {
                    // CTRL-1, CTRL-13. One over a connection is a selection.
                    ExprKind::If {
                        condition,
                        then,
                        otherwise,
                        ..
                    } => {
                        let branches = [Some(&**then), otherwise.as_deref()];
                        return Ok(self.chosen(expr, condition, branches));
                    }
                    ExprKind::Block {
                        statements,
                        value: Some(tail),
                        ..
                    } => return Ok(self.block(expr, statements, tail)),
                    ExprKind::Block { .. } => {
                        return Ok(self.refused(expr, Unwritten::ruled_out(expr.at, "CTRL-10")));
                    }
                    ExprKind::Call {
                        callee: Callee::Unread | Callee::UnreadWithConnection,
                        ..
                    } => &reasons::UNREAD_CALL,
                    ExprKind::Call { .. } => {
                        return Ok(self.refused(expr, Unwritten::ruled_out(expr.at, "FN-6")));
                    }
                    ExprKind::Widen(_) => &reasons::WIRE_WIDEN,
                    _ => &reasons::WIRE_CONNECTION,
                };
                Ok(self.refused(expr, Unwritten::new(expr.at, reason)))
            }
        }
    }
}
