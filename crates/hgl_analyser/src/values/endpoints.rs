//! The endpoint operations, `valid(input)`, `modified(input)` and the
//! rest, and the argument of an `endpoint<T>` parameter: each names a
//! temporal input of the node, or `out`, and does not read it (TIME-9).
//! Part of the typing pass ([`super`]); a child of a type with children
//! named as an endpoint is read in [`super::children`].

use super::SourceUse;
use crate::body::{
    Slot, Term, TokenSite,
    terms::{CoreName, Head},
};
use hgl_diagnostics::{Category, Diagnostic, Location};

use super::fit::{not_null, nullable, reads_cycle, whole};
use super::forwarded_packs::ForwardedInput;
use super::inference::type_pack;
use super::node::RefRead;
use super::operands::ungrouped;
use super::{BOOL, Fact, Typer, children};
use crate::hir::{
    EndpointOperation, Expr, ExprKind, Hook, LocalId, Node, PackEndpointSelection, PackKey, Stmt,
    ValueCategory, walk_statement_nodes,
};
use crate::program::{DeclarationKind, Module, Phase, Role};
use crate::types::{
    Argument, CallArguments, ConstantValue, Detail, NamedKind, Scalar, Signature, Type,
};
use crate::{codes, error};

impl<'a> Typer<'a> {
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
        let what = if self.env.anonymous.is_some() {
            "an anonymous function"
        } else if self.env.testing() {
            "a test"
        } else if self.modes.graph {
            "a graph"
        } else if matches!(
            self.env.declaration.kind,
            DeclarationKind::Function(Role::Temporal)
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
        let arguments: Vec<_> = super::calls::arguments_of(list)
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
            && let Some(hook @ (Hook::Start | Hook::Stop)) = self.modes.hook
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
        if matches!(
            operation,
            EndpointOperation::Valid
                | EndpointOperation::Modified
                | EndpointOperation::AllValid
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
                return self.child_operation(operation, at, only.view(), found, reported);
            }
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
        // TIME-5: `start` "gives none to an endpoint operation".
        if self.modes.hook == Some(Hook::Start)
            && let Some(inputs) = &inputs
        {
            let given: Vec<String> = inputs
                .iter()
                .filter(|input| Some(**input) != self.flow.out)
                .map(|input| self.flow.locals[*input].name.clone())
                .collect();
            for input in given {
                self.input_lifecycle(at, &input);
            }
        }
        // TIME-5: every input is passive in stop; neither operation
        // may change its subscription there.
        if self.modes.hook == Some(Hook::Stop)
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
                    &self.flow.locals[input].name,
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
                let ty = &self.flow.locals[*input].ty;
                if !all_valid_shape(ty) {
                    self.results
                        .diagnostics
                        .emit(invalid_all_valid_shape(ty, given.at()));
                }
            }
        }
        let writes = operation == EndpointOperation::Invalidate;
        if let (Some(inputs), Some(out)) = (&inputs, self.flow.out)
            && inputs.contains(&out)
        {
            match self.modes.hook {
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
                let of = input.map(|input| self.flow.locals[input].ty.clone());
                // TYPE-16: "`signal`: None". An input that may be left
                // out is its shape under a `?`.
                let none = of
                    .as_ref()
                    .is_some_and(|of| matches!(not_null(Some(of)), Some(Type::Signal)));
                // FN-16: "the endpoint operations take them (TIME-9),
                // `delta_value` aside ... A read of the value or of the
                // `delta_value` of one rejects".
                if let Some(input) = input.filter(|&input| self.designates(input)) {
                    self.ref_read(input, None, RefRead::Delta, at);
                    Type::Unknown
                } else if none {
                    self.results.diagnostics.emit(
                        error(
                            Category::Shape,
                            codes::DELTA_UNSUPPORTED_SHAPE,
                            at,
                            format!(
                                "`{}` has no delta",
                                of.as_ref().map_or(String::new(), ToString::to_string)
                            ),
                            "TYPE-16",
                        )
                        .with_note("a `signal` has no payload, and publishes no value of its own"),
                    );
                    Type::Unknown
                } else {
                    // END-3, TIME-1, TIME-4: reading a direct input's
                    // delta requires its admission, including in a result
                    // or nullable place. A delta is not a whole payload
                    // read of every child of a type with children.
                    if let Some(input) = input.filter(|&input| self.is_temporal_input(input))
                        && self.modes.hook != Some(Hook::Start)
                    {
                        self.delta_read(input, at);
                    }
                    of.map_or(Type::Unknown, Type::delta)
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

    /// FN-19: a direct selection of one of this node's temporal inputs.
    /// A subsequent field or index is handled by the child endpoint reader.
    fn pack_endpoint_base(&self, node: &SourceUse) -> Option<(LocalId, SourceUse)> {
        if !node.direct()
            || !matches!(
                node.term(),
                Term::Apply {
                    head: Head::Identity(CoreName::GetItem),
                    ..
                }
            )
        {
            return None;
        }
        let base = node.operand(crate::body::terms::Operand::Base)?.ungrouped();
        let pack = self.source_local(&base)?;
        (self.is_temporal_input(pack) && self.env.signature.parameters.get(pack)?.pack.is_some())
            .then_some((pack, base))
    }

    /// Core's bound activity query names one packed direct input (TIME-9, FN-19).
    pub(super) fn packed_activity(
        &mut self,
        name: &TokenSite,
        argument: &SourceUse,
        given: Option<&CallArguments>,
    ) -> Option<(ExprKind, Type)> {
        self.modes.hook?;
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

    /// The identity of a selected input. A declaration can know a written
    /// key before it knows the shape of that entry (FN-19, GEN-7).
    pub(super) fn pack_endpoint_selection(&self, value: &Expr) -> Option<PackEndpointSelection> {
        match &value.kind {
            ExprKind::PackEntry { pack, key } => Some(PackEndpointSelection {
                pack: *pack,
                key: Some(key.clone()),
            }),
            ExprKind::DeferredPackRead => {
                // A positional argument wrapper can have the same span
                // as the selection it holds.
                let written = self
                    .retained_operand(super::Read::Selection, value.at)?
                    .retain()
                    .condition_term();
                if written.span() != value.at.span {
                    return None;
                }
                let (pack, _) = self.pack_endpoint_base(&written)?;
                Some(PackEndpointSelection {
                    pack,
                    key: self.endpoint_key(written.view()),
                })
            }
            _ => None,
        }
    }

    /// The constant key in a direct pack selection that awaits its instance.
    pub(super) fn endpoint_key(&self, written: super::Written<'_>) -> Option<PackKey> {
        match self
            .read_value(written.operand(crate::body::terms::Operand::Key)?, None)
            .ok()?
        {
            ConstantValue::Int(position) => {
                Some(PackKey::Position(usize::try_from(position).ok()?))
            }
            ConstantValue::Str(name) => Some(PackKey::Name(name)),
            _ => None,
        }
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
        for argument in arguments {
            let input = if let Some((pack, base)) = self.pack_endpoint_base(argument) {
                let naming = Some(base.at());
                let mut input = self.with_position(
                    |modes| &mut modes.naming,
                    naming,
                    |typer| typer.expression(argument, None),
                );
                input.ty = match &input.kind {
                    ExprKind::PackEntry { key, .. } => self.packed_input_type(pack, Some(key)),
                    // GEN-7: a heterogeneous pack's entries get their types in its instance.
                    ExprKind::DeferredPackRead
                        if operation == EndpointOperation::IsActive
                            && type_pack(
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
                    ty: self.flow.locals[local].ty.clone(),
                    at: argument.at(),
                    category: ValueCategory::Unsettled,
                    widened: false,
                }
            } else {
                continue;
            };
            let written = argument.text().to_string();
            if self.modes.hook == Some(Hook::Start)
                && !matches!(&input.kind, ExprKind::EndpointOf(local) if Some(*local) == self.flow.out)
            {
                self.input_lifecycle(at, &written);
            }
            if self.modes.hook == Some(Hook::Stop)
                && matches!(
                    operation,
                    EndpointOperation::Activate | EndpointOperation::Passivate
                )
            {
                self.results
                    .diagnostics
                    .emit(activity_in_stop(operation, at, &written));
            }
            if operation == EndpointOperation::AllValid && !all_valid_shape(&input.ty) {
                self.results
                    .diagnostics
                    .emit(invalid_all_valid_shape(&input.ty, input.at));
            }
            inputs.push(input);
        }
        let ty = if matches!(
            operation,
            EndpointOperation::Activate | EndpointOperation::Passivate
        ) {
            Type::Unknown
        } else {
            BOOL
        };
        (ExprKind::PackedEndpoint { operation, inputs }, ty)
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
            .map(|input| &self.flow.locals[*input])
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

    /// For core's activity query, defer a child's shape until its pack
    /// entry is fitted, then apply the direct-input rule (TIME-9, GEN-7).
    pub(super) fn read_endpoint_given(&mut self, node: &SourceUse, defer_child: bool) -> Expr {
        let at = node.at();
        let named = endpoint_argument(node);
        // TIME-9: "a child of one, `parts[1]`, `quote.bid` or
        // `parts[i]`", in a hook.
        let reported = self.results.diagnostics.len();
        if self.modes.hook.is_some()
            && let Some(found) = self.read_child_endpoint(named.view(), defer_child, true)
        {
            if let Some(child) = found {
                self.child_in_start(at, &child);
                let ty = Type::Endpoint(Box::new(child.ty.clone()));
                return Expr {
                    kind: ExprKind::ChildEndpointOf(Box::new(child)),
                    ty,
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                };
            }
            if self.results.diagnostics.len() != reported {
                return Expr {
                    kind: ExprKind::Unread,
                    ty: Type::Unknown,
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                };
            }
        }
        let local = named
            .is_name()
            .then(|| self.source_local(&named))
            .flatten()
            .filter(|&local| {
                self.modes.hook.is_some()
                    && (self.is_temporal_input(local) || Some(local) == self.flow.out)
            });
        let Some(local) = local else {
            self.results.diagnostics.emit(
                error(
                    Category::Phase,
                    codes::ENDPOINT_ARGUMENT,
                    at,
                    "an `endpoint<T>` parameter takes a temporal input of the node by its \
                     name, or `out`"
                        .to_string(),
                    "TIME-9",
                )
                .with_note(if self.modes.hook.is_some() {
                    "a state, a `const` parameter and an expression have no endpoint"
                } else {
                    "an endpoint is given in a node's hook: a graph and a value function have \
                     no input of their own to give"
                }),
            );
            return Expr {
                kind: ExprKind::Unread,
                ty: Type::Unknown,
                at,
                category: ValueCategory::Unsettled,
                widened: false,
            };
        };
        Expr {
            kind: ExprKind::EndpointOf(local),
            ty: Type::Endpoint(Box::new(self.flow.locals[local].ty.clone())),
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        }
    }

    /// FN-19, TIME-9: forwarding a node input pack to a borrowed slot
    /// takes its concrete entry’s endpoint without reading the payload.
    pub(super) fn borrow_forwarded_entry(
        &mut self,
        entry: Expr,
        input: Option<&ForwardedInput>,
    ) -> Expr {
        let at = entry.at;
        // TIME-9: only a hook borrows an input's endpoint; a node's
        // `expect` condition is no hook (FN-20), and borrows none.
        if let Some(input) = input.filter(|_| self.modes.hook.is_some()) {
            // The endpoint is of the input's own type, not of the payload
            // a hook's ordinary read of the entry gives (FN-12).
            let entry = Expr {
                ty: input.raw.clone(),
                ..entry
            };
            return Expr {
                ty: Type::Endpoint(Box::new(entry.ty.clone())),
                kind: ExprKind::ChildEndpointOf(Box::new(entry)),
                at,
                category: ValueCategory::Unsettled,
                widened: false,
            };
        }
        self.results.diagnostics.emit(error(
            Category::Phase,
            codes::ENDPOINT_ARGUMENT,
            at,
            "this forwarded value has no node input endpoint to borrow".to_string(),
            "TIME-9",
        ));
        Expr {
            kind: ExprKind::Unread,
            ty: Type::Unknown,
            category: ValueCategory::Unsettled,
            at,
            widened: false,
        }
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
                    Some(local) == self.flow.out
                } else {
                    self.is_temporal_input(local) || (!input_only && Some(local) == self.flow.out)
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
                // Read for what it reports itself. The argument is
                // rejected already, so what it reads of an input is not
                // judged as well (ERR-9).
                let frame = self.flow.present.len();
                let inputs = self.temporal_inputs();
                self.flow
                    .present
                    .extend(inputs.iter().copied().map(Fact::Valid));
                self.flow
                    .present
                    .extend(inputs.into_iter().map(children::all_valid_fact));
                self.expression(node, Some(&Type::Unknown));
                self.flow.present.truncate(frame);
                None
            }
        }
    }
}

impl Typer<'_> {
    /// TYPE-11: a duration window's delta takes a result or nullable
    /// place, because a tick where a value only leaves has no delta.
    /// `removed_value` of any window takes only a result.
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
                } => inputs.first().map(|&input| &self.flow.locals[input].ty),
                ExprKind::ChildEndpoint { child, .. } => Some(&child.ty),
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
/// depends on an input's shape (GEN-7, TIME-1, ERR-14, TYPE-11). With
/// the instance signature available, check only the affected shapes.
pub(crate) fn node_endpoint_reads(
    module: &Module,
    declaration: usize,
    concrete: Option<&Signature>,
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
            && concrete.is_none_or(|concrete| {
                let ty = concrete.parameters[local].ty.omission_removed();
                if delta {
                    duration_window(ty)
                } else {
                    children::read_whole_all_valid(ty)
                        || matches!(ty, Type::Dict { .. } | Type::List { size: None, .. })
                }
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
    pending
}

/// An argument of an endpoint operation or an `endpoint<T>` parameter as
/// every check reads it: EXPR-1, "Parentheses select grouping", so
/// `valid((quote.bid))` names what `valid(quote.bid)` does, and grouping
/// never changes what an argument is, its admission or its guard.
pub(super) fn endpoint_argument(node: &SourceUse) -> SourceUse {
    ungrouped(node.clone())
}

/// TIME-9: `all_valid` takes a window or a type with children. An unknown
/// or parameterised type can be checked where the instance supplies it.
fn all_valid_shape(ty: &Type) -> bool {
    matches!(
        ty,
        Type::List { .. }
            | Type::Tuple(_)
            | Type::Dict { .. }
            | Type::Named {
                kind: NamedKind::Struct,
                ..
            }
            | Type::RollingWindow { .. }
            | Type::Parameter { .. }
            | Type::Unknown
    )
}

fn invalid_all_valid_shape(ty: &Type, at: Location) -> Diagnostic {
    error(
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
    )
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
