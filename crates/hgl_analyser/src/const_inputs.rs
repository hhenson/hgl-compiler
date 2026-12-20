//! Ordinary const parameters read by a compile-time check (FN-1, FMT-3).
//!
//! A const parameter can also be read at run time. Only a check that
//! needs its value during analysis adds its slot to the instance inputs.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::rc::Rc;
use std::sync::Arc;

use crate::body::{OwnerId, TermKey};
use hgl_diagnostics::{Diagnostics, Location};
use petgraph::algo::kosaraju_scc;
use petgraph::graph::DiGraph;

use crate::formatting;
use crate::hir::{
    Answer, Argument, BinaryOperator, Callee, Expr, ExprKind, Form, LocalId, PackInput, Stmt,
    UnaryOperator, Value, ValueCategory,
};
use crate::{
    Argument as GenericArgument, Binding, ConstantValue, Detail, Phase, Program, Role, Scalar,
    Signature, Type,
};

type Declaration = (usize, usize);
type Slot = (Declaration, usize);
/// Const-slot dependency edges in a declaration or type-instance call graph.
type StoreUses<N> = HashMap<(N, usize), Vec<((N, usize), Demand)>>;
pub(crate) type Demands = HashMap<Declaration, BTreeMap<usize, Demand>>;

/// The `const` slots of a cycle whose key can differ between its calls
/// (TIME-8: "Where a function calls itself, directly or through other
/// functions, and the key can differ between the calls on the way round
/// ... the call that uses it fails with that code as it is evaluated"):
/// those its calls change, exchange or give anew. "A key handed round
/// unchanged is as fixed as in a function that does not call itself."
pub(crate) type ChangingSlots = HashSet<Slot>;

/// Store proofs are keyed without key values, so changing strings never
/// create more instances. `None` also guards a proof currently being read.
pub(crate) type StoreRoutes =
    RefCell<HashMap<(String, Option<crate::TestCandidateScope>), Option<StoreRoute>>>;

#[derive(Clone, Debug)]
pub(crate) struct StoreRoute {
    fixed: HashSet<usize>,
    pub(crate) changing: HashSet<usize>,
}

/// Lexical provenance survives when an instance replaces a parameter read
/// with a literal at the original read's source location.
#[derive(Clone, Debug, Default)]
pub(crate) struct StoreInputContext {
    parameters: HashSet<Location>,
    fixed: HashSet<Location>,
}

/// Restores the outer store proof even when instance checking stops early.
pub(crate) struct StoreInputScope<'a> {
    contexts: &'a RefCell<Vec<StoreInputContext>>,
    depth: usize,
}

impl Drop for StoreInputScope<'_> {
    fn drop(&mut self) {
        self.contexts.borrow_mut().truncate(self.depth);
    }
}

/// Selected value calls or the resolved demand for a generic instance and slot.
pub(crate) type SelectedDemands = RefCell<HashMap<InstanceSlot, SelectedDemand>>;

type InstanceSlot = (String, Option<crate::TestCandidateScope>, usize);

/// A slot followed into an instance: its key, the index of the slot whose
/// instance made the call, and the instance's declaration.
type FollowedSlot = (InstanceSlot, Option<usize>, Declaration);

/// A call to follow: its callee, the entries it gives a pack, and the slot.
type FollowedCall = (Callee, Option<Vec<PackInput>>, usize);

#[derive(Clone, Debug)]
pub(crate) enum SelectedDemand {
    Read(bool),
    // Cached on Program, which can move between threads after analysis.
    Calls(Arc<[FollowedCall]>),
}

/// A deferred operator can select a body that only uses this value at run time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Demand {
    /// A key may be compared during source checking when its value is known.
    StoreKey,
    IfSelected,
    Always,
}

/// A known ordinary const input that participates in the instance identity.
#[derive(Clone, Debug)]
pub struct ConstInput {
    /// The parameter's position in its declaration, including configuration.
    pub slot: usize,
    /// The normalized value, independent of the caller's spelling or location.
    pub(crate) value: Expr,
    /// The identity of the value for both analyser and lowering keys.
    pub key: String,
    /// This call's store route proves this input fixed, independently of
    /// other calls of the same declaration.
    pub(crate) store_fixed: bool,
}

/// Two inputs are one where their slot and value are (GEN-13: "each value
/// one constant"); where each was written does not tell them apart.
impl PartialEq for ConstInput {
    fn eq(&self, other: &Self) -> bool {
        self.slot == other.slot && self.key == other.key && self.store_fixed == other.store_fixed
    }
}

/// The values analysis can use, and whether reading another hit its budget.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ReadInputs {
    pub(crate) values: Vec<ConstInput>,
    pub(crate) limit: Option<ConstInputFault>,
    /// A text the instance reads passed the budget, a conditional one
    /// included: a walk that makes the instance ends there (GEN-13).
    /// Lowering, which needs only `limit`, still writes the call.
    pub(crate) outgrown: bool,
}

/// Why a call's compile-time inputs could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstInputFault {
    /// The compiler cannot evaluate a required value here.
    Unread,
    /// Reading a required value exceeded the reader's traversal budget.
    ReaderLimit,
    /// A required value's text exceeded the instance argument budget.
    TextLimit,
}

/// Match the size bound used for a growing generic value argument (GEN-13).
const INPUT_BUDGET: usize = 1 << 16;
const INPUT_DEPTH: usize = 64;

/// Read a string for a source check without requiring the target to know it.
pub(crate) fn known_store_key(program: &Program, expression: &Expr) -> Option<String> {
    known_store_key_in(program, None, expression)
}

/// Read a string for a source check when the expression's owner is known.
pub(crate) fn known_store_key_in(
    program: &Program,
    owner: Option<OwnerId>,
    expression: &Expr,
) -> Option<String> {
    if program.is_runtime_store_key_in(owner, expression.at)
        && !program.proven_store_input(expression)
    {
        return None;
    }
    if let ExprKind::Literal(Value::Str(text)) = &expression.kind {
        return Some(text.clone());
    }
    let mut reader = Reader::new(program);
    reader.read_string_helpers = false;
    let read = reader.read(expression, INPUT_DEPTH, &[]).ok()?;
    match read.kind {
        ExprKind::Literal(Value::Str(text)) => Some(text),
        _ => None,
    }
}

impl Program {
    /// Keep store-only input provenance local to this making call's check.
    pub(crate) fn store_input_scope(
        &self,
        (module, declaration): Declaration,
        inputs: &[ConstInput],
    ) -> StoreInputScope<'_> {
        let mut context = StoreInputContext::default();
        if let Some(Detail::Callable(signature)) = self.modules[module].details.get(declaration) {
            context
                .fixed
                .extend(
                    inputs
                        .iter()
                        .filter(|input| input.store_fixed)
                        .filter_map(|input| {
                            signature
                                .parameters
                                .get(input.slot)
                                .map(|parameter| parameter.at)
                        }),
                );
            if !context.fixed.is_empty() {
                context.parameters.extend(
                    signature
                        .parameters
                        .iter()
                        .filter(|p| p.constant)
                        .map(|p| p.at),
                );
            }
        }
        let mut contexts = self.store_input_contexts.borrow_mut();
        let depth = contexts.len();
        contexts.push(context);
        StoreInputScope {
            contexts: &self.store_input_contexts,
            depth,
        }
    }

    /// Every parameter this reified expression reads is fixed on this route.
    fn proven_store_input(&self, value: &Expr) -> bool {
        let contexts = self.store_input_contexts.borrow();
        let Some(context) = contexts.last().filter(|context| !context.fixed.is_empty()) else {
            return false;
        };
        let mut found = false;
        let mut fixed = true;
        value.walk(&mut |part| {
            if let Some(parameter) = self.store_binding(part.at)
                && context.parameters.contains(parameter)
            {
                found = true;
                fixed &= context.fixed.contains(parameter);
            }
        });
        found && fixed
    }

    /// TIME-8: HIR crossing the public boundary carries locations only.
    /// Recover the occurrence from the owner's site index before lookup.
    pub(crate) fn store_binding(&self, at: Location) -> Option<&Location> {
        let store = &self.body_tree;
        store.owners.iter().find_map(|body| self.local_at(body, at))
    }

    /// UNIT-10: ask the resolver for the local at an exact HIR use.
    fn local_binding(&self, owner: OwnerId, at: Location) -> Option<&Location> {
        self.local_at(self.body_tree.owner(owner), at)
    }

    /// Equal-span wrappers can have no use. The index of a containing
    /// test can also return a site in one of its helper declarations.
    fn local_at(&self, body: &crate::body::OwnerBody, at: Location) -> Option<&Location> {
        let store = &self.body_tree;
        if store.files[body.key.file as usize].file != at.file {
            return None;
        }
        body.sites.all_at(at.span).find_map(|site| {
            let used = store.owner(site.owner).use_at(site.origin)?;
            match self.binding_of(site.owner, used)? {
                Binding::Local { at, .. } => Some(at),
                _ => None,
            }
        })
    }

    /// EXPR-16: resolve a range bound from its checked expression and known
    /// immutable locals using the same bounded constant reader as analysis.
    pub fn range_bound(&self, bound: &Expr, locals: &[(LocalId, Rc<Expr>)]) -> Option<i64> {
        match immediate_value(self, bound, &[], locals).ok()?.kind {
            ExprKind::Literal(Value::Int(value)) => Some(value),
            _ => None,
        }
    }

    /// Whether a compile-time check in this declaration needs const inputs.
    pub fn needs_const_inputs(&self, declaration: Declaration) -> bool {
        self.const_demands
            .get(&declaration)
            .is_some_and(|slots| slots.values().any(|demand| *demand != Demand::StoreKey))
    }

    /// The const inputs a resolved call must have to check its instance.
    /// The ordinary defaults come from the selected declaration or its operator.
    pub fn call_const_inputs(
        &self,
        callee: &Callee,
        arguments: &[Argument],
    ) -> Result<Vec<ConstInput>, ConstInputFault> {
        let known = self.read_const_inputs(callee, arguments, false);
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

    /// Analysis can check the known inputs even when another input remains
    /// unread. Lowering requires the complete set through `call_const_inputs`.
    pub(crate) fn known_const_inputs(&self, callee: &Callee, arguments: &[Argument]) -> ReadInputs {
        self.read_const_inputs(callee, arguments, true)
    }

    fn read_const_inputs(
        &self,
        callee: &Callee,
        arguments: &[Argument],
        check_store: bool,
    ) -> ReadInputs {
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
                if demand == Demand::StoreKey && !check_store {
                    return None;
                }
                // CAP-6/TIME-8: conditional discovery can supersede StoreKey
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
                // TIME-8: a key a cycle changes is the run's, on this route.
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
                } else if let Some(default) = self.inherited_configuration_default(callee, slot) {
                    if let Callee::Candidate {
                        operator,
                        operator_generics,
                        ..
                    } = callee
                        && let Some(Detail::Callable(public)) =
                            self.modules[operator.0].details.get(operator.1)
                    {
                        generics = public
                            .generics
                            .iter()
                            .zip(operator_generics)
                            .map(|(parameter, value)| (parameter.at, value))
                            .collect();
                    }
                    reader.read_input(&default.value, INPUT_DEPTH, &generics)?
                } else if let Some(default) = owner
                    .defaults
                    .get(declaration)
                    .and_then(|defaults| defaults.get(slot))
                    .and_then(Option::as_ref)
                {
                    reader.read_input(&default.value, INPUT_DEPTH, &generics)?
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
                // TIME-8: an input the call's text fixes keeps its proof
                // even where no route proof was needed; one at a location
                // a cycle changes is the run's on this route.
                let store_fixed = !runtime_given
                    && store_route
                        .as_ref()
                        .is_none_or(|route| route.fixed.contains(&slot));
                if store_fixed {
                    // Source instance identity includes the proof, not just the
                    // string: another route may read that string only at runtime.
                    key.insert_str(0, "fixed-store:");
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

    /// Follow a possible demand with the instance's types in place and its
    /// ordinary consts still unread. A forwarded value only enters the key
    /// if a selected candidate reads it, or selection remains unresolved.
    /// A call that gives packs is followed with their entries (FN-19), so
    /// the calls its forwarding body makes are the instance's own.
    fn instance_reads_const(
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

    fn remember_read(&self, mut parent: Option<usize>, paths: &[FollowedSlot]) {
        let mut cache = self.selected_const_demands.borrow_mut();
        while let Some(index) = parent {
            let (key, earlier, _) = &paths[index];
            cache.insert(key.clone(), SelectedDemand::Read(true));
            parent = *earlier;
        }
    }

    /// Read one concrete body for this slot and keep its direct demand edges.
    fn selected_const_calls(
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
            for argument in arguments
                .iter()
                .filter(|argument| reads_parameter(&argument.value))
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

struct Reader<'a> {
    program: &'a Program,
    /// Known values in a reached expression or a bounded helper body.
    locals: Option<&'a [(LocalId, Rc<Expr>)]>,
    steps_left: usize,
    text_left: usize,
    reading: Vec<(Declaration, Option<usize>)>,
    /// Completed proofs share this read's budget, never another read's.
    proven_helpers: HashSet<Declaration>,
    /// Successful bounded helper reads, shared across lexical frames.
    helper_reads: usize,
    read_string_helpers: bool,
}

/// Read a fixed projection for a check that needs its value (FN-1).
pub(crate) fn projection_value(
    program: &Program,
    expression: &Expr,
    generics: &[(Location, GenericArgument)],
) -> Result<Expr, ConstInputFault> {
    let generics: Vec<_> = generics
        .iter()
        .map(|(at, argument)| (*at, argument))
        .collect();
    Reader::new(program).read_input(expression, INPUT_DEPTH, &generics)
}

/// FMT-3, UNIT-13: extend pattern reading only through an admitted
/// module helper. Other previously unread expressions keep their
/// existing diagnostics and target boundary.
pub(crate) fn module_helper_pattern(
    program: &Program,
    expression: &Expr,
    generics: &[(Location, GenericArgument)],
) -> Result<Expr, ConstInputFault> {
    // FN-1: reading one helper does not make an enclosing runtime
    // expression a fixed format operand.
    if !crate::values::fixed_expression(expression, &|_| false) {
        return Err(ConstInputFault::Unread);
    }
    let generics: Vec<_> = generics
        .iter()
        .map(|(at, argument)| (*at, argument))
        .collect();
    let mut reader = Reader::new(program);
    let value = reader.read_input(expression, INPUT_DEPTH, &generics)?;
    if reader.helper_reads == 0 {
        return Err(ConstInputFault::Unread);
    }
    Ok(value)
}

/// Normalize a known value in an immediate anonymous call's lexical scope.
/// Preserve the usual builtin operation and reader budget checks.
pub(crate) fn immediate_value(
    program: &Program,
    expression: &Expr,
    generics: &[(Location, GenericArgument)],
    locals: &[(LocalId, Rc<Expr>)],
) -> Result<Expr, ConstInputFault> {
    let generics: Vec<_> = generics
        .iter()
        .map(|(at, argument)| (*at, argument))
        .collect();
    let mut reader = Reader::new(program);
    reader.locals = Some(locals);
    reader.read_string_helpers = false;
    reader.read(expression, INPUT_DEPTH, &generics)
}

impl<'a> Reader<'a> {
    fn new(program: &'a Program) -> Self {
        Self {
            program,
            locals: None,
            steps_left: INPUT_BUDGET,
            text_left: INPUT_BUDGET,
            reading: Vec::new(),
            proven_helpers: HashSet::new(),
            helper_reads: 0,
            read_string_helpers: true,
        }
    }

    /// Check the whole input that used a helper, not only the root
    /// visited by that helper (UNIT-13). Independent inputs retain
    /// their own helper-use test while sharing the existing budgets.
    fn read_input(
        &mut self,
        expression: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        let before = self.helper_reads;
        let value = self.read(expression, depth, generics)?;
        if self.helper_reads != before {
            let mut roots = Vec::new();
            expression.walk(&mut |value| match &value.kind {
                ExprKind::Constant {
                    module,
                    declaration,
                } => roots.push((*module, *declaration)),
                ExprKind::Call {
                    callee,
                    form: Form::Named,
                    ..
                } => {
                    if let Some(root) = callee.declaration() {
                        roots.push(root);
                    }
                }
                _ => {}
            });
            roots.sort_unstable();
            roots.dedup();
            for root in roots {
                self.helper_dependencies(root)?;
            }
        }
        Ok(value)
    }

    fn read_declaration(
        &mut self,
        declaration: Declaration,
        field: Option<usize>,
        value: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        let dependency = (declaration, field);
        if self.reading.contains(&dependency) {
            // UNIT-8 and UNIT-13 report these dependency cycles themselves.
            return Err(ConstInputFault::Unread);
        }
        self.reading.push(dependency);
        // A followed declaration has its own lexical local IDs (UNIT-7,
        // UNIT-13). The immediate call's bindings do not belong to it.
        let locals = self.locals;
        self.locals = locals.map(|_| &[][..]);
        let read = self.read(value, depth, generics);
        self.locals = locals;
        self.reading.pop();
        read
    }

    fn read(
        &mut self,
        expression: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        use ConstInputFault::{ReaderLimit, TextLimit, Unread};

        let next = depth.checked_sub(1).ok_or(ReaderLimit)?;
        self.steps_left = self.steps_left.checked_sub(1).ok_or(ReaderLimit)?;
        let kind = match &expression.kind {
            ExprKind::Literal(value) => {
                if let Value::Str(text) = value {
                    self.text_left = self.text_left.checked_sub(text.len()).ok_or(TextLimit)?;
                }
                ExprKind::Literal(value.clone())
            }
            ExprKind::EnumMember {
                module,
                declaration,
                member,
            } => ExprKind::EnumMember {
                module: *module,
                declaration: *declaration,
                member: *member,
            },
            ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                let locals = self.locals.ok_or(Unread)?;
                let (_, value) = locals.iter().find(|(id, _)| id == local).ok_or(Unread)?;
                return self.read(value, next, generics);
            }
            ExprKind::GenericValue { at, .. } => {
                let (_, GenericArgument::Constant(given)) = generics
                    .iter()
                    .find(|(parameter, _)| parameter == at)
                    .ok_or(Unread)?
                else {
                    return Err(Unread);
                };
                let value = given.value.literal().ok_or(Unread)?;
                if let Value::Str(text) = &value {
                    self.text_left = self.text_left.checked_sub(text.len()).ok_or(TextLimit)?;
                }
                ExprKind::Literal(value)
            }
            ExprKind::Constant {
                module,
                declaration,
            } => {
                let constant = self.program.modules[*module]
                    .constants
                    .get(*declaration)
                    .and_then(Option::as_ref)
                    .ok_or(Unread)?;
                return self.read_declaration(
                    (*module, *declaration),
                    None,
                    &constant.value,
                    next,
                    &[],
                );
            }
            ExprKind::Call {
                callee,
                arguments,
                form: Form::Named,
                ..
            } if self.read_string_helpers && expression.ty == Type::Scalar(Scalar::Str) => {
                // UNIT-13: extend only a module constant's helper, retaining
                // the established zero-argument sole-return read first.
                let module_helper = self.reading.iter().any(|&((module, declaration), field)| {
                    field.is_none()
                        && self.program.modules[module].declarations[declaration].kind
                            == crate::DeclarationKind::Constant
                });
                if !arguments.is_empty() {
                    return if module_helper {
                        self.string_helper(callee, arguments, next, generics)
                    } else {
                        Err(Unread)
                    };
                }
                // Match the existing format reader's single-return string
                // helpers. A general compile-time call is tracked separately.
                let (module, declaration) = callee.declaration().ok_or(Unread)?;
                let owner = &self.program.modules[module];
                if owner.declarations[declaration].kind
                    != crate::DeclarationKind::Function(Role::Value)
                {
                    return Err(Unread);
                }
                let Some(Detail::Callable(signature)) = owner.details.get(declaration) else {
                    return Err(Unread);
                };
                if !signature.generics.is_empty() || !signature.parameters.is_empty() {
                    return Err(Unread);
                }
                let body = owner
                    .bodies
                    .get(declaration)
                    .and_then(Option::as_ref)
                    .ok_or(Unread)?;
                let [
                    Stmt::Return {
                        value: Some(returned),
                        ..
                    },
                ] = body.statements.as_slice()
                else {
                    return if module_helper {
                        self.string_helper(callee, arguments, next, generics)
                    } else {
                        Err(Unread)
                    };
                };
                return self.read_declaration((module, declaration), None, returned, next, &[]);
            }
            ExprKind::Tuple(parts) | ExprKind::Sequence(parts)
                if matches!(expression.ty, Type::Tuple(_) | Type::List { .. }) =>
            {
                let parts = parts
                    .iter()
                    .map(|part| self.read(part, next, generics))
                    .collect::<Result<Vec<_>, _>>()?;
                if matches!(expression.kind, ExprKind::Tuple(_)) {
                    ExprKind::Tuple(parts)
                } else {
                    ExprKind::Sequence(parts)
                }
            }
            ExprKind::Pairs(entries) if matches!(expression.ty, Type::Dict { .. }) => {
                let entries = entries
                    .iter()
                    .map(|(key, value)| {
                        Ok((
                            self.read(key, next, generics)?,
                            self.read(value, next, generics)?,
                        ))
                    })
                    .collect::<Result<_, _>>()?;
                ExprKind::Pairs(entries)
            }
            ExprKind::Construct {
                module,
                declaration,
                arguments,
                ..
            } => {
                let Some(Detail::Struct(structure)) =
                    self.program.modules[*module].details.get(*declaration)
                else {
                    return Err(Unread);
                };
                let mut fields = Vec::with_capacity(structure.members.len());
                for (position, member) in structure.members.iter().enumerate() {
                    let value = if let Some(given) =
                        arguments.iter().find(|arg| arg.parameter == Some(position))
                    {
                        self.read(&given.value, next, generics)?
                    } else {
                        let default = member.default.ok_or(Unread)?;
                        let value = &self.program.modules[default.module]
                            .defaults
                            .get(default.declaration)
                            .and_then(|fields| fields.get(default.field))
                            .and_then(Option::as_ref)
                            .ok_or(Unread)?
                            .value;
                        self.read_declaration(
                            (default.module, default.declaration),
                            Some(default.field),
                            value,
                            next,
                            generics,
                        )?
                    };
                    fields.push(Argument {
                        parameter: Some(position),
                        pack: None,
                        value,
                    });
                }
                ExprKind::Construct {
                    module: *module,
                    declaration: *declaration,
                    arguments: fields,
                    infer_types: false,
                }
            }
            ExprKind::Field { base, member } => {
                let ExprKind::Construct { arguments, .. } = self.read(base, next, generics)?.kind
                else {
                    return Err(Unread);
                };
                arguments
                    .into_iter()
                    .find(|argument| argument.parameter == Some(*member))
                    .ok_or(Unread)?
                    .value
                    .kind
            }
            ExprKind::Index { base, index } => {
                // The bounded const-input reader normalizes tuples, lists and dictionaries.
                if matches!(base.ty, Type::Dict { .. }) {
                    self.dictionary_entry(base, index, next, generics)?.kind
                } else {
                    let ConstantValue::Int(position) = self.scalar(index, next, generics)? else {
                        return Err(Unread);
                    };
                    let position = usize::try_from(position).map_err(|_| Unread)?;
                    let (ExprKind::Tuple(entries) | ExprKind::Sequence(entries)) =
                        self.read(base, next, generics)?.kind
                    else {
                        return Err(Unread);
                    };
                    entries.into_iter().nth(position).ok_or(Unread)?.kind
                }
            }
            ExprKind::Widen(inner) => match self.scalar(inner, next, generics)? {
                ConstantValue::Int(value) => ExprKind::Literal(Value::Float(value as f64)),
                _ => return Err(Unread),
            },
            ExprKind::Block {
                statements,
                value: Some(value),
            } if statements.is_empty()
                || self.locals.is_some_and(|known| {
                    statements.iter().all(|statement| {
                        matches!(statement, Stmt::Declare { local, value: Some(_) }
                        if known.iter().any(|(id, _)| id == local))
                    })
                }) =>
            {
                // A known immutable declaration adds no effect to the
                // block's final expression (CTRL-10).
                return self.read(value, next, generics);
            }
            ExprKind::If {
                condition,
                then,
                otherwise,
                ..
            } => {
                let branch = match self.scalar(condition, next, generics)? {
                    ConstantValue::Bool(true) => then,
                    ConstantValue::Bool(false) => otherwise.as_ref().ok_or(Unread)?,
                    _ => return Err(Unread),
                };
                return self.read(branch, next, generics);
            }
            _ => return self.operation(expression, next, generics),
        };
        Ok(Expr {
            kind,
            at: expression.at,
            ty: expression.ty.clone(),
            category: ValueCategory::Value,
            widened: false,
        })
    }

    /// Read the straight-line string helper of a module constant (UNIT-13).
    /// Calls with effects, mutation, packs or generic bodies stay unread.
    fn string_helper(
        &mut self,
        callee: &Callee,
        arguments: &[Argument],
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        use ConstInputFault::{ReaderLimit, Unread};

        let (module, declaration) = callee.declaration().ok_or(Unread)?;
        let owner = &self.program.modules[module];
        if owner.declarations[declaration].kind != crate::DeclarationKind::Function(Role::Value)
            || self.reading.contains(&((module, declaration), None))
        {
            return Err(Unread);
        }
        let Some(Detail::Callable(signature)) = owner.details.get(declaration) else {
            return Err(Unread);
        };
        if !signature.generics.is_empty()
            || signature.parameters.len() != arguments.len()
            || signature
                .parameters
                .iter()
                .any(|p| p.var || p.reference || p.pack.is_some())
        {
            return Err(Unread);
        }
        let body = owner
            .bodies
            .get(declaration)
            .and_then(Option::as_ref)
            .ok_or(Unread)?;
        let Some((
            Stmt::Return {
                value: Some(returned),
                ..
            },
            statements,
        )) = body.statements.split_last()
        else {
            return Err(Unread);
        };
        if statements.iter().any(|statement| {
            !matches!(statement, Stmt::Declare { local, value: Some(_) }
                if body.locals.get(*local).is_some_and(|l| l.kind == crate::LocalKind::Let))
        }) {
            return Err(Unread);
        }
        let root = self
            .reading
            .iter()
            .find_map(|&((unit, member), field)| {
                (field.is_none()
                    && self.program.modules[unit].declarations[member].kind
                        == crate::DeclarationKind::Constant)
                    .then_some((unit, member))
            })
            .ok_or(Unread)?;
        self.helper_dependencies(root)?;
        let bindings = arguments.len().saturating_add(statements.len());
        if bindings > self.steps_left {
            return Err(ReaderLimit);
        }
        let mut locals = Vec::with_capacity(bindings);
        // Actual arguments belong to the caller. Normalize them before
        // installing the callee's independent LocalId namespace (UNIT-7).
        for argument in arguments {
            let slot = argument.parameter.ok_or(Unread)?;
            if argument.pack.is_some()
                || slot >= signature.parameters.len()
                || locals.iter().any(|(id, _)| *id == slot)
            {
                return Err(Unread);
            }
            locals.push((slot, Rc::new(self.read(&argument.value, depth, generics)?)));
        }
        self.reading.push(((module, declaration), None));
        let read = (|| {
            for statement in statements {
                self.steps_left = self.steps_left.checked_sub(1).ok_or(ReaderLimit)?;
                let Stmt::Declare {
                    local,
                    value: Some(value),
                } = statement
                else {
                    return Err(Unread);
                };
                let value = self.in_local_scope(value, depth, &locals)?;
                locals.push((*local, Rc::new(value)));
            }
            self.in_local_scope(returned, depth, &locals)
        })();
        self.reading.pop();
        if read.is_ok() {
            // Every call already spent a traversal step, bounding this count.
            self.helper_reads += 1;
        }
        read
    }

    /// UNIT-13 follows written dependencies, including an unselected branch.
    /// Prove only this reader's fixed helper subset; the final cycle pass
    /// still reports failures and handles the rest of the language.
    fn helper_dependencies(&mut self, root: Declaration) -> Result<(), ConstInputFault> {
        use ConstInputFault::{ReaderLimit, Unread};
        if self.proven_helpers.contains(&root) {
            return Ok(());
        }
        let mut active = HashSet::new();
        let mut done = HashSet::new();
        let mut pending = vec![(root, INPUT_DEPTH, false)];
        while let Some((declaration, depth, leaving)) = pending.pop() {
            if leaving {
                active.remove(&declaration);
                done.insert(declaration);
                continue;
            }
            if done.contains(&declaration) {
                continue;
            }
            if !active.insert(declaration) {
                return Err(Unread);
            }
            let next = depth.checked_sub(1).ok_or(ReaderLimit)?;
            self.steps_left = self.steps_left.checked_sub(1).ok_or(ReaderLimit)?;
            let dependencies = self.helper_edges(declaration)?;
            pending.push((declaration, depth, true));
            pending.extend(dependencies.into_iter().map(|dep| (dep, next, false)));
        }
        self.proven_helpers.insert(root);
        Ok(())
    }

    /// Gather only dependencies whose declaration and lexical body are fixed.
    fn helper_edges(
        &mut self,
        (module, declaration): Declaration,
    ) -> Result<Vec<Declaration>, ConstInputFault> {
        use ConstInputFault::{ReaderLimit, Unread};
        let program = self.program;
        let owner = &program.modules[module];
        let declared = &owner.declarations[declaration];
        // Nominal storage and implicit defaults have their own dependency
        // rules. This small helper reader does not prove those declarations.
        let opaque_type = |ty: &Type| {
            ty.any_part(
                &|part| {
                    matches!(
                        part,
                        Type::Named { .. }
                            | Type::Parameter { .. }
                            | Type::PackMember { .. }
                            | Type::Function(_)
                            | Type::Unknown
                    )
                },
                &|_| false,
            )
        };
        let (body, value, locals) = match &owner.details[declaration] {
            Detail::Constant(ty) if !opaque_type(ty) => {
                let value = owner
                    .constants
                    .get(declaration)
                    .and_then(Option::as_ref)
                    .ok_or(Unread)?;
                (None, Some(&value.value), value.locals.as_slice())
            }
            Detail::Callable(signature)
                if declared.kind == crate::DeclarationKind::Function(Role::Value)
                    && signature.generics.is_empty()
                    && signature.parameters.iter().all(|p| {
                        !p.var
                            && !p.reference
                            && p.pack.is_none()
                            && !p.has_default
                            && !opaque_type(&p.ty)
                    }) =>
            {
                let body = owner
                    .bodies
                    .get(declaration)
                    .and_then(Option::as_ref)
                    .ok_or(Unread)?;
                (Some(body), None, body.locals.as_slice())
            }
            _ => return Err(Unread),
        };
        if locals.iter().any(|local| opaque_type(&local.ty)) {
            return Err(Unread);
        }
        let mut dependencies = Vec::new();
        let mut fault = None;
        let mut visit = |value: &Expr| {
            let Some(remaining) = self.steps_left.checked_sub(1) else {
                fault = Some(ReaderLimit);
                return;
            };
            self.steps_left = remaining;
            if opaque_type(&value.ty) {
                fault = Some(Unread);
            }
            match &value.kind {
                ExprKind::Constant {
                    module,
                    declaration,
                } => dependencies.push((*module, *declaration)),
                ExprKind::Call {
                    callee,
                    form: Form::Named,
                    ..
                } => match callee.declaration() {
                    Some(called)
                        if program.modules[called.0].declarations[called.1].kind
                            == crate::DeclarationKind::Function(Role::Value) =>
                    {
                        dependencies.push(called)
                    }
                    _ => fault = Some(Unread),
                },
                ExprKind::Call { .. } if !builtin_operation(program, value) => fault = Some(Unread),
                _ => {}
            }
        };
        if let Some(body) = body {
            crate::hir::walk_statements(&body.statements, &mut visit);
        }
        if let Some(value) = value {
            value.walk(&mut visit);
        }
        if let Some(fault) = fault {
            return Err(fault);
        }
        // Resolved names also cover constant reads in local annotations and
        // other written positions not retained as expression operands.
        for (id, _, used) in owner.resolved_names() {
            if id != declared.typing_owner() {
                continue;
            }
            self.steps_left = self.steps_left.checked_sub(1).ok_or(ReaderLimit)?;
            if let Binding::Declarations {
                module,
                declarations,
            } = &used.binding
            {
                dependencies.extend(declarations.iter().filter_map(|&declaration| {
                    (program.modules[*module].declarations[declaration].kind
                        == crate::DeclarationKind::Constant)
                        .then_some((*module, declaration))
                }));
            }
        }
        dependencies.sort_unstable();
        dependencies.dedup();
        Ok(dependencies)
    }

    /// Borrow one lexical frame without resetting the shared reader budgets.
    fn in_local_scope(
        &mut self,
        expression: &Expr,
        depth: usize,
        locals: &[(LocalId, Rc<Expr>)],
    ) -> Result<Expr, ConstInputFault> {
        let mut scope = Reader {
            program: self.program,
            locals: Some(locals),
            steps_left: self.steps_left,
            text_left: self.text_left,
            reading: self.reading.clone(),
            proven_helpers: self.proven_helpers.clone(),
            helper_reads: self.helper_reads,
            read_string_helpers: self.read_string_helpers,
        };
        let read = scope.read(expression, depth, &[]);
        self.steps_left = scope.steps_left;
        self.text_left = scope.text_left;
        self.proven_helpers = scope.proven_helpers;
        self.helper_reads = scope.helper_reads;
        read
    }

    fn scalar(
        &mut self,
        value: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<ConstantValue, ConstInputFault> {
        match self.read(value, depth, generics)?.kind {
            ExprKind::Literal(literal) => Ok(literal.into()),
            _ => Err(ConstInputFault::Unread),
        }
    }

    /// A known ordinary dictionary supplies its last entry for a key
    /// (EXPR-7, EXPR-9). Missing or unknown keys supply no fixed value.
    fn dictionary_entry(
        &mut self,
        base: &Expr,
        index: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        use ConstInputFault::Unread;

        let ExprKind::Pairs(entries) = self.read(base, depth, generics)?.kind else {
            return Err(Unread);
        };
        let index = self.read(index, depth, generics)?;
        if index.ty == Type::Scalar(Scalar::Any) {
            return Err(Unread);
        }
        let mut wanted = String::new();
        key_value(&index, &mut wanted)?;
        let mut read = String::new();
        for (key, value) in entries.into_iter().rev() {
            if key.ty == index.ty {
                read.clear();
                key_value(&key, &mut read)?;
                if read == wanted {
                    return Ok(value);
                }
            }
        }
        Err(Unread)
    }

    fn operation(
        &mut self,
        value: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<Expr, ConstInputFault> {
        use ConstInputFault::Unread;

        if !builtin_operation(self.program, value) {
            return Err(Unread);
        }
        let calculated = if value.ty == Type::Scalar(Scalar::Str)
            && matches!(value.kind.binary(), Some((BinaryOperator::Add, _, _)))
        {
            ConstantValue::Str(self.concatenation(value, depth, generics)?)
        } else if let Some((operator, left, right)) = value.kind.binary() {
            let left = self.scalar(left, depth, generics)?;
            match (&left, operator) {
                (ConstantValue::Bool(false), BinaryOperator::And)
                | (ConstantValue::Bool(true), BinaryOperator::Or) => left,
                _ => crate::constant::combined(
                    operator,
                    &left,
                    &self.scalar(right, depth, generics)?,
                ),
            }
        } else if let Some((operator, operand)) = value.kind.unary() {
            crate::constant::negated_or_not(operator, &self.scalar(operand, depth, generics)?)
        } else {
            return Err(Unread);
        };
        Ok(Expr {
            kind: ExprKind::Literal(calculated.literal().ok_or(Unread)?),
            at: value.at,
            ty: value.ty.clone(),
            category: ValueCategory::Value,
            widened: false,
        })
    }

    /// The components of one joined pattern share the same depth budget.
    fn concatenation(
        &mut self,
        value: &Expr,
        depth: usize,
        generics: &[(Location, &GenericArgument)],
    ) -> Result<String, ConstInputFault> {
        let mut text = String::new();
        let mut pending = vec![value];
        while let Some(piece) = pending.pop() {
            if piece.ty == Type::Scalar(Scalar::Str)
                && builtin_operation(self.program, piece)
                && let Some((BinaryOperator::Add, left, right)) = piece.kind.binary()
            {
                self.steps_left = self
                    .steps_left
                    .checked_sub(1)
                    .ok_or(ConstInputFault::ReaderLimit)?;
                pending.extend([right, left]);
            } else {
                let ConstantValue::Str(piece) = self.scalar(piece, depth, generics)? else {
                    return Err(ConstInputFault::Unread);
                };
                text.push_str(&piece);
            }
        }
        Ok(text)
    }
}

/// A user's named candidate can run value code. Fold only the checked
/// builtin arithmetic and Core's OPS-12 comparison defaults, with no
/// opaque configuration operands or program-supplied overrides.
pub(crate) fn builtin_operation(program: &Program, value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Binary { .. } | ExprKind::Unary { .. } => true,
        ExprKind::Call {
            callee,
            form,
            arguments,
            ..
        } => {
            let arity = match form {
                Form::Binary(_) => 2,
                Form::Unary(_) => 1,
                Form::Named => return false,
            };
            if arguments.len() != arity {
                return false;
            }
            let Callee::Candidate {
                module,
                declaration,
                requirements,
                ..
            } = callee
            else {
                return false;
            };
            let comparison = match form {
                Form::Binary(
                    op @ (BinaryOperator::Equal
                    | BinaryOperator::NotEqual
                    | BinaryOperator::Less
                    | BinaryOperator::LessEqual
                    | BinaryOperator::Greater
                    | BinaryOperator::GreaterEqual),
                ) => Some(*op),
                _ => None,
            };
            is_builtin_candidate(
                program,
                *module,
                *declaration,
                requirements,
                comparison,
                &[],
                &mut Vec::new(),
            )
        }
        _ => false,
    }
}

/// True when `(module, declaration)` is Core's native value candidate,
/// or an HGL implementation in Core whose body and resolved requirements
/// implement Core's OPS-12 comparison semantics for `comparison`.
fn is_builtin_candidate(
    program: &Program,
    module: usize,
    declaration: usize,
    requirements: &[Answer],
    comparison: Option<BinaryOperator>,
    supplied_slots: &[usize],
    visiting: &mut Vec<usize>,
) -> bool {
    let Some(core) = program.core() else {
        return false;
    };
    if module != core || visiting.contains(&declaration) {
        return false;
    }
    let owner = &program.modules[core];
    let Some(declared) = owner.declarations.get(declaration) else {
        return false;
    };
    match declared.kind {
        crate::DeclarationKind::NativeCandidate(Role::Value, Some(operator)) => {
            operator.module == core
                && owner
                    .declarations
                    .get(operator.declaration)
                    .is_some_and(|op| comparison.is_none_or(|wanted| op.name == wanted.identity()))
                && comparison.is_none_or(|_| {
                    exact_comparison_omitted_defaults(program, core, declaration, supplied_slots)
                })
                && requirements.iter().all(|answer| {
                    matches!(
                        answer,
                        Answer::Candidate {
                            module,
                            declaration,
                            requirements,
                            ..
                        } if is_builtin_candidate(program, *module, *declaration, requirements, None, &[], visiting)
                    )
                })
        }
        crate::DeclarationKind::Implementation(Role::Value, Some(operator)) => {
            let Some(op) = comparison.filter(|op| {
                matches!(
                    op,
                    BinaryOperator::Equal
                        | BinaryOperator::NotEqual
                        | BinaryOperator::Less
                        | BinaryOperator::LessEqual
                        | BinaryOperator::Greater
                        | BinaryOperator::GreaterEqual
                )
            }) else {
                return false;
            };
            if operator.module != core
                || owner
                    .declarations
                    .get(operator.declaration)
                    .is_none_or(|decl| decl.name != op.identity())
                || !exact_comparison_omitted_defaults(program, core, declaration, supplied_slots)
            {
                return false;
            }
            visiting.push(declaration);
            let recognized = is_builtin_comparison_body(
                program,
                core,
                declaration,
                requirements,
                op,
                visiting,
            );
            visiting.pop();
            recognized
        }
        _ => false,
    }
}

/// Positional `(lhs, rhs)` slots of a binary comparison candidate; all
/// remaining parameters must be optional scalar defaults.
fn comparison_operand_slots(signature: &Signature) -> Option<(usize, usize)> {
    let mut positional = Vec::new();
    for (index, parameter) in signature.parameters.iter().enumerate() {
        if parameter.var || parameter.reference || parameter.pack.is_some() {
            return None;
        }
        if !parameter.configuration && !parameter.has_default {
            positional.push(index);
        } else if !parameter.has_default {
            return None;
        }
    }
    match positional.as_slice() {
        [lhs, rhs] => Some((*lhs, *rhs)),
        _ => None,
    }
}

/// True when every omitted non-operand option of `(core, declaration)` keeps
/// its exact comparison default (`0.0` for `abs`/`rel`, `false` for `utc`).
fn exact_comparison_omitted_defaults(
    program: &Program,
    core: usize,
    declaration: usize,
    supplied_slots: &[usize],
) -> bool {
    let owner = &program.modules[core];
    let Some(Detail::Callable(signature)) = owner.details.get(declaration) else {
        return false;
    };
    let Some((lhs, rhs)) = comparison_operand_slots(signature) else {
        return false;
    };
    signature.parameters.iter().enumerate().all(|(slot, _)| {
        slot == lhs
            || slot == rhs
            || supplied_slots.contains(&slot)
            || exact_comparison_default(program, core, declaration, slot)
    })
}

/// True when an optional parameter default preserves exact unconfigured
/// comparison semantics (`0.0` for `abs`/`rel`, `false` for `utc`).
fn exact_comparison_default(
    program: &Program,
    core: usize,
    declaration: usize,
    slot: usize,
) -> bool {
    let owner = &program.modules[core];
    let Some(Detail::Callable(signature)) = owner.details.get(declaration) else {
        return false;
    };
    let Some(parameter) = signature.parameters.get(slot) else {
        return false;
    };
    let Some(default) = owner
        .defaults
        .get(declaration)
        .and_then(|defaults| defaults.get(slot))
        .and_then(Option::as_ref)
    else {
        return false;
    };
    match (parameter.name.as_str(), &default.value.kind) {
        ("abs" | "rel", ExprKind::Literal(Value::Float(value))) => *value == 0.0,
        ("utc", ExprKind::Literal(Value::Bool(value))) => !*value,
        _ => false,
    }
}

/// Resolve a direct or required callee inside Core's HGL candidate body.
fn resolve_inner_callee<'a>(
    program: &'a Program,
    core: usize,
    callee: &'a Callee,
    requirements: &'a [Answer],
    expected_operator: &'static str,
) -> Option<(usize, &'a [Answer])> {
    let owner = &program.modules[core];
    match callee {
        Callee::Candidate {
            operator,
            module,
            declaration,
            requirements,
            ..
        } if *module == core
            && operator.0 == core
            && owner
                .declarations
                .get(operator.1)
                .is_some_and(|decl| decl.name == expected_operator) =>
        {
            Some((*declaration, requirements.as_slice()))
        }
        Callee::Required {
            operator,
            requirement,
            ..
        } if operator.0 == core
            && owner
                .declarations
                .get(operator.1)
                .is_some_and(|decl| decl.name == expected_operator) =>
        {
            let Some(Answer::Candidate {
                module,
                declaration,
                requirements,
                ..
            }) = requirements.get(*requirement)
            else {
                return None;
            };
            (*module == core).then_some((*declaration, requirements.as_slice()))
        }
        _ => None,
    }
}

/// True when `body` of `(core, declaration)` matches Core's OPS-12 comparison
/// semantics for `op` and all its resolved requirements stay in Core.
fn is_builtin_comparison_body(
    program: &Program,
    core: usize,
    declaration: usize,
    requirements: &[Answer],
    op: BinaryOperator,
    visiting: &mut Vec<usize>,
) -> bool {
    let owner = &program.modules[core];
    let Some(Detail::Callable(signature)) = owner.details.get(declaration) else {
        return false;
    };
    let Some(body) = owner.bodies.get(declaration).and_then(Option::as_ref) else {
        return false;
    };
    let Some((lhs, rhs)) = comparison_operand_slots(signature) else {
        return false;
    };
    if requirements
        .iter()
        .any(|answer| !matches!(answer, Answer::Candidate { module, .. } if *module == core))
    {
        return false;
    }

    match (op, body.statements.as_slice()) {
        (
            BinaryOperator::Equal | BinaryOperator::Less | BinaryOperator::Greater,
            [
                Stmt::Return {
                    value: Some(expr), ..
                },
            ],
        ) => {
            let expected = match op {
                BinaryOperator::Equal => "equivalent",
                BinaryOperator::Less => "less",
                BinaryOperator::Greater => "greater",
                _ => unreachable!(),
            };
            if cmp_outcome_member_check(program, core, expr, |target| {
                is_cmp_outcome_of_compare(program, core, target, lhs, rhs, requirements, visiting)
            }) == Some(expected)
            {
                return true;
            }
            op == BinaryOperator::Equal
                && is_forwarded_comparison_call(
                    program,
                    core,
                    declaration,
                    signature,
                    expr,
                    (lhs, rhs),
                    BinaryOperator::Equal,
                    true,
                    requirements,
                    visiting,
                )
        }
        (
            BinaryOperator::LessEqual | BinaryOperator::GreaterEqual,
            [
                Stmt::Declare {
                    local: outcome,
                    value: Some(init),
                },
                Stmt::Return {
                    value: Some(expr), ..
                },
            ],
        ) => {
            if !is_cmp_outcome_of_compare(program, core, init, lhs, rhs, requirements, visiting) {
                return false;
            }
            let Some((BinaryOperator::Or, left, right)) = expr.kind.binary() else {
                return false;
            };
            let is_outcome = |target: &Expr| matches!(target.kind, ExprKind::Local(id) | ExprKind::Narrowed(id) if id == *outcome);
            let first = cmp_outcome_member_check(program, core, left, is_outcome);
            let second = cmp_outcome_member_check(program, core, right, is_outcome);
            let expected_order = if op == BinaryOperator::LessEqual {
                "less"
            } else {
                "greater"
            };
            matches!(
                (first, second),
                (Some(a), Some("equivalent")) if a == expected_order
            ) || matches!(
                (first, second),
                (Some("equivalent"), Some(b)) if b == expected_order
            )
        }
        (
            BinaryOperator::NotEqual,
            [
                Stmt::Return {
                    value: Some(expr), ..
                },
            ],
        ) => {
            if let Some((UnaryOperator::Not, operand)) = expr.kind.unary()
                && matches!(expr.kind, ExprKind::Unary { .. })
                && is_forwarded_comparison_call(
                    program,
                    core,
                    declaration,
                    signature,
                    operand,
                    (lhs, rhs),
                    BinaryOperator::Equal,
                    true,
                    requirements,
                    visiting,
                )
            {
                return true;
            }
            is_forwarded_comparison_call(
                program,
                core,
                declaration,
                signature,
                expr,
                (lhs, rhs),
                BinaryOperator::NotEqual,
                true,
                requirements,
                visiting,
            )
        }
        _ => false,
    }
}

/// Unwrap Core's unexported `cmp_outcome_number(arg)` call.
fn cmp_outcome_number_arg<'a>(program: &Program, core: usize, expr: &'a Expr) -> Option<&'a Expr> {
    let owner = &program.modules[core];
    let ExprKind::Call {
        callee:
            Callee::Function {
                module,
                declaration,
                ..
            },
        form: Form::Named,
        arguments,
        ..
    } = &expr.kind
    else {
        return None;
    };
    if *module != core {
        return None;
    }
    let [arg] = arguments.as_slice() else {
        return None;
    };
    let declared = owner.declarations.get(*declaration)?;
    (declared.kind == crate::DeclarationKind::NativeFunction(Role::Value)
        && declared.name == "cmp_outcome_number")
        .then_some(&arg.value)
}

/// Match `cmp_outcome_number(CmpResult.<member>)` and return `<member>`.
fn cmp_result_member_name<'a>(program: &'a Program, core: usize, expr: &Expr) -> Option<&'a str> {
    let arg = cmp_outcome_number_arg(program, core, expr)?;
    let ExprKind::EnumMember {
        module,
        declaration,
        member,
    } = &arg.kind
    else {
        return None;
    };
    if *module != core {
        return None;
    }
    let owner = &program.modules[core];
    if owner
        .declarations
        .get(*declaration)
        .is_none_or(|decl| decl.name != "CmpResult")
    {
        return None;
    }
    let Some(Detail::Enum(enum_ty)) = owner.details.get(*declaration) else {
        return None;
    };
    enum_ty
        .members
        .get(*member)
        .map(|entry| entry.name.as_str())
}

/// Match `target == cmp_outcome_number(CmpResult.<member>)` (in either order)
/// using Core's native `eq_` on `i64`.
fn cmp_outcome_member_check<'a>(
    program: &'a Program,
    core: usize,
    expr: &Expr,
    mut is_target: impl FnMut(&Expr) -> bool,
) -> Option<&'a str> {
    let owner = &program.modules[core];
    let ExprKind::Call {
        callee:
            Callee::Candidate {
                module,
                declaration,
                requirements,
                ..
            },
        form: Form::Binary(BinaryOperator::Equal),
        arguments,
        ..
    } = &expr.kind
    else {
        return None;
    };
    let [left, right] = arguments.as_slice() else {
        return None;
    };
    if *module != core
        || !requirements.is_empty()
        || !exact_comparison_omitted_defaults(program, core, *declaration, &[])
        || !owner.declarations.get(*declaration).is_some_and(|decl| {
            matches!(
                decl.kind,
                crate::DeclarationKind::NativeCandidate(Role::Value, Some(op))
                    if op.module == core
                        && owner
                            .declarations
                            .get(op.declaration)
                            .is_some_and(|op_decl| op_decl.name == "eq_")
            )
        })
    {
        return None;
    }
    if is_target(&left.value) {
        cmp_result_member_name(program, core, &right.value)
    } else if is_target(&right.value) {
        cmp_result_member_name(program, core, &left.value)
    } else {
        None
    }
}

/// Match `cmp_outcome_number(compare_(lhs, rhs))` calling Core's native `compare_`.
fn is_cmp_outcome_of_compare(
    program: &Program,
    core: usize,
    expr: &Expr,
    lhs: usize,
    rhs: usize,
    requirements: &[Answer],
    visiting: &mut Vec<usize>,
) -> bool {
    let Some(compare_expr) = cmp_outcome_number_arg(program, core, expr) else {
        return false;
    };
    let ExprKind::Call {
        callee, arguments, ..
    } = &compare_expr.kind
    else {
        return false;
    };
    let Some((callee_decl, callee_reqs)) =
        resolve_inner_callee(program, core, callee, requirements, "compare_")
    else {
        return false;
    };
    let owner = &program.modules[core];
    if !owner.declarations.get(callee_decl).is_some_and(|decl| {
        matches!(
            decl.kind,
            crate::DeclarationKind::NativeCandidate(Role::Value, Some(op))
                if op.module == core
                    && owner
                        .declarations
                        .get(op.declaration)
                        .is_some_and(|op_decl| op_decl.name == "compare_")
        )
    }) || !callee_reqs.iter().all(|answer| {
        matches!(
            answer,
            Answer::Candidate {
                module,
                declaration,
                requirements,
                ..
            } if is_builtin_candidate(program, *module, *declaration, requirements, None, &[], visiting)
        )
    }) {
        return false;
    }
    let Some(Detail::Callable(inner_sig)) = owner.details.get(callee_decl) else {
        return false;
    };
    let Some((inner_lhs, inner_rhs)) = comparison_operand_slots(inner_sig) else {
        return false;
    };
    let [first, second] = arguments.as_slice() else {
        return false;
    };
    first.parameter == Some(inner_lhs)
        && second.parameter == Some(inner_rhs)
        && matches!(first.value.kind, ExprKind::Local(id) | ExprKind::Narrowed(id) if id == lhs)
        && matches!(second.value.kind, ExprKind::Local(id) | ExprKind::Narrowed(id) if id == rhs)
}

/// Match a forwarding call `eq_(lhs, rhs, ...)` or `ne_(rhs, lhs, ...)`
/// whose forwarded and omitted defaults stay exact and whose target stays builtin.
#[allow(clippy::too_many_arguments)]
fn is_forwarded_comparison_call(
    program: &Program,
    core: usize,
    outer_declaration: usize,
    outer_signature: &Signature,
    expr: &Expr,
    (lhs, rhs): (usize, usize),
    inner_op: BinaryOperator,
    allow_swap: bool,
    requirements: &[Answer],
    visiting: &mut Vec<usize>,
) -> bool {
    let ExprKind::Call {
        callee, arguments, ..
    } = &expr.kind
    else {
        return false;
    };
    let Some((callee_decl, callee_reqs)) =
        resolve_inner_callee(program, core, callee, requirements, inner_op.identity())
    else {
        return false;
    };
    let owner = &program.modules[core];
    let Some(Detail::Callable(inner_sig)) = owner.details.get(callee_decl) else {
        return false;
    };
    let Some((inner_lhs, inner_rhs)) = comparison_operand_slots(inner_sig) else {
        return false;
    };
    let mut given_lhs = None;
    let mut given_rhs = None;
    let mut supplied_slots = Vec::new();
    for argument in arguments {
        let Some(slot) = argument.parameter else {
            return false;
        };
        let (ExprKind::Local(local) | ExprKind::Narrowed(local)) = argument.value.kind else {
            return false;
        };
        if slot == inner_lhs {
            if given_lhs.replace(local).is_some() {
                return false;
            }
        } else if slot == inner_rhs {
            if given_rhs.replace(local).is_some() {
                return false;
            }
        } else {
            let Some(outer_param) = outer_signature.parameters.get(local) else {
                return false;
            };
            let Some(inner_param) = inner_sig.parameters.get(slot) else {
                return false;
            };
            if outer_param.name != inner_param.name
                || !exact_comparison_default(program, core, outer_declaration, local)
                || supplied_slots.contains(&slot)
            {
                return false;
            }
            supplied_slots.push(slot);
        }
    }
    let valid_operands = matches!(
        (given_lhs, given_rhs),
        (Some(a), Some(b)) if (a == lhs && b == rhs) || (allow_swap && a == rhs && b == lhs)
    );
    valid_operands
        && is_builtin_candidate(
            program,
            core,
            callee_decl,
            callee_reqs,
            Some(inner_op),
            &supplied_slots,
            visiting,
        )
}

/// Write keys from normalized values. Brackets frame lists, tuples and named
/// structures without repeatedly escaping a nested part's text. A dictionary
/// keeps the last value for each encoded key, then sorts and length-frames its
/// entries, making their boundaries and order independent of the source.
fn key_value(value: &Expr, output: &mut String) -> Result<(), ConstInputFault> {
    use ConstInputFault::Unread;
    use std::fmt::Write;

    let parts = match &value.kind {
        ExprKind::Literal(Value::Str(text)) => {
            let _ = write!(output, "str:{}:", text.len());
            output.push_str(text);
            return Ok(());
        }
        ExprKind::Literal(Value::Float(value)) => {
            let _ = write!(output, "f64:{:016x}", value.to_bits());
            return Ok(());
        }
        ExprKind::Literal(value) => {
            output.push_str(&ConstantValue::from(value.clone()).key().ok_or(Unread)?);
            return Ok(());
        }
        ExprKind::EnumMember {
            module,
            declaration,
            member,
        } => {
            let _ = write!(output, "enum({module},{declaration},{member})");
            return Ok(());
        }
        ExprKind::Tuple(parts) => {
            output.push_str("tuple[");
            parts
        }
        ExprKind::Sequence(parts) => {
            output.push_str("list[");
            parts
        }
        ExprKind::Pairs(entries) if matches!(value.ty, Type::Dict { .. }) => {
            let mut normalized = BTreeMap::new();
            for (key, value) in entries {
                let mut key_text = String::new();
                key_value(key, &mut key_text)?;
                let mut value_text = String::new();
                key_value(value, &mut value_text)?;
                normalized.insert(key_text, value_text);
            }
            output.push_str("dict[");
            for (key, value) in normalized {
                let length = key.len() + 1 + value.len();
                let _ = write!(output, "{length}:{key}:{value}");
            }
            output.push(']');
            return Ok(());
        }
        ExprKind::Construct {
            module,
            declaration,
            arguments,
            ..
        } => {
            let _ = write!(output, "struct({module},{declaration})[");
            for argument in arguments {
                key_value(&argument.value, output)?;
                output.push(',');
            }
            output.push(']');
            return Ok(());
        }
        _ => return Err(Unread),
    };
    for part in parts {
        key_value(part, output)?;
        output.push(',');
    }
    output.push(']');
    Ok(())
}

/// Follow demand for a compile-time value back through its call arguments.
pub(crate) fn demands(
    program: &Program,
) -> (
    Demands,
    HashSet<TermKey>,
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
                    // TIME-8: a call an instance resolves reaches each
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
                    store_calls.record(program, caller, signature, called, target, argument_for);
                    for argument in arguments {
                        if let Some(key) = program.term_key_at(owner, argument.value.at) {
                            slots_read(&argument.value, scope, &slots, |slot| {
                                store_arguments.entry(key).or_default().push((caller, slot));
                            });
                        }
                    }
                }
                if let Some(renderer) = formatting::renderer(program, callee)
                    && let Some(pattern) =
                        formatting::argument(renderer.signature, arguments, "fmt_str")
                {
                    read_compile_time_value(&pattern.value, Demand::Always);
                }
                if let Some(key) = program.store_key_argument(callee, arguments) {
                    read_compile_time_value(key, Demand::StoreKey);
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
            };
            crate::values::walk_body_calls(body, &mut visit_call);
            if let Some(lines) = &lines {
                crate::values::walk_body_calls(lines, &mut visit_call);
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
    // operation or in the argument that hands it to a helper (TIME-8).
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
    (required, runtime_store_keys, generic_reads, changing)
}

fn names_generic_value(value: &Expr) -> bool {
    let mut reads = false;
    value.walk(&mut |value| reads |= matches!(value.kind, ExprKind::GenericValue { .. }));
    reads
}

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
/// expressions can name one value before the first edge of a cycle (TIME-8).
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
        (ExprKind::Widen(a), ExprKind::Widen(b)) => same(a, b),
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
/// TIME-8), without evaluating helpers. Unread values retain structural proof.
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
    for _ in 0..INPUT_DEPTH {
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
    None
}

/// TIME-8 follows the calls an instance makes, not all candidates of the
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
                crate::values::walk_body_calls(body, &mut |call| {
                    if let ExprKind::Call { callee, .. } = &call.kind
                        && let Some(called) = callee.declaration()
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
                for body in unit.test_bodies.iter().flatten().chain(&unit.store_body) {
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
        crate::values::walk_body_calls(body, &mut |call| {
            if let ExprKind::Call { callee, .. } = &call.kind {
                needed |= callee
                    .declaration()
                    .is_some_and(|called| self.relevant.contains(&called));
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
        crate::values::walk_body_calls(body, &mut |call| {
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

    /// Recursive components of this call graph (TIME-8).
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
    /// (TIME-8): one the cycle's calls compute or give anew, one that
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
/// hand it on unchanged (TIME-8: "where it is another `const` parameter,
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

#[cfg(test)]
mod tests {
    use crate::body::tests::analyse_files;
    use hgl_diagnostics::Diagnostics;
    use hgl_source::SourceMap;

    use super::*;

    /// UNIT-13's bounded helper reads have the same support boundary on
    /// every check; another check must not have prepaid their proof work.
    #[test]
    fn module_helper_read_budgets_do_not_depend_on_previous_checks() {
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let file = sources.add("m.hgl", "module m\nconst fn pattern(s: str) -> str {\nlet text = s\nreturn text\n}\nconst P: str = pattern(\"{}\")\n").unwrap();
        let program = analyse_files(&sources, &[file], &mut diagnostics);
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        let declaration = program.modules[0].scope["P"][0];
        let value = Expr {
            kind: ExprKind::Constant {
                module: 0,
                declaration,
            },
            at: program.modules[0].declarations[declaration].at,
            ty: Type::Scalar(Scalar::Str),
            category: ValueCategory::Value,
            widened: false,
        };
        let read = |budget| {
            let mut reader = Reader::new(&program);
            reader.steps_left = budget;
            let value = reader.read_input(&value, INPUT_DEPTH, &[]);
            (value, budget - reader.steps_left)
        };
        let (first, spent) = read(INPUT_BUDGET);
        assert!(
            matches!(first.unwrap().kind, ExprKind::Literal(Value::Str(ref text)) if text == "{}")
        );
        assert_eq!(read(INPUT_BUDGET).1, spent);
        for _ in 0..2 {
            assert_eq!(read(spent - 1).0, Err(ConstInputFault::ReaderLimit));
            assert!(read(spent).0.is_ok());
        }
    }

    /// Equal composite values have the same identity even when their named
    /// fields are given in a different order. Floating keys keep their bits.
    #[test]
    fn const_keys_compare_normalized_parts() {
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let file = sources
            .add(
                "m.hgl",
                r#"module m
struct Settings {
    part: tuple<str, f64>
    count: i64
}
const A: Settings = Settings(part: ("a", 0.0), count: 1)
const B: Settings = Settings(count: 1, part: ("a", 0.0))
const C: Settings = Settings(part: ("a", -0.0), count: 1)
"#,
            )
            .unwrap();
        let program = analyse_files(&sources, &[file], &mut diagnostics);
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        let key = |name: &str| {
            let module = &program.modules[0];
            let declaration = module.scope[name][0];
            let constant = module.constants[declaration].as_ref().unwrap();
            let mut reader = Reader::new(&program);
            let value = reader.read(&constant.value, INPUT_DEPTH, &[]).unwrap();
            let mut output = String::new();
            key_value(&value, &mut output).unwrap();
            output
        };
        assert_eq!(key("A"), key("B"));
        assert_ne!(key("A"), key("C"));
    }

    /// GEN-13 and EXPR-9: dictionary instance keys separate each key from
    /// its value, keep only the last write and ignore distinct-entry order (#761).
    #[test]
    fn const_dictionary_keys_delimit_entries_and_ignore_pair_order() {
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let file = sources
            .add(
                "m.hgl",
                r#"module m
const A: dict<i64, i64> = [1: 23, 12: 34]
const B: dict<i64, i64> = [12: 3, 1: 234]
const C: dict<i64, i64> = [1: 2, 3: 4]
const D: dict<i64, i64> = [3: 4, 1: 2]
"#,
            )
            .unwrap();
        let program = analyse_files(&sources, &[file], &mut diagnostics);
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        let key = |name: &str| {
            let module = &program.modules[0];
            let declaration = module.scope[name][0];
            let constant = module.constants[declaration].as_ref().unwrap();
            let mut reader = Reader::new(&program);
            let value = reader.read(&constant.value, INPUT_DEPTH, &[]).unwrap();
            let mut output = String::new();
            key_value(&value, &mut output).unwrap();
            output
        };
        assert_ne!(key("A"), key("B"));
        assert_eq!(key("C"), key("D"));

        let at = program.modules[0].declarations[0].at;
        let integer = |number| Expr {
            kind: ExprKind::Literal(Value::Int(number)),
            at,
            ty: Type::Scalar(Scalar::I64),
            category: ValueCategory::Value,
            widened: false,
        };
        let dictionary_type = Type::Dict {
            key: Box::new(Type::Scalar(Scalar::I64)),
            value: Box::new(Type::Scalar(Scalar::I64)),
        };
        let dictionary = |entries: &[(i64, i64)]| Expr {
            kind: ExprKind::Pairs(
                entries
                    .iter()
                    .map(|&(key, value)| (integer(key), integer(value)))
                    .collect(),
            ),
            at,
            ty: dictionary_type.clone(),
            category: ValueCategory::Value,
            widened: false,
        };
        let key_of = |value: &Expr| {
            let mut output = String::new();
            key_value(value, &mut output).unwrap();
            output
        };
        let overwritten = dictionary(&[(1, 2), (1, 3)]);
        let opposite = dictionary(&[(1, 3), (1, 2)]);
        assert_ne!(key_of(&overwritten), key_of(&opposite));
        assert_eq!(key_of(&overwritten), key_of(&dictionary(&[(1, 3)])));

        let overwritten = dictionary(&[(1, 2), (1, 3), (3, 4)]);
        let normalized = dictionary(&[(3, 4), (1, 3)]);
        let pattern = Expr {
            kind: ExprKind::Literal(Value::Str("{}".to_owned())),
            at,
            ty: Type::Scalar(Scalar::Str),
            category: ValueCategory::Value,
            widened: false,
        };
        let outer = Expr {
            kind: ExprKind::Pairs(vec![(overwritten, pattern)]),
            at,
            ty: Type::Dict {
                key: Box::new(dictionary_type),
                value: Box::new(Type::Scalar(Scalar::Str)),
            },
            category: ValueCategory::Value,
            widened: false,
        };
        let found = Reader::new(&program)
            .dictionary_entry(&outer, &normalized, INPUT_DEPTH, &[])
            .unwrap();
        assert!(matches!(found.kind, ExprKind::Literal(Value::Str(text)) if text == "{}"));
    }

    /// OPS-12: Core comparison defaults count as built-in only when every
    /// required candidate in their chain also stays inside Core.
    #[test]
    fn core_comparison_defaults_require_core_answers() {
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let mut files: Vec<_> = crate::CORE_FILES
            .iter()
            .map(|&(name, text)| sources.add(name, text).unwrap())
            .collect();
        let file = sources
            .add(
                "m.hgl",
                r#"module m
struct Box {
    value: i64
}
impl const fn compare_(lhs: Box, rhs: Box) -> CmpResult => .equivalent
const OK: bool = 1.0 == 1
"#,
            )
            .unwrap();
        files.push(file);
        let program = analyse_files(&sources, &files, &mut diagnostics);
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");

        let core = program.core().expect("core module");
        let user_module = program
            .modules
            .iter()
            .position(|module| module.path == "m")
            .expect("user module");
        let eq_op = program.modules[core].scope["eq_"][0];
        let eq_impl = program.modules[core]
            .declarations
            .iter()
            .position(|decl| {
                matches!(
                    decl.kind,
                    crate::DeclarationKind::Implementation(Role::Value, Some(op))
                        if op.module == core && op.declaration == eq_op
                )
            })
            .expect("core eq_ implementation");
        let add_op = program.modules[core].scope["add_"][0];
        let add_impl = program.modules[core]
            .declarations
            .iter()
            .position(|decl| {
                matches!(
                    decl.kind,
                    crate::DeclarationKind::Implementation(Role::Value, Some(op))
                        if op.module == core && op.declaration == add_op
                )
            })
            .expect("core add_ implementation");
        let compare_op = program.modules[core].scope["compare_"][0];
        let core_compare = program.modules[core]
            .declarations
            .iter()
            .position(|decl| {
                matches!(
                    decl.kind,
                    crate::DeclarationKind::NativeCandidate(Role::Value, Some(op))
                        if op.module == core && op.declaration == compare_op
                )
            })
            .expect("core native compare_");
        let user_compare = program.modules[user_module]
            .declarations
            .iter()
            .position(|decl| {
                matches!(
                    decl.kind,
                    crate::DeclarationKind::Implementation(Role::Value, Some(op))
                        if op.module == core && op.declaration == compare_op
                )
            })
            .expect("user compare_");

        let core_answer = Answer::Candidate {
            operator: (core, compare_op),
            module: core,
            declaration: core_compare,
            generics: Vec::new(),
            type_packs: Vec::new(),
            requirements: Vec::new(),
        };
        let user_answer = Answer::Candidate {
            operator: (core, compare_op),
            module: user_module,
            declaration: user_compare,
            generics: Vec::new(),
            type_packs: Vec::new(),
            requirements: Vec::new(),
        };

        assert!(is_builtin_candidate(
            &program,
            core,
            eq_impl,
            &[core_answer],
            Some(BinaryOperator::Equal),
            &[],
            &mut Vec::new(),
        ));
        assert!(!is_builtin_candidate(
            &program,
            core,
            eq_impl,
            &[user_answer],
            Some(BinaryOperator::Equal),
            &[],
            &mut Vec::new(),
        ));
        assert!(!is_builtin_candidate(
            &program,
            core,
            eq_impl,
            &[Answer::Stated(0)],
            Some(BinaryOperator::Equal),
            &[],
            &mut Vec::new(),
        ));
        assert!(!is_builtin_candidate(
            &program,
            core,
            eq_impl,
            &[Answer::Unread],
            Some(BinaryOperator::Equal),
            &[],
            &mut Vec::new(),
        ));
        assert!(!is_builtin_candidate(
            &program,
            core,
            add_impl,
            &[],
            None,
            &[],
            &mut Vec::new(),
        ));

        let foreign_call = Expr {
            kind: ExprKind::Call {
                callee: Callee::Function {
                    module: user_module,
                    declaration: program.modules[core].declarations.len() + 10,
                    generics: Vec::new(),
                    type_packs: Vec::new(),
                    requirements: Vec::new(),
                    defer_pack_members: false,
                    contextual: Vec::new(),
                    test_candidates: None,
                },
                arguments: vec![Argument {
                    parameter: Some(0),
                    pack: None,
                    value: Expr {
                        kind: ExprKind::Literal(Value::Int(0)),
                        at: program.modules[user_module].declarations[0].at,
                        ty: Type::Scalar(Scalar::I64),
                        category: ValueCategory::Value,
                        widened: false,
                    },
                }],
                form: Form::Named,
                text: None,
                braced: Vec::new(),
                lifted: false,
            },
            at: program.modules[user_module].declarations[0].at,
            ty: Type::Scalar(Scalar::I64),
            category: ValueCategory::Value,
            widened: false,
        };
        assert!(cmp_outcome_number_arg(&program, core, &foreign_call).is_none());
    }
}
