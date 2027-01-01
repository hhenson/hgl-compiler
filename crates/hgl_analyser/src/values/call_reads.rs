//! A call as an expression reads it (layer 12): the form or the function
//! its callee names, a name bound to several declarations, and which of a
//! pair of functions, one of values and one of connections, a call takes
//! (FN-4). Part of the typing pass ([`super`]). [`super::calls`] reads the
//! call of the function so chosen, below the expressions given to it.

use super::operands::has_ordered_block;
use crate::body::TokenSite;
use crate::values::SourceUse;
use crate::values::operands::SourceOperands;
use crate::values::written::OperandUses;
use std::cell::OnceCell;
use std::collections::HashMap;

use hgl_diagnostics::{Category, Location};

use super::calls::{function_pair, unread_call_kind};
use super::expressions::ExpressionFit;
use super::fit::{named_place, no_context, removes, whole};
use super::lifting::{join_categories, preferred_call_role};
use super::pack_entries::spread_operands;
use super::read_state::{PairEvaluation, PairPhases, PairScope, ValueUse};
use super::references::RefRead;
use super::slots::{Slot, Takes, takes_any_size};
use super::unification::infer_from_place;
use super::{Fact, Read, Typer};
use crate::declared::{names_parameter, substitute_within};
use crate::hir::{self, Callee, EndpointOperation, ExprKind, Form, Local, LocalId, ValueCategory};
use crate::program::{Binding, DeclarationKind, InterfaceKind, OperatorRef, Role};
use crate::types::{
    CallArguments, Detail, FunctionType, GenericKind, NamedKind, Parameter, Signature, Type,
};
use crate::{codes, error, local_error};

/// Maximum cached scope variants per pair call site.
const PAIR_SCOPE_CACHE_LIMIT: usize = 16;

impl PairPhases {
    fn at(list: &SourceUse) -> Self {
        let call = list.clone();
        #[cfg(test)]
        super::calls::tests::PHASE_ROOTS.with(|count| count.set(count.get() + 1));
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
            compile_time: typer.modes.compile_time(),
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
            self.compile_time == other.compile_time
                && self.testing == other.testing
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
            lifted_call: typer.modes.lifted_call(),
            range_bindings: typer.flow.unrolled_range_bindings().to_vec(),
            generic_bindings: typer.flow.bound().to_vec(),
            pass_bindings: typer.flow.field_passes().to_vec(),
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
            && self.lifted_call == typer.modes.lifted_call()
            && self.range_bindings == typer.flow.unrolled_range_bindings()
            && self.generic_bindings == typer.flow.bound()
            && self.pass_bindings == typer.flow.field_passes()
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
        | Fact::ChildAdmitted(_)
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

    /// A call, as the form or the function its callee names.
    fn call_read(
        &mut self,
        node: &SourceUse,
        expected: Option<&Type>,
        used: bool,
        fit: ExpressionFit,
    ) -> (ExprKind, Type) {
        let (Some(callee), Some(list)) = (
            node.written_callable(),
            node.list_site().map(|_| node.clone()),
        ) else {
            return (ExprKind::Unread, Type::Unknown);
        };
        // EXPR-1: grouping preserves the callee's declaration or language form.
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
        if direct.is_name()
            && !direct.qualified()
            && let Some(name) = direct.name()
            && let Some(form) = self.result_form(
                &name,
                self.env.program.operand_use(node.owner, node.used),
                expected,
                fit,
            )
        {
            return form;
        }
        let found = direct
            .is_name()
            .then(|| direct.name())
            .flatten()
            .and_then(|name| self.named_declarations(&direct).map(|found| (name, found)));
        let Some((name, (module, declarations))) = found else {
            // TIME-9: "The operations on an endpoint are intrinsics of
            // the language". Nothing declares one, so its name is bound
            // to nothing; it is read in a node's hooks.
            if direct.is_name()
                && let Some(name) = direct.name()
                && self.binding(&direct).is_none()
                && let Some(operation) = self.hook_operation(name.text.as_ref())
            {
                return self.endpoint(operation, &name, &list);
            }
            // TIME-9: "`scheduled()` is the handler selector for a wake by
            // the node's scheduler or alarm". Core declares no function
            // of the name: where no hook stands it is judged as the
            // selector it is.
            if direct.is_name()
                && let Some(name) = direct.name()
                && self.binding(&direct).is_none()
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
            // TYPE-14, EXPR-9: calling supplies no value type to a literal.
            let called = self.read_source(&callee, None);
            // FN-7: "inference does not create a general callable value
            // type". A known value type, including `any`, cannot be called.
            // An unknown type can come from a failed or deferred read.
            if !called.ty.is_unresolved() {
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
    /// tuple is the read `x[k]`. GEN-19f: core's `slice` of a tuple, or of a
    /// fixed-size list where one is expected, is typed as `x[a:b:c]` is.
    pub(super) fn written_call(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        found: (usize, &[usize]),
        expected: Option<&Type>,
        generics: Option<&CallArguments>,
    ) -> (ExprKind, Type) {
        let call = self.env.program.operand_use(list.owner, list.used);
        if let Some(read) = self.constant_member_read(call, name, found, generics, expected) {
            return read;
        }
        if let Some(read) = self.written_index_read(call, name, found, generics) {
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
        found: (usize, &[usize]),
        expected: Option<&Type>,
        generics: Option<&CallArguments>,
    ) -> (ExprKind, Type) {
        let call = self.env.program.operand_use(list.owner, list.used);
        if let Some(read) = self.written_slice_read(call, name, found, expected, generics) {
            return read;
        }
        self.with_witness_limit(list.at(), |typer| {
            typer.read_named_call(name, list, found, expected, generics)
        })
        .unwrap_or((ExprKind::Unread, Type::Unknown))
    }

    fn read_named_call(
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
                    self.pair_operands(name, list, (module, value, temporal), expected, generics);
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
            let given = match expected.map(named_place) {
                Some(Type::Named {
                    module: expected_module,
                    declaration: expected_declaration,
                    arguments,
                    widths,
                    ..
                }) if (*expected_module, *expected_declaration) == (module, declaration) => {
                    Some((arguments.clone(), widths.clone()))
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
            widths: None,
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
            && matches!(value.ty, Type::Unknown | Type::Hole)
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
            defaulted: Vec::new(),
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
        (module, value, temporal): (usize, usize, usize),
        expected: Option<&Type>,
        generics: Option<&CallArguments>,
    ) -> (ValueCategory, bool) {
        // GEN-2b: the place says the type of an operand only through a
        // result that names a generic parameter.
        let expected = expected.filter(|ty| {
            let details = &self.env.program.modules[module].details;
            !no_context(ty)
                && [value, temporal].into_iter().any(|declaration| {
                    matches!(details.get(declaration), Some(Detail::Callable(signature))
                        if signature.result.as_ref().is_some_and(names_parameter))
                })
        });
        let cache = self
            .selection
            .pair_phases
            .as_ref()
            .filter(|phases| phases.contains_call(list));
        if let Some(phases) = cache
            && let Some(entries) = phases.categories.get(&list.site())
            && let Some((_, _, (category, all_fn_args_probed))) =
                entries.iter().find(|(scope, place, (category, _))| {
                    place.as_ref() == expected
                        && scope.matches(self, phases, list, *category, false)
                })
        {
            return (*category, *all_fn_args_probed);
        }
        #[cfg(test)]
        super::calls::tests::PHASE_PROBES.with(|count| count.set(count.get() + 1));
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
                // A pair inside the operand takes its temporal definition
                // where nothing yet says its type, so a connection with no
                // type is asked of its place too.
                if category != ValueCategory::Value && !whole(&read.ty) {
                    let pair = (module, value, temporal);
                    let said = (expected, generics);
                    match self.placed_pair_category(name, list, &node, pair, said) {
                        ValueCategory::Unsettled => {}
                        placed => category = placed,
                    }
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
                entries.push((scope, expected.cloned(), (category, all_fn_args_probed)));
            } else if let Some(last) = entries.last_mut() {
                *last = (scope, expected.cloned(), (category, all_fn_args_probed));
            }
        }
        (category, all_fn_args_probed)
    }

    /// FN-4, GEN-5: the category of an operand that has no type of its own,
    /// such as a call whose candidates differ only in their results. It is
    /// read as the parameter it is given to in each definition, the value
    /// definition's first: an all-scalar call takes that one. A written
    /// generic, then the type `expected` of the call, says what a generic
    /// parameter there is (GEN-2b).
    fn placed_pair_category(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        node: &SourceUse,
        (module, value, temporal): (usize, usize, usize),
        (expected, generics): (Option<&Type>, Option<&CallArguments>),
    ) -> ValueCategory {
        let details = &self.env.program.modules[module].details;
        for declaration in [value, temporal] {
            let Some(Detail::Callable(signature)) = details.get(declaration) else {
                continue;
            };
            let Some(parameter) = self
                .pair_arguments(name, list, signature)
                .into_iter()
                .find_map(|(given, parameter)| (given.site() == node.site()).then_some(parameter))
                .filter(|parameter| parameter.type_pack(&signature.generics).is_none())
            else {
                continue;
            };
            let mark = self.mark();
            // GEN-8: a written generic can fix the operand's place, including
            // the element type of a homogeneous pack.
            let mut ty = parameter.ty.clone();
            if names_parameter(&ty) && (generics.is_some() || expected.is_some()) {
                let mut said = generics
                    .and_then(|_| self.explicit_generics(name, signature, list, generics))
                    .map_or_else(
                        || vec![None; signature.generics.len()],
                        |written| written.fixed,
                    );
                // GEN-2b: what the call writes, then what its place expects.
                if let (Some(result), Some(expected)) = (&signature.result, expected) {
                    infer_from_place(result, expected, false, &signature.generics, &mut said);
                }
                let bindings: Vec<_> = signature
                    .generics
                    .iter()
                    .zip(&said)
                    .filter_map(|(parameter, value)| Some((parameter.at, value.as_ref()?)))
                    .collect();
                ty = substitute_within(&ty, &bindings);
            }
            if !whole(&ty) || names_parameter(&ty) {
                self.take_back(mark, false);
                continue;
            }
            if !self.may_reread() {
                self.take_back(mark, false);
                break;
            }
            let read = self.read_source(node, Some(&ty));
            let category = self.category(&read);
            if self.take_back(mark, false) && category != ValueCategory::Unsettled {
                return category;
            }
        }
        ValueCategory::Unsettled
    }

    /// The written arguments of one definition of a pair, each with the
    /// parameter that takes it (FN-4, FN-8).
    fn pair_arguments(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        signature: &'a Signature,
    ) -> Vec<(SourceUse, &'a Parameter)> {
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
                Some((argument.value, parameter))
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
            arguments.filter_map(|(node, parameter)| match &parameter.ty {
                Type::Function(template) if parameter.pack.is_none() => {
                    Some((node, template.as_ref()))
                }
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
}
