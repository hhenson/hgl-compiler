//! The endpoint operations, `valid(input)`, `modified(input)` and the
//! rest, and the argument of an `endpoint<T>` parameter: each names a
//! temporal input of the node, or `out`, and does not read it (TIME-9).
//! Part of the typing pass ([`super`]); a child of a type with children
//! named as an endpoint is read in [`super::children`].

use super::SourceUse;
use super::arguments::endpoint_argument;
use super::children::OwnTick;
use super::modes::Modes;
use super::written::Written;
use crate::body::terms::Predicate;
use crate::body::{Slot, TokenSite};
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use easy_ext::ext;
use hgl_diagnostics::{Category, Diagnostic, Location};

use super::equal_types::combinations;
use super::fit::{nullable, reads_cycle, whole};
use super::read_state::EntryKey;
use super::references::RefRead;
use super::requirements::{ArmTerm, Categories, ParameterLinks, RequirementSource, condition_arms};
use super::unification::{infer, type_pack};
use super::{BOOL, Fact, Typer, children};
use crate::declared::{mentions, names_parameter, substitute_within};
use crate::hir::{
    EndpointOperation, Expr, ExprKind, Hook, LocalId, Node, Stmt, ValueCategory,
    walk_statement_nodes,
};
use crate::instance_set::walk_nested_calls;
use crate::program::{DeclarationKind, Module, Phase, Role};
use crate::types::{
    Argument, CallArguments, ConstantValue, Detail, GenericKind, Scalar, Signature, Type,
};
use crate::{codes, error};

impl<'a> Typer<'a> {
    /// A read of a temporal input's payload in a node.
    ///
    /// TIME-1: "A payload read requires admission/readability; metadata
    /// may observe an invalid endpoint." The endpoint operations are
    /// metadata, and are not read here (TIME-9): each takes the
    /// endpoint and not its payload. A read is admitted where the
    /// input is known to be valid, and nowhere else.
    ///
    /// TIME-4: "A payload read under manual admission must be dominated
    /// by a successful guard": in a `when`, the input is one its header
    /// admits, or a `valid(input)` holds where the read stands. TIME-5:
    /// "State initializers cannot read current temporal inputs. `start`
    /// reads no temporal input and gives none to an endpoint operation:
    /// it runs before any has a value. `stop` reads a temporal input
    /// under manual admission, as a `when` under `valid([])` does: no
    /// header stands over it, so each payload read is dominated by a
    /// guard".
    ///
    /// ERR-12: a comparison with null reads no whole value, and needs the
    /// input's validity alone (`tested_for_null`).
    pub(super) fn payload_read(&mut self, local: LocalId, node: Written<'_>) {
        let whole = self.requires_whole_admission(&self.flow.locals()[local].ty)
            && !self.tested_for_null(node);
        self.input_read(local, node.at(), whole);
    }

    /// END-3: a delta read needs the input's validity, but reads no
    /// whole collection payload and needs no proof of a tick. The
    /// selected place handles a cycle with no delta (ERR-14, ERR-15).
    pub(super) fn delta_read(&mut self, local: LocalId, at: Location) {
        self.input_read(local, at, false);
    }

    /// True when the node being read injects its scheduler or its
    /// alarm, which `scheduled()` asks (TIME-9). Its declarations are
    /// read from its body, so that one written after the initialiser
    /// being read counts.
    fn injects_a_wake(&self) -> bool {
        // TYPE-18: a cold query outside a declaration has no node body.
        if self.env.declaration.owner.is_none() {
            return false;
        }
        let Some(body) = self
            .env
            .declaration
            .source_root(self.env.program, Slot::Body)
            .filter(SourceUse::block)
        else {
            return false;
        };
        body.statements().filter(SourceUse::injection).any(|s| {
            s.tokens().any(|name| {
                name.is_identifier() && matches!(name.text.as_ref(), "scheduler" | "alarm")
            })
        })
    }

    /// Reports `scheduled()`, at `selector`, in a node that injects
    /// neither its scheduler nor its alarm (TIME-9: "A node that injects
    /// neither rejects it (`inject.no_scheduler`)").
    fn no_scheduler(&mut self, selector: Location) {
        let note = if crate::phases::is_source(self.env.program, self.env.declaration) {
            "a source injects neither: its `yield time: value` sets its next evaluation"
        } else {
            "`inject scheduler` or `inject alarm` gives the node one"
        };
        self.results.diagnostics.emit(
            error(
                Category::Injectable,
                codes::INJECT_NO_SCHEDULER,
                selector,
                "`scheduled()` asks the node's scheduler or its alarm, and this node injects \
                 neither"
                    .to_string(),
                "TIME-9",
            )
            .with_note(note),
        );
    }

    /// `scheduled()`, at `selector`, where no hook of a node stands, or in
    /// an anonymous function ([`Self::hook_operation`]).
    ///
    /// TIME-9: "`scheduled()` is the handler selector for a wake by the
    /// node's scheduler or alarm ... A node that injects neither rejects
    /// it (`inject.no_scheduler`)". A source is a node that injects
    /// neither (SOURCE-1: "not `out`, `scheduler`, or `alarm`"), and a
    /// node's `state` and `cache` initialisers are the node's own. FN-9:
    /// "A value function injects none", and TIME-9: it "has no output or
    /// schedule of its own"; nor has a graph, whose "Constructed nodes
    /// own their own output and scheduler", or a test. The catalogue has
    /// no row for those, and the code is local. In the initialiser of a
    /// node that injects one the rule does not place the selector, and
    /// it is left as it is.
    pub(super) fn scheduled_outside_hooks(&mut self, selector: Location) {
        if self.node_condition() {
            self.results.diagnostics.emit(error(
                Category::Phase,
                codes::ENDPOINT_ARGUMENT,
                selector,
                "`scheduled()` cannot be used in an `expect` condition".to_string(),
                "TIME-9",
            ));
            return;
        }
        let what = if self.env.anonymous.is_some() {
            "an anonymous function"
        } else if self.env.testing() {
            "a test"
        } else if self.modes.graph() {
            "a graph"
        } else if matches!(
            self.env.declaration.kind,
            DeclarationKind::Function(Role::Temporal)
                | DeclarationKind::Mesh
                | DeclarationKind::Dispatch
                | DeclarationKind::Implementation(Role::Temporal, _)
        ) {
            // A node or a source, outside its hooks.
            if !self.injects_a_wake() {
                self.no_scheduler(selector);
            }
            return;
        } else if self.env.declaration.kind == DeclarationKind::Constant {
            "a constant"
        } else {
            "a value function"
        };
        self.results.diagnostics.emit(
            error(
                Category::Phase,
                codes::SCHEDULED_OUTSIDE_NODE,
                selector,
                format!(
                    "`scheduled()` asks a node's scheduler or alarm, and {what} is no node: it has \
                     no schedule of its own"
                ),
                "FN-9",
            )
            .with_note(
                "a node that injects `scheduler` or `alarm` asks it in a hook: `when scheduled() \
                 { ... }`",
            ),
        );
    }

    /// An operation on an endpoint (TIME-9): "Elsewhere each takes a
    /// temporal input of the enclosing function by its name, or `out`".
    /// `valid` and `modified` are also the selectors of a `when` header
    /// (TIME-3): "`modified()` subscribes to all temporal inputs;
    /// `modified(a, b)` subscribes to both named inputs, and similarly
    /// for more inputs ... `valid()` requires all temporal inputs to be
    /// valid; `valid(a, b)` requires both named inputs, and similarly
    /// for more inputs ... `valid([])` requires no inputs to be valid."
    pub(super) fn endpoint(
        &mut self,
        operation: EndpointOperation,
        name: &TokenSite,
        list: &SourceUse,
    ) -> (ExprKind, Type) {
        if let Some(unread) = self.unread_pack_call(list) {
            return unread;
        }
        let at = Location::new(self.env.file, name.span);
        self.reject_configuration(name, list);
        let arguments: Vec<_> = super::operands::arguments_of(list)
            .into_iter()
            .map(|(_, argument)| argument.ungrouped())
            .collect();
        // How many it takes: a selector may stand with none, and with
        // as many inputs as it names (TIME-3: "`modified(a, b)`
        // subscribes to both named inputs, and similarly for more
        // inputs").
        let (fewest, most) = match operation {
            EndpointOperation::Scheduled => (0, 0),
            EndpointOperation::Valid | EndpointOperation::Modified => (0, usize::MAX),
            _ => (1, 1),
        };
        if arguments.len() < fewest {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::ARGUMENT_MISSING,
                at,
                format!("`{}` is given no endpoint: it takes one", operation.name()),
                "TIME-9",
            ));
        }
        for surplus in arguments.iter().skip(most) {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::ARGUMENT_UNEXPECTED,
                surplus.at(),
                format!(
                    "`{}` takes {}, and this is one more",
                    operation.name(),
                    if most == 0 {
                        "no argument"
                    } else {
                        "one endpoint"
                    }
                ),
                "TIME-9",
            ));
        }
        // TIME-9: `scheduled()` is "a wake asked of the scheduler is due
        // in this evaluation", and `start` and `stop` are no evaluation
        // of the node: "A node that injects neither rejects it
        // (`inject.no_scheduler`), and so do `start` and `stop`
        // (`scheduled.lifecycle`)."
        if operation == EndpointOperation::Scheduled
            && let Some(hook @ (Hook::Start | Hook::Stop)) = self.modes.hook()
        {
            // The selector: `scheduled()`, its name to its `)`.
            let selector = list.at();
            let hook = if hook == Hook::Start { "start" } else { "stop" };
            self.results.diagnostics.emit(
                error(
                    Category::Phase,
                    codes::SCHEDULED_LIFECYCLE,
                    selector,
                    format!(
                        "`scheduled()` asks whether a wake is due in the node's evaluation, and \
                         `{hook}` is none"
                    ),
                    "TIME-9",
                )
                .with_note("a `when` asks it: `when scheduled() { ... }`"),
            );
        }
        // The endpoints named, each by its name. `valid([])` and
        // `modified([])` name none (TIME-3); any other sequence is no
        // endpoint, and is reported as one.
        let none = matches!(
            operation,
            EndpointOperation::Valid | EndpointOperation::Modified
        ) && matches!(arguments.as_slice(), [only]
if only.sequence() && only.view().entries().next().is_none());
        // TIME-9: "`scheduled()` is the handler selector for a wake by
        // the node's scheduler or alarm ... A node that injects neither
        // rejects it". With a scheduler it is the scheduler's
        // `is_scheduled_now`, and with an alarm it holds where no
        // temporal input has ticked: with neither it asks nothing.
        if operation == EndpointOperation::Scheduled && !self.injects_a_wake() {
            // The selector: `scheduled()`, its name to its `)`.
            let selector = list.at();
            self.no_scheduler(selector);
        }
        // TIME-9: "A node does not read its own result's tick". What else a
        // `modified(a, out)` names is read as it would be without `out`.
        let mut arguments = arguments;
        if let Some(read) = OwnTick::of(operation) {
            let given = arguments.len();
            arguments.retain(|argument| !self.own_tick(read, at, argument));
            if arguments.is_empty() && given != 0 && !none {
                return (ExprKind::Unread, read.ty());
            }
        }
        if matches!(
            operation,
            EndpointOperation::Valid
                | EndpointOperation::Modified
                | EndpointOperation::AllValid
                | EndpointOperation::DeltaValue
                | EndpointOperation::LastModified
                | EndpointOperation::Activate
                | EndpointOperation::Passivate
        ) && arguments
            .iter()
            .take(most)
            .any(|argument| self.pack_endpoint_base(argument).is_some())
        {
            return self.packed_endpoint(operation, at, arguments.iter().take(most));
        }
        // TIME-9, END-8: "A child of a collection is an endpoint whether
        // or not it is valid: `valid`, `modified`, `delta_value` and
        // `last_modified` take it, and `all_valid` where it is a
        // collection". It is given alone; `is_active`, `activate` and
        // `passivate` "operate on direct temporal inputs".
        if let [only] = arguments.as_slice()
            && matches!(
                operation,
                EndpointOperation::Valid
                    | EndpointOperation::AllValid
                    | EndpointOperation::Modified
                    | EndpointOperation::DeltaValue
                    | EndpointOperation::LastModified
            )
        {
            let reported = self.results.diagnostics.len();
            if let Some(found) = self.read_child_endpoint(only.view(), true, false) {
                let published = (found.as_ref()).map(|child| self.omission_removed(&child.ty));
                let published = published.cloned();
                let given = only.view();
                let read = self.child_operation(operation, at, given, (found, published), reported);
                self.check_child_all_valid(&read.0);
                return read;
            }
        }
        // END-11: `invalidate` takes a place in `out` too.
        if operation == EndpointOperation::Invalidate
            && let [only] = arguments.as_slice()
            && let Some(found) = self.invalidated_place(only)
        {
            return found;
        }
        let inputs: Option<Vec<LocalId>> = if arguments.is_empty() || most == 0 {
            None
        } else if none {
            Some(Vec::new())
        } else {
            Some(
                arguments
                    .iter()
                    .take(most)
                    .filter_map(|entry| self.endpoint_named(operation, entry))
                    .collect(),
            )
        };
        // TIME-3: `valid()` and `modified()` select every temporal input.
        // Report the call once in `start` if it selects any (TIME-5). A
        // pack that admits no entry gives no input to select (GEN-10c).
        if self.modes.hook() == Some(Hook::Start)
            && arguments.is_empty()
            && matches!(
                operation,
                EndpointOperation::Valid | EndpointOperation::Modified
            )
            && let Some(input) = self
                .temporal_inputs()
                .into_iter()
                .find(|&input| self.pack_cardinality(input).1 != Some(0))
        {
            let name = self.flow.locals()[input].name.clone();
            self.input_lifecycle(list.at(), &name);
        }
        // TIME-5: `start` "gives none to an endpoint operation".
        if self.modes.hook() == Some(Hook::Start)
            && let Some(inputs) = &inputs
        {
            let given: Vec<String> = inputs
                .iter()
                .filter(|input| Some(**input) != self.flow.out())
                .map(|input| self.flow.locals()[*input].name.clone())
                .collect();
            for input in given {
                self.input_lifecycle(at, &input);
            }
        }
        // TIME-5: every input is passive in stop; neither operation
        // may change its subscription there.
        if self.modes.hook() == Some(Hook::Stop)
            && matches!(
                operation,
                EndpointOperation::Activate | EndpointOperation::Passivate
            )
            && let Some(inputs) = &inputs
        {
            for &input in inputs {
                self.results.diagnostics.emit(activity_in_stop(
                    operation,
                    at,
                    &self.flow.locals()[input].name,
                ));
            }
        }
        // TIME-9: "`all_valid` takes only a type with children or a
        // window; another endpoint, a set's among them, is rejected
        // (`endpoint.argument`)". A type with children is "a list, a
        // tuple, a struct and a dictionary", and "A window is valid and
        // all valid as TYPE-11 has it": core's END-9, "`all_valid(x)`
        // where it holds at least its minimum".
        if operation == EndpointOperation::AllValid
            && let Some(inputs) = &inputs
        {
            for (input, given) in inputs.iter().zip(&arguments) {
                let ty = &self.flow.locals()[*input].ty;
                if !self.takes_all_valid(ty) {
                    self.results
                        .diagnostics
                        .emit(invalid_all_valid_shape(ty, given.at()));
                }
            }
        }
        let writes = operation == EndpointOperation::Invalidate;
        if let (Some(inputs), Some(out)) = (&inputs, self.flow.out())
            && inputs.contains(&out)
        {
            match self.modes.hook() {
                Some(Hook::Start) => self.out_lifecycle(
                    at,
                    "`out` is neither read nor written in `start`".to_string(),
                ),
                Some(Hook::Stop) if writes => {
                    self.out_lifecycle(at, "`out` is read in `stop`, and not written".to_string());
                }
                _ => {}
            }
        }
        let ty = match operation {
            EndpointOperation::Valid
            | EndpointOperation::AllValid
            | EndpointOperation::Modified
            | EndpointOperation::Scheduled
            | EndpointOperation::IsActive => BOOL,
            // END-3: "`delta_value(x)` returns what `x` published this
            // cycle, a `delta<T>` for an endpoint of T (the language's
            // TYPE-16). For a scalar it is the value published".
            EndpointOperation::DeltaValue => {
                let input = inputs.as_ref().and_then(|inputs| inputs.first()).copied();
                let of = input.map(|input| self.flow.locals()[input].ty.clone());
                // FN-16: "the endpoint operations take them (TIME-9),
                // `delta_value` aside ... A read of the value or of the
                // `delta_value` of one rejects".
                if let Some(input) = input.filter(|&input| self.designates(input)) {
                    self.ref_read(input, None, RefRead::Delta, at);
                    Type::Unknown
                } else if let Some(delta) = of
                    .as_ref()
                    .and_then(|of| self.endpoint_delta_type(self.omission_removed(of), at))
                {
                    // END-3, TIME-1, TIME-4: reading a direct input's
                    // delta requires its admission, including in a result
                    // or nullable place. A delta is not a whole payload
                    // read of every child of a type with children.
                    if let Some(input) = input.filter(|&input| self.is_temporal_input(input))
                        && self.modes.hook() != Some(Hook::Start)
                    {
                        self.delta_read(input, at);
                    }
                    delta
                } else {
                    Type::Unknown
                }
            }
            // END-6: a `datetime?`.
            EndpointOperation::LastModified => nullable(Type::Scalar(Scalar::Datetime)),
            EndpointOperation::Invalidate
            | EndpointOperation::Activate
            | EndpointOperation::Passivate => Type::Unknown,
        };
        (ExprKind::Endpoint { operation, inputs }, ty)
    }

    /// Core's bound activity query names one packed direct input (TIME-9, FN-19).
    pub(super) fn packed_activity(
        &mut self,
        name: &TokenSite,
        argument: &SourceUse,
        given: Option<&CallArguments>,
    ) -> Option<(ExprKind, Type)> {
        self.modes.hook()?;
        let argument = endpoint_argument(argument);
        self.pack_endpoint_base(&argument)?;
        self.modes.take_eval();
        let (kind, ty) = self.packed_endpoint(
            EndpointOperation::IsActive,
            Location::new(self.env.file, name.span),
            std::iter::once(&argument),
        );
        self.endpoint_generics(name, given, &kind);
        Some((kind, ty))
    }

    /// Read a named endpoint selection without reading any of its payloads.
    /// Keep regular operands in the same order, so a multi-input selector
    /// has the same meaning when some of its inputs are packed.
    fn packed_endpoint<'s>(
        &mut self,
        operation: EndpointOperation,
        at: Location,
        arguments: impl Iterator<Item = &'s SourceUse>,
    ) -> (ExprKind, Type) {
        let mut inputs = Vec::new();
        let mut delta = Type::Unknown;
        for argument in arguments {
            let packed = self.pack_endpoint_base(argument);
            let input = if let Some((pack, base)) = &packed {
                let pack = *pack;
                let naming = Some(base.at());
                let mut input = self.with_position(Modes::NAMING, naming, |typer| {
                    typer.expression(argument, None)
                });
                input.ty = match &input.kind {
                    ExprKind::PackEntry { key, .. } => self.packed_input_type(pack, Some(key)),
                    // GEN-7: a heterogeneous pack's entries get their types in its instance.
                    ExprKind::DeferredPackRead
                        if matches!(
                            operation,
                            EndpointOperation::IsActive | EndpointOperation::DeltaValue
                        ) && type_pack(
                            &self.env.signature.parameters[pack],
                            &self.env.signature.generics,
                        )
                        .is_some() =>
                    {
                        None
                    }
                    ExprKind::DeferredPackRead => self.packed_input_type(pack, None),
                    _ => None,
                }
                .cloned()
                .unwrap_or(Type::Unknown);
                if matches!(input.kind, ExprKind::Unread) {
                    continue;
                }
                input
            } else if let Some(local) = self.endpoint_named(operation, argument) {
                Expr {
                    kind: ExprKind::EndpointOf(local),
                    ty: self.flow.locals()[local].ty.clone(),
                    at: argument.at(),
                    category: ValueCategory::Unsettled,
                    widened: false,
                }
            } else {
                continue;
            };
            let written = argument.text().to_string();
            if self.modes.hook() == Some(Hook::Start)
                && !matches!(&input.kind, ExprKind::EndpointOf(local) if Some(*local) == self.flow.out())
            {
                self.input_lifecycle(at, &written);
            }
            if self.modes.hook() == Some(Hook::Stop)
                && matches!(
                    operation,
                    EndpointOperation::Activate | EndpointOperation::Passivate
                )
            {
                self.results
                    .diagnostics
                    .emit(activity_in_stop(operation, at, &written));
            }
            if operation == EndpointOperation::AllValid && !self.takes_all_valid(&input.ty) {
                self.results
                    .diagnostics
                    .emit(invalid_all_valid_shape(&input.ty, input.at));
            }
            if operation == EndpointOperation::DeltaValue
                && let Some((pack, _)) = packed
            {
                delta = self.packed_delta_type(pack, argument, &input, at);
            }
            inputs.push(input);
        }
        let ty = match operation {
            EndpointOperation::Activate | EndpointOperation::Passivate => Type::Unknown,
            EndpointOperation::DeltaValue => delta,
            EndpointOperation::LastModified => nullable(Type::Scalar(Scalar::Datetime)),
            _ => BOOL,
        };
        (ExprKind::PackedEndpoint { operation, inputs }, ty)
    }

    /// TIME-1, TIME-4 and END-3: a delta reads just the selected endpoint.
    fn packed_delta_type(
        &mut self,
        pack: LocalId,
        argument: &SourceUse,
        input: &Expr,
        at: Location,
    ) -> Type {
        if self.designates(pack) {
            self.ref_read(pack, Some(argument.text()), RefRead::Delta, at);
            return Type::Unknown;
        }
        let Some(delta) = self.endpoint_delta_type(self.omission_removed(&input.ty), at) else {
            return Type::Unknown;
        };
        if self.modes.hook() != Some(Hook::Start) {
            let key = match &input.kind {
                ExprKind::PackEntry { key, .. } => Some(EntryKey::Key(key.clone())),
                _ => self.entry_key(pack, argument.view()),
            };
            if key.is_some() {
                self.pack_input_read(pack, key, argument.view(), false);
            }
        }
        if input.ty == Type::Unknown {
            Type::Unknown
        } else {
            delta
        }
    }

    /// The generic arguments written on an endpoint operation, held to
    /// what the operation is: core declares each with one type, the
    /// type the endpoint holds, `valid<T>(input: endpoint<T>)` (TIME-9).
    pub(super) fn endpoint_generics(
        &mut self,
        name: &TokenSite,
        given: Option<&CallArguments>,
        kind: &ExprKind,
    ) {
        let Some(given) = given else {
            return;
        };
        let [(at, argument)] = given.arguments.as_slice() else {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::GENERIC_ARGUMENT_COUNT,
                Location::new(self.env.file, name.span),
                format!(
                    "`{}` takes 1 generic argument and is given {}",
                    name.text.as_ref(),
                    given.arguments.len()
                ),
                "GEN-8",
            ));
            return;
        };
        let held = match argument {
            Argument::Type(held) => held,
            Argument::NoResult => return,
            Argument::Constant(_) => {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::GENERIC_ARGUMENT_KIND,
                    *at,
                    format!(
                        "`{}` takes the type its endpoint holds, and this is a value",
                        name.text.as_ref()
                    ),
                    "GEN-14",
                ));
                return;
            }
        };
        // A child that holds another type is no endpoint of the one
        // written either (EXPR-5).
        if let ExprKind::ChildEndpoint { child, .. } = kind {
            if whole(held) && whole(&child.ty) && child.ty != *held {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::TYPE_MISMATCH,
                    *at,
                    format!(
                        "`{}<{held}>` takes an endpoint of `{held}`, and this child holds `{}`",
                        name.text.as_ref(),
                        child.ty
                    ),
                    "EXPR-5",
                ));
            }
            return;
        }
        if let ExprKind::PackedEndpoint { inputs, .. } = kind {
            for input in inputs {
                if whole(held) && whole(&input.ty) && input.ty != *held {
                    self.results.diagnostics.emit(error(
                        Category::Type,
                        codes::TYPE_MISMATCH,
                        *at,
                        format!(
                            "`{}<{held}>` takes an endpoint of `{held}`, and this input holds `{}`",
                            name.text.as_ref(),
                            input.ty
                        ),
                        "EXPR-5",
                    ));
                }
            }
            return;
        }
        let ExprKind::Endpoint {
            inputs: Some(inputs),
            ..
        } = kind
        else {
            return;
        };
        // An input that holds another type is no endpoint of the one
        // written (EXPR-5). What is not known has been reported.
        let other: Vec<String> = inputs
            .iter()
            .map(|input| &self.flow.locals()[*input])
            .filter(|input| whole(held) && whole(&input.ty) && input.ty != *held)
            .map(|input| format!("`{}` holds `{}`", input.name, input.ty))
            .collect();
        if !other.is_empty() {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                *at,
                format!(
                    "`{}<{held}>` takes an endpoint of `{held}`, and {}",
                    name.text.as_ref(),
                    other.join(" and ")
                ),
                "EXPR-5",
            ));
        }
    }

    /// Reports the generic arguments written on `scheduled<...>()`, at
    /// `node` with its name `name`. TIME-9: "`scheduled()` is the
    /// handler selector", and core declares no function of the name: it
    /// has no generic parameter for a call to give one to (GEN-8: "A
    /// call may supply its generic arguments as a generic constructor
    /// does"). The read pass keeps no arguments for a name no
    /// declaration binds, so they are counted as written.
    pub(super) fn scheduled_generics(&mut self, node: &SourceUse, name: &TokenSite) {
        // GEN-8: count written generic arguments, excluding recovered errors.
        let call = node.construction();
        let given = call
            .view()
            .inputs()
            .iter()
            .filter(|i| {
                i.role == crate::body::terms::Role::Generic
                    && call.body().origin(i.at).form != crate::body::WrittenForm::Error
            })
            .count();
        if given == 0 {
            return;
        }
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::GENERIC_ARGUMENT_COUNT,
                Location::new(self.env.file, name.span),
                format!(
                    "`{}` takes no generic arguments and is given {given}",
                    name.text.as_ref()
                ),
                "GEN-8",
            )
            .with_note("`scheduled()` is the handler selector, and asks the node's own wake"),
        );
    }

    /// The argument of an `endpoint<T>` parameter (TIME-9): "A call
    /// gives an `endpoint<T>` parameter a temporal input of the
    /// enclosing node by its name, or `out`, and nothing else".
    ///
    /// The input is named and not read: its payload may be invalid, and
    /// the function is given the endpoint to ask. In a graph or a value
    /// function there is no enclosing node, and nothing to give.
    pub(super) fn endpoint_given(&mut self, node: &SourceUse) -> Expr {
        self.read_endpoint_given(node, false)
    }

    /// The endpoint an argument of an endpoint operation names: a
    /// temporal parameter of the node, or its injected `out`. Any other
    /// is reported (`endpoint.argument`).
    fn endpoint_named(
        &mut self,
        operation: EndpointOperation,
        node: &SourceUse,
    ) -> Option<LocalId> {
        let local = node.is_name().then(|| self.source_local(node)).flatten();
        // TIME-9: only direct inputs have a subscription to change.
        let input_only = matches!(
            operation,
            EndpointOperation::Activate | EndpointOperation::Passivate
        );
        // END-4: invalidate clears this node's own output. A direct
        // input, including a ref input, is another node's endpoint.
        let output_only = operation == EndpointOperation::Invalidate;
        match local {
            Some(local)
                if if output_only {
                    Some(local) == self.flow.out()
                } else {
                    self.is_temporal_input(local) || (!input_only && Some(local) == self.flow.out())
                } =>
            {
                Some(local)
            }
            _ => {
                self.results.diagnostics.emit(error(
                    Category::Phase,
                    codes::ENDPOINT_ARGUMENT,
                    node.at(),
                    if output_only {
                        "`invalidate` takes this node's own `out`".to_string()
                    } else {
                        format!(
                            "`{}` takes a temporal input of `{}` by its name{}",
                            operation.name(),
                            self.env.declaration.name,
                            if input_only { "" } else { ", or `out`" }
                        )
                    },
                    if output_only { "END-4" } else { "TIME-9" },
                ));
                // This is already an endpoint; rejecting mutation does
                // not read its payload as well, notably for ref (ERR-9).
                if output_only && local.is_some_and(|local| self.is_temporal_input(local)) {
                    return None;
                }
                // A pack, or a slice of one (FN-19d), has no value to read.
                if self.pack_named(node.view()).is_some() {
                    return None;
                }
                // Read for what it reports itself. The argument is
                // rejected already, so what it reads of an input is not
                // judged as well (ERR-9).
                let frame = self.flow.present().len();
                let inputs = self.temporal_inputs();
                self.flow.prove(inputs.iter().copied().map(Fact::Valid));
                self.flow
                    .prove(inputs.into_iter().map(children::all_valid_fact));
                self.expression(node, Some(&Type::Unknown));
                self.flow.cut_facts(frame);
                None
            }
        }
    }
}

impl Typer<'_> {
    /// TYPE-11: a duration window's delta takes a result or nullable
    /// place, because a tick where a value only leaves has no delta.
    /// `removed_value` takes a result, including at a nullable result place.
    pub(super) fn plain_cycle_reads(&mut self, statements: &[Stmt]) {
        // The checked reads are identified by address. The walk visits
        // the CheckedDelta of either admitted form before its read.
        let mut taken: Vec<*const Expr> = Vec::new();
        let mut reports = Vec::new();
        let rejected = |at, message| {
            error(
                Category::Phase,
                codes::PAYLOAD_UNGUARDED,
                at,
                message,
                "TYPE-11",
            )
        };
        let program = self.env.program;
        walk_statement_nodes(statements, &mut |node| {
            let Node::Expression(value) = node else {
                return;
            };
            if let ExprKind::CheckedDelta(read) = &value.kind {
                taken.push(&**read);
                return;
            }
            if !reads_cycle(program, value) || taken.contains(&std::ptr::from_ref(value)) {
                return;
            }
            let delta = match &value.kind {
                ExprKind::Endpoint {
                    inputs: Some(inputs),
                    ..
                } => inputs.first().map(|&input| &self.flow.locals()[input].ty),
                ExprKind::ChildEndpoint { child, .. } => Some(&child.ty),
                ExprKind::PackedEndpoint { inputs, .. } => inputs.first().map(|input| &input.ty),
                // `removed_value`, of any window.
                _ => {
                    reports.push(
                        rejected(
                            value.at,
                            "this is `removed_value`, which has no value in a cycle in which nothing \
                             leaves the window, and its place takes no `result`"
                                .to_string(),
                        )
                        .with_note("read it where a `result<V, error>` is taken (ERR-14)"),
                    );
                    None
                }
            };
            if let Some(of) = delta
                && duration_window(of.omission_removed())
            {
                reports.push(
                    rejected(
                        value.at,
                        format!(
                            "this is the `delta_value` of a `{of}`, a window of a duration, which \
                             has no delta where a value only leaves it"
                        ),
                    )
                    .with_note("give it a nullable place or a `result<V, error>` place (ERR-14)"),
                );
            }
        });
        for report in reports {
            self.results.diagnostics.emit(report);
        }
    }
}

/// True for a window of a duration, `rolling_window<f64, 3s, 1s>`, which
/// a value leaves by its age, whether or not one arrives (TYPE-11).
fn duration_window(ty: &Type) -> bool {
    matches!(
        ty,
        Type::RollingWindow { maximum, .. } if matches!(maximum.value, ConstantValue::Duration(_))
    )
}

/// Whether a generic node has a read whose admission or result form
/// depends on the shape of an input or of a child of one (GEN-7q, TIME-1,
/// ERR-14, TYPE-11). With the instance's signature and generic arguments
/// available, check only the affected shapes.
pub(crate) fn node_endpoint_reads(
    module: &Module,
    declaration: usize,
    concrete: Option<(&Signature, &[Argument])>,
) -> bool {
    if module.phases.get(declaration) != Some(&Some(Phase::Node)) {
        return false;
    }
    let Some(Detail::Callable(signature)) = module.details.get(declaration) else {
        return false;
    };
    if signature.generics.is_empty() {
        return false;
    }
    let Some(Some(body)) = module.bodies.get(declaration) else {
        return false;
    };
    let parameters: Vec<_> = signature
        .generics
        .iter()
        .map(|generic| generic.at)
        .collect();
    let depends_on_shape = |local: LocalId, delta: bool| {
        let Some(parameter) = signature.parameters.get(local) else {
            return false;
        };
        if parameter.constant || parameter.reference {
            return false;
        }
        let source = parameter.ty.omission_removed();
        let unsettled = matches!(source, Type::Parameter { .. })
            || delta
                && matches!(source, Type::RollingWindow { maximum, .. }
                    if maximum.value.names_one_of(&parameters));
        unsettled
            && concrete.is_none_or(|(concrete, _)| {
                let ty = concrete.parameters[local].ty.omission_removed();
                if delta {
                    duration_window(ty)
                } else {
                    whole_read_depends_on_shape(ty)
                }
            })
    };
    // GEN-7q.1: a child whose type is a type parameter, `d["a"]` of a
    // `dict<str, T>`. Its shape is the argument the instance gives.
    let child_depends_on_shape = |ty: &Type| {
        let Type::Parameter { at, .. } = ty else {
            return false;
        };
        let Some(position) = parameters.iter().position(|parameter| parameter == at) else {
            return false;
        };
        concrete.is_none_or(|(_, arguments)| {
            matches!(
                arguments.get(position),
                Some(Argument::Type(ty)) if whole_read_depends_on_shape(ty)
            )
        })
    };
    let mut pending = false;
    walk_statement_nodes(&body.statements, &mut |node| {
        if !pending && let Node::Expression(value) = node {
            pending = match &value.kind {
                ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                    depends_on_shape(*local, false)
                }
                ExprKind::Endpoint {
                    operation: EndpointOperation::DeltaValue,
                    inputs: Some(inputs),
                } => inputs
                    .first()
                    .is_some_and(|&local| depends_on_shape(local, true)),
                _ => false,
            };
        }
    });
    pending || reads_child_where(&body.statements, &child_depends_on_shape)
}

/// Whether a whole read of a `ty` has an admission or a form that a scalar's
/// has not: a struct, a tuple or a fixed list needs its `all_valid` (TIME-1),
/// and a read of a dictionary or an unsized list can fail (ERR-14).
fn whole_read_depends_on_shape(ty: &Type) -> bool {
    children::read_whole_all_valid(ty)
        || matches!(ty, Type::Dict { .. } | Type::List { size: None, .. })
}

/// Whether `statements` read a child whose type `wanted` holds of, in the
/// body of an anonymous function they call or pass on too (FN-14). A child
/// that an endpoint operation or an inferred `let` names is not read there
/// (TIME-9, ERR-14). A part of an ordinary value counts as well: the
/// instance then reads its body again, and that read needs no guard.
fn reads_child_where(statements: &[Stmt], wanted: &dyn Fn(&Type) -> bool) -> bool {
    // The named children are identified by address. The walk visits what
    // names a child before the child.
    let mut named: Vec<*const Expr> = Vec::new();
    let mut found = false;
    walk_nested_calls(statements, &mut |value| match &value.kind {
        ExprKind::ChildEndpoint { child, .. } | ExprKind::ChildEndpointOf(child) => {
            named.push(&**child);
        }
        ExprKind::Index { .. } | ExprKind::Field { .. } | ExprKind::BoundChild(_) => {
            found |= wanted(&value.ty) && !named.contains(&std::ptr::from_ref(value));
        }
        _ => {}
    });
    found
}

/// The shape of an endpoint.
#[ext(EndpointShapes)]
impl Type {
    /// TIME-9: `all_valid` takes a window or a type with children, or a `V?` of
    /// one (TYPE-9). An unknown type is not judged. What a type parameter is
    /// known to be is for its declaration to say (`takes_all_valid` of the
    /// typing pass).
    pub fn all_valid_shape(&self) -> bool {
        let shape = children::of_nullable(self);
        children::collection(shape)
            || matches!(shape, Type::RollingWindow { .. } | Type::Unknown)
            || matches!(shape, Type::Nullable(payload) if **payload == Type::Unknown)
    }

    /// TIME-9a.3: these core calls can use the structure of a list or
    /// dictionary without taking an ordinary value from its children.
    pub fn structure_only(&self, program: &crate::Program, callee: &crate::hir::Callee) -> bool {
        callee
            .declaration()
            .is_some_and(|id| super::held::structure_only(self, program, id))
    }

    /// TIME-9a: whether a declared endpoint lacks a whole value because
    /// it or a child is abstract. Atomic payloads remain whole.
    pub fn has_abstract_endpoint(&self, program: &crate::Program) -> bool {
        super::held::has_abstract_child(program, self)
    }

    /// TYPE-12: a struct whose fields contain a window cannot be read
    /// as an ordinary value even when its concrete type is known. A walk
    /// that runs out of instances also keeps the connection structural.
    pub fn has_window_field(&self, program: &crate::Program) -> bool {
        !matches!(super::held::struct_with_a_window(program, self), Ok(None))
    }
}

impl Typer<'_> {
    /// TIME-9, GEN-7q.2: whether `all_valid` takes an endpoint of `ty`. An
    /// input whose type is a type parameter is one only where the
    /// declaration makes it one, whatever a call gives (GEN-7 D1).
    fn takes_all_valid(&self, ty: &Type) -> bool {
        match ty {
            Type::Parameter { at, .. } => {
                self.parameter_takes_all_valid(ty, *at, &self.requirement_facts())
            }
            Type::PackMember { .. } => self.requires_struct(ty),
            // TYPE-9: a `T?` has the children of the `T`.
            Type::Nullable(payload)
                if matches!(**payload, Type::Parameter { .. } | Type::PackMember { .. }) =>
            {
                self.takes_all_valid(payload)
            }
            _ => ty.all_valid_shape(),
        }
    }

    /// TIME-9: "`all_valid` takes only a type with children or a window;
    /// another endpoint, a set's among them, is rejected
    /// (`endpoint.argument`)", where `read` asks it of a child.
    fn check_child_all_valid(&mut self, read: &ExprKind) {
        let ExprKind::ChildEndpoint {
            operation: EndpointOperation::AllValid,
            child,
        } = read
        else {
            return;
        };
        if let Some(ty) = self.refused_child_type(child) {
            let report = invalid_all_valid_shape(&ty, child.at);
            self.results.diagnostics.emit(report);
        }
    }

    /// TIME-9, GEN-7 D1: a type of `child`, recovered without settling its
    /// HIR, that `all_valid` does not take. Each way in which the `requires`
    /// can hold is judged with its own facts.
    fn refused_child_type(&self, child: &Expr) -> Option<Type> {
        if !children::dependent_projection(child) {
            return (!self.takes_all_valid(&child.ty)).then(|| child.ty.clone());
        }
        self.requirement_facts().iter().find_map(|facts| {
            let mut types = self.child_types(child, facts).into_iter();
            types.find(|ty| match ty {
                Type::Parameter { at, .. } => {
                    !self.parameter_takes_all_valid(ty, *at, std::slice::from_ref(facts))
                }
                _ => !self.takes_all_valid(ty),
            })
        })
    }

    /// The types of the child `value` with each type that `facts` leave for
    /// a receiver, unknown where they leave one open. The type of `value`
    /// itself stays as declared.
    fn child_types(&self, value: &Expr, facts: &ArmFacts) -> Vec<Type> {
        let receivers = |base: &Expr| -> Vec<Type> {
            let types = self.child_types(base, facts);
            (types.iter())
                .flat_map(|ty| self.receiver_types(ty, facts))
                .collect()
        };
        match &value.kind {
            ExprKind::DeferredMember {
                base,
                name,
                instance_name: None,
                ..
            } if children::dependent_projection(value) => receivers(base)
                .iter()
                .map(|ty| self.member_type(ty, name))
                .collect(),
            ExprKind::Index { base, index } if children::dependent_projection(base) => {
                receivers(base)
                    .iter()
                    .map(|ty| self.indexed_type(ty, index))
                    .collect()
            }
            _ => vec![value.ty.clone()],
        }
    }

    /// The types left for `ty` where it is a type parameter (GEN-7d), and
    /// `ty` itself where they are not known.
    fn receiver_types(&self, ty: &Type, facts: &ArmFacts) -> Vec<Type> {
        let Type::Parameter { at, .. } = ty else {
            return vec![ty.clone()];
        };
        let left = self.flow.types_left(*at);
        if !left.is_empty() {
            return left;
        }
        if let Some(field) = self.flow.fields().iter().find(|field| field.at == *at) {
            return field.choices.clone().unwrap_or_else(|| vec![ty.clone()]);
        }
        facts.listed(ty, *at, &mut Vec::new())
    }

    /// [`Typer::takes_all_valid`] of the type parameter `at`, which is `ty`,
    /// where the `requires` holds in one of the ways `arms`.
    fn parameter_takes_all_valid(&self, ty: &Type, at: Location, arms: &[ArmFacts]) -> bool {
        // The name a loop over types binds: its choices, where they are
        // known, are all there is to judge.
        if let Some(field) = self.flow.fields().iter().find(|field| field.at == at) {
            let choices = field.choices.as_ref();
            return choices.is_none_or(|types| types.iter().all(Type::all_valid_shape));
        }
        let generics = &self.env.signature.generics;
        let generic = generics.iter().find(|generic| generic.at == at);
        // GEN-10, FN-19: an entry of a pack has its type in the instance.
        if generic.is_none_or(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
            || self.requires_struct(ty)
        {
            return true;
        }
        // GEN-7d: each choice that the whole `requires` leaves is one.
        let left = self.flow.types_left(at);
        if !left.is_empty() && left.iter().all(Type::all_valid_shape) {
            return true;
        }
        !arms.is_empty() && arms.iter().all(|facts| facts.take_all_valid(at))
    }

    /// What holds in each way in which the declaration's `requires` can
    /// hold, without those that leave nothing (GEN-3b.5). Nothing is known
    /// in the one way there is where it has none.
    fn requirement_facts(&self) -> Vec<ArmFacts> {
        let Some(condition) = self.env.declaration.written_condition(self.env.program) else {
            return vec![ArmFacts::default()];
        };
        let arms = condition_arms(&condition, true);
        arms.iter().filter_map(|arm| self.arm_facts(arm)).collect()
    }

    /// What the relations of `arm` say of the type parameters. `None` where
    /// they leave nothing for one (GEN-3b.5).
    fn arm_facts(&self, arm: &[ArmTerm]) -> Option<ArmFacts> {
        let mut facts = ArmFacts::default();
        for (term, holds) in arm {
            // GEN-3: a denied `!=` is an `==`.
            let predicate = match (term.predicate(), *holds) {
                (Some(predicate), true) => predicate,
                (Some(Predicate::NotEqual), false) => Predicate::Equal,
                _ => continue,
            };
            let Some((left, right)) = term.predicate_pair() else {
                continue;
            };
            if predicate == Predicate::Membership && right.category_operand() {
                if Categories::written(&right).within(Categories::ANY_STRUCT) {
                    facts.structs.extend(self.named_parameter(&left));
                }
                continue;
            }
            let read = |left, right| self.relation_members(Some(predicate), left, right);
            let equal = predicate == Predicate::Equal;
            let turned = equal.then(|| read(&right, &left)).flatten();
            for (at, members) in [read(&left, &right), turned].into_iter().flatten() {
                let types: Option<Vec<Type>> = members
                    .iter()
                    .map(|member| self.env.written_of(member.owner, member.used).cloned())
                    .collect();
                match types.as_deref() {
                    Some([Type::Parameter { at: other, .. }]) if equal => {
                        facts.same.connect([at, *other].into_iter());
                    }
                    Some([_, ..]) => {
                        let types = types.unwrap_or_default();
                        facts.relations.push((at, types, predicate));
                    }
                    _ => {}
                }
            }
        }
        self.leave_admitted(arm, &mut facts)?;
        Some(facts)
    }

    /// GEN-3b.5, GEN-7d: takes from `facts` each listed type that the rest
    /// of `arm` rules out. `None` where a relation has none left.
    fn leave_admitted(&self, arm: &[ArmTerm], facts: &mut ArmFacts) -> Option<()> {
        let own = self.env.generic_locations();
        let fixed = |ty: &Type| whole(ty) && !mentions(ty, &own);
        let mut linked = ParameterLinks::default();
        for (term, _) in arm {
            linked.connect(term.generic_reads(self.env.program));
        }
        // GEN-3b.5: a list reduced to one type settles another equation.
        // Retry all lists with it before keeping any derived receivers.
        loop {
            let mut settled = false;
            // GEN-3e: `T is Shape` leaves the structs that inherit from it too.
            let equations: Vec<_> = (facts.relations.iter())
                .filter_map(|(at, types, predicate)| match types.as_slice() {
                    [only] if *predicate != Predicate::Is => Some((*at, only.clone())),
                    _ => None,
                })
                .collect();
            // Only closed lists can rule a trial out. One list per
            // parameter suffices since admits_trial_in checks the rest.
            let mut domains = Vec::new();
            for generic in &self.env.signature.generics {
                let choices = facts
                    .relations
                    .iter()
                    .filter(|(at, types, predicate)| {
                        *at == generic.at && *predicate != Predicate::Is && types.iter().all(fixed)
                    })
                    .map(|(_, types, _)| types)
                    .min_by_key(|types| types.len());
                if let Some(types) = choices
                    && types.len() > 1
                {
                    domains.push((generic.at, types.clone()));
                }
            }
            let mut derived = Vec::new();
            for (at, types, predicate) in &mut facts.relations {
                if *predicate == Predicate::Is {
                    continue;
                }
                let related = linked.related([*at]);
                let multiple = types.len() > 1;
                let mut trials = Vec::new();
                types.retain(|ty| {
                    if !fixed(ty) {
                        return true;
                    }
                    let trial = self.completed_trial(&[(*at, ty)], &equations, &facts.same);
                    if !self.admits_trial_in(&trial, arm) {
                        return false;
                    }
                    // GEN-3b.5, GEN-7q: each receiver needs one compatible
                    // assignment of the other finite lists in this arm.
                    let remaining: Vec<_> = domains
                        .iter()
                        .filter(|(of, _)| {
                            related.contains(of) && !trial.iter().any(|(given, _)| given == of)
                        })
                        .map(|(of, choices)| (*of, choices.iter().collect::<Vec<_>>()))
                        .collect();
                    // As for ordinary_trials, an incomplete product proves
                    // no exclusion. Keep the direct trial in that case.
                    let count = remaining
                        .iter()
                        .fold(1usize, |n, (_, choices)| n.saturating_mul(choices.len()));
                    if !remaining.is_empty()
                        && count <= crate::INSTANCES
                        && !combinations(&remaining).into_iter().any(|mut choices| {
                            choices.push((*at, ty));
                            let given = self.completed_trial(&choices, &equations, &facts.same);
                            self.admits_trial_in(&given, arm)
                        })
                    {
                        return false;
                    }
                    trials.push(trial);
                    true
                });
                if types.is_empty() {
                    return None;
                }
                settled |= multiple && types.len() == 1;
                // What each type that is left gives another parameter bounds it.
                if trials.len() == types.len() {
                    for generic in &self.env.signature.generics {
                        let given = trials.iter().map(|trial| {
                            trial.iter().find_map(|(of, given)| match given {
                                Argument::Type(ty) if *of == generic.at && fixed(ty) => Some(ty),
                                _ => None,
                            })
                        });
                        if generic.at != *at
                            && let Some(given) = given.collect::<Option<Vec<_>>>()
                        {
                            let given = given.into_iter().cloned().collect();
                            derived.push((generic.at, given, Predicate::Membership));
                        }
                    }
                }
            }
            if !settled {
                facts.relations.extend(derived);
                return Some(());
            }
        }
    }

    /// The trial that gives parameters their listed types, with all that the
    /// `equations` of an arm then settle (GEN-3c): under `T == Box<U>`, the
    /// type of U gives that of T, and the type of T that of U. The
    /// parameters that are the `same` have one type.
    fn completed_trial(
        &self,
        choices: &[(Location, &Type)],
        equations: &[(Location, Type)],
        same: &ParameterLinks,
    ) -> Vec<(Location, Argument)> {
        let generics = &self.env.signature.generics;
        let own = self.env.generic_locations();
        let mut found: Vec<Option<Argument>> = vec![None; generics.len()];
        let give = |found: &mut Vec<Option<Argument>>, at: Location, given: &Argument| {
            let class = same.related([at]);
            for (generic, slot) in generics.iter().zip(found) {
                if class.contains(&generic.at) {
                    slot.get_or_insert_with(|| given.clone());
                }
            }
        };
        for &(at, ty) in choices {
            give(&mut found, at, &Argument::Type(ty.clone()));
        }
        loop {
            let before = found.iter().flatten().count();
            for (at, pattern) in equations {
                let map: Vec<_> = (generics.iter().zip(&found))
                    .filter_map(|(generic, given)| Some((generic.at, given.as_ref()?)))
                    .collect();
                let written = substitute_within(pattern, &map);
                let actual = map.iter().find_map(|(of, given)| match given {
                    Argument::Type(ty) if of == at => Some(ty.clone()),
                    _ => None,
                });
                if let Some(actual) = actual {
                    infer(pattern, &actual, generics, &mut found);
                } else if whole(&written) && !mentions(&written, &own) {
                    give(&mut found, *at, &Argument::Type(written));
                }
            }
            for (slot, generic) in generics.iter().enumerate() {
                if let Some(given) = found[slot].clone() {
                    give(&mut found, generic.at, &given);
                }
            }
            if found.iter().flatten().count() <= before {
                let settled = generics.iter().zip(found);
                return settled
                    .filter_map(|(generic, given)| Some((generic.at, given?)))
                    .collect();
            }
        }
    }
}

/// What one way in which a `requires` can hold says of the type parameters
/// (GEN-7 D1).
#[derive(Default)]
struct ArmFacts {
    /// Those that a category makes structs.
    structs: Vec<Location>,
    /// The types that a relation leaves for a parameter.
    relations: Vec<(Location, Vec<Type>, Predicate)>,
    /// Those that are one type.
    same: ParameterLinks,
}

impl ArmFacts {
    /// Whether `parameter` is a type that `all_valid` takes. The outer form
    /// decides, so a type written with other parameters, `T == list<U>`, is
    /// enough (TIME-9).
    fn take_all_valid(&self, parameter: Location) -> bool {
        let mut taken = self.same.related(self.structs.iter().copied());
        // A parameter can be proved by another, so go on while one is.
        loop {
            let before = taken.len();
            for (at, types, _) in &self.relations {
                let takes = |ty: &Type| match ty {
                    Type::Parameter { at, .. } => taken.contains(at),
                    _ => ty.all_valid_shape(),
                };
                if !taken.contains(at) && types.iter().all(takes) {
                    taken.extend(self.same.related([*at]));
                }
            }
            if taken.len() == before {
                return taken.contains(&parameter);
            }
        }
    }

    /// The types listed for the parameter `at`, which is `ty`, and `ty`
    /// itself where none are. `asked` ends `T in {U} && U in {T}`.
    fn listed(&self, ty: &Type, at: Location, asked: &mut Vec<Location>) -> Vec<Type> {
        let class = self.same.related([at]);
        // Every relation bounds it. The one that says most is read: `T is
        // Shape` leaves structs unnamed, and a type that names a parameter
        // may be open.
        let bound = (self.relations.iter())
            .filter(|(of, ..)| class.contains(of))
            .min_by_key(|(_, types, predicate)| {
                let open = |ty: &&Type| names_parameter(ty);
                (
                    types.iter().filter(open).count(),
                    *predicate == Predicate::Is,
                )
            });
        let Some((_, types, _)) = bound.filter(|_| !asked.contains(&at)) else {
            return vec![ty.clone()];
        };
        asked.push(at);
        let listed = (types.iter())
            .flat_map(|ty| match ty {
                Type::Parameter { at, .. } => self.listed(ty, *at, asked),
                _ => vec![ty.clone()],
            })
            .collect();
        asked.pop();
        listed
    }
}

/// TIME-9: the report where [`Typer::takes_all_valid`] does not hold.
fn invalid_all_valid_shape(ty: &Type, at: Location) -> Diagnostic {
    let report = error(
        Category::Phase,
        codes::ENDPOINT_ARGUMENT,
        at,
        format!(
            "`all_valid` takes a type with children (a list, a tuple, a struct or a dictionary) \
             or a window, and `{ty}` is neither"
        ),
        "TIME-9",
    )
    .with_note(
        "a type with children is a list, a tuple, a struct or a dictionary; a window is a \
         `rolling_window`",
    );
    let Type::Parameter { .. } = ty else {
        return report;
    };
    report.with_note(format!(
        "nothing in the declaration makes `{ty}` one, whatever a call gives (GEN-7q): \
         `requires {ty} in struct` does, and an `atomic<{ty}>` is whole for every `{ty}`"
    ))
}

/// TIME-5: every input is passive in `stop`.
fn activity_in_stop(operation: EndpointOperation, at: Location, input: &str) -> Diagnostic {
    error(
        Category::Phase,
        codes::INPUT_LIFECYCLE,
        at,
        format!(
            "`{}` cannot change the activity of `{input}` in `stop`: every input is passive",
            operation.name(),
        ),
        "TIME-5",
    )
}
