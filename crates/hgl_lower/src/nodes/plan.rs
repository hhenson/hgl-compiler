//! Lower each written node after instancing and collecting readers. A
//! target sees the hooks that can run and their aggregate requirements.
//! Each hook keeps its code and the position of its typed source (#3002, #3296).

use hgl_analyser::hir::{
    Body, Callee, EndpointOperation, Expectation, Expectations, Expr, ExprKind, Header, Hook,
    Local as HirLocal, LocalId, Stmt, walk_statements,
};
use hgl_analyser::{
    DeclarationKind, Injectable, LocalKind, Phase, Program, Type, omission_removed,
};
use hgl_diagnostics::Location;

use super::{Stages, Timer, guard_inputs, is_input, is_reference};
use crate::capabilities::Uses;
use crate::code::{self, Block, Calls, Lower, Pending, Returns, Value};
use crate::copies::Copies;
use crate::instances::Instances;
use crate::operations::Operations;
use crate::references::follow::{Designation, candidates};
use crate::wire::{Read, ReadKind, Reading, readers::Readers};

/// One concrete body and one way its inputs are read (GEN-2, ERR-15).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct NodeId {
    /// Module and declaration positions in the analysed program.
    pub declaration: (usize, usize),
    /// The instance suffix within that declaration, if specialised.
    pub instance: Option<String>,
    /// The variant's position in the body's readers, absent for the original.
    pub reads: Option<usize>,
}

/// All written nodes, in identity order.
#[derive(Default)]
pub struct Nodes(Vec<Node>);

/// A node's interface, persistent storage and executable hooks (FN-2).
#[derive(Debug, Clone)]
pub struct Node {
    /// Which declaration, instance and input forms.
    pub of: NodeId,
    /// The declaration's name.
    pub at: Location,
    /// In the body's local numbering, including hook locals.
    pub locals: Vec<Local>,
    /// Configuration parameters in signature order.
    pub settings: Vec<LocalId>,
    /// Temporal parameters in signature order.
    pub inputs: Vec<Input>,
    /// The result, absent for a sink.
    pub output: Option<Output>,
    /// FN-16. What a `ref` result can designate, each path once in the order of its first
    /// use. Each needs its endpoint at the node as this is wired.
    pub designates: Vec<Designation>,
    /// State and cache declarations in written order.
    pub cells: Vec<Cell>,
    /// Capabilities other than the result, including ones a target may decline.
    pub injected: Vec<Injected>,
    /// Which capability can wake the node, and its local (TIME-9).
    pub timer: Option<(Timer, LocalId)>,
    /// What its hooks may ask of these, themselves or through a value function.
    pub uses: Uses,
    /// The node's preconditions in written order (FN-20).
    pub checks: Vec<Check>,
    /// What [`Check::holds`] reads by index: the parameters, in the places that they have
    /// in `locals`, then the bindings of the conditions. Each is an ordinary value (FN-20).
    pub checked: Vec<Local>,
    /// The hook after initialisation, if written (TIME-5).
    pub start: Option<HookBody>,
    /// What an evaluation runs.
    pub work: Work,
    /// The last hook, if written (TIME-5).
    pub stop: Option<HookBody>,
    /// First unlowerable statement, reported when the target reaches it.
    pub refusal: Option<Refusal>,
}

/// A local in a node, addressed by its index.
#[derive(Debug, Clone)]
pub struct Local {
    /// The analysed spelling.
    pub name: String,
    /// The concrete type.
    pub ty: Type,
    /// What supplies the local.
    pub role: Role,
    /// TYPE-12, TYPE-14. The `?` of `ty` only marks that it may be left out, as
    /// the analyser has it: a field of a struct can say so.
    pub omission: bool,
}

impl Local {
    /// The lowered form of `local`, a local of `program`, in `role`.
    pub(crate) fn of(program: &Program, local: &HirLocal, role: Role) -> Self {
        Local {
            name: local.name.clone(),
            ty: local.ty.clone(),
            role,
            omission: *omission_removed(program, &local.ty) != local.ty,
        }
    }

    /// The type without a `?` that only marks omission (TYPE-14).
    pub(crate) fn published(&self) -> &Type {
        match &self.ty {
            Type::Nullable(payload) if self.omission => payload,
            ty => ty,
        }
    }
}

/// The role of a node local (FN-3, TIME-6 to TIME-8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// A constant parameter.
    Setting,
    /// A temporal parameter.
    Input,
    /// The injected output.
    Out,
    /// A state or cache binding.
    Cell,
    /// Another injected capability.
    Injected,
    /// A child endpoint held by a let (ERR-14).
    Held,
    /// A hook's own binding.
    Plain,
}

/// A temporal input (FN-3).
#[derive(Debug, Clone)]
pub struct Input {
    /// The parameter's local.
    pub local: LocalId,
    /// Type read in the body.
    pub ty: Type,
    /// The input is a reference (FN-16).
    pub reference: bool,
    /// Some executable handler subscribes (TIME-4).
    pub active: bool,
    /// Some hook calls activate on it (END-5).
    pub switched: bool,
    /// Some hook calls passivate on it (END-5), so that it can publish in an
    /// evaluation it did not wake (TIME-3).
    pub paused: bool,
    /// What the node requires before any handler or evaluation check.
    pub required: Demand,
    /// Infallible conversions at this reader (ERR-15).
    pub reads: Vec<Read>,
}

/// Node-wide admission (TIME-4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Demand {
    /// No requirement common to all evaluations.
    None,
    /// Every executable handler requires validity.
    Valid,
}

/// What a node publishes (FN-16).
#[derive(Debug, Clone)]
pub struct Output {
    /// The result type.
    pub ty: Type,
    /// A designation rather than a value.
    pub reference: bool,
}

/// One retained binding (TIME-6).
#[derive(Debug, Clone)]
pub struct Cell {
    /// Its local.
    pub local: LocalId,
    /// What it holds.
    pub ty: Type,
    /// Its lifetime.
    pub kept: Kept,
    /// Its initialiser, if present.
    pub first: Option<Typed>,
    /// The same, lowered.
    pub initial: Option<Value>,
    /// Where it is declared.
    pub at: Location,
}

/// The two kinds of retained binding (TIME-6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// A state variable.
    State,
    /// A cache variable.
    Cache,
}

/// A capability supplied to the hooks (TIME-8).
#[derive(Debug, Clone)]
pub struct Injected {
    /// Its local.
    pub local: LocalId,
    /// The capability requested.
    pub kind: Injectable,
    /// The injection site.
    pub at: Location,
}

/// An expectation with its typed condition, text, code and place (FN-20).
#[derive(Debug, Clone)]
pub struct Check {
    /// The line, with generic arguments applied.
    pub line: Expectation,
    /// Empty for a start check, otherwise the inputs of an evaluation check.
    pub reads: Vec<LocalId>,
    /// The condition as value code, whose locals are [`Node::checked`]. The hgraph target
    /// writes the typed one of `line`.
    pub holds: Value,
}

/// The work of a written node.
#[derive(Debug, Clone)]
pub enum Work {
    /// Executable handlers in source order (TIME-3).
    Handlers(Vec<Handler>),
    /// The body of a source, which has no handler (SOURCE-1).
    Source(Stages),
}

/// A position in the owning body's top-level statements. This avoids
/// borrowing another field of Lowered for later typed walks.
#[derive(Debug, Clone, Copy)]
pub struct Typed {
    /// The hook or cell declaration's location.
    pub at: Location,
    statement: usize,
}

impl Typed {
    /// The statements of this hook in its owning body.
    pub fn block(self, owner: &Body) -> (&[Stmt], Location) {
        let Stmt::Hook { body, .. } = &owner.statements[self.statement] else {
            unreachable!("a hook position")
        };
        (body, self.at)
    }

    /// The first value of this cell in its owning body.
    pub fn value(self, owner: &Body) -> &Expr {
        let Stmt::Declare {
            value: Some(value), ..
        } = &owner.statements[self.statement]
        else {
            unreachable!("an initialised cell")
        };
        value
    }
}

/// A written hook and its executable block (TIME-5). Typed walks for
/// capability use and observers still consult the original body.
#[derive(Debug, Clone)]
pub struct HookBody {
    /// Where the hook is written.
    pub source: Typed,
    /// Statements in execution order.
    pub code: Block,
}

impl HookBody {
    fn of(source: Typed, lower: &Lower) -> Self {
        Self {
            source,
            code: lower.block(source.block(lower.body).0),
        }
    }
}

/// What must have woken the node (TIME-3, TIME-9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wake {
    /// At least one active input.
    Input,
    /// The injected scheduler or alarm.
    Timer,
}

/// One test on entry to a handler (TIME-3, TIME-4).
#[derive(Debug, Clone)]
pub enum Guard {
    /// Test the cause saved on entry to the evaluation.
    Woken(Wake),
    /// Include even inputs already required by the node.
    Valid(LocalId),
    /// A publication on any of these inputs.
    Modified(Vec<LocalId>),
    /// A remaining condition evaluated here.
    Holds(Box<Value>),
}

/// A handler that can run (TIME-3).
#[derive(Debug, Clone)]
pub struct Handler {
    /// The header's modification selector.
    pub selects: Selects,
    /// Entry tests in execution order.
    pub guards: Vec<Guard>,
    /// The header explicitly asks for a scheduled wake.
    pub scheduled: bool,
    /// Positions of the remaining guards in the typed conjunction.
    pub conditions: Vec<usize>,
    /// The hook, including its place.
    pub body: HookBody,
}

/// Which publications the handler subscribes to (TIME-3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selects {
    /// Default subscription or modified().
    Every,
    /// Explicitly selected inputs.
    Named(Vec<LocalId>),
    /// modified([]), also true as a question in this handler's body.
    None,
}

/// A handler with the original expressions and statements for observer walks.
pub struct When<'a> {
    /// The lowered handler.
    pub header: &'a Handler,
    /// Remaining conditions in header order.
    pub conditions: Vec<&'a Expr>,
    /// The original statements for target-specific observations.
    pub body: &'a [Stmt],
}

impl Handler {
    /// Resolve typed positions against the concrete body, including GEN-2 instances.
    pub fn typed<'a>(&'a self, owner: &'a Body) -> When<'a> {
        let Stmt::Hook {
            condition, body, ..
        } = &owner.statements[self.body.source.statement]
        else {
            unreachable!("a handler position")
        };
        let parts = condition.as_ref().map(Expr::conjuncts).unwrap_or_default();
        When {
            header: self,
            conditions: self
                .conditions
                .iter()
                .filter_map(|&i| parts.get(i).copied())
                .collect(),
            body,
        }
    }

    /// All validity tests, in written order, before node-wide elision (TIME-4).
    pub fn required(&self) -> impl Iterator<Item = LocalId> + '_ {
        self.guards.iter().filter_map(|guard| match guard {
            Guard::Valid(local) => Some(*local),
            _ => None,
        })
    }

    /// Whether this handler subscribes to the given input (TIME-4).
    pub fn subscribes(&self, input: LocalId) -> bool {
        match &self.selects {
            Selects::Every => true,
            Selects::Named(named) => named.contains(&input),
            Selects::None => false,
        }
    }

    /// Whether only a timer can wake this handler (TIME-3).
    pub fn needs_timer(&self, has_inputs: bool) -> bool {
        self.scheduled
            || match &self.selects {
                Selects::Every => !has_inputs,
                Selects::Named(named) => named.is_empty(),
                Selects::None => true,
            }
    }
}

/// A refusal in source order, alongside any earlier injections.
#[derive(Debug, Clone, Copy)]
pub struct Refusal {
    /// Where to report it.
    pub at: Location,
    /// How many injections precede it.
    pub after: usize,
    /// What lowering could not decide.
    pub reason: Reason,
}

/// Why a node cannot be written.
#[derive(Debug, Clone, Copy)]
pub enum Reason {
    /// TIME-3 leaves mixed empty and nonempty selectors open.
    Beside,
    /// No node form for this statement.
    Statement,
}

impl Nodes {
    /// Look up a single concrete node.
    pub fn get(&self, id: &NodeId) -> Option<&Node> {
        self.0
            .binary_search_by(|node| node.of.cmp(id))
            .ok()
            .map(|index| &self.0[index])
    }

    /// All nodes, ordered by declaration, instance suffix and reader number.
    pub fn iter(&self) -> impl Iterator<Item = &Node> {
        self.0.iter()
    }

    /// The original node followed by its variants, in reader order.
    pub fn declared(&self, declaration: (usize, usize), instance: Option<&str>) -> &[Node] {
        let key = (declaration, instance);
        let first = self
            .0
            .partition_point(|node| (node.of.declaration, node.of.instance.as_deref()) < key);
        let rest = &self.0[first..];
        let count =
            rest.partition_point(|node| (node.of.declaration, node.of.instance.as_deref()) == key);
        &rest[..count]
    }

    pub(crate) fn of(
        program: &Program,
        instances: &Instances,
        readers: &Readers,
        operations: &Operations,
    ) -> Self {
        let mut nodes = Vec::new();
        let pending = Pending::default();
        for (module, unit) in program.modules.iter().enumerate() {
            for (index, written) in unit.declarations.iter().enumerate() {
                if unit.phases.get(index).copied().flatten() != Some(Phase::Node)
                    || !matches!(
                        written.kind,
                        DeclarationKind::Function(_)
                            | DeclarationKind::Dispatch
                            | DeclarationKind::Implementation(..)
                    )
                {
                    continue;
                }
                for concrete in instances.concrete(program, module, index) {
                    let id = NodeId {
                        declaration: (module, index),
                        instance: concrete.instance.map(str::to_owned),
                        reads: None,
                    };
                    let copies = Copies::of(program, concrete.body);
                    let mut calls = Calls::of(instances, operations, &copies, &pending);
                    calls.recorder = crate::store::recorder(program, module, index);
                    // UNIT-12. A `switch` of a hook asks where its bindings are used.
                    let plans = crate::optimise::Optimisations::of(concrete.body);
                    let lower = Lower {
                        optimisations: Some(&plans),
                        ..Lower::of(program, &concrete, Returns::Publishes, calls)
                    };
                    let mut add_variant = |number, reads: &[Reading]| {
                        let of = NodeId {
                            reads: number,
                            ..id.clone()
                        };
                        let lower = Lower { reads, ..lower };
                        let checks = concrete.expectations;
                        nodes.push(Node::lower(of, written.at, &lower, checks));
                    };
                    add_variant(None, &[]);
                    let variants = readers.declared(module, index, concrete.instance);
                    for (number, reads) in variants.enumerate() {
                        add_variant(Some(number), reads);
                    }
                }
            }
        }
        nodes.sort_by(|left, right| left.of.cmp(&right.of));
        crate::check::debug_nodes(&nodes);
        Self(nodes)
    }
}

impl Node {
    fn lower(of: NodeId, at: Location, lower: &Lower, expectations: Option<&Expectations>) -> Self {
        let body = lower.body;
        let (module, declaration) = of.declaration;
        let source = lower.program.modules[module].is_source(declaration);
        let signature = lower.signature;
        let mut settings = Vec::new();
        let mut inputs = Vec::new();
        let locals = body
            .locals
            .iter()
            .enumerate()
            .map(|(local, binding)| {
                let role = match binding.kind {
                    LocalKind::Parameter if is_input(&body.locals, Some(signature), local) => {
                        inputs.push(local);
                        Role::Input
                    }
                    LocalKind::Parameter if local < signature.parameters.len() => {
                        settings.push(local);
                        Role::Setting
                    }
                    LocalKind::Inject(Injectable::Out) => Role::Out,
                    LocalKind::Inject(_) => Role::Injected,
                    LocalKind::State | LocalKind::Cache => Role::Cell,
                    LocalKind::Let if matches!(binding.ty, Type::Endpoint(_)) => Role::Held,
                    _ => Role::Plain,
                };
                Local::of(lower.program, binding, role)
            })
            .collect();
        let output = signature.result.clone().map(|ty| Output {
            ty,
            reference: signature.reference,
        });
        let mut cells = Vec::new();
        let mut injected = Vec::new();
        let mut timer = None;
        let mut start = None;
        let mut stop = None;
        let mut handlers = Vec::new();
        let mut refusal = None;
        for (statement, item) in body.statements.iter().enumerate() {
            let at = crate::statement::statement_at(item, &body.locals);
            let typed = Typed { at, statement };
            match item {
                Stmt::Declare { local, value }
                    if matches!(
                        body.locals[*local].kind,
                        LocalKind::State | LocalKind::Cache
                    ) =>
                {
                    let binding = &body.locals[*local];
                    let kept = if binding.kind == LocalKind::State {
                        Kept::State
                    } else {
                        Kept::Cache
                    };
                    cells.push(Cell {
                        local: *local,
                        ty: binding.ty.clone(),
                        kept,
                        first: value.as_ref().map(|_| typed),
                        initial: value.as_ref().map(|value| lower.initial(value)),
                        at,
                    });
                }
                Stmt::Inject { local, .. } => {
                    let kind = body.locals[*local]
                        .kind
                        .injected()
                        .expect("an injected local");
                    if kind != Injectable::Out {
                        if let Some(wake) = Timer::of(kind) {
                            timer = Some((wake, *local));
                        }
                        injected.push(Injected {
                            local: *local,
                            kind,
                            at,
                        });
                    }
                }
                Stmt::Hook {
                    hook: Hook::Start, ..
                } => start = Some(HookBody::of(typed, lower)),
                Stmt::Hook {
                    hook: Hook::Stop, ..
                } => stop = Some(HookBody::of(typed, lower)),
                Stmt::Hook {
                    hook: Hook::When,
                    header: Some(header),
                    condition,
                    ..
                } => {
                    if let Some(at) = header.beside {
                        refusal.get_or_insert(Refusal {
                            at,
                            after: injected.len(),
                            reason: Reason::Beside,
                        });
                        continue;
                    }
                    if let Some(handler) = Handler::of(
                        header,
                        condition.as_ref(),
                        typed,
                        lower,
                        &inputs,
                        timer.is_some(),
                    ) {
                        handlers.push(handler);
                    }
                }
                // SOURCE-1. The body of a source is cut into stages (`sources`).
                _ if source => {}
                _ => {
                    refusal.get_or_insert(Refusal {
                        at,
                        after: injected.len(),
                        reason: Reason::Statement,
                    });
                }
            }
        }
        // FN-20. Start checks do not take part in evaluation admission.
        let (checks, checked): (Vec<_>, _) = expectations
            .filter(|lines| !lines.lines.is_empty())
            .map(|lines| {
                code::within_checks(lower, lines, |guard| {
                    let checks = lines.lines.iter().map(|line| Check {
                        reads: guard_inputs(&inputs, &line.condition),
                        line: line.clone(),
                        holds: guard.values().value(&line.condition),
                    });
                    (checks.collect(), code::locals(guard.program, guard.body))
                })
            })
            .unwrap_or_default();
        let switched = changed_inputs(&inputs, body, EndpointOperation::Activate);
        let paused = changed_inputs(&inputs, body, EndpointOperation::Passivate);
        // TIME-4. Only executable handlers contribute to either aggregate.
        let inputs = inputs
            .into_iter()
            .map(|local| {
                let parameter = &signature.parameters[local];
                let required = !handlers.is_empty()
                    && handlers
                        .iter()
                        .all(|handler| handler.required().any(|required| required == local))
                    && checks
                        .iter()
                        .all(|check| check.reads.is_empty() || check.reads.contains(&local));
                Input {
                    local,
                    ty: parameter.ty.clone(),
                    reference: parameter.reference,
                    active: handlers.iter().any(|handler| handler.subscribes(local)),
                    switched: switched.contains(&local),
                    paused: paused.contains(&local),
                    required: if required {
                        Demand::Valid
                    } else {
                        Demand::None
                    },
                    // ERR-15. Failing reads stay with the original readers (#2157).
                    reads: lower
                        .reads
                        .iter()
                        .filter(|reading| reading.parameter == local)
                        .flat_map(|reading| &reading.reads)
                        .filter(|read| matches!(read.kind, ReadKind::OrNull | ReadKind::Tagged))
                        .cloned()
                        .collect(),
                }
            })
            .collect();
        let uses = if injected.is_empty() {
            Uses::default()
        } else {
            Uses::of(lower.program, lower.calls.instances, body)
        };
        Self {
            of,
            at,
            locals,
            settings,
            inputs,
            output,
            designates: candidates(signature, body),
            cells,
            injected,
            timer,
            uses,
            checks,
            checked,
            start,
            work: if source {
                Work::Source(Stages::of(lower))
            } else {
                Work::Handlers(handlers)
            },
            stop,
            refusal,
        }
    }
}

impl Handler {
    fn of(
        header: &Header,
        condition: Option<&Expr>,
        typed: Typed,
        lower: &Lower,
        inputs: &[LocalId],
        timer: bool,
    ) -> Option<Self> {
        // TIME-3. Naming all inputs explicitly differs from modified().
        let parts = condition.map(Expr::conjuncts).unwrap_or_default();
        let mut selects = if header.selects {
            Selects::Named(header.subscribed.clone())
        } else {
            Selects::Every
        };
        for part in &parts {
            if let ExprKind::Endpoint {
                operation: EndpointOperation::Modified,
                inputs,
            } = &part.kind
            {
                match inputs {
                    None => selects = Selects::Every,
                    Some(named) if named.is_empty() => selects = Selects::None,
                    _ => {}
                }
            }
        }
        // FN-16, TIME-10. An empty reference does not hold back default
        // admission, but valid(target) requires a designation.
        let mut required = header.required.clone();
        if !header.asks_valid {
            required
                .retain(|&local| !is_reference(&lower.body.locals, Some(lower.signature), local));
        }
        let body = HookBody::of(
            typed,
            &Lower {
                selected_empty: selects == Selects::None,
                ..*lower
            },
        );
        let mut handler = Self {
            selects,
            guards: Vec::new(),
            scheduled: header.scheduled,
            conditions: header.conditions.clone(),
            body,
        };
        let needs_timer = handler.needs_timer(!inputs.is_empty());
        if timer {
            handler.guards.push(Guard::Woken(if needs_timer {
                Wake::Timer
            } else {
                Wake::Input
            }));
        } else if needs_timer {
            return None;
        }
        // TIME-4. The emitter can elide only the checks it actually made.
        handler
            .guards
            .extend(required.into_iter().map(Guard::Valid));
        for &position in &header.conditions {
            let part = parts[position];
            handler.guards.push(match &part.kind {
                ExprKind::Endpoint {
                    operation: EndpointOperation::Modified,
                    inputs: named,
                } => Guard::Modified(named.as_deref().unwrap_or(inputs).to_vec()),
                _ => Guard::Holds(Box::new(lower.values().value(part))),
            });
        }
        Some(handler)
    }
}

/// Those of a node's temporal inputs `inputs` whose activity a hook of `body`
/// changes with `operation`, `activate` or `passivate` (END-5). An anonymous
/// function numbers its locals apart from the node's: where one holds the
/// operation, every input counts.
fn changed_inputs(inputs: &[usize], body: &Body, operation: EndpointOperation) -> Vec<usize> {
    let mut found = Vec::new();
    walk_statements(&body.statements, &mut |value| {
        if let ExprKind::Endpoint {
            operation: asked,
            inputs: named,
        } = &value.kind
            && *asked == operation
        {
            found.extend_from_slice(named.as_deref().unwrap_or(inputs));
        } else if anonymous_body(value)
            .is_some_and(|inner| changes_activity(&inner.statements, operation))
        {
            found.extend_from_slice(inputs);
        }
    });
    found
}

/// Whether `statements`, or an anonymous function in them, hold `operation`:
/// `activate`, `passivate` (END-5, FN-14) or `invalidate` (END-4).
pub fn changes_activity(statements: &[Stmt], operation: EndpointOperation) -> bool {
    let mut found = false;
    walk_statements(statements, &mut |value| {
        found = found
            || match &value.kind {
                ExprKind::Endpoint {
                    operation: asked, ..
                }
                | ExprKind::PackedEndpoint {
                    operation: asked, ..
                }
                // An anonymous function asks a captured input so.
                | ExprKind::ChildEndpoint {
                    operation: asked, ..
                } => *asked == operation,
                _ => anonymous_body(value)
                    .is_some_and(|inner| changes_activity(&inner.statements, operation)),
            };
    });
    found
}

/// The body of the anonymous function that `value` calls or gives to a call,
/// which a walk of the enclosing statements does not enter (FN-14, FN-17).
fn anonymous_body(value: &Expr) -> Option<&Body> {
    let callee = match &value.kind {
        ExprKind::Call { callee, .. } => callee,
        ExprKind::StaticCallable(callee) => callee.as_ref(),
        _ => return None,
    };
    match callee {
        Callee::Anonymous(function) => Some(&function.body),
        _ => None,
    }
}
