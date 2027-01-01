//! The state of one typing read and its undo (layer 7, typing: state).
//!
//! [`Typer`] is the reader the files of `values` extend: each adds an
//! `impl Typer` of its own. This file holds what every one of them
//! shares: the reader's fields, how a reading starts ([`Typer::bare`],
//! [`Typer::from_env`]), the locals it declares, the mark a tentative
//! reading takes and its taking back ([`Typer::mark`],
//! [`Typer::take_back`]), and the allowance of rereads each construct
//! has ([`REREADS`]). The driver that runs typing over a program is
//! `values.rs`, above it.

use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use hgl_diagnostics::{Diagnostic, Diagnostics, Location};

use super::env::Env;
use super::list_extent::ListConstant;
use super::modes::{Modes, Position};
use super::operands::{ReadSources, SourceOperands, SourceUse};
use super::read_flow::Flow;
use super::read_results::{Results, ResultsMark};
use super::read_state::{
    AnonymousFlow, ChildPath, DeferredProof, EntryKey, ImmediateBindings, NullableTies, PairPhases,
    Readings, WrittenStep,
};
#[cfg(debug_assertions)]
use super::requirement_solver::SolverSnapshot;
use super::requirement_solver::{Solver, SolverMark, Tested};
use super::selection::{SelectionMark, Selector};
use super::tables::Tables;
#[cfg(debug_assertions)]
use super::{read_results, selection};
use crate::body::Site as WrittenSite;
use crate::hir::{self, Local, LocalId, ValueCategory};
use crate::pack_types::{MemberFault, PackTypes};
use crate::program::{Declaration, LocalKind, Module, Program};
use crate::program_tables::Selecting;
use crate::types::{Argument, Scalar, Signature, Type};

// Typing only runs on analysed programs. A missing store, owner or site
// for a written construct is a broken builder/reader invariant (#1555).
// A missing operand in recovered source is different: it has a gap term.
#[track_caller]
pub(super) fn required<T>(entry: Option<T>) -> T {
    entry.expect("a typing read must have its written body, owner and site")
}

/// Where the generic calls in one list or set literal are written.
pub(super) struct LiteralCalls {
    /// The body that holds the literal.
    owner: crate::body::OwnerId,
    /// The literal.
    at: Location,
    /// Where each call starts in the file, in order.
    starts: Vec<u32>,
}

impl LiteralCalls {
    /// The literal `node`, with where each generic call in it starts.
    pub(super) fn new(node: &SourceUse, mut starts: Vec<u32>) -> Self {
        starts.sort_unstable();
        Self {
            owner: node.owner,
            at: node.at(),
            starts,
        }
    }

    /// Whether `node` is the literal or is written in it.
    pub(super) fn cover(&self, node: &SourceUse) -> bool {
        let (outer, inner) = (self.at, node.at());
        self.owner == node.owner
            && outer.file == inner.file
            && outer.span.start <= inner.span.start
            && inner.span.end <= outer.span.end
    }

    /// Whether one of the calls is written in the entry at `at`.
    pub(super) fn any_in(&self, at: Location) -> bool {
        let first = self.starts.partition_point(|start| *start < at.span.start);
        (self.starts.get(first)).is_some_and(|start| *start < at.span.end)
    }
}

/// The active order queries and refusal evidence for one typing read.
#[derive(Default)]
pub(in crate::values) struct OrderTests {
    /// The order tests on the current evaluation path.
    pub(super) active: Vec<OrderTest>,
    /// Refusing comparisons, indexed by the two operands’ locations.
    pub(super) refusals: Vec<([Location; 2], OrderRefusal)>,
    /// The operand types whose repeated test counts in a GEN-47 replay.
    pub(super) counted_repeat: Option<[Type; 2]>,
    /// The requirement stack depth at the start of this order query.
    pub(super) requirement_base: usize,
    /// Repeats encountered through candidate requirements, pending replay.
    pub(super) guard_repeats: Vec<([Type; 2], Location, usize)>,
    /// Definite verdicts on paths that a replay can revisit.
    pub(super) requirement_verdicts: Vec<(Vec<(Location, Tested)>, bool)>,
}

impl OrderTests {
    /// Record only requirements evaluated during an order query.
    pub(in crate::values) fn traces_requirements(&self) -> bool {
        !self.active.is_empty()
    }

    /// GEN-47: whether this requirement has reached its order test.
    pub(super) fn testing_order(&self, depth: usize) -> bool {
        self.active
            .iter()
            .any(|test| test.requirement_mark == depth)
    }

    /// GEN-47.1–2: a repeat through order conditions holds. A comparison
    /// guard on the path leaves it out until the GEN-16f counted replay.
    pub(super) fn repeat_refusal(&mut self, repeat: usize) -> Option<Location> {
        let guard = self.active[repeat..].iter().find_map(|test| test.guard)?;
        let test = &self.active[repeat];
        if self.counted_repeat.as_ref() == Some(&test.operands) {
            return None;
        }
        if self.counted_repeat.is_none()
            && !self
                .guard_repeats
                .iter()
                .any(|(seen, _, _)| seen == &test.operands)
        {
            self.guard_repeats.push((
                test.operands.clone(),
                guard,
                test.requirement_mark.saturating_sub(self.requirement_base),
            ));
        }
        Some(guard)
    }

    /// Keep a definite requirement verdict before any enclosing negation.
    pub(in crate::values) fn record_requirement(
        &mut self,
        path: Option<Vec<(Location, Tested)>>,
        verdict: Option<bool>,
    ) {
        if let (Some(path), Some(verdict)) = (path, verdict) {
            self.requirement_verdicts.push((
                path.into_iter().skip(self.requirement_base).collect(),
                verdict,
            ));
        }
    }

    /// The order diagnostic evidence at the start of a tentative reading.
    pub(in crate::values) fn mark(&self) -> usize {
        self.refusals.len()
    }

    /// Remove diagnostic evidence from a reading that was taken back.
    pub(in crate::values) fn restore(&mut self, mark: usize) {
        self.refusals.truncate(mark);
    }
}

/// A comparison whose order is currently being tested.
pub(super) struct OrderTest {
    /// The two plain operand types being tested.
    pub(super) operands: [Type; 2],
    /// The requirement stack depth before entering this test.
    pub(super) requirement_mark: usize,
    /// The ordinary candidate requirement currently being read, if any.
    pub(super) guard: Option<Location>,
}

/// A comparison that refused order, with its condition when written.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct OrderRefusal {
    /// The comparison declaration that refused order.
    pub(super) candidate: Location,
    /// The written order requirement that failed, if present.
    pub(super) condition: Option<Location>,
}

/// The slices at the end of an `if` or a block, or among the entries of a
/// literal, that is read for its type alone: their place, which is not known
/// yet, may give each a size.
pub(super) struct Placeless {
    pub(super) slices: Vec<Location>,
    /// Whether each is a `list<T>` till then. It has no type yet where another
    /// branch has a size, which would be another type (CTRL-10).
    pub(super) typed: bool,
    /// Whether one of them is a slice that a place can give a size.
    pub(super) met: bool,
}

/// Reads one value function.
pub(super) struct Typer<'a> {
    /// The fixed context shared by this read and its helpers.
    pub(super) env: Rc<Env<'a>>,
    /// Typed operands whose written uses survive a trial or settlement.
    pub(super) sources: ReadSources,
    /// What is known at each block tail read in a generic graph, by where the
    /// tail is written ([`Typer::note_tail_facts`]). Like `sources`, it
    /// survives a trial: two readings of a tail keep what both know.
    pub(super) tail_facts: HashMap<Location, Vec<crate::hir::ArgumentFact>>,
    /// The outputs produced by the read and their rollback journal.
    pub(super) results: Results<'a>,
    /// Immediate-call values and observations local to an anonymous body.
    pub(super) anonymous_flow: Option<AnonymousFlow>,
    /// The kind of body and the context of the current read.
    pub(super) modes: Modes,
    /// The locals, facts and control state of the current read.
    pub(super) flow: Flow,
    /// SVC-48: declarations called in this typing owner's written body.
    pub(super) called_channels: OnceCell<HashSet<(usize, usize)>>,
    /// Known immutable graph bindings needed by direct anonymous calls.
    /// Initialized only for a graph that writes such a call.
    pub(super) graph_immediate_values: OnceCell<Option<ImmediateBindings>>,
    /// Candidate lookup and callback phase evidence for the read.
    pub(super) selection: Selector<'a, PairPhases>,
    /// The generic calls of the outermost list or set literal read last, for
    /// the literals nested in it (`Typer::hold_generic_calls`).
    pub(super) literal_calls: Option<LiteralCalls>,
    /// How many more expressions of the construct being read may be
    /// read a second time: see [`REREADS`].
    pub(super) rereads: u32,
    /// How many expressions are being read around what is read now. A
    /// statement read where there is none is read once, and is a
    /// construct of its own ([`Typer::begin_construct`]).
    pub(super) expressing: u32,
    /// Where the construct being read is written, for the report of a
    /// spent allowance.
    pub(super) construct: Location,
    /// How many diagnostics there were where that construct began: what
    /// its own reads reported comes after them.
    pub(super) construct_reported: usize,
    /// True once the construct's allowance has been spent and reported.
    pub(super) spent: bool,
    /// The active requirement tests and their rollback state.
    pub(super) solver: Solver,
    /// GEN-44: active order tests and candidates that failed only that test.
    pub(super) order_tests: OrderTests,
    /// The callee whose `requires` is being judged, and which of its generic
    /// parameters the call leaves to defaults ([`Typer::with_defaulted`]).
    pub(super) defaulted: Option<((usize, usize), Vec<usize>)>,
    /// The conjuncts of a callee's `requires` that name what only an instance
    /// knows, while the others are judged ([`Typer::leaving_to_instance`]).
    pub(super) left_to_instance: Vec<crate::body::Site>,
    /// UNIT-8: generic defaults already being checked against a resolved type.
    pub(super) checking_defaults: Vec<Location>,
    /// The parts being looked for in the types that the `requires` lists, by
    /// the type parameter and where each is written ([`Typer::known_part`]).
    pub(super) proving_parts: Vec<(Type, Location)>,
    /// What was last known of each part of a type parameter, by where its index
    /// or its name is written. A proof takes the answers that are here, so it
    /// asks once for each type ([`Typer::known_part`]).
    pub(super) known_parts: HashMap<Location, Vec<KnownPart>>,
    /// The slices that wait for their place while an operand is read for its
    /// type alone ([`Typer::sliced_operand`]).
    pub(super) placeless: Option<Placeless>,
    /// The requirements found to have no answer for a tie on a nullable
    /// operand (GEN-5, GEN-16).
    pub(super) nullable_ties: NullableTies,
    /// The readings of the construct being read, kept to be used again
    /// where their node is read in the same context (#1039).
    pub(super) readings: Readings<'a>,
    /// The values of the module constants this function's constants
    /// have named (UNIT-13): a constant named twice is read once.
    pub(super) constants: crate::constant::Constants,
    /// EXPR-34: the types that a test of a type compares, by where each is
    /// written, as the last reading of the test resolved them: a
    /// `type(...)` query answered (TYPE-18), and a pack's member that of the
    /// present pass (GEN-17b).
    pub(super) tested_types: HashMap<crate::body::TermKey, Type>,
    /// Log of `type(...)` cache insertions in `constants`, with their previous
    /// value, so speculative rollbacks (`take_back`) restore the cache cleanly.
    pub(super) type_query_locations: Vec<(Location, Option<crate::constant::QueryType>)>,
    /// OPS-2, FN-17: a journal of the checked bodies of direct anonymous
    /// calls, by where each is called, one for each typed reading made
    /// while part checks waited ([`Modes::defer_parts`]); `None` drops
    /// those before it for that call. The call keeps no body of its own,
    /// so a lambda kept against a reflected template finds its body's
    /// callbacks here ([`Typer::check_selected_callback`]). Only added
    /// to, so a reading taken back, as an overload's trial (GEN-5), is
    /// cut from it ([`Typer::take_back`]).
    pub(super) deferred_bodies: Vec<(Location, Option<Vec<hir::Stmt>>)>,
    /// OPS-2, LEX-21: where the operator of each symbol read is written,
    /// by where the whole symbol is: the site a replayed part check
    /// reports at, as its reading reports there. Source structure, so a
    /// reading taken back leaves it as it is.
    pub(super) symbol_tokens: HashMap<Location, Location>,
    /// FN-3, FN-19: where a graph reads a temporal pack, or a local bound to
    /// such a read is declared, before an instance gives the pack's entries:
    /// what is read there is a connection whatever they are. Each reading
    /// of a place says it anew before it is asked for, so one taken back
    /// leaves it as it is ([`Typer::record_pack_connection`]).
    pub(super) pack_connections: HashSet<Location>,
    /// GEN-10b: the symbol whose operand probes or replay own the allowance.
    pub(super) scoped_symbol: Option<Location>,
    /// TYPE-16: the constant each position and property written in a
    /// list's delta comes to, by where it is written; none where two
    /// passes of a loop over a pack give two. A reading taken back leaves
    /// it as it is, for it reads the same constant again.
    pub(super) delta_constants: HashMap<Location, Option<ListConstant>>,
    /// GEN-7, TIME-1: each child read of the generic body that is checked
    /// when it runs, by where it is, with whether `all_valid` of its parent
    /// admits it. An instance reads the operands of a call again with no
    /// guards in place ([`Typer::checked_again`]).
    pub(super) checked_reads: HashMap<Location, bool>,
    /// GEN-7, ERR-12: each read of a held child that a test of the generic
    /// body proves is not null, by where it is, with the type it has there
    /// ([`Typer::proved_again`]).
    pub(super) proved_reads: HashMap<Location, Type>,
    /// GEN-5: the most specific candidates that the last requirement answered
    /// admits, where the reader asks for them: with no one of them selected,
    /// they tell a failed selection from a type with no candidate.
    pub(super) admitted: Option<Vec<(usize, usize)>>,
}

/// The pack arguments available while rereading an instance (FN-19).
#[derive(Clone, Copy)]
pub(super) struct PackInputs<'a> {
    pub(super) values: &'a [hir::PackInput],
    pub(super) types: &'a PackTypes<'a>,
}

/// How many expressions of one construct are read a second time, beside
/// [`REREADS_PER_NODE`] for each node of its syntax: as the type their
/// place turns out to have (EXPR-5), to try them as a candidate's
/// parameter (GEN-5), or to learn what a generic parameter or a
/// sequence's entries are (GEN-2, EXPR-9). An expression read again may
/// hold others that are, so the readings of a construct nested that way
/// grow with each level, and a bound is kept so that the pass ends
/// whatever it is given.
///
/// A construct is a statement read where no expression is being read,
/// which is read once: a statement of a body, of a hook, of a block a
/// statement holds; a node's declaration; a body written as one
/// expression. Each has an allowance of its own, so what one is judged
/// to be does not depend on what is read before it. One that needs more
/// is reported (`reading.limit`), and is never left unjudged.
pub(super) const REREADS: u32 = 10_000;

/// How many more expressions of a construct may be read a second time
/// for each node of its syntax: see [`REREADS`]. A construct that tries
/// each of its operands once as each candidate's parameter needs about
/// that many, so one that is long and not nested is judged whatever its
/// length.
pub(super) const REREADS_PER_NODE: u32 = 16;

impl<'a> Typer<'a> {
    /// GEN-10b, ERR-9: an incomplete search gives no result. Report it
    /// once at the call, replacing any tentative inference diagnostics.
    pub(super) fn with_witness_limit<T>(
        &mut self,
        at: Location,
        read: impl FnOnce(&mut Self) -> T,
    ) -> Option<T> {
        let _call = crate::program::WitnessAllowance::enter(self.env.program);
        let before = self.results.mark();
        let answer = read(self);
        if self.env.program.witness_paths.get() != Some(crate::program::WitnessPaths::PastLimit) {
            return Some(answer);
        }
        self.results.discard_selections(&before);
        if let Some(reports) = self.results.reports() {
            reports.discard_decision(before.reports, at);
        }
        self.results.drop_diagnostics(before.diagnostics);
        self.results.diagnostics.emit(crate::error(
            hgl_diagnostics::Category::Type,
            crate::codes::GENERIC_UNRESOLVED,
            at,
            "too many combinations of types to decide this call; write the type arguments out"
                .to_string(),
            "GEN-10b",
        ));
        None
    }

    /// Report a declaration check and keep it across a deferred-arm read.
    pub(super) fn report_branch_admission(&mut self, report: Diagnostic) {
        if self.modes.admitting_branch() {
            self.results.record_branch_admission(&report);
        }
        self.results.diagnostics.emit(report);
    }

    /// True when the function acknowledges the warning `code` (ERR-10):
    /// "At a named function, `@suppress_warning(\"node.no_activation\")`
    /// acknowledges the dormant-node warning for that declaration."
    pub(super) fn acknowledges(&self, code: &str) -> bool {
        crate::resolve::suppresses_warning(self.env.tree().owner(self.env.read_root().owner), code)
    }

    /// A reader that has declared nothing and checked nothing: for what
    /// is asked of the typed program as a whole, the `requires` of each
    /// instance a call makes ([`super::instance_walk::instances_hold`]).
    pub(super) fn bare(
        program: &'a Program,
        module: &'a Module,
        declaration: &'a Declaration,
        signature: &'a Signature,
        tables: Tables<'a>,
        diagnostics: &'a mut Diagnostics,
    ) -> Typer<'a> {
        Self::from_env(
            Env::new(program, module, declaration, signature, tables),
            tables.selecting,
            diagnostics,
        )
    }

    /// Starts a reading with an explicit environment and no local declarations.
    pub(super) fn from_env(
        env: Env<'a>,
        selecting: &'a RefCell<Vec<Selecting>>,
        diagnostics: &'a mut Diagnostics,
    ) -> Typer<'a> {
        let declaration = env.declaration;
        let rereads = allowance(env.tree().origin(env.read_root()).written_node_count);
        let constants = crate::constant::Constants::default();
        constants.see(env.test_candidates);
        Typer {
            results: Results::new(selecting, diagnostics)
                .with_warning_reads(&env.module.warning_reads),
            env: Rc::new(env),
            sources: ReadSources::default(),
            tail_facts: HashMap::new(),
            anonymous_flow: None,
            called_channels: OnceCell::new(),
            graph_immediate_values: OnceCell::new(),
            deferred_bodies: Vec::new(),
            symbol_tokens: HashMap::new(),
            pack_connections: HashSet::new(),
            scoped_symbol: None,
            delta_constants: HashMap::new(),
            checked_reads: HashMap::new(),
            proved_reads: HashMap::new(),
            admitted: None,
            literal_calls: None,
            rereads,
            expressing: 0,
            construct: declaration.at,
            construct_reported: 0,
            spent: false,
            modes: Modes::default(),
            flow: Flow::default(),
            solver: Solver::default(),
            order_tests: Default::default(),
            defaulted: None,
            left_to_instance: Vec::new(),
            checking_defaults: Vec::new(),
            proving_parts: Vec::new(),
            known_parts: HashMap::new(),
            placeless: None,
            nullable_ties: NullableTies::default(),
            readings: Readings::default(),
            selection: Selector::default(),
            constants,
            type_query_locations: Vec::new(),
            tested_types: HashMap::new(),
        }
    }

    /// A name from an enclosing scope is captured (FN-14).
    pub(super) fn is_capture(&self, local: LocalId) -> bool {
        self.env
            .anonymous
            .as_ref()
            .is_some_and(|scope| local < scope.first_local)
    }

    /// True when `local` is a capability (TIME-8): one the node
    /// injects, other than `out`, which is its result; a parameter of a
    /// capability's type; or a local one of those has been bound to.
    pub(super) fn is_capability(&self, local: LocalId) -> bool {
        self.capability(local).is_some()
    }

    /// The capability `local` is: itself, when the node injects it or it
    /// is a parameter of a capability's type; and for a local one of
    /// those has been bound to, that one.
    pub(super) fn capability(&self, local: LocalId) -> Option<LocalId> {
        if let Some(capability) = self.flow.aliases().get(&local) {
            return Some(*capability);
        }
        let own = (matches!(self.flow.locals()[local].kind, LocalKind::Inject(_))
            && Some(local) != self.flow.out())
            || self
                .env
                .program
                .is_capability_type(&self.flow.locals()[local].ty);
        own.then_some(local)
    }

    /// Report a failed lookup after resolving a pack member's key (GEN-17).
    pub(super) fn pack_member_fault(&mut self, at: Location, fault: &MemberFault) {
        self.results
            .diagnostics
            .emit(Self::pack_member_report(at, fault));
    }

    /// Build the GEN-17 diagnostic for a lookup kept by candidate admission.
    pub(super) fn pack_member_report(at: Location, fault: &MemberFault) -> Diagnostic {
        let (code, message) = match fault {
            MemberFault::Missing { pack, key } => (
                crate::codes::PACK_NAME,
                format!("pack `{pack}` has no member under `{key}`"),
            ),
            MemberFault::KeyKind { key } => (
                crate::codes::TYPE_MISMATCH,
                format!("`{key}` must be a compile-time `str` or `i64` pack key"),
            ),
        };
        crate::error(hgl_diagnostics::Category::Type, code, at, message, "GEN-17")
    }

    /// The current function's result, which is the anonymous function's
    /// while reading its body (FN-7, CTRL-5).
    pub(super) fn result_type(&self) -> Option<&Type> {
        self.env.anonymous.as_ref().map_or_else(
            || self.env.signature.result.as_ref(),
            |scope| scope.result.as_ref(),
        )
    }

    /// Sets the generic value parameters the declaration's `requires`
    /// binds ([`Flow::bound`], GEN-3).
    pub(super) fn bind_generics(
        &mut self,
        bound: Vec<(Location, Argument)>,
        equated: crate::substitution::EqualConstants,
    ) {
        self.flow.bind_generics(bound, equated);
    }

    /// Adds a local. `assigned` says whether it has a value from the
    /// start.
    pub(super) fn declare(
        &mut self,
        name: &str,
        at: Location,
        kind: LocalKind,
        ty: Type,
        assigned: bool,
    ) -> LocalId {
        let local = Local {
            name: name.to_string(),
            at,
            kind,
            ty,
            category: ValueCategory::Value,
            holds: None,
        };
        self.flow.declare(local, assigned)
    }

    /// Installs the lexical scope used for operator selection in an instance.
    /// Contextual operands can read these bindings by name (EXPR-5, GEN-7).
    pub(super) fn use_instance_locals(&mut self, locals: Vec<Local>) {
        self.flow.replace_locals(locals);
        self.index_instance_locals();
    }

    /// Rebuilds lookup tables for the concrete locals of the current graph.
    pub(super) fn index_instance_locals(&mut self) {
        self.flow.index_locals();
    }

    /// What a form this pass does not read assigns is not followed, so
    /// every `var` may have a value after it.
    pub(super) fn forget(&mut self) {
        self.flow.assign_all();
    }

    /// GEN-16i: the owner's evidence before a trial or a cached reading.
    /// A cold test query (TYPE-18) may have no declaration.
    pub(super) fn requirement_use_mark(&self) -> usize {
        self.env.declaration.owner.map_or(0, |owner| {
            self.env
                .program
                .requirement_uses
                .borrow()
                .get(&owner)
                .map_or(0, crate::program_tables::RequirementUses::mark)
        })
    }

    /// TYPE-25.7, FN-19: how many readings of the declaration's deferred
    /// calls are recorded ([`crate::Program::defer_keys`]).
    pub(super) fn deferred_key_mark(&self) -> usize {
        (self.env.declaration.owner).map_or(0, |owner| self.env.program.deferred_key_mark(owner))
    }

    /// What a reading may change, as it stands now: see
    /// [`Typer::take_back`].
    pub(super) fn mark(&self) -> Mark {
        Mark {
            results: self.results.mark(),
            patterns: self.env.program.pattern_mark(),
            requirement_uses: self.requirement_use_mark(),
            deferred_keys: self.deferred_key_mark(),
            reported_parts: self.env.program.reported_parts.borrow().len(),
            flow: self.flow.clone(),
            type_queries: self.type_query_locations.len(),
            deferred_bodies: self.deferred_bodies.len(),
            immediate_calls: self
                .anonymous_flow
                .as_ref()
                .map_or(0, |scope| scope.immediate_calls.len()),
            selection: self.selection.mark(),
            solver: self.solver.mark(),
            order_tests: self.order_tests.mark(),
            #[cfg(debug_assertions)]
            rollback: Box::new(RollbackState::of(self)),
        }
    }

    /// Takes back what has been read since `mark`: what it reported and the
    /// locals it declared. Unless `keep_flow`, also changes to locals already
    /// present, their capability aliases, and assignment/return flow (TIME-8,
    /// CTRL-11, CTRL-5). True when it had reported nothing.
    ///
    /// A block is an expression (CTRL-10), so reading an expression may
    /// declare a local, assign one, or return. An expression read twice,
    /// first to learn something and then where it stands, must leave
    /// one reading's worth of each.
    pub(super) fn take_back(&mut self, mut mark: Mark, keep_flow: bool) -> bool {
        self.selection.restore_unsettled(mark.selection);
        self.order_tests.restore(mark.order_tests);
        self.env.program.restore_patterns(mark.patterns);
        // GEN-16i: only the chosen reading states uses of requirements.
        if let Some(owner) = self.env.declaration.owner {
            self.env
                .program
                .restore_requirement_uses(owner, mark.requirement_uses);
            // TYPE-25.7: as with the keys that a deferred call passes on.
            self.env
                .program
                .restore_deferred_keys(owner, mark.deferred_keys);
        }
        // OPS-2, GEN-7: a part a taken-back reading reported is no
        // report the declaration made.
        self.env
            .program
            .truncate_reported_parts(mark.reported_parts);
        let clean = self.results.take_back(&mark.results);
        self.restore_type_queries(mark.type_queries);
        self.deferred_bodies.truncate(mark.deferred_bodies);
        self.restore_read(&mut mark, keep_flow);
        #[cfg(debug_assertions)]
        mark.rollback.check(self, keep_flow);
        clean
    }

    /// Restore the TYPE-18 query entries that preceded a lexical reread.
    pub(super) fn restore_type_queries(&mut self, saved: usize) {
        while self.type_query_locations.len() > saved {
            if let Some((at, previous)) = self.type_query_locations.pop() {
                match previous {
                    Some(old) => {
                        self.constants.remember_type(at, old);
                    }
                    None => self.constants.remove_type(at),
                }
            }
        }
    }

    /// Restores the surrounding scope after an anonymous function's
    /// body or a tentative read and consumes the saved flow. The current
    /// diagnostics stand.
    pub(super) fn restore_read(&mut self, mark: &mut Mark, keep_flow: bool) {
        if let Some(scope) = self.anonymous_flow.as_mut() {
            scope.immediate_calls.truncate(mark.immediate_calls);
        }
        let local_count = mark.flow.locals().len();
        // TIME-1: a child lifted into a discarded local is dropped with it,
        // and a later read of the child takes a local of its own.
        if let Some(lift) = self
            .anonymous_flow
            .as_mut()
            .and_then(|scope| scope.lift.as_mut())
        {
            lift.reads.retain(|child| child.input < local_count);
        }
        if self.flow.locals().len() > local_count {
            // A later declaration can reuse the number of a discarded local.
            if let Some(known) = self
                .anonymous_flow
                .as_mut()
                .and_then(|scope| scope.immediate_values.as_mut())
            {
                known.retain(|(local, _)| *local < local_count);
            }
            if let Some(known) = self
                .graph_immediate_values
                .get_mut()
                .and_then(Option::as_mut)
            {
                known.retain(|(local, _)| *local < local_count);
            }
        }
        self.flow.restore(std::mem::take(&mut mark.flow), keep_flow);
        self.selection.restore_role(mark.selection, keep_flow);
        self.solver.restore(&mark.solver);
    }

    /// True when one more expression of the construct being read may be
    /// read a second time, which this counts.
    ///
    /// Where the construct's allowance is spent, it is reported once
    /// (`reading.limit`) and this is false. The last of the
    /// allowance is not given, so `rereads` is 0 only once that report
    /// is made: a call a site then leaves unjudged for want of a reading
    /// is in a construct that is rejected (ERR-9).
    ///
    /// A speculating run of [`Typer::flip_check`] re-reads
    /// the same expressions the test read, and spends the construct's
    /// allowance with its own reading: the bound is the construct's, not
    /// the check's, so nothing is reported or marked spent where the run
    /// passes it (GEN-10, GEN-16).
    pub(super) fn may_reread(&mut self) -> bool {
        if self.rereads > 1 {
            self.rereads -= 1;
            return true;
        }
        self.rereads = 0;
        if !self.spent && !self.solver.is_speculating() {
            self.spent = true;
            self.results.diagnostics.emit(
                crate::error(
                    hgl_diagnostics::Category::Type,
                    crate::codes::READING_LIMIT,
                    self.construct,
                    "judging this reads its expressions again more often than this compiler \
                     does for one statement: an expression that takes its type from its place \
                     is tried for each candidate, and these nest"
                        .to_string(),
                    "EXPR-5",
                )
                .with_note("written as smaller statements, each `let` its own, it is judged"),
            );
        }
        false
    }

    /// Starts a construct at `node`, a statement or a node's declaration,
    /// where no expression is being read: it has its own allowance of
    /// rereads ([`REREADS`]). Inside an expression, which may be read
    /// again, `node` is part of the construct around it, and nothing
    /// starts. What is given back is the construct around it, which
    /// [`Typer::end_construct`] takes up again once `node` is read.
    pub(super) fn begin_construct(&mut self, site: WrittenSite) -> Option<Construct> {
        if self.expressing > 0 {
            return None;
        }
        let outer = Construct {
            rereads: self.rereads,
            spent: self.spent,
            at: self.construct,
            reported: self.construct_reported,
        };
        let origin = self.env.tree().origin(site);
        self.rereads = allowance(origin.written_node_count);
        self.spent = false;
        self.construct = Location::new(self.env.file, origin.span);
        self.construct_reported = self.results.diagnostics.len();
        self.readings.clear();
        Some(outer)
    }

    /// Takes up again the construct `outer` that [`Typer::begin_construct`]
    /// gave back: a statement in a block a statement holds, `if c { ... }`,
    /// spends none of the allowance of the one that holds it.
    pub(super) fn end_construct(&mut self, outer: Option<Construct>) {
        if let Some(outer) = outer {
            self.readings.clear();
            self.rereads = outer.rereads;
            self.spent = outer.spent;
            self.construct = outer.at;
            self.construct_reported = outer.reported;
        }
    }

    /// OPS-2: keep `statements`, read at `at`, for the part checks that
    /// wait ([`Modes::defer_parts`]): a direct anonymous call's body, or a
    /// `type(...)` query's operand, which its type replaces (TYPE-18).
    /// Each distinct reading is kept once, as a field loop's for each field
    /// (CTRL-12); a reading with the checks on has made them, so it clears
    /// the earlier ones. A trial's `take_back` drops what it kept.
    pub(super) fn keep_deferred_body(&mut self, at: Location, statements: &[hir::Stmt]) {
        if !self.modes.defer_parts() {
            self.deferred_bodies.push((at, None));
        } else if !self
            .deferred_bodies(at)
            .iter()
            .any(|kept| kept.as_slice() == statements)
        {
            self.deferred_bodies.push((at, Some(statements.to_vec())));
        }
    }

    /// The bodies kept for the direct anonymous call at `at` since its
    /// journal was last cleared ([`Typer::deferred_bodies`]).
    pub(super) fn deferred_bodies(&self, at: Location) -> Vec<Vec<hir::Stmt>> {
        let mut bodies = Vec::new();
        for (call, body) in &self.deferred_bodies {
            if *call == at {
                match body {
                    Some(body) => bodies.push(body.clone()),
                    None => bodies.clear(),
                }
            }
        }
        bodies
    }
}

/// GEN-1: a written argument needs a type unless it takes a whole result.
pub(super) fn absent_type_argument(at: Location) -> hgl_diagnostics::Diagnostic {
    crate::error(
        hgl_diagnostics::Category::Type,
        crate::codes::TYPE_MISMATCH,
        at,
        "this requires a type, but its generic parameter has no result".to_string(),
        "GEN-1",
    )
}

/// A construct's allowance of rereads as it stands: see
/// [`Typer::begin_construct`].
pub(super) struct Construct {
    /// How many more expressions of it may be read a second time.
    rereads: u32,
    /// True once its allowance has been spent and reported.
    spent: bool,
    /// Where it is written.
    at: Location,
    /// How many diagnostics there were where it began.
    reported: usize,
}

/// The rereads a construct written at `node` may make: see [`REREADS`].
pub(super) fn allowance(nodes: u32) -> u32 {
    REREADS.saturating_add(nodes.saturating_mul(REREADS_PER_NODE))
}

/// `bool`.
pub(super) const BOOL: Type = Type::Scalar(Scalar::Bool);

/// What a finished call selected, looked up once for the checks
/// `finished_call` runs ([`Callee::declaration`]).
pub(super) struct Selected<'e> {
    /// The position of the function's or the candidate's module in
    /// `Program::modules`.
    pub(super) module: usize,
    /// Its position in that module's `declarations`.
    pub(super) declaration: usize,
    /// What each of its generic parameters stands for at the call.
    pub(super) generics: &'e [crate::types::Argument],
    /// Its signature; `None` where what was read of it is none.
    pub(super) signature: Option<&'e Signature>,
    /// The call's arguments, each with the parameter it is given to.
    pub(super) arguments: &'e [hir::Argument],
}

/// What a reading may change, at one moment: see [`Typer::take_back`].
pub(super) struct Mark {
    /// The reading's result and diagnostic checkpoint.
    pub(super) results: ResultsMark,
    /// GEN-16i: the insertion checkpoint for this declaration.
    requirement_uses: usize,
    /// TYPE-25.7: how many readings of deferred calls this declaration has.
    deferred_keys: usize,
    /// Deferred module patterns before the reading (FMT-3).
    pub(super) patterns: usize,
    /// How many parts the declaration's readings have reported
    /// ([`Program::reported_parts`]).
    pub(super) reported_parts: usize,
    /// The flow state when the reading started.
    pub(super) flow: Flow,
    /// How many `type(...)` cache insertions have been logged.
    pub(super) type_queries: usize,
    /// How long the journal of deferred direct-call bodies was.
    pub(super) deferred_bodies: usize,
    /// Number of direct-call bodies kept by the enclosing immediate read.
    pub(super) immediate_calls: usize,
    /// Selection observations that a tentative read can change.
    pub(super) selection: SelectionMark,
    /// Requirement observations that a tentative read can change.
    pub(super) solver: SolverMark,
    /// Order refusal evidence available before a tentative read.
    order_tests: usize,
    /// All other non-cache state, retained only where debug assertions run.
    #[cfg(debug_assertions)]
    rollback: Box<RollbackState>,
}

/// What [`Typer::known_part`] answered for a part of a type parameter.
pub(super) struct KnownPart {
    /// The type that has the part: the parameter, or a wrapper of it.
    pub(super) base: Type,
    /// The type of the index, or the `str` that a member's name is.
    pub(super) key: Type,
    /// The type that the place expects, which a candidate is asked for (GEN-5).
    pub(super) expected: Option<Type>,
    /// Whether the part is assigned (GEN-20a).
    pub(super) writing: bool,
    /// The type of the part, `None` where nothing states it.
    pub(super) known: Option<Type>,
    /// The types that only read it, for which nothing states it (GEN-20b).
    pub(super) read_only: Vec<ReadOnlyType>,
}

/// A type listed for a type parameter whose part is read and not assigned
/// (GEN-20b).
#[derive(Clone, PartialEq)]
pub(super) struct ReadOnlyType {
    pub(super) ty: Type,
    /// What the parameters that `ty` was found through have to be for it: the
    /// `bytes` of `T in {U, V} && U == bytes` is one of T where U is `bytes`.
    /// Empty where nothing is told of them, which leaves more.
    pub(super) given: Vec<(Location, Argument)>,
}

impl ReadOnlyType {
    /// One of more types than are listed. What it is is not known, so nothing
    /// rules it out.
    pub(super) fn unlisted() -> Self {
        Self {
            ty: Type::Unknown,
            given: Vec::new(),
        }
    }

    pub(super) fn is_unlisted(&self) -> bool {
        self.ty == Type::Unknown
    }

    /// Whether it is left wherever `other` is.
    fn stands_for(&self, other: &Self) -> bool {
        self.ty == other.ty && (self.given.is_empty() || self.given == other.given)
    }

    pub(super) fn is_among(&self, listed: &[Self]) -> bool {
        listed.iter().any(|kept| kept.stands_for(self))
    }

    /// Lists each type of `listed` once, whatever it was found through. More
    /// than `most` of them are the one that is not listed.
    pub(super) fn each_type_once(listed: Vec<Self>, most: usize) -> Vec<Self> {
        let mut once: Vec<Self> = Vec::new();
        for mut found in listed {
            found.given.clear();
            if !found.is_among(&once) {
                once.push(found);
            }
        }
        if once.len() > most {
            vec![Self::unlisted()]
        } else {
            once
        }
    }
}

/// Every non-cache field whose value a taken-back reading must leave alone,
/// apart from the flow deliberately retained by `keep_flow`. Caches and the
/// re-read budget intentionally survive speculative readings.
#[cfg(debug_assertions)]
struct RollbackState {
    env: usize,
    anonymous_immediate_values: Option<ImmediateBindings>,
    anonymous_immediate_calls: Option<Vec<(Location, usize)>>,
    modes: Modes,
    flow: Flow,
    solver: SolverSnapshot,
    selection: selection::SelectionSnapshot<PairPhases>,
    results: read_results::ResultsState,
}

#[cfg(debug_assertions)]
impl RollbackState {
    fn of(typer: &Typer<'_>) -> Self {
        Self {
            env: Rc::as_ptr(&typer.env) as usize,
            anonymous_immediate_values: typer
                .anonymous_flow
                .as_ref()
                .and_then(|scope| scope.immediate_values.clone()),
            anonymous_immediate_calls: typer.anonymous_flow.as_ref().map(|scope| {
                scope
                    .immediate_calls
                    .iter()
                    .map(|(at, call)| (*at, std::rc::Rc::as_ptr(call) as usize))
                    .collect()
            }),
            modes: typer.modes.clone(),
            flow: typer.flow.clone(),
            solver: typer.solver.snapshot(),
            selection: typer.selection.snapshot(),
            results: typer.results.snapshot(),
        }
    }

    fn check(mut self, typer: &Typer<'_>, keep_flow: bool) {
        let mut current = Self::of(typer);
        let mut changed = Vec::new();
        // HGL type equality is not reflexive for unevaluated constants. Where
        // equality fails, compare representations to separate that from a leak.
        macro_rules! unchanged {
            ($($field:ident),* $(,)?) => {
                $(
                    if self.$field != current.$field
                        && format!("{:?}", self.$field) != format!("{:?}", current.$field)
                    {
                        changed.push(stringify!($field));
                    }
                )*
            };
        }
        if keep_flow {
            current.selection.keep_role_evidence(&self.selection);
        }
        unchanged!(
            env,
            anonymous_immediate_values,
            anonymous_immediate_calls,
            modes,
            solver,
            selection,
        );
        self.flow.check(&mut current.flow, keep_flow, &mut changed);
        self.results.check(&current.results, &mut changed);
        assert!(
            changed.is_empty(),
            "a taken-back reading changed non-cache state at {:?}: {changed:?}",
            typer.env.declaration.at,
        );
    }
}

/// What the `.value` of a capture is (ERR-7).
#[derive(Debug, Clone, PartialEq)]
pub(super) enum CapturedOutput {
    /// The call it covers has no output: there is no `.value`.
    None,
    /// The call's own output, of this type.
    Of(Type),
}

/// What a test has proved of a binding where the pass is reading.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Fact {
    /// It is not null (ERR-12).
    Present(LocalId),
    /// It is valid: a temporal input whose payload may be read
    /// (TIME-4).
    Valid(LocalId),
    /// It is a success: a result whose `.value` may be read (ERR-3).
    Success(LocalId),
    /// It is a failure: a result whose `.error` may be read (ERR-3).
    Failure(LocalId),
    /// It is an S, or of a struct that inherits from it: `shape is Round`
    /// (EXPR-34). The last one of a binding is the closest: a test proves a
    /// struct only where that inherits from the one proved before.
    Struct(LocalId, Type),
    /// Every child of this type with children is valid, one level deep:
    /// `all_valid(parts)`, which "admits every child" (TIME-1).
    AllValid(ChildPath),
    /// This child of a type with children is valid: `valid(parts[1])`,
    /// which admits "that one" (TIME-1).
    ChildValid(ChildPath),
    /// TIME-1, ERR-14: each branch admits this child, but a parent's
    /// `all_valid` on one branch leaves its presence unproved.
    ChildAdmitted(ChildPath),
    /// A guard selects an entry, but its key needs the instance (GEN-7).
    DeferredPackGuard { pack: LocalId, all_valid: bool },
    /// A guard names a child of this entry before its shape is fitted, by
    /// the written `path` from it. The instance still checks the child's own
    /// admission (TIME-4, GEN-7). `key` is `None` where only the instance
    /// says which entry it is, as in a slice of the pack (FN-19d).
    DeferredChildGuard {
        pack: LocalId,
        /// Only the instance can identify the entry when this is None.
        key: Option<EntryKey>,
        path: Vec<WrittenStep>,
        proof: DeferredProof,
    },
}

/// Owns the mutable reader until the saved position has been restored.
struct PositionGuard<'read, 'a, T> {
    typer: &'read mut Typer<'a>,
    field: Position<T>,
    saved: T,
}

impl<T> Drop for PositionGuard<'_, '_, T> {
    fn drop(&mut self) {
        self.field.swap(&mut self.typer.modes, &mut self.saved);
    }
}

impl Typer<'_> {
    /// Reads with one temporary position. The guard restores the previous
    /// position when it leaves scope, including during unwinding.
    #[inline]
    pub(super) fn with_position<T, R>(
        &mut self,
        field: Position<T>,
        mut position: T,
        read: impl FnOnce(&mut Self) -> R,
    ) -> R {
        field.swap(&mut self.modes, &mut position);
        let guard = PositionGuard {
            typer: self,
            field,
            saved: position,
        };
        // Reborrow the reader for the call so the guard still owns it on exit.
        read(&mut *guard.typer)
    }

    /// Reads a cold operand outside any hook or initializer (TYPE-18).
    pub(super) fn in_type_query<R>(&mut self, read: impl FnOnce(&mut Self) -> R) -> R {
        let payload = self.modes.hook().is_some() || self.modes.query_payload();
        self.with_position(Modes::QUERY_PAYLOAD, payload, |typer| {
            typer.with_position(Modes::TYPE_QUERY, true, |typer| {
                typer.with_position(Modes::HOOK, None, |typer| {
                    typer.with_position(Modes::INITIALIZER, None, read)
                })
            })
        })
    }
}
