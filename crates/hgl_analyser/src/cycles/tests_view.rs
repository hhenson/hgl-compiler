//! Defaults that depend on themselves with a test's candidates (UNIT-8,
//! TST-1).
//!
//! A default that a test declares selects among the candidates of the module's
//! tests, and such a candidate may leave out the same default. A module's own
//! default selects none of them (TST-26).
//!
//! ```text
//! test t {
//!     impl const fn kind(value: i64) -> i64 => taken()
//!     const fn taken(k: i64 = kind(7)) -> i64 => k
//!     assert taken() == 1
//! }
//! ```
//!
//! The graph of [`super`] has each default as production reads it, and no
//! cycle there. This walks what each module's tests reach instead: the
//! instances their calls make in the tests' view and the defaults those calls
//! leave out, of generic value parameters too (GEN-2d). A function that a call
//! hands on counts where the body called invokes it (FN-17), as
//! [`super::callbacks`] finds it.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::Arc;

use hgl_diagnostics::{Code, Diagnostic, Diagnostics, Location};
use petgraph::algo::kosaraju_scc;
use petgraph::graph::{DiGraph, NodeIndex};

use super::callbacks::{CallbackUses, supplied_slots};
use super::{Application, Declared, callback_slots, cycles_in, default_cycle, omitted_generics};
use crate::call_inputs::{DefaultValue, LeftOut, left_out};
use crate::codes;
use crate::expected_calls::instance_of;
use crate::hir::{Callee, Expr, ExprKind, Stmt, walk_statements};
use crate::instance_set::{Instance, InstanceKey};
use crate::program::Program;
use crate::test_candidates::declares_test_candidates;
use crate::types::Detail;
use crate::values::{FieldDefaults, OperatorDefaultReads, omitted_fields, reread_generic_default};

/// Reports each default that needs itself in a test's view, at its
/// expression, unless the ordinary reading has reported it.
pub(super) fn check(program: &Program, callbacks: &CallbackUses, diagnostics: &mut Diagnostics) {
    for (index, module) in program.modules.iter().enumerate() {
        if !declares_test_candidates(module) {
            continue;
        }
        // Most tests reach no cycle, even where every function given counts.
        // Where one does, only those that a body invokes count (FN-17), and
        // the bodies are the ones that the tests reach.
        let every = Reached::of(
            index,
            Walk {
                program,
                invoked: None,
            },
        );
        if every.cycles().next().is_none() {
            continue;
        }
        let invoked = callbacks.in_instances(program, &every.made);
        let walk = Walk {
            program,
            invoked: Some(&invoked),
        };
        Reached::of(index, walk).report(&module.path, diagnostics);
    }
}

/// A call that evaluating a body makes: itself, or the function given that
/// it stands for.
struct Made {
    /// The call, or the function given.
    value: Expr,
    /// The parameters it gives a value.
    supplied: Vec<usize>,
}

/// Finds the calls that a body makes.
#[derive(Clone, Copy)]
struct Walk<'a> {
    program: &'a Program,
    /// The functions given that each body invokes. With none, each counts as
    /// invoked, with no argument.
    invoked: Option<&'a CallbackUses>,
}

impl Walk<'_> {
    /// Each call in the tests' view that evaluating `statements` may make.
    fn calls_of(self, statements: &[Stmt]) -> Vec<Made> {
        let mut found = Vec::new();
        self.gather(statements, &mut found);
        found
    }

    fn gather(self, statements: &[Stmt], found: &mut Vec<Made>) {
        walk_statements(statements, &mut |value| match &value.kind {
            ExprKind::Call {
                callee, arguments, ..
            } => {
                // A function written out and called on the spot.
                if let Callee::Anonymous(function) = callee {
                    self.gather(&function.body.statements, found);
                }
                // A call outside the view never comes back into it, except by a
                // function that it is given.
                let Some(called) = callee.declaration() else {
                    return;
                };
                if callee.test_candidates().is_some() {
                    found.push(Made {
                        value: value.clone(),
                        supplied: supplied_slots(arguments),
                    });
                }
                if let Some(invoked) = self.invoked {
                    for (target, value, supplied) in
                        invoked.of_made_call(self.program, value, called, arguments)
                    {
                        self.given(target, value, supplied, found);
                    }
                } else {
                    for argument in arguments {
                        if let ExprKind::StaticCallable(target) = &argument.value.kind {
                            self.given(target, &argument.value, &[], found);
                        }
                    }
                }
            }
            ExprKind::Construct {
                module,
                declaration,
                ..
            } => {
                // TYPE-5, TST-1: constructing a test-only struct reads its
                // omitted field defaults in the tests' view.
                if self.program.modules[*module].declarations[*declaration].test_only {
                    found.push(Made {
                        value: value.clone(),
                        supplied: Vec::new(),
                    });
                }
            }
            _ => {}
        });
    }

    /// FN-17: the calls that invoking `target`, written as `value`, makes
    /// where it is given the arguments `supplied`.
    fn given(self, target: &Callee, value: &Expr, supplied: &[usize], found: &mut Vec<Made>) {
        if let Callee::Anonymous(function) = target {
            self.gather(&function.body.statements, found);
        } else if let Some(declared) = target.declaration()
            && target.test_candidates().is_some()
        {
            found.push(Made {
                value: value.clone(),
                supplied: callback_slots(self.program, declared, supplied),
            });
        }
    }
}

/// The outcome of reading one generic parameter's default in the tests' view.
enum GenericDefault {
    /// The default makes no call in the tests' view, so it needs no node.
    Empty,
    /// The default was added to the graph as this node.
    Node(NodeIndex),
    /// The current root is past the GEN-13 limit for this parameter; do not
    /// cache the miss for later roots.
    PastLimit,
}

/// GEN-13: records one new specialization under `key` for the current root,
/// returning `false` once `limit` entries have already been admitted.
fn admit<K: Eq + Hash>(counts: &mut HashMap<K, usize>, key: K, limit: usize) -> bool {
    let count = counts.entry(key).or_insert(0);
    if *count >= limit {
        return false;
    }
    *count += 1;
    true
}

/// What a call evaluates: the body of an instance, or a default.
struct Evaluated {
    /// The function called.
    declaration: Declared,
    /// For a default, its place and its parameter's name.
    default: Option<(Location, String)>,
}

/// What the tests of one module reach.
struct Reached<'a> {
    walk: Walk<'a>,
    /// Each thing evaluated, with an edge to each other it evaluates.
    graph: DiGraph<Evaluated, ()>,
    /// The nodes of the instances.
    instances: HashMap<InstanceKey, NodeIndex>,
    /// The instances, in the order they are met.
    made: Vec<Arc<Instance>>,
    /// The nodes of the defaults, by place, and written out as a call takes
    /// them: each generic argument may give another.
    defaults: HashMap<(Location, String), NodeIndex>,
    /// The nodes of the generic defaults, by function and parameter, and what
    /// the call gives the function's generic parameters written out. `None` for
    /// one that makes no call in the tests' view.
    generic_defaults: HashMap<(Declared, usize, String), Option<NodeIndex>>,
    /// The nodes whose calls are not followed yet in the current root.
    pending: Vec<NodeIndex>,
    /// Whether each graph node (by `NodeIndex::index`) and every node
    /// transitively reachable from it has been fully expanded without hitting
    /// any GEN-13 limit.
    complete: Vec<bool>,
    /// Outgoing calls kept for nodes that are not yet transitively complete,
    /// so a later root with a fresh budget can re-expand them without cloning
    /// the call list.
    incomplete_calls: HashMap<NodeIndex, Arc<[Made]>>,
    /// GEN-13: new instances of each declaration expanded from the current
    /// root.
    root_instances: HashMap<Declared, usize>,
    /// GEN-13: new specialized parameter defaults at each site expanded from
    /// the current root.
    root_defaults: HashMap<Location, usize>,
    /// GEN-13: new generic defaults of each parameter expanded from the
    /// current root.
    root_generic_defaults: HashMap<(Declared, usize), usize>,
    /// Incomplete nodes already queued in the current root.
    root_seen: HashSet<NodeIndex>,
    /// Incomplete nodes queued in the current root, marked complete if the
    /// root finishes without hitting any limit.
    root_expanded: Vec<NodeIndex>,
    /// Whether the current root dropped any edge on a GEN-13 limit.
    root_truncated: bool,
}

impl<'a> Reached<'a> {
    /// What the tests of `module_index` reach.
    fn of(module_index: usize, walk: Walk<'a>) -> Self {
        let module = &walk.program.modules[module_index];
        let mut reached = Self {
            walk,
            graph: DiGraph::new(),
            instances: HashMap::new(),
            made: Vec::new(),
            defaults: HashMap::new(),
            generic_defaults: HashMap::new(),
            pending: Vec::new(),
            complete: Vec::new(),
            incomplete_calls: HashMap::new(),
            root_instances: HashMap::new(),
            root_defaults: HashMap::new(),
            root_generic_defaults: HashMap::new(),
            root_seen: HashSet::new(),
            root_expanded: Vec::new(),
            root_truncated: false,
        };
        for body in module.test_bodies.iter().flatten() {
            for call in walk.calls_of(&body.statements) {
                reached.follow_call(&call);
            }
        }
        // UNIT-8, TST-1: a default that a test declares is read in the tests'
        // view even where no statement of the test calls or constructs its
        // owner.
        for (position, defaults) in module.defaults.iter().enumerate() {
            if !module.declarations[position].test_only {
                continue;
            }
            let declaration = (module_index, position);
            for (slot, default) in defaults.iter().enumerate() {
                let Some(default) = default else { continue };
                let name = match module.details.get(position) {
                    Some(Detail::Callable(signature))
                        if module.declarations[position].declares_default(default) =>
                    {
                        signature
                            .parameters
                            .get(slot)
                            .map(|parameter| parameter.name.as_str())
                    }
                    Some(Detail::Struct(structure)) => {
                        structure.fields.get(slot).map(|field| field.name.as_str())
                    }
                    _ => None,
                };
                if let Some(name) = name {
                    reached.follow_default(declaration, name, DefaultValue::Declared(default));
                }
            }
        }
        reached
    }

    /// Follows one root call in a test body and the nodes it reaches within
    /// the program's per-declaration instance limit (GEN-13).
    fn follow_call(&mut self, call: &Made) {
        self.reset_root();
        self.call(None, call);
        self.drain();
    }

    /// Follows one test-declared default and the nodes it reaches within the
    /// program's per-declaration instance limit (GEN-13).
    fn follow_default(&mut self, declaration: Declared, name: &str, default: DefaultValue<'_>) {
        self.reset_root();
        self.default_node(declaration, name, default);
        self.drain();
    }

    fn reset_root(&mut self) {
        self.root_instances.clear();
        self.root_defaults.clear();
        self.root_generic_defaults.clear();
        self.root_seen.clear();
        self.root_expanded.clear();
        self.root_truncated = false;
    }

    fn is_complete(&self, node: NodeIndex) -> bool {
        self.complete[node.index()]
    }

    /// Queues an incomplete node to have its calls followed in the current
    /// root.
    fn requeue(&mut self, node: NodeIndex) {
        if self.root_seen.insert(node) {
            self.root_expanded.push(node);
            self.pending.push(node);
        }
    }

    fn admit_instance(&mut self, declaration: Declared) -> bool {
        let ok = admit(
            &mut self.root_instances,
            declaration,
            self.walk.program.most_instances(),
        );
        if !ok {
            self.root_truncated = true;
        }
        ok
    }

    fn admit_default(&mut self, site: Location) -> bool {
        let ok = admit(
            &mut self.root_defaults,
            site,
            self.walk.program.most_instances(),
        );
        if !ok {
            self.root_truncated = true;
        }
        ok
    }

    fn admit_generic_default(&mut self, owner: Declared, slot: usize) -> bool {
        let ok = admit(
            &mut self.root_generic_defaults,
            (owner, slot),
            self.walk.program.most_instances(),
        );
        if !ok {
            self.root_truncated = true;
        }
        ok
    }

    /// Expands every node queued from the current root. When no GEN-13 limit
    /// was met, every node expanded in this root is transitively complete.
    fn drain(&mut self) {
        while let Some(from) = self.pending.pop() {
            let calls = Arc::clone(&self.incomplete_calls[&from]);
            for call in calls.iter() {
                self.call(Some(from), call);
            }
        }
        if !self.root_truncated {
            for node in self.root_expanded.drain(..) {
                self.complete[node.index()] = true;
                self.incomplete_calls.remove(&node);
            }
        }
    }

    /// Each cycle that has a default on it, with its declarations.
    fn cycles(&self) -> impl Iterator<Item = (Vec<NodeIndex>, Vec<Declared>)> + '_ {
        let groups = kosaraju_scc(&self.graph);
        cycles_in(&self.graph, groups, |node| node.declaration)
            .filter(|(group, _)| group.iter().any(|&node| self.graph[node].default.is_some()))
    }

    /// The graph node for `default`, declared as `name` on `declaration`, where
    /// its body makes at least one call or construction in the tests' view.
    fn default_node(
        &mut self,
        declaration: Declared,
        name: &str,
        default: DefaultValue<'_>,
    ) -> Option<NodeIndex> {
        let calls = self.walk.calls_of(&default.body().statements);
        if calls.is_empty() {
            return None;
        }
        let key = (default.at, format!("{:?}", default.kind));
        let specialized = matches!(default, DefaultValue::Specialized(_));
        match self.defaults.get(&key).copied() {
            Some(node) => {
                if !self.is_complete(node) && !self.root_seen.contains(&node) {
                    if specialized && !self.admit_default(default.at) {
                        return None;
                    }
                    self.requeue(node);
                }
                Some(node)
            }
            None => {
                // GEN-13: a written default is bounded by source size; only
                // specializations of one default site can grow without end.
                if specialized && !self.admit_default(default.at) {
                    return None;
                }
                let of = Some((default.at, name.to_string()));
                let node = self.add(declaration, of, calls);
                self.defaults.insert(key, node);
                Some(node)
            }
        }
    }

    /// Follows `call`, which `from` makes, or a test's own statements.
    fn call(&mut self, from: Option<NodeIndex>, call: &Made) {
        let program = self.walk.program;
        let callee = match &call.value.kind {
            ExprKind::Call { callee, .. } => callee,
            ExprKind::StaticCallable(callee) => callee.as_ref(),
            ExprKind::Construct { .. } => {
                self.constructor_defaults(from, &call.value);
                return;
            }
            _ => return,
        };
        let Some(declaration) = callee.declaration() else {
            return;
        };
        if let Some((key, instance)) = instance_of(program, &call.value) {
            let node = match self.instances.get(&key).copied() {
                Some(node) => {
                    if self.is_complete(node) || self.root_seen.contains(&node) {
                        Some(node)
                    } else if self.admit_instance(declaration) {
                        self.requeue(node);
                        Some(node)
                    } else {
                        None
                    }
                }
                // GEN-13: what is past one declaration's instance limit for
                // this root is not expanded, without stopping other roots or
                // declarations.
                None if self.admit_instance(declaration) => {
                    let mut calls = self.walk.calls_of(&instance.body().statements);
                    if let Some(lines) = instance.expectations() {
                        calls.extend(self.walk.calls_of(&lines.as_body().statements));
                    }
                    let node = self.add(declaration, None, calls);
                    self.instances.insert(key, node);
                    self.made.push(instance);
                    Some(node)
                }
                None => None,
            };
            if let Some(node) = node {
                self.edge(from, node);
            }
        }
        self.generic_defaults_of(from, callee);
        let unit = &program.modules[declaration.0];
        let Some(Detail::Callable(signature)) = unit.details.get(declaration.1) else {
            return;
        };
        for (slot, parameter) in signature.parameters.iter().enumerate() {
            if parameter.pack.is_some() || call.supplied.contains(&slot) {
                continue;
            }
            let Some(LeftOut::Default(default)) = left_out(program, callee, slot, parameter) else {
                continue;
            };
            if let Some(node) = self.default_node(declaration, &parameter.name, default) {
                self.edge(from, node);
            }
        }
    }

    /// TYPE-5, UNIT-8: the field defaults that constructing `value` leaves
    /// out, including defaults inherited from a parent struct.
    fn constructor_defaults(&mut self, from: Option<NodeIndex>, value: &Expr) {
        let program = self.walk.program;
        for (_, field) in omitted_fields(program, value) {
            let Some(default) = program.declared_field_default(field) else {
                continue;
            };
            let owner = (field.module, field.declaration);
            let Some(Detail::Struct(owning)) = program.modules[owner.0].details.get(owner.1) else {
                continue;
            };
            let Some(owning_field) = owning.fields.get(field.field) else {
                continue;
            };
            if let Some(node) =
                self.default_node(owner, &owning_field.name, DefaultValue::Declared(default))
            {
                self.edge(from, node);
            }
        }
    }

    /// GEN-2d: the generic defaults that `callee` leaves its parameters to are
    /// evaluated by the call that `from` makes.
    fn generic_defaults_of(&mut self, from: Option<NodeIndex>, callee: &Callee) {
        for (taken, slots) in omitted_generics(callee) {
            for &slot in slots {
                let given = format!("{:?}{:?}", taken.generics, taken.type_packs);
                let key = (taken.owner, slot, given);
                let node = match self.generic_defaults.get(&key).copied() {
                    Some(Some(node)) => {
                        if !self.is_complete(node) && !self.root_seen.contains(&node) {
                            if !self.admit_generic_default(taken.owner, slot) {
                                continue;
                            }
                            self.requeue(node);
                        }
                        Some(node)
                    }
                    Some(None) => None,
                    None => match self.generic_default(taken, slot, callee) {
                        GenericDefault::Empty => {
                            self.generic_defaults.insert(key, None);
                            None
                        }
                        GenericDefault::Node(node) => {
                            self.generic_defaults.insert(key, Some(node));
                            Some(node)
                        }
                        GenericDefault::PastLimit => continue,
                    },
                };
                if let Some(node) = node {
                    self.edge(from, node);
                }
            }
        }
    }

    /// The node of the default of the generic parameter at `slot` of what
    /// `taken` applies, read as the call of `callee` in the tests' view takes
    /// it: each application may select another candidate in it (GEN-7).
    fn generic_default(
        &mut self,
        taken: Application<'_>,
        slot: usize,
        callee: &Callee,
    ) -> GenericDefault {
        let program = self.walk.program;
        let owner = taken.owner;
        let packs = if taken.inherited {
            program.operator_default_packs(owner, taken.generics, taken.type_packs)
        } else {
            taken.type_packs.to_vec()
        };
        let given = (taken.generics, packs.as_slice());
        let view = callee.test_candidates();
        let Some(default) = reread_generic_default(program, owner, slot, given, view) else {
            return GenericDefault::Empty;
        };
        let Some(Detail::Callable(signature)) = program.modules[owner.0].details.get(owner.1)
        else {
            return GenericDefault::Empty;
        };
        let of = (default.value.at, signature.generics[slot].name.clone());
        let calls = self.walk.calls_of(&default.into_body().statements);
        if calls.is_empty() {
            return GenericDefault::Empty;
        }
        if !self.admit_generic_default(owner, slot) {
            return GenericDefault::PastLimit;
        }
        GenericDefault::Node(self.add(owner, Some(of), calls))
    }

    /// A new node, whose `calls` are followed in the current root.
    fn add(
        &mut self,
        declaration: Declared,
        default: Option<(Location, String)>,
        calls: Vec<Made>,
    ) -> NodeIndex {
        let node = self.graph.add_node(Evaluated {
            declaration,
            default,
        });
        debug_assert_eq!(node.index(), self.complete.len());
        self.complete.push(false);
        self.incomplete_calls.insert(node, calls.into());
        self.requeue(node);
        node
    }

    fn edge(&mut self, from: Option<NodeIndex>, to: NodeIndex) {
        if let Some(from) = from {
            self.graph.update_edge(from, to, ());
        }
    }

    /// Reports the defaults on a cycle, in the order they are written.
    fn report(&self, tests: &str, diagnostics: &mut Diagnostics) {
        let program = self.walk.program;
        let mut findings = Vec::new();
        for (group, declarations) in self.cycles() {
            for node in group {
                let evaluated = &self.graph[node];
                if let Some((at, name)) = &evaluated.default {
                    let owner = evaluated.declaration;
                    let report = default_cycle(program, owner, name, *at, &declarations);
                    findings.push((owner, report));
                }
            }
        }
        findings.sort_by_key(|(owner, report)| (*owner, report.primary.span.start));
        for (_, report) in findings {
            let told = |earlier: &Diagnostic| {
                earlier.code == Code::Catalogued(codes::DEFAULT_CYCLE)
                    && earlier.primary == report.primary
            };
            if !diagnostics.as_slice().iter().any(told) {
                diagnostics.emit(report.with_note(format!(
                    "with the candidates that the tests of `{tests}` see"
                )));
            }
        }
    }
}

/// UNIT-8, FN-17: along a chain of relays that the tests reach caller first, an
/// instance is walked again only where a summary it reads has grown.
#[test]
fn a_chain_of_relays_in_a_test_is_walked_a_fixed_number_of_times() {
    use std::fmt::Write;

    let walks = |relays: usize| {
        let mut text = String::from(
            "module m\noperator kind<T>(value: T) -> i64\n\
             impl const fn kind<T>(value: T) -> i64 => 0\n",
        );
        for relay in 0..relays {
            let next = relay + 1;
            writeln!(
                text,
                "const fn r{relay}(f: const fn(i64) -> i64) -> i64 => r{next}(f)"
            )
            .unwrap();
        }
        writeln!(
            text,
            "const fn r{relays}(f: const fn(i64) -> i64) -> i64 => f(kind(1))\n\
             test t {{\n    impl const fn kind(value: i64) -> i64 => 1\n    \
             assert r0(fn(x) => kind(x)) == 1\n}}"
        )
        .unwrap();
        let (program, module) = super::callbacks::typed(&text);
        let every = Walk {
            program: &program,
            invoked: None,
        };
        let reached = Reached::of(module, every);
        assert!(reached.made.len() > relays, "{}", reached.made.len());
        let invoked = CallbackUses::of(&program).in_instances(&program, &reached.made);
        invoked.walks
    };
    let (fewer, more) = (walks(8), walks(16));
    assert!(more - fewer <= 2 * 8, "{fewer} and {more} walks");
}

/// UNIT-8, FN-17, TST-1, GEN-13: each test root has its own per-declaration
/// instance allowance, so unrelated test defaults, independent generic calls,
/// or an over-limit root do not suppress a test callback cycle, while a single
/// root past one declaration's instance limit still stops there.
#[test]
fn independent_test_roots_do_not_share_the_instance_limit() {
    use crate::limits::{Limit, Limits};
    use hgl_source::SourceMap;

    let analyse = |text: &str| {
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let mut files: Vec<_> = crate::CORE_FILES
            .iter()
            .map(|&(name, text)| sources.add(name, text).unwrap())
            .collect();
        files.push(sources.add("m.hgl", text).unwrap());
        let program = crate::tests::analyse_files(&sources, &files, &mut diagnostics);
        (program, diagnostics)
    };
    let cycle_count = |program: &Program, limit: u64| {
        let mut tight = program.clone();
        tight.limits = Limits::DEFAULT.with(Limit::Instances, limit);
        let callbacks = CallbackUses::of(&tight);
        let mut found = Diagnostics::new();
        check(&tight, &callbacks, &mut found);
        found
            .as_slice()
            .iter()
            .filter(|d| d.code == Code::Catalogued(codes::DEFAULT_CYCLE))
            .count()
    };

    // Distinct test helpers and independent generic calls do not share an
    // instance budget with an unused struct's field default, in either order.
    for point_first in [true, false] {
        let point = "    struct Point { x: i64 = apply(fn(n) => Point().x) }\n";
        let extras = "    const fn extra1(k: i64 = kind(7)) -> i64 => k\n\
                      \x20   const fn extra2(k: i64 = kind(8)) -> i64 => k\n";
        let (first, second) = if point_first {
            (point, extras)
        } else {
            (extras, point)
        };
        let text = format!(
            "module m\n\
             operator kind<T>(value: T) -> i64\n\
             impl const fn kind<T>(value: T) -> i64 => 0\n\
             const fn apply(f: const fn(i64) -> i64) -> i64 => f(1)\n\
             test t {{\n\
             \x20   impl const fn kind(value: i64) -> i64 => 1\n\
             {first}{second}\
             \x20   assert kind(1) == 1\n\
             \x20   assert kind(\"a\") == 0\n\
             }}\n"
        );
        let (program, diagnostics) = analyse(&text);
        assert!(
            diagnostics
                .as_slice()
                .iter()
                .all(|d| d.code == Code::Catalogued(codes::DEFAULT_CYCLE)),
            "{diagnostics:?}"
        );
        assert_eq!(cycle_count(&program, 1), 1, "point_first={point_first}");
    }

    // One root exceeding a declaration's instance limit stops without
    // suppressing an unrelated default cycle in the same module.
    let runaway = concat!(
        "module m\n",
        "operator kind<T>(value: T) -> i64\n",
        "impl const fn kind<T>(value: T) -> i64 => 0\n",
        "const fn apply(f: const fn(i64) -> i64) -> i64 => f(1)\n",
        "const fn turn<const N: i64>(v: i64) -> i64 =>\n",
        "    if v <= 0 { kind(N) } else { turn<((N + 1) % 3)>(v - 1) }\n",
        "test t {\n",
        "    impl const fn kind(value: i64) -> i64 => 1\n",
        "    struct Point { x: i64 = apply(fn(n) => Point().x) }\n",
        "    assert turn<0>(3) == 1\n",
        "}\n",
    );
    let (program, diagnostics) = analyse(runaway);
    assert!(
        diagnostics
            .as_slice()
            .iter()
            .all(|d| d.code == Code::Catalogued(codes::DEFAULT_CYCLE)),
        "{diagnostics:?}"
    );
    assert_eq!(cycle_count(&program, 2), 1);

    // One root needing two instances of a declaration is followed at limit 2
    // and stops before the second instance at limit 1.
    let two_step = concat!(
        "module m\n",
        "operator kind<const N: i64>(value: i64) -> i64\n",
        "test t {\n",
        "    impl const fn kind<const N: i64>(value: i64) -> i64 => step<((N + 1) % 2)>()\n",
        "    const fn step<const N: i64>(k: i64 = kind<N>(7)) -> i64 => k\n",
        "    assert step<0>() == 0\n",
        "}\n",
    );
    let (program, diagnostics) = analyse(two_step);
    assert!(
        diagnostics
            .as_slice()
            .iter()
            .all(|d| d.code == Code::Catalogued(codes::DEFAULT_CYCLE)),
        "{diagnostics:?}"
    );
    assert_eq!(cycle_count(&program, 1), 0);
    assert_eq!(cycle_count(&program, 2), 1);

    // An earlier root hitting its per-root limit leaves visited nodes
    // incomplete so later roots re-expand them with a fresh budget, across
    // declared defaults, specialized defaults, instances (including ancestors),
    // and generic defaults.
    for first_call in ["ignore(fn() => wrap<0>())", "wrap<0>()"] {
        let poisoned_default = format!(
            "module m\n\
             operator kind<T, const N: i64>(value: T) -> i64\n\
             impl const fn kind<T, const N: i64>(value: T) -> i64 => 0\n\
             const fn ignore(f: const fn() -> i64) -> i64 => 0\n\
             const fn wrap<const N: i64>() -> i64 => kind<i64, N>(7)\n\
             test t {{\n\
             \x20   impl const fn kind<const N: i64>(value: i64) -> i64 => Point().x\n\
             \x20   struct Point {{ x: i64 = wrap<1>() }}\n\
             \x20   assert {first_call} == 0\n\
             }}\n"
        );
        let (program, diagnostics) = analyse(&poisoned_default);
        assert!(
            diagnostics
                .as_slice()
                .iter()
                .all(|d| d.code == Code::Catalogued(codes::DEFAULT_CYCLE)),
            "{first_call}: {diagnostics:?}"
        );
        assert_eq!(cycle_count(&program, 1), 1, "{first_call}");
    }

    // Re-expand cached instance ancestors, specialized parameter defaults, and
    // generic defaults after an earlier root truncated below them.
    for leaf in [
        "const fn leaf<const M: i64>(k: i64 = wrap<M>()) -> i64 => k",
        "const fn leaf<const M: i64, const K: i64 = wrap<M>()>() -> i64 => K",
    ] {
        let poisoned_ancestor = format!(
            "module m\n\
             operator kind<T, const N: i64>(value: T) -> i64\n\
             impl const fn kind<T, const N: i64>(value: T) -> i64 => 0\n\
             const fn wrap<const N: i64>() -> i64 => kind<i64, N>(7)\n\
             test t {{\n\
             \x20   impl const fn kind<const N: i64>(value: i64) -> i64 => bridge()\n\
             \x20   const fn bridge() -> i64 => leaf<1>()\n\
             \x20   {leaf}\n\
             \x20   assert wrap<0>() == 0\n\
             \x20   assert bridge() == 0\n\
             }}\n"
        );
        let (program, diagnostics) = analyse(&poisoned_ancestor);
        assert!(
            diagnostics
                .as_slice()
                .iter()
                .all(|d| d.code == Code::Catalogued(codes::DEFAULT_CYCLE)),
            "{leaf}: {diagnostics:?}"
        );
        assert_eq!(cycle_count(&program, 1), 1, "{leaf}");
    }
}
