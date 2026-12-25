//! A call written with a name: of a value function, of one of the
//! language's forms, of a struct, which constructs one, or of an enum,
//! which constructs a member, each read from what the name is bound to
//! (FN-4, EXPR-2, TYPE-5, TYPE-7). Part of the
//! typing pass ([`super`]); a call of an operator is read in
//! [`super::operators`].

use super::arguments::{applies, given_none};
use super::held::holds_trace;
use super::held::{atomic_in_ordinary, ordinary_place};
use super::operands::{generic_default, has_ordered_block};
use super::shared_packs::{
    bind_packs, contextual_inputs, forwards_caller_pack, is_pack, settled_packs, spreads_two_packs,
    supplies_pack, waiting_for_part, without_packs,
};
use crate::body::TokenSite;
use crate::declared::is_optional;
use crate::values::SourceUse;
use std::cell::OnceCell;
use std::collections::HashMap;

use hgl_diagnostics::{Category, Location};
use hgl_source::Span;

use super::dependent_packs::{PackTypes, dependent_slot};
use super::expressions::ExpressionFit;
use super::fit::{
    display_sized_type, not_null, open, placed, removes, unsized_at_sized_pattern, whole,
};
use super::held::{trace_input_type, trace_pack_type};
use super::inference::{
    ExplicitGenerics, Inferred, Places, generic_value_place, has_tuple_equation, infer_complete,
    infer_from_place, may_widen, mentions, pack_bounds, revisit_tuple_inputs, tuple_pack_bindings,
    widenable_parameter, widening_input,
};
use super::lifting::{fill_type, join_categories, preferred_call_role, settle_type};
use super::pack_entries::spread_operands;
use super::read_state::{PairEvaluation, PairPhases, PairScope, ValueUse};
use super::references::RefRead;
use super::slots::{Slot, Takes, must_be_given, null_is_omission, present, takes_any_size};
use super::unification::{bare_parameter, tuple_pack_cardinality, type_pack};
use super::{Fact, Read, Typer};
use crate::declared::{bind_result, names_parameter, substitute_within};
use crate::hir::{
    self, Callee, EndpointOperation, Expr, ExprKind, Form, Hook, Local, LocalId, ValueCategory,
};
use crate::program::{Binding, DeclarationKind, InterfaceKind, OperatorRef, Program, Role};
use crate::types::{
    Argument, CallArguments, ConstantValue, Detail, FunctionType, GenericKind, GenericParameter,
    NamedKind, Parameter, Signature, Type,
};
use crate::{codes, error, local_error};

/// GEN-13: sources of value arguments that must be checked once
/// their parameter types settle in a graph instance.
pub(super) struct DependentValues {
    name: TokenSite,
    supplied: Vec<(usize, SourceUse)>,
}

/// Maximum cached scope variants per pair call site.
const PAIR_SCOPE_CACHE_LIMIT: usize = 16;

impl PairPhases {
    fn at(list: &SourceUse) -> Self {
        let call = list.clone();
        #[cfg(test)]
        tests::PHASE_ROOTS.with(|count| count.set(count.get() + 1));
        Self {
            scope: call.at(),
            call,
            categories: HashMap::new(),
            probe_types: HashMap::new(),
            independent_value_results: HashMap::new(),
            local_reads: OnceCell::new(),
        }
    }

    /// Whether a local's declaration is in this pair root. A local is
    /// known by where it is declared, so this one tests the span.
    fn contains(&self, at: Location) -> bool {
        at.file == self.scope.file
            && self.scope.span.start <= at.span.start
            && at.span.end <= self.scope.span.end
    }

    /// Whether `call` is written in this pair root, by owner and
    /// preorder (#1649).
    fn contains_call(&self, call: &SourceUse) -> bool {
        self.call.store.contains_site(self.call.site(), call.site())
    }

    /// Find written uses of locals declared in this call (parameters,
    /// `let`, and `var` bindings whose category or assignment state may
    /// differ between a role probe and a committed read).
    fn index_local_reads(&self, typer: &Typer<'_>) -> HashMap<Location, Vec<u32>> {
        let mut reads = HashMap::<Location, Vec<u32>>::new();
        for used in crate::body::walk::references(self.call.body(), self.call.used) {
            if let Some(Binding::Local { at, .. }) =
                typer.env.program.binding_of(self.call.owner, used)
                && self.contains(*at)
            {
                let site = self.call.to(used).site();
                reads
                    .entry(*at)
                    .or_default()
                    .push(self.call.store.origin(site).source_order);
            }
        }
        for orders in reads.values_mut() {
            orders.sort_unstable();
        }
        reads
    }

    /// True when `local` is declared inside this pair root and has no
    /// resolved reference anywhere inside `call`, by preorder (#1649).
    fn local_unread_in(&self, typer: &Typer<'_>, local: &Local, call: &SourceUse) -> bool {
        // A call in another owner holds none of this root's reads.
        let within = if call.owner == self.call.owner {
            self.call.store.subtree(call.site())
        } else {
            0..0
        };
        self.contains(local.at)
            && self
                .local_reads
                .get_or_init(|| self.index_local_reads(typer))
                .get(&local.at)
                .is_none_or(|reads| {
                    let first = reads.partition_point(|&order| order < within.start);
                    reads.get(first).is_none_or(|&order| order >= within.end)
                })
    }
}

impl PairEvaluation {
    fn of(typer: &Typer<'_>) -> Self {
        Self {
            graph: typer.modes.graph(),
            testing: typer.env.testing(),
            value_code: typer.modes.value_code(),
            evaluating: typer.modes.evaluating(),
            integration: typer.env.integration(),
            generating: typer.modes.generating(),
            valued: typer.modes.valued(),
            under_test: typer.solver.depth(),
        }
    }

    fn matches(&self, other: &Self, ignore_value_mode: bool) -> bool {
        if ignore_value_mode {
            self.testing == other.testing
                && self.evaluating == other.evaluating
                && self.integration == other.integration
                && self.generating == other.generating
                && self.valued == other.valued
                && self.under_test == other.under_test
        } else {
            self == other
        }
    }
}

impl PairScope {
    fn of(typer: &Typer<'_>) -> Self {
        Self {
            locals: typer.flow.locals().to_vec(),
            assigned: typer.flow.assigned().to_vec(),
            facts: typer.flow.present().to_vec(),
            aliases: typer.flow.aliases().clone(),
            children: typer.flow.bound_children().clone(),
            captures: typer.flow.captures().clone(),
            anonymous: typer.env.anonymous.clone(),
            immediate_values: typer
                .anonymous_flow
                .as_ref()
                .and_then(|scope| scope.immediate_values.clone()),
            hook: typer.modes.hook(),
            callable: typer.modes.callable(),
            naming: typer.modes.naming(),
            binding_child: typer.modes.binding_child(),
            designating: typer.modes.designating(),
            range_bindings: typer.flow.unrolled_range_bindings().to_vec(),
            generic_bindings: typer.flow.bound().to_vec(),
            instance: typer.env.inputs.arguments.clone(),
            evaluation: PairEvaluation::of(typer),
            returned: typer.flow.returned(),
            projected_locals: Self::can_project_locals(typer),
        }
    }

    // Forwarded entries, hooks, and endpoint aliases can introduce reads
    // that the resolver did not record in the call's written subtree.
    fn can_project_locals(typer: &Typer<'_>) -> bool {
        typer.env.inputs.pack_inputs.is_none()
            && typer.flow.pack_passes().is_empty()
            && typer.env.inputs.pack_functions.is_empty()
            && typer.flow.aliases().is_empty()
            && typer.flow.bound_children().is_empty()
            && typer.flow.captures().is_empty()
            && typer.modes.hook().is_none()
    }

    fn matches(
        &self,
        typer: &Typer<'_>,
        phases: &PairPhases,
        call: &SourceUse,
        cached: ValueCategory,
        ignore_value_mode: bool,
    ) -> bool {
        let project_locals = self.projected_locals && Self::can_project_locals(typer);
        let ignored_fact = |fact: &Fact| {
            project_locals
                && fact_local(fact)
                    .and_then(|local| typer.flow.locals().get(local))
                    .is_some_and(|local| phases.local_unread_in(typer, local, call))
        };
        let anonymous_matches = match (&self.anonymous, &typer.env.anonymous) {
            (None, None) => true,
            (Some(probed), Some(current)) => {
                (probed == current
                    && self.immediate_values.as_ref()
                        == typer
                            .anonymous_flow
                            .as_ref()
                            .and_then(|scope| scope.immediate_values.as_ref()))
                    || (probed.first_local == current.first_local && !has_direct_return(call))
            }
            _ => false,
        };
        self.locals.len() == typer.flow.locals().len()
            && self
                .locals
                .iter()
                .zip(typer.flow.locals())
                .all(|(probed, current)| {
                    probed == current
                        || (project_locals
                            && probed.at == current.at
                            && probed.kind == current.kind
                            && probed.name == current.name
                            && (phases.local_unread_in(typer, current, call)
                                || (cached == ValueCategory::Connection
                                    && phases.contains(current.at)
                                    && probed.ty == current.ty
                                    && probed.category == ValueCategory::Value
                                    && current.category == ValueCategory::Connection)))
                })
            && self
                .assigned
                .iter()
                .zip(typer.flow.assigned())
                .enumerate()
                .all(|(index, (probed, current))| {
                    probed == current
                        || (project_locals
                            && phases.local_unread_in(typer, &typer.flow.locals()[index], call))
                })
            && self
                .facts
                .iter()
                .filter(|fact| !ignored_fact(fact))
                .eq(typer
                    .flow
                    .present()
                    .iter()
                    .filter(|fact| !ignored_fact(fact)))
            && self.aliases == *typer.flow.aliases()
            && self.children == *typer.flow.bound_children()
            && self.captures == *typer.flow.captures()
            && anonymous_matches
            && self.hook == typer.modes.hook()
            && self.callable == typer.modes.callable()
            && self.naming == typer.modes.naming()
            && self.binding_child == typer.modes.binding_child()
            && self.designating == typer.modes.designating()
            && self.range_bindings == typer.flow.unrolled_range_bindings()
            && self.generic_bindings == typer.flow.bound()
            && self.instance.as_deref().unwrap_or_default() == typer.env.instance()
            && self
                .evaluation
                .matches(&PairEvaluation::of(typer), ignore_value_mode)
            && self.returned == typer.flow.returned()
    }
}

/// The local a presence/admission fact refers to, when it names one.
fn fact_local(fact: &Fact) -> Option<LocalId> {
    match *fact {
        Fact::Present(local) | Fact::Valid(local) | Fact::Success(local) | Fact::Failure(local) => {
            Some(local)
        }
        Fact::Struct(local, _) => Some(local),
        Fact::AllValid(_)
        | Fact::ChildValid(_)
        | Fact::DeferredChildGuard { .. }
        | Fact::DeferredPackGuard { .. } => None,
    }
}

/// True when `node` contains a `return` statement targeting an enclosing
/// function (not nested inside an inner anonymous function).
fn has_direct_return(node: &SourceUse) -> bool {
    node.operations().any(|part| {
        matches!(part.term(), crate::body::Term::Leave { .. })
            && !part
                .body()
                .parents
                .ancestors(part.used.term)
                .take_while(|used| used.term != node.used.term)
                .any(|used| {
                    matches!(
                        part.body().term(used.term),
                        crate::body::Term::Lambda { .. }
                    )
                })
    })
}

impl<'a> Typer<'a> {
    // ---- Calls and constructions ----

    /// `callee(arguments)`: a call of a value function, or the
    /// construction of a struct.
    ///
    /// FN-4: "runtime/value evaluation chooses the value definition."
    /// A name left for the prelude, an operator, and a callee that is
    /// itself an expression are for later parts: the callee and the
    /// arguments are read, and the call has no type.
    pub(super) fn call(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        used: bool,
        fit: ExpressionFit,
    ) -> (ExprKind, Type) {
        let before = self.results.diagnostics.len();
        let (mut kind, ty) = self.call_read(node, expected, used, fit);
        if self.modes.defer_parts() {
            self.unread_rejected_callbacks(&mut kind, before);
        }
        (kind, ty)
    }

    /// FN-17, CTRL-12, OPS-2: a call read while part checks wait, as in a
    /// kept lambda, keeps no named callback that an error of this
    /// reading, since `before`, is about: the callback was rejected
    /// there, and a kept lambda's replay does not check it, while
    /// another reading of the call, as a field loop's for another field,
    /// keeps its own ([`Typer::check_selected_callback`], #1786). A
    /// lambda given is kept: an error in its body is its own reading's.
    fn unread_rejected_callbacks(&self, kind: &mut ExprKind, before: usize) {
        let ExprKind::Call { arguments, .. } = kind else {
            return;
        };
        let reports = self.results.diagnostics.as_slice();
        let reports = reports.get(before..).unwrap_or_default();
        for argument in arguments {
            let value = &mut argument.value;
            let named = matches!(&value.kind, ExprKind::StaticCallable(callee)
                if !matches!(callee.as_ref(), Callee::Anonymous(_)));
            if named
                && reports.iter().any(|report| {
                    report.severity == hgl_diagnostics::Severity::Error
                        && !super::part_equalities::is_part_report(report)
                        && super::inference::overlaps(report.primary, value.at)
                })
            {
                value.kind = ExprKind::Unread;
            }
        }
    }

    /// A direct call uses its selected signature. A callback parameter
    /// uses the function type in its local binding.
    pub(super) fn call_has_no_result(&self, callee: &Callee) -> bool {
        match callee {
            Callee::Parameter { parameter, .. } => self.flow.locals().get(*parameter).is_some_and(
                |local| matches!(&local.ty, Type::Function(template) if template.result.is_none()),
            ),
            callee => callee.has_result(self.env.program) == Some(false),
        }
    }

    /// A call, as the form or the function its callee names.
    fn call_read(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        used: bool,
        fit: ExpressionFit,
    ) -> (ExprKind, Type) {
        let (Some(callee), Some(list)) = (node.callee(), node.list_site().map(|_| node.clone()))
        else {
            return (ExprKind::Unread, Type::Unknown);
        };
        let direct = callee.ungrouped();
        if direct.lambda()
            && let Some(keyword) = direct.tokens().find(|token| token.is_fn()).cloned()
        {
            return self.call_anonymous(&direct, &keyword, &list, expected, node.at());
        }
        if direct.is_name()
            && let Some(index) = self.source_local(&direct)
            && let Type::Function(template) = self.flow.locals()[index].ty.clone()
            && let Some(name) = direct.name()
        {
            return self.call_function_parameter(&name, &list, index, &template);
        }
        // GEN-10: a runtime schema view has no ordinary value type.
        // Resolve the language form only where no declaration or local
        // binds that name (UNIT-10).
        if direct.is_name()
            && !direct.qualified()
            && let Some(name) = direct.name()
            && name.text.as_ref() == "schemas"
            && self.binding(&direct).is_none()
        {
            let entries = self.call_entries(&list);
            let one_positional = matches!(entries.as_slice(), [(false, None, _)])
                && list.spreads().next().is_none()
                && !node.configured();
            // Its pack operand names schema slots, so it is not a read
            // of the pack as an ordinary value (FN-19).
            let arguments: Vec<_> = entries
                .into_iter()
                .filter_map(|(_, _, argument)| {
                    let operand = argument.ungrouped();
                    if operand.is_name()
                        && self
                            .source_local(&operand)
                            .is_some_and(|local| self.names_pack(local))
                    {
                        return None;
                    }
                    Some(hir::Argument {
                        parameter: None,
                        pack: None,
                        value: self.read_source(&argument, Some(&Type::Unknown)),
                    })
                })
                .collect();
            if !one_positional || !arguments.is_empty() {
                self.results.diagnostics.emit(local_error(
                    Category::Type,
                    codes::local::SCHEMAS_FORM,
                    Location::new(self.env.file, name.span),
                    "`schemas` takes exactly one pack operand".to_string(),
                    "GEN-10",
                ));
            } else if used {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::TYPE_MISMATCH,
                    node.at(),
                    "a borrowed schema view cannot be used as an ordinary value".to_string(),
                    "GEN-10",
                ));
            }
            return (unread_call_kind(arguments), Type::Unknown);
        }
        // ERR-13: "as the callee of a call each is the form this
        // chapter defines, whatever else is in scope."
        if callee.is_name()
            && !callee.qualified()
            && let Some(name) = callee.name()
            && let Some(form) = self.result_form(
                &name,
                self.env.program.operand_use(node.owner, node.used),
                expected,
                fit,
            )
        {
            return form;
        }
        let found = callee
            .is_name()
            .then(|| callee.name())
            .flatten()
            .and_then(|name| self.named_declarations(&callee).map(|found| (name, found)));
        let Some((name, (module, declarations))) = found else {
            // TIME-9: "The operations on an endpoint are intrinsics of
            // the language". Nothing declares one, so its name is bound
            // to nothing; it is read in a node's hooks.
            if callee.is_name()
                && let Some(name) = callee.name()
                && self.binding(&callee).is_none()
                && let Some(operation) = self.hook_operation(name.text.as_ref())
            {
                return self.endpoint(operation, &name, &list);
            }
            // TIME-9: "`scheduled()` is the handler selector for a wake by
            // the node's scheduler or alarm". Core declares no function
            // of the name: where no hook stands it is judged as the
            // selector it is.
            if callee.is_name()
                && let Some(name) = callee.name()
                && self.binding(&callee).is_none()
                && EndpointOperation::language_form(name.text.as_ref())
                    == Some(EndpointOperation::Scheduled)
            {
                self.scheduled_outside_hooks(node.at());
                return self.unread_call(&list);
            }
            // The callee is an expression like any other, and is read
            // where it is written, for what it reads (FN-14: "An
            // anonymous function's scope is the scope around it plus its
            // parameters"): the call of what one gives,
            // `(fn(a) => fn(b) => a + b)(1)(2)`, and one
            // chosen by an `if` or taken from a list, `[fn() => x][0]()`.
            let called = self.read_source(&callee, Some(&Type::Unknown));
            // FN-7: "inference does not create a general callable value
            // type". An anonymous function has no type here, and a value
            // of a type is no function.
            if !open(&called.ty) {
                let mut report = error(
                    Category::Type,
                    codes::TYPE_MISMATCH,
                    callee.at(),
                    format!(
                        "this is `{}`, which is no function, and is called",
                        called.ty
                    ),
                    "FN-7",
                )
                .with_note(
                    "what is called is a function: one a module declares, or an anonymous one",
                );
                if direct.is_name()
                    && let Some(name) = direct.name()
                    && let Some(Binding::Local { at, .. }) = self.binding(&direct)
                    && let Some(hidden) = self
                        .env
                        .program
                        .hidden_callable_of(direct.owner, direct.used)
                {
                    report = report
                        .with_related(*at, format!("`{}` is bound here", name.text.as_ref()))
                        .with_related(hidden, "this function or operator is hidden by the binding");
                }
                self.results.diagnostics.emit(report);
            }
            return self.unread_call(&list);
        };
        // TIME-9: "The operations on an endpoint are core's native value
        // functions ... `modified` and `valid` are selectors in a `when`
        // header (TIME-3): there they are forms of the language, which
        // set subscription and admission." In a node's hooks each name
        // is read as the form it is, a selector or a guard among them,
        // whether core has declared the function or not: the call is of
        // core's own, and what it gives is the same.
        // So is one named through an alias of core, `c::valid(a)`: it is
        // core's `valid` however it is named.
        if self.modes.hook().is_some()
            && Some(module) == self.env.program.core()
            && let Some(operation) = EndpointOperation::language_form(name.text.as_ref())
        {
            return self.endpoint(operation, &name, &list);
        }
        self.written_call(&name, &list, (module, declarations), expected, None)
    }

    /// A call written with its callee's name, its generic arguments written
    /// (GEN-8) or not. GEN-19: with a constant name, core's `getattr_` is
    /// the read `x.name`, whatever candidates the operator has.
    /// GEN-19d, GEN-19e: core's `getitem_` of a list, a dictionary or a
    /// tuple is the read `x[k]`.
    pub(super) fn written_call(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        found: (usize, &[usize]),
        expected: Option<&Type>,
        generics: Option<&CallArguments>,
    ) -> (ExprKind, Type) {
        let call = self.env.program.operand_use(list.owner, list.used);
        if let Some(read) = self.constant_member_read(call, name, found, generics) {
            return read;
        }
        if generics.is_none()
            && let Some(read) = self.written_index_read(call, found)
        {
            return read;
        }
        self.call_named(name, list, found, expected, generics)
    }

    /// A call of what `name` is bound to: `declarations` of a module.
    /// `generics` is the generic arguments the call writes after the
    /// name, when it writes them (GEN-8).
    pub(super) fn call_named(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        (module, declarations): (usize, &[usize]),
        expected: Option<&Type>,
        generics: Option<&CallArguments>,
    ) -> (ExprKind, Type) {
        let program = self.env.program;
        let kind_of = |declaration: usize| program.modules[module].declarations[declaration].kind;
        let (value, temporal) = function_pair(program, module, declarations);
        // FN-4: a composition call takes the direct match before a
        // lifted one. Only the selected definition checks the signature.
        let function = match (self.modes.graph(), value, temporal) {
            (true, Some(value), Some(temporal)) => {
                let root = self.selection.pair_phases.is_none();
                if root {
                    self.selection.pair_phases = Some(PairPhases::at(list));
                }
                let (operands, all_fn_args_probed) =
                    self.pair_operands(name, list, module, (value, temporal));
                let open_callback_role = operands == ValueCategory::Unsettled
                    && self
                        .env
                        .signature
                        .parameters
                        .iter()
                        .any(|parameter| matches!(&parameter.ty, Type::Function(f) if f.value));
                self.selection.observe_callback_pair(open_callback_role);
                let selected = match preferred_call_role(true, [operands]) {
                    Role::Value => value,
                    Role::Temporal => temporal,
                };
                let call = if open_callback_role && self.env.inputs.unsettled_results.is_some() {
                    self.independent_pair(name, list, (module, value, temporal), expected, generics)
                } else if self.selection.probing_pair_role > 0
                    && !self.modes.evaluating()
                    && (selected == temporal || all_fn_args_probed)
                {
                    self.probe_selected_pair(
                        name,
                        list,
                        (module, selected),
                        selected == temporal,
                        expected,
                        generics,
                    )
                } else {
                    self.call_function(name, list, (module, selected), expected, generics)
                };
                if root {
                    self.selection.pair_phases = None;
                }
                return call;
            }
            (false, Some(value), Some(_))
                if self.selection.probing_pair_role > 0
                    && !self.modes.evaluating()
                    && self.value_pair_probe_shape(list, (module, value)) == Some(false) =>
            {
                if let Some(ty) = self.cached_probe_type(list, expected) {
                    return self.pair_probe_call((module, value), Some(ty));
                }
                Some(value)
            }
            (true, None, temporal) => temporal,
            (_, value, _) => value,
        };
        if let Some(declaration) = function {
            if kind_of(declaration).interface() == Some(InterfaceKind::Channel) {
                // SVC-13 item 1.
                if !self.channel_call_stands(name, list) {
                    return self.unread_call(list);
                }
            }
            return self.call_function(name, list, (module, declaration), expected, generics);
        }
        let structure = declarations
            .iter()
            .copied()
            .find(|&declaration| kind_of(declaration) == DeclarationKind::Struct);
        if let Some(declaration) = structure {
            // GEN-2: a generic struct "infers them from constructor
            // fields and expected type".
            let given = match not_null(expected) {
                Some(Type::Named {
                    module: expected_module,
                    declaration: expected_declaration,
                    arguments,
                    ..
                }) if (*expected_module, *expected_declaration) == (module, declaration) => {
                    Some(arguments.clone())
                }
                _ => None,
            };
            let settled = !expected.is_some_and(|ty| self.place_settles_late(ty));
            return self.construct(name, list, module, declaration, given, settled);
        }
        // TYPE-7: "A call of the enum's name constructs a member."
        let enumeration = declarations
            .iter()
            .copied()
            .find(|&declaration| kind_of(declaration) == DeclarationKind::Enum);
        if let Some(declaration) = enumeration {
            return self.enum_from(name, list, module, declaration);
        }
        let operator = declarations
            .iter()
            .copied()
            .find(|&declaration| kind_of(declaration) == DeclarationKind::Operator);
        if let Some(declaration) = operator {
            let operator = OperatorRef {
                module,
                declaration,
            };
            return self.call_operator(name, list, operator, expected, generics);
        }
        // NATIVE-6: "a native type is not constructed in HGL: a call of
        // its name rejects."
        let native = declarations
            .iter()
            .any(|&declaration| kind_of(declaration) == DeclarationKind::NativeType);
        if native {
            self.results.diagnostics.emit(
                error(
                    Category::Type,
                    codes::CALL_NOT_CALLABLE,
                    Location::new(self.env.file, name.span),
                    format!(
                        "`{}` is a native type, and no call constructs one",
                        name.text.as_ref()
                    ),
                    "NATIVE-6",
                )
                .with_note("a value of a native type comes from a native function"),
            );
        }
        if let Some(&adaptor) = declarations
            .iter()
            .find(|&&declaration| kind_of(declaration).is_adaptor())
        {
            let declared = program.modules[module].declarations[adaptor].at;
            let at = Location::new(self.env.file, name.span);
            self.adaptor_use(name.text.as_ref(), at, declared, "is not called");
        }
        if temporal.is_some() {
            // FN-3: "A runtime body calls only value functions, and so
            // does a value function." FN-4: "A bad selected signature
            // is an error, not fallback to the other role." TST-3, and
            // the owner on hhenson/hgl_spec#162: "inside of a test,
            // outside of eval / run only const fns can be called", as in
            // an application's statements (UNIT-14); the code is
            // proposed as `call.role`.
            let (place, rule) = if self.env.testing() {
                ("a test, outside an `eval` or a `run`,", "TST-3")
            } else if self.modes.value_code() {
                ("an application's statement", "UNIT-14")
            } else if self.modes.hook().is_some() {
                ("a hook", "FN-3")
            } else if self.modes.generating() {
                ("a source", "FN-3")
            } else {
                ("a value function", "FN-3")
            };
            self.results.diagnostics.emit(error(
                Category::FunctionKind,
                codes::CALL_ROLE,
                Location::new(self.env.file, name.span),
                format!(
                    "`{}` is a temporal function, and {place} calls value functions",
                    name.text.as_ref()
                ),
                rule,
            ));
        }
        self.unread_call(list)
    }

    /// `Side(1)` or `Side("buy")` (TYPE-7): "A call of the enum's name
    /// constructs a member. It takes one argument, by position, that is
    /// an `i64` or a `str`, and any other type rejects: `Side(1)` is the
    /// member whose number is 1, and `Side("buy")` the member of that
    /// exact name. Construction is checked: a constant that is no
    /// member's number or name rejects, and a value that is none fails
    /// where it is evaluated."
    fn enum_from(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        module: usize,
        declaration: usize,
    ) -> (ExprKind, Type) {
        let ty = Type::Named {
            name: name.text.as_ref().to_string(),
            module,
            declaration,
            arguments: Vec::new(),
            kind: NamedKind::Enum,
        };
        if let Some(spread) = super::pack_entries::spread_operands(list).next() {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::ARGUMENT_UNEXPECTED,
                spread.at(),
                format!(
                    "the constructor of `{}` takes one written value, with no pack spread",
                    name.text.as_ref()
                ),
                "TYPE-7",
            ));
            return (self.unread_call(list).0, ty);
        }
        let Some(argument) = self.one_argument(
            name,
            self.env.program.operand_use(list.owner, list.used),
            "TYPE-7",
        ) else {
            return (ExprKind::Unread, ty);
        };
        let argument = argument.retain();
        let (value, source) =
            self.expression_with_fit(&argument, None, ValueUse::Required, ExpressionFit::Value);
        let kind = if self.modes.graph()
            && matches!(value.ty, Type::Unknown)
            && !matches!(value.kind, ExprKind::Unread)
        {
            self.retain_read(Read::EnumInput, value.at, argument.view().to(source));
            ExprKind::DeferredEnumFrom(Box::new(value))
        } else {
            self.enum_from_value(&ty, value, Some(&argument))
        };
        (kind, ty)
    }

    /// During a tentative role probe, an inner pair call whose role is
    /// already decided avoids redundant nested committed reads (FN-4):
    /// - A temporal selection already proves the enclosing callback calls a
    ///   temporal declaration (`Role::Temporal`).
    /// - A value selection with no spreads, `var` parameters, or block
    ///   arguments returns its concrete result directly, or caches its
    ///   inferred generic result type across probes in the same `PairPhases`.
    fn probe_selected_pair(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        (module, selected): (usize, usize),
        is_temporal: bool,
        expected: Option<&Type>,
        generics: Option<&CallArguments>,
    ) -> (ExprKind, Type) {
        if is_temporal {
            self.selection.probe_saw_temporal = true;
            return self.pair_probe_call((module, selected), None);
        }
        let Some(concrete_result) = self.value_pair_probe_shape(list, (module, selected)) else {
            return self.call_function(name, list, (module, selected), expected, generics);
        };
        if concrete_result {
            return self.pair_probe_call((module, selected), None);
        }
        if let Some(ty) = self.cached_probe_type(list, expected) {
            return self.pair_probe_call((module, selected), Some(ty));
        }
        let scope = self
            .selection
            .pair_phases
            .as_ref()
            .filter(|phases| phases.contains_call(list))
            .map(|_| PairScope::of(self));
        let reported = self.results.diagnostics.len();
        let (kind, ty) = self.call_function(name, list, (module, selected), expected, generics);
        if !self.spent
            && self.results.diagnostics.len() == reported
            && whole(&ty)
            && let Some(scope) = scope
            && let Some(phases) = &mut self.selection.pair_phases
        {
            let entries = phases.probe_types.entry(list.site()).or_default();
            let entry = (scope, expected.cloned(), ty.clone());
            if entries.len() < PAIR_SCOPE_CACHE_LIMIT {
                entries.push(entry);
            } else if let Some(last) = entries.last_mut() {
                *last = entry;
            }
        }
        (kind, ty)
    }

    /// Look up a generic value pair's cached result type from an earlier
    /// graph-mode probe in the same `PairPhases`. Only entries previously
    /// verified as `ValueCategory::Value` with matching referenced locals
    /// match, so connection captures inside value callbacks are preserved.
    fn cached_probe_type(&self, list: &SourceUse, expected: Option<&Type>) -> Option<Type> {
        self.selection
            .pair_phases
            .as_ref()
            .filter(|phases| phases.contains_call(list))
            .and_then(|phases| {
                phases.probe_types.get(&list.site())?.iter().find_map(
                    |(scope, cached_expected, cached_ty)| {
                        (cached_expected.as_ref() == expected
                            && scope.matches(self, phases, list, ValueCategory::Value, true))
                        .then(|| cached_ty.clone())
                    },
                )
            })
    }

    /// Returns `Some(true)` when a value-selected pair can short-circuit
    /// immediately with its concrete declared result, `Some(false)` when its
    /// generic result can be cached by `PairPhases::probe_types`, and `None`
    /// when spreads, `var` parameters, or block arguments prevent skipping.
    fn value_pair_probe_shape(
        &self,
        list: &SourceUse,
        (module, declaration): (usize, usize),
    ) -> Option<bool> {
        if spread_operands(list).next().is_some() {
            return None;
        }
        let Some(Detail::Callable(signature)) =
            self.env.program.modules[module].details.get(declaration)
        else {
            return None;
        };
        if signature.parameters.iter().any(|parameter| parameter.var) {
            return None;
        }
        if self
            .call_entries(list)
            .iter()
            .any(|(_, _, node)| has_ordered_block(node))
        {
            return None;
        }
        Some(
            signature
                .result
                .as_ref()
                .is_none_or(|ty| !names_parameter(ty)),
        )
    }

    /// Lightweight call result returned during a discarded role probe once
    /// an inner pair's role is decided (FN-4).
    fn pair_probe_call(
        &self,
        (module, declaration): (usize, usize),
        override_ty: Option<Type>,
    ) -> (ExprKind, Type) {
        let ty = override_ty.unwrap_or_else(|| {
            match self.env.program.modules[module].details.get(declaration) {
                Some(Detail::Callable(signature)) => signature
                    .result
                    .as_ref()
                    .filter(|ty| !names_parameter(ty))
                    .cloned()
                    .unwrap_or(Type::Unknown),
                _ => Type::Unknown,
            }
        });
        let callee = Callee::Function {
            module,
            declaration,
            generics: Vec::new(),
            type_packs: Vec::new(),
            requirements: Vec::new(),
            defer_pack_members: false,
            contextual: Vec::new(),
            test_candidates: self.env.test_candidates,
            options: None,
        };
        (
            ExprKind::Call {
                callee,
                arguments: Vec::new(),
                form: Form::Named,
                text: None,
                braced: Vec::new(),
                lifted: false,
            },
            ty,
        )
    }

    /// Read the category of the supplied arguments before choosing a
    /// role. Omitted arguments are filled only by the selected signature.
    /// Also reports whether every written anonymous callback argument was
    /// probed with a role template (so short-circuiting a value selection
    /// cannot skip captures inside an unprobed `const fn` callback).
    fn pair_operands(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        module: usize,
        (value, temporal): (usize, usize),
    ) -> (ValueCategory, bool) {
        let cache = self
            .selection
            .pair_phases
            .as_ref()
            .filter(|phases| phases.contains_call(list));
        if let Some(phases) = cache
            && let Some(entries) = phases.categories.get(&list.site())
            && let Some((_, category, all_fn_args_probed)) = entries
                .iter()
                .find(|(scope, category, _)| scope.matches(self, phases, list, *category, false))
        {
            return (*category, *all_fn_args_probed);
        }
        #[cfg(test)]
        tests::PHASE_PROBES.with(|count| count.set(count.get() + 1));
        let scope = cache.map(|_| PairScope::of(self));
        let mark = self.mark();
        let callbacks = self.pair_callback_templates(name, list, module, (value, temporal));
        let mut all_fn_args_probed = true;
        let mut category =
            if self.env.inputs.pack_inputs.is_none() && spread_operands(list).next().is_some() {
                ValueCategory::Unsettled
            } else {
                self.forwarded_arguments(list)
                    .iter()
                    .map(|argument| self.category(&argument.value))
                    .fold(ValueCategory::Value, join_categories)
            };
        self.selection.probing_pair_role += 1;
        for (_, _, node) in self.call_entries(list) {
            if category == ValueCategory::Connection {
                break;
            }
            if !self.may_reread() {
                category = ValueCategory::Unsettled;
                break;
            }
            let operand = if let Some(&(value, temporal)) = callbacks.get(&node.at()) {
                self.pair_callback_category(&node, value, temporal)
            } else {
                if node.ungrouped().lambda() {
                    all_fn_args_probed = false;
                }
                let outer_saw_temporal =
                    std::mem::replace(&mut self.selection.probe_saw_temporal, false);
                let read = self.read_source(&node, None);
                let mut category = self.category(&read);
                if category == ValueCategory::Unsettled && !whole(&read.ty) {
                    category =
                        self.placed_pair_category(name, list, &node, module, (value, temporal));
                }
                self.selection.probe_saw_temporal = outer_saw_temporal;
                category
            };
            category = join_categories(category, operand);
        }
        self.selection.probing_pair_role -= 1;
        self.take_back(mark, false);
        // A probe can be unresolved or report a diagnostic the selected
        // signature must read for itself. Reuse only its category, and
        // never reuse a result cut short by the reading allowance.
        if !self.spent
            && let Some(scope) = scope
            && let Some(phases) = &mut self.selection.pair_phases
        {
            let entries = phases.categories.entry(list.site()).or_default();
            if entries.len() < PAIR_SCOPE_CACHE_LIMIT {
                entries.push((scope, category, all_fn_args_probed));
            } else if let Some(last) = entries.last_mut() {
                *last = (scope, category, all_fn_args_probed);
            }
        }
        (category, all_fn_args_probed)
    }

    /// FN-4, GEN-5: the category of an operand that has no type of its own,
    /// such as a call whose candidates differ only in their results. It is
    /// read as the parameter it is given to in each definition, the value
    /// definition's first: an all-scalar call takes that one.
    fn placed_pair_category(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        node: &SourceUse,
        module: usize,
        (value, temporal): (usize, usize),
    ) -> ValueCategory {
        let details = &self.env.program.modules[module].details;
        for declaration in [value, temporal] {
            let Some(Detail::Callable(signature)) = details.get(declaration) else {
                continue;
            };
            let Some(ty) = self
                .pair_arguments(name, list, signature)
                .into_iter()
                .find_map(|(given, ty)| (given.site() == node.site()).then_some(ty))
                .filter(|ty| whole(ty) && !names_parameter(ty))
            else {
                continue;
            };
            if !self.may_reread() {
                break;
            }
            let mark = self.mark();
            let read = self.read_source(node, Some(ty));
            let category = self.category(&read);
            if self.take_back(mark, false) && category != ValueCategory::Unsettled {
                return category;
            }
        }
        ValueCategory::Unsettled
    }

    /// The arguments written for the fixed parameters of `signature`, one
    /// definition of a pair, each with the type its parameter declares.
    fn pair_arguments(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        signature: &'a Signature,
    ) -> Vec<(SourceUse, &'a Type)> {
        let slots: Vec<_> = signature
            .parameters
            .iter()
            .map(|parameter| Slot {
                name: &parameter.name,
                configuration: parameter.configuration,
                constant: parameter.constant,
                ty: Type::Unknown,
                required: false,
                pack: parameter.pack,
                pack_bounds: (0, None),
                written_out: None,
                type_pack: None,
                listed: false,
                omits_null: false,
                any_size: takes_any_size(&parameter.ty),
            })
            .collect();
        let options: Vec<_> = signature
            .generics
            .iter()
            .filter(|generic| matches!(generic.kind, GenericKind::Value(_)))
            .map(|generic| generic.name.as_str())
            .collect();
        let mark = self.mark();
        let arguments = self.assign(name, list, &slots, Takes::Parameters, &options);
        self.take_back(mark, false);
        arguments
            .into_iter()
            .filter(|argument| argument.forwarded.is_none())
            .filter_map(|argument| {
                let parameter = signature.parameters.get(argument.slot?)?;
                (parameter.pack.is_none()).then_some((argument.value, &parameter.ty))
            })
            .collect()
    }

    /// GEN-6 and FN-17: find the written arguments that take callable
    /// templates of different roles. The selected signature checks the
    /// template's ordinary types (FN-4).
    fn pair_callback_templates(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        module: usize,
        (value, temporal): (usize, usize),
    ) -> HashMap<Location, (&'a FunctionType, &'a FunctionType)> {
        let program = self.env.program;
        let details = &program.modules[module].details;
        let (Some(Detail::Callable(value)), Some(Detail::Callable(temporal))) =
            (details.get(value), details.get(temporal))
        else {
            return HashMap::new();
        };
        let any_template = |signature: &Signature, value_role| {
            signature.parameters.iter().any(
                |parameter| matches!(&parameter.ty, Type::Function(ty) if ty.value == value_role),
            )
        };
        if !any_template(value, true) || !any_template(temporal, false) {
            return HashMap::new();
        }
        let given = |typer: &mut Self, signature: &'a Signature| {
            let arguments = typer.pair_arguments(name, list, signature).into_iter();
            arguments.filter_map(|(node, ty)| match ty {
                Type::Function(template) => Some((node, template.as_ref())),
                _ => None,
            })
        };
        let values: HashMap<_, _> = given(self, value)
            .map(|(node, template)| (node.at(), template))
            .collect();
        given(self, temporal)
            .filter_map(|(node, temporal)| {
                let at = node.at();
                let value = *values.get(&at)?;
                (value.value && !temporal.value).then_some((at, (value, temporal)))
            })
            .collect()
    }

    /// A value callable that either template admits leaves the role to the
    /// other arguments. A temporal-only callable or a connection capture
    /// selects the temporal definition (FN-4, GEN-6, FN-17).
    fn pair_callback_category(
        &mut self,
        node: &SourceUse,
        value: &FunctionType,
        temporal: &FunctionType,
    ) -> ValueCategory {
        let node = node.ungrouped();
        if node.lambda() {
            return self.anonymous_pair_category(&node, temporal);
        }
        if !(node.is_name() || node.reference()) {
            return ValueCategory::Value;
        }
        if let Some(local) = self.source_local(&node) {
            return match &self.flow.locals()[local].ty {
                Type::Function(template) if !template.value => ValueCategory::Connection,
                _ => ValueCategory::Value,
            };
        }
        let Some((module, declarations)) = self.named_declarations(&node) else {
            return ValueCategory::Value;
        };
        match function_pair(self.env.program, module, declarations) {
            (None, Some(_)) => return ValueCategory::Connection,
            (Some(_), _) => return ValueCategory::Value,
            _ => {}
        }
        if !declarations.iter().any(|&index| {
            self.env.program.modules[module].declarations[index].kind == DeclarationKind::Operator
        }) {
            return ValueCategory::Value;
        }

        // An operator reference names a set of candidates. The two
        // receiving templates still determine which candidates fit.
        let mark = self.mark();
        let read = self.function_argument(&node, value);
        let fits_value =
            self.take_back(mark, false) && matches!(read.kind, ExprKind::StaticCallable(_));
        if fits_value {
            return ValueCategory::Value;
        }
        if !self.may_reread() {
            return ValueCategory::Unsettled;
        }
        let mark = self.mark();
        let read = self.function_argument(&node, temporal);
        let fits_temporal =
            self.take_back(mark, false) && matches!(read.kind, ExprKind::StaticCallable(_));
        if fits_temporal {
            ValueCategory::Connection
        } else {
            ValueCategory::Value
        }
    }

    /// Whether a name occupies a call's callee or a written argument
    /// position. The argument reader owns both parentheses and braces.
    pub(super) fn is_call_operand(&self, node: &SourceUse) -> bool {
        let Some(parent) = node.parent() else {
            return false;
        };
        parent
            .callee()
            .is_some_and(|callee| callee.ungrouped() == *node)
            || (parent.list_site().is_some()
                && self
                    .call_entries(&parent)
                    .into_iter()
                    .any(|(_, _, value)| value.ungrouped() == *node))
    }

    /// EXPR-10 retains the rules of intrinsic forms. Where a form has
    /// no named parameter, no brace entry can bind to it.
    pub(super) fn reject_configuration(&mut self, form: &TokenSite, list: &SourceUse) {
        self.reject_options(form, list.view());
    }

    /// EXPR-10: a form with no configurable parameters still reads each entry.
    pub(super) fn reject_options(
        &mut self,
        form: &crate::body::TokenSite,
        call: super::Written<'_>,
    ) {
        for input in call.inputs() {
            if let crate::body::terms::Role::Configuration(name) = &input.role
                && let Some(value) = call.child_use(input.value)
            {
                self.results.diagnostics.emit(error(
                    Category::Name,
                    codes::ARGUMENT_UNKNOWN,
                    Location::new(self.env.file, name.span),
                    format!("`{}` has no parameter `{}`", form.text, name.text),
                    "EXPR-10",
                ));
                self.expression_use(value, Some(&Type::Unknown));
            }
        }
    }

    /// A call this pass does not read: its arguments are read for what
    /// they report themselves, with nothing expected of them.
    pub(super) fn unread_call(&mut self, list: &SourceUse) -> (ExprKind, Type) {
        let arguments = self
            .call_entries(list)
            .into_iter()
            .map(|(_, _, value)| hir::Argument {
                parameter: None,
                pack: None,
                value: self.unknown_operand(&value),
            })
            .collect();
        (unread_call_kind(arguments), Type::Unknown)
    }

    /// FN-4/17: an open callback selects neither role yet. Retain the call's
    /// operands for instance discovery, and the result if both signatures
    /// give it. A concrete binding rereads the selected body normally.
    fn independent_pair(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        (module, value, temporal): (usize, usize, usize),
        expected: Option<&Type>,
        generics: Option<&CallArguments>,
    ) -> (ExprKind, Type) {
        if self.selection.probing_pair_role > 0 {
            return (unread_call_kind(Vec::new()), Type::Unknown);
        }
        let other = self.independent_value_result(name, list, (module, value), expected, generics);
        let (mut kind, ty) = self.call_function(name, list, (module, temporal), expected, generics);
        if let ExprKind::Call { callee, .. } = &mut kind {
            *callee = Callee::Unread;
        }
        let common = other
            .filter(|result| result == &ty)
            .unwrap_or(Type::Unknown);
        (kind, common)
    }

    /// Read a generic value result in its own signature and lexical context.
    /// This discarded reading cannot change the state used by the other role.
    fn independent_value_result(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        (module, declaration): (usize, usize),
        expected: Option<&Type>,
        generics: Option<&CallArguments>,
    ) -> Option<Type> {
        let Detail::Callable(signature) = &self.env.program.modules[module].details[declaration]
        else {
            return None;
        };
        let result = signature.result.as_ref()?;
        if !names_parameter(result) {
            return Some(result.clone());
        }
        let site = list.site();
        let call = list.clone();
        if let Some(phases) = &self.selection.pair_phases
            && let Some(results) = phases.independent_value_results.get(&site)
            && let Some((_, _, ty)) = results.iter().find(|(scope, place, _)| {
                place.as_ref() == expected
                    && scope.matches(self, phases, &call, ValueCategory::Unsettled, false)
            })
        {
            return ty.clone();
        }
        let scope = PairScope::of(self);
        let mark = self.mark();
        let (_, result) = self.call_function(name, list, (module, declaration), expected, generics);
        let clean = self.take_back(mark, false);
        let result = clean.then_some(result);
        if let Some(phases) = &mut self.selection.pair_phases {
            let entries = phases.independent_value_results.entry(site).or_default();
            if entries.len() < PAIR_SCOPE_CACHE_LIMIT {
                entries.push((scope, expected.cloned(), result.clone()));
            }
        }
        result
    }

    /// A call that gives on a pack whose entries only an instance supplies
    /// (FN-19), `None` where the call can be read now. What the call leaves
    /// with nothing whatever the pack holds is reported here (FN-18).
    fn defer_function_call(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        (module, declaration): (usize, usize),
        expected: Option<&Type>,
        given: Option<&CallArguments>,
    ) -> Option<(ExprKind, Type)> {
        let result = match &self.env.program.modules[module].details[declaration] {
            Detail::Callable(signature) => signature.result.as_ref(),
            _ => None,
        };
        let reported = self.results.diagnostics.len();
        let call = self.defer_pack_call_with(list, result, expected, |typer| {
            let evaluating = typer.modes.take_eval();
            typer
                .call_function_with(
                    name,
                    list,
                    (module, declaration),
                    expected,
                    given,
                    (evaluating, false),
                )
                .0
        })?;
        if self.results.diagnostics.len() == reported {
            self.check_unreached_parameters(name, list, (module, declaration));
        }
        Some(call)
    }

    /// FN-18, FN-19b: a call that gives on a pack is checked once an
    /// instance supplies the pack's entries. A parameter that no entry can
    /// reach is left with nothing in every instance, and is reported where
    /// the call is written, as the instance would report it (EXPR-2).
    ///
    /// FN-4: in composition the entries may decide which definition of a
    /// pair the call takes, so one of a pair is reported only where neither
    /// definition is given it. What one alone lacks is the instance's to say.
    fn check_unreached_parameters(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        (module, declaration): (usize, usize),
    ) {
        let mut missing = self.unreached_parameters(list, (module, declaration));
        if missing.is_empty() {
            return;
        }
        if self.modes.graph() {
            let declared = &self.env.program.modules[module].declarations;
            let named: Vec<usize> = (0..declared.len())
                .filter(|&index| declared[index].name == declared[declaration].name)
                .collect();
            if let (Some(value), Some(temporal)) = function_pair(self.env.program, module, &named) {
                let other = if value == declaration {
                    temporal
                } else {
                    value
                };
                let lacks = self.unreached_parameters(list, (module, other));
                missing.retain(|parameter| lacks.contains(parameter));
            }
        }
        for parameter in missing {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::ARGUMENT_MISSING,
                Location::new(self.env.file, name.span),
                given_none(name, parameter, Takes::Parameters.noun()),
                "EXPR-2",
            ));
        }
    }

    /// A call of the value function `declaration` of `module`.
    /// `given` is the generic arguments the call writes, when it writes
    /// them.
    ///
    /// GEN-2: "Resolve every needed generic from actual inputs,
    /// requested output, or solvable equality." GEN-8: "A call may
    /// supply its generic arguments as a generic constructor does,
    /// `count<i64>(3)`. It may supply the first of them and leave the
    /// rest to be resolved under GEN-2 ... A call rejects when it leaves
    /// a generic parameter unresolved." GEN-1: "Repeated parameters
    /// require equivalent types or equal constants."
    ///
    /// GEN-2: "A call resolves a generic of its callee from what it
    /// writes after the name (GEN-8), then from the type its place
    /// expects of the result, then from its arguments in declared
    /// parameter order (GEN-12), whatever order they are written in.
    /// The first of these that says what a parameter is decides it, and
    /// what follows is checked against that: an integer literal is
    /// widened to an `f64` so decided (EXPR-5), and another argument of
    /// another type rejects." So `let real: f64 = same(1, 2)` is an
    /// `f64`.
    pub(super) fn call_function(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        (module, declaration): (usize, usize),
        expected: Option<&Type>,
        given: Option<&CallArguments>,
    ) -> (ExprKind, Type) {
        let target = &self.env.program.modules[module].declarations[declaration];
        let reads_activity = Some(module) == self.env.program.core()
            && target.kind == DeclarationKind::NativeFunction(Role::Value)
            && target.name == "is_active";
        if reads_activity
            && let [(false, argument_name, argument)] = self.call_entries(list).as_slice()
            && argument_name
                .as_ref()
                .is_none_or(|name| name.text.as_ref() == "input")
            && let Some(query) = self.packed_activity(name, argument, given)
        {
            return query;
        }
        if let Some(call) =
            self.defer_function_call(name, list, (module, declaration), expected, given)
        {
            return call;
        }
        // TIME-9: "`removed_value` of a window that is `out` or a place in it
        // rejects with" the other reads of the node's own tick.
        if removes(self.env.program, (module, declaration)) && self.removes_own(list) {
            return (ExprKind::Unread, Type::Unknown);
        }
        // The call an `eval` stands for is this one, and not one among
        // its arguments.
        let evaluating = self.modes.take_eval();
        // ERR-14: core's `removed_value` "takes its form from its place
        // as `delta_value` does": the call gives the window's V, which a
        // place that takes `result<V, error>` makes the `ok` of its
        // result (`Typer::fit`). The window it is given says what V is,
        // and the place does not.
        let expected = if removes(self.env.program, (module, declaration)) {
            None
        } else {
            expected
        };
        let (kind, ty) = self.call_function_with(
            name,
            list,
            (module, declaration),
            expected,
            given,
            // An endpoint is never a replayable payload. Even an empty
            // trace cannot supply the receiving node's input (TIME-9).
            (evaluating && !reads_activity, reads_activity),
        );
        // FN-16: "`removed_value` (TYPE-11) of a window that is
        // a child of a `ref` parameter or of `out` of a `ref` result, a
        // field of a struct given by `ref`, is set aside as `delta_value`
        // is: a read of it there rejects with `ref.read`." A window is
        // not marked `ref` itself (`ref.position`).
        if removes(self.env.program, (module, declaration))
            && let ExprKind::Call { arguments, .. } = &kind
            && let [argument] = arguments.as_slice()
            && let ExprKind::ChildEndpointOf(child) = &argument.value.kind
            && let Some(input) = self
                .input_of(child)
                .or_else(|| match child.place_root().kind {
                    ExprKind::Local(local) | ExprKind::Narrowed(local) => Some(local),
                    _ => None,
                })
            && self.designates(input)
        {
            // The child as it is written.
            let written = self
                .call_entries(list)
                .into_iter()
                .next()
                .map(|(_, _, value)| value.ungrouped().text().to_string());
            self.ref_read(
                input,
                written.as_deref(),
                RefRead::Removed,
                argument.value.at,
            );
            return (ExprKind::Unread, Type::Unknown);
        }
        // END-5, TIME-9: only the bound core function queries activity.
        // Its ordinary signature has already checked the arguments and T.
        if reads_activity
            && let ExprKind::Call { arguments, .. } = &kind
            && let [argument] = arguments.as_slice()
            && let ExprKind::EndpointOf(input) = argument.value.kind
        {
            if Some(input) == self.flow.out() {
                self.results.diagnostics.emit(error(
                    Category::Phase,
                    codes::ENDPOINT_ARGUMENT,
                    argument.value.at,
                    "`is_active` takes a direct temporal input of the node".to_string(),
                    "TIME-9",
                ));
            } else if self.modes.hook() == Some(Hook::Start) {
                let input_name = self.flow.locals()[input].name.clone();
                self.input_lifecycle(Location::new(self.env.file, name.span), &input_name);
            }
            return (
                ExprKind::Endpoint {
                    operation: EndpointOperation::IsActive,
                    inputs: Some(vec![input]),
                },
                ty,
            );
        }
        // TIME-9: "`is_active(input)`, `activate(input)` and
        // `passivate(input)` operate on direct temporal inputs": a child
        // has no subscription of its own.
        if reads_activity
            && let ExprKind::Call { arguments, .. } = &kind
            && let [argument] = arguments.as_slice()
            && let ExprKind::ChildEndpointOf(child) = &argument.value.kind
            && self.deferred_pack_selection(child).is_none()
        {
            self.results.diagnostics.emit(error(
                Category::Phase,
                codes::ENDPOINT_ARGUMENT,
                argument.value.at,
                "`is_active` takes a direct temporal input of the node, and this is a child of \
                 one"
                .to_string(),
                "TIME-9",
            ));
            return (ExprKind::Unread, ty);
        }
        (kind, ty)
    }

    /// [`Typer::call_function`], with `evaluating` true where the call
    /// is the one an `eval` stands for (TST-5): "Const parameters
    /// receive configuration; temporal parameters receive contextually
    /// typed publication traces."
    fn call_function_with(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        (module, declaration): (usize, usize),
        expected: Option<&Type>,
        given: Option<&CallArguments>,
        (evaluating, reads_activity): (bool, bool),
    ) -> (ExprKind, Type) {
        let program = self.env.program;
        let Some(Detail::Callable(signature)) = program.modules[module].details.get(declaration)
        else {
            return self.unread_call(list);
        };
        // FN-4, GEN-29: the selected member of a pair takes no expansion
        // its generic parameters have no type pack for.
        if let Some(given) = given
            && given
                .declined
                .iter()
                .any(|declined| declined.callee == (module, declaration))
        {
            for declined in &given.declined {
                if declined.callee == (module, declaration)
                    && let Some(problem) = &declined.problem
                {
                    self.results.diagnostics.emit(error(
                        Category::Type,
                        codes::GENERIC_ARGUMENT_COUNT,
                        declined.at,
                        problem.clone(),
                        "GEN-29",
                    ));
                }
            }
            return self.unread_call(list);
        }
        let computed = self.deferred_computed_spread(list);
        // What a parameter takes: its type, or in an eval a trace for
        // one that is not `const`. TST-5: "Each cell is one cycle's
        // publication: it is read as the `delta<T>` (TYPE-16) of its
        // parameter's type T". A type that names a generic parameter
        // stands for its cells until they say what it is.
        let taken = |parameter: &crate::types::Parameter, ty: Type| {
            if evaluating && !parameter.constant && !matches!(ty, Type::Function(_)) {
                trace_input_type(ty)
            } else {
                ty
            }
        };
        // TST-16: "A trace given to a `const fn` is an ordinary value
        // there". Not in the call an eval stands for: a `const fn` that
        // is an eval's target is lifted (FN-4), and its parameters take
        // traces as any target's do (TST-5).
        let listed = !evaluating
            && matches!(
                program.modules[module].declarations[declaration]
                    .kind
                    .role(),
                Some(Role::Value)
            );
        let generics = &signature.generics;
        let first_pack = generics
            .iter()
            .position(|generic| matches!(generic.kind, GenericKind::Pack { .. }));
        let explicit = self.explicit_generics(name, signature, list, given);
        let enclosing = &self.env.signature.generics;
        let read_pack_bounds = |parameter: &Parameter, written: Option<&hir::TypePackArgument>| {
            call_pack_bounds(parameter, generics, written, enclosing, program)
        };
        let Some(ExplicitGenerics {
            fixed: mut found,
            faulty,
            pack: written_pack,
            sources,
        }) = explicit.filter(|_| !generics.is_empty())
        else {
            // No generic parameter, or none this pass resolves: a type
            // that names one is not known.
            let known = |ty: &Type| {
                if names_parameter(ty) {
                    Type::Unknown
                } else {
                    ty.clone()
                }
            };
            let slots: Vec<Slot> = signature
                .parameters
                .iter()
                .map(|parameter| Slot {
                    name: &parameter.name,
                    configuration: parameter.configuration,
                    constant: parameter.constant,
                    ty: taken(parameter, known(&parameter.ty)),
                    required: must_be_given(parameter),
                    pack: parameter.pack,
                    pack_bounds: read_pack_bounds(parameter, None).0,
                    written_out: None,
                    type_pack: type_pack(parameter, generics),
                    listed,
                    omits_null: null_is_omission(parameter),
                    any_size: takes_any_size(&parameter.ty),
                })
                .collect();
            let reported = self.results.diagnostics.len();
            let mut checked = super::arguments::CheckedArguments::new(program, module, declaration);
            let arguments = self.bind_checked(name, list, &slots, Takes::Parameters, &mut checked);
            let ty = signature.result.as_ref().map_or(Type::Unknown, known);
            if computed {
                return (unread_call_kind(arguments), ty);
            }
            // GEN-3: a function with no generic parameter may state a
            // `requires` too, of types it names itself, and a call of
            // it is held to that. Not where something else was
            // reported of the call (ERR-9), nor where the function has
            // generic parameters this pass does not resolve.
            if generics.is_empty() && self.results.diagnostics.len() == reported {
                let at = Location::new(self.env.file, Span::new(name.span.start, list.span().end));
                let laws = self.function_laws((module, declaration), &arguments);
                self.requires_met_with_laws(at, (module, declaration), &[], &laws);
            }
            let requirements = if generics.is_empty() {
                self.answers(module, declaration, &[])
            } else {
                Vec::new()
            };
            // OPS-2: a structural `==` that answers a requirement here
            // has an equality for each part (GEN-16), checked once the
            // enclosing candidates are ranked (GEN-5, FN-17).
            let at = Location::new(self.env.file, Span::new(name.span.start, list.span().end));
            let given = given_types(&arguments);
            self.note_rejected_reading(reported, at, (module, declaration), (&[], &[]), &arguments);
            if !self.modes.defer_parts() {
                self.check_call_parts(at, (module, declaration), (&[], &given), &requirements);
            }
            let callee = Callee::Function {
                module,
                declaration,
                generics: Vec::new(),
                type_packs: Vec::new(),
                requirements,
                defer_pack_members: false,
                contextual: Vec::new(),
                test_candidates: self.env.test_candidates,
                options: None,
            };
            let mut kind = ExprKind::Call {
                callee,
                arguments,
                form: Form::Named,
                text: None,
                braced: Vec::new(),
                lifted: false,
            };
            self.finished_call(&mut kind, evaluating, checked);
            return (kind, ty);
        };

        // GEN-8: "A call may give a generic value parameter of its
        // callee by name, among its named arguments". What the call
        // writes decides first (GEN-2).
        let value_names: Vec<&str> = generics
            .iter()
            .filter(|generic| matches!(generic.kind, GenericKind::Value(_)))
            .map(|generic| generic.name.as_str())
            .collect();
        let callee = &program.modules[module].declarations[declaration];
        let reported = self.results.diagnostics.len();
        let braces_only = dependent_slot(&program.modules[module], signature).is_some();
        let mut values = self.named_generics(list, signature, &mut found, braces_only);
        values.extend(self.dependent_written_values(given, signature, &sources));
        // FN-8d, EXPR-2: a generic value rejected in the braces of a call
        // with a pack declared for its callback, a `without` exclusion
        // given twice among them, leaves the pack's keys unknown (ERR-9).
        // A constant of the wrong type is read as unknown without a report
        // here; `generic_values` reports it, below or at the early return.
        let mistyped = values.iter().any(|(index, node)| {
            matches!(&found[*index], Some(Argument::Constant(constant))
                if matches!(constant.value, ConstantValue::Unknown))
                && !program.is_field_name_argument(node.owner, node.used)
        });
        let rejected_generics =
            braces_only && (self.results.diagnostics.len() != reported || mistyped);

        // The requested output: `let names: list<str> = repeat(3)` says
        // what the `T` of `repeat<T>(count: i64) -> list<T>` is.
        // What the call writes is found already, and is not changed.
        let result_fallback = signature
            .result
            .as_ref()
            .zip(expected.filter(|ty| !open(ty)))
            .and_then(|(result, expected)| {
                infer_from_place(result, expected, false, generics, &mut found)
            });
        // The inputs.
        let slots: Vec<Slot> = signature
            .parameters
            .iter()
            .map(|parameter| Slot {
                name: &parameter.name,
                configuration: parameter.configuration,
                constant: parameter.constant,
                ty: match &parameter.ty {
                    Type::Endpoint(_) => Type::Endpoint(Box::new(Type::Unknown)),
                    _ => Type::Unknown,
                },
                required: must_be_given(parameter),
                pack: parameter.pack,
                pack_bounds: read_pack_bounds(parameter, written_pack.as_ref()).0,
                written_out: read_pack_bounds(parameter, written_pack.as_ref()).1,
                type_pack: type_pack(parameter, generics),
                listed,
                omits_null: null_is_omission(parameter),
                // GEN-2b: what the call writes and what its place expects
                // are found already, and no argument is read yet.
                any_size: takes_any_size(&parameter.ty)
                    || bare_parameter(present(&parameter.ty), generics)
                        .is_some_and(|index| found[index].is_some()),
            })
            .collect();
        let patterns: Vec<Type> = signature
            .parameters
            .iter()
            .map(|parameter| taken(parameter, parameter.ty.clone()))
            .collect();
        let late = expected.is_some_and(|ty| self.place_settles_late(ty));
        let places = Places {
            slots: &slots,
            patterns: patterns.iter().collect(),
            generics,
            settled: !computed && !late,
            awaited: signature.result.as_ref().filter(|_| !computed && late),
            aside: &value_names,
            values: &values,
            written_pack: written_pack
                .as_ref()
                .map(|pack| (pack.parameter, pack.types.as_slice())),
            result_fallback,
            callable: Some((module, declaration, signature)),
            defer_endpoint_child: reads_activity && self.env.inputs.pack_inputs.is_none(),
            defaults: generics
                .iter()
                .map(|generic| self.default_constant(callee, generic))
                .collect(),
        };
        let Inferred {
            arguments,
            checked,
            mut found,
            unknown,
            defaulted,
            defaultable,
            mut fallback,
            contextual,
            missing_pack_context,
            type_packs: reflected,
            value_prefixes,
            rejected_dependent,
            reopened,
        } = self.infer_arguments(name, list, &places, found, Takes::Parameters);
        // GEN-2, GEN-7: the graph instance decides these.
        for (generic, found) in generics.iter().zip(&mut found) {
            if reopened.contains(&generic.at) {
                *found = None;
            }
        }
        let unstated = self.unstated_laws((module, declaration), signature, &arguments, &defaulted);
        // What was inferred, before a call that waits puts its defaults aside.
        let inferred = if unstated.is_empty() {
            Vec::new()
        } else {
            found.clone()
        };
        // FN-8: an argument the callback's pack rejects is reported at
        // the call alone. Without the pack's keys the callee's body
        // would report what follows from that rejection (#1628).
        if computed || rejected_dependent || rejected_generics {
            // ERR-9: the mismatch of a braced value is the one report.
            if rejected_generics && !computed {
                self.generic_values(name, callee, generics, (&values, &[]), &mut found);
            }
            if computed && !faulty && self.results.diagnostics.len() == reported {
                let callee = (module, declaration);
                let known = (&*found, &*inferred, &*fallback);
                let laws = (&*unstated, &*defaulted);
                let left =
                    self.unstated_left(callee, signature, &arguments, laws, known, (late, true));
                self.report_unstated_defaults(name, callee, signature, &arguments, &left);
            }
            return (unread_call_kind(arguments), Type::Unknown);
        }
        let mut type_packs = vec![None; generics.len()];
        // GEN-29a (proposed): types written for the pack that expand a
        // pack of the caller's are the pack as written, not one entry for
        // each argument written out for them.
        if let Some(pack) = written_pack
            .as_ref()
            .filter(|pack| forwards_caller_pack(&pack.types, enclosing))
        {
            type_packs[pack.parameter] = Some(pack.clone());
        }
        // GEN-10: a whole tuple that settles late has no provisional
        // width. Values sharing the pack must wait for that capture.
        let late_tuple = |index| {
            (unknown || !contextual.is_empty())
                && self.modes.graph()
                && !evaluating
                && !self.env.signature.generics.is_empty()
                && !written_pack
                    .as_ref()
                    .is_some_and(|pack| pack.parameter == index)
                && tuple_supplies(program, signature, &arguments, &contextual, index)
        };
        // FN-8 and GEN-10: collect the individual types in capture order.
        for (slot, parameter) in slots.iter().enumerate() {
            if let Some(index) = parameter.type_pack
                && !late_tuple(index)
            {
                type_packs[index].get_or_insert_with(|| {
                    let written = written_pack.as_ref().filter(|pack| pack.parameter == index);
                    let entries: Vec<_> = arguments
                        .iter()
                        .filter(|argument| argument.parameter == Some(slot))
                        .enumerate()
                        .map(|(position, argument)| {
                            // GEN-17, TYPE-9, TYPE-10, TYPE-12: a fitted
                            // expression can keep its own type at a fixed input.
                            let fixed =
                                written
                                    .and_then(|pack| pack.types.get(position))
                                    .or_else(|| {
                                        super::shared_packs::fixed_input(
                                            &value_prefixes,
                                            index,
                                            position,
                                        )
                                    });
                            let ty = if let Some(ty) = fixed {
                                ty.clone()
                            } else if matches!(parameter.ty, Type::Endpoint(_)) {
                                match &argument.value.ty {
                                    Type::Endpoint(payload) => payload.as_ref().clone(),
                                    _ => Type::Unknown,
                                }
                            } else if evaluating {
                                trace_pack_type(&argument.value.ty)
                                    .cloned()
                                    .unwrap_or(Type::Unknown)
                            } else {
                                self.inferred_from(listed, &argument.value, Takes::Parameters)
                            };
                            let key = argument
                                .pack
                                .clone()
                                .unwrap_or(hir::PackKey::Position(position));
                            (key, ty)
                        })
                        .collect();
                    let mut pack = hir::TypePackArgument::keyed(index, entries);
                    let deferred_borrow = arguments.iter().any(|argument| {
                        argument.parameter == Some(slot)
                            && matches!(&argument.value.kind, ExprKind::ChildEndpointOf(entry)
                                if matches!(entry.kind, ExprKind::DeferredPackRead))
                    });
                    pack.infer_from_arguments = (self.modes.graph() || deferred_borrow)
                        && !self.env.signature.generics.is_empty()
                        && !evaluating
                        && written.is_none()
                        && !missing_pack_context.contains(&index)
                        && pack.types.iter().any(|ty| !whole(ty));
                    pack
                });
            }
        }
        if let Some(pack) = &written_pack {
            type_packs[pack.parameter].get_or_insert_with(|| pack.clone());
        }
        for mut pack in reflected {
            let index = pack.parameter;
            // GEN-10: a tuple parameter's pack member that the graph
            // has yet to type is completed from that argument when it
            // settles, and the call is judged then.
            pack.infer_from_arguments = self.modes.graph()
                && !self.env.signature.generics.is_empty()
                && !evaluating
                && pack.forwarded_from.is_none()
                && pack.reflected.is_none()
                && !written_pack
                    .as_ref()
                    .is_some_and(|written| written.parameter == index)
                // FN-8: a contextual value needs the tuple's capture,
                // so it cannot prevent that capture from settling.
                && pack.types.iter().any(|ty| !whole(ty));
            type_packs[index] = Some(pack);
        }
        let known_packs: Vec<_> = type_packs.iter().flatten().cloned().collect();
        let pack_pending = known_packs.iter().any(|pack| pack.infer_from_arguments)
            || generics.iter().enumerate().any(|(index, generic)| {
                matches!(generic.kind, GenericKind::Pack { .. })
                    && type_packs[index].is_none()
                    && late_tuple(index)
            });
        // GEN-10b, ERR-9: even the only witness of an `any` can still be
        // unknown. Neither a trial binding nor its absence decides the call.
        let wait_for_pack = pack_pending
            && (unknown || !contextual.is_empty() || callee.written_condition(program).is_some());
        // GEN-12, GEN-13: an ordinary input can still decide the
        // place of a written value even if all packs are known. Keep
        // that value and the defaults it may preempt for the instance.
        let wait_for_values = unknown
            && self.modes.graph()
            && !self.env.signature.generics.is_empty()
            && !known_packs.is_empty()
            && values.iter().any(|(slot, _)| {
                let GenericKind::Value(ty) = &generics[*slot].kind else {
                    return false;
                };
                generics
                    .iter()
                    .zip(&found)
                    .any(|(generic, value)| value.is_none() && mentions(ty, &[generic.at]))
            });
        if wait_for_pack || wait_for_values {
            // GEN-2d: contextual defaults and values derived from them
            // must leave room for bindings from the settled arguments.
            for (value, provisional) in found.iter_mut().zip(&fallback) {
                if *provisional {
                    *value = None;
                }
            }
            // GEN-13: a pending witness can still supply the place
            // of a written literal. Its retained source is read then.
            let ready = ready_values(generics, &mut values, &found);
            self.generic_values(name, callee, generics, (&ready, &[]), &mut found);
        } else {
            super::quantifiers::bind(program, callee, generics, &known_packs, &mut found);
            self.function_law_defaults(
                (module, declaration),
                signature,
                &arguments,
                &defaulted,
                &mut found,
            );
            self.generic_values(name, callee, generics, (&values, &[]), &mut found);
            self.generic_value_equalities(callee, generics, &mut found, &mut fallback);
            let unresolved_defaults: Vec<usize> = defaultable
                .into_iter()
                .filter(|&index| fallback[index])
                .collect();
            self.generic_values(
                name,
                callee,
                generics,
                (&[], &unresolved_defaults),
                &mut found,
            );
        }

        if !faulty && self.results.diagnostics.len() == reported {
            let inputs = self.pattern_inputs((listed, &arguments), |slot| &patterns[slot]);
            let place = signature.result.as_ref().zip(expected);
            let at = Location::new(self.env.file, name.span);
            self.check_inferred_values(at, generics, place, &inputs, &found);
        }

        if !faulty && self.results.diagnostics.len() == reported && !unknown {
            let resolved_map: Vec<(Location, &Argument)> = generics
                .iter()
                .zip(&found)
                .filter_map(|(generic, argument)| Some((generic.at, argument.as_ref()?)))
                .collect();
            for argument in &arguments {
                let Some(index) = argument.parameter else {
                    continue;
                };
                if open(&argument.value.ty) {
                    continue;
                }
                let pattern = &patterns[index];
                let actual = self.inferred_from(listed, &argument.value, Takes::Parameters);
                let actual =
                    self.inference_input(pattern, &actual, generics, &found, result_fallback);
                if unsized_at_sized_pattern(pattern, actual) {
                    let shown_actual = display_sized_type(actual);
                    let expected = substitute_within(pattern, &resolved_map);
                    let shown_expected = display_sized_type(&expected);
                    self.results.diagnostics.emit(
                        error(
                            Category::Type,
                            codes::TYPE_MISMATCH,
                            argument.value.at,
                            format!(
                                "this is `{shown_actual}`, and the parameter `{}` is `{shown_expected}`",
                                signature.parameters[index].name
                            ),
                            "TYPE-10",
                        )
                        .with_note("a sized list pattern does not admit an unsized list"),
                    );
                }
            }
        }

        // GEN-18b, condition 5: a law that an instance may yet settle keeps
        // its default, whose value is not known, as the arguments read with it
        // do. One that the place alone may settle has no value until it does.
        let left = |typer: &Self, found: &[Option<Argument>], late| {
            typer.unstated_left(
                (module, declaration),
                signature,
                &arguments,
                (&unstated, &defaulted),
                (found, &inferred, &fallback),
                (late, false),
            )
        };
        if !unstated.is_empty() && !(wait_for_pack || wait_for_values) {
            let without_place = left(self, &found, false);
            for &index in &unstated {
                if found[index].is_none() && !without_place.contains(&index) {
                    found[index] = inferred[index].clone();
                }
            }
        }
        let left = left(self, &found, late);

        // GEN-8: "A call rejects when it leaves a generic parameter
        // unresolved." Not where something else was reported, or an
        // argument is not known: what would have said what the
        // parameter is may be what is missing (ERR-9).
        //
        // Where the call's place is not known, the type it expects may
        // yet say what a parameter of the result is: the call then has
        // no whole type and is read again once the place is known. A
        // parameter the result does not name is never resolved that
        // way, so it is reported here: the `N` of
        // `tag<const N: i64>(x: i64) -> i64` in `same(tag(1), 2)`.
        let place_unknown = expected.is_some_and(|ty| self.place_settles_late(ty));
        let unresolved: Vec<&str> = generics
            .iter()
            .enumerate()
            .zip(&found)
            .zip(&type_packs)
            .filter(|((_, found), pack)| {
                found.is_none()
                    && pack.as_ref().is_none_or(|pack| {
                        !pack.infer_from_arguments && pack.types.iter().any(|ty| !whole(ty))
                    })
            })
            .map(|((generic, _), _)| generic)
            // GEN-3: nor a law that follows a parameter the place may settle.
            .filter(|(index, _)| !unstated.contains(index) || left.contains(index))
            .filter(|(_, generic)| {
                !place_unknown
                    || !signature
                        .result
                        .as_ref()
                        .is_some_and(|result| mentions(result, &[generic.at]))
            })
            .map(|(_, generic)| generic.name.as_str())
            .collect();
        let unreported = !faulty && self.results.diagnostics.len() == reported;
        let judged = unreported && !unknown && !wait_for_pack;
        if unreported && !judged {
            let callee = (module, declaration);
            self.report_unstated_defaults(name, callee, signature, &arguments, &left);
        }
        let at = Location::new(self.env.file, Span::new(name.span.start, list.span().end));
        let requires_rejects = judged
            && !unresolved.is_empty()
            && self.pack_requires_rejects(at, (module, declaration), &found, &known_packs);
        let reports_unresolved = judged && !unresolved.is_empty() && !requires_rejects;
        if reports_unresolved {
            let callee = (module, declaration);
            let without: Vec<_> = (0..generics.len())
                .filter(|&index| unresolved.contains(&generics[index].name.as_str()))
                .collect();
            let laws = self.unstated_defaults(callee, signature, &arguments, &without);
            self.report_unresolved(name, &unresolved, laws);
        }

        if judged {
            self.check_ordinary_type_arguments(
                (name.text.as_ref(), listed),
                Location::new(self.env.file, name.span),
                signature,
                found.iter().map(Option::as_ref),
            );
        }

        // The result, with what was found in place. One that still
        // names a parameter nothing resolved is not known.
        let own: Vec<Location> = generics.iter().map(|generic| generic.at).collect();
        let resolved: Vec<Argument> = found
            .into_iter()
            .map(|found| found.unwrap_or(Argument::Type(Type::Unknown)))
            .collect();
        let map: Vec<(Location, &Argument)> = own.iter().copied().zip(&resolved).collect();
        // TYPE-10, TYPE-11, SVC-42: the sizes and the keys the callee's
        // parameters and result have with what was resolved.
        let type_packs: Vec<_> = type_packs.into_iter().flatten().collect();
        self.instance_parts(
            (at, name.text.as_ref()),
            (module, declaration),
            (&own, &resolved, &type_packs),
        );
        self.call_timeout((at, (module, declaration)), &arguments, &resolved);
        let pack_types = PackTypes::new(generics, &type_packs);
        let ty = bind_result(signature.result.as_ref(), &map).map_or(Type::Unknown, |result| {
            placed(
                self.env.program.resolve_instance_type(
                    pack_types.project(result, &map).unwrap_or(Type::Unknown),
                ),
                &own,
            )
        });
        // GEN-3 and GEN-10: the callee's `requires` holds with what was
        // resolved, including the separate sequence in each type pack.
        // Not where something else was reported of the call (ERR-9).
        let mut defer_pack_members = false;
        if judged
            && unresolved.is_empty()
            && type_packs.iter().all(|pack| !pack.infer_from_arguments)
        {
            if let Some(missing) = pack_types.written_member_fault(
                self.env.program,
                &program.modules[module],
                declaration,
                &map,
            ) {
                self.pack_member_fault(at, &missing);
            } else {
                // GEN-18: the laws of the functions this call gives.
                let callee = (module, declaration);
                let laws = self.function_laws(callee, &arguments);
                defer_pack_members = if first_pack.is_none() {
                    !self.requires_met_with_laws(at, callee, &resolved, &laws)
                } else {
                    !self.pack_requires_met_with_laws(at, callee, &resolved, &type_packs, &laws)
                };
            }
        }
        // GEN-10, GEN-16: beside a type pack, once its types are settled
        // and nothing was reported of the call (ERR-9).
        let requirements = if first_pack.is_none() {
            self.answers(module, declaration, &resolved)
        } else if judged
            && self.results.diagnostics.len() == reported
            && unresolved.is_empty()
            && type_packs.iter().all(|pack| !pack.infer_from_arguments)
            && !defer_pack_members
        {
            self.scalar_answers((module, declaration), &resolved, &type_packs)
        } else {
            Vec::new()
        };
        // OPS-2: a structural `==` that answers a requirement at this
        // call, where its types are known, has an equality for each
        // part (GEN-16). Beside a type pack, where its `requires` was
        // judged with the packs settled and nothing else was reported of
        // the call (GEN-3, ERR-9; [`Typer::check_pack_call_parts`]). Not
        // while an enclosing call's candidates are ranked: the selected
        // reading checks it, a kept lambda's replay included (GEN-5,
        // FN-17).
        // Each reading decides for itself, a deferred one included.
        let given = given_types(&arguments);
        self.note_rejected_reading(
            reported,
            at,
            (module, declaration),
            (&resolved, &type_packs),
            &arguments,
        );
        if self.modes.defer_parts() {
        } else if first_pack.is_none() {
            self.check_call_parts(
                at,
                (module, declaration),
                (&resolved, &given),
                &requirements,
            );
        } else if judged
            && self.results.diagnostics.len() == reported
            && unresolved.is_empty()
            && type_packs.iter().all(|pack| !pack.infer_from_arguments)
            && !defer_pack_members
        {
            self.check_pack_call_parts(at, (module, declaration), (&resolved, &type_packs), &given);
        }
        // ERR-9: a rejection already reported here must not be diagnosed
        // again, by the graph when its pack settles or by the instance of
        // a callback and the inputs a pack keeps for it.
        if (pack_pending || !type_packs.is_empty())
            && (faulty
                || self.results.diagnostics.as_slice()[reported..]
                    .iter()
                    .any(|report| report.severity == hgl_diagnostics::Severity::Error))
        {
            return (unread_call_kind(arguments), ty);
        }
        // GEN-13, TYPE-18: settlement also follows dependencies inside
        // descriptor constants. Any of these parameters may be left open.
        if self.modes.graph()
            && generics.iter().any(
                |generic| matches!(&generic.kind, GenericKind::Value(ty) if mentions(ty, &own)),
            )
        {
            self.retain_read(Read::Defaults, list.at(), list.view());
        }
        let callee = Callee::Function {
            module,
            declaration,
            generics: resolved,
            type_packs,
            requirements,
            defer_pack_members,
            options: None,
            test_candidates: self.env.test_candidates,
            contextual: if !faulty && self.results.diagnostics.len() == reported {
                contextual
            } else {
                Vec::new()
            },
        };
        let mut kind = ExprKind::Call {
            callee,
            arguments,
            form: Form::Named,
            text: None,
            braced: Vec::new(),
            lifted: false,
        };
        self.finished_call(&mut kind, evaluating, checked);
        // An already-rejected bare success supplies no result type for
        // the nullable place to check again (ERR-9).
        if reports_unresolved
            && result_fallback.is_some_and(|(_, place)| matches!(place, Type::Nullable(_)))
            && matches!(&ty, Type::Result { value, .. } if **value == Type::Unknown)
        {
            return (kind, Type::Unknown);
        }
        (kind, ty)
    }

    /// GEN-7: whether the type `place` that a call is given to may yet say
    /// more: none of it is known, or in a generic graph a part of it is not.
    fn place_settles_late(&self, place: &Type) -> bool {
        open(place)
            || self.modes.graph() && !self.env.signature.generics.is_empty() && !whole(place)
    }

    /// GEN-1a, FN-1 and TYPE-12: a type that stands in an ordinary position
    /// of a function is an ordinary value type, which a window and an
    /// `atomic` are not. All of a value function's positions are ordinary,
    /// but a native endpoint's payload, and those of a `const fn` that any
    /// function takes. A change is asked what TYPE-16 asks (`delta<T>`).
    fn check_ordinary_type_arguments<'g>(
        &mut self,
        (name, value): (&str, bool),
        at: Location,
        signature: &Signature,
        arguments: impl Iterator<Item = Option<&'g Argument>>,
    ) {
        // The types that stand in the signature's ordinary positions.
        let positions: Vec<&Type> = if value {
            (signature.result.iter())
                .chain(signature.parameters.iter().map(|parameter| &parameter.ty))
                .filter(|ty| !matches!(ty, Type::Endpoint(_)))
                .collect()
        } else {
            (signature.parameters.iter())
                .filter_map(|parameter| match &parameter.ty {
                    Type::Function(function) if function.value => Some(function.types()),
                    _ => None,
                })
                .flatten()
                .collect()
        };
        for (generic, found) in signature.generics.iter().zip(arguments) {
            let Some(Argument::Type(ty)) = found else {
                continue;
            };
            let window = |part: &Type| matches!(part, Type::RollingWindow { .. });
            let unfit = positions
                .iter()
                .filter(|position| mentions(position, &[generic.at]))
                .any(|position| {
                    let given = Argument::Type(ty.clone());
                    ty.any_part(&window, &|_| false)
                        || atomic_in_ordinary(
                            self.env.program,
                            &substitute_within(position, &[(generic.at, &given)]),
                        )
                });
            if !unfit {
                continue;
            }
            self.results.diagnostics.emit(
                error(
                    Category::Type,
                    codes::TYPE_NOT_ORDINARY,
                    at,
                    format!(
                        "`{ty}` is not an ordinary value type, and the `{}` of the {}`{name}` \
                         stands for it here",
                        generic.name,
                        if value {
                            "value function "
                        } else {
                            "`const fn` given to "
                        },
                    ),
                    "FN-1",
                )
                .with_note(
                    "a value function's parameters and result are ordinary values; a window \
                     given to one is the `list<V>` it holds (TYPE-11), and an `atomic<V>` its V \
                     (FN-6)",
                ),
            );
        }
    }

    /// Each argument given to a parameter: the parameter, its pattern, the
    /// type the argument infers from, and where the argument stands.
    fn pattern_inputs<'t>(
        &self,
        (listed, arguments): (bool, &[hir::Argument]),
        pattern: impl Fn(usize) -> &'t Type,
    ) -> Vec<(usize, &'t Type, Type, Location)> {
        arguments
            .iter()
            .filter_map(|argument| {
                let slot = argument.parameter?;
                let actual = self.inferred_from(listed, &argument.value, Takes::Parameters);
                Some((slot, pattern(slot), actual, argument.value.at))
            })
            .collect()
    }

    /// GEN-2b: [`Typer::check_inferred_values`] of a call that has settled
    /// as `resolved`, where nothing is reported of it since `before`.
    fn check_settled_values(
        &mut self,
        before: usize,
        at: Location,
        signature: &Signature,
        (listed, arguments): (bool, &[hir::Argument]),
        resolved: &[Argument],
    ) {
        if self.results.diagnostics.len() != before {
            return;
        }
        let inputs =
            self.pattern_inputs((listed, arguments), |slot| &signature.parameters[slot].ty);
        let found: Vec<_> = resolved.iter().cloned().map(Some).collect();
        self.check_inferred_values(at, &signature.generics, None, &inputs, &found);
    }

    /// GEN-2 and GEN-12: settled argument types can complete a named
    /// call that the source pass could not infer. Keep arguments already
    /// decided by the source and apply the usual checks when all are known.
    /// A construction settles the fields it kept.
    pub(super) fn settle_function_call(&mut self, call: &mut Expr) -> bool {
        if matches!(call.kind, ExprKind::Construct { .. }) {
            return self.settle_fields(call);
        }
        let ExprKind::Call {
            callee:
                Callee::Function {
                    module,
                    declaration,
                    generics,
                    type_packs,
                    requirements,
                    defer_pack_members,
                    contextual,
                    ..
                },
            arguments,
            ..
        } = &mut call.kind
        else {
            return false;
        };
        let owner = &self.env.program.modules[*module];
        let Detail::Callable(signature) = &owner.details[*declaration] else {
            return false;
        };
        if signature.generics.len() != generics.len() {
            return false;
        }
        let listed = owner.declarations[*declaration].kind.role() == Some(Role::Value);
        let place = |slot: usize| Some(&signature.parameters.get(slot)?.ty);
        let place = (place, signature.generics.as_slice());
        if !self.settle_offers(contextual, arguments, place, (listed, Takes::Parameters)) {
            return false;
        }
        let mut found = Vec::new();
        // GEN-10: each pack has one entry, including an empty pack.
        // A missing entry can still be supplied by a late tuple.
        let pack_count = signature
            .generics
            .iter()
            .filter(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
            .count();
        let tuple_fed: Vec<_> = signature
            .generics
            .iter()
            .enumerate()
            .map(|(index, generic)| {
                matches!(generic.kind, GenericKind::Pack { .. })
                    && tuple_supplies(self.env.program, signature, arguments, contextual, index)
            })
            .collect();
        // EXPR-9, GEN-10b: even already typed values can supply the
        // pack after a contextual argument had to wait for its type.
        let pending = pack_count > 0
            && (!contextual.is_empty()
                || type_packs.len() < pack_count
                || type_packs.iter().any(|pack| pack.infer_from_arguments)
                // GEN-13: an ordinary input can release an equality
                // or default even when every pack is already known.
                || signature.generics.iter().zip(generics.iter()).any(|(parameter, argument)| {
                    matches!(parameter.kind, GenericKind::Value(_))
                        && matches!(argument, Argument::Type(Type::Unknown))
                }));
        for (index, (parameter, argument)) in
            signature.generics.iter().zip(generics.iter()).enumerate()
        {
            if matches!(parameter.kind, GenericKind::Pack { .. }) {
                // GEN-10: an absent capture has no known width. An
                // existing pack's types are separate from its placeholder.
                if type_packs.iter().any(|pack| pack.parameter == index) {
                    found.push(Some(argument.clone()));
                } else if tuple_fed[index] {
                    found.push(None);
                } else {
                    return false;
                }
            } else if matches!(argument, Argument::Type(Type::Unknown)) {
                // GEN-10b, GEN-13: an equality can bind a value after a
                // pack or an ordinary input gives its source a type.
                if parameter.kind != GenericKind::Type && !pending {
                    return false;
                }
                found.push(None);
            } else {
                found.push(Some(argument.clone()));
            }
        }
        let undecided = undecided_parameters(signature, &found, type_packs);
        // FN-17: synthesized captures are not arguments written at
        // this call. They do not take part in inference or source replay.
        let written = |argument: &hir::Argument| {
            argument
                .parameter
                .is_none_or(|slot| slot < signature.parameters.len())
        };
        let Some(mut supplied) = arguments
            .iter()
            .filter(|argument| written(argument))
            .enumerate()
            .map(|(position, argument)| {
                let replay = contextual
                    .binary_search_by_key(&position, |source| source.position)
                    .ok()
                    .map(|index| &contextual[index]);
                Some((argument.parameter?, &argument.value, replay))
            })
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        // Use declaration order for inference, leaving the HIR itself
        // in written order for evaluation (GEN-12, EXPR-13).
        supplied.sort_by_key(|(slot, ..)| *slot);
        let declared = &owner.declarations[*declaration];
        let unfound: Vec<_> = signature
            .generics
            .iter()
            .zip(&found)
            .filter_map(|(generic, found)| found.is_none().then_some(generic.at))
            .collect();
        // GEN-13: retain the written value or recover the default
        // whose type is still provisional. Slots left open for a pack
        // are handled by complete_function_bindings below.
        let dependent: Vec<_> = signature
            .generics
            .iter()
            .enumerate()
            .filter_map(|(index, generic)| {
                (found[index].is_some()
                    && matches!(&generic.kind, GenericKind::Value(ty) if mentions(ty, &unfound)))
                .then_some(index)
            })
            .collect();
        let values = if dependent.is_empty() {
            None
        } else {
            let Some(values) =
                self.dependent_values(call.at, (*module, *declaration), signature, &dependent)
            else {
                return false;
            };
            // GEN-2d, GEN-3c.3: recover every omission afresh.
            // An equality may have copied a provisional literal even
            // when its destination has no default.
            for index in dependent {
                if !values.supplied.iter().any(|(slot, _)| *slot == index) {
                    found[index] = None;
                }
            }
            Some(values)
        };
        let mut packs = type_packs.clone();
        let Some(unsupplied) = self.settle_inputs(
            signature,
            supplied,
            listed,
            &mut found,
            &mut packs,
            (arguments, contextual, &tuple_fed),
        ) else {
            return false;
        };
        if !unsupplied.is_empty() {
            for &index in &unsupplied {
                found[index] = None;
            }
            self.report_open_packs(
                call.at,
                (*module, *declaration),
                signature,
                (arguments, contextual),
                (&found, &packs),
            );
            call.kind = ExprKind::Unread;
            return true;
        }
        if pending || values.is_some() {
            let before = self.results.diagnostics.len();
            // GEN-10: only new captures, and those whose width was
            // provisional, still need their bounds checked.
            for (position, pack) in packs.iter_mut().enumerate() {
                if (position >= type_packs.len()
                    || type_packs[position].infer_from_arguments && tuple_fed[pack.parameter])
                    && !self.check_new_tuple_pack(call.at, signature, arguments, pack)
                {
                    call.kind = ExprKind::Unread;
                    return true;
                }
            }
            packs.sort_by_key(|pack| pack.parameter);
            self.complete_function_bindings(
                call.at,
                (*module, *declaration),
                signature,
                (arguments, &packs),
                &mut found,
                values,
            );
            if self.results.diagnostics.len() != before {
                call.kind = ExprKind::Unread;
                return true;
            }
        }
        if found.iter().any(Option::is_none) {
            if pending {
                self.report_open_packs(
                    call.at,
                    (*module, *declaration),
                    signature,
                    (arguments, contextual),
                    (&found, &packs),
                );
                call.kind = ExprKind::Unread;
                return true;
            }
            return false;
        }
        let Some(sources) = contextual
            .iter()
            .map(|argument| Some((argument, self.contextual_source(argument.at)?)))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        let Some(resolved) = found.into_iter().collect::<Option<Vec<_>>>() else {
            return false;
        };

        let own: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .collect();
        let map: Vec<_> = own.iter().copied().zip(&resolved).collect();
        let before = self.results.diagnostics.len();
        self.check_ordinary_type_arguments(
            (&declared.name, listed),
            call.at,
            signature,
            resolved.iter().map(Some),
        );
        if !sources.is_empty() {
            self.index_instance_locals();
        }
        let pack_types = PackTypes::new(&signature.generics, &packs);
        // Category recording rebuilds captures from the completed callbacks.
        arguments.retain(written);
        let pattern = |slot: usize| Some(&signature.parameters.get(slot)?.ty);
        let undecided = (undecided.as_slice(), signature.generics.as_slice());
        let deciding = deciding_arguments(pattern, undecided, (arguments, contextual));
        let mut sources = sources.into_iter().peekable();
        let mut positions = vec![0; signature.parameters.len()];
        for (position, argument) in arguments.iter_mut().enumerate() {
            let slot = argument.parameter.expect("the call binds each argument");
            let parameter = &signature.parameters[slot];
            // EXPR-2, FN-8: consume each contextual source in written
            // order, including entries of a heterogeneous value pack.
            let source = sources.next_if(|(source, _)| source.position == position);
            let ty = if let Some(index) = type_pack(parameter, &signature.generics) {
                let at = positions[slot];
                positions[slot] += 1;
                // GEN-2, GEN-10: fit a shared value against the tuple's
                // settled element, just as for an ordinary parameter.
                if source.is_none() && !(pending && tuple_fed[index]) {
                    continue;
                }
                let Some(ty) = packs
                    .iter()
                    .find(|pack| pack.parameter == index)
                    .and_then(|pack| pack.types.get(at))
                else {
                    continue;
                };
                ty.clone()
            } else {
                placed(
                    pack_types
                        .project(&parameter.ty, &map)
                        .unwrap_or(Type::Unknown),
                    &own,
                )
            };
            if let Some((source, node)) = source {
                if !self.may_reread() {
                    continue;
                }
                // EXPR-9, ERR-2 and FN-17: use the normal argument reader
                // with its completed place, in written order (EXPR-2).
                let slot = Slot {
                    name: &parameter.name,
                    configuration: parameter.configuration,
                    constant: parameter.constant,
                    ty,
                    required: false,
                    pack: parameter.pack,
                    pack_bounds: parameter.pack_bounds,
                    written_out: None,
                    type_pack: None,
                    listed,
                    omits_null: false,
                    any_size: takes_any_size(&parameter.ty),
                };
                let given = (signature.generics.as_slice(), deciding[position].as_slice());
                let pattern = bind_settled_packs(&parameter.ty, given, &packs);
                let place = (&pattern, &slot);
                let own = (source, &node);
                if type_pack(parameter, &signature.generics).is_some() {
                    self.replay_argument(argument, own, &slot, Takes::Parameters);
                } else if self.report_own_fields(own, &pattern, given) {
                    argument.value.kind = ExprKind::Unread;
                    argument.value.ty = slot.ty;
                } else if !self.report_own_constructor(argument, own, place, given) {
                    self.replay_argument(argument, own, &slot, Takes::Parameters);
                }
                continue;
            }
            if !matches!(ty, Type::Function(_))
                && !self.lifted_window(&ty, listed, &argument.value, Takes::Parameters)
                && !self.lifted_atomic(&ty, listed, &argument.value, Takes::Parameters)
                && argument.value.ty != ty
            {
                let place = format!("the parameter `{}`", parameter.name);
                argument.value = if packs.is_empty() {
                    self.fit_input(argument.value.clone(), &ty, &place)
                } else {
                    self.fit_parts(argument.value.clone(), &ty, &place)
                };
            }
        }
        self.check_settled_values(before, call.at, signature, (listed, arguments), &resolved);
        let callee = (*module, *declaration);
        self.instance_parts((call.at, &declared.name), callee, (&own, &resolved, &packs));
        self.call_timeout((call.at, callee), arguments, &resolved);
        // GEN-10: the same quantified check applies when a graph
        // completes the pack types that source typing could not see.
        if self.results.diagnostics.len() == before {
            if let Some(missing) =
                pack_types.written_member_fault(self.env.program, owner, *declaration, &map)
            {
                self.pack_member_fault(call.at, &missing);
            } else {
                // GEN-18: with the laws of the functions as they settled, of
                // a call with no type pack too.
                let laws = self.function_laws(callee, arguments);
                *defer_pack_members = if packs.is_empty() {
                    !self.requires_met_with_laws(call.at, callee, &resolved, &laws)
                } else {
                    !self.pack_requires_met_with_laws(call.at, callee, &resolved, &packs, &laws)
                };
            }
        }
        if packs.is_empty() {
            *requirements = self.answers(callee.0, callee.1, &resolved);
            // OPS-2, GEN-16: as where the call is read with its types,
            // a structural `==` answering a requirement has an equality
            // for each part.
            self.check_call_parts(
                call.at,
                callee,
                (&resolved, &given_types(arguments)),
                requirements,
            );
        } else if self.results.diagnostics.len() == before && !*defer_pack_members {
            // GEN-10: so with a type pack, once the graph settles it.
            *requirements = self.scalar_answers(callee, &resolved, &packs);
            self.check_pack_call_parts(
                call.at,
                callee,
                (&resolved, &packs),
                &given_types(arguments),
            );
        }
        call.ty = bind_result(signature.result.as_ref(), &map).map_or(Type::Unknown, |result| {
            placed(
                self.env.program.resolve_instance_type(
                    pack_types.project(result, &map).unwrap_or(Type::Unknown),
                ),
                &own,
            )
        });
        *generics = resolved;
        *type_packs = packs;
        contextual.clear();
        self.finished_call(
            &mut call.kind,
            false,
            super::arguments::CheckedArguments::Settled,
        );
        true
    }

    /// GEN-2b, TYPE-5: reads each field kept with a construction again, in
    /// written order (EXPR-2), once the type pack they share is settled. The
    /// other fields are fitted where the graph's destinations are.
    fn settle_fields(&mut self, value: &mut Expr) -> bool {
        let Expr {
            kind:
                ExprKind::Construct {
                    module,
                    declaration,
                    arguments,
                    pending,
                    ..
                },
            ty,
            at,
            ..
        } = value
        else {
            return false;
        };
        let Detail::Struct(structure) = &self.env.program.modules[*module].details[*declaration]
        else {
            return false;
        };
        if !whole(ty) {
            let fields = (arguments.as_mut_slice(), pending.contextual.as_mut_slice());
            let Some(settled) = self.settled_construction(ty, fields, structure) else {
                return false;
            };
            let fields = (arguments.as_slice(), pending.contextual.as_slice());
            if whole(&settled) && self.report_own_constructors(structure, fields) {
                value.kind = ExprKind::Unread;
                return true;
            }
            return settle_type(value, settled);
        }
        let (
            Some(types),
            Type::Named {
                arguments: applied, ..
            },
        ) = (self.env.program.field_types(ty), &*ty)
        else {
            return false;
        };
        if arguments
            .iter()
            .any(|argument| waiting_for_part(self, &argument.value))
            || !self.may_reread()
        {
            return false;
        }
        let Some(sources) = pending
            .contextual
            .iter()
            .map(|source| Some((source, self.contextual_source(source.at)?)))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        if std::mem::take(&mut pending.width) {
            self.check_settled_pack(*at, structure, applied);
        }
        self.index_instance_locals();
        for (source, node) in sources {
            let argument = &mut arguments[source.position];
            let Some(index) = argument.parameter else {
                continue;
            };
            let slot = Slot {
                name: &structure.members[index].name,
                configuration: false,
                constant: false,
                ty: types[index].clone(),
                required: false,
                pack: None,
                pack_bounds: (0, None),
                written_out: None,
                type_pack: None,
                listed: false,
                omits_null: false,
                any_size: false,
            };
            self.replay_argument(argument, (source, &node), &slot, Takes::Fields);
        }
        pending.contextual.clear();
        true
    }

    /// GEN-3, ERR-9, CTRL-12: records this reading of the call of
    /// `callee` at `at`, given `generics` and `type_packs`, as rejected
    /// where it reported an error since `from`, its arguments not fitting
    /// the callee as one: not an error inside an argument, which is of the
    /// call that argument holds, and leaves this one as it was written
    /// (`same(p.a, pass_pair(item))`, CTRL-12). A part check, and the
    /// replay of a kept one, find each reading of a site rejected or not
    /// by what it gives the callee ([`rejected_reading`]).
    ///
    /// [`rejected_reading`]: super::requirements::rejected_reading
    fn note_rejected_reading(
        &self,
        from: usize,
        at: Location,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        arguments: &[hir::Argument],
    ) {
        let inside = |report: &hgl_diagnostics::Diagnostic| {
            let site = report.primary;
            // The argument's value not fitting its parameter is this
            // call's own report, at the argument's span (EXPR-5): the
            // call that argument holds, rejected, keeps its result, and
            // that result may not fit (`same(item, pass_i(item))`).
            let fit = report.code == hgl_diagnostics::Code::Catalogued(crate::codes::TYPE_MISMATCH);
            arguments.iter().any(|argument| {
                let given = argument.value.at;
                // An error at the argument's own span, but a fit, is the
                // argument call's where that call was rejected, and this
                // call's where it was not.
                (site != given
                    || (!fit
                        && super::requirements::rejected_call(self.env.program, &argument.value)))
                    && site.file == given.file
                    && given.span.start <= site.span.start
                    && site.span.end <= given.span.end
            })
        };
        if self.results.diagnostics.as_slice()[from..]
            .iter()
            .any(|report| report.severity == hgl_diagnostics::Severity::Error && !inside(report))
        {
            self.record_rejected_reading(
                at,
                callee,
                (generics, type_packs),
                &given_types(arguments),
            );
        }
    }

    /// EXPR-9: the expression kept for an argument that waits for its place.
    pub(super) fn contextual_source(&self, at: Location) -> Option<SourceUse> {
        self.retained_operand(Read::Contextual, at)
            .map(super::Written::retain)
    }

    /// ERR-2, FN-17: puts back what was known present, valid or decided
    /// where the retained argument was written, and gives what is known
    /// here, for the caller to restore once the argument is read.
    fn replay_facts(&mut self, source: &hir::ContextualArgument) -> Vec<Fact> {
        let local = |at: &Location| self.flow.declared().get(at).copied();
        let facts = source.facts.iter().filter_map(|fact| match fact {
            hir::ArgumentFact::Present(at) => local(at).map(Fact::Present),
            hir::ArgumentFact::Valid(at) => local(at).map(Fact::Valid),
            hir::ArgumentFact::Success(at) => local(at).map(Fact::Success),
            hir::ArgumentFact::Failure(at) => local(at).map(Fact::Failure),
        });
        let facts = facts.collect();
        self.flow.replace_facts(facts)
    }

    /// GEN-2, GEN-7, EXPR-9: reads each retained argument whose graph values
    /// have settled with nothing expected of it, for what it says of the
    /// parameters, as where no graph has to settle first. The reading is taken
    /// back. False while one still waits.
    fn settle_offers<'t>(
        &mut self,
        contextual: &mut [hir::ContextualArgument],
        arguments: &mut [hir::Argument],
        (place, generics): (impl Fn(usize) -> Option<&'t Type>, &[GenericParameter]),
        (listed, takes): (bool, Takes),
    ) -> bool {
        let mut settled = true;
        for source in contextual {
            if source.offers.is_some() {
                continue;
            }
            let argument = &mut arguments[source.position];
            if waiting_for_part(self, &argument.value) {
                settled = false;
                continue;
            }
            let Some(node) = self.contextual_source(source.at) else {
                return false;
            };
            // The settled place judges its branches, and nothing before it.
            argument.value.walk_mut(&mut |part| {
                if let ExprKind::If { inference, .. } = &mut part.kind {
                    *inference = hir::IfInference::None;
                }
            });
            let pattern = argument
                .parameter
                .and_then(&place)
                .filter(|pattern| !matches!(pattern, Type::Function(_)))
                .filter(|_| !super::operands::takes_its_type(&node));
            source.offers = Some(
                if let Some(pattern) = pattern
                    && self.may_reread()
                {
                    self.index_instance_locals();
                    let previous = self.replay_facts(source);
                    let mut offer = |expected: Option<&Type>| {
                        let mark = self.mark();
                        let before = self.results.diagnostics.len();
                        let value = self.read_offer(&node, (pattern, generics), expected);
                        let offered = self.inferred_from(listed, &value, takes);
                        let judged = self.reports_two_types(before);
                        self.take_back(mark, false);
                        (offered, judged)
                    };
                    // EXPR-9: where the entries of a list fit the first one,
                    // its type is that of the list, if nothing else gives one.
                    let offered = match offer(Some(&Type::Unknown)).0 {
                        open if !whole(&open) => match offer(None) {
                            (alone, false) if whole(&alone) => {
                                source.last = true;
                                alone
                            }
                            _ => open,
                        },
                        offered => offered,
                    };
                    self.flow.replace_facts(previous);
                    offered
                } else {
                    Type::Unknown
                },
            );
        }
        settled
    }

    /// TYPE-5, GEN-2: the type of the construction `ty` once each retained
    /// field says what it offers. `None` while one waits.
    fn settled_construction(
        &mut self,
        ty: &Type,
        (fields, contextual): (&mut [hir::Argument], &mut [hir::ContextualArgument]),
        structure: &crate::types::StructType,
    ) -> Option<Type> {
        let place = |slot: usize| Some(&structure.members.get(slot)?.ty);
        let place = (place, structure.generics.as_slice());
        self.settle_offers(contextual, fields, place, (false, Takes::Fields))
            .then(|| self.infer_settled_fields(ty.clone(), (fields, contextual)))?
    }

    /// GEN-2b, TYPE-5: a struct built where `pattern` names a pack that the
    /// argument is `deciding` takes its type from its own fields. True where
    /// one of them has none, which it reports.
    fn report_own_fields(
        &mut self,
        (source, node): (&hir::ContextualArgument, &SourceUse),
        pattern: &Type,
        (generics, deciding): (&[GenericParameter], &[Location]),
    ) -> bool {
        let Some(offer) = &source.offers else {
            return false;
        };
        let open: Vec<_> = generics
            .iter()
            .filter(|generic| is_pack(generic) && deciding.contains(&generic.at))
            .map(|generic| generic.at)
            .collect();
        let before = self.results.diagnostics.len();
        let previous = self.replay_facts(source);
        if !whole(offer) || !open.is_empty() {
            self.report_missing_context(node, pattern, (generics, &open), (before, false));
        }
        self.flow.replace_facts(previous);
        self.results.diagnostics.len() != before
    }

    /// GEN-2b, TYPE-5: the same for each field kept with a construction of
    /// `structure`, before the construction takes its type from them.
    fn report_own_constructors(
        &mut self,
        structure: &crate::types::StructType,
        (fields, contextual): (&[hir::Argument], &[hir::ContextualArgument]),
    ) -> bool {
        let place = |slot: usize| Some(&structure.members.get(slot)?.ty);
        let generics = structure.generics.iter().map(|generic| generic.at);
        let undecided = (&generics.collect::<Vec<_>>()[..], &structure.generics[..]);
        let deciding = deciding_arguments(place, undecided, (fields, contextual));
        self.index_instance_locals();
        let before = self.results.diagnostics.len();
        for source in contextual {
            let deciding = deciding[source.position].as_slice();
            if let Some(pattern) = fields[source.position].parameter.and_then(place)
                && let Some(node) = self.contextual_source(source.at)
            {
                self.report_own_fields((source, &node), pattern, (&structure.generics, deciding));
            }
        }
        self.results.diagnostics.len() != before
    }

    /// GEN-2, TYPE-5: a struct so built can have another type than `slot` has
    /// there, which is reported, as can one whose place is a bare parameter. One
    /// that takes a type from its place is read in it instead.
    fn report_own_constructor(
        &mut self,
        argument: &mut hir::Argument,
        (source, node): (&hir::ContextualArgument, &SourceUse),
        (pattern, slot): (&Type, &Slot),
        given: (&[GenericParameter], &[Location]),
    ) -> bool {
        let Some(offer) = source.offers.as_ref().filter(|offer| whole(offer)) else {
            return false;
        };
        // GEN-2: one given to a bare `T` that is a struct is read for what it
        // would widen `T` to, and keeps that reading.
        let kept = super::unification::bare_parameter(pattern, given.0).is_some()
            && matches!((&slot.ty, offer), (Type::Named { .. }, Type::Named { .. }))
            && !super::candidates::typed_by_place(node)
            && !self.admits(&slot.ty, offer);
        if !(kept || self.builds_another(pattern, (&slot.ty, offer), given))
            || has_ordered_block(node)
            || super::inference::contains_contextual_leaf(self.env.program, node)
        {
            return false;
        }
        let place = format!("the parameter `{}`", slot.name);
        argument.value.ty.clone_from(offer);
        self.fit_input(argument.value.clone(), &slot.ty, &place);
        argument.value.kind = ExprKind::Unread;
        argument.value.ty.clone_from(&slot.ty);
        true
    }

    /// EXPR-5, EXPR-9: reads a retained argument again in its settled `slot`.
    /// One that reports is not judged again with the graph's destinations
    /// (ERR-9).
    fn replay_argument(
        &mut self,
        argument: &mut hir::Argument,
        (source, node): (&hir::ContextualArgument, &SourceUse),
        slot: &Slot,
        takes: Takes,
    ) {
        let before = self.results.diagnostics.len();
        let previous = self.replay_facts(source);
        argument.value = self
            .argument(argument.parameter, node, Some((slot, false)), takes)
            .value;
        self.flow.replace_facts(previous);
        let reports = &self.results.diagnostics.as_slice()[before..];
        if reports
            .iter()
            .any(|report| report.severity == hgl_diagnostics::Severity::Error)
        {
            argument.value.kind = ExprKind::Unread;
            argument.value.ty.clone_from(&slot.ty);
        }
    }

    /// GEN-2b (item 4), GEN-8, ERR-9: every input has settled and the
    /// packs without an entry in `found` still lack a type. Each
    /// retained argument that names one is read where the known parameters
    /// place it, so that its `null`, empty sequence or `.member` reports the
    /// context it lacks (TYPE-14, EXPR-9, TYPE-7), as it does where no graph
    /// has to settle first. Where none does, the call reports what is unresolved.
    fn report_open_packs(
        &mut self,
        at: Location,
        callee: (usize, usize),
        signature: &Signature,
        (arguments, contextual): (&[hir::Argument], &[hir::ContextualArgument]),
        (found, packs): (&[Option<Argument>], &[hir::TypePackArgument]),
    ) {
        let before = self.results.diagnostics.len();
        let generics = &signature.generics;
        let open: Vec<_> = generics
            .iter()
            .zip(found)
            .filter(|(generic, argument)| is_pack(generic) && argument.is_none())
            .map(|(generic, _)| generic.at)
            .collect();
        let known: Vec<_> = generics
            .iter()
            .zip(found)
            .filter(|(generic, _)| !is_pack(generic))
            .filter_map(|(generic, argument)| Some((generic.at, argument.as_ref()?)))
            .collect();
        let pack_types = PackTypes::new(generics, packs);
        self.index_instance_locals();
        // Captures synthesized for a callback (FN-17) follow the written
        // arguments, which these positions count.
        for source in contextual {
            let Some(parameter) = arguments
                .get(source.position)
                .and_then(|argument| signature.parameters.get(argument.parameter?))
            else {
                continue;
            };
            if !mentions(&parameter.ty, &open) || matches!(parameter.ty, Type::Function(_)) {
                continue;
            }
            let Some(node) = self.contextual_source(source.at) else {
                continue;
            };
            // GEN-10: a pack that the call decided has its width.
            let bound = |index: usize| {
                let pack = packs.iter().find(|pack| pack.parameter == index)?;
                (found[index].is_some() && pack.forwarded_from.is_none())
                    .then(|| pack.types.clone())
            };
            let place = if type_pack(parameter, generics).is_some() {
                Type::Unknown
            } else {
                let pattern = bind_packs(&parameter.ty, generics, &bound);
                pack_types.project_known(&pattern, &known, &[]).0
            };
            let from = self.results.diagnostics.len();
            let previous = self.replay_facts(source);
            self.report_missing_context(&node, &place, (generics, &open), (from, false));
            self.flow.replace_facts(previous);
        }
        if self.results.diagnostics.len() == before {
            let known: Vec<_> = packs
                .iter()
                .filter(|pack| found[pack.parameter].is_some())
                .cloned()
                .collect();
            self.report_unresolved_after_pack(at, callee, signature, found, &known);
        }
    }

    /// GEN-8, ERR-9: every graph value has settled and `call` has not. Each
    /// argument kept for it is read alone, so that its `null`, its empty
    /// sequence or a call in it says what it lacks (TYPE-14, EXPR-9), as where
    /// no graph settles first. Where none does, the call says what it leaves
    /// unresolved.
    pub(super) fn report_unsettled_call(&mut self, call: &Expr, reported: usize) {
        let ExprKind::Call {
            callee:
                Callee::Function {
                    module,
                    declaration,
                    generics,
                    type_packs,
                    contextual,
                    ..
                },
            ..
        } = &call.kind
        else {
            return;
        };
        let Detail::Callable(signature) = &self.env.program.modules[*module].details[*declaration]
        else {
            return;
        };
        if contextual.is_empty() || !super::lifting::pending_function_inference(&call.kind) {
            return;
        }
        self.index_instance_locals();
        for source in contextual {
            if let Some(node) = self.contextual_source(source.at) {
                let previous = self.replay_facts(source);
                self.read_alone(&node, reported);
                self.flow.replace_facts(previous);
            }
        }
        if !self.explained(call.at, reported) {
            let found: Vec<_> = generics
                .iter()
                .map(|argument| {
                    (!matches!(argument, Argument::Type(Type::Unknown))).then(|| argument.clone())
                })
                .collect();
            let callee = (*module, *declaration);
            self.report_unresolved_after_pack(call.at, callee, signature, &found, type_packs);
        }
    }

    /// GEN-2b, GEN-10: scalar and pack bindings share a single inference
    /// table. A decided sibling supplies its width before any tuple splits.
    /// `None` while an input has yet to settle. Otherwise the packs, by
    /// parameter, that no input gives all their types.
    fn settle_inputs(
        &self,
        signature: &Signature,
        supplied: Vec<Supplied<'_>>,
        listed: bool,
        found: &mut [Option<Argument>],
        packs: &mut Vec<hir::TypePackArgument>,
        (arguments, contextual, tuple_fed): (&[hir::Argument], &[hir::ContextualArgument], &[bool]),
    ) -> Option<Vec<usize>> {
        for pack in packs.iter() {
            if pack.infer_from_arguments {
                found[pack.parameter] = None;
            } else if pack.forwarded_from.is_none() && pack.types.iter().all(whole) {
                found[pack.parameter] = Some(Argument::Type(Type::Tuple(pack.types.clone())));
            }
        }
        if !self.infer_settled_inputs(signature, supplied, listed, found) {
            return None;
        }
        let captured =
            tuple_pack_bindings(&signature.generics, found, &self.env.signature.generics);
        let mut open = Vec::new();
        // GEN-10, FN-8: a supplied tuple decides a shared pack. Without
        // one the values supply its entries in capture order.
        for pack in packs.iter_mut() {
            if pack.infer_from_arguments {
                let binding = captured
                    .iter()
                    .find(|binding| binding.parameter == pack.parameter);
                if let Some(binding) = binding.filter(|_| tuple_fed[pack.parameter]) {
                    // GEN-2b, item 4: the width came from a tuple that was
                    // not whole, and a later whole one can have another.
                    if binding.types.len() == pack.types.len() {
                        pack.types.clone_from(&binding.types);
                    } else {
                        pack.clone_from(binding);
                    }
                } else {
                    found[pack.parameter] = Some(Argument::Type(Type::Unknown));
                    if tuple_fed[pack.parameter] {
                        // GEN-2b, item 4: parts of two inputs do not combine.
                        pack.types.fill(Type::Unknown);
                    }
                    if !self.fill_from_values(signature, listed, (arguments, contextual), pack) {
                        if tuple_fed[pack.parameter] {
                            pack.types.fill(Type::Unknown);
                        }
                        open.push(pack.parameter);
                        continue;
                    }
                }
            }
            if !pack.types.iter().all(whole) {
                return None;
            }
            pack.infer_from_arguments = false;
        }
        // GEN-10: the whole argument may have settled at once. Keep the
        // new captures separate until every input has supplied its type.
        for binding in captured {
            if !packs.iter().any(|pack| pack.parameter == binding.parameter) {
                if !binding.types.iter().all(whole) {
                    return None;
                }
                packs.push(binding);
            }
        }
        Some(open)
    }

    /// GEN-10, FN-8: the types of the values given to `pack`, where no
    /// whole tuple decides it, each kept one's from what it offers. Every
    /// value has settled, so false says that
    /// nothing gives one of its types.
    fn fill_from_values(
        &self,
        signature: &Signature,
        listed: bool,
        (arguments, contextual): (&[hir::Argument], &[hir::ContextualArgument]),
        pack: &mut hir::TypePackArgument,
    ) -> bool {
        let Some(slot) = signature.parameters.iter().position(|parameter| {
            type_pack(parameter, &signature.generics) == Some(pack.parameter)
        }) else {
            return false;
        };
        let captured: Vec<_> = arguments
            .iter()
            .enumerate()
            .filter(|(_, argument)| argument.parameter == Some(slot))
            .collect();
        if captured.len() != pack.types.len() {
            return false;
        }
        for (ty, (position, argument)) in pack.types.iter_mut().zip(captured) {
            if !whole(ty) {
                let offer = contextual
                    .binary_search_by_key(&position, |source| source.position)
                    .ok()
                    .and_then(|index| contextual[index].offers.as_ref())
                    .filter(|offer| whole(offer));
                let actual = match (offer, &argument.value.ty) {
                    (Some(offer), _) => offer.clone(),
                    (None, Type::Endpoint(payload)) => payload.as_ref().clone(),
                    _ => self.inferred_from(listed, &argument.value, Takes::Parameters),
                };
                fill_type(ty, actual);
            }
        }
        pack.types.iter().all(whole)
    }

    /// GEN-2b, GEN-12: use the settled inputs in parameter order.
    /// Contextual leaves can wait, but graph values must be ready.
    fn infer_settled_inputs(
        &self,
        signature: &Signature,
        supplied: Vec<Supplied<'_>>,
        listed: bool,
        found: &mut [Option<Argument>],
    ) -> bool {
        let inferred_here: Vec<_> = found.iter().map(Option::is_none).collect();
        let mut evidence = Vec::new();
        let mut inputs: Vec<(Type, Type, &[usize])> = Vec::new();
        // GEN-2, EXPR-9: these decide only what the others leave open.
        let mut last = Vec::new();
        for (slot, value, replay) in supplied {
            let Some(parameter) = signature.parameters.get(slot) else {
                return false;
            };
            if let Some(source) = replay {
                let partial = source.partial.as_slice();
                match &source.offers {
                    None => return false,
                    Some(ty) if whole(ty) => {
                        let input = (parameter.ty.clone(), ty.clone(), partial);
                        if source.last {
                            last.push(input);
                        } else {
                            inputs.push(input);
                        }
                    }
                    // Its parts can still say what the whole does not.
                    Some(_) => {
                        let mut parts = Vec::new();
                        let program = self.env.program;
                        contextual_inputs(
                            program,
                            &signature.generics,
                            &parameter.ty,
                            value,
                            &mut parts,
                        );
                        inputs.extend(parts.into_iter().map(|(pattern, part)| {
                            (pattern, self.contextual_input_type(part), partial)
                        }));
                    }
                }
            } else {
                if self.category(value) == ValueCategory::Unsettled || !whole(&value.ty) {
                    return false;
                }
                let ty = self.inferred_from(listed, value, Takes::Parameters);
                inputs.push((parameter.ty.clone(), ty, &[]));
            }
        }
        inputs.append(&mut last);
        for (pattern, actual, partial) in &inputs {
            let actual = actual.clone();
            let widenable = widenable_parameter(pattern, &signature.generics)
                .filter(|&index| inferred_here[index] && may_widen(&found[index]));
            let tuple = has_tuple_equation(pattern, &signature.generics);
            if !tuple
                && widenable.is_none()
                && !signature
                    .generics
                    .iter()
                    .zip(found.iter())
                    .any(|(generic, value)| value.is_none() && mentions(pattern, &[generic.at]))
            {
                continue;
            }
            let actual = without_packs(pattern, actual, &signature.generics, partial);
            let actual = self.inference_input(pattern, &actual, &signature.generics, found, None);
            // GEN-2: a later abstract parent can widen a parameter
            // inferred from an earlier argument.
            if widenable.is_some() {
                if let Some((index, actual)) = widening_input(pattern, actual, &signature.generics)
                    && let Some(Argument::Type(decided)) = &found[index]
                    && self.widens(decided, actual)
                {
                    found[index] = Some(Argument::Type(actual.clone()));
                }
                continue;
            }
            infer_complete(pattern, actual, &signature.generics, found);
            if tuple {
                evidence.push((pattern, actual.clone()));
            }
        }
        let inputs: Vec<_> = evidence
            .iter()
            .map(|(pattern, actual): &(&Type, Type)| (*pattern, actual))
            .collect();
        revisit_tuple_inputs(&inputs, &signature.generics, found, infer_complete);
        true
    }

    /// GEN-10c, FN-8: a tuple first captured in the graph must fit
    /// its bounds. A shared value pack supplies the keys and must have
    /// exactly one argument for each captured type.
    fn check_new_tuple_pack(
        &mut self,
        at: Location,
        signature: &Signature,
        arguments: &[hir::Argument],
        pack: &mut hir::TypePackArgument,
    ) -> bool {
        let generic = &signature.generics[pack.parameter];
        if !std::mem::take(&mut pack.bounds_judged) && !self.check_tuple_pack(at, generic, pack) {
            return false;
        }
        for (slot, parameter) in signature.parameters.iter().enumerate() {
            if type_pack(parameter, &signature.generics) != Some(pack.parameter) {
                continue;
            }
            let given: Vec<_> = arguments
                .iter()
                .filter(|argument| argument.parameter == Some(slot))
                .collect();
            let width = pack.types.len();
            if given.len() != width {
                let site = given.get(width).map_or(at, |extra| extra.value.at);
                let count = width as u64;
                self.check_pack_count_at(
                    site,
                    &generic.name,
                    (count, Some(count)),
                    given.len() as u64,
                );
                return false;
            }
            if parameter.pack == Some(crate::types::Pack::Named) {
                for (key, argument) in pack.keys.iter_mut().zip(given) {
                    if let Some(name) = &argument.pack {
                        key.clone_from(name);
                    }
                }
            }
        }
        true
    }

    /// GEN-8: a call of the function `name` leaves the generic parameters
    /// `unresolved` without a value. `laws` has a note for each that is left
    /// so for want of a law.
    fn report_unresolved(&mut self, name: &TokenSite, unresolved: &[&str], laws: Vec<String>) {
        let names: Vec<String> = unresolved.iter().map(|name| format!("`{name}`")).collect();
        let report = error(
            Category::Type,
            codes::GENERIC_UNRESOLVED,
            Location::new(self.env.file, name.span),
            format!(
                "this call of `{}` leaves {} unresolved: no argument and no expected \
                 type says what it is",
                name.text.as_ref(),
                names.join(", ")
            ),
            "GEN-8",
        )
        .with_note(format!(
            "a call may write its generic arguments: `{}<...>(...)`",
            name.text.as_ref()
        ));
        let report = laws
            .into_iter()
            .fold(report, |report, note| report.with_note(note));
        self.results.diagnostics.emit(report);
    }

    /// GEN-18b, condition 5: which of the generic parameters `defaulted` have
    /// a default that asks a law the body does not state.
    fn unstated_laws(
        &self,
        callee: (usize, usize),
        signature: &Signature,
        arguments: &[hir::Argument],
        defaulted: &[usize],
    ) -> Vec<usize> {
        let given = |parameter: usize| given_value(arguments, parameter);
        defaulted
            .iter()
            .copied()
            .filter(|&index| self.default_unstated(callee, signature, index, &given))
            .collect()
    }

    /// GEN-18b, condition 5: which of [`Self::unstated_laws`] the call leaves
    /// so for good. A default is last of all (GEN-8d), so one is left out
    /// that an equality of the callee's `requires` settles, or that something
    /// still to be known may settle: the place, where the result names the
    /// parameter; an argument that waits for the types of an instance, or
    /// that a spread still `computed` may give, where its pattern does; or a
    /// parameter so open that an equality makes it follow.
    fn unstated_left(
        &self,
        callee: (usize, usize),
        signature: &Signature,
        arguments: &[hir::Argument],
        (unstated, defaulted): (&[usize], &[usize]),
        (found, inferred, fallback): (&[Option<Argument>], &[Option<Argument>], &[bool]),
        (place_unknown, computed): (bool, bool),
    ) -> Vec<usize> {
        if unstated.is_empty() {
            return Vec::new();
        }
        let generics = &signature.generics;
        let declaration = &self.env.program.modules[callee.0].declarations[callee.1];
        let mut found: Vec<_> = found
            .iter()
            .zip(inferred)
            .map(|(found, inferred)| found.clone().or_else(|| inferred.clone()))
            .collect();
        let mut fallback = fallback.to_vec();
        let taken: Vec<_> = defaulted
            .iter()
            .copied()
            .filter(|&index| fallback[index])
            .collect();
        self.function_law_defaults(callee, signature, arguments, &taken, &mut found);
        self.generic_value_equalities(declaration, generics, &mut found, &mut fallback);
        let in_instance = !self.env.signature.generics.is_empty();
        let late = |slot: usize| {
            let mut given = arguments
                .iter()
                .filter(|argument| argument.parameter == Some(slot))
                .peekable();
            computed && (signature.parameters[slot].pack.is_some() || given.peek().is_none())
                || given.any(|argument| {
                    computed && open(&argument.value.ty)
                        || in_instance && waiting_for_part(self, &argument.value)
                })
        };
        let mut unsettled: Vec<bool> = generics
            .iter()
            .map(|generic| {
                let own = [generic.at];
                let result = signature.result.as_ref();
                let mut parameters = signature.parameters.iter().enumerate();
                place_unknown && result.is_some_and(|result| mentions(result, &own))
                    || parameters
                        .any(|(slot, parameter)| mentions(&parameter.ty, &own) && late(slot))
            })
            .collect();
        let equated = self.equated_parameters(declaration, generics);
        // Each pass settles one more link of a chain, `law == k && k == j`.
        for _ in 0..equated.len() {
            for (follows, sources) in &equated {
                unsettled[*follows] |= sources.iter().any(|&source| unsettled[source]);
            }
        }
        unstated
            .iter()
            .copied()
            .filter(|&index| found[index].is_none() && !unsettled[index])
            .collect()
    }

    /// GEN-18b, condition 5: a law the body does not state has no value,
    /// whatever the arguments still to be known are. The call rejects where
    /// it is declared for the generic parameters `unstated` that are left to
    /// one ([`Self::unstated_left`]).
    fn report_unstated_defaults(
        &mut self,
        name: &TokenSite,
        callee: (usize, usize),
        signature: &Signature,
        arguments: &[hir::Argument],
        unstated: &[usize],
    ) {
        if unstated.is_empty() {
            return;
        }
        let names: Vec<_> = unstated
            .iter()
            .map(|&index| signature.generics[index].name.as_str())
            .collect();
        let laws = self.unstated_defaults(callee, signature, arguments, unstated);
        self.report_unresolved(name, &names, laws);
    }

    /// The note of [`unstated_note`](super::law_calls::unstated_note) for each
    /// of the generic parameters `without` a value that lacks it for want of
    /// a law.
    fn unstated_defaults(
        &self,
        callee: (usize, usize),
        signature: &Signature,
        arguments: &[hir::Argument],
        without: &[usize],
    ) -> Vec<String> {
        let declared = &self.env.program.modules[callee.0].declarations[callee.1];
        let given = |parameter: usize| given_value(arguments, parameter);
        without
            .iter()
            .filter(|&&index| self.default_unstated(callee, signature, index, &given))
            .filter_map(|&index| {
                let generic = &signature.generics[index];
                let default = generic_default(self.env.program, declared, generic)?;
                Some(super::law_calls::unstated_note(&generic.name, &default))
            })
            .collect()
    }

    /// GEN-18: a law default reads the actual function supplied at this call.
    fn function_law_defaults(
        &self,
        callee: (usize, usize),
        signature: &Signature,
        arguments: &[hir::Argument],
        defaulted: &[usize],
        found: &mut [Option<Argument>],
    ) {
        let given = |parameter: usize| given_value(arguments, parameter);
        self.apply_law_defaults(
            callee,
            signature,
            defaulted,
            found,
            &|typer, parameter, law| given(parameter).and_then(|value| typer.law_value(law, value)),
        );
        // GEN-18b, condition 5: such a default has no value here, and the
        // call leaves its parameter unresolved (GEN-8).
        for &index in defaulted {
            if self.default_unstated(callee, signature, index, &given) {
                found[index] = None;
            }
        }
    }

    /// GEN-10b, GEN-3c.3, GEN-2d: settle witnesses and written values
    /// before their dependents. Only then can a default fill a gap.
    pub(super) fn complete_function_bindings(
        &mut self,
        at: Location,
        callee: (usize, usize),
        signature: &Signature,
        (arguments, packs): (&[hir::Argument], &[hir::TypePackArgument]),
        found: &mut [Option<Argument>],
        mut values: Option<DependentValues>,
    ) {
        let program = self.env.program;
        let declared = &program.modules[callee.0].declarations[callee.1];
        let generics = &signature.generics;
        let mut fallback = vec![false; generics.len()];
        let reported = self.results.diagnostics.len();
        // GEN-13: a provisional constant reserves a written slot, but
        // its value cannot be copied by an equality or default yet.
        if let Some(values) = &values {
            for (index, _) in &values.supplied {
                if let Some(Argument::Constant(constant)) = &mut found[*index] {
                    constant.value = ConstantValue::Unevaluated;
                }
            }
        }
        let missing = |found: &[Option<Argument>]| found.iter().filter(|v| v.is_none()).count();
        loop {
            let before = missing(found);
            super::quantifiers::bind(program, declared, generics, packs, found);
            if let Some(values) = &mut values {
                let ready = ready_values(generics, &mut values.supplied, found);
                if !ready.is_empty() {
                    self.generic_values(&values.name, declared, generics, (&ready, &[]), found);
                    if self.results.diagnostics.len() != reported {
                        return;
                    }
                    // A resolved constant can enable another witness.
                    continue;
                }
            }
            self.generic_value_equalities(declared, generics, found, &mut fallback);
            if missing(found) < before {
                continue;
            }
            // GEN-2d: an independent default can unlock the place of
            // a written value. Defaults that read it must still wait.
            let supplied = values
                .as_ref()
                .map_or(&[][..], |values| values.supplied.as_slice());
            let waiting: Vec<_> = supplied
                .iter()
                .map(|(index, _)| generics[*index].at)
                .collect();
            // GEN-2d, GEN-13: a sized constant can supply a size,
            // but an unsized literal needs its default before fitting.
            for (slot, source) in supplied {
                if let GenericKind::Value(pattern) = &generics[*slot].kind {
                    self.probe_written_value(source, pattern, generics, found);
                }
            }
            if missing(found) < before {
                continue;
            }
            let defaults: Vec<_> = generics
                .iter()
                .enumerate()
                .filter_map(|(index, generic)| {
                    if found[index].is_some() {
                        return None;
                    }
                    let default = generic_default(program, declared, generic)?;
                    (!default
                        .generic_reads(program)
                        .any(|at| waiting.contains(&at)))
                    .then_some(index)
                })
                .collect();
            if !defaults.is_empty() {
                self.function_law_defaults(callee, signature, arguments, &defaults, found);
                self.generic_defaults(at, declared, generics, &defaults, found);
                if self.results.diagnostics.len() != reported {
                    return;
                }
                if missing(found) < before {
                    continue;
                }
            }
            // No further place can become ready. Read leftovers
            // once for their own diagnostics (GEN-8, GEN-13).
            if let Some(values) = values
                && !values.supplied.is_empty()
            {
                self.generic_values(
                    &values.name,
                    declared,
                    generics,
                    (&values.supplied, &[]),
                    found,
                );
            }
            break;
        }
    }

    /// GEN-3, GEN-8, ERR-9: a rejected requirement takes precedence.
    /// Otherwise report the remaining names once, even without a condition.
    fn report_unresolved_after_pack(
        &mut self,
        at: Location,
        callee: (usize, usize),
        signature: &Signature,
        found: &[Option<Argument>],
        packs: &[hir::TypePackArgument],
    ) {
        let declared = &self.env.program.modules[callee.0].declarations[callee.1];
        if !self.pack_requires_rejects(at, callee, found, packs) {
            // GEN-2d, GEN-8: a default waiting only for its type
            // needs no further input from the caller.
            let missing: Vec<_> = signature
                .generics
                .iter()
                .zip(found)
                .filter_map(|(generic, value)| value.is_none().then_some(generic.at))
                .collect();
            let names: Vec<String> = signature
                .generics
                .iter()
                .filter(|generic| missing.contains(&generic.at))
                .filter(|generic| {
                    !matches!(&generic.kind, GenericKind::Value(ty)
                    if mentions(ty, &missing)
                    && generic_default(self.env.program, declared, generic).is_some())
                })
                .map(|generic| format!("`{}`", generic.name))
                .collect();
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::GENERIC_UNRESOLVED,
                at,
                format!(
                    "this call of `{}` leaves {} unresolved: no argument and no expected \
                     type says what it is",
                    declared.name,
                    names.join(", ")
                ),
                "GEN-8",
            ));
        }
    }

    /// GEN-8, GEN-13: recover both generic-list and named arguments
    /// from the same retained call. Only an omitted value uses a default.
    fn dependent_values(
        &self,
        at: Location,
        (module, declaration): (usize, usize),
        signature: &Signature,
        dependent: &[usize],
    ) -> Option<DependentValues> {
        let call = self.retained_operand(Read::Defaults, at)?.retain();
        let callee = call.callee().or_else(|| {
            crate::body::walk::written_callee(call.body(), call.used).map(|used| call.to(used))
        })?;
        if !matches!(self.binding(&callee), Some(Binding::Declarations {
            module: bound_module,
            declarations,
        }) if *bound_module == module && declarations.contains(&declaration))
        {
            return None;
        }
        let mut values = DependentValues {
            name: callee.name()?,
            supplied: Vec::new(),
        };
        let positional = crate::read::generic_entries(call.body(), call.used);
        let entries = self.call_entries(&call);
        let owner = &self.env.program.modules[module];
        let braces_only = dependent_slot(owner, signature).is_some();
        let fixed = super::inference::fixed(&signature.generics).count();
        for &index in dependent {
            let generic = &signature.generics[index];
            if index < fixed
                && let Some(&used) = positional.get(index)
            {
                values.supplied.push((index, call.to(used)));
            } else if let Some((_, _, source)) = entries.iter().find(|(brace, name, _)| {
                (*brace || !braces_only)
                    && name
                        .as_ref()
                        .is_some_and(|name| name.text.as_ref() == generic.name)
            }) {
                values.supplied.push((index, source.clone()));
            }
        }
        Some(values)
    }
}

/// GEN-13: take each written value once, when its place is known.
fn ready_values(
    generics: &[crate::types::GenericParameter],
    supplied: &mut Vec<(usize, SourceUse)>,
    found: &[Option<Argument>],
) -> Vec<(usize, SourceUse)> {
    if supplied.is_empty() {
        return Vec::new();
    }
    let own: Vec<_> = generics.iter().map(|generic| generic.at).collect();
    supplied
        .extract_if(.., |(index, _)| {
            matches!(&generics[*index].kind, GenericKind::Value(ty)
            if whole(&generic_value_place(ty, &own, found)))
        })
        .collect()
}

/// An argument whose type has settled: its parameter, its value, and how it
/// was kept where it is to be read again.
type Supplied<'a> = (usize, &'a Expr, Option<&'a hir::ContextualArgument>);

/// GEN-2, GEN-10: the parameters the arguments of a call still decide.
fn undecided_parameters(
    signature: &Signature,
    found: &[Option<Argument>],
    packs: &[hir::TypePackArgument],
) -> Vec<Location> {
    let provisional = |index| {
        packs
            .iter()
            .any(|pack| pack.parameter == index && pack.infer_from_arguments)
    };
    signature
        .generics
        .iter()
        .zip(found)
        .enumerate()
        .filter(|(index, (_, found))| found.is_none() || provisional(*index))
        .map(|(_, (generic, _))| generic.at)
        .collect()
}

/// GEN-10: `pattern` with each pack written out that another argument than
/// the one `deciding` has settled, so that its width is known.
fn bind_settled_packs(
    pattern: &Type,
    (generics, deciding): (&[GenericParameter], &[Location]),
    packs: &[hir::TypePackArgument],
) -> Type {
    let bound = |index: usize| {
        let pack = packs.iter().find(|pack| pack.parameter == index)?;
        let settled = pack.forwarded_from.is_none() && pack.types.iter().all(whole);
        (settled && !deciding.contains(&generics[index].at)).then(|| pack.types.clone())
    };
    bind_packs(pattern, generics, &bound)
}

/// GEN-2: which arguments decide one of the `undecided` parameters of the
/// callee, and which of them each does: no argument of an earlier parameter
/// supplies it, nor any other where the argument is not whole itself.
/// A pack that a tuple of the argument spreads alone and supplies whole is
/// the place of the argument's other parts that spread it beside another.
fn deciding_arguments<'t, 'a>(
    place: impl Fn(usize) -> Option<&'t Type>,
    (undecided, generics): (&[Location], &[GenericParameter]),
    (arguments, contextual): (&'a [hir::Argument], &'a [hir::ContextualArgument]),
) -> Vec<Vec<Location>> {
    let pattern = |argument: &hir::Argument| {
        let slot = argument.parameter?;
        Some((slot, place(slot)?))
    };
    let offer = |position: usize, argument: &'a hir::Argument| {
        let ty = contextual
            .binary_search_by_key(&position, |source| source.position)
            .ok()
            .and_then(|index| contextual[index].offers.as_ref());
        ty.unwrap_or(&argument.value.ty)
    };
    arguments
        .iter()
        .enumerate()
        .map(|(position, argument)| {
            let Some((slot, own)) = pattern(argument) else {
                return Vec::new();
            };
            // GEN-2, EXPR-9: one that says so last decides what none does.
            let last = |position: usize| {
                contextual
                    .binary_search_by_key(&position, |source| source.position)
                    .is_ok_and(|index| contextual[index].last)
            };
            let own_last = last(position);
            let partial = own_last || !whole(offer(position, argument));
            // GEN-2b: those that can decide a pack before this one does, in
            // declared order, and what they settle.
            let mut before: Vec<_> = (arguments.iter().enumerate())
                .filter_map(|(position, given)| {
                    let (other, ty) = pattern(given)?;
                    ((other < slot || partial && other != slot) && (own_last || !last(position)))
                        .then(|| (other, (ty, offer(position, given))))
                })
                .collect();
            before.sort_by_key(|(slot, _)| *slot);
            let before: Vec<_> = before.into_iter().map(|(_, input)| input).collect();
            let settled = settled_packs(&before, generics);
            let bound: Vec<_> = (before.iter())
                .map(|(ty, offer)| {
                    let ty = bind_packs(ty, generics, &|index| settled[index].clone());
                    (ty, *offer)
                })
                .collect();
            let decided = |at: Location| {
                let index = generics.iter().position(|generic| generic.at == at);
                index.is_some_and(|index| settled[index].is_some())
                    || bound.iter().any(|(ty, offer)| {
                        mentions(ty, &[at]) && supplies_pack(ty, offer, at, generics).whole
                    })
            };
            let alone = |at: Location| {
                spreads_two_packs(own, generics)
                    && supplies_pack(own, offer(position, argument), at, generics).alone
            };
            undecided
                .iter()
                .copied()
                .filter(|&at| mentions(own, &[at]) && !decided(at) && !alone(at))
                .collect()
        })
        .collect()
}

/// GEN-2, UNIT-8: true where an argument supplies a tuple that can
/// capture the pack, even when another part of it needs context.
fn tuple_supplies(
    program: &Program,
    signature: &Signature,
    arguments: &[hir::Argument],
    contextual: &[hir::ContextualArgument],
    index: usize,
) -> bool {
    let at = signature.generics[index].at;
    arguments.iter().enumerate().any(|(position, argument)| {
        let Some(parameter) = argument
            .parameter
            .and_then(|slot| signature.parameters.get(slot))
        else {
            return false;
        };
        let pattern = &parameter.ty;
        if !has_tuple_equation(pattern, &signature.generics)
            || !mentions(pattern, &[at])
            || matches!(argument.value.kind, ExprKind::Literal(hir::Value::Null))
        {
            return false;
        }
        if contextual
            .binary_search_by_key(&position, |source| source.position)
            .is_err()
        {
            return true;
        }
        let mut inputs = Vec::new();
        contextual_inputs(
            program,
            &signature.generics,
            pattern,
            &argument.value,
            &mut inputs,
        );
        inputs
            .iter()
            .any(|(ty, _)| has_tuple_equation(ty, &signature.generics) && mentions(ty, &[at]))
    })
}

pub(super) fn unread_call_kind(arguments: Vec<hir::Argument>) -> ExprKind {
    ExprKind::Call {
        callee: Callee::Unread,
        arguments,
        form: Form::Named,
        text: None,
        braced: Vec::new(),
        lifted: false,
    }
}

/// The value and temporal definitions of one name, where declared.
fn function_pair(
    program: &Program,
    module: usize,
    declarations: &[usize],
) -> (Option<usize>, Option<usize>) {
    let mut value = None;
    let mut temporal = None;
    for &index in declarations {
        match program.modules[module].declarations[index].kind {
            DeclarationKind::Function(Role::Value)
            | DeclarationKind::NativeFunction(Role::Value) => {
                value.get_or_insert(index);
            }
            DeclarationKind::Function(Role::Temporal)
            | DeclarationKind::NativeFunction(Role::Temporal)
            | DeclarationKind::Interface(_) => {
                temporal.get_or_insert(index);
            }
            _ => {}
        }
    }
    (value, temporal)
}

/// GEN-29a (proposed), condition 3: where the types a call writes for the
/// callee's pack expand a pack of the caller's, the least and the greatest
/// number of types they stand for, for the packs the caller may be given.
/// `None` where no pack of the caller's is written.
fn written_out_bounds(
    written: &hir::TypePackArgument,
    enclosing: &[crate::types::GenericParameter],
    program: &Program,
) -> Option<(u64, Option<u64>)> {
    if !forwards_caller_pack(&written.types, enclosing) {
        return None;
    }
    Some(tuple_pack_cardinality(written, enclosing, program))
}

/// The bounds of a call's arguments for a pack parameter: the fewest and
/// the most it takes, and, for arguments written out for a caller's pack,
/// the least and the greatest that pack may hold (GEN-29a).
pub(super) type CallPackBounds = ((u64, Option<u64>), Option<(u64, Option<u64>)>);

/// GEN-10, GEN-29a (proposed): how many arguments a call gives
/// `parameter`, a parameter of a callee with `generics`, where `written`
/// are the types it writes for the callee's pack: the fewest and the most.
/// Where they expand a pack of `enclosing`, the declaration the call is
/// written in, the parameter's own bounds are kept, and the count holds
/// besides for every pack the caller may be given.
pub(super) fn call_pack_bounds(
    parameter: &Parameter,
    generics: &[crate::types::GenericParameter],
    written: Option<&hir::TypePackArgument>,
    enclosing: &[crate::types::GenericParameter],
    program: &Program,
) -> CallPackBounds {
    match written
        .filter(|pack| type_pack(parameter, generics) == Some(pack.parameter))
        .and_then(|pack| written_out_bounds(pack, enclosing, program))
    {
        Some(caller) => (pack_bounds(parameter, generics, None), Some(caller)),
        None => (pack_bounds(parameter, generics, written), None),
    }
}

#[cfg(test)]
pub(super) fn count_anonymous_read() {
    tests::ANONYMOUS_READS.with(|count| count.set(count.get() + 1));
}

/// The types of the arguments a call gave, as they stand in the call: what
/// tells one reading of a site from another that gives the callee the same
/// generic arguments (CTRL-12).
fn given_types(arguments: &[hir::Argument]) -> Vec<Type> {
    arguments
        .iter()
        .map(|argument| argument.value.ty.clone())
        .collect()
}

impl<'a> Typer<'a> {
    /// The construction of the struct `declaration` of `module`. `given`
    /// is its generic arguments, when they are written or expected.
    ///
    /// TYPE-5: "An ordinary constructor supplies complete required
    /// data." TYPE-3: "abstract values are not constructible."
    pub(super) fn construct(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        module: usize,
        declaration: usize,
        given: Option<Vec<Argument>>,
        settled: bool,
    ) -> (ExprKind, Type) {
        let program = self.env.program;
        let declared = &program.modules[module].declarations[declaration];
        let Some(Detail::Struct(read)) = program.modules[module].details.get(declaration) else {
            return self.unread_call(list);
        };
        let before = self.results.diagnostics.len();
        if program
            .body_tree
            .owner(declared.typing_owner())
            .declaration
            .abstract_struct
        {
            self.results.diagnostics.emit(
                error(
                    Category::Type,
                    codes::STRUCT_ABSTRACT,
                    if list.view().keyed() {
                        list.list_at()
                    } else {
                        Location::new(self.env.file, name.span)
                    },
                    format!(
                        "`{}` is an abstract struct and is not constructed",
                        declared.name
                    ),
                    "TYPE-3",
                )
                .with_related(declared.at, "declared here"),
            );
        }
        // Arguments of the wrong number or kind have been reported
        // where they are written (GEN-2, GEN-14): the struct made is
        // then not known, and nothing more is reported of it (ERR-9).
        let reported = given.as_ref().is_some_and(|given| !applies(read, given));
        let given = given.filter(|_| !reported);
        // With none given, a generic struct's arguments are found from
        // the fields it is given.
        let inferring = given.is_none() && !read.generics.is_empty();
        let structure = |arguments| Type::Named {
            name: declared.name.clone(),
            module,
            declaration,
            arguments,
            kind: NamedKind::Struct,
        };
        // FN-19: a constructor receives the named entries through its
        // ordinary field binding once the enclosing pack is known.
        if super::pack_entries::spread_operands(list).next().is_some() {
            let result =
                (!inferring && !reported).then(|| structure(given.clone().unwrap_or_default()));
            if let Some(call) = self.defer_pack_call(list, result.as_ref(), None) {
                return call;
            }
        }
        // The struct's own parameters. A field's type that still names
        // one once the arguments are in place has been given none: with
        // no arguments given, or where a pack's place is not filled in.
        // It is then not known. A parameter of the function being read
        // is a type like any other.
        let own: Vec<Location> = read.generics.iter().map(|generic| generic.at).collect();
        // Each field's type, with the generic arguments in place when
        // they are given: a pack takes the ones its neighbours leave
        // (GEN-10), as a read of the field has it.
        let types: Vec<Type> = match &given {
            Some(given) => self
                .env
                .program
                .specialized_members(read, given)
                .unwrap_or_else(|| vec![Type::Unknown; read.members.len()]),
            None => read
                .members
                .iter()
                .map(|member| self.env.program.specialize_type(&member.ty, &[]))
                .collect(),
        };
        let slots: Vec<Slot> = read
            .members
            .iter()
            .zip(types)
            .map(|(member, ty)| {
                Slot {
                    name: &member.name,
                    configuration: false,
                    constant: false,
                    // TYPE-4: "A field is optional when its type is
                    // nullable ... or an `atomic<...>` of a nullable
                    // type", the generic arguments in place: the
                    // `value: T` of a `Box<i64?>` is.
                    required: !member.has_default && is_optional(&ty) != Some(true),
                    ty: placed(ty, &own),
                    pack: None,
                    pack_bounds: (0, None),
                    written_out: None,
                    type_pack: None,
                    listed: false,
                    omits_null: false,
                    any_size: false,
                }
            })
            .collect();
        // With the arguments given, each field's type is known and the
        // values are read against it.
        let mut pending = hir::PendingFields::default();
        let (arguments, arguments_of_type) = match given {
            Some(given) => (self.bind(name, list, &slots, Takes::Fields), given),
            None if !inferring => (self.bind(name, list, &slots, Takes::Fields), Vec::new()),
            // GEN-2: "infers them from constructor fields".
            None => {
                let places = Places {
                    slots: &slots,
                    patterns: read.members.iter().map(|member| &member.ty).collect(),
                    generics: &read.generics,
                    settled,
                    awaited: None,
                    aside: &[],
                    values: &[],
                    written_pack: None,
                    result_fallback: None,
                    callable: None,
                    defer_endpoint_child: false,
                    // GEN-2: "a generic value parameter that nothing
                    // says anything of takes its default".
                    defaults: read
                        .generics
                        .iter()
                        .map(|generic| self.default_constant(declared, generic))
                        .collect(),
                };
                let found = vec![None; read.generics.len()];
                let Inferred {
                    mut arguments,
                    mut found,
                    defaulted,
                    type_packs,
                    contextual,
                    reopened,
                    ..
                } = self.infer_arguments(name, list, &places, found, Takes::Fields);
                // GEN-1c, GEN-7: the graph instance decides these.
                for (generic, found) in read.generics.iter().zip(&mut found) {
                    if reopened.contains(&generic.at) {
                        *found = None;
                    }
                }
                if !reopened.is_empty() || read.generics.iter().any(is_pack) {
                    pending.contextual = contextual;
                    self.set_reported_aside(before, &mut arguments, &mut pending.contextual);
                    pending.width = self.modes.graph()
                        && !type_packs
                            .iter()
                            .any(|pack| pack.bounds_judged || pack.types.iter().all(whole));
                }
                // GEN-13: a default the construction takes is of its
                // parameter's type as the construction resolves it: the
                // `2` of `struct Hold<T, const fallback: T = 2>` is no
                // `str`.
                self.generic_values(
                    name,
                    declared,
                    &read.generics,
                    (&[], &defaulted),
                    &mut found,
                );
                if self.results.diagnostics.len() == before {
                    let inputs: Vec<_> = arguments
                        .iter()
                        .filter_map(|argument| {
                            let slot = argument.parameter?;
                            let pattern = &read.members[slot].ty;
                            Some((slot, pattern, argument.value.ty.clone(), argument.value.at))
                        })
                        .collect();
                    let at = Location::new(self.env.file, name.span);
                    self.check_inferred_values(at, &read.generics, None, &inputs, &found);
                }
                // GEN-31 (proposed), GEN-2: a pack a field binds gives
                // the struct its types, in the pack's place among its
                // arguments: `Columns(cells: ([1], ["a"]))` is
                // `Columns<i64, str>`, and `Columns(cells: ())` takes none.
                let found: Vec<Argument> = found
                    .into_iter()
                    .enumerate()
                    .flat_map(|(index, found)| {
                        match type_packs.iter().find(|pack| pack.parameter == index) {
                            Some(pack)
                                if matches!(
                                    read.generics[index].kind,
                                    GenericKind::Pack { .. }
                                ) =>
                            {
                                pack.types.iter().cloned().map(Argument::Type).collect()
                            }
                            _ => vec![found.unwrap_or(Argument::Type(Type::Unknown))],
                        }
                    })
                    .collect();
                (arguments, found)
            }
        };
        let ty = if reported {
            Type::Unknown
        } else {
            structure(arguments_of_type)
        };
        // GEN-3: the struct's `requires` holds with its arguments. Not
        // where something else was reported of the construction
        // (ERR-9).
        if let Type::Named {
            arguments: applied, ..
        } = &ty
            && self.results.diagnostics.len() == before
        {
            let at = if list.view().keyed() {
                list.list_at()
            } else {
                Location::new(self.env.file, Span::new(name.span.start, list.span().end))
            };
            if inferring
                && crate::key_types::check_struct_application(
                    self.env.program,
                    &ty,
                    at,
                    self.results.diagnostics,
                )
            {
                self.results
                    .record_inferred_key(self.env.tree().annotation_key(list.owner, list.used));
            }
            let checked_from = self.results.diagnostics.len();
            self.requires_met(at, (module, declaration), applied);
            self.defer_provisional_use(
                (list, at),
                ((module, declaration), applied),
                &arguments,
                checked_from,
            );
        }
        // TST-3: a trace "is stored in no field", bare or inside a
        // value given to one.
        let stored: Vec<Location> = arguments
            .iter()
            .filter(|argument| holds_trace(&argument.value.ty))
            .map(|argument| argument.value.at)
            .collect();
        for at in stored {
            self.trace_escape(at, Takes::Fields);
        }
        let kind = ExprKind::Construct {
            module,
            declaration,
            arguments,
            infer_types: inferring,
            pending,
        };
        // TYPE-9: outside a graph what is made is an ordinary value, so a
        // `Box<atomic<Order>>(...)` is a `Box<Order>`.
        let ty = if self.modes.graph() {
            ty
        } else {
            ordinary_place(self.env.program, &ty).into_owned()
        };
        (kind, ty)
    }
}

/// The value a function call gives the parameter `parameter` of its callee.
fn given_value(arguments: &[hir::Argument], parameter: usize) -> Option<&Expr> {
    arguments
        .iter()
        .find(|argument| argument.parameter == Some(parameter))
        .map(|argument| &argument.value)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::Cell;

    thread_local! {
        pub(crate) static PHASE_PROBES: Cell<usize> = const { Cell::new(0) };
        pub(crate) static PHASE_ROOTS: Cell<usize> = const { Cell::new(0) };
        pub(crate) static ANONYMOUS_READS: Cell<usize> = const { Cell::new(0) };
    }

    use crate::body::tests::{check_with_phase_count, check_with_read_counts};

    /// FN-4: phase probes can cross a computed spread without probing
    /// the same three calls again during the selected call's reading.
    #[test]
    fn phased_pairs_share_reads_around_a_pack_comprehension() {
        let (diagnostics, roots, probes) = check_with_phase_count(
            "fn compose<...Inputs>(cb: fn(...{Inputs}) -> i64, value: i64) -> i64 {
                return value + scale(scale(scale(cb(...{for key in arg_keys(Inputs): 7}))))
            }\n",
        );
        assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
        // The computed spread is read in two analysis passes. Each
        // has its own memo, with one probe per written pair call.
        assert_eq!((roots, probes), (2, 6));
    }

    /// FN-4: the same inner pair does not need another phase read when
    /// it does not read the parameter whose category changed.
    #[test]
    fn phased_pairs_share_reads_across_an_unused_formal_category_change() {
        let (diagnostics, roots, probes) = check_with_phase_count(
            "const fn quote(price: const fn(i64) -> i64, quantity: i64) -> i64 => price(quantity)
             fn quote(price: fn(i64) -> i64, quantity: i64) -> i64 => price(quantity)
             const fn surcharge(cost: const fn(i64) -> i64, units: i64) -> i64 => cost(units) * 2
             fn surcharge(cost: fn(i64) -> i64, units: i64) -> i64 => cost(units) * 3
             fn receipt(rate: i64) -> i64 =>
                 quote(fn(quantity) => quantity + surcharge(fn(fee) => fee + rate, 2), 2)",
        );
        assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
        assert_eq!((roots, probes), (1, 2));
    }

    /// FN-4: an inner pair that reads the enclosing formal must see its
    /// actual category in the committed read.
    #[test]
    fn phased_pairs_read_a_changed_formal_when_it_is_used() {
        let (diagnostics, roots, probes) = check_with_phase_count(
            "const fn quote(price: const fn(i64) -> i64, quantity: i64) -> i64 => price(quantity)
             fn quote(price: fn(i64) -> i64, quantity: i64) -> i64 => price(quantity)
             const fn surcharge(cost: const fn(i64) -> i64, units: i64) -> i64 => cost(units) * 2
             fn surcharge(cost: fn(i64) -> i64, units: i64) -> i64 => cost(units) * 3
             fn receipt(rate: i64) -> i64 =>
                 quote(fn(quantity) => rate + surcharge(fn(fee) => fee + quantity, 2), 2)",
        );
        assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
        assert_eq!((roots, probes), (1, 3));
    }

    /// FN-4 and TST-5: an eval inside a pair's argument retains its
    /// ordinary type diagnostic when the same phase probe is reused.
    #[test]
    fn phased_pairs_share_reads_around_an_eval_operand() {
        let (diagnostics, roots, probes) = check_with_phase_count(
            "fn probe(value: i64) -> i64 => value
            fn configured(const bias: i64, value: i64) -> i64 => bias + value
            test nested {
                eval configured(bias: scale(scale(scale(eval probe(value: [1])))), value: [1])
            }\n",
        );
        assert_eq!(diagnostics.as_slice().len(), 1, "{diagnostics:?}");
        assert_eq!(
            diagnostics.as_slice()[0].code,
            hgl_diagnostics::Code::Catalogued(crate::codes::TYPE_MISMATCH),
        );
        assert_eq!((roots, probes), (1, 3));
    }

    /// FN-4: deeply nested anonymous callbacks given to pairs are probed
    /// and read a bounded number of times per level at depths 16 and 32,
    /// including temporal calls, connection captures, pure callbacks,
    /// mixed forms, and scalar-wrapped temporal callbacks.
    #[test]
    fn nested_pair_callbacks_keep_bounded_reads_at_depth_16_and_32() {
        let pair_header = concat!(
            "const fn ap(f: const fn(i64) -> i64, x: i64) -> i64 => f(x) * 2\n",
            "fn ap(f: fn(i64) -> i64, x: i64) -> i64 => f(x) * 3\n",
            "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
        );
        for depth in [16usize, 32] {
            let later = (0..depth).fold("1".to_string(), |acc, i| {
                format!("ap(fn(n{i}) => later(n{i}) + {acc}, 1)")
            });
            let capture = (0..depth).fold("1".to_string(), |acc, i| {
                format!("ap(fn(n{i}) => n{i} + tick + {acc}, 1)")
            });
            let pure = (0..depth).fold("1".to_string(), |acc, i| {
                format!("ap(fn(n{i}) => n{i} + {acc}, 1)")
            });
            let mixed = (0..depth).fold("1".to_string(), |acc, i| match i % 3 {
                0 => format!("ap(fn(n{i}) => later(n{i}) + {acc}, 1)"),
                1 => format!("ap(fn(n{i}) => n{i} + tick + {acc}, 1)"),
                _ => format!("ap(fn(n{i}) => n{i} + {acc}, 1)"),
            });
            for (name, expr) in [
                ("later", later),
                ("capture", capture),
                ("pure", pure),
                ("mixed", mixed),
            ] {
                let body = format!("{pair_header}fn g(tick: i64) -> i64 => tick + {expr}\n");
                let (diagnostics, roots, probes, reads) = check_with_read_counts(&body);
                assert!(
                    diagnostics.as_slice().is_empty(),
                    "{name} d={depth}: {diagnostics:?}"
                );
                assert_eq!(roots, 1, "{name} d={depth}");
                assert_eq!(probes, depth, "{name} d={depth}: probes={probes}");
                assert_eq!(reads, 2 * depth, "{name} d={depth}: reads={reads}");
            }

            let wrapped = (1..depth).fold("ap(fn(n0) => later(n0), 1)".to_string(), |acc, i| {
                format!("ap(fn(n{i}) => n{i} + 1, {acc})")
            });
            let body = format!("{pair_header}fn g(tick: i64) -> i64 => tick + {wrapped}\n");
            let (diagnostics, roots, probes, reads) = check_with_read_counts(&body);
            assert!(
                diagnostics.as_slice().is_empty(),
                "wrapped d={depth}: {diagnostics:?}"
            );
            assert_eq!(roots, 1, "wrapped d={depth}");
            assert_eq!(probes, depth, "wrapped d={depth}: probes={probes}");
            assert_eq!(reads, 2 * depth, "wrapped d={depth}: reads={reads}");
        }
    }

    /// FN-4 and FN-14: nested pair callbacks across distinct lexical
    /// environments (chained outer formals, all outer formals captured at
    /// the leaf, top-down capture cascades, unread `let`/`var` bindings
    /// from formals, runtime `if`/`switch` branches, and nullable guards)
    /// keep bounded probe and body-read counts at depths 16 and 32.
    #[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
    #[test]
    fn nested_pair_callbacks_across_lexical_environments_keep_bounded_reads() {
        let pair_header = concat!(
            "const fn ap(f: const fn(i64) -> i64, x: i64) -> i64 => f(x) * 2\n",
            "fn ap(f: fn(i64) -> i64, x: i64) -> i64 => f(x) * 3\n",
            "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
        );
        let null_header = concat!(
            "const fn ap(f: const fn(i64?) -> i64, x: i64?) -> i64 => f(x) * 2\n",
            "fn ap(f: fn(i64?) -> i64, x: i64?) -> i64 => f(x) * 3\n",
            "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
        );
        for depth in [16usize, 32] {
            let formal_chain =
                (1..depth).fold("ap(fn(n0) => later(n0) + n1, 1)".to_string(), |acc, i| {
                    if i == depth - 1 {
                        format!("ap(fn(n{i}) => {acc}, 1)")
                    } else {
                        format!("ap(fn(n{i}) => n{} + {acc}, 1)", i + 1)
                    }
                });
            let sum_all = (0..depth)
                .map(|i| format!("n{i}"))
                .collect::<Vec<_>>()
                .join(" + ");
            let all_at_leaf = (1..depth).fold(
                format!("ap(fn(n0) => {sum_all} + later(n0), 1)"),
                |acc, i| format!("ap(fn(n{i}) => {acc}, 1)"),
            );
            let top_down_inner = (1..depth - 1)
                .fold(format!("ap(fn(n0) => {sum_all}, 1)"), |acc, i| {
                    format!("ap(fn(n{i}) => {acc}, 1)")
                });
            let top_down = format!("ap(fn(n{}) => {top_down_inner} + tick, 1)", depth - 1);
            let let_unused = (0..depth).fold("1".to_string(), |acc, i| {
                format!("ap(fn(n{i}) => {{ let v{i} = n{i} + 1\n later(v{i}) + {acc} }}, 1)")
            });
            let var_unused = (0..depth).fold("1".to_string(), |acc, i| {
                format!("ap(fn(n{i}) => {{ var v{i} = n{i} + 1\n later(v{i}) + {acc} }}, 1)")
            });
            let if_branch = (0..depth).fold("1".to_string(), |acc, i| {
                format!("ap(fn(n{i}) => if n{i} > 0 {{ later(n{i}) + {acc} }} else {{ 0 }}, 1)")
            });
            let switch_branch = (0..depth).fold("1".to_string(), |acc, i| {
                format!(
                    "ap(fn(n{i}) => {{ switch n{i} {{\n case 0: return 0\n default: return later(n{i}) + {acc}\n }} }}, 1)"
                )
            });
            let nullable_guard = (0..depth).fold("1".to_string(), |acc, i| {
                format!("ap(fn(n{i}) => if n{i} != null {{ later(n{i}) + {acc} }} else {{ 0 }}, 1)")
            });

            for (name, header, expr, max_probes, max_reads) in [
                ("formal_chain", pair_header, formal_chain, depth, 2 * depth),
                ("all_at_leaf", pair_header, all_at_leaf, depth, 2 * depth),
                ("top_down", pair_header, top_down, 2 * depth, 3 * depth),
                ("let_unused", pair_header, let_unused, depth, 2 * depth),
                ("var_unused", pair_header, var_unused, depth, 2 * depth),
                ("if_branch", pair_header, if_branch, depth, 2 * depth),
                (
                    "switch_branch",
                    pair_header,
                    switch_branch,
                    depth,
                    2 * depth,
                ),
                (
                    "nullable_guard",
                    null_header,
                    nullable_guard,
                    depth,
                    2 * depth,
                ),
            ] {
                let body = format!("{header}fn g(tick: i64) -> i64 => tick + {expr}\n");
                let (diagnostics, roots, probes, reads) = check_with_read_counts(&body);
                assert!(
                    diagnostics.as_slice().is_empty(),
                    "{name} d={depth}: {diagnostics:?}"
                );
                assert_eq!(roots, 1, "{name} d={depth}");
                assert!(
                    probes <= max_probes,
                    "{name} d={depth}: probes={probes} > {max_probes}"
                );
                assert!(
                    reads <= max_reads,
                    "{name} d={depth}: reads={reads} > {max_reads}"
                );
            }
        }
    }

    /// FN-4 and FN-17: generic pair and non-pair callbacks with inferred
    /// parameter or result types keep bounded reads at depths 16 and 32.
    #[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
    #[test]
    fn nested_generic_callbacks_keep_bounded_reads() {
        let pair_r = concat!(
            "const fn ap<R>(f: const fn(i64) -> R, x: i64) -> R => f(x)\n",
            "fn ap<R>(f: fn(i64) -> R, x: i64) -> R => f(x)\n",
            "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
        );
        let pair_t = concat!(
            "const fn ap<T>(f: const fn(T) -> T, x: T) -> T => f(x)\n",
            "fn ap<T>(f: fn(T) -> T, x: T) -> T => f(x)\n",
            "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
        );
        let pair_tr = concat!(
            "const fn ap<T,R>(f: const fn(T) -> R, x: T) -> R => f(x)\n",
            "fn ap<T,R>(f: fn(T) -> R, x: T) -> R => f(x)\n",
            "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
        );
        let nonpair_r = concat!(
            "fn ap<R>(f: fn(i64) -> R, x: i64) -> R => f(x)\n",
            "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
        );
        for depth in [16usize, 32] {
            let later = (0..depth).fold("1".to_string(), |acc, i| {
                format!("ap(fn(n{i}) => later(n{i}) + {acc}, 1)")
            });
            let pure = (0..depth).fold("1".to_string(), |acc, i| {
                format!("ap(fn(n{i}) => n{i} + {acc}, 1)")
            });
            let blocked = (0..depth).fold("1".to_string(), |inner, i| {
                format!("ap(fn(n{i}) => later(n{i}) + {inner}, {{ 1 }})")
            });
            let blocked_first = (0..depth).fold("1".to_string(), |inner, i| {
                format!("ap(x: {{ 1 }}, f: fn(n{i}) => n{i} + {inner})")
            });
            for (name, header, expr, max_probes, max_reads) in [
                ("pair_r", pair_r, &later, depth, 2 * depth),
                ("pair_t", pair_t, &later, depth, 2 * depth),
                ("pure_pair_r", pair_r, &pure, depth, 3 * depth),
                ("pure_pair_t", pair_t, &pure, depth, 3 * depth),
                ("nonpair_r", nonpair_r, &later, 0, depth),
                ("later_block", pair_tr, &blocked, depth, 2 * depth),
                ("earlier_block", pair_tr, &blocked_first, depth, 3 * depth),
            ] {
                let body = format!("{header}fn g(tick: i64) -> i64 => tick + {expr}\n");
                let (diagnostics, _, probes, reads) = check_with_read_counts(&body);
                assert!(
                    diagnostics.as_slice().is_empty(),
                    "{name} d={depth}: {diagnostics:?}"
                );
                assert!(
                    probes <= max_probes,
                    "{name} d={depth}: probes={probes} > {max_probes}"
                );
                assert!(
                    reads <= max_reads,
                    "{name} d={depth}: reads={reads} > {max_reads}"
                );
            }
        }
    }

    /// FN-17, EXPR-5 (#821, #1039): an anonymous function given to an
    /// operator is read under the call's template and again where the
    /// call is committed. Its reading is kept by node, template and the
    /// state it is read in, so each body nested that way is read once,
    /// however deep: the work is linear in the nesting, not doubled at
    /// each level. The same holds through a plain generic function. A
    /// callback with no result is read at most twice for each level: to
    /// learn that it has none, and then as a function with none.
    #[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
    #[test]
    fn nested_operator_callbacks_read_each_body_once() {
        let operator = concat!(
            "operator visit<R>(f: fn(i64) -> R, a: i64) -> R\n",
            "impl fn visit<R>(f: fn(i64) -> R, a: i64) -> R => f(a)\n",
        );
        let function = "fn visit<R>(f: fn(i64) -> R, a: i64) -> R => f(a)\n";
        let nested = |depth: usize, leaf: &str| {
            (1..=depth).rev().fold(leaf.to_string(), |inner, level| {
                let input = if level == 1 {
                    "count".to_string()
                } else {
                    format!("x{}", level - 1)
                };
                format!("visit(fn(x{level}) => {inner}, {input})")
            })
        };
        for depth in [1usize, 8, 19, 32] {
            for (name, header) in [("operator", operator), ("function", function)] {
                let valued = nested(depth, &format!("x{depth} + 1"));
                let body = format!("{header}fn d(count: i64) -> i64 => {valued}\n");
                let (diagnostics, _, _, reads) = check_with_read_counts(&body);
                assert!(
                    diagnostics.as_slice().is_empty(),
                    "{name} d={depth}: {diagnostics:?}"
                );
                assert_eq!(reads, depth, "{name} d={depth}");

                let resultless = nested(depth, &format!("record(x{depth})"));
                let body = format!(
                    "{header}fn record(value: i64) {{}}\nfn d(count: i64) {{ {resultless} }}\n"
                );
                let (diagnostics, _, _, reads) = check_with_read_counts(&body);
                assert!(
                    diagnostics.as_slice().is_empty(),
                    "{name} none d={depth}: {diagnostics:?}"
                );
                assert!(reads <= 2 * depth, "{name} none d={depth}: reads={reads}");
            }
        }
    }

    /// FN-4: a non-callback block operand that discards a temporal pair call
    /// and yields an ordinary tail value still selects the outer value overload.
    #[test]
    fn pair_operand_block_discarding_temporal_pair_stays_value() {
        let (diagnostics, _, _, _) = check_with_read_counts(concat!(
            "fn later(n: i64) -> i64 { when { return n + 10 } }\n",
            "const fn tag(x: i64) -> i64 => x + 10\n",
            "fn tag(x: i64) -> str => \"temporal\"\n",
            "const fn ap(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "fn ap(f: fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "fn g(tick: i64) -> i64 {\n",
            "    let value: i64 = tag({ let unused = ap(fn(n) => later(n), 1)\n 5 })\n",
            "    return tick + value\n",
            "}\n",
        ));
        assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
    }

    /// FN-4 and FN-17: probing an outer pair callback that enters a value
    /// callback calling an inner pair with a captured connection preserves the
    /// connection capture so the outer pair selects its temporal overload.
    #[test]
    fn value_callback_pair_preserves_captured_connection() {
        let (diagnostics, _, _, _) = check_with_read_counts(concat!(
            "const fn doubled(x: i64) -> i64 => x * 2\n",
            "fn doubled(x: i64) -> i64 => x * 3\n",
            "const fn gdoubled<T>(x: T) -> T => x\n",
            "fn gdoubled<T>(x: T) -> T => x\n",
            "const fn pair_const_cb(f: const fn(i64) -> i64, x: i64) -> i64 => f(x) * 2\n",
            "fn pair_const_cb(f: const fn(i64) -> i64, x: i64) -> i64 => f(x) * 3\n",
            "const fn apply_value(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "const fn choose(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
            "fn choose(f: fn(i64) -> i64, x: i64) -> str => \"temporal\"\n",
            "fn g(tick: i64) -> str {\n",
            "    let a: str = choose(fn(n) => apply_value(fn(k) => doubled(tick), n), 1)\n",
            "    let b: str = choose(fn(n) => apply_value(fn(k) => gdoubled(tick), n), 1)\n",
            "    let c: str = choose(fn(n) => pair_const_cb(fn(k) => tick, n), 1)\n",
            "    return a\n",
            "}\n",
        ));
        assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
    }

    /// FN-4: a lexical local whose type changes between an outer callback's
    /// probe and committed read still invalidates the inner pair's memo.
    #[test]
    fn phased_pairs_invalidate_when_lexical_local_type_changes() {
        let (diagnostics, roots, probes) = check_with_phase_count(
            "const fn pick(value: i64) -> i64 => value
             fn pick(value: i64) -> str => \"s\"
             const fn quote(price: const fn(i64) -> i64, quantity: i64) -> i64 => price(quantity)
             fn quote(price: fn(i64) -> i64, quantity: i64) -> i64 => price(quantity)
             const fn accept(x: i64) -> i64 => x
             fn accept(x: str) -> i64 => 1
             fn receipt(rate: i64) -> i64 =>
                 quote(fn(quantity) => { let v = pick(quantity)\n rate + accept(v) }, 2)",
        );
        assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
        // `pick(quantity)` and `accept(v)` each re-probe once when `quantity`
        // flips from `Value` (probe) to `Connection` (commit, changing `v: i64 -> str`).
        assert_eq!((roots, probes), (1, 5));
    }
}
