//! Ordinary const parameters read by a compile-time check (FN-1, FMT-3).
//!
//! A const parameter can also be read at run time. Only a check that
//! needs its value during analysis adds its slot to the instance inputs.

use crate::instance::InstanceReads;
use crate::instance::{DefaultInputs, InstanceDefaults};
use crate::known_constants::KnownBindings;
use crate::layout_queries::LayoutChecks;
use crate::program_tables::{
    ChangingSlots, ConstInputFault, Demand, Demands, InstanceSlot, ReadInputs, SelectedDemand,
    StoreRoute,
};
use crate::store_keys::StoreKeys;
use crate::values::CallPackInputs;
use crate::values::OperatorDefaultReads;
use crate::values::SelectingTerms;
use easy_ext::ext;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::rc::Rc;

use crate::body::{OwnerId, TermKey};
use hgl_diagnostics::{Diagnostics, Location};
use petgraph::algo::kosaraju_scc;
use petgraph::graph::DiGraph;

use crate::formatting;
use crate::hir::{
    Answer, Argument, Callee, Expr, ExprKind, Form, LocalId, PackInput, PackKey, Stmt, Value,
    ValueCategory,
};
pub use crate::instance_set::ConstInput;
use crate::known_constants::{
    Declaration, INPUT_BUDGET, INPUT_DEPTH, Reader, immediate_value, key_value, known_store_key_in,
};
use crate::{
    Argument as GenericArgument, Binding, Detail, Phase, Program, Role, Scalar, Signature, Type,
};

type Slot = (Declaration, usize);

/// TIME-12: marks a proof in a source instance's encoded const value.
pub(crate) const FIXED_STORE: &str = "fixed-store:";

/// Const-slot dependency edges in a declaration or type-instance call graph.
type StoreUses<N> = HashMap<(N, usize), Vec<((N, usize), Demand)>>;

/// A slot followed into an instance: its key, the index of the slot whose
/// instance made the call, and the instance's declaration.
type FollowedSlot = (InstanceSlot, Option<usize>, Declaration);

/// What a `map` hands on to its named callback at compile time (MAP-2).
pub(crate) struct MappedInputs<'e> {
    /// Where the callback is named.
    pub at: Location,
    /// The callback.
    pub callee: &'e Callee,
    /// The constants the call gives it, in its own parameter slots.
    pub arguments: Vec<Argument>,
    /// The const inputs those make.
    pub constants: ReadInputs,
}

/// Read a string for a source check without requiring the target to know it.
pub(crate) fn known_store_key(program: &Program, expression: &Expr) -> Option<String> {
    known_store_key_in(program, None, expression)
}

/// What later stages read of a call's compile-time inputs.
#[ext(ConstInputs)]
impl Program {
    /// The text of a `str` that is a compile-time constant, such as the
    /// `path` of a service (SVC-3 item 2). `None` where it is not known,
    /// as where it names a generic parameter.
    pub fn constant_text(&self, expression: &Expr) -> Option<String> {
        let mut reader = Reader::new(self);
        match reader.read(expression, INPUT_DEPTH, &[]).ok()?.kind {
            ExprKind::Literal(Value::Str(text)) => Some(text),
            _ => None,
        }
    }

    /// EXPR-16: resolve a range bound from its checked expression and known
    /// immutable locals using the same bounded constant reader as analysis.
    pub fn range_bound(&self, bound: &Expr, locals: &[(LocalId, Rc<Expr>)]) -> Option<i64> {
        match immediate_value(self, bound, &[], locals).ok()?.kind {
            ExprKind::Literal(Value::Int(value)) => Some(value),
            _ => None,
        }
    }

    /// EXPR-9: compare known set members and dictionary keys using the
    /// same normalized identity as a constant dictionary lookup.
    pub fn collection_key(&self, expr: &Expr, locals: &[(LocalId, Rc<Expr>)]) -> Option<String> {
        let value = immediate_value(self, expr, &[], locals).ok()?;
        let mut key = String::new();
        key_value(&value, &mut key).ok()?;
        Some(key)
    }

    /// CTRL-1, UNIT-13: the value of an ordinary expression that analysis
    /// works out, with the immutable `locals` known beside it: a literal,
    /// or a tuple, a list, a dictionary or a struct of them. `None` where
    /// it is known only when the graph is built, or past the reader's budget.
    pub fn known_value(&self, value: &Expr, locals: &[(LocalId, Rc<Expr>)]) -> Option<Expr> {
        immediate_value(self, value, &[], locals).ok()
    }

    /// The const inputs a resolved call must have to check its instance.
    /// The ordinary defaults come from the selected declaration or its operator.
    pub fn call_const_inputs(
        &self,
        callee: &Callee,
        arguments: &[Argument],
    ) -> Result<Vec<ConstInput>, ConstInputFault> {
        let known = self.read_const_inputs(callee, Some(arguments), false);
        if let Some(limit) = known.limit {
            return Err(limit);
        }
        let demands = callee
            .declaration()
            .and_then(|declaration| self.const_demands.get(&declaration));
        if demands.is_some_and(|demands| {
            demands.iter().any(|(&slot, &demand)| {
                demand == Demand::Always && !known.values.iter().any(|input| input.slot == slot)
            })
        }) {
            return Err(ConstInputFault::Unread);
        }
        // A deferred call only needs the conditional value where its
        // selected candidate reads it. That candidate checks its own inputs.
        Ok(known.values)
    }
}

/// The compile-time inputs a call needs, read once each.
#[ext(ConstInputReads)]
impl Program {
    /// UNIT-10: ask the resolver for the local at an exact HIR use.
    pub(crate) fn local_binding(&self, owner: OwnerId, at: Location) -> Option<&Location> {
        self.local_at(self.body_tree.owner(owner), at)
    }

    /// Analysis can check the known inputs even when another input remains
    /// unread. Lowering requires the complete set through `call_const_inputs`.
    pub(crate) fn known_const_inputs(&self, callee: &Callee, arguments: &[Argument]) -> ReadInputs {
        self.read_const_inputs(callee, Some(arguments), true)
    }

    /// The callee `expression` calls, or gives as an argument, and the known
    /// const inputs of the instance that makes. A function given has its
    /// configuration's defaults, which no function type supplies (FN-17,
    /// FN-18); its other inputs are the calls' to give.
    pub(crate) fn made_const_inputs<'e>(
        &self,
        expression: &'e Expr,
    ) -> Option<(&'e Callee, ReadInputs)> {
        match &expression.kind {
            ExprKind::Call {
                callee, arguments, ..
            } => Some((callee, self.known_const_inputs(callee, arguments))),
            ExprKind::StaticCallable(callee) => {
                Some((callee, self.read_const_inputs(callee, None, true)))
            }
            _ => None,
        }
    }

    /// The instance of its callback that a `map` hands constants on to, where
    /// `expression` is one and a check reads some of them (FN-1, MAP-2). The
    /// reference itself, visited apart, makes the instance given none.
    pub(crate) fn mapped_const_inputs<'e>(&self, expression: &'e Expr) -> Option<MappedInputs<'e>> {
        let (callback, callee, arguments) = mapped_constants(self, expression)?;
        let constants = self.known_const_inputs(callee, &arguments);
        (!constants.values.is_empty() || constants.limit.is_some() || constants.outgrown).then_some(
            MappedInputs {
                at: callback.at,
                callee,
                arguments,
                constants,
            },
        )
    }

    /// [`Self::made_const_inputs`] of `expression`, then its
    /// [`Self::mapped_const_inputs`], each with its place.
    pub(crate) fn all_made_const_inputs<'e>(
        &self,
        expression: &'e Expr,
    ) -> Vec<(Location, &'e Callee, ReadInputs)> {
        let own = self
            .made_const_inputs(expression)
            .map(|(callee, constants)| (expression.at, callee, constants));
        let mapped = self
            .mapped_const_inputs(expression)
            .map(|made| (made.at, made.callee, made.constants));
        own.into_iter().chain(mapped).collect()
    }

    pub(crate) fn read_const_inputs(
        &self,
        callee: &Callee,
        given: Option<&[Argument]>,
        check_store: bool,
    ) -> ReadInputs {
        let arguments = given.unwrap_or_default();
        use ConstInputFault::{ReaderLimit, TextLimit, Unread};

        let Some((module, declaration)) = callee.declaration() else {
            return ReadInputs::default();
        };
        let Some(demand) = self.const_demands.get(&(module, declaration)) else {
            return ReadInputs::default();
        };
        let owner = &self.modules[module];
        let Some(Detail::Callable(signature)) = owner.details.get(declaration) else {
            return ReadInputs::default();
        };
        let mut reader = Reader::new(self);
        let mut known = ReadInputs::default();
        // FN-19: the entries a call gives a pack decide which calls a
        // forwarding body makes, and so which of its consts they read.
        let pack_inputs = pack_inputs_of(self, callee, signature, arguments);
        let mut store_route = (check_store
            && (demand.values().any(|d| *d == Demand::StoreKey)
                || self
                    .changing_store_slots
                    .iter()
                    .any(|(owner, _)| *owner == (module, declaration))))
        .then(|| self.store_route(callee, arguments))
        .flatten();
        let mut ordered: Vec<_> = demand
            .iter()
            .filter_map(|(&slot, &demand)| {
                if demand == Demand::StoreKey && !check_store
                    || given.is_none()
                        && !signature
                            .parameters
                            .get(slot)
                            .is_some_and(|parameter| parameter.configuration)
                {
                    return None;
                }
                // CAP-6/TIME-12: conditional discovery can supersede StoreKey
                // in the declaration's demand map. A candidate that does not
                // read this value for formatting must still retain a separate
                // fixed-store proof, using the store reader's staging rules.
                let demand = if demand == Demand::IfSelected
                    && !self.instance_reads_const(callee, pack_inputs.clone(), slot)
                {
                    if !check_store {
                        return None;
                    }
                    if store_route.is_none() {
                        store_route = self.store_route(callee, arguments);
                    }
                    if !store_route
                        .as_ref()
                        .is_some_and(|route| route.fixed.contains(&slot))
                    {
                        return None;
                    }
                    Demand::StoreKey
                } else {
                    demand
                };
                Some((slot, demand))
            })
            .collect();
        // GEN-13: classify recovered store-only inputs before spending the
        // shared budget, so genuine formatting inputs still precede them.
        ordered.sort_by_key(|&(slot, demand)| (std::cmp::Reverse(demand), slot));
        for (slot, demand) in ordered {
            if demand == Demand::StoreKey
                && store_route.as_ref().map_or_else(
                    || {
                        self.changing_store_slots
                            .contains(&((module, declaration), slot))
                    },
                    |route| !route.fixed.contains(&slot),
                )
            {
                continue;
            }
            // CAP-6: a value function call that computes a key belongs to
            // graph construction, even when another check could read it.
            reader.read_string_helpers = demand != Demand::StoreKey;
            let text_before = reader.text_left;
            let input = (|| {
                let parameter = signature.parameters.get(slot).ok_or(Unread)?;
                let given = arguments
                    .iter()
                    .find(|argument| argument.parameter == Some(slot));
                // TIME-12: a key a cycle changes is the run's, on this route.
                // An instance reifies the value as a literal without
                // recording the route that made it, so withhold the fixed
                // proof below even when the value must still be read.
                let runtime_given = given.is_some_and(|given| {
                    self.is_runtime_store_key(given.value.at)
                        && !self.proven_store_input(&given.value)
                });
                let mut generics: Vec<_> = signature
                    .generics
                    .iter()
                    .zip(callee.generics())
                    .map(|(parameter, value)| (parameter.at, value))
                    .collect();
                let value = if let Some(given) = given {
                    if demand == Demand::StoreKey && runtime_given {
                        return Err(Unread);
                    }
                    reader.read_input(&given.value, INPUT_DEPTH, &[])?
                } else if let Some((taken, default)) = {
                    let taken = crate::types::Parameter {
                        ty: self.checked_layout_type(&parameter.ty, &generics),
                        ..parameter.clone()
                    };
                    self.inherited_default(callee, slot, &taken)
                        .map(|default| (taken, default))
                } {
                    let mut in_tests = None;
                    if let Callee::Candidate {
                        operator,
                        operator_generics,
                        operator_type_packs,
                        ..
                    } = callee
                        && let Some(Detail::Callable(public)) =
                            self.modules[operator.0].details.get(operator.1)
                    {
                        let packs = self.operator_default_packs(
                            *operator,
                            operator_generics,
                            operator_type_packs,
                        );
                        let given = DefaultInputs {
                            generics: operator_generics,
                            type_packs: &packs,
                            test_candidates: callee.test_candidates(),
                        };
                        in_tests = self.default_in_tests(default, *operator, given, &taken)?;
                        generics = public
                            .generics
                            .iter()
                            .zip(operator_generics)
                            .map(|(parameter, value)| (parameter.at, value))
                            .collect();
                    }
                    let value = in_tests.as_ref().unwrap_or(&default.value);
                    reader.read_input(value, INPUT_DEPTH, &generics)?
                } else if let Some(default) = owner
                    .defaults
                    .get(declaration)
                    .and_then(|defaults| defaults.get(slot))
                    .and_then(Option::as_ref)
                {
                    let selected;
                    let given = DefaultInputs {
                        generics: callee.generics(),
                        type_packs: callee.type_packs(),
                        test_candidates: callee.test_candidates(),
                    };
                    let taken = crate::Parameter {
                        ty: self.checked_layout_type(&parameter.ty, &generics),
                        ..parameter.clone()
                    };
                    let in_tests =
                        self.default_in_tests(default, (module, declaration), given, &taken)?;
                    let value = if let Some(value) = &in_tests {
                        value
                    } else if demand != Demand::StoreKey
                        && !callee.type_packs().is_empty()
                        && default.needs_pack_specialization()
                    {
                        selected =
                            self.pack_format_default(callee, parameter, &generics, default)?;
                        &selected
                    } else {
                        &default.value
                    };
                    reader.read_input(value, INPUT_DEPTH, &generics)?
                } else if matches!(parameter.ty, Type::Nullable(_)) {
                    Expr {
                        kind: ExprKind::Literal(Value::Null),
                        ty: parameter.ty.clone(),
                        at: parameter.at,
                        category: ValueCategory::Value,
                        widened: false,
                    }
                } else {
                    return Err(Unread);
                };
                let mut key = String::new();
                key_value(&value, &mut key)?;
                // A string already spent its text budget before key framing.
                // Keep a separate bound on composite and scalar key metadata.
                if key.len() > INPUT_BUDGET
                    && !matches!(value.kind, ExprKind::Literal(Value::Str(_)))
                {
                    return Err(ReaderLimit);
                }
                // TIME-12: an input the call's text fixes keeps its proof
                // even where no route proof was needed; one at a location
                // a cycle changes is the run's on this route.
                let store_fixed = !runtime_given
                    && store_route
                        .as_ref()
                        .is_none_or(|route| route.fixed.contains(&slot));
                if store_fixed {
                    // Source instance identity includes the proof, not just the
                    // string: another route may read that string only at runtime.
                    key.insert_str(0, FIXED_STORE);
                }
                Ok(ConstInput {
                    slot,
                    value,
                    key,
                    store_fixed,
                })
            })();
            match input {
                Ok(input) => known.values.push(input),
                Err(fault) => {
                    if demand == Demand::Always
                        && (fault == TextLimit || (fault == ReaderLimit && known.limit.is_none()))
                    {
                        known.limit = Some(fault);
                    }
                    // GEN-13: a text the instance reads that outgrows the
                    // budget ends a walk, a conditional one included once
                    // its instance is known to read it.
                    known.outgrown |= demand != Demand::StoreKey && fault == TextLimit;
                    reader.text_left = text_before;
                }
            }
        }
        known
    }

    /// TST-1: `default`, which `owner` writes, as a call in a test's view
    /// takes it for `parameter`. `None` where it is the same in every view.
    pub(crate) fn default_in_tests(
        &self,
        default: &crate::hir::DefaultExpr,
        owner: (usize, usize),
        given: DefaultInputs<'_>,
        parameter: &crate::Parameter,
    ) -> Result<Option<Expr>, ConstInputFault> {
        if given.tests_view(default).is_none() {
            return Ok(None);
        }
        let mut reports = Diagnostics::new();
        let read =
            self.specialize_parameter_default(default, owner, given, parameter, &mut reports);
        // The omitted-default check reports failures at the call.
        if reports.has_errors() {
            return Err(ConstInputFault::Unread);
        }
        Ok(Some(read.value))
    }

    /// UNIT-8, CTRL-16, FMT-3: the declaration holds a deferred guard.
    /// Select its arm with this call's keys before the bounded input read.
    pub(crate) fn pack_format_default(
        &self,
        callee: &Callee,
        parameter: &crate::Parameter,
        generics: &[(Location, &GenericArgument)],
        default: &crate::hir::DefaultExpr,
    ) -> Result<Expr, ConstInputFault> {
        use ConstInputFault::Unread;

        let packs = callee.type_packs();
        let own: Vec<_> = generics.iter().map(|&(at, _)| at).collect();
        if !crate::values::default_arguments_settled(default, &own, callee.generics(), packs) {
            return Err(Unread);
        }
        let mut reports = Diagnostics::new();
        let selected = self.specialize_parameter_default(
            default,
            callee.declaration().ok_or(Unread)?,
            DefaultInputs {
                generics: callee.generics(),
                type_packs: packs,
                test_candidates: callee.test_candidates(),
            },
            &crate::Parameter {
                ty: self.checked_layout_type(&parameter.ty, generics),
                ..parameter.clone()
            },
            &mut reports,
        );
        // The omitted-default check reports failures at the call.
        if reports.has_errors() {
            return Err(Unread);
        }
        Ok(selected.value)
    }

    /// Follow a possible demand with the instance's types in place and its
    /// ordinary consts still unread. A forwarded value only enters the key
    /// if a selected candidate reads it, or selection remains unresolved.
    /// A call that gives packs is followed with their entries (FN-19), so
    /// the calls its forwarding body makes are the instance's own.
    pub(crate) fn instance_reads_const(
        &self,
        callee: &Callee,
        pack_inputs: Option<Vec<PackInput>>,
        slot: usize,
    ) -> bool {
        let mut pending = VecDeque::from([(callee.clone(), pack_inputs, slot, None)]);
        let mut followed = HashMap::<Declaration, usize>::new();
        let mut seen = HashSet::new();
        // Parent indices record the path that proves a slot is read.
        let mut paths: Vec<FollowedSlot> = Vec::new();
        while let Some((callee, pack_inputs, slot, parent)) = pending.pop_front() {
            let (Callee::Candidate {
                module,
                declaration,
                requirements,
                ..
            }
            | Callee::Function {
                module,
                declaration,
                requirements,
                ..
            }) = &callee
            else {
                self.remember_read(parent, &paths);
                return true;
            };
            let declaration = (*module, *declaration);
            let Some(key) = crate::values::bounded_instance_key(
                declaration,
                callee.generics(),
                callee.type_packs(),
                requirements,
            ) else {
                // The instance walk will report its own limit.
                self.remember_read(parent, &paths);
                return true;
            };
            let key = match &pack_inputs {
                Some(entries) => format!("{key}entries{entries:?}"),
                None => key,
            };
            let key = (key, callee.test_candidates(), slot);
            let cached = self.selected_const_demands.borrow().get(&key).cloned();
            if let Some(SelectedDemand::Read(read)) = cached {
                if read {
                    self.remember_read(parent, &paths);
                    return true;
                }
                continue;
            }
            if !seen.insert(key.clone()) {
                continue;
            }
            // GEN-13 and FN-19: a forwarding body whose declaration comes
            // back on its own path with other entries may grow its packs
            // without end. Its slot is taken as read there, as a forwarding
            // call left unread is, and the instance walk bounds the growth.
            if pack_inputs.is_some()
                && std::iter::successors(parent, |&index| paths[index].1)
                    .any(|index| paths[index].2 == declaration)
            {
                self.remember_read(parent, &paths);
                return true;
            }
            let count = followed.entry(declaration).or_default();
            *count += 1;
            if *count > crate::INSTANCES {
                // Only the root used this traversal's full budget.
                let (root, _, _) = &paths[0];
                self.selected_const_demands
                    .borrow_mut()
                    .insert(root.clone(), SelectedDemand::Read(true));
                return true;
            }
            let direct = cached.unwrap_or_else(|| {
                let direct = self.selected_const_calls(
                    &callee,
                    declaration,
                    requirements,
                    pack_inputs.as_deref(),
                    slot,
                );
                self.selected_const_demands
                    .borrow_mut()
                    .insert(key.clone(), direct.clone());
                direct
            });
            match direct {
                SelectedDemand::Read(true) => {
                    self.remember_read(parent, &paths);
                    return true;
                }
                SelectedDemand::Read(false) => {}
                SelectedDemand::Calls(calls) => {
                    let index = paths.len();
                    paths.push((key, parent, declaration));
                    pending.extend(
                        calls
                            .iter()
                            .cloned()
                            .map(|(callee, entries, slot)| (callee, entries, slot, Some(index))),
                    );
                }
            }
        }
        // No path reached a read, including paths that only cycle.
        self.selected_const_demands.borrow_mut().extend(
            paths
                .into_iter()
                .map(|(key, _, _)| (key, SelectedDemand::Read(false))),
        );
        false
    }

    pub(crate) fn remember_read(&self, mut parent: Option<usize>, paths: &[FollowedSlot]) {
        let mut cache = self.selected_const_demands.borrow_mut();
        while let Some(index) = parent {
            let (key, earlier, _) = &paths[index];
            cache.insert(key.clone(), SelectedDemand::Read(true));
            parent = *earlier;
        }
    }

    /// Read one concrete body for this slot and keep its direct demand edges.
    pub(crate) fn selected_const_calls(
        &self,
        callee: &Callee,
        (module, declaration): Declaration,
        requirements: &[Answer],
        pack_inputs: Option<&[PackInput]>,
        slot: usize,
    ) -> SelectedDemand {
        let unit = &self.modules[module];
        let Some(Detail::Callable(signature)) = unit.details.get(declaration) else {
            return SelectedDemand::Read(true);
        };
        let Some(parameter) = signature.parameters.get(slot) else {
            return SelectedDemand::Read(true);
        };
        let placement_reports = RefCell::new(Diagnostics::new());
        let mut body_reports = Diagnostics::new();
        let Some(instance) = self.checked_instance(
            (module, declaration),
            callee.generics(),
            requirements,
            crate::InstanceInputs {
                type_packs: callee.type_packs(),
                pack_inputs,
                test_candidates: callee.test_candidates(),
                ..crate::InstanceInputs::default()
            },
            &placement_reports,
            &mut body_reports,
        ) else {
            return SelectedDemand::Read(true);
        };
        if body_reports.has_errors() || placement_reports.borrow().has_errors() {
            return SelectedDemand::Read(true);
        }
        let scope = Some((self, unit.declarations[declaration].typing_owner()));
        let slots = HashMap::from([(parameter.at, slot)]);
        let reads_parameter = |argument: &Expr| {
            let mut reads = false;
            slots_read(argument, scope, &slots, |_| reads = true);
            reads
        };
        let mut calls = Vec::new();
        let mut required = false;
        instance.walk_calls_with_lines(&mut |call| {
            let ExprKind::Call {
                callee, arguments, ..
            } = &call.kind
            else {
                return;
            };
            if required {
                return;
            }
            if let Some(renderer) = formatting::renderer(self, callee) {
                required = formatting::argument(renderer.signature, arguments, "fmt_str")
                    .is_some_and(|pattern| reads_parameter(&pattern.value));
                return;
            }
            // A forwarding call left unread says nothing of its callee.
            if matches!(callee, Callee::DeferredPackCall) {
                required = true;
                return;
            }
            let mapped = mapped_constants(self, call);
            let reached = arguments.iter().map(|argument| (callee, argument)).chain(
                mapped
                    .iter()
                    .flat_map(|(_, target, given)| given.iter().map(|given| (*target, given))),
            );
            for (callee, argument) in
                reached.filter(|(_, argument)| reads_parameter(&argument.value))
            {
                // FN-17: what a function parameter is given goes to a plain
                // parameter of its template, read when the function runs.
                if plain_callback_input(&instance.signature, callee, argument.parameter) {
                    continue;
                }
                let (Some(declaration), Some(slot)) = (callee.declaration(), argument.parameter)
                else {
                    required = true;
                    break;
                };
                match self
                    .const_demands
                    .get(&declaration)
                    .and_then(|slots| slots.get(&slot))
                {
                    Some(Demand::Always) => {
                        required = true;
                        break;
                    }
                    Some(Demand::IfSelected) => {
                        let entries = match &self.modules[declaration.0].details[declaration.1] {
                            Detail::Callable(called) => {
                                pack_inputs_of(self, callee, called, arguments)
                            }
                            _ => None,
                        };
                        calls.push((callee.clone(), entries, slot));
                    }
                    Some(Demand::StoreKey) | None => {}
                }
            }
        });
        if required || calls.is_empty() {
            SelectedDemand::Read(required)
        } else {
            SelectedDemand::Calls(calls.into())
        }
    }
}

/// Follow demand for a compile-time value back through its call arguments.
pub(crate) fn demands(
    program: &Program,
) -> (
    Demands,
    HashSet<TermKey>,
    HashSet<Declaration>,
    HashSet<Declaration>,
    ChangingSlots,
) {
    let mut required = Demands::new();
    let mut dependents: HashMap<Slot, Vec<(Slot, Demand)>> = HashMap::new();
    let mut pending = VecDeque::new();
    let mut candidates: HashMap<Declaration, Vec<Declaration>> = HashMap::new();
    let mut store_reads: HashMap<TermKey, Vec<Slot>> = HashMap::new();
    // The arguments of calls that hand the store on, and the slots each reads.
    let mut store_arguments: HashMap<TermKey, Vec<Slot>> = HashMap::new();
    let mut generic_reads = HashSet::new();
    // TIME-12: the bodies that use a fixed key with a type only an
    // instance knows, which compares it with the key's other uses.
    let mut generic_payloads = HashSet::new();
    let mut generic_uses: HashMap<Slot, Vec<Declaration>> = HashMap::new();
    let mut store_calls = StoreCalls::default();
    let store = program.capability_type("global_state");
    let borrows_store = |signature: &Signature| {
        store.as_ref().is_some_and(|store| {
            signature
                .parameters
                .iter()
                .any(|parameter| &parameter.ty == store)
        })
    };
    let is_graph = |(module, declaration): Declaration| {
        program.modules[module].phases.get(declaration) == Some(&Some(Phase::Graph))
    };
    for (module, unit) in program.modules.iter().enumerate() {
        for (declaration, declared) in unit.declarations.iter().enumerate() {
            if let Some((Role::Value, Some(operator))) = declared.kind.candidate() {
                candidates
                    .entry((operator.module, operator.declaration))
                    .or_default()
                    .push((module, declaration));
            }
        }
    }
    for (module_index, module) in program.modules.iter().enumerate() {
        let direct_at = crate::values::direct_index(module);
        for (declaration, body) in module.bodies.iter().enumerate() {
            let (Some(body), Some(Detail::Callable(signature))) =
                (body, module.details.get(declaration))
            else {
                continue;
            };
            let slots: HashMap<Location, usize> = signature
                .parameters
                .iter()
                .enumerate()
                .filter(|(_, parameter)| parameter.constant)
                .map(|(position, parameter)| (parameter.at, position))
                .collect();
            let caller = (module_index, declaration);
            let owner = module.declarations[declaration].typing_owner();
            let scope = Some((program, owner));
            let uses_store = borrows_store(signature) || is_graph(caller);
            if slots.is_empty() && !uses_store && signature.generics.is_empty() {
                continue;
            }
            // FN-19a.3: the declaration leaves computed spreads unread.
            if !slots.is_empty() {
                crate::values::pack_guard_inputs(
                    program,
                    &module.declarations[declaration],
                    |at| {
                        if let Some(&slot) = slots.get(&at) {
                            pending.push_back(((caller, slot), Demand::Always));
                        }
                    },
                );
            }
            let mut read_compile_time_value = |value: &Expr, demand: Demand| {
                if crate::values::fixed_expression(value, &|read| {
                    matches!(read.kind, ExprKind::Local(_) | ExprKind::Narrowed(_))
                        && program
                            .local_binding(owner, read.at)
                            .is_some_and(|at| slots.contains_key(at))
                }) {
                    if demand == Demand::StoreKey && names_generic_value(value) {
                        generic_reads.insert(caller);
                    }
                    slots_read(value, scope, &slots, |slot| {
                        pending.push_back(((caller, slot), demand));
                        if demand == Demand::StoreKey
                            && let Some(key) = program.term_key_at(owner, value.at)
                        {
                            store_reads.entry(key).or_default().push((caller, slot));
                        }
                    });
                }
            };
            // FN-20: the `expect` lines are read with the body; a
            // `const` parameter only a line reads, a pattern among them,
            // is demanded as one the body reads is.
            let lines = module
                .expectations
                .get(declaration)
                .filter(|lines| !lines.lines.is_empty())
                .map(crate::hir::Expectations::as_body);
            let line_selecting = module
                .expect_selecting
                .get(declaration)
                .map_or(&[][..], Vec::as_slice);
            let mut deferred_at = HashSet::new();
            for selection in module.selecting[declaration].iter().chain(line_selecting) {
                if let Some(key) = crate::store_keys::deferred_key(program, selection) {
                    read_compile_time_value(key, Demand::StoreKey);
                    if known_store_key_in(program, Some(owner), key).is_some() {
                        generic_payloads.insert(caller);
                    }
                }
                if selection.graph {
                    continue;
                }
                deferred_at.insert(selection.at);
                if let Some(pattern) = formatting::deferred_pattern(program, selection) {
                    read_compile_time_value(pattern, Demand::Always);
                    continue;
                }
                let operator = selection.operator;
                let Some(alternatives) = candidates.get(&(operator.module, operator.declaration))
                else {
                    continue;
                };
                for &(unit, member) in alternatives {
                    let candidate = &program.modules[unit];
                    if let Some(test) = candidate.declarations[member].test_owner
                        && (unit != module_index
                            || module.declarations[declaration].test_owner != Some(test))
                    {
                        continue;
                    }
                    let Some(Detail::Callable(parameters)) = candidate.details.get(member) else {
                        continue;
                    };
                    // TIME-12: a call an instance resolves reaches each
                    // candidate it can select, so a cycle closed through
                    // the operator is a cycle.
                    if uses_store && (borrows_store(parameters) || is_graph((unit, member))) {
                        let argument_for =
                            |position: usize| selection.argument_for(parameters, position);
                        store_calls.record(
                            program,
                            caller,
                            signature,
                            (unit, member),
                            parameters,
                            argument_for,
                        );
                        for position in 0..parameters.parameters.len() {
                            if let Some(argument) = argument_for(position)
                                && let Some(key) = program.term_key_at(owner, argument.at)
                            {
                                slots_read(argument, scope, &slots, |slot| {
                                    store_arguments.entry(key).or_default().push((caller, slot));
                                });
                            }
                        }
                    }
                    for (position, _) in parameters
                        .parameters
                        .iter()
                        .enumerate()
                        .filter(|(_, parameter)| parameter.constant)
                    {
                        if let Some(argument) = selection.argument_for(parameters, position) {
                            slots_read(argument, scope, &slots, |slot| {
                                dependents
                                    .entry(((unit, member), position))
                                    .or_default()
                                    .push(((caller, slot), Demand::IfSelected));
                            });
                        }
                    }
                }
            }
            let mut forwarding = Vec::new();
            let mut visit_call = |call: &Expr| {
                // A provisional candidate does not make its demands unconditional.
                if deferred_at.contains(&call.at) {
                    return;
                }
                let ExprKind::Call {
                    callee, arguments, ..
                } = &call.kind
                else {
                    return;
                };
                // FN-19: an indexed pack entry can leave the entire call
                // unread, before it has a provisional operator selection.
                let indexed_pack_call = matches!(callee, Callee::Unread | Callee::DeferredValue)
                    && arguments.iter().any(|argument| {
                        let mut deferred = false;
                        argument.value.walk(&mut |value| {
                            deferred |= matches!(value.kind, ExprKind::DeferredPackRead);
                        });
                        deferred
                    });
                if indexed_pack_call
                    || matches!(callee, Callee::DeferredPackCall | Callee::Required { .. })
                {
                    forwarding.push(call.at);
                    return;
                }
                let Some(called) = callee.declaration() else {
                    return;
                };
                if let Some(renderer) = formatting::renderer(program, callee)
                    && let Some(pattern) =
                        formatting::argument(renderer.signature, arguments, "fmt_str")
                {
                    read_compile_time_value(&pattern.value, Demand::Always);
                }
                if let Some(key) = program.store_key_argument(callee, arguments) {
                    read_compile_time_value(key, Demand::StoreKey);
                    if binds_generic_type(callee, signature)
                        && known_store_key_in(program, Some(owner), key).is_some()
                    {
                        generic_payloads.insert(caller);
                    }
                }
                // MAP-2: a `map` hands constants on to its callback too.
                let mapped = mapped_constants(program, call)
                    .and_then(|(_, target, given)| Some((target.declaration()?, given)));
                let reached = std::iter::once((called, arguments))
                    .chain(mapped.iter().map(|(target, given)| (*target, given)));
                for (called, arguments) in reached {
                    if uses_store
                        && let Some(Detail::Callable(target)) =
                            program.modules[called.0].details.get(called.1)
                        && (borrows_store(target) || is_graph(called))
                    {
                        let argument_for = |slot: usize| {
                            arguments
                                .iter()
                                .find(|argument| argument.parameter == Some(slot))
                                .map(|argument| &argument.value)
                        };
                        store_calls.record(
                            program,
                            caller,
                            signature,
                            called,
                            target,
                            argument_for,
                        );
                        for argument in arguments {
                            if let Some(key) = program.term_key_at(owner, argument.value.at) {
                                slots_read(&argument.value, scope, &slots, |slot| {
                                    store_arguments.entry(key).or_default().push((caller, slot));
                                });
                            }
                        }
                    }
                    for argument in arguments {
                        let Some(position) = argument.parameter else {
                            continue;
                        };
                        if !signature.generics.is_empty() && names_generic_value(&argument.value) {
                            generic_uses
                                .entry((called, position))
                                .or_default()
                                .push(caller);
                        }
                        slots_read(&argument.value, scope, &slots, |slot| {
                            dependents
                                .entry((called, position))
                                .or_default()
                                .push(((caller, slot), Demand::Always));
                        });
                    }
                }
            };
            crate::instance_set::walk_body_calls(body, &mut visit_call);
            if let Some(lines) = &lines {
                crate::instance_set::walk_body_calls(lines, &mut visit_call);
            }
            // TIME-12, FN-7: a fixed key in a separately kept body can
            // be the only reason to visit each instance of its caller.
            // Its locals belong to the anonymous function, so do not
            // treat them as const inputs of the enclosing declaration.
            if !signature.generics.is_empty() {
                crate::values::walk_direct_calls(
                    module,
                    &direct_at,
                    body,
                    module.expectations.get(declaration),
                    &mut |call| {
                        if let ExprKind::Call {
                            callee, arguments, ..
                        } = &call.kind
                            && let Some(key) = program.store_key_argument(callee, arguments)
                            && binds_generic_type(callee, signature)
                            && known_store_key_in(program, None, key).is_some()
                        {
                            generic_payloads.insert(caller);
                        }
                    },
                );
            }
            // FN-19 and GEN-7: pack calls and named requirements are read
            // in each instance, where the selected callee
            // and the slot of each written argument are known. A const read
            // anywhere in it is followed there, as a deferred candidate's
            // is, and is an input only where that instance reads it.
            let store = &program.body_tree;
            for call in forwarding {
                let Some(root) = store.owner(owner).sites.at(call) else {
                    continue;
                };
                for (id, reference, usage) in module.resolved_names() {
                    if id == owner
                        && let Some(term) = reference
                        && store.contains_term(root, TermKey::new(id, term))
                        && let Binding::Local { at, .. } = &usage.binding
                        && let Some(&slot) = slots.get(at)
                    {
                        pending.push_back(((caller, slot), Demand::IfSelected));
                    }
                }
            }
        }
    }
    let observed_keys: HashSet<Slot> = store_reads.values().flatten().copied().collect();
    let conservative = store_calls.changed(observed_keys.clone(), &dependents, false);
    // Most programs have no changing store cycle. Only refine a possible
    // cycle, and keep its existing runtime classification if reading its
    // type instances is incomplete or reaches the ordinary instance bound.
    let changing = if conservative.is_empty() {
        conservative
    } else {
        resolved_store_changes(
            program,
            &store_calls,
            &conservative,
            &observed_keys,
            &dependents,
        )
        .unwrap_or(conservative)
    };
    let changes_in_cycle = |slot: &Slot| changing.contains(slot);
    while let Some(((declaration, slot), demand)) = pending.pop_front() {
        if demand == Demand::StoreKey {
            let position = (declaration, slot);
            if !changes_in_cycle(&position)
                && let Some(callers) = generic_uses.get(&position)
            {
                generic_reads.extend(callers.iter().copied());
            }
        }
        let slots = required.entry(declaration).or_default();
        if slots.get(&slot).is_some_and(|earlier| *earlier >= demand) {
            continue;
        }
        slots.insert(slot, demand);
        if let Some(callers) = dependents.get(&(declaration, slot)) {
            pending.extend(
                callers
                    .iter()
                    .map(|&(caller, edge)| (caller, demand.min(edge))),
            );
        }
    }
    // A recursive helper can calculate the actual key before using it.
    // A separate compile-time check can still need the initial input:
    // an instance made for it is given no key a cycle changes, at an
    // operation or in the argument that hands it to a helper (TIME-12).
    //
    // A helper outside the cycle given such a key is the run's on that
    // route too: follow the argument supply edges back from the cycle's
    // slots, so a store read in the helper is left to the run as well.
    let mut runtime_slots = changing.clone();
    loop {
        let mut grew = false;
        for (&(called, position), callers) in &dependents {
            if runtime_slots.contains(&(called, position)) {
                continue;
            }
            if callers
                .iter()
                .any(|&(caller, _)| runtime_slots.contains(&caller))
            {
                runtime_slots.insert((called, position));
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    let runtime_slot = |slot: &Slot| runtime_slots.contains(slot);
    let runtime_store_keys = store_reads
        .into_iter()
        .chain(store_arguments)
        .filter_map(|(at, slots)| slots.iter().any(runtime_slot).then_some(at))
        .collect();
    (
        required,
        runtime_store_keys,
        generic_reads,
        generic_payloads,
        changing,
    )
}

/// The checked static callback of a core `map` or `reduce` (CTRL-7).
pub(crate) fn collection_callback<'p, 'a>(
    program: &'p Program,
    (module, declaration): (usize, usize),
    arguments: &'a [Argument],
    name: &str,
) -> Option<(&'p Signature, &'a Expr, &'a Callee)> {
    if Some(module) != program.core() {
        return None;
    }
    let owner = &program.modules[module];
    let declared = &owner.declarations[declaration];
    if declared.name != name {
        return None;
    }
    let Detail::Callable(signature) = &owner.details[declaration] else {
        return None;
    };
    let slot = signature
        .parameters
        .iter()
        .position(|item| item.name == "f")?;
    let callback = &arguments
        .iter()
        .find(|arg| arg.parameter == Some(slot))?
        .value;
    let ExprKind::StaticCallable(target) = &callback.kind else {
        return None;
    };
    Some((signature, callback, target))
}

/// One ordinary parameter of a `map`'s callback, and what the call gives it.
pub(crate) struct MapBinding<'p, 'a> {
    /// Its position among the callback type's parameters.
    pub parameter: usize,
    /// The parameter itself.
    pub item: &'p crate::FunctionParameter,
    /// The argument of its pack key, with its place in the written list.
    pub given: Option<(usize, &'a Argument)>,
}

impl MapBinding<'_, '_> {
    /// Whether the parameter is a `const` one (FN-1).
    pub(crate) fn is_constant(&self) -> bool {
        self.item
            .declared()
            .is_some_and(|declared| declared.constant)
    }

    /// The child's argument for a `const` parameter that is given one: the
    /// written value whole, with its place in the written list.
    pub(crate) fn configuration(&self) -> Option<(usize, Argument)> {
        let (source, argument) = self.given.filter(|_| self.is_constant())?;
        Some((
            source,
            Argument {
                parameter: Some(self.parameter),
                pack: None,
                value: argument.value.clone(),
            },
        ))
    }
}

/// MAP-2: bind the dependent pack of a call of `map` to its callback's
/// ordinary `parameters`. The same keys select fixed and dynamic children.
pub(crate) fn map_bindings<'p, 'a>(
    map: &Signature,
    parameters: &'p [crate::FunctionParameter],
    arguments: &'a [Argument],
) -> Option<Vec<MapBinding<'p, 'a>>> {
    let pack = map.parameters.iter().position(|item| item.name == "args")?;
    let ordinary = parameters.iter().enumerate().filter(|(_, item)| {
        item.declared()
            .is_none_or(|declared| !declared.configuration)
    });
    Some(
        ordinary
            .enumerate()
            .map(|(ordinal, (parameter, item))| {
                let key = item.name().map_or(PackKey::Position(ordinal), |name| {
                    PackKey::Name(name.to_string())
                });
                let given = arguments.iter().enumerate().find(|(_, argument)| {
                    argument.parameter == Some(pack) && argument.pack.as_ref() == Some(&key)
                });
                MapBinding {
                    parameter,
                    item,
                    given,
                }
            })
            .collect(),
    )
}

/// FN-1, FN-17, MAP-2: the named callback of a checked core `map`, with what
/// the call gives its `const` parameters, in the callback's own slots. Its
/// other parameters take what each child is given, which is no constant. A
/// parameter left out keeps its default. `None` for a callback with a pack,
/// whose entries only the child's own call has (FN-19).
fn mapped_constants<'a>(
    program: &Program,
    value: &'a Expr,
) -> Option<(&'a Expr, &'a Callee, Vec<Argument>)> {
    let ExprKind::Call {
        callee, arguments, ..
    } = &value.kind
    else {
        return None;
    };
    let (map, callback, target) =
        collection_callback(program, callee.declaration()?, arguments, "map")?;
    let (module, declaration) = target.declaration()?;
    let (Detail::Callable(own), Type::Function(function)) =
        (&program.modules[module].details[declaration], &callback.ty)
    else {
        return None;
    };
    if own.parameters.iter().any(|item| item.pack.is_some()) {
        return None;
    }
    // FN-18: configuration takes a slot of the declaration, and no argument.
    let slots = (0..own.parameters.len()).filter(|&slot| !own.parameters[slot].configuration);
    let given = map_bindings(map, &function.parameters, arguments)?
        .iter()
        .zip(slots)
        .filter_map(|(binding, slot)| {
            let (_, argument) = binding.configuration()?;
            Some(Argument {
                parameter: Some(slot),
                ..argument
            })
        })
        .collect();
    Some((callback, target, given))
}

/// Whether a call in the body of `caller` is given a type that names a
/// generic parameter of it, in a constant too: `T`, `list<i64, N>`.
fn binds_generic_type(callee: &Callee, caller: &Signature) -> bool {
    let (Callee::Function { generics, .. } | Callee::Candidate { generics, .. }) = callee else {
        return false;
    };
    let own: Vec<Location> = caller.generics.iter().map(|generic| generic.at).collect();
    generics.iter().any(
        |given| matches!(given, GenericArgument::Type(ty) if crate::type_facts::mentions(ty, &own)),
    )
}

fn names_generic_value(value: &Expr) -> bool {
    let mut reads = false;
    value.walk(&mut |value| reads |= matches!(value.kind, ExprKind::GenericValue { .. }));
    reads
}

/// What one call route proves of its store keys.
#[ext(StoreRouteReads)]
impl Program {
    /// Prove this call's fixed observations using only its reachable concrete
    /// instances. An unrelated entry must not change a key's checking stage.
    pub(crate) fn store_route(
        &self,
        callee: &Callee,
        arguments: &[Argument],
    ) -> Option<StoreRoute> {
        let declaration = callee.declaration()?;
        let Detail::Callable(signature) = &self.modules[declaration.0].details[declaration.1]
        else {
            return None;
        };
        let requirements = match callee {
            Callee::Function { requirements, .. } | Callee::Candidate { requirements, .. } => {
                requirements
            }
            _ => return None,
        };
        let mut key = crate::values::bounded_instance_key(
            declaration,
            callee.generics(),
            callee.type_packs(),
            requirements,
        )?;
        let entry = store_entry_arguments(self, signature, arguments);
        key.push_str(&format!(
            "aliases{:?}",
            entry
                .iter()
                .filter_map(|argument| {
                    match argument.value.kind {
                        ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                            Some((argument.parameter, local))
                        }
                        _ => None,
                    }
                })
                .collect::<Vec<_>>()
        ));
        if let Some(entries) = pack_inputs_of(self, callee, signature, arguments) {
            key.push_str(&format!("entries{entries:?}"));
        }
        if key.len() > INPUT_BUDGET {
            return None;
        }
        let key = (key, callee.test_candidates());
        if let Some(cached) = self.selected_store_routes.borrow().get(&key) {
            return cached.clone();
        }
        self.selected_store_routes
            .borrow_mut()
            .insert(key.clone(), None);
        let proof = (|| {
            let relevant = self
                .modules
                .iter()
                .enumerate()
                .flat_map(|(module, unit)| {
                    unit.details
                        .iter()
                        .enumerate()
                        .filter_map(move |(declaration, detail)| {
                            matches!(detail, Detail::Callable(_)).then_some((module, declaration))
                        })
                })
                .collect();
            let store_slots = HashSet::new();
            let mut read = StoreInstances {
                program: self,
                relevant,
                store_slots: &store_slots,
                nodes: Vec::new(),
                instances: HashMap::new(),
                counts: HashMap::new(),
                pending: VecDeque::new(),
                edges: StoreCalls::default(),
                dependents: HashMap::new(),
                observed: HashSet::new(),
            };
            let root = read.instance(callee, arguments)?;
            // Coinductive alias proofs need an external entry. Otherwise a
            // cycle which swaps distinct ports could prove them equal itself.
            let entry_node = read.nodes.len();
            if entry_node >= INPUT_BUDGET {
                return None;
            }
            read.nodes.push((None, signature.clone()));
            let target = &read.nodes[root].1;
            read.edges
                .record(self, entry_node, signature, root, target, |slot| {
                    entry
                        .iter()
                        .find(|argument| argument.parameter == Some(slot))
                        .map(|argument| &argument.value)
                });
            while let Some((node, body)) = read.pending.pop_front() {
                read.body(node, &body)?;
            }
            let changing = read
                .edges
                .changed(read.observed.clone(), &read.dependents, true);
            let mut fixed = HashSet::new();
            let mut pending: Vec<_> = read.observed.into_iter().collect();
            while let Some(slot) = pending.pop() {
                if changing.contains(&slot) || !fixed.insert(slot) {
                    continue;
                }
                if let Some(callers) = read.dependents.get(&slot) {
                    pending.extend(callers.iter().map(|(caller, _)| *caller));
                }
            }
            Some(StoreRoute {
                fixed: fixed
                    .into_iter()
                    .filter_map(|(node, slot)| (node == root).then_some(slot))
                    .collect(),
                changing: changing
                    .into_iter()
                    .filter_map(|(node, slot)| (node == root).then_some(slot))
                    .collect(),
            })
        })();
        self.selected_store_routes
            .borrow_mut()
            .insert(key, proof.clone());
        proof
    }
}

/// Retain only the entry's alias partition, never its string values. Each
/// unproved input is a separate external port. Stable reads and primitive
/// expressions can name one value before the first edge of a cycle (TIME-12).
fn store_entry_arguments(
    program: &Program,
    signature: &Signature,
    arguments: &[Argument],
) -> Vec<Argument> {
    let mut sources: Vec<(usize, &Expr)> = Vec::new();
    let mut remaining = INPUT_BUDGET;
    arguments
        .iter()
        .filter(|argument| {
            argument
                .parameter
                .is_some_and(|slot| signature.parameters.get(slot).is_some_and(|p| p.constant))
        })
        .map(|given| {
            let mut argument = given.clone();
            if let Some(slot) = argument.parameter
                && signature
                    .parameters
                    .get(slot)
                    .is_some_and(|parameter| parameter.constant)
            {
                let source = sources
                    .iter()
                    .find_map(|(slot, earlier)| {
                        let same = same_store_entry(
                            program,
                            earlier,
                            &argument.value,
                            INPUT_DEPTH,
                            &mut remaining,
                        );
                        same.then_some(*slot)
                    })
                    .unwrap_or(slot);
                sources.push((source, &given.value));
                argument.value.kind = ExprKind::Local(source);
            }
            argument
        })
        .collect()
}

/// Compare fixed entry provenance, never evaluate helper code or specialize
/// on key text. Source locations do not distinguish two reads of one value.
fn same_store_entry(
    program: &Program,
    first: &Expr,
    second: &Expr,
    depth: usize,
    remaining: &mut usize,
) -> bool {
    let Some(next) = remaining.checked_sub(1) else {
        return false;
    };
    *remaining = next;
    if depth == 0 || first.ty != second.ty || first.category != second.category {
        return false;
    }
    let Some((first, first_owner)) = store_entry_root(program, first, remaining) else {
        return false;
    };
    let Some((second, second_owner)) = store_entry_root(program, second, remaining) else {
        return false;
    };
    if first_owner.is_some() && first_owner == second_owner {
        return true;
    }
    if let (ExprKind::Literal(Value::Str(a)), ExprKind::Literal(Value::Str(b))) =
        (&first.kind, &second.kind)
    {
        return a.len() <= INPUT_BUDGET && b.len() <= INPUT_BUDGET && a == b;
    }
    // Compare source-known strings independently of their spelling and order.
    // A named constant is no more fixed than its inlined primitive expression.
    if first.ty == Type::Scalar(Scalar::Str)
        && !matches!(first.kind, ExprKind::Local(_) | ExprKind::Narrowed(_))
        && !matches!(second.kind, ExprKind::Local(_) | ExprKind::Narrowed(_))
        && let Some(equal) = same_known_store_entry(program, first, second, depth, remaining)
    {
        return equal;
    }
    let mut same = |a: &Expr, b: &Expr| same_store_entry(program, a, b, depth - 1, remaining);
    match (&first.kind, &second.kind) {
        (
            ExprKind::Local(a) | ExprKind::Narrowed(a),
            ExprKind::Local(b) | ExprKind::Narrowed(b),
        ) => a == b,
        (ExprKind::Literal(a), ExprKind::Literal(b))
            if !matches!(a, Value::Type(_) | Value::Str(_)) =>
        {
            a == b
        }
        (ExprKind::Tuple(a), ExprKind::Tuple(b))
        | (ExprKind::Sequence(a), ExprKind::Sequence(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (
            ExprKind::Construct {
                module: am,
                declaration: ad,
                arguments: aa,
                ..
            },
            ExprKind::Construct {
                module: bm,
                declaration: bd,
                arguments: ba,
                ..
            },
        ) => {
            (am, ad) == (bm, bd)
                && aa.len() == ba.len()
                && aa
                    .iter()
                    .zip(ba)
                    .all(|(a, b)| a.parameter == b.parameter && same(&a.value, &b.value))
        }
        (
            ExprKind::Field {
                base: a,
                member: am,
            },
            ExprKind::Field {
                base: b,
                member: bm,
            },
        ) => am == bm && same(a, b),
        (ExprKind::Index { base: a, index: ai }, ExprKind::Index { base: b, index: bi }) => {
            same(a, b) && same(ai, bi)
        }
        (ExprKind::Widen(a), ExprKind::Widen(b))
        | (ExprKind::NullableValue(a), ExprKind::NullableValue(b)) => same(a, b),
        (
            ExprKind::Unary {
                operator: a,
                operand: av,
            },
            ExprKind::Unary {
                operator: b,
                operand: bv,
            },
        ) => a == b && same(av, bv),
        (
            ExprKind::Binary {
                operator: a,
                left: al,
                right: ar,
                ..
            },
            ExprKind::Binary {
                operator: b,
                left: bl,
                right: br,
                ..
            },
        ) => a == b && same(al, bl) && same(ar, br),
        (
            ExprKind::Call {
                callee: a,
                arguments: aa,
                form: af,
                ..
            },
            ExprKind::Call {
                callee: b,
                arguments: ba,
                form: bf,
                ..
            },
        ) if matches!(af, Form::Unary(_) | Form::Binary(_))
            && af == bf
            && a == b
            && a.declaration().is_some_and(|(module, declaration)| {
                program.core() == Some(module)
                    && matches!(
                        program.modules[module].declarations[declaration].kind,
                        crate::DeclarationKind::NativeCandidate(Role::Value, _)
                    )
            }) =>
        {
            aa.len() == ba.len()
                && aa
                    .iter()
                    .zip(ba)
                    .all(|(a, b)| a.parameter == b.parameter && same(&a.value, &b.value))
        }
        _ => false,
    }
}

/// Compare both source-known entries with the same bounded reader (UNIT-13,
/// TIME-12), without evaluating helpers. Unread values retain structural proof.
fn same_known_store_entry(
    program: &Program,
    first: &Expr,
    second: &Expr,
    depth: usize,
    remaining: &mut usize,
) -> Option<bool> {
    let mut reader = Reader::new(program);
    reader.steps_left = *remaining;
    reader.read_string_helpers = false;
    let left = reader.read(first, depth - 1, &[]);
    let right = reader.read(second, depth - 1, &[]);
    *remaining = reader.steps_left;
    if let (Ok(left), Ok(right)) = (left, right)
        && let (ExprKind::Literal(Value::Str(a)), ExprKind::Literal(Value::Str(b))) =
            (&left.kind, &right.kind)
    {
        Some(a == b)
    } else {
        None
    }
}

/// Keep the last named declaration as well as its initializer: two aliases of
/// one computed constant are equal without executing its initializer again.
fn store_entry_root<'a>(
    program: &'a Program,
    mut value: &'a Expr,
    remaining: &mut usize,
) -> Option<(&'a Expr, Option<Declaration>)> {
    let mut owner = None;
    // A chain of names is of any length the remaining steps allow (UNIT-13).
    loop {
        let ExprKind::Constant {
            module,
            declaration,
        } = value.kind
        else {
            return Some((value, owner));
        };
        *remaining = remaining.checked_sub(1)?;
        owner = Some((module, declaration));
        value = &program
            .modules
            .get(module)?
            .constants
            .get(declaration)?
            .as_ref()?
            .value;
    }
}

/// The declarations that can reach each declaration by one call, candidate
/// or selection (TIME-12).
fn declaration_callers(
    program: &Program,
    legacy: &StoreCalls,
) -> HashMap<Declaration, Vec<Declaration>> {
    let mut incoming: HashMap<Declaration, Vec<Declaration>> = HashMap::new();
    for &(caller, called) in &legacy.edges {
        incoming.entry(called).or_default().push(caller);
    }
    for (module, unit) in program.modules.iter().enumerate() {
        for (declaration, declared) in unit.declarations.iter().enumerate() {
            if let Some((_, Some(operator))) = declared.kind.candidate() {
                incoming
                    .entry((module, declaration))
                    .or_default()
                    .push((operator.module, operator.declaration));
            }
            if let Some(body) = unit.bodies.get(declaration).and_then(Option::as_ref) {
                crate::instance_set::walk_body_calls(body, &mut |call| {
                    let ExprKind::Call { callee, .. } = &call.kind else {
                        return;
                    };
                    let mapped = mapped_constants(program, call);
                    for called in std::iter::once(callee)
                        .chain(mapped.iter().map(|(_, target, _)| *target))
                        .filter_map(Callee::declaration)
                    {
                        incoming
                            .entry(called)
                            .or_default()
                            .push((module, declaration));
                    }
                });
            }
            for selecting in &unit.selecting[declaration] {
                incoming
                    .entry((selecting.operator.module, selecting.operator.declaration))
                    .or_default()
                    .push((module, declaration));
            }
        }
    }
    incoming
}

/// TIME-12 follows the calls an instance makes, not all candidates of the
/// operator it names. Keys stay symbolic here: this graph specializes types
/// and forwarding shapes, never the values a recursive key can reach.
fn resolved_store_changes(
    program: &Program,
    legacy: &StoreCalls,
    conservative: &ChangingSlots,
    observed: &HashSet<Slot>,
    dependents: &StoreUses<Declaration>,
) -> Option<ChangingSlots> {
    let store = program.capability_type("global_state")?;
    let borrows_store = |signature: &Signature| {
        signature
            .parameters
            .iter()
            .any(|parameter| parameter.ty == store)
    };
    // Reverse declaration edges find only entries that can reach this cycle.
    // An unread, unrelated graph (for example a Core map example) must not
    // discard a proof about the store key of another component.
    let incoming = declaration_callers(program, legacy);
    let empty = Signature {
        generics: Vec::new(),
        parameters: Vec::new(),
        result: None,
        reference: false,
    };
    let mut changed = conservative.clone();
    for component in legacy.components() {
        if !conservative
            .iter()
            .any(|(declaration, _)| component.contains(declaration))
        {
            continue;
        }
        let mut relevant = component.clone();
        follow_slots(&mut relevant, &incoming);
        // An observer outside the cycle also observes the slot that supplies
        // it. Do not propagate observations around the cycle: an exchanged
        // second key of a reader must remain distinguishable from its first.
        let dependencies: HashMap<Slot, Vec<Slot>> = dependents
            .iter()
            .map(|(&slot, callers)| {
                let callers = callers
                    .iter()
                    .map(|&(caller, _)| caller)
                    .filter(|caller| {
                        !(component.contains(&slot.0) && component.contains(&caller.0))
                    })
                    .collect();
                (slot, callers)
            })
            .collect();
        let mut store_slots = observed.clone();
        follow_slots(&mut store_slots, &dependencies);
        let mut read = StoreInstances {
            program,
            relevant,
            store_slots: &store_slots,
            nodes: Vec::new(),
            instances: HashMap::new(),
            counts: HashMap::new(),
            pending: VecDeque::new(),
            edges: StoreCalls::default(),
            dependents: HashMap::new(),
            observed: HashSet::new(),
        };
        let refined = (|| {
            // Borrowed-store helpers get their input aliases from actual
            // callers. Nodes, tests and applications provide entry routes.
            for (module, unit) in program.modules.iter().enumerate() {
                for (declaration, body) in unit.bodies.iter().enumerate() {
                    let (Some(body), Some(Detail::Callable(signature))) =
                        (body, unit.details.get(declaration))
                    else {
                        continue;
                    };
                    if signature.generics.is_empty() && !borrows_store(signature) {
                        read.root(Some((module, declaration)), signature, body)?;
                    }
                }
                for body in unit.statement_bodies() {
                    read.root(None, &empty, body)?;
                }
                if let Some(run) = &unit.run_body {
                    let body = crate::hir::Body {
                        locals: run.locals.clone(),
                        statements: vec![Stmt::Expr(run.call.clone())],
                    };
                    read.root(None, &empty, &body)?;
                }
            }
            while let Some((node, body)) = read.pending.pop_front() {
                read.body(node, &body)?;
            }
            // Only inspected members have proven input routes. A selected
            // candidate can leave other members of this coarse cycle unread.
            let inspected: HashSet<_> = read
                .nodes
                .iter()
                .filter_map(|(declaration, _)| *declaration)
                .collect();
            let result = read.edges.changed(read.observed, &read.dependents, true);
            Some((
                inspected,
                result
                    .into_iter()
                    .filter_map(|(node, slot)| {
                        read.nodes[node].0.map(|declaration| (declaration, slot))
                    })
                    .collect::<ChangingSlots>(),
            ))
        })();
        if let Some((inspected, refined)) = refined {
            changed.retain(|(declaration, _)| {
                !component.contains(declaration) || !inspected.contains(declaration)
            });
            changed.extend(
                refined
                    .into_iter()
                    .filter(|(declaration, _)| component.contains(declaration)),
            );
        }
    }
    Some(changed)
}

/// A bounded type-instance graph, separate from the key's const inputs.
struct StoreInstances<'a> {
    program: &'a Program,
    relevant: HashSet<Declaration>,
    store_slots: &'a HashSet<Slot>,
    nodes: Vec<(Option<Declaration>, Signature)>,
    instances: HashMap<(String, Option<crate::TestCandidateScope>), usize>,
    counts: HashMap<Declaration, usize>,
    pending: VecDeque<(usize, crate::hir::Body)>,
    edges: StoreCalls<usize>,
    dependents: StoreUses<usize>,
    observed: HashSet<(usize, usize)>,
}

impl StoreInstances<'_> {
    fn root(
        &mut self,
        declaration: Option<Declaration>,
        signature: &Signature,
        body: &crate::hir::Body,
    ) -> Option<()> {
        let mut needed = false;
        crate::instance_set::walk_body_calls(body, &mut |call| {
            if let ExprKind::Call { callee, .. } = &call.kind {
                let mapped = mapped_constants(self.program, call);
                needed |= std::iter::once(callee)
                    .chain(mapped.iter().map(|(_, target, _)| *target))
                    .filter_map(Callee::declaration)
                    .any(|called| self.relevant.contains(&called));
            }
        });
        if needed {
            let node = self.nodes.len();
            self.nodes.push((declaration, signature.clone()));
            self.body(node, body)?;
        }
        Some(())
    }

    fn instance(&mut self, callee: &Callee, arguments: &[Argument]) -> Option<usize> {
        let declaration = callee.declaration()?;
        let unit = &self.program.modules[declaration.0];
        let Detail::Callable(signature) = &unit.details[declaration.1] else {
            return None;
        };
        let requirements = match callee {
            Callee::Function { requirements, .. } | Callee::Candidate { requirements, .. } => {
                requirements
            }
            _ => return None,
        };
        let entries = pack_inputs_of(self.program, callee, signature, arguments);
        let mut key = crate::values::bounded_instance_key(
            declaration,
            callee.generics(),
            callee.type_packs(),
            requirements,
        )?;
        if let Some(entries) = &entries {
            key.push_str(&format!("entries{entries:?}"));
        }
        if key.len() > INPUT_BUDGET {
            return None;
        }
        let key = (key, callee.test_candidates());
        if let Some(&node) = self.instances.get(&key) {
            return Some(node);
        }
        let count = self.counts.entry(declaration).or_default();
        *count += 1;
        if *count > crate::INSTANCES || self.nodes.len() >= INPUT_BUDGET {
            return None;
        }
        let (taken, body) = if unit
            .bodies
            .get(declaration.1)
            .and_then(Option::as_ref)
            .is_some()
        {
            let placement = RefCell::new(Diagnostics::new());
            let mut reports = Diagnostics::new();
            let instance = self.program.checked_instance(
                declaration,
                callee.generics(),
                requirements,
                crate::InstanceInputs {
                    type_packs: callee.type_packs(),
                    pack_inputs: entries.as_deref(),
                    test_candidates: callee.test_candidates(),
                    ..crate::InstanceInputs::default()
                },
                &placement,
                &mut reports,
            )?;
            if reports.has_errors() || placement.borrow().has_errors() {
                return None;
            }
            // Keep the original slot numbering. Existing demand analysis is the
            // conservative fallback for a forwarding shape that expands it.
            if instance
                .signature
                .parameters
                .iter()
                .map(|p| p.at)
                .ne(signature.parameters.iter().map(|p| p.at))
            {
                return None;
            }
            (instance.signature, Some(instance.body))
        } else {
            (signature.clone(), None)
        };
        let node = self.nodes.len();
        self.nodes.push((Some(declaration), taken));
        self.instances.insert(key, node);
        if let Some(body) = body {
            self.pending.push_back((node, body));
        }
        Some(node)
    }

    fn body(&mut self, node: usize, body: &crate::hir::Body) -> Option<()> {
        let (declaration, signature) = self.nodes[node].clone();
        if let Some(declaration) = declaration {
            self.observed.extend(
                signature
                    .parameters
                    .iter()
                    .enumerate()
                    .filter(|(slot, _)| self.store_slots.contains(&(declaration, *slot)))
                    .map(|(slot, _)| (node, slot)),
            );
        }
        let scope = declaration.map(|(module, position)| {
            (
                self.program,
                self.program.modules[module].declarations[position].typing_owner(),
            )
        });
        let slots = signature
            .parameters
            .iter()
            .enumerate()
            .filter(|(_, p)| p.constant)
            .map(|(slot, p)| (p.at, slot))
            .collect();
        let mut calls = Vec::new();
        let mut unresolved = false;
        crate::instance_set::walk_body_calls(body, &mut |call| {
            if let ExprKind::Call {
                callee, arguments, ..
            } = &call.kind
            {
                if let Some(key) = self.program.store_key_argument(callee, arguments) {
                    slots_read(key, scope, &slots, |slot| {
                        self.observed.insert((node, slot));
                    });
                }
                unresolved |= matches!(
                    callee,
                    Callee::DeferredOperator(_) | Callee::DeferredPackCall
                );
                if callee
                    .declaration()
                    .is_some_and(|called| self.relevant.contains(&called))
                {
                    calls.push((callee.clone(), arguments.clone()));
                }
                if let Some((_, target, given)) = mapped_constants(self.program, call)
                    && target
                        .declaration()
                        .is_some_and(|called| self.relevant.contains(&called))
                {
                    calls.push((target.clone(), given));
                }
            }
        });
        if unresolved && declaration.is_some_and(|declaration| self.relevant.contains(&declaration))
        {
            return None;
        }
        for (callee, arguments) in calls {
            let target = self.instance(&callee, &arguments)?;
            let parameters = &self.nodes[target].1;
            self.edges
                .record(self.program, node, &signature, target, parameters, |slot| {
                    arguments
                        .iter()
                        .find(|a| a.parameter == Some(slot))
                        .map(|a| &a.value)
                });
            for argument in &arguments {
                if let Some(slot) = argument.parameter {
                    slots_read(&argument.value, scope, &slots, |from| {
                        self.dependents
                            .entry((target, slot))
                            .or_default()
                            .push(((node, from), Demand::Always));
                    });
                }
            }
        }
        Some(())
    }
}

/// Calls that can pass configuration in a recursive graph or store helper.
/// `N` is a declaration in the conservative graph and a type-instance index
/// in the refinement; both use the same cycle and alias analysis.
#[derive(Default)]
struct StoreCalls<N = Declaration> {
    edges: HashSet<(N, N)>,
    inputs: Vec<StoreInput<N>>,
    routes: HashMap<N, Vec<(N, Vec<StoreSource>)>>,
}

/// What one call hands to a const parameter, without evaluating value code.
#[derive(Clone)]
enum StoreSource {
    Parameter(usize),
    Literal(String),
    /// A stable expression shared by ports of this one incoming call.
    Fixed(usize),
    Other,
}

struct StoreInput<N = Declaration> {
    caller: N,
    callee: (N, usize),
    forwarded: Option<usize>,
}

impl<N: Copy + Eq + Hash> StoreCalls<N> {
    /// Record a call from `caller`, written as `signature`, of `callee`,
    /// written as `target`; `argument_for` gives the argument of each of
    /// the callee's slots, where the call writes one.
    fn record<'a>(
        &mut self,
        program: &Program,
        caller: N,
        signature: &Signature,
        callee: N,
        target: &Signature,
        argument_for: impl Fn(usize) -> Option<&'a Expr>,
    ) {
        self.edges.insert((caller, callee));
        let mut sources: Vec<StoreSource> = Vec::new();
        let mut written: Vec<(usize, &Expr)> = Vec::new();
        let mut remaining = INPUT_BUDGET;
        for (slot, parameter) in target.parameters.iter().enumerate() {
            let source = argument_for(slot).map(|argument| {
                // All spellings join the same incoming partition, including
                // literals beside expressions. Preserve the earlier port's
                // provenance rather than giving expressions a separate class.
                let earlier = written.iter().find_map(|(slot, earlier)| {
                    same_store_entry(program, earlier, argument, INPUT_DEPTH, &mut remaining)
                        .then(|| sources[*slot].clone())
                });
                let source = earlier.unwrap_or_else(|| match &argument.kind {
                    ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                        StoreSource::Parameter(*local)
                    }
                    ExprKind::Literal(Value::Str(text)) => StoreSource::Literal(text.clone()),
                    _ if same_store_entry(
                        program,
                        argument,
                        argument,
                        INPUT_DEPTH,
                        &mut remaining,
                    ) =>
                    {
                        StoreSource::Fixed(slot)
                    }
                    _ => StoreSource::Other,
                });
                written.push((slot, argument));
                source
            });
            sources.push(source.unwrap_or(StoreSource::Other));
            if !parameter.constant {
                continue;
            }
            // Equal expressions on an entry edge can alias, but an expression
            // evaluated anew inside the cycle is still not plain forwarding.
            let forwarded = argument_for(slot).and_then(|argument| match argument.kind {
                ExprKind::Local(local) | ExprKind::Narrowed(local)
                    if signature
                        .parameters
                        .get(local)
                        .is_some_and(|parameter| parameter.constant) =>
                {
                    Some(local)
                }
                _ => None,
            });
            self.inputs.push(StoreInput {
                caller,
                callee: (callee, slot),
                forwarded,
            });
        }
        self.routes
            .entry(callee)
            .or_default()
            .push((caller, sources));
    }

    /// Two ports are aliases only when every incoming route supplies one key.
    /// Following a pair already visited is coinductive: a cycle that merely
    /// hands the pair on adds no difference. An unequal entry route disproves it.
    fn same_key(&self, function: N, first: usize, second: usize) -> bool {
        let mut waiting = vec![(function, first, second)];
        let mut seen = HashSet::new();
        while let Some((function, first, second)) = waiting.pop() {
            if first == second || !seen.insert((function, first.min(second), first.max(second))) {
                continue;
            }
            let Some(routes) = self.routes.get(&function) else {
                return false;
            };
            for (caller, sources) in routes {
                let (Some(left), Some(right)) = (sources.get(first), sources.get(second)) else {
                    return false;
                };
                match (left, right) {
                    (StoreSource::Parameter(left), StoreSource::Parameter(right)) => {
                        waiting.push((*caller, *left, *right));
                    }
                    (StoreSource::Literal(left), StoreSource::Literal(right)) if left == right => {}
                    (StoreSource::Fixed(left), StoreSource::Fixed(right)) if left == right => {}
                    _ => return false,
                }
            }
        }
        true
    }

    /// Recursive components of this call graph (TIME-12).
    fn components(&self) -> Vec<HashSet<N>> {
        let mut graph = DiGraph::<N, ()>::new();
        let mut nodes = HashMap::new();
        for &(caller, callee) in &self.edges {
            let caller = *nodes
                .entry(caller)
                .or_insert_with(|| graph.add_node(caller));
            let callee = *nodes
                .entry(callee)
                .or_insert_with(|| graph.add_node(callee));
            graph.add_edge(caller, callee, ());
        }
        kosaraju_scc(&graph)
            .into_iter()
            .filter(|component| {
                component.len() > 1 || graph.contains_edge(component[0], component[0])
            })
            .map(|component| component.into_iter().map(|node| graph[node]).collect())
            .collect()
    }

    /// The slots of each cycle whose key can differ between its calls
    /// (TIME-12): one the cycle's calls compute or give anew, one that
    /// receives another parameter on the way round, and what such a slot
    /// is handed on to in the cycle. `observed` holds the slots a store
    /// operation's key reads.
    fn changed(
        &self,
        mut observed: HashSet<(N, usize)>,
        dependents: &StoreUses<N>,
        aliases: bool,
    ) -> HashSet<(N, usize)> {
        let cycles: HashMap<N, usize> = self
            .components()
            .into_iter()
            .enumerate()
            .flat_map(|(number, component)| component.into_iter().map(move |node| (node, number)))
            .collect();
        let same_cycle = |caller: N, callee: N| {
            cycles
                .get(&caller)
                .is_some_and(|cycle| cycles.get(&callee) == Some(cycle))
        };
        // From a callee's slot to each slot of its caller that a call
        // leaving the caller's cycle reads for it.
        let mut outside = HashMap::<(N, usize), Vec<(N, usize)>>::new();
        for (&to, senders) in dependents {
            for &(from, _) in senders {
                if self.edges.contains(&(from.0, to.0)) && !same_cycle(from.0, to.0) {
                    outside.entry(to).or_default().push(from);
                }
            }
        }
        // A key a helper outside the cycle uses is also observed in the
        // cycle's slot that supplies it: a cycle that exchanges two keys
        // and delegates its operation still exchanges them.
        follow_slots(&mut observed, &outside);

        let mut changed = HashSet::new();
        let mut forwarded = HashMap::<(N, usize), Vec<(N, usize)>>::new();
        let mut received = HashMap::<(N, usize), Vec<(N, usize)>>::new();
        for input in &self.inputs {
            if !same_cycle(input.caller, input.callee.0) {
                continue;
            }
            if let Some(local) = input.forwarded {
                let from = (input.caller, local);
                forwarded.entry(from).or_default().push(input.callee);
                received.entry(input.callee).or_default().push(from);
            } else {
                changed.insert(input.callee);
            }
        }
        let readers: HashSet<_> = observed.iter().map(|slot| slot.0).collect();
        for &read in &observed {
            if !changed.contains(&read)
                && cycle_passes_another_key(read, &received, &observed, &readers, &|node, a, b| {
                    aliases && self.same_key(node, a, b)
                })
            {
                changed.insert(read);
            }
        }
        follow_slots(&mut changed, &forwarded);
        changed
    }
}

/// Add to `slots` every slot their `edges` reach.
fn follow_slots<S: Copy + Eq + Hash>(slots: &mut HashSet<S>, edges: &HashMap<S, Vec<S>>) {
    let mut pending: Vec<_> = slots.iter().copied().collect();
    while let Some(slot) = pending.pop() {
        pending.extend(
            edges
                .get(&slot)
                .into_iter()
                .flatten()
                .copied()
                .filter(|to| slots.insert(*to)),
        );
    }
}

/// Trace the inputs of a key back round a cycle, through the slots that
/// hand it on unchanged (TIME-12: "where it is another `const` parameter,
/// as two exchanged on the way round are"). The key is exchanged where
/// the trace reaches two non-aliased slots of one function, that of the
/// key or any other on the way round, and where it reaches a slot of a function that
/// reads keys which is none of its keys.
fn cycle_passes_another_key<N: Copy + Eq + Hash>(
    read: (N, usize),
    received: &HashMap<(N, usize), Vec<(N, usize)>>,
    observed: &HashSet<(N, usize)>,
    readers: &HashSet<N>,
    same_key: &impl Fn(N, usize, usize) -> bool,
) -> bool {
    let mut seen = HashSet::from([read]);
    let mut reached = HashMap::from([read]);
    let mut waiting = vec![read];
    while let Some(slot) = waiting.pop() {
        for &source in received.get(&slot).into_iter().flatten() {
            if !seen.insert(source) {
                continue;
            }
            let earlier = *reached.entry(source.0).or_insert(source.1);
            let exchanged = earlier != source.1 && !same_key(source.0, earlier, source.1);
            let another = readers.contains(&source.0)
                && !observed.iter().any(|&(node, slot)| {
                    node == source.0 && (slot == source.1 || same_key(node, slot, source.1))
                });
            if exchanged || another {
                return true;
            }
            waiting.push(source);
        }
    }
    false
}

/// Whether a call of a function parameter gives this slot of its template
/// a plain parameter: one that is no `const` and stands for no pack (FN-17).
fn plain_callback_input(
    signature: &crate::Signature,
    callee: &Callee,
    slot: Option<usize>,
) -> bool {
    let Callee::Parameter { parameter, .. } = callee else {
        return false;
    };
    let Some(Type::Function(template)) = signature.parameters.get(*parameter).map(|p| &p.ty) else {
        return false;
    };
    template.named_pack.is_none()
        && slot
            .and_then(|slot| template.parameters.get(slot))
            .is_some_and(|input| input.declared().is_none_or(|declared| !declared.constant))
}

/// The entries a call gives its callee's packs, where it has any (FN-19).
/// An empty shape is an input too: it decides the forwarded calls.
fn pack_inputs_of(
    program: &Program,
    callee: &Callee,
    signature: &crate::Signature,
    arguments: &[Argument],
) -> Option<Vec<PackInput>> {
    signature
        .parameters
        .iter()
        .any(|parameter| parameter.pack.is_some())
        .then(|| program.call_pack_inputs(callee, signature, arguments))
}

/// Use lexical bindings so a captured parameter keeps its original slot.
fn slots_read(
    value: &Expr,
    scope: Option<(&Program, OwnerId)>,
    slots: &HashMap<Location, usize>,
    mut found: impl FnMut(usize),
) {
    let Some((program, owner)) = scope else {
        return;
    };
    value.walk(&mut |value| {
        if matches!(
            value.kind,
            ExprKind::Local(_) | ExprKind::Narrowed(_) | ExprKind::DeferredPresent(_)
        ) && let Some(location) = program.local_binding(owner, value.at)
            && let Some(slot) = slots.get(location)
        {
            found(*slot);
        }
    });
}
