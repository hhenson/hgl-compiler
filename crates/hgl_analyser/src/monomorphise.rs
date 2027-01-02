//! The monomorphisation pass: the instances of generic declarations a
//! program asks for, made for a target before lowering starts (GEN-2,
//! FN-17). It sits between the analyser's checks and lowering:
//!
//! ```text
//! analysed program --[monomorphise, target's limits]--> instances --> lowering --> transpiler
//! ```
//!
//! A node or a graph is written with the types of its inputs, and a
//! node's code calls the function chosen for those types. So a temporal
//! function with generic parameters, and a temporal candidate of an
//! operator with them, is written once for each set of generic arguments
//! it is called with (GEN-2):
//!
//! ```text
//! fn identity_sum<T>(lhs: T, rhs: T) -> T
//!     requires add_(T, T) -> T => lhs +{invalid: .identity} rhs
//! ```
//!
//! called with two `f64` and with two `str` is two instances. A value
//! function and a value candidate with generic parameters is written by
//! instance too, as a target's values are typed: which candidate answers
//! a requirement it states (GEN-16) or a call a membership it states
//! authorises (GEN-3, GEN-7), and what a generic value parameter is
//! (GEN-13), each instance says.
//!
//! The pass starts from every body that is not itself written by
//! instance, from every test, from an application's run statement and
//! store (UNIT-14, core's CRUN-8), from constants and declared defaults
//! (UNIT-8, UNIT-13), and from each `instantiate` (GEN-8). An eval asks
//! for core's `replay` for each input it gives a trace and core's
//! `record` for its target's result (core's CEVAL-1). Each instance it
//! makes is an entry of the program's one instance table
//! ([`crate::instance_set`]); one the checks already made is read, not
//! made again. Its own calls ask for more, through calls at any depth.
//!
//! An adaptor with generic parameters is written by instance too (SVC-3b
//! item 3). A `bind` that writes its arguments asks for one, and one that
//! leaves them out has an instance for each set of arguments in use,
//! which lowering says as the search goes ([`monomorphise_with`]).
//!
//! A call of a dispatch asks for each implementation that it can choose, in
//! every program that calls it, and for the default block only where it is
//! one of them (GEN-39c.7, GEN-39e).
//!
//! It ends: an instance is made once for its key; no more instances of
//! one declaration are made from one call than the program's limit,
//! [`Program::most_instances`], nor one whose generic arguments are past its
//! limits, and a call that reaches more through those made for others is
//! rejected (GEN-13); and the caller's limits ([`CallableLimits`]) bound the
//! copies per request and across the pass, the depth and the growth of function
//! arguments (FN-17), so a request past them is declined with its reason
//! ([`Monomorphised::callable_limit`]). A limit can decide whether the
//! program checks: a run that reaches a graph with no instance, which may
//! call a service, is refused (SVC-11). An instance the pass makes that the
//! checks did not reports what reading it found, once at each call that
//! makes it ([`Faults`](crate::instance_set::Faults)).

use crate::const_inputs::ConstInputs;
use crate::instance::InstanceDefaults;
use crate::layout_applications::LayoutPreparation;
use crate::layout_queries::LayoutChecks;
use crate::substitution::Specialization;
use crate::values::InstanceRequests;
use crate::values::PartEqualities;
use crate::values::native_collection_callback;
use crate::values::part_equalities::compared_by_parts;
use crate::values::part_orders::{
    ConcreteStructs, PartOrder, PartOrdering, PartOrders, compared_parent, part_orders,
};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use hgl_diagnostics::{Diagnostic, Diagnostics, Location};

use crate::call_inputs::{
    DefaultValue, LeftOut, applied_field_default, keyed_map_call, left_out, ordered_list_reduction,
    runtime_arguments,
};
use crate::hir::{
    Answer, Argument, Body, Callee, Expectations, Expr, ExprKind, Node, Run, Stmt, TypePackArgument,
};
use crate::hir::{walk_statement_nodes_at, walk_statements};
use crate::instance_set::{
    ConstKey, FunctionKey, GenericArg, InstanceId, InstanceKey, InstanceState, bounded_instance_key,
};
use crate::pack_slots::{Captures, Slot};
use crate::signals::is_signal;
use crate::{
    Argument as GenericArgument, ConstantValue, DeclarationKind, Detail, LayoutApplications,
    Program, Role, Signature, Type,
};

/// One instance the pass made for a target, in the form lowering writes:
/// its entry in the instance table, with each entry its packs hold as a
/// parameter of its own (FN-8) and each parameter of function type
/// taken out (FN-17).
#[derive(Debug, Clone)]
pub struct Made {
    /// Its entry in the instance table.
    pub id: InstanceId,
    /// What the instance is.
    pub key: InstanceKey,
    /// Its signature, with the generic arguments in place and its packs'
    /// entries as parameters.
    pub signature: Signature,
    /// Its body, with them in place, and each operation the declaration
    /// requires as the call of the candidate that answers it (GEN-16).
    pub body: Body,
    /// The declaration's `expect` lines, placed and expanded as the body
    /// is (FN-20): `None` for a declaration with none, and where they do
    /// not read in the instance
    /// ([`Instance::expectations`](crate::instance_set::Instance::expectations)).
    pub expectations: Option<Expectations>,
    /// The original slot and key of each runtime parameter, when
    /// expanding its packs changed the parameter list.
    pub slots: Option<Vec<Slot>>,
    /// Where an expression still needs a pack as a whole.
    pub pack_use: Option<Location>,
    /// An `instantiate` declaration asks for it as a root of its own (GEN-8).
    pub materialized: bool,
    /// What answers each requirement it states, as the first call has it.
    pub requirements: Vec<Answer>,
    /// The instances its body makes, each where the call is written.
    pub makes: Vec<(Location, usize)>,
}

/// What the pass made for a target: each instance, in the order first
/// asked for, with the requests it declined.
#[derive(Debug, Default)]
pub struct Monomorphised {
    /// The instances made, in the order first asked for.
    made: Vec<Made>,
    /// The position of each instance in `made`, by its key.
    by_key: HashMap<InstanceKey, usize>,
    /// The value functions and value candidates that are written by
    /// instance: each with generic parameters and a body.
    requiring: BTreeSet<(usize, usize)>,
    /// The target's limits the pass ran under.
    limits: CallableLimits,
    /// Limits that depend on the search, recorded by exact instance key.
    limited: HashMap<InstanceKey, CallableLimit>,
    /// The instances asked for past what is followed (GEN-13).
    unfollowed: HashSet<InstanceKey>,
    /// Each request written outside every instance, a root, with the
    /// instance it makes (GEN-7: the call that makes the instance).
    roots: Vec<(Location, usize)>,
    /// How a report names each instance of `made`, by its position
    /// there (GEN-7: "this call makes the instance").
    names: Vec<String>,
    /// Each request the target's limits declined, where it is written,
    /// with the limit. The search goes on from every other request. A
    /// `RefCell` lets the search that reads the set record one
    /// (interior mutability).
    declined: std::cell::RefCell<Vec<(Location, CallableLimit)>>,
    /// Each abstract struct that core's `compare_` compares two values of
    /// (OPS-14), with the test candidates in view and the first such call: one
    /// search of what orders its parts serves every call. A
    /// `RefCell` for the reason `declined` is one.
    parents: std::cell::RefCell<Vec<ComparedParent>>,
    /// Each such call, with the position in `parents` of what it compares and
    /// where it is written: each rejects at its own place.
    comparisons: std::cell::RefCell<Vec<(usize, Location)>>,
    /// What the program declares for the types that each comparison of
    /// `parents` reaches, in the same order.
    orders: Vec<PartOrders>,
}

/// One abstract struct compared by core's `compare_` (OPS-14).
#[derive(Debug, Clone)]
struct ComparedParent {
    parent: Type,
    scope: Option<crate::TestCandidateScope>,
    at: Location,
}

/// OPS-2, OPS-14: propagate declared candidates back through structural
/// equalities in the same view. Only a parent with a declared candidate
/// starts propagation, so a cycle of core defaults alone stays empty.
fn resolve_parent_equalities(parents: &[ComparedParent], orders: &mut [PartOrders]) {
    if orders.iter().all(|order| order.indirect.is_empty()) {
        return;
    }
    let mut waiting: Vec<_> = parents
        .iter()
        .zip(orders.iter())
        .filter_map(|(parent, order)| (!order.declared.is_empty()).then_some(parent))
        .collect();
    while let Some(active) = waiting.pop() {
        for (parent, order) in parents.iter().zip(orders.iter_mut()) {
            if parent.scope != active.scope || order.indirect.is_empty() {
                continue;
            }
            let was_empty = order.declared.is_empty();
            order.indirect.retain(|(part, dependencies)| {
                if dependencies.contains(&active.parent) {
                    order.declared.push(part.clone());
                    false
                } else {
                    true
                }
            });
            if was_empty && !order.declared.is_empty() {
                waiting.push(parent);
            }
        }
    }
}

/// A call that a use of a generic binding makes of its adaptor, which no
/// source writes: "each use instantiates it for its generic arguments"
/// (SVC-3b item 5).
#[derive(Debug, Clone)]
pub struct Applied {
    /// The adaptor with the generic arguments and the options in place,
    /// where the `bind` is written ([`crate::hir::Bind::call`]).
    pub call: Expr,
    /// The call of an interface that uses the binding.
    pub used: Location,
}

/// Makes the instances `program` asks for, under the target's `limits`
/// (module docs). An instance the checks did not make, and whose reading
/// reports an error, is reported in `diagnostics` once for each call
/// outside every instance that makes it (GEN-7).
pub fn monomorphise(
    program: &Program,
    limits: CallableLimits,
    diagnostics: &mut Diagnostics,
) -> Monomorphised {
    monomorphise_with(program, limits, &mut |_| Vec::new(), diagnostics)
}

/// [`monomorphise`], where `more` says which adaptors the generic
/// bindings of the program's runs are used for (SVC-3b items 4 and 5).
/// Which they are depends on what the instances made so far call, so
/// `more` is asked again whenever the search has nothing left to do, and
/// the search ends when it gives nothing.
pub fn monomorphise_with(
    program: &Program,
    limits: CallableLimits,
    more: &mut dyn FnMut(&Monomorphised) -> Vec<Applied>,
    diagnostics: &mut Diagnostics,
) -> Monomorphised {
    let mut layouts = program.prepare_layout_queries();
    let mut set = Monomorphised {
        limits,
        ..Monomorphised::default()
    };
    for (index, module) in program.modules.iter().enumerate() {
        for (declaration, body) in module.bodies.iter().enumerate() {
            let value = module.declarations[declaration].kind.role() == Some(Role::Value);
            if body.is_some() && value && generic(program, index, declaration) {
                set.requiring.insert((index, declaration));
            }
        }
    }
    let waiting = set.root_requests(program, &mut layouts);
    // Each call asked from where the search starts is a root, and what
    // an instance asks for is asked from that instance's root: how many
    // instances of each declaration each root has made.
    let mut roots: Vec<Root> = waiting.iter().map(|asked| Root::at(asked.at)).collect();
    let mut waiting: VecDeque<(Asked, usize, Option<usize>, Option<usize>)> = waiting
        .into_iter()
        .enumerate()
        .map(|(root, asked)| (asked, root, None, None))
        .collect();
    let mut made: BTreeMap<(usize, usize, usize), usize> = BTreeMap::new();
    let mut chain = Vec::new();
    let mut remaining = limits.total;
    // The roots whose request makes each instance, by its position in
    // `set.made`; [`Monomorphised::reaching`] adds those that reach a
    // rejected one through other instances once the search is done.
    let mut reached: Vec<BTreeSet<usize>> = Vec::new();
    // GEN-13, FN-17: each request past a limit, as the root, the instance
    // whose body asks, the place and the key.
    let mut refused: Vec<(usize, Option<usize>, Location, InstanceKey)> = Vec::new();
    // OPS-14: where each comparison of two values of an abstract struct is
    // made, as its request is: the root, the chain and the instance.
    let mut comparing = Vec::new();
    set.compared_roots(&mut comparing, &mut roots);
    // How many of them have asked for what orders their parts.
    let mut ordering = 0;
    let mut structs = ConcreteStructs::default();
    loop {
        let Some((next, root, parent, from)) = waiting.pop_front() else {
            // A value of an abstract struct can hold a struct that only an
            // instance makes, so what orders its parts is asked for once the
            // search has nothing left to do, and again after each instance
            // that asking makes.
            if set.order_parents(program, &mut structs) {
                ordering = 0;
            }
            set.compared_roots(&mut comparing, &mut roots);
            if ordering < comparing.len() {
                // Each comparison makes the instances that its plan calls, so
                // each is told of what one of them rejects.
                for (index, &(root, parent, from)) in comparing.iter().enumerate().skip(ordering) {
                    for asked in set.order_requests(program, &mut layouts, index) {
                        waiting.push_back((asked, root, parent, from));
                    }
                }
                ordering = comparing.len();
                continue;
            }
            let more = more(&set);
            if more.is_empty() {
                break;
            }
            for Applied { call, used } in more {
                for asked in set.asked_in(program, &mut layouts, &call) {
                    waiting.push_back((asked, roots.len(), None, None));
                    roots.push(Root {
                        at: call.at,
                        used: Some(used),
                    });
                }
            }
            continue;
        };
        let declaration = (next.module, next.declaration);
        let Some(key) = key(
            program,
            declaration,
            &next.generics,
            &next.type_packs,
            &next.captures,
            &next.functions,
            (&next.requirements, &next.constants, next.test_candidates),
        ) else {
            continue;
        };
        if let Some(&existing) = set.by_key.get(&key) {
            if next.materialized {
                set.made[existing].materialized = true;
            }
            // GEN-13: one that another root made counts for this root too.
            if reached[existing].insert(root) {
                *made
                    .entry((root, next.module, next.declaration))
                    .or_insert(0) += 1;
            }
            set.edge(from, next.at, existing);
            continue;
        }
        // GEN-13: the table may hold it from an earlier reading, so the
        // arguments are held to the program's limits here too.
        let (generics, packs) = (&next.generics, &next.type_packs);
        let answers = &next.requirements;
        if bounded_instance_key(&program.limits, declaration, generics, packs, answers).is_none() {
            set.unfollowed.insert(key);
            continue;
        }
        // FN-17: only a new instance spends the shared budget. Check it
        // before making the instance, and charge only a successful request.
        let limit = if exceeds_growth(declaration, &next.depths, &chain, parent, limits.growth) {
            Some(CallableLimit::Growth)
        } else if next.nodes > remaining {
            Some(CallableLimit::Total)
        } else {
            None
        };
        if let Some(limit) = limit {
            refused.push((root, from, next.at, key.clone()));
            set.limited.insert(key, limit);
            set.declined.borrow_mut().push((next.at, limit));
            continue;
        }
        // No rule says a program whose instances never end is
        // rejected or accepted: none is made past the analyser's
        // bound, so that writing the program ends.
        let count = made
            .entry((root, next.module, next.declaration))
            .or_insert(0);
        if *count >= program.most_instances() {
            refused.push((root, from, next.at, key.clone()));
            set.unfollowed.insert(key);
            continue;
        }
        *count += 1;
        // FN-17: the queue holds shared targets. Only an admitted new
        // instance needs the owned inputs the instance reader can change.
        let functions = owned_functions(&next.functions);
        let Some(id) = program.make_instance(
            declaration,
            &next.generics,
            &next.requirements,
            crate::InstanceInputs {
                functions: &functions,
                type_packs: &next.type_packs,
                pack_inputs: Some(&next.captures.inputs()),
                constants: &next.constants,
                test_candidates: next.test_candidates,
            },
        ) else {
            set.unfollowed.insert(key);
            continue;
        };
        remaining -= next.nodes;
        let instance = program.instance(id);
        let (mut signature, mut body) = (instance.signature().clone(), instance.body().clone());
        // FN-20, FN-8, FN-17: the `expect` lines read the parameters as
        // the body does, each pack's entries one by one, under the names
        // the body gives them, and no function.
        let mut whole_pack = None;
        let lines = instance.expectations();
        let expectations = lines.map(|lines| {
            let mut read = lines.as_body();
            let (_, whole) = next.captures.clone().expand_beside(
                &mut signature.clone(),
                &mut read,
                &body.locals,
            );
            whole_pack = whole;
            lines.with_body(read)
        });
        let beside = lines.map_or(&[][..], |lines| &lines.locals);
        let (slots, pack_use) = next
            .captures
            .expand_beside(&mut signature, &mut body, beside);
        let pack_use = pack_use.or(whole_pack);
        layouts.instance(&signature, &body);
        if let Some(lines) = &expectations {
            layouts.instance(&signature, &lines.as_body());
        }
        let parent = if next.depths.is_empty() {
            parent
        } else {
            let index = chain.len();
            chain.push(ChainLink {
                declaration,
                depths: next.depths,
                parent,
            });
            Some(index)
        };
        let index = set.made.len();
        // FN-20: a line's calls are asked as the body's are.
        let lines = expectations.iter().flat_map(|lines| &lines.lines);
        let conditions: Vec<Stmt> = lines
            .map(|line| Stmt::Expr(line.condition.clone()))
            .collect();
        waiting.extend(
            set.asked(program, &mut layouts, &body.statements)
                .into_iter()
                .chain(set.asked(program, &mut layouts, &conditions))
                .map(|asked| (asked, root, parent, Some(index))),
        );
        comparing.resize(set.comparisons.borrow().len(), (root, parent, Some(index)));
        set.by_key.insert(key.clone(), index);
        reached.push(BTreeSet::from([root]));
        set.names.push(crate::values::instance_name(
            program,
            declaration,
            &next.generics,
            &next.type_packs,
        ));
        set.made.push(Made {
            id,
            key,
            signature,
            body,
            expectations,
            slots,
            pack_use,
            materialized: next.materialized,
            requirements: next.requirements,
            makes: Vec::new(),
        });
        set.edge(from, next.at, index);
    }
    // OPS-14: a comparison is rejected as the instance it is written in is.
    let mut faults = Vec::new();
    for (&(_, _, from), &(index, at)) in comparing.iter().zip(set.comparisons.borrow().iter()) {
        for fault in &set.orders[index].faults {
            let mut fault = fault.clone();
            fault.primary = at;
            faults.push((from, fault));
        }
    }
    // GEN-13: another request can make an instance after one was refused. The
    // refused call then resolves to it, for each root that reaches the call, so
    // it is recorded as any other before they are counted.
    for (root, from, at, key) in refused {
        if let Some(&index) = set.by_key.get(&key) {
            reached[index].insert(root);
            set.edge(from, at, index);
        }
    }
    set.report_limits(program, (&roots, &reached), diagnostics);
    set.report_faults(program, (&roots, &reached), faults, diagnostics);
    set
}

impl Monomorphised {
    /// OPS-14: what the program declares for the types that core's `compare_`
    /// of two values typed as the abstract struct `parent` reaches, with the
    /// candidates of `scope` in view (TST-1). Empty where core's order is the
    /// whole of it.
    pub fn part_orders(
        &self,
        parent: &Type,
        scope: Option<crate::TestCandidateScope>,
    ) -> &[PartOrder] {
        self.parents
            .borrow()
            .iter()
            .position(|compared| compared.parent == *parent && compared.scope == scope)
            .and_then(|index| self.orders.get(index))
            .map_or(&[], |orders| orders.declared.as_slice())
    }

    /// Finds [`Monomorphised::part_orders`] of each comparison again, with the
    /// structs of the instances made since. False where nothing changed.
    fn order_parents(&mut self, program: &Program, structs: &mut ConcreteStructs) -> bool {
        let parents = self.parents.borrow();
        if parents.is_empty() {
            return false;
        }
        let made = self.made.iter().map(|made| (&made.signature, &made.body));
        let grown = structs.grow(program, made);
        if !grown && self.orders.len() == parents.len() {
            return false;
        }
        let mut orders: Vec<_> = parents
            .iter()
            .map(|compared| {
                let view = (compared.scope, compared.at);
                part_orders(program, &compared.parent, view, &structs.found)
            })
            .collect();
        resolve_parent_equalities(&parents, &mut orders);
        drop(parents);
        let changed = orders != self.orders;
        self.orders = orders;
        changed
    }

    /// Makes a root of its own for each comparison that `comparing` does not
    /// have yet: one made outside every instance.
    fn compared_roots(
        &self,
        comparing: &mut Vec<(usize, Option<usize>, Option<usize>)>,
        roots: &mut Vec<Root>,
    ) {
        for &(_, at) in &self.comparisons.borrow()[comparing.len()..] {
            comparing.push((roots.len(), None, None));
            roots.push(Root::at(at));
        }
    }

    /// The instances that what orders the parts of the comparison at `index` of
    /// `comparisons` asks for, each asked where that comparison is written.
    fn order_requests(
        &self,
        program: &Program,
        layouts: &mut LayoutApplications<'_>,
        index: usize,
    ) -> Vec<Asked> {
        let (plan, at) = self.comparisons.borrow()[index];
        let scope = self.parents.borrow()[plan].scope;
        let mut found = Vec::new();
        let orders = &self.orders[plan];
        // An indirect equality can itself register a previously unseen parent.
        let indirect = orders.indirect.iter().map(|(part, _)| part);
        for part in orders.declared.iter().chain(indirect) {
            let calls = match &part.by {
                PartOrdering::Compared(call) => {
                    let mut call = (**call).clone();
                    call.at = at;
                    vec![call]
                }
                PartOrdering::Equal => {
                    // The type's own `==`, where the program declares it, or
                    // those its parts reach.
                    let own = match program.part_equality(&part.ty, scope) {
                        crate::PartEquality::Declared(answer) => {
                            program.part_call(&answer, &part.ty, scope, at)
                        }
                        _ => None,
                    };
                    own.map_or_else(|| program.part_calls(&part.ty, scope, at), |own| vec![own])
                }
            };
            for call in calls {
                found.extend(self.asks_of(program, layouts, &call, &mut Vec::new()));
            }
        }
        found
    }

    /// Notes the abstract struct that `value` compares two values of, where it
    /// is a call of core's `compare_` for one (OPS-14).
    fn note_parent(&self, program: &Program, value: &Expr) {
        if let ExprKind::Call { callee, .. } = &value.kind
            && let Some(parent) = compared_parent(program, callee)
        {
            let scope = callee.test_candidates();
            let mut parents = self.parents.borrow_mut();
            let mut comparisons = self.comparisons.borrow_mut();
            let known = parents
                .iter()
                .position(|known| known.parent == *parent && known.scope == scope);
            let index = known.unwrap_or_else(|| {
                parents.push(ComparedParent {
                    parent: parent.clone(),
                    scope,
                    at: value.at,
                });
                parents.len() - 1
            });
            comparisons.push((index, value.at));
        }
    }

    /// The limits used by this pass, for reporting a refusal (FN-17).
    pub fn callable_limits(&self) -> CallableLimits {
        self.limits
    }

    /// The instances made, in the order first asked for.
    pub fn instances(&self) -> &[Made] {
        &self.made
    }

    /// Each root request, a call, eval, run or `instantiate` written
    /// outside every instance, with the position of the instance it
    /// makes, in the order the search met them.
    pub fn roots(&self) -> &[(Location, usize)] {
        &self.roots
    }

    /// Each request the target's limits declined, where it is written,
    /// with the limit, in the order the search met them.
    pub fn declined(&self) -> Vec<(Location, CallableLimit)> {
        self.declined.borrow().clone()
    }

    /// Records that the request written at `at` reaches the instance at
    /// `index`: an edge from the instance whose body asks, or a root.
    fn edge(&mut self, from: Option<usize>, at: Location, index: usize) {
        let edges = match from {
            Some(from) => &mut self.made[from].makes,
            None => &mut self.roots,
        };
        if !edges.contains(&(at, index)) {
            edges.push((at, index));
        }
    }

    /// GEN-7p: the roots that reach the instance at `target` through
    /// calls at any depth: those `direct` says make it, or make an
    /// instance whose calls reach it. A request that finds its instance
    /// made already stops there, so the instances that instance makes
    /// hear of the root only here. The walk goes back from `target` over
    /// `callers`, the instances whose calls make each one, and visits
    /// each once, so it ends on a cycle too.
    fn reaching(
        target: usize,
        direct: &[BTreeSet<usize>],
        callers: &[Vec<usize>],
    ) -> BTreeSet<usize> {
        let mut seen = BTreeSet::from([target]);
        let mut waiting = VecDeque::from([target]);
        let mut roots = BTreeSet::new();
        while let Some(index) = waiting.pop_front() {
            roots.extend(direct[index].iter().copied());
            for &caller in &callers[index] {
                if seen.insert(caller) {
                    waiting.push_back(caller);
                }
            }
        }
        roots
    }

    /// The instances whose calls make each instance, by its position.
    fn callers(&self) -> Vec<Vec<usize>> {
        let mut callers = vec![Vec::new(); self.made.len()];
        for (caller, made) in self.made.iter().enumerate() {
            for &(_, next) in &made.makes {
                callers[next].push(caller);
            }
        }
        callers
    }

    /// GEN-13: rejects each root that reaches more instances of one
    /// declaration than the program's limit, whichever root made them. The
    /// search itself counts only what a root asks for directly, as it follows
    /// an instance made already no further.
    fn report_limits(
        &self,
        program: &Program,
        (roots, reached): (&[Root], &[BTreeSet<usize>]),
        diagnostics: &mut Diagnostics,
    ) {
        let most = program.most_instances();
        let mut past: BTreeSet<(usize, (usize, usize))> = BTreeSet::new();
        let mut declared: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
        for (index, made) in self.made.iter().enumerate() {
            let of = declared.entry(made.key.declaration).or_default();
            of.push(index);
        }
        // No root reaches more than were made, so most programs end here.
        declared.retain(|_, instances| instances.len() > most);
        if !declared.is_empty() {
            let callers = self.callers();
            for (declaration, instances) in declared {
                let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
                for index in instances {
                    for root in Self::reaching(index, reached, &callers) {
                        *counts.entry(root).or_default() += 1;
                    }
                }
                let over = counts.into_iter().filter(|&(_, count)| count > most);
                past.extend(over.map(|(root, _)| (root, declaration)));
            }
        }
        for (root, declaration) in past {
            crate::values::past_the_limit(&[roots[root].at], declaration, program, diagnostics);
        }
    }

    /// Takes the instances made out, in the order first asked for, for
    /// lowering to write. The lookups below still give their positions.
    pub fn take_instances(&mut self) -> Vec<Made> {
        std::mem::take(&mut self.made)
    }

    /// GEN-7: an instance the checks did not make rejects at each call
    /// outside every instance that makes it. Its faults are stored once,
    /// with the instance; each is reported once for each such call, and
    /// not where the same report was made already. GEN-7p: the outside
    /// call is the report's location, the failing expression in the
    /// instance is related, and so is each call between them that
    /// makes an instance, named. `reached` holds the roots whose
    /// request makes each instance.
    /// `comparisons` holds each report of a comparison of two values of an
    /// abstract struct (OPS-14), with the instance whose body
    /// makes it, if one does.
    fn report_faults(
        &self,
        program: &Program,
        (roots, reached): (&[Root], &[BTreeSet<usize>]),
        comparisons: Vec<(Option<usize>, Diagnostic)>,
        diagnostics: &mut Diagnostics,
    ) {
        let mut rejected: Vec<(usize, Vec<Diagnostic>)> = Vec::new();
        for (index, made) in self.made.iter().enumerate() {
            if !program.instances().analysed(made.id) {
                let instance = program.instance(made.id);
                if instance.state() == InstanceState::Rejected {
                    rejected.push((index, instance.reports().cloned().collect()));
                }
            }
        }
        for (from, report) in comparisons {
            match from {
                Some(index) => rejected.push((index, vec![report])),
                None => {
                    diagnostics.emit(report);
                }
            }
        }
        if rejected.is_empty() {
            return;
        }
        let callers = self.callers();
        for (index, reports) in rejected {
            for root in Self::reaching(index, reached, &callers) {
                let Root { at: root, used } = roots[root];
                let path = self.making_path(root, index);
                for report in &reports {
                    let mut here = report
                        .clone()
                        .with_related(report.primary, "the instance's body rejects here");
                    here.primary = root;
                    if let Some(used) = used {
                        here = here.with_related(used, "this call uses the binding");
                    }
                    for &(at, made) in &path {
                        let message =
                            format!("this call makes the instance `{}`", self.names[made]);
                        here = if at == root {
                            here.with_note(message)
                        } else {
                            here.with_related(at, message)
                        };
                    }
                    diagnostics.emit(here);
                }
            }
        }
    }

    /// The calls from the request written at `root`, outside every
    /// instance, to the instance at `target`, each with the instance it
    /// makes: the innermost first. A shortest such path is taken.
    fn making_path(&self, root: Location, target: usize) -> Vec<(Location, usize)> {
        // Each instance reached, with the call that reached it and the
        // instance that call is written in.
        let mut previous: HashMap<usize, (Location, Option<usize>)> = HashMap::new();
        let mut queue = VecDeque::new();
        for &(at, index) in &self.roots {
            if at == root
                && let std::collections::hash_map::Entry::Vacant(entry) = previous.entry(index)
            {
                entry.insert((at, None));
                queue.push_back(index);
            }
        }
        while let Some(index) = queue.pop_front() {
            if index == target {
                break;
            }
            for &(at, next) in &self.made[index].makes {
                // `entry` looks the key up once: a vacant one is new.
                if let std::collections::hash_map::Entry::Vacant(entry) = previous.entry(next) {
                    entry.insert((at, Some(index)));
                    queue.push_back(next);
                }
            }
        }
        let mut path = Vec::new();
        let mut current = Some(target);
        while let Some(index) = current
            && let Some(&(at, from)) = previous.get(&index)
        {
            path.push((at, index));
            current = from;
        }
        path
    }

    /// The requests the search starts from, in source order (module docs).
    fn root_requests(&self, program: &Program, layouts: &mut LayoutApplications<'_>) -> Vec<Asked> {
        let mut waiting = Vec::new();
        for (index, module) in program.modules.iter().enumerate() {
            for (declaration, body) in module.bodies.iter().enumerate() {
                // A body that is written by instance asks through its
                // instances. Every other body is written as it is, a
                // value function with generic parameters among them,
                // and a call in it may name whole arguments: the
                // `twice(1)` of `const fn pair<T>(value: T) -> i64`.
                let own = self.instanced(program, index, declaration);
                if let (Some(body), false) = (body, own) {
                    waiting.extend(self.asked(program, layouts, &body.statements));
                    // FN-20: an `expect` line is a guard as the program
                    // runs, written with the body, and its condition's
                    // calls are asked as the body's are.
                    for line in module
                        .expectations
                        .get(declaration)
                        .map_or(&[][..], |lines| &lines.lines)
                    {
                        waiting.extend(self.asked_in(program, layouts, &line.condition));
                    }
                }
            }
            for body in module.test_bodies.iter().flatten() {
                waiting.extend(self.asked(program, layouts, &body.statements));
            }
            // UNIT-14: an application's run statement, which names its
            // entry and is recorded by core's `record`.
            if let Some(run) = &module.run_body {
                waiting.extend(self.asked_in(program, layouts, &run.call));
                let record = core_function(program, "record");
                if let (Some((module, declaration)), Some(result)) =
                    (record, run_result(program, run))
                {
                    waiting.push(Asked {
                        module,
                        declaration,
                        generics: vec![GenericArgument::Type(result)],
                        type_packs: Vec::new(),
                        constants: Vec::new(),
                        captures: Captures::default(),
                        requirements: Vec::new(),
                        test_candidates: None,
                        functions: Vec::new(),
                        depths: Vec::new(),
                        nodes: 0,
                        materialized: false,
                        at: run.call.at,
                    });
                }
            }
            // UNIT-14: the statements an application sets its run's
            // store with, whose values may call what is written by
            // instance.
            if let Some(body) = &module.store_body {
                waiting.extend(self.asked(program, layouts, &body.statements));
            }
            // SVC-11 item 4: the options of a `bind` are value code too.
            for body in module.bind_bodies.iter().flatten() {
                waiting.extend(self.asked(program, layouts, &body.statements));
            }
            // Generic struct defaults ask for instances at omitted
            // fields, with the struct's arguments in place (TYPE-5).
            let defaults = module.defaults.iter().enumerate().filter(|(index, _)| {
                !matches!(&module.details[*index], Detail::Struct(shape) if !shape.generics.is_empty())
            }).flat_map(|(index, defaults)| {
                let owner = &module.declarations[index];
                defaults.iter().flatten().filter(move |default| owner.declares_default(default))
            });
            // Constants and other defaults are read in their defining
            // scope (UNIT-13, UNIT-8).
            for value in module.constants.iter().flatten().chain(defaults) {
                waiting.extend(self.asked_in(program, layouts, &value.value));
            }
            // GEN-8: `instantiate` requests concrete generic functions and
            // operator candidates without calling or exporting them.
            for request in &module.instantiation_requests {
                if self.instanced(program, request.target.0, request.target.1) {
                    waiting.push(Asked {
                        module: request.target.0,
                        declaration: request.target.1,
                        generics: request.generics.clone(),
                        type_packs: request.type_packs.clone(),
                        constants: Vec::new(),
                        captures: Captures::default(),
                        requirements: request.requirements.clone(),
                        test_candidates: request.test_candidates,
                        functions: Vec::new(),
                        depths: Vec::new(),
                        nodes: 0,
                        materialized: true,
                        at: request.at,
                    });
                }
            }
        }
        waiting
    }

    /// The instances `value` asks for: the one the call of a
    /// declaration that is written by instance names, and for an eval
    /// the ones its run is wired with, core's `replay` for each input
    /// it gives a trace and core's `record` for its target's result
    /// (core's CEVAL-1).
    fn asks(
        &self,
        program: &Program,
        layouts: &mut LayoutApplications<'_>,
        value: &Expr,
        expanding: &mut Vec<(usize, usize, usize)>,
    ) -> Vec<Asked> {
        self.note_parent(program, value);
        let mut found = self.asks_of(program, layouts, value, expanding);
        // OPS-2: core's structural `==`, and `==` of a `T?` beside a `T`,
        // call the equality a program declares for a part's type, with
        // the comparison's test candidates in view (TST-1).
        if let Some((compared, scope)) = compared_by_parts(program, value) {
            for call in program.part_calls(&compared, scope, value.at) {
                found.extend(self.asks_of(program, layouts, &call, expanding));
            }
        }
        found
    }

    /// The instances `value` asks for itself ([`Monomorphised::asks`]).
    fn asks_of(
        &self,
        program: &Program,
        layouts: &mut LayoutApplications<'_>,
        value: &Expr,
        expanding: &mut Vec<(usize, usize, usize)>,
    ) -> Vec<Asked> {
        if let ExprKind::Construct {
            module,
            declaration,
            arguments,
            ..
        } = &value.kind
        {
            let Some(fields) = crate::call_inputs::fields_of(program, &value.ty) else {
                return Vec::new();
            };
            let mut found = Vec::new();
            for (slot, (member, expected)) in fields.into_iter().enumerate() {
                let Some(field) = member.default else {
                    continue;
                };
                let key = (*module, *declaration, usize::MAX - slot);
                if arguments
                    .iter()
                    .any(|argument| argument.parameter == Some(slot))
                    || expanding.contains(&key)
                {
                    continue;
                }
                if let Some(DefaultValue::Specialized(default)) =
                    applied_field_default(program, field, &value.ty, &expected)
                {
                    layouts.default_expr(&default);
                    expanding.push(key);
                    default.value.walk(&mut |value| {
                        found.extend(self.asks(program, layouts, value, expanding))
                    });
                    expanding.pop();
                }
            }
            return found;
        }
        if let ExprKind::Eval { call, .. } = &value.kind {
            // FN-17: the walk meets the call of the target next, and asks for
            // its instance there, under the limits that every call has.
            let Some(wiring) = run_wiring(program, call, &value.ty) else {
                return Vec::new();
            };
            let of = |function: Option<(usize, usize)>, ty: &Type| {
                function.map(|(module, declaration)| Asked {
                    module,
                    declaration,
                    generics: vec![GenericArgument::Type(ty.clone())],
                    type_packs: Vec::new(),
                    constants: Vec::new(),
                    captures: Captures::default(),
                    requirements: Vec::new(),
                    test_candidates: None,
                    functions: Vec::new(),
                    depths: Vec::new(),
                    nodes: 0,
                    materialized: false,
                    at: value.at,
                })
            };
            let replay = core_function(program, "replay");
            let record = core_function(program, "record");
            return wiring
                .inputs
                .iter()
                .filter_map(|(_, ty)| of(replay, ty))
                .chain(wiring.result.as_ref().and_then(|ty| of(record, ty)))
                .collect();
        }
        let ExprKind::Call {
            callee, arguments, ..
        } = &value.kind
        else {
            return Vec::new();
        };
        if let Callee::Anonymous(function) = callee {
            return self.asks_in_body(program, layouts, &function.body, expanding);
        }
        let (Callee::Function {
            module,
            declaration,
            generics,
            ..
        }
        | Callee::Candidate {
            module,
            declaration,
            generics,
            ..
        }) = callee
        else {
            return Vec::new();
        };
        let Some(Detail::Callable(signature)) = program.modules[*module].details.get(*declaration)
        else {
            return Vec::new();
        };
        let mut found = Vec::new();
        if let Some(reduction) = ordered_list_reduction(program, value) {
            found.extend(self.asks(program, layouts, &reduction.combiner, expanding));
        } else if let Some(Ok(map)) = keyed_map_call(program, value) {
            found.extend(self.asks(program, layouts, &map.callback, expanding));
        } else if let Some((_, callback, target)) =
            native_collection_callback(program, callee, arguments, "map")
                .or_else(|| native_collection_callback(program, callee, arguments, "reduce"))
        {
            // CTRL-7, SVC-11: admission reads the given callback with
            // no call arguments when lowering has no child adapter.
            if let Callee::Anonymous(function) = target {
                found.extend(self.asks_in_body(program, layouts, &function.body, expanding));
            } else {
                found.extend(self.call_requests(program, target, &[], callback.at));
            }
        }
        found.extend(self.call_requests(program, callee, arguments, value.at));
        // A taken default can introduce concrete calls and layouts that
        // do not exist in the declaration's open expression (UNIT-8, GEN-6g),
        // and one read in a test's view the instances of that view (TST-1).
        if !generics.is_empty()
            || matches!(callee, Callee::Candidate { .. })
            || callee.test_candidates().is_some()
        {
            let map: Vec<(Location, &GenericArgument)> = signature
                .generics
                .iter()
                .map(|generic| generic.at)
                .zip(generics)
                .collect();
            let packs = crate::pack_types::PackTypes::new(&signature.generics, callee.type_packs());
            // FN-11: a lifted call gives the default in place of an input
            // that is not valid too, so a connection does not leave it out.
            let kind = program.modules[*module].declarations[*declaration].kind;
            let lifted = kind.role() != Some(Role::Temporal);
            for (index, parameter) in signature.parameters.iter().enumerate() {
                let key = (*module, *declaration, index);
                if arguments.iter().any(|argument| {
                    argument.parameter == Some(index) && !(lifted && argument.value.is_connection())
                }) || expanding.contains(&key)
                {
                    continue;
                }
                // GEN-6g, UNIT-8: specialize defaults against the candidate's
                // substituted parameter type, not its open declaration type.
                let taken = if generics.is_empty() {
                    std::borrow::Cow::Borrowed(parameter)
                } else {
                    let ty = packs.project(&parameter.ty, &map).unwrap_or(Type::Unknown);
                    std::borrow::Cow::Owned(crate::Parameter {
                        ty: program.resolve_instance_type(ty),
                        ..parameter.clone()
                    })
                };
                if !(taken.has_default
                    || taken.configuration
                    || program.inherited_default(callee, index, &taken).is_some())
                {
                    continue;
                }
                if let Some(LeftOut::Default(DefaultValue::Specialized(default))) =
                    left_out(program, callee, index, &taken)
                {
                    layouts.default_expr(&default);
                    expanding.push(key);
                    default.value.walk(&mut |value| {
                        found.extend(self.asks(program, layouts, value, expanding))
                    });
                    expanding.pop();
                }
            }
        }
        found
    }

    /// Read an anonymous callback body under the current default expansion path.
    fn asks_in_body(
        &self,
        program: &Program,
        layouts: &mut LayoutApplications<'_>,
        body: &Body,
        expanding: &mut Vec<(usize, usize, usize)>,
    ) -> Vec<Asked> {
        let mut found = Vec::new();
        walk_statements(&body.statements, &mut |value| {
            found.extend(self.asks(program, layouts, value, expanding));
        });
        found
    }

    /// The instance of a call, or those of the implementations that a program
    /// chooses from, each for the arguments in use.
    ///
    /// For a call of a dispatch they are those that it can choose. The default
    /// block is one only where some struct can take it there (GEN-39c.7,
    /// GEN-39e.7). For an ask of a mesh they are its block and its candidates
    /// (GEN-40). An ask that no application or test reaches has no table to
    /// choose from, and asks for the block.
    fn call_requests(
        &self,
        program: &Program,
        callee: &Callee,
        arguments: &[Argument],
        at: Location,
    ) -> Vec<Asked> {
        if crate::dispatch_selector(program, callee, arguments).is_some() {
            let choices = crate::dispatch_choices(program, callee, arguments);
            let arms = choices.iter().flat_map(|choice| &choice.arms);
            return arms
                .filter_map(|arm| {
                    self.call_request(program, &arm.callee, &arm.arguments(arguments), at)
                })
                .collect();
        }
        let mesh = callee.declaration().is_some_and(|(module, declaration)| {
            program.modules[module].declarations[declaration].kind == DeclarationKind::Mesh
        });
        let tables = if mesh {
            crate::values::dispatch::implementations(program, callee, arguments)
        } else {
            Vec::new()
        };
        if tables.is_empty() {
            let request = self.call_request(program, callee, arguments, at);
            return request.into_iter().collect();
        }
        let calls = tables.iter().flat_map(|(_, calls)| calls).flatten();
        calls
            .filter_map(|(callee, arguments)| self.call_request(program, callee, arguments, at))
            .collect()
    }

    /// The instance of a call, or of a callback that admission reads as given.
    fn call_request(
        &self,
        program: &Program,
        callee: &Callee,
        arguments: &[Argument],
        at: Location,
    ) -> Option<Asked> {
        let (Callee::Function {
            module,
            declaration,
            requirements,
            ..
        }
        | Callee::Candidate {
            module,
            declaration,
            requirements,
            ..
        }) = callee
        else {
            return None;
        };
        let declaration_id = (*module, *declaration);
        let Detail::Callable(signature) = &program.modules[*module].details[*declaration] else {
            return None;
        };
        if !self.instanced_call(program, callee) {
            return None;
        }
        // FN-17: forecast from borrowed arguments before queueing their handles.
        let RequestCost { depths, nodes } =
            request_cost(program, declaration_id, arguments, &self.limits)
                .map_err(|limit| self.declined.borrow_mut().push((at, limit)))
                .ok()?;
        let constants = program.call_const_inputs(callee, arguments).ok()?;
        let generics = instance_generics(program, callee);
        let captures = Captures::with_generics(program, callee, &generics, signature, arguments);
        Some(Asked {
            module: *module,
            declaration: *declaration,
            generics: generics.into_owned(),
            type_packs: callee.type_packs().to_vec(),
            constants,
            captures,
            requirements: requirements.clone(),
            test_candidates: callee.test_candidates(),
            functions: functions_of(arguments),
            depths,
            nodes,
            materialized: false,
            at,
        })
    }

    /// The instances the calls in `statements` ask for, in the order
    /// the calls are met.
    fn asked(
        &self,
        program: &Program,
        layouts: &mut LayoutApplications<'_>,
        statements: &[Stmt],
    ) -> Vec<Asked> {
        let mut found = Vec::new();
        let mut expanding = Vec::new();
        walk_statements(statements, &mut |value| {
            found.extend(self.asks(program, layouts, value, &mut expanding));
        });
        found
    }

    /// The instances the calls in `expression` ask for, in the order
    /// the calls are met.
    fn asked_in(
        &self,
        program: &Program,
        layouts: &mut LayoutApplications<'_>,
        expression: &Expr,
    ) -> Vec<Asked> {
        let mut found = Vec::new();
        let mut expanding = Vec::new();
        expression
            .walk(&mut |value| found.extend(self.asks(program, layouts, value, &mut expanding)));
        found
    }

    /// True for a declaration that is written by instance: a function or
    /// a candidate with generic parameters and a body.
    pub fn instanced(&self, program: &Program, module: usize, declaration: usize) -> bool {
        generic_temporal(program, module, declaration)
            || self.requiring.contains(&(module, declaration))
            || program.needs_const_inputs((module, declaration))
    }

    /// A call in a test uses an instance of its body with the test candidates visible.
    pub fn instanced_call(&self, program: &Program, callee: &Callee) -> bool {
        callee.declaration().is_some_and(|(module, declaration)| {
            self.instanced(program, module, declaration)
                || (callee.test_candidates().is_some()
                    && program.modules[module]
                        .bodies
                        .get(declaration)
                        .is_some_and(Option::is_some))
        })
    }

    /// The position of the instance of `declaration` of `module` for
    /// the generic arguments `generics`. `None` where they are not whole, or the
    /// declaration has no body to write.
    pub fn find(
        &self,
        program: &Program,
        (module, declaration): (usize, usize),
        generics: &[GenericArgument],
    ) -> Option<usize> {
        let key = key(
            program,
            (module, declaration),
            generics,
            &[],
            &Captures::default(),
            &[],
            (&[], &[], None),
        )?;
        self.by_key.get(&key).copied()
    }

    /// GEN-8, UNIT-14: resolve an explicit request with the same inputs
    /// used to materialize it, including packs and the requesting scope.
    pub fn find_request(
        &self,
        program: &Program,
        request: &crate::InstantiationRequest,
    ) -> Option<usize> {
        let key = key(
            program,
            request.target,
            &request.generics,
            &request.type_packs,
            &Captures::default(),
            &[],
            (&request.requirements, &[], request.test_candidates),
        )?;
        self.by_key.get(&key).copied()
    }

    /// The position of the concrete instance this analysed call requests, including any
    /// captured argument types and keys (FN-8, GEN-10).
    pub fn find_call(
        &self,
        program: &Program,
        callee: &Callee,
        arguments: &[Argument],
    ) -> Option<usize> {
        self.resolve_call(program, callee, arguments).ok()
    }

    /// The position of the instance that the call of `callee` with `arguments`
    /// asks for ([`Monomorphised::find_call`]), or why it has none. The error
    /// is `None` where the pass was never asked for it, as in a function that
    /// is given to a call it does not follow into.
    pub fn resolve_call(
        &self,
        program: &Program,
        callee: &Callee,
        arguments: &[Argument],
    ) -> Result<usize, Option<Missing>> {
        let declaration = callee.declaration().ok_or(None)?;
        request_cost(program, declaration, arguments, &self.limits)
            .map_err(|limit| Some(Missing::Limit(limit)))?;
        let key = call_key(program, callee, arguments).ok_or(Some(Missing::Argument))?;
        if let Some(&position) = self.by_key.get(&key) {
            return Ok(position);
        }
        Err(match self.limited.get(&key) {
            Some(&limit) => Some(Missing::Limit(limit)),
            None => self.unfollowed.contains(&key).then_some(Missing::Followed),
        })
    }

    /// What each table that can answer the call of `callee`, a dispatch or a
    /// mesh, with `arguments` chooses from (GEN-39c, GEN-40). A function given
    /// has no arguments. Empty for any other callee, and for a call that no
    /// application or test reaches.
    pub fn chosen(
        &self,
        program: &Program,
        callee: &Callee,
        arguments: &[Argument],
    ) -> Vec<Chosen> {
        let body = |call: &Option<(Callee, Vec<Argument>)>| {
            let Some((callee, arguments)) = call else {
                return ChosenBody::Unreached;
            };
            if !self.instanced_call(program, callee) {
                return ChosenBody::Declared;
            }
            self.find_call(program, callee, arguments)
                .map_or(ChosenBody::Unmade, ChosenBody::Instance)
        };
        crate::values::dispatch::implementations(program, callee, arguments)
            .into_iter()
            .map(|(table, calls)| Chosen {
                table,
                bodies: calls.iter().map(&body).collect(),
            })
            .collect()
    }

    /// Why `callee`, given as a function, has no instance, where the call that
    /// would ask for it is not known.
    pub fn missing_given(&self, program: &Program, callee: &Callee) -> Option<Missing> {
        (!crate::instance_set::whole_generics(program, callee)).then_some(Missing::Argument)
    }

    /// The reason this missing instance exceeded the target's limits.
    pub fn callable_limit(
        &self,
        program: &Program,
        callee: &Callee,
        arguments: &[Argument],
    ) -> Option<CallableLimit> {
        let (module, declaration) = callee.declaration()?;
        if let Err(limit) = request_cost(program, (module, declaration), arguments, &self.limits) {
            return Some(limit);
        }
        if self.limited.is_empty() {
            return None;
        }
        let key = call_key(program, callee, arguments)?;
        self.limited.get(&key).copied()
    }
}

/// The table that answers a call of a dispatch or a mesh in one program, with
/// the body of each implementation for that call (GEN-39c, GEN-40).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Chosen {
    /// Its place in [`Program::dispatch_tables`].
    pub table: usize,
    /// The body of each implementation, in the order of
    /// [`DispatchTable::implementations`](crate::DispatchTable::implementations).
    pub bodies: Vec<ChosenBody>,
}

/// How an implementation is written for one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChosenBody {
    /// Once, as it is declared.
    Declared,
    /// By this instance, by its position in the pass.
    Instance(usize),
    /// By an instance that the pass did not make ([`Missing`]).
    Unmade,
    /// Not for this call: the struct that its argument is known to be never
    /// takes the implementation (GEN-39e.7).
    Unreached,
}

/// Why the pass made no instance for a call that asks for one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// What the call asks for is not known, as where a generic value
    /// argument is a constant the compiler does not work out (UNIT-13).
    Argument,
    /// The target's limits declined it (FN-17).
    Limit(CallableLimit),
    /// It is past the instances that are followed (GEN-13).
    Followed,
}

/// GEN-2d, UNIT-13: a cold reading can leave a call or constructor unknown.
/// Once bodies are available, use its computed value for both the request
/// and the lookup, and for the types of what a pack captures
/// ([`Captures::of`]). Borrow unchanged arguments on the ordinary path.
pub(crate) fn instance_generics<'a>(
    program: &Program,
    callee: &'a Callee,
) -> Cow<'a, [GenericArgument]> {
    resolve_defaults(program, callee, &[], &DefaultReads::default())
}

/// GEN-6g: inherited defaults can also read public-only arguments that
/// are absent from the implementation's function key.
#[derive(PartialEq, Eq, Hash)]
struct DefaultKey {
    function: FunctionKey,
    operator: Vec<GenericArg>,
    slots: Vec<usize>,
}

/// GEN-2d: share completed bindings across sibling calls in one request.
/// The evaluator can re-enter this table, so borrow it only at lookup
/// and insertion, never while computing a default.
#[derive(Default)]
struct DefaultReads {
    completed: std::cell::RefCell<HashMap<DefaultKey, Vec<GenericArgument>>>,
    // Bound unsuccessful branches too, which have no bindings to reuse.
    attempts: std::cell::Cell<usize>,
}

/// GEN-2d.3: stop a recursive chain at a repeated default slot. A call
/// supplying that slot explicitly can still be evaluated.
fn resolve_defaults<'a>(
    program: &Program,
    callee: &'a Callee,
    active: &[(usize, usize, usize)],
    reads: &DefaultReads,
) -> Cow<'a, [GenericArgument]> {
    let mut arguments = Cow::Borrowed(callee.generics());
    let (Callee::Function {
        module,
        declaration,
        defaulted,
        ..
    }
    | Callee::Candidate {
        module,
        declaration,
        defaulted,
        ..
    }) = callee
    else {
        return arguments;
    };
    if defaulted.is_empty() || active.len() >= crate::known_constants::INPUT_DEPTH {
        return arguments;
    }
    let key = DefaultKey {
        function: FunctionKey::of(program, callee),
        operator: match callee {
            Callee::Candidate {
                operator_generics, ..
            } => operator_generics
                .iter()
                .map(|argument| GenericArg::of(program, argument))
                .collect(),
            _ => Vec::new(),
        },
        slots: defaulted.clone(),
    };
    if let Some(done) = reads.completed.borrow().get(&key) {
        return Cow::Owned(done.clone());
    }
    // A list, box or other composite may contain an unknown sibling.
    // Only a whole replacement counts as progress, in either slot order.
    loop {
        let mut changed = false;
        for &index in defaulted {
            let slot = (*module, *declaration, index);
            let Some(argument @ GenericArgument::Constant(constant)) = arguments.get(index) else {
                continue;
            };
            if active.contains(&slot)
                || !matches!(
                    GenericArg::of(program, argument),
                    GenericArg::Value(ConstKey::Open(_))
                )
            {
                continue;
            }
            if reads.attempts.get() >= crate::known_constants::INPUT_BUDGET {
                return arguments;
            }
            reads.attempts.set(reads.attempts.get() + 1);
            let _apart = program.read_apart();
            let Some((expression, expected)) =
                crate::values::instance_default(program, callee, &arguments, index)
            else {
                continue;
            };
            let mut path = active.to_vec();
            path.push(slot);
            let resolve = |nested: &Callee| match resolve_defaults(program, nested, &path, reads) {
                Cow::Owned(arguments) => Some(arguments),
                Cow::Borrowed(_) => None,
            };
            let crate::known_constants::Outcome::Value(value) =
                crate::expected_calls::evaluated_default(program, &expression, &resolve)
            else {
                continue;
            };
            let Some(value) = default_value(program, &value, &expected) else {
                continue;
            };
            let text = constant.text.clone();
            let replacement = GenericArgument::Constant(crate::Constant { text, value });
            if matches!(
                GenericArg::of(program, &replacement),
                GenericArg::Value(ConstKey::Whole(_))
            ) {
                arguments.to_mut()[index] = replacement;
                changed = true;
            }
        }
        if !changed {
            if let Cow::Owned(done) = &arguments
                && defaulted.iter().all(|&slot| {
                    done.get(slot).is_some_and(|argument| {
                        matches!(
                            GenericArg::of(program, argument),
                            GenericArg::Value(ConstKey::Whole(_))
                        )
                    })
                })
            {
                reads.completed.borrow_mut().insert(key, done.clone());
            }
            return arguments;
        }
    }
}

/// GEN-13: the evaluated constructor has all fields in declaration order.
/// The parameter's specialized type supplies the struct identity when the
/// instance reads this tuple of field values.
pub(crate) fn default_value(
    program: &Program,
    value: &Expr,
    expected: &Type,
) -> Option<ConstantValue> {
    use crate::constant::{Typed, fit, non_null};

    // TYPE-8, TYPE-14: a non-null argument can enter any without a Widen
    // node. Apply the same boxing and optional lift as a written argument.
    if expected.is_any_box() {
        let (payload, destination) = match &value.kind {
            // GEN-5k: Widen already boxed the whole payload. At any?
            // the box stays present even when its nullable payload is null.
            ExprKind::Widen(inner) => (inner.as_ref(), non_null(expected)),
            ExprKind::Literal(crate::hir::Value::Null) if matches!(expected, Type::Nullable(_)) => {
                return Some(ConstantValue::Null);
            }
            _ => (value, expected),
        };
        let ty = if payload.ty.is_any_box() {
            // A scalar read through a box may retain only its literal.
            let ExprKind::Literal(literal) = &payload.kind else {
                return None;
            };
            crate::constant::given_type(program, &literal.clone().into())?
        } else {
            payload.ty.clone()
        };
        let held = default_value(program, payload, &ty)?;
        return fit(Typed::of(held, Some(ty)), Some(destination), program).ok();
    }
    let part = |value: &Expr, ty: &Type| default_value(program, value, ty);
    let expected = non_null(expected);
    Some(match &value.kind {
        ExprKind::Literal(value) => value.clone().into(),
        ExprKind::EnumMember {
            module,
            declaration,
            member,
        } => crate::constant::enum_values(program, (*module, *declaration))?
            .get(*member)?
            .clone(),
        ExprKind::Construct { arguments, .. } => {
            let fields = program.field_types(non_null(&value.ty))?;
            ConstantValue::Tuple(
                arguments
                    .iter()
                    .map(|arg| part(&arg.value, fields.get(arg.parameter?)?))
                    .collect::<Option<_>>()?,
            )
        }
        ExprKind::Tuple(values) => {
            let Type::Tuple(types) = expected else {
                return None;
            };
            if values.len() != types.len() {
                return None;
            }
            ConstantValue::Tuple(
                values
                    .iter()
                    .zip(types)
                    .map(|(value, ty)| part(value, ty))
                    .collect::<Option<_>>()?,
            )
        }
        ExprKind::Sequence(values) => {
            let (Type::Set(element) | Type::List { element, .. }) = expected else {
                return None;
            };
            let items = values
                .iter()
                .map(|value| part(value, element))
                .collect::<Option<_>>()?;
            if matches!(expected, Type::Set(_)) {
                ConstantValue::set(items, values.iter().map(|item| item.at).collect())
            } else {
                ConstantValue::List(items)
            }
        }
        // EXPR-9: preserve the key sites alongside the canonical entries.
        ExprKind::Pairs(entries) => {
            let Type::Dict { key, value } = expected else {
                return None;
            };
            ConstantValue::dictionary(
                entries
                    .iter()
                    .map(|(k, v)| Some(ConstantValue::Tuple(vec![part(k, key)?, part(v, value)?])))
                    .collect::<Option<_>>()?,
                entries.iter().map(|(key, _)| key.at).collect(),
            )
        }
        ExprKind::NullableValue(inner) => return part(inner, expected),
        _ => return None,
    })
}

fn call_key(program: &Program, callee: &Callee, arguments: &[Argument]) -> Option<InstanceKey> {
    let (module, declaration) = callee.declaration()?;
    let Detail::Callable(signature) = program.modules[module].details.get(declaration)? else {
        return None;
    };
    let generics = instance_generics(program, callee);
    let captures = Captures::with_generics(program, callee, &generics, signature, arguments);
    let constants = program.call_const_inputs(callee, arguments).ok()?;
    let requirements = match callee {
        Callee::Function { requirements, .. } | Callee::Candidate { requirements, .. } => {
            requirements.as_slice()
        }
        _ => &[],
    };
    key(
        program,
        (module, declaration),
        &generics,
        callee.type_packs(),
        &captures,
        &functions_of(arguments),
        (requirements, &constants, callee.test_candidates()),
    )
}

/// The caller's resource limits for instancing static function arguments.
#[derive(Debug, Clone, Copy, Default)]
pub struct CallableLimits {
    /// Copied targets, statements, expressions and locals allowed in one request.
    pub size: usize,
    /// Copied nodes allowed across all instances in one monomorphisation pass.
    pub total: usize,
    /// Nested nodes allowed on one path through the specialized body.
    pub depth: usize,
    /// Deeper requests for the same declaration allowed on one request chain.
    pub growth: usize,
}

/// Which limit prevented the target from writing an instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CallableLimit {
    /// The request would copy too many nodes to specialize its body.
    Size,
    /// The request would exceed the pass-wide copy budget.
    Total,
    /// The resulting body would nest too deeply to copy or emit safely.
    Depth,
    /// The same declaration was requested too often with a deeper argument.
    Growth,
}

/// One call's request for an instance.
struct Asked {
    /// The position of the declaration's module in the program.
    module: usize,
    /// The declaration's position in that module.
    declaration: usize,
    /// What each of its generic parameters stands for at the call.
    generics: Vec<GenericArgument>,
    /// The concrete type sequences of the call's generic packs.
    type_packs: Vec<TypePackArgument>,
    /// Ordinary const values needed by a compile-time check in the body.
    constants: Vec<crate::ConstInput>,
    /// Which arguments the call captures in its parameter packs.
    captures: Captures,
    /// What answers each requirement it states there.
    requirements: Vec<Answer>,
    /// The test module's candidate scope, if this body is called while testing.
    test_candidates: Option<crate::TestCandidateScope>,
    /// Shared targets by original slot, even for a synthesized call whose
    /// expression goes out of scope before its request is reached.
    functions: Vec<(usize, Arc<Callee>)>,
    /// The anonymous target depth of each of those arguments.
    depths: Vec<(usize, usize)>,
    /// The forecast cost of this specialization, zero without callable arguments.
    nodes: usize,
    /// True when this request comes directly from an `instantiate` declaration (GEN-8).
    materialized: bool,
    /// Where the request is written: the call, eval, run or `instantiate`.
    at: Location,
}

/// A completed request on the path to another instance.
struct ChainLink {
    declaration: (usize, usize),
    depths: Vec<(usize, usize)>,
    /// Index of the preceding callable request in the search's request list.
    parent: Option<usize>,
}

/// What an eval's run is wired with (core's CEVAL-1: "core's `replay`
/// wired to each temporal input of the target, and the target's result
/// as the entry's").
pub struct Wiring {
    /// Each replay, by the argument's position in the call and the type
    /// of its input. Several replays can supply one pack (FN-8).
    pub inputs: Vec<(usize, Type)>,
    /// The type of the target's result, where it has one.
    pub result: Option<Type>,
}

/// What the trace of a `signal` input is replayed as. TST-5: "The eval's
/// entry (TST-8) replays those ticks as publications of a `bool` and
/// connects the signal to them".
const TICK: Type = Type::Scalar(crate::types::Scalar::Bool);

/// The endpoint payload for a trace of publications (TST-5, TYPE-16).
/// Replays and the lifted node receiving those replays use the same type.
pub fn trace_payload(trace: &Type) -> Option<Type> {
    trace.trace_payload()
}

/// What the run of the eval that takes `call` is wired with; `eval` is
/// the eval's own type, a trace of what the target publishes. `None`
/// where `call` is no call of a function.
///
/// A target with no generic parameter says the type of each input and
/// of its result: they are its own. A generic one with a body has those
/// its instance is read with: its signature with the generic arguments
/// of the call in place, each default complete as in the request for the
/// instance (GEN-2d). No instance is made or looked up for them, and
/// they are the same where the limits of the target decline it (FN-17).
///
/// The types of any other generic target are read back from its traces,
/// since a trace's cell is the delta of what is published (the
/// language's TST-5): a scalar is its own delta, and a set's and a
/// nullable's delta name the type they are of. A delta does not say
/// that a part of it was an `atomic<V>`, whose delta is V.
pub fn run_wiring(program: &Program, call: &Expr, eval: &Type) -> Option<Wiring> {
    let ExprKind::Call {
        callee:
            callee @ Callee::Function {
                module,
                declaration,
                generics,
                ..
            },
        arguments,
        ..
    } = &call.kind
    else {
        return None;
    };
    let Some(Detail::Callable(signature)) = program.modules[*module].details.get(*declaration)
    else {
        return None;
    };
    // A generic target's parameters as this call takes them (GEN-2).
    let completed = instance_generics(program, callee);
    let captures = Captures::with_generics(program, callee, &completed, signature, arguments);
    let has_body = matches!(
        program.modules[*module].bodies.get(*declaration),
        Some(Some(_))
    );
    let taken = (has_body && !generics.is_empty()).then(|| {
        let map: Vec<(Location, &GenericArgument)> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(completed.iter())
            .collect();
        crate::pack_types::PackTypes::new(&signature.generics, callee.type_packs())
            .signature_in_instance(program, signature, &completed, &map)
    });
    // Where the target's own types are known, its inputs and result are
    // of them; otherwise they are read back from the traces.
    let known = signature.generics.is_empty() || taken.is_some();
    let parameters = &taken.as_ref().unwrap_or(signature).parameters;
    let inputs = runtime_arguments(arguments)
        .filter_map(|(position, argument)| {
            let replayed = |ty: Type| (position, if is_signal(&ty) { TICK } else { ty });
            let parameter = parameters.get(argument.parameter?)?;
            // Only an argument that is a trace is replayed.
            let payload = trace_payload(&argument.value.ty)?;
            if let Some(ty) = captures.ty(argument) {
                return Some(replayed(ty.clone()));
            }
            // TYPE-16: a window's delta is "V: the value that arrived",
            // so a trace of one is a trace of V: the window is the
            // parameter's.
            // TYPE-14: a `?` that says the input may be left out is no part of
            // what a trace gives it.
            let declared = crate::values::omission_removed(program, &parameter.ty);
            let windowed = matches!(declared, Type::RollingWindow { .. });
            Some(replayed(if known || windowed {
                declared.clone()
            } else {
                payload
            }))
        })
        .collect();
    // The call's own type is the result as this call has it, but where a
    // default was completed since: that type can still name it.
    let windowed = matches!(call.ty, Type::RollingWindow { .. });
    let result = match signature.result_at_call(generics) {
        None => None,
        Some(_) if let (Cow::Owned(_), Some(taken)) = (&completed, &taken) => taken.result.clone(),
        Some(_) if known || windowed => Some(call.ty.clone()),
        Some(_) => trace_payload(eval),
    };
    Some(Wiring { inputs, result })
}

/// The type of what the entry of the run statement `run` publishes,
/// which the run records (core's CRUN-8): "The run wires `record` to
/// the entry's result". `None` for an entry with no result, and where
/// the statement's call is no call of a function.
pub fn run_result(program: &Program, run: &Run) -> Option<Type> {
    let ExprKind::Call {
        callee:
            Callee::Function {
                module,
                declaration,
                generics,
                ..
            },
        ..
    } = &run.call.kind
    else {
        return None;
    };
    let Some(Detail::Callable(signature)) = program.modules[*module].details.get(*declaration)
    else {
        return None;
    };
    // The call's own type is the result as this call has it: with the
    // generic arguments of the call in place of the entry's generic
    // parameters.
    signature
        .result_at_call(generics)
        .map(|_| run.call.ty.clone())
}

/// The temporal function `name` of core's module: `replay`, `record`.
pub fn core_function(program: &Program, name: &str) -> Option<(usize, usize)> {
    let core = program.core()?;
    let declaration = program.modules[core]
        .declarations
        .iter()
        .position(|declared| {
            declared.name == name && declared.kind == DeclarationKind::Function(Role::Temporal)
        })?;
    Some((core, declaration))
}

/// Where the search starts: a call outside every instance.
#[derive(Debug, Clone, Copy)]
struct Root {
    /// Where the call is written.
    at: Location,
    /// The use that makes it, of a generic binding ([`Applied`]).
    used: Option<Location>,
}

impl Root {
    /// A call the source writes.
    fn at(at: Location) -> Self {
        Root { at, used: None }
    }
}

/// True for a temporal function, a temporal candidate of an operator, or
/// an adaptor (SVC-3b), that has generic parameters and a body.
fn generic_temporal(program: &Program, module: usize, declaration: usize) -> bool {
    let Some(declared) = program.modules.get(module) else {
        return false;
    };
    let temporal = declared
        .declarations
        .get(declaration)
        .is_some_and(|declaration| {
            declaration.kind.role() == Some(Role::Temporal)
                || declaration.kind == DeclarationKind::Adaptor
        });
    temporal && generic(program, module, declaration)
}

/// True for a declaration with generic parameters and a body.
fn generic(program: &Program, module: usize, declaration: usize) -> bool {
    let Some(declared) = program.modules.get(module) else {
        return false;
    };
    let generic = matches!(
        declared.details.get(declaration),
        Some(Detail::Callable(signature)) if !signature.generics.is_empty() || signature.parameters.iter().any(|parameter| parameter.pack.is_some() || matches!(parameter.ty, Type::Function(_)))
    );
    generic && matches!(declared.bodies.get(declaration), Some(Some(_)))
}

/// Read the static callable arguments by the original parameter index.
fn function_arguments<'a>(
    arguments: impl IntoIterator<Item = &'a Argument>,
) -> impl Iterator<Item = (usize, &'a Arc<Callee>)> {
    arguments.into_iter().filter_map(|argument| {
        let ExprKind::StaticCallable(target) = &argument.value.kind else {
            return None;
        };
        Some((argument.parameter?, target))
    })
}

/// The function given at each parameter of function type. One given as an
/// entry of a pack is that entry's ([`crate::hir::PackInput::function`]).
fn functions_of(arguments: &[Argument]) -> Vec<(usize, Arc<Callee>)> {
    let fixed = arguments.iter().filter(|argument| argument.pack.is_none());
    let mut functions: Vec<_> = function_arguments(fixed)
        .map(|(slot, target)| (slot, Arc::clone(target)))
        .collect();
    functions.sort_by_key(|(slot, _)| *slot);
    functions
}

fn owned_functions(functions: &[(usize, Arc<Callee>)]) -> Vec<(usize, Callee)> {
    functions
        .iter()
        .map(|(slot, target)| (*slot, (**target).clone()))
        .collect()
}

fn called_or_supplied(value: &Expr) -> Option<&Callee> {
    match &value.kind {
        ExprKind::Call { callee, .. } => Some(callee),
        ExprKind::StaticCallable(callee) => Some(callee),
        _ => None,
    }
}

struct CopyBudget {
    remaining: usize,
    depth_limit: usize,
}

impl CopyBudget {
    fn spend(&mut self, nodes: usize, depth: usize) -> Result<(), CallableLimit> {
        if depth > self.depth_limit {
            return Err(CallableLimit::Depth);
        }
        self.remaining = self
            .remaining
            .checked_sub(nodes)
            .ok_or(CallableLimit::Size)?;
        Ok(())
    }
}

struct CallableShape {
    /// Deepest HIR node or callee, counting from the whole body's root.
    deepest: usize,
    /// The anonymous callee levels, which measure repeated request growth.
    anonymous: usize,
}

struct ArgumentCost {
    nodes: usize,
    height: usize,
}

/// Spend the cost of one callee and its owned body. A named callee owns
/// its identity and an anonymous callee owns the nodes of its body.
fn callable_shape(
    target: &Callee,
    depth: usize,
    budget: &mut CopyBudget,
    arguments: &[(usize, ArgumentCost)],
) -> Result<CallableShape, CallableLimit> {
    if let Callee::Parameter { parameter, .. } = target
        && let Some((_, cost)) = arguments.iter().find(|(slot, _)| slot == parameter)
    {
        let deepest = depth + cost.height - 1;
        budget.spend(cost.nodes, deepest)?;
        // In the forecast only, the argument's anonymous nesting was
        // already measured. Its structural depth grows at this use site.
        return Ok(CallableShape {
            deepest,
            anonymous: 0,
        });
    }
    budget.spend(1, depth)?;
    if let Callee::Anonymous(function) = target {
        let mut shape = body_shape(&function.body, depth + 1, budget, arguments)?;
        shape.anonymous += 1;
        return Ok(shape);
    }
    Ok(CallableShape {
        deepest: depth,
        anonymous: 0,
    })
}

/// Walk an owned body. When `arguments` is given, forecast each copy the
/// instancing pass makes at a call or forwarding use of a static parameter.
fn body_shape(
    body: &Body,
    depth: usize,
    budget: &mut CopyBudget,
    arguments: &[(usize, ArgumentCost)],
) -> Result<CallableShape, CallableLimit> {
    let mut shape = CallableShape {
        deepest: depth - 1,
        anonymous: 0,
    };
    budget.spend(body.locals.len(), shape.deepest)?;
    walk_statement_nodes_at(&body.statements, depth, &mut |node, depth| {
        budget.spend(1, depth)?;
        shape.deepest = shape.deepest.max(depth);
        if let Node::Expression(expression) = node
            && let Some(callee) = called_or_supplied(expression)
        {
            let nested = callable_shape(callee, depth + 1, budget, arguments)?;
            shape.deepest = shape.deepest.max(nested.deepest);
            shape.anonymous = shape.anonymous.max(nested.anonymous);
        }
        Ok(())
    })?;
    Ok(shape)
}

/// A request's anonymous nesting by slot and its forecast copy cost.
struct RequestCost {
    depths: Vec<(usize, usize)>,
    nodes: usize,
}

/// Check the borrowed arguments and the body that their instance would
/// own. Neither a wide copy nor a deeply nested copy may be constructed
/// first and checked only when it makes its next request.
fn request_cost(
    program: &Program,
    (module, declaration): (usize, usize),
    arguments: &[Argument],
    limits: &CallableLimits,
) -> Result<RequestCost, CallableLimit> {
    let mut budget = CopyBudget {
        remaining: limits.size,
        depth_limit: limits.depth,
    };
    let mut costs = Vec::new();
    let mut depths = Vec::new();
    for (slot, target) in function_arguments(arguments) {
        let before = budget.remaining;
        let shape = callable_shape(target, 1, &mut budget, &[])?;
        depths.push((slot, shape.anonymous));
        costs.push((
            slot,
            ArgumentCost {
                nodes: before - budget.remaining,
                height: shape.deepest,
            },
        ));
    }
    if !costs.is_empty()
        && let Some(body) = &program.modules[module].bodies[declaration]
    {
        body_shape(body, 1, &mut budget, &costs)?;
    }
    Ok(RequestCost {
        depths,
        nodes: limits.size - budget.remaining,
    })
}

fn exceeds_growth(
    declaration: (usize, usize),
    depths: &[(usize, usize)],
    requests: &[ChainLink],
    mut parent: Option<usize>,
    mut remaining: usize,
) -> bool {
    if depths.iter().all(|(_, depth)| *depth == 0) {
        return false;
    }
    while let Some(index) = parent {
        let above = &requests[index];
        if above.declaration == declaration
            && depths.iter().any(|(slot, depth)| {
                above.depths.iter().any(|(previous_slot, previous_depth)| {
                    slot == previous_slot && depth > previous_depth
                })
            })
        {
            if remaining == 0 {
                return true;
            }
            remaining -= 1;
        }
        parent = above.parent;
    }
    false
}

/// The key of the instance a call of `declaration` asks for
/// ([`InstanceKey`]). `None` where a target cannot write it: a part of
/// it names a generic parameter or is not known, or the call does not
/// say what each generic parameter, or each parameter of function type,
/// of the declaration is.
fn key(
    program: &Program,
    declaration: (usize, usize),
    generics: &[GenericArgument],
    type_packs: &[TypePackArgument],
    captures: &Captures,
    functions: &[(usize, Arc<Callee>)],
    (requirements, constants, test_candidates): (
        &[Answer],
        &[crate::ConstInput],
        Option<crate::TestCandidateScope>,
    ),
) -> Option<InstanceKey> {
    let Some(Detail::Callable(_)) = program
        .modules
        .get(declaration.0)?
        .details
        .get(declaration.1)
    else {
        return None;
    };
    let packs = captures.inputs();
    let inputs = crate::InstanceInputs {
        type_packs,
        pack_inputs: Some(&packs),
        constants,
        test_candidates,
        ..Default::default()
    };
    let request = crate::instance_set::Request {
        declaration,
        generics,
        requirements,
        inputs: program.relevant_inputs(declaration, inputs),
    };
    let key = request.key_with_functions(
        program,
        functions
            .iter()
            .map(|(slot, target)| (*slot, target.as_ref())),
    );
    key.is_whole().then_some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call_positions(program: &Program, pass: &Monomorphised) -> Vec<usize> {
        let mut positions = Vec::new();
        for body in program.modules[0].bodies.iter().flatten() {
            walk_statements(&body.statements, &mut |value| {
                if let ExprKind::Call {
                    callee, arguments, ..
                } = &value.kind
                {
                    positions.push(pass.find_call(program, callee, arguments).unwrap());
                }
            });
        }
        positions
    }

    /// GEN-3c, GEN-2d, GEN-8d: a sibling default or a later conjunct
    /// supplies a value. Each call must have a complete instance key.
    #[test]
    fn value_equalities_supply_concrete_instance_arguments() {
        let program = crate::tests::analyse_callback(
            "module m
const fn linked<const N: i64, const M: i64 = 3>() -> i64 requires N == M => N
const fn chained<const N: i64 = 2, const K: i64, const M: i64 = N>(items: list<i64, M>) -> i64
    requires N == K && K == 3 => M
const fn by_default() -> i64 => linked()
const fn by_chain() -> i64 => chained([1, 2, 3])
",
        );
        let mut diagnostics = Diagnostics::new();
        let pass = monomorphise(&program, CallableLimits::default(), &mut diagnostics);
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        let mut widths = Vec::new();
        for index in call_positions(&program, &pass) {
            let generics = &pass.instances()[index].key.generics;
            widths.push(generics.len());
            for argument in generics {
                assert_eq!(argument.text().as_deref(), Some("3"));
            }
        }
        assert_eq!(widths, [2, 3]);
    }

    /// GEN-2d, GEN-13: an omitted call and a written call with the same
    /// value request and find the same concrete instance.
    #[test]
    fn a_call_in_a_generic_default_keys_the_instance_by_value() {
        let program = crate::tests::analyse_callback(
            "module m\n\
             const fn three() -> i64 => 3\n\
             const fn called<const x: i64 = three()>() -> i64 => x\n\
             const fn omitted() -> i64 => called()\n\
             const fn written() -> i64 => called<three()>()\n\
             const fn outer<const y: i64 = omitted()>() -> i64 => y\n\
             const fn nested() -> i64 => outer()\n",
        );
        let mut diagnostics = Diagnostics::new();
        let limits = CallableLimits {
            size: 100,
            total: 100,
            depth: 100,
            growth: 10,
        };
        let pass = monomorphise(&program, limits, &mut diagnostics);
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        let positions = call_positions(&program, &pass);
        assert_eq!(positions.len(), 3);
        assert_eq!(positions[0], positions[1]);
        // GEN-2d: the nested call supplies the value of outer's own y.
        let outer = &pass.instances()[positions[2]];
        assert_eq!(outer.key.generics[0].text().as_deref(), Some("3"));
        assert!(matches!(
            outer.body.statements.as_slice(),
            [Stmt::Return {
                value: Some(Expr {
                    kind: ExprKind::Literal(crate::hir::Value::Int(3)),
                    ..
                }),
                ..
            }]
        ));
    }

    /// GEN-2d, UNIT-13: the two branches request the same bindings at
    /// each level, including through calls inside the helper's body.
    #[test]
    fn branching_defaults_share_bindings() {
        let program = crate::tests::analyse_callback(
            "module m\n\
             const fn first(a: i64, b: i64) -> i64 => a\n\
             const fn zero() -> i64 => 0\n\
             const fn leaf<const x: i64 = zero()>() -> i64 => x\n\
             const fn pair<const x: i64 = first(leaf(), leaf())>() -> i64 => x\n\
             const fn both() -> i64 => first(pair(), pair())\n\
             const fn root<const x: i64 = both()>() -> i64 => x\n\
             const fn run_root() -> i64 => root()\n",
        );
        let reads = DefaultReads::default();
        let body = program.modules[0].bodies.last().unwrap().as_ref().unwrap();
        let mut results = Vec::new();
        walk_statements(&body.statements, &mut |value| {
            if let ExprKind::Call { callee, .. } = &value.kind {
                let arguments = resolve_defaults(&program, callee, &[], &reads);
                results.push(GenericArg::of(&program, &arguments[0]));
            }
        });
        assert_eq!(results, [GenericArg::Value(ConstKey::Whole("0".into()))]);
        assert_eq!(reads.attempts.get(), 3);
    }

    /// GEN-2d, TYPE-8: implicit boxes use the same key as written
    /// arguments, and a boxed struct retains its concrete field layout.
    #[test]
    fn defaults_preserve_box_payloads() {
        use crate::values::ConstantExpressions;

        let program = crate::tests::analyse_callback(
            "module m\n\
             struct Boxed<T> { value: T }\n\
             const fn three() -> i64 => 3\n\
             const fn make_box() -> Boxed<i64> => Boxed(value: 3)\n\
             const fn tag<const x: any = three()>() -> any => x\n\
             const fn record_tag<const x: any = make_box()>() -> any => x\n\
             const fn omitted() -> any => tag()\n\
             const fn written() -> any => tag<3>()\n\
             const fn boxed_record() -> any => record_tag()\n",
        );
        let mut keys = Vec::new();
        for body in program.modules[0].bodies.iter().flatten() {
            walk_statements(&body.statements, &mut |value| {
                if let ExprKind::Call { callee, .. } = &value.kind {
                    let arguments = instance_generics(&program, callee);
                    let GenericArgument::Constant(given) = &arguments[0] else {
                        panic!()
                    };
                    let any = Type::Scalar(crate::Scalar::Any);
                    let Some(ExprKind::Widen(payload)) =
                        program.constant(&given.value, &any, value.at)
                    else {
                        panic!()
                    };
                    if keys.len() == 2 {
                        assert!(matches!(payload.kind, ExprKind::Construct { .. }));
                    }
                    keys.push(GenericArg::of(&program, &arguments[0]));
                }
            });
        }
        assert_eq!(keys.len(), 3);
        assert_eq!(keys[0], keys[1]);
    }

    /// GEN-2d, GEN-5k, TYPE-8, TYPE-14: lifting an existing box to any?
    /// preserves both its presence and the nullable type inside it.
    #[test]
    fn optional_defaults_keep_whole_nullable_boxes() {
        for initial in ["null", "7"] {
            let program = crate::tests::analyse_callback(&format!(
                "module m\n\
                 const NUMBER: i64? = {initial}\n\
                 const BOX: any = NUMBER\n\
                 const fn maybe_number() -> i64? => {initial}\n\
                 const fn whole_number() -> any => maybe_number()\n\
                 const fn tag<const x: any? = whole_number()>() -> any? => x\n\
                 const fn omitted() -> any? => tag()\n\
                 const fn written() -> any? => tag<BOX>()\n",
            ));
            let module = &program.modules[0];
            let key = |name: &str| {
                let body = module.bodies[module.scope[name][0]].as_ref().unwrap();
                let mut key = None;
                walk_statements(&body.statements, &mut |value| {
                    if let ExprKind::Call { callee, .. } = &value.kind {
                        let arguments = instance_generics(&program, callee);
                        let GenericArgument::Constant(given) = &arguments[0] else {
                            panic!()
                        };
                        assert!(
                            matches!(&given.value, ConstantValue::Boxed(ty, _, false)
                            if matches!(ty.as_ref(), Type::Nullable(_))),
                            "{initial}: {given:?}"
                        );
                        key = Some(GenericArg::of(&program, &arguments[0]));
                    }
                });
                key.unwrap()
            };
            assert_eq!(key("omitted"), key("written"), "{initial}");
        }
    }

    /// GEN-2d, TYPE-14, EXPR-9: evaluation keeps the nullable type on
    /// the sequence of a present set. It must still reconstruct as a set.
    #[test]
    fn present_optional_set_default_round_trips() {
        use crate::values::ConstantExpressions;

        let program = crate::tests::analyse_callback("module m\nconst fn one() -> i64 => 1\n");
        let at = program.modules[0].declarations[0].at;
        let ty = Type::Nullable(Box::new(Type::Set(Box::new(Type::Scalar(
            crate::Scalar::I64,
        )))));
        let set = ConstantValue::set(vec![ConstantValue::Int(1)], vec![at]);
        let expression = Expr::unsettled(program.constant(&set, &ty, at).unwrap(), ty.clone(), at);
        let crate::known_constants::Outcome::Value(read) =
            crate::expected_calls::evaluated_argument(&program, &expression)
        else {
            panic!()
        };
        let result = default_value(&program, &read, &ty).unwrap();
        assert_eq!(result.key(), set.key());
        assert!(program.constant(&result, &ty, at).is_some());
    }

    /// FN-17: gathering a batch of requests must not copy their bodies,
    /// even when the pass has no budget for any of them.
    #[test]
    fn queued_requests_share_their_anonymous_arguments() {
        let program = crate::tests::analyse_callback(
            "module m\n\
             const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n\
             const fn first() -> i64 => apply(fn(x) => x, 1)\n\
             const fn second() -> i64 => apply(fn(x) => x, 2)\n",
        );
        let pass = Monomorphised {
            // The first declaration, apply, is written by instance.
            requiring: BTreeSet::from([(0, 0)]),
            limits: CallableLimits {
                size: 100,
                depth: 100,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut layouts = program.prepare_layout_queries();
        let requests = pass.root_requests(&program, &mut layouts);
        assert_eq!(requests.len(), 2);
        let mut targets = Vec::new();
        for body in program.modules[0].bodies.iter().flatten() {
            walk_statements(&body.statements, &mut |value| {
                if let ExprKind::StaticCallable(target) = &value.kind {
                    targets.push(Arc::clone(target));
                }
            });
        }
        assert_eq!(targets.len(), requests.len());
        for (request, target) in requests.iter().zip(targets) {
            assert!(Arc::ptr_eq(&request.functions[0].1, &target));
        }
    }
}
