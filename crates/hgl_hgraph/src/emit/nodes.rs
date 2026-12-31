//! Writes temporal functions whose body is a node's (FN-2: state and
//! hooks that run when the node is evaluated) as hgraph static nodes
//! (`<hgraph/types/generated.h>`), and the context every temporal piece
//! is written in. Part of the transpiler, the last stage.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `fn count(value: i64) -> i64 { ... }` | a struct `n_::count::impl_` of the module's namespace, with static `eval`, and `start` and `stop` where it needs them; and a wiring function `w_::count(wiring_, value)`, which its module's header declares, that adds the node to a graph |
//! | A temporal parameter; a `const` one | `::hgraph::In<"value", TS<...>>`, its activity and its validity the node's (TIME-4); `::hgraph::Scalar<"key", T>` |
//! | `state` and `cache` (TIME-6) | members of the node's one `state_type_`, held by hgraph as the node's `State`, each given its first value as the node starts, then bound by reference in each hook |
//! | `inject clock`, `logger`, `global_state` (TIME-8) | the hgraph view of the hook, and the library's capability made from it at the top of the hook (`endpoints`) |
//! | `inject scheduler`, `inject alarm` (TIME-8, TIME-9) | the same, made with the hook it is made in and in every `eval`, and what woke the node read as `eval` is entered, which guards the handlers (`scheduling`) |
//! | `when` handlers (TIME-3) | tested in source order in `eval`, each guarded by what it asks beyond the node's own validity |
//! | `expect` lines (FN-20) | one that reads no input in `start`, before the hook's own statements; one that reads an input in `eval`, before the first handler, under the validity of what it reads (`expectations`) |
//! | `return value`, `out = value` (TIME-7, FN-7) | the value published to the node's output, `out_`, as its temporal form publishes; a `return` then leaves the evaluation |
//! | A generic node (GEN-2) | a struct and a wiring function for each instance `hgl_lower` collects, `n_::i_::record::of_i64::impl_` |
//!
//! What a handler subscribes to and requires is `hgl_lower::nodes`'s, as
//! the analyser read the header. An input every executed handler
//! requires is the node's to require, `InputValidity::Valid`, and hgraph
//! then evaluates the node only once it is valid; one no handler
//! subscribes to is `InputActivity::Passive`.
//!
//! What the `ref` mode of a parameter and the result adds is
//! `references`'s (FN-16). Not written yet, and reported: a read of
//! `out`.

use hgl_analyser::hir::{
    Argument, Body, Callee, EndpointOperation, Expectations, Expr, ExprKind, Hook, Local, Node,
    Stmt, walk_statement_nodes,
};
use hgl_analyser::{Detail, Injectable, LocalKind, Phase, Signature, Type};
use hgl_diagnostics::Location;
use hgl_lower::code::{Call, Endpoint, Lent, Pass};
use hgl_lower::nodes::{self, Demand, Reason, Selects, Timer, When, Work};
use hgl_lower::types::{fixed_list_size, read_whole_all_valid, read_with_children};

use super::Emitter;
use super::expectations::Guard;
use super::forms::Family;
use super::names;
use super::scheduling::{DROPPED_WAKES, DatedWakes, dated_wakes, drop_log};
use super::statements::Scope;
use super::values::INDENT;
use crate::runtime;
use hgl_lower::wire::{Reading, watches_failure};

/// The name of every temporal function's struct, in a namespace of the
/// function's own name (`Placed`): no member it has, `name`, `eval` or
/// `compose`, has the name of the struct, which C++ refuses, whatever the
/// function is called.
pub(super) const IMPLEMENTATION: &str = "impl_";

/// The name of the view of a node's result, `out` (TIME-7).
pub(super) const OUT: &str = "out_";
/// The mark of an evaluation that has invalidated `out` (TIME-7, END-4), in a
/// node whose handlers can both invalidate it and write it.
const INVALIDATED: &str = "invalidated_";
/// `last_modified(out)` as an evaluation begins, in a node whose handlers read
/// it: its own writes do not move it (TIME-9).
const LAST_MODIFIED: &str = "last_modified_";
/// The bundle keeping a projected node's declared endpoint and its
/// externally visible connection (ERR-15).
pub(super) const RESULT_OUT: &str = "result_out_";
/// The scalar that selects which connection the call takes (ERR-15).
pub(super) const RESULT_FORM: &str = "result_form_";
/// A scalar label that a source parameter name cannot match.
const RESULT_FORM_LABEL: &str = "hgl.result.form";

/// The name of the view of a node's state.
pub(super) const STATE: &str = "state_";

/// The name of the node's state as a hook changes it.
const KEPT: &str = "kept_";

/// The state member tracking the first evaluation after `start()` for a
/// node with an active `ref` parameter (TIME-3, TIME-10).
const REF_START_PENDING: &str = "ref_start_pending_";
/// The state member holding the evaluation time of the cycle in which this
/// node started. It scopes [`REF_START_PENDING`] to that cycle so a delayed
/// first evaluation still checks `expect` guards and handlers (TIME-3,
/// TIME-10, FN-20), and tells a [`loss_watches`] that what a producer loses
/// in that cycle the node never had (CTRL-2).
const START_TIME: &str = "start_time_";
/// The `::hgraph::DateTime` hook parameter carrying the current cycle's
/// evaluation time into `start()`, and into `eval()` for
/// [`REF_START_PENDING`], to be kept in or compared with [`START_TIME`].
pub(super) const START_NOW: &str = "start_now_";
/// The `eval()` local, written by [`ref_start_designation`], that holds
/// whether the node's start cycle has an active `ref` parameter's initial
/// designation (TIME-3, TIME-10, FN-20). What woke the node (TIME-11), the
/// startup filter and the wake guards that follow, the designation
/// prologue's and the failure-watched inputs', count it as an input wake,
/// since that designation need not tick (hgl-compiler#2098).
const REF_START_DESIGNATED: &str = "ref_start_designated_";

/// What the code being written is part of, where it is temporal: the
/// emitter holds one while it writes a node's hook, a source's body, a
/// graph, a lifted call's node or an eval's entry, and the families of
/// the dispatch point read it.
pub(super) struct Context {
    /// What is being written.
    pub(super) kind: Kind,
    /// What each local of the body is to the C++ written, by its
    /// position among the body's locals.
    pub(super) roles: Vec<Role>,
    /// The result of the node, where it has one: what a `return` and an
    /// `out =` publish (TIME-7).
    pub(super) result: Option<Type>,
    /// A result published in one of the forms a call can take (ERR-15).
    pub(super) result_forms: Option<ResultForms>,
    /// True where an instance of core's `replay` is written: it yields
    /// the cells a test gives, each of which `nullables` writes whole or
    /// null, so a `delta<T>` it yields is no partial delta (TYPE-16,
    /// TST-5, `nullables::refuses_tuple_delta`).
    pub(super) replay: bool,
    /// Reads performed inside the handlers on physical input endpoints.
    pub(super) input_reads: Vec<Reading>,
    /// True when a source can yield both a delta and a whole value.
    pub(super) mixed_source_delta: bool,
    /// The nodes of a graph's lifted calls written so far, each a struct
    /// written in the graph's own (`graphs`).
    pub(super) lifted: Vec<String>,
    /// The signature of the node whose hook is written, where it is one:
    /// the modes of its parameters and its result, which a family reads
    /// (FN-16, `references`).
    pub(super) signature: Option<Signature>,
    /// What wakes the node beside its inputs, the scheduler or the alarm
    /// it injects (TIME-9), with its injected local ID, which `scheduling` writes.
    pub(super) timer: Option<(Timer, usize)>,
    /// Precomputed duplicate-name flags for the current body (UNIT-10, UNIT-12).
    pub(super) local_names: names::LocalNames,
    /// True while the body of a handler whose header selects
    /// `modified([])` is written, where it is `true` read as a value
    /// (TIME-3, `scheduling`).
    pub(super) selected_empty: bool,
    /// Core's private recorder can write the key reserved for the run's result.
    pub(super) run_recorder: bool,
    /// True in a branch of a `switch_`, whose result hgraph checks against
    /// the switch's output schema at the branch's own terminal.
    pub(super) selection_branch: bool,
    /// SVC-23: shared boundary inputs whose actual use is recorded as
    /// this branch composes its ordinary choices.
    pub(super) traced_inputs: Vec<usize>,
    /// True in a graph's `*_refs_` form that returns its result's value and
    /// designation as a pair (FN-16).
    pub(super) routes_return: bool,
    /// The fixed-list inputs whose delta the node reads, each with a second
    /// `REF` input on the same port that reports a change of list
    /// (TIME-10, TYPE-16e.1, END-3).
    pub(super) observed: Vec<usize>,
    /// Each local that holds the endpoint of a child of a temporal input
    /// (`let row = q[0]`), with the input: a read of the child takes the
    /// designation of the input's list (`observed`).
    pub(super) bound_roots: Vec<(usize, usize)>,
    /// True where the node's handlers can both invalidate `out` and write it:
    /// each write then goes through the evaluation's mark (TIME-7, END-4).
    marks_invalidation: bool,
    /// The inputs whose loss of a value the node watches for, one that
    /// hgraph does not report being a wake all the same (TIME-3, END-4).
    pub(super) loses: Vec<usize>,
}

impl Context {
    /// A context of `kind` for a body of `locals` locals, each plain.
    pub(super) fn new(kind: Kind, locals: usize, local_names: names::LocalNames) -> Context {
        Context {
            kind,
            roles: vec![Role::Plain; locals],
            result: None,
            result_forms: None,
            replay: false,
            input_reads: Vec::new(),
            mixed_source_delta: false,
            lifted: Vec::new(),
            signature: None,
            timer: None,
            local_names,
            selected_empty: false,
            run_recorder: false,
            selection_branch: false,
            traced_inputs: Vec::new(),
            routes_return: false,
            observed: Vec::new(),
            bound_roots: Vec::new(),
            marks_invalidation: false,
            loses: Vec::new(),
        }
    }

    /// The C++ test of whether an input published, switched designation with
    /// something to sample, or lost its value (TIME-3, TIME-10, END-4).
    pub(super) fn input_ticked(&self, body: &Body, local: usize) -> String {
        let library = runtime::NAMESPACE;
        let view = self.local_names.local(&body.locals, local);
        if self.observed.contains(&local) {
            let modified = format!(
                "::{library}::fn_modified({view}, {}, {})",
                names::input_observer(local),
                names::input_held(local)
            );
            if self.loses.contains(&local) {
                format!("({modified} || {}.lost())", names::input_loss(local))
            } else {
                modified
            }
        } else if self.loses.contains(&local) {
            format!("::{library}::ticked({view}, {})", names::input_loss(local))
        } else {
            format!("::{library}::ticked({view})")
        }
    }

    /// The C++ test of whether the input `local` of `body` woke the node:
    /// `input_ticked`, while the input is active (TIME-3).
    pub(super) fn input_woke(&self, body: &Body, local: usize) -> String {
        let library = runtime::NAMESPACE;
        let view = self.local_names.local(&body.locals, local);
        let ticked = self.input_ticked(body, local);
        format!("(::{library}::fn_is_active({view}) && {ticked})")
    }
}

/// The recorded form in which a temporal call exposes its result (ERR-15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ResultForm {
    /// Every outcome is published as data.
    Whole,
    /// Publish the success, or fail this node.
    Value,
    /// Publish the success, or publish a null for failure.
    Nullable,
}

impl ResultForm {
    /// The generated wiring function's distinguishing suffix.
    pub(super) fn suffix(self) -> &'static str {
        match self {
            Self::Whole => "",
            Self::Value => "_result_value_",
            Self::Nullable => "_result_nullable_",
        }
    }

    /// The bundle field exposed as the call's connection.
    fn field(self) -> &'static str {
        match self {
            Self::Whole => "whole",
            Self::Value => "success",
            Self::Nullable => "nullable",
        }
    }

    /// The mode held by the hgraph node's scalar configuration.
    fn mode(self) -> u8 {
        match self {
            Self::Whole => 0,
            Self::Value => 1,
            Self::Nullable => 2,
        }
    }
}

/// The physical output bundle of a fallible node. The node reads its
/// own `out` through the declared result endpoint, independent of the
/// form the call exposes to its consumers.
#[derive(Clone)]
pub(super) struct ResultForms {
    schema: String,
    pub(super) success: Option<Type>,
    nullable: Option<Type>,
}

impl ResultForms {
    /// Build the bundle for the forms supported by this target.
    pub(super) fn of(emitter: &mut Emitter<'_>, result: &Type) -> Option<Self> {
        let Type::Result { value, error } = result else {
            return None;
        };
        if **error != Type::Error {
            return None;
        }
        let whole = emitter.temporal_schema_of(result)?;
        let success_schema = emitter.temporal_schema_of(value);
        // ERR-15: "A success's value, a null included; null for a failure".
        let nullable = Some(match value.as_ref() {
            Type::Nullable(_) => (**value).clone(),
            _ => Type::Nullable(value.clone()),
        });
        let nullable_schema = nullable
            .as_ref()
            .and_then(|ty| emitter.temporal_schema_of(ty));
        if success_schema.is_none() && nullable_schema.is_none() {
            return None;
        }
        let fields = [
            (ResultForm::Whole, Some(whole)),
            (ResultForm::Value, success_schema.clone()),
            (ResultForm::Nullable, nullable_schema.clone()),
        ];
        let fields = fields
            .into_iter()
            .filter_map(|(form, schema)| {
                Some(format!(
                    "::hgraph::Field<\"{}\", {}>",
                    form.field(),
                    schema?
                ))
            })
            .collect::<Vec<_>>()
            .join(", ");
        Some(Self {
            schema: format!("::hgraph::UnNamedTSB<{fields}>"),
            success: success_schema.map(|_| (**value).clone()),
            nullable: nullable.filter(|_| nullable_schema.is_some()),
        })
    }

    /// The output view for one projected form.
    pub(super) fn view(form: ResultForm) -> String {
        format!("{RESULT_OUT}.field<\"{}\">()", form.field())
    }

    /// The eval parameter carrying every result form.
    pub(super) fn output_parameter(&self) -> String {
        format!("::hgraph::Out<{}> {RESULT_OUT}", self.schema)
    }

    /// The eval parameter selecting the form this call takes.
    pub(super) fn mode_parameter() -> String {
        let label = names::string(RESULT_FORM_LABEL);
        format!("::hgraph::Scalar<{label}, ::hgraph::Int> {RESULT_FORM}")
    }

    /// The wired field's position in the bundle schema.
    fn index(&self, form: ResultForm) -> usize {
        match form {
            ResultForm::Whole => 0,
            ResultForm::Value => 1,
            ResultForm::Nullable => 1 + usize::from(self.success.is_some()),
        }
    }
}

/// What is being written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// A hook of a node: `start`, a `when`, or `stop` (TIME-5).
    Hook(Hook),
    /// The body of a source, a coroutine (SOURCE-1).
    Source,
    /// The body of a graph (FN-2).
    Graph,
    /// The `eval` of the node a lifted call is (FN-6).
    Lifted,
    /// The entry of an eval's run (CEVAL-1).
    Entry,
}

/// What a local is to the C++ written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    /// A C++ local of its own name: a `let` or a `var`, a `state` or a
    /// `cache` bound to its place in the node's state, a capability made
    /// at the top of its hook, a `const` parameter given by value.
    Plain,
    /// A temporal input of a node: its hgraph view, named as the
    /// parameter, whose payload is read checked (TIME-1).
    Input,
    /// A `const` parameter of a node: its `hgraph::Scalar`, named as the
    /// parameter, read with `.value()`.
    Config,
    /// `inject out`: the node's output view, [`OUT`].
    Out,
    /// A connection of a graph: an `hgraph::Port`, named as the local.
    Connection,
}

impl Emitter<'_> {
    /// What `local` is to the C++ written: [`Role::Plain`] outside a
    /// temporal context.
    pub(super) fn role(&self, local: usize) -> Role {
        self.temporal
            .as_ref()
            .and_then(|context| context.roles.get(local).copied())
            .unwrap_or(Role::Plain)
    }

    /// What is being written, where it is temporal.
    pub(super) fn kind(&self) -> Option<Kind> {
        self.temporal.as_ref().map(|context| context.kind)
    }

    /// The hgraph view of `local`, of `locals`, where it is an endpoint:
    /// a temporal input, named as it is, or `out`.
    pub(super) fn view(&self, locals: &[Local], local: usize) -> Option<String> {
        match self.role(local) {
            Role::Input => Some(
                self.temporal
                    .as_ref()
                    .expect("a temporal role has a context")
                    .local_names
                    .local(locals, local),
            ),
            Role::Out => Some(OUT.to_string()),
            _ => None,
        }
    }

    /// Writes temporal function `index` of the module: a node, a source
    /// or a graph, as its body describes (FN-2, SOURCE-1), or, for one
    /// with generic parameters, a piece for each of its instances
    /// (GEN-2).
    pub(super) fn temporal_function(&mut self, index: usize) {
        let program = self.program;
        let declared = &program.modules[self.module];
        let at = declared.declarations[index].at;
        let Some(phase) = declared.phases.get(index).copied().flatten() else {
            self.unsupported(at, "a temporal function with no HGL body");
            return;
        };
        let (Some(Detail::Callable(signature)), Some(Some(body))) =
            (declared.details.get(index), declared.bodies.get(index))
        else {
            self.unsupported(at, "a temporal function with no body");
            return;
        };
        let instances = self.instances;
        for instance in instances.declared(self.module, index) {
            if self.declines_instance_expectations(index, instance) {
                // Declined: the piece is broken (FN-20).
            } else if let Some(at) = instance.pack_use {
                self.unsupported(at, "a read of a pack as a whole");
            } else {
                let scope = std::mem::replace(&mut self.candidate_scope, instance.key().scope);
                self.temporal_piece(
                    index,
                    phase,
                    Some(&instance.suffix),
                    &instance.signature,
                    &instance.body,
                );
                self.candidate_scope = scope;
            }
            let piece = self.close();
            self.instanced.push((index, instance.suffix.clone(), piece));
        }
        if instances.instanced(program, self.module, index) {
            return;
        }
        self.temporal_piece(index, phase, None, signature, body);
    }

    /// Writes into the piece the temporal function `index`, or its
    /// instance `instance`, of `signature` and `body`.
    fn temporal_piece(
        &mut self,
        index: usize,
        phase: Phase,
        instance: Option<&str>,
        signature: &Signature,
        body: &Body,
    ) {
        let module = &self.program.modules[self.module];
        let at = module.declarations[index].at;
        // SOURCE-1 and FN-16: writing a source with a `ref` result
        // would need a designation without a temporal input.
        if module.is_source(index) && signature.reference {
            self.unsupported(at, "a `ref` result of a source");
            return;
        }
        // The body's locals start with its parameters, in order.
        let ordered = signature
            .parameters
            .iter()
            .zip(&body.locals)
            .all(|(parameter, local)| {
                parameter.name == local.name && local.kind == LocalKind::Parameter
            });
        if !ordered || body.locals.len() < signature.parameters.len() {
            self.unsupported(
                at,
                "a temporal function whose locals are not its parameters first",
            );
            return;
        }
        let shown = self.described(index, instance, signature, phase, module.is_source(index));
        match phase {
            // SOURCE-1: "A temporal `fn` whose body has a `yield` is a
            // source".
            Phase::Node if module.is_source(index) => {
                self.source(index, instance, signature, body, &shown);
            }
            Phase::Node => self.node(index, instance, signature, body, &shown),
            Phase::Graph => self.graph(index, instance, signature, body, &shown),
        }
    }

    /// What the comment above temporal function `index`, or its instance
    /// `instance`, calls it: its HGL name and signature, what it is, and
    /// where it is declared.
    fn described(
        &self,
        index: usize,
        instance: Option<&str>,
        signature: &Signature,
        phase: Phase,
        source: bool,
    ) -> String {
        let declaration = &self.program.modules[self.module].declarations[index];
        let what = match phase {
            Phase::Node if source => "source",
            Phase::Node => "node",
            Phase::Graph => "graph",
        };
        let instance = instance
            .map(|suffix| format!(", the instance `{suffix}`"))
            .unwrap_or_default();
        format!(
            "{}{signature} ({what}){instance}, {}",
            declaration.name,
            self.place_of(index)
        )
    }

    /// Writes the node `index`, or its instance `instance`, of
    /// `signature` and `body`, which `shown` describes.
    fn node(
        &mut self,
        index: usize,
        instance: Option<&str>,
        signature: &Signature,
        body: &Body,
        shown: &str,
    ) {
        let nodes = self.nodes.declared((self.module, index), instance);
        assert!(!nodes.is_empty(), "a written node was lowered");
        for node in nodes {
            self.node_with_inputs(node, signature, body, shown);
        }
    }

    /// Write the same node with its physical input schemas for one
    /// call's recorded reader forms (ERR-12 and ERR-15).
    fn node_with_inputs(
        &mut self,
        node: &nodes::Node,
        signature: &Signature,
        body: &Body,
        shown: &str,
    ) {
        let index = node.of.declaration.1;
        let instance = node.of.instance.as_deref();
        let program = self.program;
        let declaration = &program.modules[self.module].declarations[index];
        let placed_at = node.at;
        let end = declaration.span().end;
        let local_names = names::LocalNames::of(&body.locals);
        let mut context = Context::new(
            Kind::Hook(Hook::When),
            body.locals.len(),
            local_names.clone(),
        );
        let store_keys = super::store::Keys::of(self, index, signature, body);
        context.run_recorder = store_keys.recorder;
        let result = node.output.as_ref().map(|output| &output.ty);
        let reference = node.output.as_ref().is_some_and(|output| output.reference);
        context.result = result.cloned();
        // FN-16: a reference result publishes a designation.
        let forms = if reference {
            None
        } else {
            result.and_then(|ty| ResultForms::of(self, ty))
        };
        context.result_forms = forms.clone();
        context.signature = Some(signature.clone());
        let mut physical = signature.clone();
        let mut watched = Vec::new();
        // The existing failure watches (#2157) need the original argument
        // order and physical types. Infallible ERR-15 reads come from the node.
        let readers = self.readers;
        if let Some(number) = node.of.reads {
            let variant = readers
                .declared(self.module, index, instance)
                .nth(number)
                .expect("a reader variant");
            for read in variant {
                let reads = if let Some(form) = watches_failure(&read.reads) {
                    watched.push((read.parameter, form));
                    &read.reads
                } else {
                    &node
                        .inputs
                        .iter()
                        .find(|input| input.local == read.parameter)
                        .expect("a reader input")
                        .reads
                };
                physical.parameters[read.parameter].ty = reads[0].input.clone();
                context.input_reads.push(Reading {
                    parameter: read.parameter,
                    reads: reads.clone(),
                });
            }
        }
        // TIME-3, TIME-10, TYPE-16e.1: an observed fixed list can wake its
        // readers on a whole switch and report the delta of that sample.
        // A reader variant keeps its own physical form.
        let observed: Vec<usize> = hgl_lower::nodes::observed_inputs(signature, body)
            .into_iter()
            .filter(|local| {
                !context
                    .input_reads
                    .iter()
                    .any(|read| read.parameter == *local)
            })
            .collect();
        for (role, local) in context.roles.iter_mut().zip(&node.locals) {
            *role = match local.role {
                nodes::Role::Input => Role::Input,
                nodes::Role::Setting => Role::Config,
                nodes::Role::Out => Role::Out,
                _ => Role::Plain,
            };
        }
        // A target may decline an injection before a language refusal.
        let mut injected = Vec::new();
        let before = node
            .refusal
            .map_or(node.injected.len(), |refusal| refusal.after);
        for injection in &node.injected[..before] {
            if injection.kind != Injectable::BufferPool && capability(injection.kind).is_none() {
                let name = &node.locals[injection.local].name;
                self.unsupported(injection.at, &format!("an injected `{name}`"));
                return;
            }
            injected.push(injection.local);
        }
        if let Some(refusal) = node.refusal {
            let reason = match refusal.reason {
                Reason::Beside => "`modified([])` beside another `modified` selector",
                Reason::Statement => "this statement of a node",
            };
            self.unsupported(refusal.at, reason);
            return;
        }
        context.timer = node.timer;
        let states: Vec<_> = node
            .cells
            .iter()
            .map(|cell| (cell.local, cell.first.map(|first| first.value(body))))
            .collect();
        let start = node.start.as_ref().map(|hook| hook.source.block(body));
        let stop = node.stop.as_ref().map(|hook| hook.source.block(body));
        let Work::Handlers(handlers) = &node.work;
        let running: Vec<_> = handlers.iter().map(|handler| handler.typed(body)).collect();
        let expectations = self.expectations_of(index, instance);
        let (starting, evaluated): (Vec<_>, Vec<_>) =
            node.checks.iter().partition(|check| check.reads.is_empty());
        let inputs: Vec<_> = node.inputs.iter().map(|input| input.local).collect();
        let active: Vec<_> = node
            .inputs
            .iter()
            .filter(|input| input.active)
            .map(|input| input.local)
            .collect();
        // TIME-3, TIME-10: hgraph schedules an active REF input on start.
        let filters_ref_start = node
            .inputs
            .iter()
            .any(|input| input.reference && input.active);
        // A failure watch must run before any handler is admitted.
        let valid = node
            .inputs
            .iter()
            .filter(|input| watched.is_empty() && input.required == Demand::Valid)
            .map(|input| input.local)
            .collect();
        // FN-16: the ordinary inputs a `ref` result designates, which the
        // node follows (`references`), and the validity that leaves the
        // node's own.
        let Some(designated) = self.designated_inputs(signature, body) else {
            return;
        };
        let valid = designated.validity(valid);
        // TIME-3, FN-20: hgraph also evaluates a node for what is no wake: a
        // list with no valid position given another size (TIME-7), an input a
        // branch starts with that holds nothing (CTRL-2), an entry with no
        // value given for another (TIME-10). A line that reads an input, and
        // a handler that does not first ask for a wake, would run for it.
        let paused: Vec<_> = node
            .inputs
            .iter()
            .filter(|input| input.paused)
            .map(|input| input.local)
            .collect();
        let runs_unasked = !evaluated.is_empty()
            || running
                .iter()
                .any(|handler| !asks_for_a_wake(handler.header, &paused));
        // The inputs that can wake it, now or once a hook activates them.
        let waking: Vec<_> = node
            .inputs
            .iter()
            .filter(|input| input.active || input.switched)
            .map(|input| input.local)
            .collect();
        // TIME-3, END-4: a node that asks what woke it keeps the validity of
        // each input that can wake it and be evaluated while not valid.
        if runs_unasked
            || context.timer.is_some()
            || filters_ref_start
            || designated.holds()
            || !watched.is_empty()
            || observed.iter().any(|local| waking.contains(local))
        {
            context.loses = waking
                .iter()
                .copied()
                .filter(|local| !valid.contains(local))
                .collect();
        }
        // END-7: hgraph calls a dictionary valid whose entries have only the
        // size of a list. `eval` asks it once a wake is sure, as that can
        // take a walk of the entries.
        let (vacant, whole): (Vec<usize>, Vec<usize>) = valid.iter().partition(|&&local| {
            let parameter = &physical.parameters[local];
            !parameter.reference && holds_sized_entries(program, &parameter.ty)
        });
        // TIME-4: the node's own validity, asked by hgraph before `eval`, or
        // in it after the losses are seen: one that comes while another input
        // holds the node back is no loss later.
        let (asked, admitted): (&[usize], &[usize]) = if context.loses.is_empty() {
            (&valid, &[])
        } else {
            (&[], &whole)
        };
        // The node's parameters as hgraph's views, in the order of the
        // signature: the order `wire` gives them in; then the inputs it
        // follows the designations of.
        let Some(mut parameters) =
            self.node_parameters(&physical, body, &local_names, &active, asked)
        else {
            return;
        };
        parameters.extend(designated.parameters());
        let indent = INDENT.repeat(2);
        let mut checks = String::new();
        for &(local, form) in &watched {
            let parameter = &physical.parameters[local];
            let Some(schema) = self.temporal_schema(&parameter.ty, form.last().unwrap().at) else {
                return;
            };
            let view = names::input_watch(local);
            // The extra subscription sees failures on passive inputs.
            // A successful observation does not wake a handler.
            parameters.push(format!(
                "::hgraph::In<\"hgl.failure.input.{local}\", {schema}, ::hgraph::InputValidity::Unchecked> {view}"
            ));
            checks.push_str(&self.check_read_tick(form, &view, &indent));
        }
        // The observers `start` subscribes, those of the lists a handler
        // subscribes to.
        let mut subscribed: Vec<(usize, String)> = Vec::new();
        for &local in &observed {
            let parameter = &physical.parameters[local];
            let Some(schema) = self.temporal_schema(&parameter.ty, parameter.at) else {
                return;
            };
            // Passive and unchecked: a quiet or invalid list does not hold the
            // node back, and hgraph schedules no node at start for an active
            // `REF` input (`static_node_core.h`), where nothing may be
            // designated yet.
            let declared = format!(
                "::hgraph::In<\"hgl.designation.input.{local}\", ::hgraph::REF<{schema}>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> {}",
                names::input_observer(local)
            );
            parameters.push(declared.clone());
            if active.contains(&local) {
                subscribed.push((local, declared));
            }
        }
        for &local in &observed {
            // The count of designations, from a node of the runtime's that
            // counts each (`DesignationCount`): the list's designation keeps no
            // history, and this node may first evaluate after it was made.
            parameters.push(format!(
                "::hgraph::In<\"hgl.designation.count.{local}\", ::hgraph::TS<::hgraph::Int>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> {}",
                names::input_count(local)
            ));
        }
        let output = if let Some(forms) = &forms {
            Some(forms.output_parameter())
        } else {
            match result {
                Some(result) => match self.endpoint_schema(result, reference, placed_at) {
                    Some(schema) => Some(format!("::hgraph::Out<{schema}> {OUT}")),
                    None => return,
                },
                None => None,
            }
        };
        // The one struct of the node's persistent state (TIME-6, TIME-8).
        let dated = if context.timer.is_some() {
            dated_wakes(
                program,
                self.instances,
                &states,
                start.map_or(&[][..], |(statements, _)| statements),
                &running,
                stop.map_or(&[][..], |(statements, _)| statements),
            )
        } else {
            DatedWakes::default()
        };
        let tracks_drops = dated.any();
        let mut members = String::new();
        for (local, _) in &states {
            let declared = &body.locals[*local];
            let Some(ty) = self.written_type(&declared.ty, declared.at) else {
                return;
            };
            members.push_str(&format!(
                "{INDENT}{INDENT}{ty} {}{{}};\n",
                local_names.local(&body.locals, *local)
            ));
        }
        members.push_str(&designated.members());
        if filters_ref_start {
            members.push_str(&format!(
                "{indent}// TIME-3, TIME-10: true until the first evaluation in the start cycle.\n\
                 {indent}bool {REF_START_PENDING}{{true}};\n"
            ));
        }
        // Where the node asks when it started.
        let dates_start = filters_ref_start || !context.loses.is_empty();
        if dates_start {
            members.push_str(&format!(
                "{indent}// The cycle the node started in (CTRL-2).\n\
                 {indent}::hgraph::DateTime {START_TIME}{{}};\n"
            ));
        }
        if tracks_drops {
            let library = runtime::NAMESPACE;
            members.push_str(&format!(
                "{indent}::{library}::DroppedWakes {DROPPED_WAKES}{{}};\n"
            ));
        }
        if !context.loses.is_empty() {
            members.push_str(&format!(
                "{indent}// TIME-3, END-4: what is kept of each input as an evaluation ends.\n"
            ));
            for &local in &context.loses {
                members.push_str(&format!(
                    "{indent}::{}::InputRecord {}{{}};\n",
                    runtime::NAMESPACE,
                    names::input_was_valid(local)
                ));
            }
        }
        let user_state = !states.is_empty()
            || designated.holds()
            || filters_ref_start
            || !context.loses.is_empty();
        let held = user_state || tracks_drops;
        let mut placed = Placed::of(program, self.module, index, instance);
        if let Some(number) = node.of.reads {
            placed.add_input_variant(number);
        }
        let qualified = placed.qualified(program, self.module);
        let mut text = format!("// {shown}\nstruct {IMPLEMENTATION}\n{{\n");
        text.push_str(&format!(
            "{INDENT}static constexpr auto name = {};\n",
            names::string(&placed.display(program, self.module))
        ));
        if held {
            text.push_str(&format!(
                "\n{INDENT}// The node's `state` and `cache` (TIME-6).\n{INDENT}struct state_type_\n{INDENT}{{\n{members}{INDENT}}};\n"
            ));
        }
        let Some(prepare) = store_keys.prepare(self, signature, body) else {
            return;
        };
        text.push_str(&prepare);
        let mut configs: Vec<String> = node
            .settings
            .iter()
            .map(|&local| parameters[local].clone())
            .collect();
        let core_site = placed.core_site(self);
        if (placed.caller || forms.is_some()) && self.position.is_some() {
            configs.push(Placed::CALLER.to_string());
            parameters.push(Placed::CALLER.to_string());
        }
        let state_parameter = format!("::hgraph::State<state_type_> {STATE}");
        // `start`: the state's first values, then the hook's statements
        // (TIME-5: "Start follows initialization").
        if held || start.is_some() || !starting.is_empty() || !subscribed.is_empty() {
            let (statements, at) = start.unwrap_or((&[], placed_at));
            let mut hook = configs;
            let mut written = String::new();
            if held {
                hook.push(state_parameter.clone());
                written.push_str(&format!("{INDENT}{INDENT}{STATE}.set(state_type_{{}});\n"));
            }
            // TIME-3, TIME-10: subscribed here, a later designation wakes the
            // node, though nothing under the list publishes.
            for (local, declared) in &subscribed {
                hook.push(declared.clone());
                written.push_str(&format!(
                    "{INDENT}{INDENT}::{}::fn_activate({});\n",
                    runtime::NAMESPACE,
                    names::input_observer(*local)
                ));
            }
            written.push_str(&prologue(body, &local_names, &states));
            if dates_start {
                hook.push(format!("::hgraph::DateTime {START_NOW}"));
                let target = if !states.is_empty() {
                    format!("{KEPT}.{START_TIME}")
                } else {
                    format!("{STATE}.modify().{START_TIME}")
                };
                written.push_str(&format!("{INDENT}{INDENT}{target} = {START_NOW};\n"));
            }
            // TIME-6: "Cache is reconstructible node-local value data,
            // initialized on every start"; a `state` is given its first
            // value as the node starts too, since no state is restored.
            // An initializer may read a capability, which is made first.
            let initialized: Vec<Stmt> = states
                .iter()
                .filter_map(|(local, value)| {
                    value.map(|value| Stmt::Assign {
                        local: *local,
                        operator: None,
                        value: value.clone(),
                        at: body.locals[*local].at,
                    })
                })
                .collect();
            let used: Vec<Stmt> = initialized.iter().chain(statements).cloned().collect();
            let Some(made) = self.capabilities(
                (body, &local_names),
                &injected,
                &used,
                Hook::Start,
                dated.start,
                &mut hook,
            ) else {
                return;
            };
            written.push_str(&made);
            context.kind = Kind::Hook(Hook::Start);
            let mut scope = Scope::with_names(program, body, local_names.clone());
            self.in_context(&mut context, |emitter| {
                emitter.statements(&mut scope, &initialized, 2, &mut written);
            });
            // FN-20: "In a node, a line that reads no input is checked
            // once, as the node starts, before the `start` hook's own
            // statements."
            if let Some(expectations) = expectations
                && !starting.is_empty()
            {
                let guards: Vec<Guard> = starting
                    .iter()
                    .map(|check| Guard::always(&check.line))
                    .collect();
                self.node_guards(&context, expectations, &local_names, &guards, &mut written);
            }
            self.in_context(&mut context, |emitter| {
                if let Some(hook) = &node.start {
                    emitter.code_block(&mut scope, &hook.code, 2, &mut written);
                }
            });
            let closing = self.debug_end(at, at.span.end, format!("{INDENT}}}\n"));
            text.push_str(&format!(
                "\n{INDENT}static void start({})\n{INDENT}{{\n{core_site}{written}{closing}",
                maybe_unused(&hook)
            ));
        }
        // `eval`: each handler in source order (TIME-3).
        let mut hook = parameters.clone();
        if user_state {
            hook.push(state_parameter.clone());
        }
        if let Some(output) = &output {
            hook.push(output.clone());
        }
        // Ahead of `checks`, which can fail the evaluation.
        let mut written = loss_watches(&context, body);
        let require = |locals: &[usize]| {
            if locals.is_empty() {
                return String::new();
            }
            let library = runtime::NAMESPACE;
            let held: Vec<String> = locals
                .iter()
                .map(|&local| {
                    let view = local_names.local(&body.locals, local);
                    format!("::{library}::fn_valid({view})")
                })
                .collect();
            format!(
                "{indent}// TIME-4: what every handler requires.\n\
                 {indent}if (!({})) return;\n",
                held.join(" && ")
            )
        };
        written.push_str(&require(admitted));
        written.push_str(&checks);
        written.push_str(&prologue(body, &local_names, &states));
        if forms.is_some() {
            hook.push(ResultForms::mode_parameter());
            let declared = ResultForms::view(ResultForm::Whole);
            written.push_str(&format!(
                "{INDENT}{INDENT}[[maybe_unused]] const auto {OUT} = {declared};\n"
            ));
        }
        let all: Vec<Stmt> = running
            .iter()
            .flat_map(|handler| {
                let mut used: Vec<Stmt> = handler.body.to_vec();
                used.extend(
                    handler
                        .conditions
                        .iter()
                        .map(|condition| Stmt::Expr((*condition).clone())),
                );
                used
            })
            .collect();
        // The scheduler or alarm records whether a wake is due on entry.
        // For an alarm an input wake takes precedence (TIME-11).
        let Some(made) = self.capabilities(
            (body, &local_names),
            &injected,
            &all,
            Hook::When,
            dated.evaluation,
            &mut hook,
        ) else {
            return;
        };
        written.push_str(&made);
        // TIME-3, TIME-10, FN-20: the start cycle's initial designation of
        // an active `ref` wakes the node as a tick does, for the alarm's
        // precedence (TIME-11), the startup filter and the guards below
        // (hgl-compiler#2098).
        let start_designated = filters_ref_start.then_some(REF_START_DESIGNATED);
        if filters_ref_start {
            hook.push(format!("::hgraph::DateTime {START_NOW}"));
            written.push_str(&ref_start_designation(
                &inputs,
                &active,
                signature,
                body,
                &local_names,
                !states.is_empty(),
            ));
        }
        // The observers are available to every wake guard in this evaluation.
        written.push_str(&held_declarations(&observed, &indent));
        context.observed = observed.clone();
        written.push_str(&super::scheduling::woken(
            &context,
            body,
            &inputs,
            start_designated,
        ));
        if filters_ref_start {
            written.push_str(&ref_start_filter(
                &waking,
                body,
                &context,
                context.timer.is_some(),
                !states.is_empty(),
            ));
        }
        let mut also_woken = Vec::new();
        if context.timer.is_some() {
            also_woken.push(super::scheduling::TIMER_WOKE.to_string());
        }
        also_woken.extend(start_designated.map(str::to_string));
        written.push_str(&self.designation_prologue(
            &designated,
            body,
            &context,
            &inputs,
            &active,
            &also_woken,
        ));
        // TIME-3, END-7: a struct, tuple or fixed list can stay valid on
        // one part while another changes binding or size without ticking.
        // A growing list or dictionary can also stay valid through a resize
        // inside a row or entry.
        // Such an input needs a wake test even where it needs no loss record.
        // So does the validity asked after it, also ahead of a handler that
        // asks for its wake itself.
        // A node following a designation asked in `designation_prologue`.
        let runs_quiet = runs_unasked
            && (!context.loses.is_empty()
                || waking
                    .iter()
                    .any(|&local| needs_wake_check(program, &physical.parameters[local].ty)));
        let needs_wake = !designated.holds() && (runs_quiet || !vacant.is_empty());
        if !watched.is_empty() || needs_wake {
            let mut wakes = also_woken.clone();
            wakes.extend(waking.iter().map(|&local| context.input_woke(body, local)));
            let woke = if wakes.is_empty() {
                "false".to_string()
            } else {
                wakes.join(" || ")
            };
            written.push_str(&format!("{indent}if (!({woke})) return;\n"));
        } else {
            // The full wake test above already covers observer callbacks.
            written.push_str(&observer_wake_filter(&waking, &also_woken, body, &context));
        }
        written.push_str(&require(&vacant));
        context.bound_roots = hgl_lower::nodes::bound_roots(body);
        context.kind = Kind::Hook(Hook::When);
        // FN-20: "A line that reads an input is checked each time the
        // node evaluates, before its first `when` condition (TIME-3) ...
        // where every input it reads is valid, and `all_valid` where that
        // is a struct, a tuple, a fixed list or a window (FN-12), and is
        // passed over in an evaluation where one is not." An input is read
        // "as the argument of a lifted function is": one with children
        // where no struct, tuple, fixed list or window in it, however deep,
        // is valid and not all valid (core's LIFT-11). A position of an
        // unsized list that holds no value is read as TIME-1's table has
        // it (FN-12): NaN for an `f64`, null for a `T?`, and a failure,
        // `value.unset_read`, for any other element type.
        if let Some(expectations) = expectations
            && !evaluated.is_empty()
        {
            let library = runtime::NAMESPACE;
            let mut guards: Vec<Guard> = Vec::new();
            for check in evaluated {
                let line = &check.line;
                let mut admitted = Vec::new();
                let mut bound = Vec::new();
                for &local in &check.reads {
                    let view = local_names.local(&body.locals, local);
                    let parameter = &signature.parameters[local];
                    // ERR-12, ERR-15: an input given through a reader (a
                    // `result` or a nullable read as its payload) is the
                    // physical input, converted by the reader's chain.
                    let reader = context
                        .input_reads
                        .iter()
                        .find(|reading| reading.parameter == local);
                    let physical = reader.map_or(&parameter.ty, |form| &form.reads[0].input);
                    let whole = read_with_children(program, physical);
                    let valid = if whole { "fn_admitted" } else { "fn_valid" };
                    admitted.push(format!("::{library}::{valid}({view})"));
                    // FN-12: the line reads the value the input holds, as a
                    // lifted argument is passed: a dictionary's missing key
                    // and a list's position as an ordinary value's are.
                    if !parameter.reference {
                        let mut value = self.temporal_read(physical, &view, line.at);
                        if let Some(form) = reader {
                            value = self.apply_reader_chain(&form.reads, &value);
                            if let Some(Type::Nullable(payload)) =
                                form.reads.last().map(|last| &last.ty)
                                && **payload == parameter.ty
                            {
                                value = format!("(*({value}))");
                            }
                        }
                        bound.push((local, value));
                    }
                }
                guards.push(Guard {
                    admitted,
                    bound,
                    ..Guard::always(line)
                });
            }
            self.node_guards(&context, expectations, &local_names, &guards, &mut written);
        }
        context.marks_invalidation = marks_invalidation(program, &context.roles, &running);
        if context.marks_invalidation {
            written.push_str(&format!(
                "{indent}// TIME-7, END-4: a write that would make `out` valid again fails.\n\
                 {indent}::{}::Invalidation {INVALIDATED};\n",
                runtime::NAMESPACE
            ));
        }
        if reads_last_modified(&context.roles, &running) {
            written.push_str(&format!(
                "{indent}// TIME-9: the node's own writes do not move it.\n\
                 {indent}const auto {LAST_MODIFIED} = ::{}::fn_last_modified({OUT});\n",
                runtime::NAMESPACE
            ));
        }
        let mut handlers = String::new();
        for handler in &running {
            if !self.handler(&mut context, body, &valid, handler, &mut handlers) {
                return;
            }
        }
        // END-5: a result's form may hold what the evaluation publishes,
        // and publish it once the handlers have run.
        match result {
            Some(result) => {
                let mut evaluated = String::new();
                self.in_context(&mut context, |emitter| {
                    evaluated = emitter.evaluation(result, &running, &handlers);
                });
                written.push_str(&evaluated);
            }
            None => written.push_str(&handlers),
        }
        if tracks_drops && !user_state {
            // hgraph can allocate lifecycle state without supplying a
            // State argument to eval. Only a confirmed drop changes it.
            let signature = hook
                .iter()
                .map(|parameter| {
                    parameter
                        .rsplit_once(' ')
                        .expect("emitted parameter name")
                        .0
                })
                .chain(std::iter::once("::hgraph::State<state_type_>"))
                .collect::<Vec<_>>()
                .join(", ");
            text.push_str(&format!(
                "\n{INDENT}using signature_args = ::std::tuple<{signature}>;\n"
            ));
        }
        let closing = self.debug_end(placed_at, end, format!("{INDENT}}}\n"));
        text.push_str(&format!(
            "\n{INDENT}static void eval({})\n{INDENT}{{\n{core_site}{written}{closing}",
            maybe_unused(&hook)
        ));
        // `stop` (TIME-5), given the node's parameters, its state, and
        // its output where it reads it (TIME-7: "`out` is read in a `when`
        // and in `stop`").
        if stop.is_some() || tracks_drops {
            let core_site = if stop.is_some() { core_site } else { "" };
            let statements = stop.map_or(&[][..], |(statements, _)| statements);
            let mut hook = if stop.is_some() {
                parameters.clone()
            } else {
                Vec::new()
            };
            if stop.is_some() && user_state {
                hook.push(state_parameter.clone());
            }
            let reads_output =
                reads_out(statements, |id| context.roles.get(id) == Some(&Role::Out));
            if let Some(output) = &output
                && reads_output
            {
                hook.push(output.clone());
            }
            let mut written = if stop.is_some() {
                prologue(body, &local_names, &states)
            } else {
                String::new()
            };
            if forms.is_some() && reads_output {
                let declared = ResultForms::view(ResultForm::Whole);
                written.push_str(&format!(
                    "{INDENT}{INDENT}[[maybe_unused]] const auto {OUT} = {declared};\n"
                ));
            }
            let Some(made) = self.capabilities(
                (body, &local_names),
                &injected,
                statements,
                Hook::Stop,
                dated.stop,
                &mut hook,
            ) else {
                return;
            };
            written.push_str(&made);
            if tracks_drops {
                let log = drop_log(&mut hook);
                if stop.is_some() {
                    let library = runtime::NAMESPACE;
                    written.push_str(&format!(
                        "{indent}const ::{library}::DroppedWakeReport wake_report_{{{log}}};\n"
                    ));
                } else {
                    written.push_str(&format!("{indent}{log}.finish();\n"));
                }
            }
            context.kind = Kind::Hook(Hook::Stop);
            // TIME-5, TIME-10: a stop reads the delta as the last evaluation
            // did, with the observers it is given. A stop the compiler makes
            // (to finish the drop log) is given no input parameters, so no
            // observers either.
            if stop.is_some() {
                written.push_str(&held_declarations(&observed, &indent));
            }
            let mut scope = Scope::with_names(program, body, local_names.clone());
            self.in_context(&mut context, |emitter| {
                if let Some(hook) = &node.stop {
                    emitter.code_block(&mut scope, &hook.code, 2, &mut written);
                }
            });
            let mut closing = format!("{INDENT}}}\n");
            if let Some((_, at)) = stop {
                closing = self.debug_end(at, at.span.end, closing);
            }
            text.push_str(&format!(
                "\n{INDENT}static void stop({})\n{INDENT}{{\n{core_site}{written}{closing}",
                maybe_unused(&hook)
            ));
        }
        text.push_str("};\n");
        let mut whole = nested(&placed.structs, &text);
        if held {
            let reader = node.of.reads;
            let registered = placed.state_name(program, self.module, index, reader);
            whole.push_str(&registration(
                program,
                self.module,
                &format!("{qualified}::state_type_"),
                &registered,
            ));
        }
        let watched: Vec<usize> = watched.iter().map(|&(local, _)| local).collect();
        let Some((prototype, wiring)) = self.node_wiring(
            &physical,
            &placed,
            shown,
            body,
            forms.as_ref(),
            (&watched, &observed),
        ) else {
            return;
        };
        whole.push_str(&wiring);
        self.piece.declaration.push_str(&prototype);
        self.piece.text.push_str(&whole);
    }

    /// Writes into `text` the guards of a node's `expect` lines (FN-20),
    /// in the hook that `context` is written for, each line's condition
    /// read as the hook reads the node's parameters: "A parameter is its
    /// value there, in a node and a graph as in a value function".
    /// `local_names` names the body's locals.
    pub(super) fn node_guards(
        &mut self,
        context: &Context,
        expectations: &Expectations,
        local_names: &names::LocalNames,
        guards: &[Guard<'_>],
        text: &mut String,
    ) {
        let parameters = context
            .signature
            .as_ref()
            .map_or(0, |signature| signature.parameters.len());
        let names =
            names::LocalNames::with_parameters(local_names, parameters, &expectations.locals);
        // A condition's locals are the parameters, then its own `let`s,
        // which are plain.
        let mut guarded = Context::new(context.kind, expectations.locals.len(), names.clone());
        for (role, &outer) in guarded
            .roles
            .iter_mut()
            .zip(&context.roles)
            .take(parameters)
        {
            *role = outer;
        }
        // FN-12: an input a line reads is its value there (`Guard::bound`).
        for guard in guards {
            for &(local, _) in &guard.bound {
                guarded.roles[local] = Role::Plain;
            }
        }
        guarded.signature = context.signature.clone();
        guarded.observed = context.observed.clone();
        guarded.bound_roots = context.bound_roots.clone();
        // A bound input's reader has run where it was bound.
        guarded.input_reads = context
            .input_reads
            .iter()
            .filter(|reading| {
                !guards.iter().any(|guard| {
                    guard
                        .bound
                        .iter()
                        .any(|&(local, _)| local == reading.parameter)
                })
            })
            .cloned()
            .collect();
        self.in_context(&mut guarded, |emitter| {
            emitter.guards(expectations, guards, &names, None, 2, text);
        });
    }

    /// The parameters of a node's `eval`, in the order of `signature`:
    /// each temporal one an `hgraph::In` of its temporal form, `Passive`
    /// where no handler subscribes to it and `Unchecked` where the node
    /// does not require it (`active`, `valid`), and each `const` one an
    /// `hgraph::Scalar`. Core's nodes for `invalid: .identity` run with one
    /// operand alone because both are `Unchecked` (OPS-9). A configuration
    /// parameter stands before those of the parentheses (FN-18). `None` where a type is not written yet, which is
    /// reported.
    pub(super) fn node_parameters(
        &mut self,
        signature: &Signature,
        body: &Body,
        local_names: &names::LocalNames,
        active: &[usize],
        valid: &[usize],
    ) -> Option<Vec<String>> {
        let mut written = Vec::new();
        for (local, parameter) in signature.parameters.iter().enumerate() {
            let name = local_names.local(&body.locals, local);
            let label = names::string(&parameter.name);
            if parameter.constant {
                let ty = self.written_type(&parameter.ty, parameter.at)?;
                // FN-1: as hgraph holds a configuration (`configuration`).
                let held = super::configuration::held(self.program, &parameter.ty, &ty);
                written.push(format!("::hgraph::Scalar<{label}, {held}> {name}"));
                continue;
            }
            let schema = self.endpoint_schema(&parameter.ty, parameter.reference, parameter.at)?;
            let mut policies = String::new();
            if !active.contains(&local) {
                policies.push_str(", ::hgraph::InputActivity::Passive");
            }
            if !valid.contains(&local) {
                policies.push_str(", ::hgraph::InputValidity::Unchecked");
            }
            written.push(format!("::hgraph::In<{label}, {schema}{policies}> {name}"));
        }
        Some(written)
    }

    /// Runs `write` with `context` as the emitter's, and the emitter's
    /// own again after it.
    pub(super) fn in_context(&mut self, context: &mut Context, write: impl FnOnce(&mut Self)) {
        let placeholder = Context::new(context.kind, 0, names::LocalNames::default());
        let outer = self
            .temporal
            .replace(std::mem::replace(context, placeholder));
        write(self);
        if let Some(inner) = self.temporal.take() {
            *context = inner;
        }
        self.temporal = outer;
    }

    /// The capabilities of `injected` that `statements` use, plus the timer
    /// in an evaluation, each made at the top of its hook,
    /// `hook`, from the view hgraph gives it, which is added to
    /// `parameters` (TIME-8). `None` where one is not written yet, which
    /// is reported.
    pub(super) fn capabilities(
        &mut self,
        (body, local_names): (&Body, &names::LocalNames),
        injected: &[usize],
        statements: &[Stmt],
        hook: Hook,
        dated: bool,
        parameters: &mut Vec<String>,
    ) -> Option<String> {
        let mut written = String::new();
        for &local in injected {
            let name = &body.locals[local].name;
            let kind = body.locals[local].kind.injected();
            if !uses(statements, local)
                && !(hook == Hook::When && kind.and_then(Timer::of).is_some())
            {
                continue;
            }
            // TIME-13: "`buffer_pool` is the run's own buffer pool", which the
            // library has and no view of hgraph's gives.
            if kind == Some(Injectable::BufferPool) {
                let library = runtime::NAMESPACE;
                written.push_str(&format!(
                    "{INDENT}{INDENT}const ::{library}::BufferPool {} = ::{library}::run_pools::own();\n",
                    local_names.local(&body.locals, local)
                ));
                continue;
            }
            let Some((view, made)) = kind.and_then(capability) else {
                self.unsupported(body.locals[local].at, &format!("an injected `{name}`"));
                return None;
            };
            let parameter = names::temporary("capability", local);
            parameters.push(format!("{view} {parameter}"));
            written.push_str(&format!(
                "{INDENT}{INDENT}[[maybe_unused]] const {made} {}{{{parameter}{}}};\n",
                local_names.local(&body.locals, local),
                kind.map_or_else(String::new, |kind| super::scheduling::made_in(
                    kind, hook, dated, parameters
                ))
            ));
        }
        Some(written)
    }

    /// Writes the `when` handler `handler`, of the node
    /// whose temporal inputs are `inputs` and which requires `valid`
    /// itself, into `text`: its body, under a guard of what it asks
    /// beyond that (TIME-3, TIME-4). False where something is not
    /// written yet, which is reported.
    fn handler(
        &mut self,
        context: &mut Context,
        body: &Body,
        valid: &[usize],
        handler: &When,
        text: &mut String,
    ) -> bool {
        let indent = INDENT.repeat(2);
        let at = handler.header.body.source.at;
        let mut guards: Vec<String> = Vec::new();
        let mut scope = Scope::with_names(self.program, body, context.local_names.clone());
        let mut written = String::new();
        let mut broken = false;
        self.in_context(context, |emitter| {
            // TIME-3, TIME-4. Only elide validity already tested by hgraph.
            for guard in &handler.header.guards {
                match guard {
                    nodes::Guard::Woken(wake) => {
                        guards.push(super::scheduling::wake_guard(*wake).to_string())
                    }
                    nodes::Guard::Valid(local) => {
                        if valid.contains(local) {
                            continue;
                        }
                        match emitter.view(&body.locals, *local) {
                            Some(view) => {
                                guards.push(format!("::{}::fn_valid({view})", runtime::NAMESPACE))
                            }
                            None => {
                                emitter.unsupported(at, "a handler that requires this valid");
                                broken = true;
                            }
                        }
                    }
                    nodes::Guard::Modified(named) => {
                        let publications: Vec<String> = named
                            .iter()
                            .filter_map(|&local| Some((local, emitter.view(&body.locals, local)?)))
                            .map(|(local, view)| emitter.modified_test(local, &view))
                            .collect();
                        guards.push(match publications.as_slice() {
                            [] => "false".to_string(),
                            [one] => one.clone(),
                            several => format!("({})", several.join(" || ")),
                        });
                    }
                    nodes::Guard::Holds(condition) => {
                        let before = scope.before.len();
                        let guard = emitter.code_value(&mut scope, condition);
                        if scope.before.len() != before {
                            emitter.unsupported(
                                condition.at,
                                "a handler's condition that runs statements before it",
                            );
                            broken = true;
                        }
                        guards.push(guard);
                    }
                }
            }
            // TIME-3: "In that handler's body `modified([])`, as a bool, is
            // true" where its header selects it (`scheduling`).
            if let Some(current) = emitter.temporal.as_mut() {
                current.selected_empty = matches!(handler.header.selects, Selects::None);
            }
            emitter.code_block(&mut scope, &handler.header.body.code, 3, &mut written);
            if let Some(current) = emitter.temporal.as_mut() {
                current.selected_empty = false;
            }
        });
        if broken {
            return false;
        }
        let line = self.line_of(at);
        text.push_str(&format!("{indent}// when, line {line} (TIME-3)\n"));
        let closing = self.debug_end(at, at.span.end, format!("{indent}}}\n"));
        if guards.is_empty() {
            text.push_str(&format!("{indent}{{\n{written}{closing}"));
        } else {
            let guarded = format!(
                "{indent}if ({})\n{indent}{{\n{written}{closing}",
                guards.join(" && ")
            );
            // The HGL file and line of the handler, which a failure of its
            // condition names, on each line of it that no statement of its
            // body numbers (`stamped`).
            match self.line_directive(at) {
                Some(directive) => text.push_str(&super::stamped(&directive, &guarded)),
                None => text.push_str(&guarded),
            }
        }
        true
    }

    /// The line, counted from 1, that `at` is on in its own file, read from
    /// the analysed program's `hgl_source` line table. The file may be another
    /// module's: an instance holds the callback its caller wrote (FN-14).
    /// Returns `0` for a file that is not among the analysed inputs.
    pub(super) fn line_of(&self, at: Location) -> usize {
        self.program.line_of(at).unwrap_or(0)
    }

    /// The wiring function of the temporal function `placed`, of
    /// `signature`, whose body is `body`: its prototype, for the module's
    /// header, in the namespace of the wiring functions, and its
    /// definition, which calls `wired` with the wiring and each of its
    /// parameters in order. `None` where a type is not written yet, which
    /// is reported.
    pub(super) fn wiring_function(
        &mut self,
        signature: &Signature,
        placed: &Placed,
        shown: &str,
        wired: &str,
        body: &Body,
    ) -> Option<(String, String)> {
        self.wiring_function_in_form(signature, placed, shown, body, (wired, None), (&[], &[]))
    }

    /// Write the ordinary wiring function and the available result
    /// projections for a node or a source (ERR-15).
    pub(super) fn node_wiring(
        &mut self,
        signature: &Signature,
        placed: &Placed,
        shown: &str,
        body: &Body,
        forms: Option<&ResultForms>,
        extra: (&[usize], &[usize]),
    ) -> Option<(String, String)> {
        let qualified = placed.qualified(self.program, self.module);
        let wired = format!("::hgraph::wire<{qualified}>");
        let (mut declarations, mut definitions) = self.wiring_function_in_form(
            signature,
            placed,
            shown,
            body,
            (&wired, forms.map(|forms| (forms, ResultForm::Whole))),
            extra,
        )?;
        if let Some(forms) = forms {
            for (form, ty) in [
                (ResultForm::Value, &forms.success),
                (ResultForm::Nullable, &forms.nullable),
            ] {
                let Some(ty) = ty else {
                    continue;
                };
                let mut selected = placed.clone();
                selected.name.push_str(form.suffix());
                let signature = Signature {
                    result: Some(ty.clone()),
                    ..signature.clone()
                };
                let (declaration, definition) = self.wiring_function_in_form(
                    &signature,
                    &selected,
                    shown,
                    body,
                    (&wired, Some((forms, form))),
                    extra,
                )?;
                declarations.push_str(&declaration);
                definitions.push_str(&definition);
            }
        }
        Some((declarations, definitions))
    }

    /// The wiring function that selects an output field of a fallible
    /// node, or wires a function with an ordinary output.
    fn wiring_function_in_form(
        &mut self,
        signature: &Signature,
        placed: &Placed,
        shown: &str,
        body: &Body,
        (wired, form): (&str, Option<(&ResultForms, ResultForm)>),
        (watched, observed): (&[usize], &[usize]),
    ) -> Option<(String, String)> {
        use super::graphs::{CALL_SITE, CALL_SITE_DEFAULT, CALL_SITE_PARAMETER};

        let program = self.program;
        let mut parameters = vec![format!("::hgraph::Wiring& {}", super::graphs::WIRING)];
        let mut given = vec![super::graphs::WIRING.to_string()];
        let mut wired_arguments: Vec<(Option<String>, String)> = Vec::new();
        // FN-16, TIME-10: emit a separate `*_refs_` helper when a node's `ref`
        // result follows a child of a `ref` parameter (or whole follower), so
        // callers with dual-routed inputs can supply the original `REF` port
        // to the node input and the value port to its follower(s) without
        // changing the existing `w_::*` signature.
        let split_params = if wired.starts_with("::hgraph::wire<") {
            hgl_lower::references::node_split_ref_params(signature, body)
        } else {
            std::collections::BTreeSet::new()
        };
        let mut split_given = vec![super::graphs::WIRING.to_string()];
        let mut split_wired_arguments: Vec<(Option<String>, String)> = Vec::new();
        let mut split_parameters: Vec<String> = Vec::new();
        // A node's `const` parameters are its `hgraph::Scalar`s; a graph's
        // `compose` takes each as a value function takes it.
        let node = wired.starts_with("::hgraph::wire<");
        let local_names = names::LocalNames::of(&body.locals);
        for (local, parameter) in signature.parameters.iter().enumerate() {
            let name = local_names.local(&body.locals, local);
            if parameter.constant {
                let ty = self.written_type(&parameter.ty, parameter.at)?;
                let taken = super::values::parameter_type(program, &parameter.ty, false, &ty);
                parameters.push(format!("{taken} {name}"));
                // FN-1: the value as the node's `hgraph::Scalar` holds it
                // (`configuration`).
                let configured = if node {
                    super::configuration::given(program, &parameter.ty, &ty, &name)
                } else {
                    name.clone()
                };
                wired_arguments.push((Some(parameter.name.clone()), configured.clone()));
                given.push(configured.clone());
                if !split_params.is_empty() {
                    split_wired_arguments.push((Some(parameter.name.clone()), configured.clone()));
                    split_given.push(configured);
                }
            } else {
                let schema = self.temporal_schema(&parameter.ty, parameter.at)?;
                parameters.push(format!("::hgraph::Port<{schema}> {name}"));
                // TIME-10: only a node's own `ref` input takes a designation.
                let taken = |port: String| {
                    if node && parameter.reference {
                        self.designated_port(&port)
                    } else {
                        port
                    }
                };
                let port = taken(name.clone());
                wired_arguments.push((None, port.clone()));
                given.push(port);
                if !split_params.is_empty() {
                    let input_port = if split_params.contains(&local) {
                        let ref_name = names::temporary("ref", local);
                        split_parameters.push(format!("::hgraph::Port<{schema}> {ref_name}"));
                        taken(ref_name)
                    } else {
                        taken(name)
                    };
                    split_wired_arguments.push((None, input_port.clone()));
                    split_given.push(input_port);
                }
            }
        }
        // FN-16: each input a `ref` result designates is given again, to
        // the input the node follows its re-binding through.
        for port in self.designated_ports(signature, body, &local_names) {
            wired_arguments.push((None, port.clone()));
            given.push(port.clone());
            if !split_params.is_empty() {
                split_wired_arguments.push((None, port.clone()));
                split_given.push(port);
            }
        }
        for &local in watched {
            let port = local_names.local(&body.locals, local);
            wired_arguments.push((None, port.clone()));
            given.push(port.clone());
            if !split_params.is_empty() {
                split_wired_arguments.push((None, port.clone()));
                split_given.push(port);
            }
        }
        // TIME-10: each observed list is given again to its observer, from
        // the original `REF` port where the wrapper takes one.
        for &local in observed {
            let port = local_names.local(&body.locals, local);
            wired_arguments.push((None, port.clone()));
            given.push(port.clone());
            if !split_params.is_empty() {
                let split_port = if split_params.contains(&local) {
                    names::temporary("ref", local)
                } else {
                    port
                };
                split_wired_arguments.push((None, split_port.clone()));
                split_given.push(split_port);
            }
        }
        // TIME-10: and the count of its designations (`DesignationCount`).
        for &local in observed {
            let port = local_names.local(&body.locals, local);
            let schema = self.temporal_schema(
                &signature.parameters[local].ty,
                signature.parameters[local].at,
            )?;
            let counted = |port: &str| {
                format!(
                    "::{}::DesignationCount<{schema}>::wire({}, {port})",
                    runtime::NAMESPACE,
                    super::graphs::WIRING
                )
            };
            wired_arguments.push((None, counted(&port)));
            given.push(counted(&port));
            if !split_params.is_empty() {
                let split_port = if split_params.contains(&local) {
                    names::temporary("ref", local)
                } else {
                    port
                };
                split_wired_arguments.push((None, counted(&split_port)));
                split_given.push(counted(&split_port));
            }
        }
        if node && (placed.caller || form.is_some()) && self.position.is_some() {
            let site = "::hglrt::Caller{::hglrt::CallSite::current}".to_string();
            let arg = (Some("hgl.caller".to_string()), site.clone());
            wired_arguments.push(arg.clone());
            given.push(site.clone());
            if !split_params.is_empty() {
                split_wired_arguments.push(arg);
                split_given.push(site);
            }
        }
        if let Some((_, form)) = form {
            let mode = format!("::hgraph::Int{{{}}}", form.mode());
            wired_arguments.push((Some(RESULT_FORM_LABEL.to_string()), mode.clone()));
            given.push(mode.clone());
            if !split_params.is_empty() {
                split_wired_arguments.push((Some(RESULT_FORM_LABEL.to_string()), mode.clone()));
                split_given.push(mode);
            }
        }
        let schema = match &signature.result {
            Some(result) => Some(self.temporal_schema(result, placed.at)?),
            None => None,
        };
        let result = match &schema {
            Some(schema) => format!("::hgraph::Port<{schema}>"),
            None => "void".to_string(),
        };
        let gives = if signature.result.is_some() {
            "return "
        } else {
            ""
        };
        if !node {
            parameters.push(CALL_SITE_PARAMETER.into());
            given.push(CALL_SITE.into());
        }
        let prototype = format!("{result} {}({}", placed.name, parameters.join(", "));
        let default = if node { "" } else { CALL_SITE_DEFAULT };
        // Keep opaque signed zeros and nested error provenance distinct.
        let separate = signature
            .parameters
            .iter()
            .any(|parameter| parameter.constant && unique_configuration(program, &parameter.ty));
        let finish_call = |arguments: &[(Option<String>, String)], raw_given: &[String]| {
            let called = match wired
                .strip_prefix("::hgraph::wire<")
                .and_then(|node| node.strip_suffix('>'))
            {
                Some(node) if separate => {
                    let node_schema =
                        form.map_or(schema.as_deref(), |(forms, _)| Some(forms.schema.as_str()));
                    unique(node, node_schema, arguments)
                }
                _ => format!("{wired}({})", raw_given.join(", ")),
            };
            let called = match form {
                Some((forms, form)) => {
                    let index = forms.index(form);
                    format!("::{}::field_port<{index}>({called})", runtime::NAMESPACE)
                }
                None => called,
            };
            // FN-16: "a `ref` result is a connection of T to whoever reads it".
            self.result_port(signature, schema.as_deref(), called)
        };
        let called = finish_call(&wired_arguments, &given);
        let split_called =
            (!split_params.is_empty()).then(|| finish_call(&split_wired_arguments, &split_given));
        let mut declaration_text = format!("// {shown}\n{prototype}{default});\n");
        let mut definition_text = self.debug_stamp(
            placed.at,
            format!("// {shown}\n{prototype})\n{{\n{INDENT}{gives}{called};\n}}\n"),
        );
        if let Some(split_called) = split_called {
            let mut full_params = parameters;
            full_params.extend(split_parameters);
            let split_prototype = format!(
                "{result} {}({})",
                names::split_refs_name(&placed.name),
                full_params.join(", ")
            );
            declaration_text.push_str(&format!("{split_prototype};\n"));
            definition_text.push_str(&self.debug_stamp(
                placed.at,
                format!("{split_prototype}\n{{\n{INDENT}{gives}{split_called};\n}}\n"),
            ));
        }
        let declaration = nested(&placed.wiring, &declaration_text);
        let definition = nested(&placed.wiring, &definition_text);
        Some((declaration, definition))
    }

    /// TIME-7. A value lambda returns its own result. The target
    /// cannot publish a whole output from inside that lambda.
    pub(super) fn publishing(&self, scope: &Scope) -> bool {
        matches!(self.kind(), Some(Kind::Hook(Hook::When) | Kind::Lifted)) && scope.conditional == 0
    }

    /// Publish one value in the form the call takes. A failure first
    /// raises in this node, before any success output (ERR-5, ERR-15).
    pub(super) fn publish_result(
        &mut self,
        ty: &Type,
        value: &str,
        at: Location,
        indent: &str,
    ) -> String {
        let Some(forms) = self
            .temporal
            .as_ref()
            .and_then(|context| context.result_forms.clone())
        else {
            let value = self.admitted(OUT, value);
            return format!("{indent}{}\n", self.temporal_publish(ty, OUT, &value, at));
        };
        let held = names::temporary("outcome", self.temporary());
        let raw = self.temporal_publish(ty, OUT, &held, at);
        let value = self.admitted(OUT, value);
        let mut text = format!("{indent}const auto {held} = {value};\n");
        for (form, ty) in [
            (ResultForm::Value, forms.success),
            (ResultForm::Nullable, forms.nullable),
        ] {
            let Some(ty) = ty else {
                continue;
            };
            let value = match form {
                // ERR-17.3: a success projection reads the result at the call.
                ResultForm::Value if self.position.is_some() => {
                    format!("::hglrt::require_called_result({held}, caller_.value().where)")
                }
                ResultForm::Value => {
                    self.result_value(hgl_analyser::hir::Raise::CallNode, &held, at)
                }
                ResultForm::Nullable => format!("::{}::result_or_null({held})", runtime::NAMESPACE),
                ResultForm::Whole => unreachable!(),
            };
            let saved = names::temporary("published", self.temporary());
            let view = ResultForms::view(form);
            let publish = self.temporal_publish(&ty, &view, &saved, at);
            let mode = form.mode();
            text.push_str(&format!(
                "{indent}if ({RESULT_FORM}.value() == {mode})\n{indent}{{\n\
                 {indent}{INDENT}const auto {saved} = {value};\n\
                 {indent}{INDENT}{raw}\n{indent}{INDENT}{publish}\n{indent}}}\n{indent}else\n"
            ));
        }
        text.push_str(&format!("{indent}{{\n{indent}{INDENT}{raw}\n{indent}}}\n"));
        text
    }

    /// True where a write of `out` goes through the evaluation's mark
    /// ([`Context::marks_invalidation`]).
    fn marks_invalidation(&self) -> bool {
        self.kind() == Some(Kind::Hook(Hook::When))
            && self
                .temporal
                .as_ref()
                .is_some_and(|context| context.marks_invalidation)
    }

    /// TIME-7: only the runtime knows whether the child has a delta to admit.
    pub(super) fn pass_on(&self, view: &str, at: &str) -> String {
        let mark = if self.marks_invalidation() {
            format!(", &{INVALIDATED}")
        } else {
            String::new()
        };
        format!(
            "::{}::pass_on({OUT}, {view}, {at}{mark});",
            runtime::NAMESPACE
        )
    }

    /// `value`, about to be published to `view`, `out` or a part of it: where
    /// the evaluation has invalidated `out`, one that gives it a value fails
    /// before it publishes (`value.write_after_invalidate`, TIME-7).
    pub(super) fn admitted(&self, view: &str, value: &str) -> String {
        if self.marks_invalidation() {
            format!("{INVALIDATED}.admit({view}, {value})")
        } else {
            value.to_string()
        }
    }

    /// [`Emitter::admitted`], of the part of `out` that the positions `path`
    /// lead to.
    pub(super) fn admitted_part(&self, view: &str, path: &[usize], value: &str) -> String {
        if self.marks_invalidation() {
            let path: Vec<String> = path.iter().map(ToString::to_string).collect();
            format!("{INVALIDATED}.admit<{}>({view}, {value})", path.join(", "))
        } else {
            value.to_string()
        }
    }

    /// `invalidate(out.bid)`, `path` the positions that lead to the part, each
    /// a C++ expression, and `at` where it is written (END-11).
    pub(super) fn invalidate_part(&self, path: &[String], at: &str) -> String {
        let made = if self.marks_invalidation() {
            format!("{INVALIDATED}.part")
        } else {
            format!("::{}::invalidate_part", runtime::NAMESPACE)
        };
        format!("{made}({OUT}, {{{}}}, {at})", path.join(", "))
    }

    /// The statement that stands before a designation is given to the `ref`
    /// result, which always counts as its value (FN-16, TIME-7).
    pub(super) fn admitted_designation(&self, indent: &str) -> String {
        if self.marks_invalidation() {
            format!("{indent}{INVALIDATED}.designate();\n")
        } else {
            String::new()
        }
    }

    /// `invalidation`, the C++ that invalidates `out`, and the mark that it has.
    pub(super) fn marked(&self, invalidation: String) -> String {
        if self.marks_invalidation() {
            format!("({INVALIDATED}.mark(), {invalidation})")
        } else {
            invalidation
        }
    }

    /// `call`, written as `text`: a native's that takes `out` or a part of it
    /// as a `var` endpoint fails where it gave the result a value after the
    /// evaluation invalidated it (FN-15, TIME-7).
    pub(super) fn lent(&self, call: &Call, text: String) -> String {
        let lends = |argument: &hgl_lower::code::Argument| match argument.pass {
            Pass::Endpoint(Lent {
                writes: true,
                of: Endpoint::Whole(local) | Endpoint::Part(local),
                ..
            }) => self.role(local) == Role::Out,
            _ => false,
        };
        if self.marks_invalidation() && call.arguments.iter().any(lends) {
            format!("{INVALIDATED}.lend({OUT}, [&]() -> decltype(auto) {{ return {text}; }})")
        } else {
            text
        }
    }

    /// `last_modified(out)` of the endpoint `local`, where it is the node's own
    /// in a handler: what it was as the evaluation began (TIME-9).
    pub(super) fn own_last_modified(&self, local: usize) -> Option<String> {
        (self.kind() == Some(Kind::Hook(Hook::When)) && self.role(local) == Role::Out)
            .then(|| LAST_MODIFIED.to_string())
    }

    /// Invalidate the declared output and the field exposed to the
    /// consumer, when the output has contextual result forms (END-4).
    pub(super) fn invalidate_result(&self) -> Option<String> {
        let forms = self.temporal.as_ref()?.result_forms.as_ref()?;
        let invalidate = format!("::{}::fn_invalidate", runtime::NAMESPACE);
        let mut text = format!("[&] {{ {invalidate}({OUT});");
        for (form, projected) in [
            (ResultForm::Value, &forms.success),
            (ResultForm::Nullable, &forms.nullable),
        ] {
            if projected.is_some() {
                let view = ResultForms::view(form);
                let mode = form.mode();
                text.push_str(&format!(
                    " if ({RESULT_FORM}.value() == {mode}) {{ {invalidate}({view}); }}"
                ));
            }
        }
        text.push_str(" }()");
        Some(text)
    }
}

/// True where a node given a configuration of `ty` is wired as one of its
/// own (`unique`), as hgraph's comparison can take two that differ for one:
/// a zero's sign (NUM-2), or an error beside an `any` or an abstract struct
/// (ERR-4). A value that `hglrt::identified` compares is interned (FN-3).
pub(super) fn unique_configuration(program: &hgl_analyser::Program, ty: &Type) -> bool {
    !identified_configuration(program, ty)
        && (opaque_float_configuration(program, ty) || holds_error(program, ty))
}

/// True where a configuration of `ty` holds an `error`, whose context and
/// place HGL's `==` leaves out, and no `any` or abstract struct, whose held
/// type is not known here (FN-3, ERR-4).
pub(super) fn identified_configuration(program: &hgl_analyser::Program, ty: &Type) -> bool {
    holds_error(program, ty) && !holds_unknown(program, ty)
}

/// True where a value of `ty` can hold an `any` or an abstract struct, so that
/// what it holds is not known from its type. `hglrt::same_identity` takes none.
pub(super) fn holds_unknown(program: &hgl_analyser::Program, ty: &Type) -> bool {
    contains_leaf(program, ty, &mut Vec::new(), |leaf| {
        matches!(leaf, Type::Scalar(hgl_analyser::Scalar::Any))
    })
}

/// True where a value of `ty` holds an `error`, or an abstract struct, which may.
fn holds_error(program: &hgl_analyser::Program, ty: &Type) -> bool {
    contains_leaf(program, ty, &mut Vec::new(), |leaf| {
        matches!(leaf, Type::Error)
    })
}

/// True where a configuration of `ty` can hide an `f64` from hgraph's
/// wiring comparison. hgraph distinguishes the signs of native Float zeros,
/// directly and inside nominal bundles (`configuration::bundle`, hgraph#1834,
/// hgraph#1866), native tuples, fixed lists and their nullables
/// (`configuration::native`, hgraph#2000). An atomic of hgraph's hides them:
/// a list, a nullable of a scalar, and a `configured` value, whole or as a
/// part of a native one.
fn opaque_float_configuration(program: &hgl_analyser::Program, ty: &Type) -> bool {
    let inner = |part: &Type| opaque_float_configuration(program, part);
    let native = super::configuration::native(program, ty);
    match ty {
        Type::Scalar(hgl_analyser::Scalar::F64) => false,
        // TYPE-3, NUM-2: an abstract field may hold a descendant with f64
        // whose `==` treats `-0.0` and `0.0` as equal.
        // TYPE-25.2: so may a set or a dictionary hide what its key leaves out.
        Type::Named { .. } if super::configuration::bundle(program, ty) => {
            holds_abstract(program, ty)
                || contains_leaf(program, ty, &mut Vec::new(), |leaf| {
                    matches!(leaf, Type::Keyed(..))
                })
        }
        Type::Atomic(payload) if native => inner(payload),
        Type::Tuple(positions) if native => positions.iter().any(inner),
        Type::List { element, .. } if native => inner(element),
        Type::Nullable(payload) if super::configuration::native(program, payload) => inner(payload),
        _ => holds_f64(program, ty),
    }
}

/// True where `ty` is an abstract struct or holds one at any depth.
/// Visits each applied named type once, avoiding exponential traversal on
/// diamond struct graphs and cycles (TYPE-3, TYPE-6).
fn holds_abstract(program: &hgl_analyser::Program, ty: &Type) -> bool {
    let mut seen = Vec::new();
    let mut expansions = 0;
    holds_abstract_in(program, ty, &mut seen, &mut expansions)
}

/// Recursive worker for [`holds_abstract`], recording each expanded applied
/// named type in `seen` and counting distinct named-type expansions in
/// `expansions`.
fn holds_abstract_in(
    program: &hgl_analyser::Program,
    ty: &Type,
    seen: &mut Vec<Type>,
    expansions: &mut usize,
) -> bool {
    match ty {
        Type::Named {
            module,
            declaration,
            ..
        } => {
            if seen.iter().any(|prior| prior == ty) {
                return false;
            }
            seen.push(ty.clone());
            *expansions += 1;
            if hgl_lower::types::inherited(program, *module, *declaration) {
                return true;
            }
            hgl_lower::types::fields_of(program, ty).is_some_and(|fields| {
                fields
                    .iter()
                    .any(|(_, field)| holds_abstract_in(program, field, seen, expansions))
            })
        }
        Type::Tuple(positions) => positions
            .iter()
            .any(|part| holds_abstract_in(program, part, seen, expansions)),
        Type::List { element, .. }
        | Type::Set(element)
        | Type::Nullable(element)
        | Type::Delta(element)
        | Type::Atomic(element)
        | Type::Keyed(element, _)
        | Type::RollingWindow { value: element, .. } => {
            holds_abstract_in(program, element, seen, expansions)
        }
        Type::Dict { key, value } => {
            holds_abstract_in(program, key, seen, expansions)
                || holds_abstract_in(program, value, seen, expansions)
        }
        Type::Result { value, error } => {
            holds_abstract_in(program, value, seen, expansions)
                || holds_abstract_in(program, error, seen, expansions)
        }
        _ => false,
    }
}

/// True where a value of `ty` holds an `f64`: is one, or holds one in a
/// tuple, a list, a set, a dictionary, an optional, a result, a delta, or
/// a field of a struct, visiting each applied named type once (NUM-2, TYPE-6).
/// So is a key with parts taken, whose `==` leaves out what it is not
/// compared by (TYPE-25.2): two configurations can hold other values of it.
fn holds_f64(program: &hgl_analyser::Program, ty: &Type) -> bool {
    contains_leaf(program, ty, &mut Vec::new(), |leaf| {
        matches!(
            leaf,
            Type::Scalar(hgl_analyser::Scalar::F64 | hgl_analyser::Scalar::Any) | Type::Keyed(..)
        )
    })
}

/// Check nested configurations, recording each expanded applied named
/// type in `seen`.
fn contains_leaf(
    program: &hgl_analyser::Program,
    ty: &Type,
    seen: &mut Vec<Type>,
    matches_leaf: fn(&Type) -> bool,
) -> bool {
    match ty {
        leaf if matches_leaf(leaf) => true,
        Type::Tuple(positions) => positions
            .iter()
            .any(|part| contains_leaf(program, part, seen, matches_leaf)),
        Type::List { element, .. }
        | Type::Set(element)
        | Type::Nullable(element)
        | Type::Delta(element)
        | Type::Atomic(element)
        | Type::Keyed(element, _)
        | Type::RollingWindow { value: element, .. } => {
            contains_leaf(program, element, seen, matches_leaf)
        }
        Type::Dict { key, value } => {
            contains_leaf(program, key, seen, matches_leaf)
                || contains_leaf(program, value, seen, matches_leaf)
        }
        Type::Result { value, error } => {
            contains_leaf(program, value, seen, matches_leaf)
                || contains_leaf(program, error, seen, matches_leaf)
        }
        // TYPE-3, NUM-2: an abstract struct may hold a descendant with a hidden leaf.
        Type::Named {
            module,
            declaration,
            ..
        } => {
            if seen.iter().any(|prior| prior == ty) {
                return false;
            }
            seen.push(ty.clone());
            if hgl_lower::types::inherited(program, *module, *declaration) {
                return true;
            }
            hgl_lower::types::fields_of(program, ty).is_some_and(|fields| {
                fields
                    .iter()
                    .any(|(_, field)| contains_leaf(program, field, seen, matches_leaf))
            })
        }
        _ => false,
    }
}

/// The wiring of `node` as a node of its own, which hgraph does not
/// intern, given `arguments` in the order of its `eval`'s parameters:
/// each a port, or a value and the name of its scalar. Its output is of
/// `schema`, where it has one. An expression, a lambda called where it
/// is written.
///
/// hgraph distinguishes native Float zero signs but still uses `==` for
/// opaque HGL configurations. The runtime library takes the same care
/// when wiring constants (`hglrt::constant`, NUM-2).
pub(super) fn unique(
    node: &str,
    schema: Option<&str>,
    arguments: &[(Option<String>, String)],
) -> String {
    let wiring = super::graphs::WIRING;
    let mut text = format!(
        "[&]() {{\n{INDENT}{INDENT}// Preserve signed zeros and error provenance in configurations (NUM-2, ERR-4).\n"
    );
    text.push_str(&format!(
        "{INDENT}{INDENT}::hgraph::Value scalars_{{::hgraph::value_type_for_wiring(::hgraph::StaticNodeSignature<{node}>::scalar_schema(), {wiring}.realization_options())}};\n"
    ));
    text.push_str(&format!("{INDENT}{INDENT}{{\n{INDENT}{INDENT}{INDENT}auto configured_ = scalars_.as_bundle().begin_mutation();\n"));
    for (label, value) in arguments {
        if let Some(label) = label {
            text.push_str(&format!(
                "{INDENT}{INDENT}{INDENT}configured_[{}].set({value});\n",
                names::string(label)
            ));
        }
    }
    text.push_str(&format!("{INDENT}{INDENT}}}\n"));
    text.push_str(&format!(
        "{INDENT}{INDENT}::hgraph::NodeBuilder builder_;\n{INDENT}{INDENT}builder_.implementation<{node}>();\n"
    ));
    let ports: Vec<String> = arguments
        .iter()
        .filter(|(label, _)| label.is_none())
        .map(|(_, port)| format!("{port}.erased()"))
        .collect();
    text.push_str(&format!(
        "{INDENT}{INDENT}const ::std::array<::hgraph::WiringPortRef, {}> inputs_{{{}}};\n",
        ports.len(),
        ports.join(", ")
    ));
    let added = format!(
        "{wiring}.add_unique_node(typeid({node}), ::std::move(builder_), ::std::span<const ::hgraph::WiringPortRef>{{inputs_}}, ::std::move(scalars_))"
    );
    match schema {
        Some(schema) => text.push_str(&format!(
            "{INDENT}{INDENT}return ::hgraph::Port<{schema}>{{{wiring}, {added}}};\n"
        )),
        None => text.push_str(&format!("{INDENT}{INDENT}static_cast<void>({added});\n")),
    }
    text.push_str(&format!("{INDENT}}}()"));
    text
}

/// Whether `ty` is a growing list or has one in it, and so can have a size and
/// no value (TYPE-16).
fn holds_growing_list(program: &hgl_analyser::Program, ty: &Type) -> bool {
    super::nullables::holds_part(
        program,
        ty,
        &|part| matches!(part, Type::List { size, .. } if fixed_list_size(size.as_ref()).is_none()),
        &mut Vec::new(),
    )
}

/// END-7: whether `ty` is, or has in it, a dictionary whose entries can have a
/// size and no value. hgraph calls one valid that has only such entries.
pub(super) fn holds_sized_entries(program: &hgl_analyser::Program, ty: &Type) -> bool {
    super::nullables::holds_part(
        program,
        ty,
        &|part| matches!(part, Type::Dict { value, .. } if holds_growing_list(program, value)),
        &mut Vec::new(),
    )
}

/// TIME-3, TIME-7: a dictionary, on its own or as a list row, needs the
/// resize check only if an entry can contain a growing list. A tuple of
/// scalars in an entry cannot cause a silent resize.
fn needs_wake_check(program: &hgl_analyser::Program, ty: &Type) -> bool {
    if read_whole_all_valid(program, ty) {
        return true;
    }
    let collection = if let Type::List { element, .. } = ty {
        let row = element.as_ref();
        if matches!(row, Type::List { .. }) || read_whole_all_valid(program, row) {
            return true;
        }
        row
    } else {
        ty
    };
    let Type::Dict { value, .. } = collection else {
        return false;
    };
    holds_growing_list(program, value)
}

/// Whether the guards of `handler` let nothing of it run in an evaluation
/// that nothing woke (TIME-3). A `modified` selector does where it is tested
/// before any other condition, which could fail, and names none of `paused`,
/// the inputs a hook can passivate: such an input can publish and wake
/// nothing (END-5). In a node with a timer the test of what woke it stands
/// before both.
fn asks_for_a_wake(handler: &nodes::Handler, paused: &[usize]) -> bool {
    let mut woken = false;
    for guard in &handler.guards {
        match guard {
            nodes::Guard::Woken(_) => woken = true,
            nodes::Guard::Valid(_) => {}
            nodes::Guard::Modified(named) => {
                return woken || !named.iter().any(|local| paused.contains(local));
            }
            nodes::Guard::Holds(_) => {
                if !woken {
                    return false;
                }
            }
        }
    }
    false
}

/// The declarations, as `eval` is entered, that say which of the inputs
/// `context.loses` lost its value in it (TIME-3, END-4).
fn loss_watches(context: &Context, body: &Body) -> String {
    let indent = INDENT.repeat(2);
    context
        .loses
        .iter()
        .map(|&local| {
            format!(
                "{indent}[[maybe_unused]] const ::{}::LossWatch {}{{{}, {STATE}.modify().{}, {STATE}.ref().{START_TIME}}};\n",
                runtime::NAMESPACE,
                names::input_loss(local),
                context.local_names.local(&body.locals, local),
                names::input_was_valid(local)
            )
        })
        .collect()
}

/// A hook's access to its persistent state and the names of its HGL fields.
fn prologue(
    body: &Body,
    local_names: &names::LocalNames,
    states: &[(usize, Option<&Expr>)],
) -> String {
    let indent = INDENT.repeat(2);
    let mut text = String::new();
    if !states.is_empty() {
        text.push_str(&format!(
            "{indent}state_type_& {KEPT} = {STATE}.modify();\n"
        ));
        for (local, _) in states {
            let name = local_names.local(&body.locals, *local);
            text.push_str(&format!(
                "{indent}[[maybe_unused]] auto& {name} = {KEPT}.{name};\n"
            ));
        }
    }
    text
}

/// Whether an active `ref` parameter's initial designation woke the node
/// in its start cycle (TIME-3, TIME-10, FN-20): the `const bool`
/// [`REF_START_DESIGNATED`], read before what woke the node is (TIME-11)
/// and before [`ref_start_filter`], and false outside the first
/// evaluation of the start cycle, so a later evaluation still needs a
/// tick (hgl-compiler#2098). `has_kept` says the state is bound as
/// [`KEPT`].
fn ref_start_designation(
    inputs: &[usize],
    active: &[usize],
    signature: &Signature,
    body: &Body,
    local_names: &names::LocalNames,
    has_kept: bool,
) -> String {
    let library = runtime::NAMESPACE;
    let designations: Vec<String> = inputs
        .iter()
        .filter(|&&local| active.contains(&local) && signature.parameters[local].reference)
        .map(|&local| {
            let name = local_names.local(&body.locals, local);
            format!("(::{library}::fn_is_active({name}) && ::{library}::fn_valid({name}))")
        })
        .collect();
    let state = if has_kept {
        KEPT.to_string()
    } else {
        format!("{STATE}.ref()")
    };
    let indent = INDENT.repeat(2);
    format!(
        "{indent}// TIME-3, TIME-10, FN-20: an active `ref`'s initial designation wakes the start cycle.\n\
         {indent}const bool {REF_START_DESIGNATED} = {state}.{REF_START_PENDING} && \
         {START_NOW} == {state}.{START_TIME} && ({});\n",
        designations.join(" || ")
    )
}

/// Guard the first evaluation in the node's start cycle for a node with an
/// active `ref` parameter (TIME-3, TIME-10, FN-20). Preserves genuine initial
/// designations ([`REF_START_DESIGNATED`], including ordinary connections
/// with no payload), active input wakes (including observed list designations
/// and sampled inputs on branch entry), and due timers. Passive ticks alone do not qualify. Scoping to
/// `START_TIME` keeps a delayed first evaluation (for example when
/// node-wide validity blocked entry at start) from being suppressed, and
/// clearing the flag immediately keeps later active withdrawals.
fn ref_start_filter(
    waking: &[usize],
    body: &Body,
    context: &Context,
    has_timer: bool,
    has_kept: bool,
) -> String {
    let mut wakes = vec![REF_START_DESIGNATED.to_string()];
    if has_timer {
        wakes.push(super::scheduling::TIMER_WOKE.to_string());
    }
    wakes.extend(waking.iter().map(|&local| context.input_woke(body, local)));
    let indent = INDENT.repeat(2);
    let inner = INDENT.repeat(3);
    let woke = wakes.join(" || ");
    let (check, body_lines) = if has_kept {
        (
            format!("{KEPT}.{REF_START_PENDING}"),
            format!(
                "{inner}{KEPT}.{REF_START_PENDING} = false;\n\
                 {inner}if ({START_NOW} == {KEPT}.{START_TIME} && !({woke}))\n{inner}{{\n{inner}{INDENT}return;\n{inner}}}\n"
            ),
        )
    } else {
        (
            format!("{STATE}.ref().{REF_START_PENDING}"),
            format!(
                "{inner}state_type_& ref_start_ = {STATE}.modify();\n\
                 {inner}ref_start_.{REF_START_PENDING} = false;\n\
                 {inner}if ({START_NOW} == ref_start_.{START_TIME} && !({woke}))\n{inner}{{\n{inner}{INDENT}return;\n{inner}}}\n"
            ),
        )
    };
    format!(
        "{indent}// TIME-3, TIME-10, FN-20: filter hgraph's active-REF startup callback in the start cycle.\n\
         {indent}if ({check})\n{indent}{{\n\
         {body_lines}\
         {indent}}}\n"
    )
}

/// Leaves an evaluation that only a list observer woke and that no
/// active input or `also_woken` event accounts for: the list was given
/// another designation that it has nothing valid to sample from (TIME-3,
/// TIME-9). Empty where no observer is active.
fn observer_wake_filter(
    waking: &[usize],
    also_woken: &[String],
    body: &Body,
    context: &Context,
) -> String {
    let observers: Vec<String> = context
        .observed
        .iter()
        .filter(|local| waking.contains(local))
        .map(|&local| format!("{}.modified()", names::input_observer(local)))
        .collect();
    if observers.is_empty() {
        return String::new();
    }
    let mut wakes = also_woken.to_vec();
    wakes.extend(waking.iter().map(|&local| context.input_woke(body, local)));
    let indent = INDENT.repeat(2);
    format!(
        "{indent}if (({}) && !({})) return;\n",
        observers.join(" || "),
        wakes.join(" || ")
    )
}

/// The declarations of each observed list's `held` local (TIME-10): true where
/// the designation the observer reports was made after an earlier one, as the
/// count of designations, which includes this cycle's, is above the one this
/// cycle made.
fn held_declarations(observed: &[usize], indent: &str) -> String {
    let mut text = String::new();
    for &local in observed {
        text.push_str(&format!(
            "{indent}[[maybe_unused]] const bool {} = (({}.valid() ? static_cast<::hgraph::Int>({}.value()) : ::hgraph::Int{{0}}) - ({}.modified() ? 1 : 0)) > 0;\n",
            names::input_held(local),
            names::input_count(local),
            names::input_count(local),
            names::input_observer(local)
        ));
    }
    text
}

/// The parameters of a hook, each `[[maybe_unused]]`: a hook need not
/// read every one hgraph gives it.
fn maybe_unused(parameters: &[String]) -> String {
    parameters
        .iter()
        .map(|parameter| format!("[[maybe_unused]] {parameter}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The capability `inject name` binds (TIME-8), as the hook's hgraph
/// view of it and the library's type made from that: the endpoints'
/// (`clock`, `logger`, `global_state`), and the scheduler and the alarm
/// (`scheduling`). `None` for any other name.
fn capability(injected: Injectable) -> Option<(&'static str, &'static str)> {
    super::endpoints::capability(injected).or_else(|| super::scheduling::capability(injected))
}

/// True where `statements` name `local`.
pub(super) fn uses(statements: &[Stmt], local: usize) -> bool {
    let mut found = false;
    hgl_analyser::hir::walk_statements(statements, &mut |value| {
        found |= value.local_read() == Some(local);
    });
    found
}

/// True where `statements` name the node's `out`.
pub(super) fn reads_out(statements: &[Stmt], is_out: impl Fn(usize) -> bool) -> bool {
    let mut found = false;
    hgl_analyser::hir::walk_statements(statements, &mut |value| {
        found |= match &value.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) | ExprKind::EndpointOf(local) => {
                is_out(*local)
            }
            ExprKind::Endpoint {
                inputs: Some(inputs),
                ..
            } => inputs.iter().any(|local| is_out(*local)),
            _ => false,
        };
    });
    found
}

/// True where the call of `callee` gives `out`, by `is_out`, or a part of it,
/// to a `var` endpoint parameter (FN-15), which only a native declares.
fn lends_out(
    program: &hgl_analyser::Program,
    callee: &Callee,
    arguments: &[Argument],
    is_out: &dyn Fn(usize) -> bool,
) -> bool {
    let Some((module, declaration)) = callee.declaration() else {
        return false;
    };
    let Some(Detail::Callable(signature)) = program.modules[module].details.get(declaration) else {
        return false;
    };
    arguments.iter().any(|argument| {
        let taken = argument
            .parameter
            .and_then(|index| signature.parameters.get(index))
            .is_some_and(|parameter| parameter.var && matches!(parameter.ty, Type::Endpoint(_)));
        let root = match &argument.value.kind {
            ExprKind::EndpointOf(local) => Some(*local),
            ExprKind::ChildEndpointOf(child) => child.place_root().local_read(),
            _ => None,
        };
        taken && root.is_some_and(is_out)
    })
}

/// True where a condition or the body of one of the handlers `running`, whose
/// locals have `roles`, reads `last_modified(out)` (TIME-9).
fn reads_last_modified(roles: &[Role], running: &[When<'_>]) -> bool {
    let mut found = false;
    let mut look = |node: Node<'_>| {
        if let Node::Expression(value) = node
            && let ExprKind::Endpoint {
                operation: EndpointOperation::LastModified,
                inputs: Some(inputs),
            } = &value.kind
        {
            found |= inputs
                .iter()
                .any(|&local| roles.get(local) == Some(&Role::Out));
        }
    };
    for handler in running {
        walk_statement_nodes(handler.body, &mut look);
        for condition in &handler.conditions {
            condition.walk_nodes(&mut look);
        }
    }
    found
}

/// True where the handlers `running`, whose locals have `roles`, can both
/// invalidate `out` and write it in one evaluation (TIME-3, TIME-7).
fn marks_invalidation(
    program: &hgl_analyser::Program,
    roles: &[Role],
    running: &[When<'_>],
) -> bool {
    let is_out = |local: usize| roles.get(local) == Some(&Role::Out);
    let (mut invalidates, mut writes) = (false, false);
    for handler in running {
        let mut look = |node: Node<'_>| match node {
            Node::Statement(statement) => {
                writes |= match statement {
                    Stmt::Return { value, .. } => value.is_some(),
                    Stmt::Assign { local, .. } => is_out(*local),
                    Stmt::AssignPlace { place, .. } => {
                        place.place_root().local_read().is_some_and(is_out)
                    }
                    _ => false,
                };
            }
            Node::Expression(value) => match &value.kind {
                ExprKind::Endpoint {
                    operation: EndpointOperation::Invalidate,
                    inputs: Some(inputs),
                } => invalidates |= inputs.iter().copied().any(is_out),
                ExprKind::ChildEndpoint {
                    operation: EndpointOperation::Invalidate,
                    child,
                } => invalidates |= child.place_root().local_read().is_some_and(is_out),
                ExprKind::Call {
                    callee, arguments, ..
                } => writes |= lends_out(program, callee, arguments, &is_out),
                _ => {}
            },
        };
        // The condition runs before the body, and may invalidate `out`
        // (CTRL-9).
        for condition in &handler.conditions {
            condition.walk_nodes(&mut look);
        }
        walk_statement_nodes(handler.body, &mut look);
    }
    invalidates && writes
}

/// `text` inside the namespace `namespace`, under the module's own.
pub(super) fn nested(namespace: &str, text: &str) -> String {
    format!("namespace {namespace}\n{{\n{text}}}  // namespace {namespace}\n")
}

/// The registration of `state`, a struct the generated code holds as a
/// node's state, with hgraph under the name `name` (TIME-6). hgraph holds
/// a state's value as a scalar of its type registry, which a
/// specialization of `hgraph::scalar_descriptor` at the global namespace
/// registers; it is written after the struct and before any wiring of
/// the node, so the module's namespace, which the unit wraps every piece
/// in (`assemble`), is closed around it and opened again.
pub(super) fn registration(
    program: &hgl_analyser::Program,
    module: usize,
    state: &str,
    name: &str,
) -> String {
    let namespace = names::module_namespace(&program.modules[module].path);
    let namespace = namespace.trim_start_matches("::");
    format!(
        "}}  // namespace {namespace}\n\n\
         // The state of the node, as hgraph holds it (TIME-6).\n\
         template <>\n\
         struct hgraph::scalar_descriptor<{state}>\n{{\n\
         {INDENT}[[nodiscard]] static constexpr bool is_concrete() noexcept {{ return true; }}\n\
         {INDENT}[[nodiscard]] static const ValueTypeMetaData* value_meta()\n{INDENT}{{\n\
         {INDENT}{INDENT}return TypeRegistry::instance().register_scalar<{state}>({});\n\
         {INDENT}}}\n}};\n\n\
         namespace {namespace}\n{{\n",
        names::string(&format!("hgl:{name}"))
    )
}

/// Where a temporal function, or an instance of one, is written: its
/// struct is [`IMPLEMENTATION`] in the namespace `structs` under the
/// module's, and its wiring function `name` in `wiring`.
#[derive(Clone)]
pub(super) struct Placed {
    /// The namespace of its struct, under the module's, named as the
    /// function: `n_::count`, or `n_::i_::record::of_i64` for an
    /// instance.
    pub(super) structs: String,
    /// The namespace of its wiring function, under the module's: `w_`,
    /// or `w_::i_::record`.
    pub(super) wiring: String,
    /// The name of both: `count`, or `of_i64` for an instance.
    pub(super) name: String,
    /// ERR-17. A core node or one with guards needs its wiring location.
    pub(super) caller: bool,
    /// Its declaration's HGL name.
    hgl: String,
    /// The suffix of its instance, where it is one.
    instance: Option<String>,
    /// Where its declaration is.
    pub(super) at: Location,
}

impl Placed {
    pub(super) const CALLER: &'static str =
        r#"::hgraph::Scalar<"hgl.caller", ::hglrt::Caller> caller_"#;

    /// ERR-17.4: a core callback inherits the call that wired it.
    pub(super) fn core_site(&self, emitter: &Emitter) -> &'static str {
        if emitter.position.is_some() && emitter.program.core() == Some(emitter.module) {
            "        const ::hglrt::CallSite core_site_{caller_.value().where};\n"
        } else {
            ""
        }
    }

    /// Distinguish a physical reader variant without changing the
    /// node identity that a failure reports (ERR-4, ERR-15).
    pub(super) fn add_input_variant(&mut self, number: usize) {
        let suffix = names::reader_suffix(number, self.name.ends_with('_'));
        self.name.push_str(&suffix);
        self.structs.push_str(&suffix);
    }

    /// Where the temporal function `declaration` of `module`, or its
    /// instance `instance`, is written. `n_` and `w_` have the form the
    /// target's own names have, which no HGL name gives (`names`).
    pub(super) fn of(
        program: &hgl_analyser::Program,
        module: usize,
        declaration: usize,
        instance: Option<&str>,
    ) -> Placed {
        let (namespace, name) = names::placed(program, module, declaration, instance);
        let under = |root: &str| match &namespace {
            Some(namespace) => format!("{root}::{namespace}"),
            None => root.to_string(),
        };
        Placed {
            structs: format!("{}::{name}", under("n_")),
            wiring: under("w_"),
            name,
            caller: program.core() == Some(module)
                || program.modules[module]
                    .expectations
                    .get(declaration)
                    .is_some_and(|lines| !lines.lines.is_empty()),
            hgl: program.modules[module].declarations[declaration]
                .name
                .clone(),
            instance: instance.map(str::to_string),
            at: program.modules[module].declarations[declaration].at,
        }
    }

    /// Its struct, qualified from the global namespace.
    pub(super) fn qualified(&self, program: &hgl_analyser::Program, module: usize) -> String {
        format!(
            "{}::{}::{IMPLEMENTATION}",
            names::module_namespace(&program.modules[module].path),
            self.structs
        )
    }

    /// Its wiring function, qualified from the global namespace.
    pub(super) fn wiring_qualified(
        &self,
        program: &hgl_analyser::Program,
        module: usize,
    ) -> String {
        format!(
            "{}::{}::{}",
            names::module_namespace(&program.modules[module].path),
            self.wiring,
            self.name
        )
    }

    /// The name hgraph gives its node: the module, the HGL name, and the
    /// instance's suffix, `core::record[i64]`. A node's display name is
    /// not a stable code (ERR-4).
    pub(super) fn display(&self, program: &hgl_analyser::Program, module: usize) -> String {
        let path = &program.modules[module].path;
        match &self.instance {
            Some(suffix) => format!("{path}::{}[{suffix}]", self.hgl),
            None => format!("{path}::{}", self.hgl),
        }
    }

    /// The name under which hgraph registers the state of `declaration`'s
    /// node, in its physical reader variant `reader` where it has one.
    /// Operator candidates (GEN-4, GEN-5) and declarations of different
    /// tests (TST-1) can share a display name, so theirs is made from the
    /// namespace of their struct, which carries the variant's suffix too.
    pub(super) fn state_name(
        &self,
        program: &hgl_analyser::Program,
        module: usize,
        declaration: usize,
        reader: Option<usize>,
    ) -> String {
        let written = &program.modules[module];
        let declaration = &written.declarations[declaration];
        if declaration.test_owner.is_some()
            || matches!(
                declaration.kind,
                hgl_analyser::DeclarationKind::Implementation(..)
            )
        {
            return format!("{}::{}.state", written.path, self.structs);
        }
        let display = self.display(program, module);
        match reader {
            Some(number) => format!("{display}.state.reader{number}"),
            None => format!("{display}.state"),
        }
    }
}

/// The nodes' family: the statements of a hook and of a lifted call's
/// node that publish (TIME-7).
pub(super) struct Nodes;

impl Family for Nodes {
    fn statement(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        statement: &Stmt,
        depth: usize,
        text: &mut String,
    ) -> bool {
        // FN-7. Typed containers and lifted calls use exactly the same
        // publication and leave actions as an already lowered hook.
        if emitter.publishing(scope)
            && let Some(actions) = hgl_lower::code::publication(
                statement,
                &|id| emitter.role(id) == Role::Out,
                &emitter.values(scope),
            )
        {
            let indent = INDENT.repeat(depth);
            for action in actions {
                if !emitter.code_action(scope, &action, depth, &indent, text) {
                    break;
                }
            }
            return true;
        }
        match statement {
            Stmt::Assign { local, at, .. } if emitter.role(*local) == Role::Out => {
                emitter.unsupported(*at, "this assignment to `out`");
                true
            }
            // TIME-7: "admitted piecewise mutation" of `out`, by an index or
            // a key.
            Stmt::AssignPlace {
                place,
                at,
                operator,
                value,
            } if place
                .place_root()
                .local_read()
                .is_some_and(|local| emitter.role(local) == Role::Out) =>
            {
                if operator.is_some()
                    || !super::out_places::assignment(
                        emitter,
                        scope,
                        (place, value),
                        *at,
                        depth,
                        text,
                    )
                {
                    emitter.unsupported(*at, "an assignment to a part of `out`");
                }
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use hgl_analyser::{NamedKind, ParsedFile, Type, analyse};
    use hgl_diagnostics::{Diagnostics, render};
    use hgl_lexer::lex;
    use hgl_parser::{Entry, Limits, parse};
    use hgl_source::SourceMap;

    use super::{holds_abstract, holds_abstract_in};

    fn analyse_source(source: &str) -> hgl_analyser::Program {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", source).expect("add m.hgl");
        let mut diagnostics = Diagnostics::new();
        let tokens = lex(&sources, file, &mut diagnostics);
        let parsed = parse(
            &sources,
            file,
            &tokens,
            Entry::SourceFile,
            Limits::default(),
            &mut diagnostics,
        );
        let program = analyse(
            &[ParsedFile::new(file, &parsed).with_source(sources.file(file).clone())],
            &mut diagnostics,
        );
        assert!(
            !diagnostics.has_errors(),
            "{}",
            render::to_string(&sources, &diagnostics)
        );
        program
    }

    fn named_struct(program: &hgl_analyser::Program, name: &str) -> Type {
        let (module_id, module) = program
            .modules
            .iter()
            .enumerate()
            .find(|(_, module)| module.path == "m")
            .expect("module m");
        let declaration = module
            .declarations
            .iter()
            .position(|decl| decl.name == name)
            .expect(name);
        Type::Named {
            widths: None,
            module: module_id,
            declaration,
            name: name.to_string(),
            arguments: Vec::new(),
            kind: NamedKind::Struct,
        }
    }

    /// TYPE-3, NUM-2: `holds_abstract` visits each applied named type at most
    /// once on a diamond DAG (`S10` with 6 `list<Sprev>` fields per level over
    /// `S0`, 11 distinct types rather than 6^10 visits) (#2778).
    #[test]
    fn holds_abstract_visits_each_applied_type_once() {
        let mut source = String::from("module m\nstruct S0 {\n    v: i64\n}\n");
        for level in 1..=10 {
            let prev = level - 1;
            source.push_str(&format!(
                "struct S{level} {{\n    a: list<S{prev}>\n    b: list<S{prev}>\n    c: list<S{prev}>\n    d: list<S{prev}>\n    e: list<S{prev}>\n    f: list<S{prev}>\n}}\n"
            ));
        }
        let program = analyse_source(&source);
        let s10 = named_struct(&program, "S10");
        let mut expansions = 0;
        let found = holds_abstract_in(&program, &s10, &mut Vec::new(), &mut expansions);
        assert!(!found, "S10 holds no abstract struct");
        assert_eq!(expansions, 11);
    }

    /// TYPE-3, NUM-2: `holds_abstract` has no artificial 32-level depth cutoff
    /// on deep non-cyclic chains (#2778).
    #[test]
    fn holds_abstract_walks_past_depth_32_without_false_positive() {
        let mut plain = String::from("module m\nstruct C0 {\n    v: i64\n}\n");
        for level in 1..=36 {
            let prev = level - 1;
            plain.push_str(&format!("struct C{level} {{\n    next: C{prev}\n}}\n"));
        }
        let program = analyse_source(&plain);
        assert!(!holds_abstract(&program, &named_struct(&program, "C36")));

        let mut with_abstract = String::from(
            "module m\nabstract struct Base {\n    v: i64\n}\nstruct Leaf : Base {\n    k: i64\n}\nstruct C0 {\n    b: Base\n}\n",
        );
        for level in 1..=36 {
            let prev = level - 1;
            with_abstract.push_str(&format!("struct C{level} {{\n    next: C{prev}\n}}\n"));
        }
        let program = analyse_source(&with_abstract);
        assert!(holds_abstract(&program, &named_struct(&program, "C36")));
    }
}
