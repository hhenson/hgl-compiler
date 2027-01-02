//! The analysed program: what the analyser gives the stages after it.
//!
//! These are plain records. The analyser fills them in; nothing here
//! checks a rule.

use std::cell::Ref;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use hgl_diagnostics::Location;
use hgl_source::{FileId, Span};

use crate::apart::Table;
use crate::body::{OwnerId, Site, TermKey, Use, walk};
use crate::hir::{Answer, Body, DefaultExpr, Expectations, Run};
use crate::instance_set::InstanceSet;
use crate::limits::{Limit, Limits, Tuning};
use crate::program_tables::{InstanceSlot, RouteKey, SelectedDemand, StoreRoute};
use crate::types::{
    Argument, CallArguments, ConstantValue, DeltaInput, Detail, GenericKind, InstantiationCheck,
    InstantiationRequest, KeyTypeInput, NamedKind, Type, WrittenType,
};
use crate::{BUFFER_POOL, MAKE_BUFFER_POOL, RUN_CONFIG};

pub use crate::capability::Injectable;

/// FMT-3, CTRL-16: unrolling can give a single pattern term several
/// calls with different selected arguments. HIR keeps their locations.
pub type PatternKey = (TermKey, Box<[Location]>);

/// FMT-3: the original checking context of a module pattern.
#[derive(Clone, Debug)]
pub struct PendingPattern {
    /// Whether the call builds a graph.
    pub graph: bool,
    /// Whether the operands are read as value code.
    pub value_code: bool,
    /// The fitted arguments in binding order.
    pub sites: Box<[Option<Site>]>,
}

/// A part reported as having no one `==`, by declaration and comparison
/// site ([`Program::reported_parts`]).
pub type ReportedPart = (OwnerId, Location, Type);

/// The parts reported as having no one `==`, in the order reported
/// ([`Program::reported_parts`]): a log, so that a reading taken back
/// drops the suffix it added, and an index by declaration and comparison
/// site, so that asking whether a part was reported looks at the parts of
/// that site alone, not at every part reported before it.
#[derive(Debug, Clone, Default)]
pub struct ReportedParts {
    /// Each part reported, once, in order.
    log: Vec<ReportedPart>,
    /// The part types of `log` for each declaration and site.
    by_site: HashMap<(OwnerId, Location), Vec<Type>>,
}

impl ReportedParts {
    /// How many parts are recorded: the position a reading's mark keeps.
    #[expect(clippy::len_without_is_empty, reason = "a mark, not a size")]
    pub fn len(&self) -> usize {
        self.log.len()
    }

    /// True where `part` was reported at its declaration's site.
    pub fn contains(&self, (owner, at, ty): &ReportedPart) -> bool {
        self.by_site
            .get(&(*owner, *at))
            .is_some_and(|types| types.contains(ty))
    }

    /// Records `part`, unless it is recorded.
    pub(crate) fn record(&mut self, part: ReportedPart) {
        if self.contains(&part) {
            return;
        }
        let (owner, at, ty) = part.clone();
        self.by_site.entry((owner, at)).or_default().push(ty);
        self.log.push(part);
    }

    /// The parts recorded after the first `mark`.
    pub fn since(&self, mark: usize) -> Vec<ReportedPart> {
        self.log[mark..].to_vec()
    }

    /// Drops the parts recorded after the first `mark`, from the index
    /// too: each is the last of its site's types, as they were added in
    /// the order of the log.
    pub(crate) fn truncate(&mut self, mark: usize) {
        while self.log.len() > mark {
            let Some((owner, at, _)) = self.log.pop() else {
                break;
            };
            if let Some(types) = self.by_site.get_mut(&(owner, at)) {
                types.pop();
                if types.is_empty() {
                    self.by_site.remove(&(owner, at));
                }
            }
        }
    }
}

#[cfg(any(test, feature = "test_hooks"))]
thread_local! {
    /// Lower [`Limit::WitnessPaths`] for a single test thread.
    pub static TEST_WITNESS_LIMIT: std::cell::Cell<u64> = const { std::cell::Cell::new(u64::MAX) };
}

/// GEN-10b: what is left of the witness paths that one call may try.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WitnessPaths {
    /// This many more may start. At zero the allowance is used exactly.
    Left(u64),
    /// A path beyond the allowance was refused.
    PastLimit,
}

/// Nested calls have their own allowance. Restore the enclosing search
/// even when a tentative read exits early.
pub struct WitnessAllowance<'a> {
    program: &'a Program,
    outer: Option<WitnessPaths>,
}

impl<'a> WitnessAllowance<'a> {
    /// Give a call or an observational probe a separate bounded search.
    /// Its limit does not depend on the number of declarations instantiated
    /// (GEN-13), and all GEN-10b witness groups share it.
    pub fn enter(program: &'a Program) -> Self {
        let limit = program.limits.value(Limit::WitnessPaths);
        #[cfg(any(test, feature = "test_hooks"))]
        let limit = limit.min(TEST_WITNESS_LIMIT.get());
        // None means outside a call.
        let allowed = WitnessPaths::Left(limit);
        let outer = program.witness_paths.replace(Some(allowed));
        Self { program, outer }
    }
}

impl Drop for WitnessAllowance<'_> {
    fn drop(&mut self) {
        self.program.witness_paths.set(self.outer);
    }
}

impl Program {
    /// GEN-13: the most instances of one generic declaration that one call is
    /// followed to in this program ([`crate::INSTANCES`]).
    pub fn most_instances(&self) -> usize {
        self.limits.of(Limit::Instances)
    }

    /// GEN-7b, condition 2, GEN-7c, condition 2: reads `side` in place of the
    /// `requires` of its owner, or the whole `requires` again for `None`. The
    /// caller puts that back when the side has been judged.
    pub fn assume_side(&self, side: Option<crate::program_tables::SourceUse>) {
        self.requirement_side.replace(side);
    }

    /// The side by which the body of `owner` is judged, where one is
    /// ([`Program::assume_side`]).
    pub fn assumed_side(
        &self,
        owner: crate::body::OwnerId,
    ) -> Option<crate::program_tables::SourceUse> {
        let side = self.requirement_side.borrow();
        side.as_ref().filter(|side| side.owner == owner).cloned()
    }

    /// GEN-10: has the entries of `given` there while a requirement of them is
    /// read, each by its pack and its key. Gives what
    /// [`Self::take_entries_back`] takes.
    pub fn give_entries(&self, given: Vec<(Location, crate::types::ConstantValue)>) -> usize {
        let mut entries = self.given_entries.borrow_mut();
        let outer = entries.len();
        entries.extend(given);
        outer
    }

    /// Takes back what [`Self::give_entries`] gave.
    pub fn take_entries_back(&self, outer: usize) {
        self.given_entries.borrow_mut().truncate(outer);
    }

    /// GEN-17: whether the operator being read is given the entry of `pack` at
    /// `key` ([`Program::given_entries`]).
    pub fn gives_entry(&self, pack: Location, key: &crate::types::ConstantValue) -> bool {
        let given = self.given_entries.borrow();
        (given.iter()).any(|(of, at)| *of == pack && at.same(key) == Some(true))
    }

    /// Reserve one GEN-10b path before constructing its trial.
    pub fn start_witness_path(&self) -> bool {
        let now = self.witness_paths.get().expect("a scoped witness search");
        let next = match now {
            WitnessPaths::Left(left) => left.checked_sub(1).map(WitnessPaths::Left),
            WitnessPaths::PastLimit => None,
        };
        self.witness_paths
            .set(Some(next.unwrap_or(WitnessPaths::PastLimit)));
        next.is_some()
    }
}

/// GEN-39c, GEN-40: the implementation selected for a concrete struct or a
/// mesh's key. The public declaration itself denotes its default block.
#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "test_hooks"), derive(PartialEq))]
pub struct DispatchTarget {
    /// Module and declaration of the implementation.
    pub declaration: (usize, usize),
    /// Bindings of the implementation, including those from the selector.
    pub generics: Vec<Argument>,
    /// GEN-10: each pack's actual entries, keyed by generic slot.
    pub type_packs: Vec<crate::hir::TypePackArgument>,
    /// GEN-16: what answers each requirement that a candidate states. Empty
    /// for the dispatch itself: its call has the answers of the block.
    pub requirements: Vec<crate::hir::Answer>,
}

/// GEN-39c,e, GEN-40: count full equality checks for one dispatch type.
/// Each invocation names its own thread-local counter and all its fields.
#[cfg(feature = "test_hooks")]
#[macro_export]
macro_rules! count_dispatch_comparisons {
    ($ty:ident, $counter:ident, $($field:ident),+ $(,)?) => {
        std::thread_local! {
            static $counter: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        }

        impl $ty {
            /// Take the number of full comparisons on this test thread.
            pub fn take_comparisons() -> usize {
                $counter.replace(0)
            }
        }

        impl PartialEq for $ty {
            fn eq(&self, other: &Self) -> bool {
                $counter.set($counter.get() + 1);
                // Destructuring without `..` makes a new field a compile error
                // until the comparison includes it. Both tuples borrow the fields.
                let Self { $($field),+ } = self;
                ($($field,)+) == ($(&other.$field,)+)
            }
        }
    };
}

#[cfg(feature = "test_hooks")]
count_dispatch_comparisons!(
    DispatchTarget,
    TARGET_COMPARISONS,
    declaration,
    generics,
    type_packs,
    requirements,
);

/// GEN-39c/d, GEN-40: one choice table per program and application of a
/// dispatch or a mesh. A struct takes its entry in `choices`, and anything
/// else takes `default`.
#[derive(Debug, Clone)]
pub struct DispatchTable {
    /// The application or tested module and, for a test, its position.
    pub program: (usize, Option<usize>),
    /// The public declaration and the generic arguments of this call.
    pub dispatch: DispatchTarget,
    /// Concrete descendants and their unique implementations.
    pub choices: Vec<(Type, DispatchTarget)>,
    /// GEN-39c,e, GEN-40: implementation slots for choices in order,
    /// followed by the default slot when present. Filled after GEN-16.
    pub slots: Vec<usize>,
    /// The block for an unknown struct, if one is declared. Where a mesh's
    /// key chooses nothing by its type, `choices` is empty and this is the
    /// one implementation of every key: a candidate or the block (GEN-40).
    pub default: Option<DispatchTarget>,
    /// GEN-39g.4: calls on rounds need a switch even for a concrete selector.
    /// A single expression can be on a round in just one caller specialization.
    pub rounds: Vec<(crate::InstanceKey, Location)>,
    /// GEN-39g.2: such a call in a function given to another graph, with the
    /// instance of that graph, which is where the call is wired.
    pub given: Vec<(crate::InstanceKey, Location)>,
    /// GEN-39g.6: calls that lead into a round from outside it, by caller
    /// instance. A run's own call has none.
    pub entries: Vec<(Option<crate::InstanceKey>, Location)>,
}

impl DispatchTable {
    /// GEN-39c,e, GEN-40: number canonical instances once per table.
    /// Bindings, type packs and requirement answers all contribute.
    pub fn index_implementations(&mut self, program: &Program) {
        let mut numbers = HashMap::new();
        let chosen = self.choices.iter().map(|(_, target)| target);
        self.slots = chosen
            .chain(&self.default)
            .map(|target| {
                let key = program.instance_key(
                    target.declaration,
                    &target.generics,
                    &target.requirements,
                    crate::instance_set::InstanceInputs {
                        type_packs: &target.type_packs,
                        ..Default::default()
                    },
                );
                let next = numbers.len();
                *numbers.entry(key).or_insert(next)
            })
            .collect();
    }

    /// Each implementation once in first-use order, including the block.
    pub fn implementations(&self) -> Vec<&DispatchTarget> {
        let mut found = Vec::new();
        let chosen = self.choices.iter().map(|(_, target)| target);
        for (target, &slot) in chosen.chain(&self.default).zip(&self.slots) {
            if slot == found.len() {
                found.push(target);
            }
        }
        found
    }

    /// GEN-39f: the block may already serve a known struct.
    pub fn default_slot(&self) -> Option<usize> {
        self.slots.get(self.choices.len()).copied()
    }
}

/// The types that calls give type parameters of their callees: by the call,
/// each parameter and its type (TYPE-25.7).
pub type KeyArguments = HashMap<Location, Vec<(Location, Type)>>;

/// What each reading of a call says of the type parameters of its callee, in
/// the order read ([`Program::defer_keys`]).
pub type KeyReadings = Vec<(Location, Vec<(Location, Type)>)>;

type KeyOrders = HashMap<(String, String), Vec<usize>>;

/// Every module found in the files analysed, in order of module path.
#[derive(Debug, Clone, Default)]
pub struct Program {
    /// The limits of the analysis, set when the program is made.
    pub limits: Limits,
    /// What tunes the analysis, set when the program is made.
    pub tuning: Tuning,
    /// How to undo what a reading made apart writes ([`Program::read_apart`]).
    pub(crate) journal: crate::apart::Journal,
    /// GEN-39c/d, GEN-40: choices reached from application, test and adaptor roots.
    pub dispatch_tables: Vec<DispatchTable>,
    /// GEN-10b: counter of the current call's witness searches, read as
    /// [`Program::witness_paths`] says.
    /// Type-only callback probes also read the program by shared reference.
    pub witness_paths: std::cell::Cell<Option<WitnessPaths>>,
    /// A declaration contains an overload-dependent static type query (TYPE-18).
    pub has_dependent_type_queries: bool,
    /// Generic bodies whose fit accepted an unresolved TYPE-18 identity.
    pub deferred_type_fits: HashSet<(usize, usize)>,
    /// Graphs that select a named pair with a value callback still unbound (FN-4/17).
    pub callback_phase_bodies: HashSet<(usize, usize)>,
    /// Sources of deferred expressions in each lexical graph (GEN-7).
    pub graph_sources: HashMap<OwnerId, crate::program_tables::ReadSources>,
    /// TYPE-18: sources of deferred constants and the queries they contain.
    pub(crate) query_sources: Table<HashMap<Location, Site>>,
    /// GEN-2d.8: what the default of a struct's generic parameter comes to where
    /// the struct is named bare, with the other arguments in it and the struct's
    /// owner, by where the parameter is declared
    /// ([`Program::keep_bare_default`]).
    pub(crate) bare_defaults: Table<HashMap<Location, (OwnerId, ConstantValue)>>,
    /// Graphs with local list extents whose category needs concrete inputs (TYPE-10).
    pub deferred_list_sizes: HashSet<(usize, usize)>,
    /// Ordinary loops whose ordered struct fields are known only in the instance (CTRL-12).
    pub generic_field_loops: HashSet<(usize, usize)>,
    /// Checked TYPE-18 identities needed by reached struct applications.
    pub layout_queries: crate::program_tables::LayoutQueries,
    /// Storage dependencies after declared struct fields resolve (TYPE-18).
    /// Later passes fill bodies, leaving this immutable summary reusable.
    pub type_value_storage: crate::program_tables::Summary<crate::program_tables::TypeStorage>,
    /// TYPE-25.6: member indices resolved by the analyser for a concrete
    /// struct application and selector. Shared across speculative reads.
    pub(crate) key_orders: std::cell::RefCell<KeyOrders>,
    /// How two constants are compared, and what was selected for it (OPS-12).
    pub comparisons: crate::program_tables::ConstantComparisons,
    /// Float-containment summary for structs after fields resolve (TYPE-1).
    pub float_key_storage: crate::program_tables::Summary<crate::program_tables::FloatStorage>,
    /// UNIT-13, GEN-13: the fields and materialization step cost of each struct
    /// constant that a declaration names where only a generic argument tells
    /// that a struct stands there: the `C` of `W<T, C>`. An instance gives the
    /// type its fields within the per-argument materialization bound. `None`
    /// before the members of each struct are known, and in a program with no
    /// struct that can take such a constant.
    pub struct_constants: Option<HashMap<(usize, usize), (crate::types::ConstantValue, usize)>>,
    /// UNIT-13: the constants that are or hold a struct and whose fields the
    /// analyser has read, by module and declaration, with each constant's
    /// materialization step cost. No type that it gives a target holds one of
    /// these by its name when the argument fits within the materialization
    /// bound; any other name is kept because its fields are not all known or
    /// expanding the whole argument would exceed the bound. Empty until the
    /// bodies are typed, and in a program with no struct that can take such a
    /// constant.
    pub read_struct_constants: HashMap<(usize, usize), usize>,
    /// UNIT-13: the value of each module constant that only its typed
    /// expression tells, by module and declaration. It is known before any
    /// type is read, so every reader has the one value.
    pub constant_values: HashMap<(usize, usize), crate::types::ConstantValue>,
    /// Fields rejected by the declaration recursion check (TYPE-6), keyed
    /// by the struct that has the field and the field's declaration site.
    pub rejected_recursive_fields: HashSet<((usize, usize), Location)>,
    /// Unannotated `{...}` / `{k: v}` expressions in generic bodies whose
    /// key/element depends on generic parameters or packs (TYPE-1).
    pub(crate) inferred_key_exprs: HashMap<(usize, usize), Vec<TermKey>>,
    /// The modules. A module's position here is how other records refer
    /// to it ([`Import::module`], [`OperatorRef::module`]).
    pub modules: Vec<Module>,
    /// Assembled module of each body-store file header, absent for skipped files (UNIT-1).
    pub module_by_header: Vec<Option<usize>>,
    /// Source text and line tables of every analysed file, keyed by [`FileId`].
    pub(crate) sources: BTreeMap<FileId, Arc<hgl_source::SourceFile>>,
    /// Ordinary const slots observed by compile-time checks, by declaration.
    pub const_demands: crate::program_tables::Demands,
    /// Store keys that read a const binding changed in a recursive call:
    /// at an operation, and as an argument that hands a key to a helper
    /// with the store (TIME-12). The run decides them.
    pub(crate) runtime_store_keys: HashSet<TermKey>,
    /// Owners holding any key in [`Program::runtime_store_keys`], indexed by
    /// file and sorted by span with prefix-max ends for O(log K) HIR lookups.
    pub(crate) runtime_store_key_owners:
        std::sync::OnceLock<HashMap<FileId, Vec<crate::lookup::OwnerSpan>>>,
    /// The `const` slots of a cycle whose store key can differ between its
    /// calls (TIME-12).
    pub changing_store_slots: crate::program_tables::ChangingSlots,
    /// Store-key demands proved for one concrete type/pack call route.
    pub selected_store_routes: crate::program_tables::StoreRoutes,
    /// The fixed store inputs of the callable instance currently checked.
    pub store_input_contexts: std::cell::RefCell<Vec<crate::program_tables::StoreInputContext>>,
    /// Bodies that read a generic value to fix a run-store key.
    pub generic_store_bodies: HashSet<(usize, usize)>,
    /// Bodies that use a fixed run-store key with a payload of a generic
    /// type: each instance gives the type to compare (TIME-12).
    pub generic_payload_bodies: HashSet<(usize, usize)>,
    /// Lexical lookup ranges reused across concrete checks of one body.
    pub instance_sites: Vec<crate::program_tables::InstanceSites>,
    /// Concrete selected calls already examined for an ordinary const slot.
    pub selected_const_demands: crate::program_tables::SelectedDemands,
    /// FMT-3: append in reading order so a trial can discard its own suffix.
    pub(crate) unplanned_module_patterns: std::cell::RefCell<Vec<(PatternKey, PendingPattern)>>,
    /// Source diagnostics for a branch selected only by a pack key (CTRL-16).
    pub(crate) pack_branch_reports: HashMap<Site, hgl_diagnostics::Diagnostics>,
    /// The instances of generic declarations, each made once by its key
    /// (`Program::make_instance`). A `RefCell` lets a stage that holds
    /// the program by shared reference add one (interior mutability).
    pub instance_set: Table<crate::instance_set::InstanceSet>,
    /// What each generic declaration leaves to its instances (GEN-7),
    /// recorded where it is admitted (`Program::obligations`).
    pub deferred_uses: Table<crate::program_tables::Deferred>,
    /// GEN-7b, GEN-17: the pack and the key of each entry that the operator
    /// being read is given. An instance that reads the operator has them, so
    /// what an `each` over the pack states holds of them in that reading.
    pub given_entries: std::cell::RefCell<Vec<(Location, crate::types::ConstantValue)>>,
    /// GEN-7b, GEN-7c: the one side of an `||` by which the body being read is
    /// judged, as a `requires` of its declaration that states that side alone
    /// ([`Program::assume_side`]). `None` where the whole `requires` is read.
    pub(crate) requirement_side: std::cell::RefCell<Option<crate::program_tables::SourceUse>>,
    /// What the reading of each body says of the requirements its
    /// declaration states (GEN-16i).
    pub requirement_uses: Table<HashMap<OwnerId, crate::program_tables::RequirementUses>>,
    /// The operands of `type(...)` that name a buffer pool, by where each
    /// is written, one for each reading that differs: `pools` asks TIME-13
    /// of them, and takes them.
    pub(crate) cold_pool_reads: Table<HashMap<Location, Vec<crate::program_tables::Cold>>>,
    /// Frozen owner bodies, shared with post-analysis instance reads (GEN-2).
    pub body_tree: Arc<crate::body::BodyStore>,
    /// The calls and struct applications whose `requires` the typer found
    /// does not hold (GEN-3). Such a call makes no instance: the instance
    /// walks read this decision, made with every fact the call gave, and
    /// do not judge it again (ERR-9). A `RefCell` lets the typer, which
    /// holds the program by shared reference, record one.
    pub rejected_instances: Table<Vec<RejectedInstance>>,
    /// EXPR-5, ERR-10: whether any caller supplied fitting arguments
    /// for each key, until the warning pass takes the table.
    pub(crate) instance_call_fits: Table<HashMap<crate::InstanceKey, bool>>,
    /// What `==` selects for each part a structural `==` compares (OPS-2),
    /// recorded by the typer as the structural candidate is answered
    /// ([`Program::equality`]). A `RefCell` lets the typer, which holds the
    /// program by shared reference, record one.
    pub equalities: Table<Vec<Equality>>,
    /// The part types, by declaration and by the comparison site in its
    /// body, that a structural `==` compared where the declaration was
    /// read was reported to have no one `==` (OPS-2, GEN-5). An instance
    /// reading the declaration again does not report them a second time
    /// at that site (GEN-7), only a part its arguments make newly
    /// invalid, or the same type at another site.
    pub reported_parts: Table<ReportedParts>,
    /// How the types of each test `x is S` name a generic parameter where it
    /// is declared, for its instances, which read both types with their own
    /// arguments (EXPR-34, conditions 3 and 5).
    pub(crate) declared_tests: Table<HashMap<Location, Naming>>,
    /// What each reading of a call that waits for a pack of the body says,
    /// where it is declared, of the type parameters of its callee, by the
    /// declaration it is written in (FN-19, TYPE-25.7).
    pub(crate) deferred_keys: Table<HashMap<OwnerId, KeyReadings>>,
    /// The branches of an `if` on a test of a type that the declaration
    /// itself reads: its condition names no generic parameter and selects
    /// the branch, or it is no constant and selects none (CTRL-16, GEN-7a).
    /// The types written there are judged as the rest of the body's are.
    pub judged_branches: Table<HashSet<crate::body::Site>>,
    /// The branches that such an `if` does not select where the declaration
    /// itself reads it (CTRL-16). One in a pass may be selected in another
    /// pass, and is then among [`Program::judged_branches`] too.
    pub skipped_branches: Table<HashSet<crate::body::Site>>,
    /// The functions and tests whose bodies are left unread, in the check of a
    /// rejection case that cannot change what they say (TST-13). Each has no
    /// typed body. Empty for every other program.
    pub left_out: HashSet<OwnerId>,
    /// The generic parameters written with no type of which nothing was
    /// reported where they are declared, by that place. A call's argument can
    /// say what such a value is of (GEN-13b), unless a struct placement does.
    pub argument_typed: HashSet<Location>,
}

/// How the types of a test `x is S` name a generic parameter where it is
/// declared (EXPR-34, conditions 3 and 5), in the order of what is left to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Naming {
    /// Neither names one, and an instance judges the test: the declaration
    /// has left the branch that holds it to its instances (GEN-7j).
    Nothing,
    /// One of them does, or the declaration has judged the test: no instance
    /// rejects it.
    Within,
    /// The value's type is a type parameter: the test proves nothing either.
    Itself,
}

/// How `==` compares two values of a part's type (OPS-2), as
/// `Program::part_equality` tells it.
#[derive(Clone, Debug, PartialEq)]
pub enum PartEquality {
    /// By a candidate of core's whose own requirements core answers too:
    /// what the target writes for `==` of the type is OPS-2's.
    Plain,
    /// Part by part, including core's dictionary value equality (OPS-14).
    Structural,
    /// By a candidate a program declares, or by core's default `==` over
    /// a `compare_` a program declares (OPS-12). A collection comparison
    /// reaching an abstract struct also keeps its call for the held fields (OPS-14).
    Declared(Answer),
    /// By no one candidate: none takes the type, two tie (GEN-5), or no
    /// selection was recorded for it.
    Unselected,
}

/// OPS-14. Why a list or tuple comparison needs a call in typed code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectionComparison {
    /// Ordinary member comparisons suffice.
    Plain,
    /// Core compares a held struct or a structural value.
    Core,
    /// A requirement selects a program candidate, possibly through a tuple member.
    Declared,
}

/// What `==` selects for two values of one type, with the test candidates
/// in view (OPS-2, OPS-12, TST-1): see [`Program::equality`].
#[derive(Clone, Debug, PartialEq)]
pub struct Equality {
    /// The type compared.
    pub ty: Type,
    /// The test module whose candidates were in view.
    pub test_candidates: Option<crate::TestCandidateScope>,
    /// The candidate selected, as a requirement `eq_(T, T) -> bool` is
    /// answered (GEN-16); [`Answer::Unread`] where none is one.
    pub answer: Answer,
    /// OPS-14. The collection comparison reaches a selected call through
    /// its requirements, including those of individual tuple members.
    pub collection_comparison: CollectionComparison,
    /// True where answering it met the weight bound on the types it
    /// substitutes: no candidate was told for it, because it was past what
    /// this compiler follows, not because none takes it (GEN-13d).
    pub past_size: bool,
}

/// One call or struct application rejected because its callee's
/// `requires` does not hold (GEN-3), by where it is written and what it
/// gives the callee ([`Program::rejected_instances`]).
#[derive(Clone, Debug, PartialEq)]
pub struct RejectedInstance {
    /// The call or the written type.
    pub at: Location,
    /// The function or struct called or applied.
    pub callee: (usize, usize),
    /// Its generic arguments.
    pub generics: Vec<Argument>,
    /// Each type pack it is given, by the pack's generic position.
    pub type_packs: Vec<(usize, Vec<Type>)>,
    /// The types of the arguments the call gave, where it is rejected for
    /// their not fitting the callee: one reading of a site, among others
    /// that give it the same generic arguments, as a field loop's for each
    /// field (CTRL-12). `None` where its generic arguments decide it.
    pub arguments: Option<Vec<Type>>,
    /// True where the error that rejects it is reported in the callee's own
    /// `requires`, and none at `at` (ERR-9).
    pub reported_in_callee: bool,
}

impl Program {
    /// TYPE-25.6: retain the field indices of a fully resolved selector.
    pub fn record_key_order(&self, base: &Type, path: &str, order: Vec<usize>) {
        if let Some(identity) = base.identity() {
            self.key_orders
                .borrow_mut()
                .insert((identity, path.to_owned()), order);
        }
    }

    /// The specialized order, when the analyser has resolved this path.
    pub(crate) fn key_order(&self, identity: &str, path: &str) -> Option<Vec<usize>> {
        self.key_orders
            .borrow()
            .get(&(identity.to_owned(), path.to_owned()))
            .cloned()
    }

    /// GEN-7, CTRL-16: record even the first fitting call. A later
    /// reading of a selected branch can discover a rejected caller of
    /// the same instance. Either order gives the same verdict.
    pub fn record_call_fit(&self, key: crate::InstanceKey, rejected: bool) {
        self.note_entry(|program| &program.instance_call_fits, &key);
        *self.instance_call_fits.borrow_mut().entry(key).or_default() |= !rejected;
    }

    /// EXPR-5: every caller so far gave ill-typed arguments.
    pub fn calls_rejected(&self, key: &crate::InstanceKey) -> bool {
        self.instance_call_fits.borrow().get(key) == Some(&false)
    }

    /// ERR-10: hand the completed table to the warning pass. The
    /// instance keys need no second copy after analysis.
    pub fn take_call_fits(&self) -> HashMap<crate::InstanceKey, bool> {
        self.instance_call_fits.take()
    }

    /// Gives value parameter `place` of the callable `id`, written with
    /// no type, the type `ty` (SVC-35).
    pub fn type_generic(&mut self, id: (usize, usize), place: usize, ty: Type) {
        if let Detail::Callable(signature) = &mut self.modules[id.0].details[id.1] {
            signature.generics[place].kind = GenericKind::Value(ty);
        }
    }

    /// GEN-3: keeps the `requires` clauses that were read, by module and then by
    /// declaration ([`Module::requires`]).
    pub fn keep_requires(&mut self, read: Vec<Vec<Option<crate::requires::Requires>>>) {
        for (module, clauses) in self.modules.iter_mut().zip(read) {
            module.requires = clauses;
        }
    }

    /// Whether a declaration uses a fixed key with a payload of a generic type
    /// (TIME-12), and leaves a call of its body or of its `expect` lines
    /// (FN-20) to each instance, which may be that use.
    pub fn leaves_store_payloads(&self, callee: (usize, usize)) -> bool {
        let module = &self.modules[callee.0];
        self.generic_payload_bodies.contains(&callee)
            && [&module.selecting, &module.expect_selecting]
                .iter()
                .any(|calls| calls.get(callee.1).is_some_and(|calls| !calls.is_empty()))
    }

    /// TYPE-18: a deferred value retains only its location in the public
    /// type. Keep the read that made it and any instance-dependent queries
    /// in that expression. A default can belong to another module.
    pub fn keep_query_source(&self, owner: OwnerId, used: Use) {
        let body = self.body_tree.owner(owner);
        // Select the operand itself, then the site of that operand, which
        // can have its own recovery wrapper.
        let operand = walk::own(body, used);
        let site = Site {
            owner,
            origin: walk::own(body, operand).at,
        };
        let at = Location::new(
            self.body_tree.files[body.key.file as usize].file,
            self.body_tree.origin(site).span,
        );
        self.note_entry(|program| &program.query_sources, &at);
        let mut sources = self.query_sources.borrow_mut();
        let saved = sources.entry(at).or_insert(site);
        debug_assert_eq!(*saved, site);
    }

    /// GEN-2d.8, TST-1: keeps `value`, the default of the parameter declared at
    /// `at` of the struct `owner`, until the constants it compares can be read.
    /// Its type holds `at` alone, as a deferred query does. A bare struct is
    /// given no argument, so the value is one for every use.
    pub fn keep_bare_default(&self, at: Location, owner: OwnerId, value: ConstantValue) {
        self.note_entry(|program| &program.bare_defaults, &at);
        self.bare_defaults.borrow_mut().insert(at, (owner, value));
    }

    /// The default kept for the parameter at `at`, with the struct's owner.
    pub fn bare_default(&self, at: Location) -> Option<(OwnerId, ConstantValue)> {
        self.bare_defaults.borrow().get(&at).cloned()
    }

    /// The retained site of a deferred value (TYPE-18).
    pub fn retained_operand(&self, at: Location) -> Option<Site> {
        self.query_sources.borrow().get(&at).copied()
    }

    /// The path of core's mandatory module (UNIT-11).
    pub const CORE: &'static str = "core";

    /// Records how the test at `at` names a generic parameter where it is
    /// declared ([`Program::declared_tests`]): of two readings, the one that
    /// says less of the test.
    pub fn declare_test(&self, at: Location, naming: Naming) {
        self.note_entry(|program| &program.declared_tests, &at);
        let mut tests = self.declared_tests.borrow_mut();
        let declared = tests.entry(at).or_insert(naming);
        *declared = naming.max(*declared);
    }

    /// What [`Program::declare_test`] recorded of the test at `at`.
    pub fn declared_test(&self, at: Location) -> Option<Naming> {
        self.declared_tests.borrow().get(&at).copied()
    }

    /// Records what one reading of the call at `at`, written in `owner`, says
    /// of the type parameters of its callee ([`Program::deferred_keys`]). One
    /// that says nothing counts too: see [`Program::keys_deferred_in`].
    pub fn defer_keys(&self, owner: OwnerId, at: Location, keys: Vec<(Location, Type)>) {
        self.note_length(|program| &program.deferred_keys, owner);
        let mut deferred = self.deferred_keys.borrow_mut();
        deferred.entry(owner).or_default().push((at, keys));
    }

    /// How many readings [`Program::defer_keys`] has recorded in `owner`.
    pub fn deferred_key_mark(&self, owner: OwnerId) -> usize {
        self.deferred_keys.borrow().get(&owner).map_or(0, Vec::len)
    }

    /// A copy of the readings recorded in `owner` after the first `mark`.
    pub fn deferred_keys_since(&self, owner: OwnerId, mark: usize) -> KeyReadings {
        let deferred = self.deferred_keys.borrow();
        (deferred
            .get(&owner)
            .and_then(|readings| readings.get(mark..)))
        .map_or_else(Vec::new, <[_]>::to_vec)
    }

    /// Discards the readings recorded in `owner` after the first `mark`: a
    /// tentative read of a call says nothing of it.
    pub fn restore_deferred_keys(&self, owner: OwnerId, mark: usize) {
        if let Some(readings) = self.deferred_keys.borrow_mut().get_mut(&owner) {
            readings.truncate(mark);
        }
    }

    /// What all the readings of each call written in `owner` say alike. The
    /// passes of a loop over fields read one call with several types.
    pub fn keys_deferred_in(&self, owner: OwnerId) -> KeyArguments {
        let mut agreed = KeyArguments::new();
        for (at, keys) in self
            .deferred_keys
            .borrow()
            .get(&owner)
            .into_iter()
            .flatten()
        {
            agreed
                .entry(*at)
                .and_modify(|known| known.retain(|one| keys.contains(one)))
                .or_insert_with(|| keys.clone());
        }
        agreed
    }

    /// Records `part` as reported ([`Program::reported_parts`]), once.
    pub fn record_reported_part(&self, part: ReportedPart) {
        self.reported_parts.borrow_mut().record(part);
    }

    /// GEN-16i: discard the uses a tentative read added for this declaration.
    pub fn restore_requirement_uses(&self, owner: OwnerId, mark: usize) {
        let mut uses = self.requirement_uses.borrow_mut();
        if mark == 0 {
            uses.remove(&owner);
        } else if let Some(recorded) = uses.get_mut(&owner) {
            recorded.truncate(mark);
        }
    }

    /// Drops the parts reported after the first `mark`
    /// ([`Program::reported_parts`]): a reading taken back reported none.
    pub fn truncate_reported_parts(&self, mark: usize) {
        self.reported_parts.borrow_mut().truncate(mark);
    }

    /// OPS-2: what `==` selects for two values of `ty`, where `ty` is the
    /// type of a part (`Program::equality_parts`) of a value that core's
    /// structural `eq_<T>` (`Program::structural_equality`) compares,
    /// or the payload of a `T?` compared with a `T`, with the candidates
    /// of `test_candidates` in view (TST-1). It is the candidate a
    /// requirement `eq_(T, T) -> bool` is answered with (GEN-16):
    /// [`Answer::Unread`] where none is one. `None` where nothing was
    /// recorded for that type and view.
    pub fn equality(
        &self,
        ty: &Type,
        test_candidates: Option<crate::TestCandidateScope>,
    ) -> Option<Answer> {
        self.equalities
            .borrow()
            .iter()
            .find(|equality| equality.ty == *ty && equality.test_candidates == test_candidates)
            .map(|equality| equality.answer.clone())
    }

    /// True where answering `==` of `ty`, with the candidates of
    /// `test_candidates` in view, met the weight bound on the types it
    /// substitutes (GEN-13d): see [`Equality::past_size`].
    pub fn equality_past_size(
        &self,
        ty: &Type,
        test_candidates: Option<crate::TestCandidateScope>,
    ) -> bool {
        self.equalities.borrow().iter().any(|equality| {
            equality.ty == *ty && equality.test_candidates == test_candidates && equality.past_size
        })
    }

    /// The position of core's mandatory module in [`Program::modules`],
    /// when the program has it. Its public declarations are the prelude
    /// (UNIT-11).
    pub fn core(&self) -> Option<usize> {
        self.modules
            .iter()
            .position(|module| module.path == Program::CORE)
    }

    /// UNIT-1, UNIT-14: the module or application path and optional
    /// `#part` uniquely name a file independently of input order.
    /// A file outside every module and application has no name.
    pub fn file_name(&self, file: FileId) -> Option<String> {
        self.modules.iter().find_map(|module| {
            let source = module.files.iter().find(|source| source.file == file)?;
            Some(match &source.part {
                Some(part) => format!("{}#{part}", module.path),
                None => module.path.clone(),
            })
        })
    }

    /// The source file (text and line table) for `file`, when `file` was
    /// among the analysed inputs.
    pub fn source(&self, file: FileId) -> Option<&hgl_source::SourceFile> {
        self.sources.get(&file).map(Arc::as_ref)
    }

    /// The one-based line number of `at` in its source file, read from its
    /// [`hgl_source::SourceFile`] line table.
    pub fn line_of(&self, at: Location) -> Option<usize> {
        self.source(at.file)
            .map(|file| file.line_number(at.span.start))
    }

    /// The full source text of `file`, when `file` was among the analysed
    /// inputs.
    pub fn source_text(&self, file: FileId) -> Option<&str> {
        self.source(file).map(hgl_source::SourceFile::text)
    }

    /// The source text covered by `at`, read from its [`hgl_source::SourceFile`].
    pub fn slice(&self, at: Location) -> Option<&str> {
        self.source(at.file).map(|file| file.slice(at.span))
    }

    /// The type of the capability `inject` names, when core declares
    /// it. TIME-8: "`inject` binds each of the others to a local of its
    /// capability's type, which core declares and names as the
    /// capability with a capital". Core's CAP-1: "Each capability but
    /// `out` has a native type of core's module".
    pub fn capability_type(&self, capability: &str) -> Option<Type> {
        let name = Injectable::of(capability).type_name()?;
        let core = self.core()?;
        let module = &self.modules[core];
        let declaration = module.scope.get(name)?.iter().copied().find(|&index| {
            let declaration = &module.declarations[index];
            declaration.kind == DeclarationKind::NativeType && declaration.is_public()
        })?;
        Some(Type::Named {
            widths: None,
            name: name.to_string(),
            module: core,
            declaration,
            arguments: Vec::new(),
            kind: NamedKind::Native,
        })
    }

    /// The type of a run's configuration (RUN-6): "`RunConfig` is the
    /// type of the capability `run_config` (TIME-8)", a native type of
    /// core's (core's CAP-7). `None` where core is not supplied or
    /// declares none.
    pub fn run_config_type(&self) -> Option<Type> {
        self.capability_type(RUN_CONFIG)
    }

    /// True for the type of a capability: one of core's native types
    /// that TIME-8 names.
    pub fn is_capability_type(&self, ty: &Type) -> bool {
        let Type::Named {
            module,
            declaration,
            ..
        } = ty
        else {
            return false;
        };
        if Some(*module) != self.core() {
            return false;
        }
        let declaration = &self.modules[*module].declarations[*declaration];
        declaration.kind == DeclarationKind::NativeType
            && Injectable::ALL
                .iter()
                .any(|capability| capability.type_name() == Some(declaration.name.as_str()))
    }

    /// The type of a buffer pool, core's `BufferPool` (TIME-13). `None`
    /// where core is not supplied or declares none.
    pub fn buffer_pool_type(&self) -> Option<Type> {
        self.capability_type(BUFFER_POOL)
    }

    /// True where `declaration` is core's `make_buffer_pool` (TIME-13).
    pub fn makes_buffer_pool(&self, (module, declaration): (usize, usize)) -> bool {
        Some(module) == self.core()
            && self.modules[module].declarations[declaration].name == MAKE_BUFFER_POOL
    }

    /// The module with this path, written with dots: `pricing.curves`.
    pub fn module(&self, path: &str) -> Option<&Module> {
        self.module_index(path).map(|index| &self.modules[index])
    }

    /// The position of the module with this path in [`Program::modules`].
    pub fn module_index(&self, path: &str) -> Option<usize> {
        // The modules are in path order, and `partition_point` returns
        // the first module with `path` when a colliding rejection owner
        // follows a surviving unit of the same path (TST-20).
        let index = self
            .modules
            .partition_point(|module| module.path.as_str() < path);
        self.modules
            .get(index)
            .is_some_and(|module| module.path == path)
            .then_some(index)
    }
}

/// Written sites and types needed for warnings after lowering
/// (UNIT-12, FN-7, TYPE-18, ERR-10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WarningRead {
    /// A statement in the original body, for instances that reuse it (GEN-7).
    Dropped {
        /// The declaration, by position in its module.
        declaration: usize,
        /// Where it is written.
        at: Location,
    },
    /// A dropped statement in the declaration's own condition (FN-20).
    ConditionDrop {
        /// The declaration, by position in its module.
        declaration: usize,
        /// Where it is written.
        at: Location,
    },
    /// A fitting call that needs no instance table entry (GEN-7, EXPR-5).
    DeclaredCall {
        /// The declaration, by position in its module.
        declaration: usize,
    },
    /// Whether a binding of known type has a function type.
    Binding {
        /// Where it is written.
        at: Location,
        /// Whether its type is a function type.
        function: bool,
    },
    /// Whether a checked anonymous function has no result.
    Callback {
        /// Where it is written.
        at: Location,
        /// Whether it has no result.
        void: bool,
    },
}

/// The checked body of a directly invoked anonymous function, `(fn() => 1)()`,
/// kept because the typed call has no callee to hold it.
#[derive(Debug, Clone, PartialEq)]
pub struct DirectAnonymous {
    /// Where the call is written.
    pub at: Location,
    /// The function's statements, with its own calls still selected.
    pub statements: Vec<crate::hir::Stmt>,
}

/// One interface an adaptor's `serves` names (SVC-10).
#[derive(Debug, Clone, PartialEq)]
pub struct Served {
    /// The name as `serves` writes it: `ticks`, `market::ticks`.
    pub name: String,
    /// Where that name is written.
    pub at: Location,
    /// The interface: its module and its declaration there. `None` where
    /// the name is bound to no interface.
    pub interface: Option<(usize, usize)>,
    /// True where the name is bound at all: one that is not has been
    /// reported (UNIT-10).
    pub bound: bool,
    /// The generic arguments written after it, each with where it is
    /// written (SVC-3b, SVC-35).
    pub arguments: Vec<(Location, crate::types::Argument)>,
}

/// GEN-14 readings of a default's bare argument in a temporal/value pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairedDefaultName {
    /// The error where the place wants a value.
    pub value_error: hgl_diagnostics::Diagnostic,
    /// The errors where it wants a type.
    pub type_errors: Vec<hgl_diagnostics::Diagnostic>,
}

/// One module: the files that name it, assembled (UNIT-1).
#[derive(Debug, Clone)]
pub struct Module {
    /// The module's path, written with dots.
    pub path: String,
    /// True for an application (UNIT-14): "one file, headed
    /// `application name`, where a module's files are headed `module
    /// name`. It holds what a module holds, and one run statement".
    pub application: bool,
    /// Its files: the unnamed one first, then the parts in order of part
    /// name. That is the order the diagnostic catalogue gives for "the
    /// later of two", so what is reported does not depend on the order
    /// the files were given in; it changes no meaning (UNIT-1).
    pub files: Vec<ModuleFile>,
    /// Module declarations in file and source order, including those of unnamed
    /// test contexts. A suffix holds named tests' helpers, in test and source order,
    /// so that adding one cannot change existing module declaration identities (TST-2).
    pub declarations: Vec<Declaration>,
    /// The named tests, in file order and then source order.
    pub tests: Vec<Test>,
    /// Names the module uses that nothing binds: no local, parameter,
    /// declaration, import, or declaration of the prelude (UNIT-10,
    /// UNIT-11), each once, where it is first used. In a program that
    /// has core's module each unresolved use reports `name.unknown`.
    /// The `types(Ts)` and `schemas(pack)` view calls are also listed
    /// here when unbound, and are checked as language forms (GEN-10).
    /// In a program without core, no prelude is known and unresolved
    /// uses are only listed here.
    pub prelude_names: Vec<PreludeName>,
    /// Every name used in the module's signatures, bodies, types and
    /// constraints that resolved, with what it resolved to (UNIT-10), in
    /// file order and then source order.
    pub uses: Vec<NameUse>,
    /// UNIT-10: owner and reference in publication order. A recovered pack
    /// name can have a token without a reference term (GEN-17).
    pub(crate) references: Vec<(OwnerId, Option<crate::body::TermId>)>,
    /// GEN-14 and TYPE-5: saved ordinary-name lookup errors for a contextual
    /// Type argument or braced field. Only the value interpretation emits them.
    pub(crate) contextual_type_reports: HashMap<TermKey, Vec<hgl_diagnostics::Diagnostic>>,
    /// UNIT-7: ordinary type lookup reports when a default’s bare generic argument is a type.
    pub(crate) default_type_reports: HashMap<TermKey, Vec<hgl_diagnostics::Diagnostic>>,
    /// Type-reading diagnostics for bare names excluded as values by UNIT-7.
    /// Calls to a pair select one reading once its FN-4/FN-17 role is known.
    pub paired_default_names: HashMap<TermKey, PairedDefaultName>,
    /// GEN-8, CTRL-12: ordinary call arguments that must be read with the loop bindings.
    pub field_name_arguments: HashSet<TermKey>,
    /// TYPE-5, UNIT-13: braces read as structs in folded arguments,
    /// where a key names a field rather than reading a constant.
    pub folded_structs: HashSet<Location>,
    /// Local bindings that hide a callable, keyed by binder site and mapped
    /// to each hidden binding's name, name span and callable declaration (UNIT-12).
    pub hidden_callables: HashMap<Site, Vec<(Box<str>, Span, Location)>>,
    /// Binder site for each resolved reference to a local that hides a callable (UNIT-12).
    pub hidden_callable_sites: HashMap<TermKey, Site>,
    /// Each `let`, `var`, `state`, `cache` and `inject` that hides a name
    /// from outside its body, in the order resolution met them (UNIT-12).
    pub(crate) hidden_declarations: Vec<HiddenDeclaration>,
    /// What each `name<...>(...)` the parser left undecided was decided
    /// to be (GEN-14).
    pub decisions: Vec<Decision>,
    /// What each resolved reference is bound to (UNIT-10), by the key of
    /// its `Ref` term in the body store: the published form of
    /// [`Module::uses`] that readers key by (#1254).
    pub bindings: HashMap<TermKey, Binding>,
    /// Statement loops that the resolver classified as GEN-17 pack loops.
    pub(crate) pack_key_loops: HashSet<TermKey>,
    /// What each undecided `name<...>(...)` was decided to be (GEN-14),
    /// by the key of its static selection's term: `Some(true)` for the
    /// construction, `Some(false)` for the comparison, `None` for an
    /// unresolved name. The published form of [`Module::decisions`].
    pub decided: HashMap<TermKey, Option<bool>>,
    /// What the types of each declaration are: its signature, or its
    /// fields. One for each of `declarations`, in the same order.
    pub details: Vec<Detail>,
    /// The function and exclusions named by each pack declared with `for` (FN-8),
    /// indexed by the pack parameter's declaration.
    pub dependent_packs: HashMap<Location, DependentPack>,
    /// What the `requires` clause of each declaration asks (GEN-3): one
    /// entry for each of `declarations`, in the same order, `None` for a
    /// declaration that writes none.
    pub requires: Vec<Option<crate::requires::Requires>>,
    /// Every type written in the module, with what it means, in file
    /// order and then source order. A type inside another is part of
    /// that one and not listed again.
    pub written: Vec<WrittenType>,
    /// CTRL-16: each written type that names what a loop's pass gives, as each
    /// pass that was read has it, by the owner that writes it.
    /// [`Module::written`] keeps it open.
    pub pass_types: HashMap<OwnerId, Vec<WrittenType>>,
    /// The owner and term of each annotation in publication order.
    pub annotation_keys: Vec<TermKey>,
    /// First publication of a written type, including cold queries (TYPE-18).
    pub annotation_slots: HashMap<TermKey, usize>,
    /// GEN-8: the owner and term of each explicit application.
    pub application_keys: Vec<TermKey>,
    /// Delta operands retained before normalization, so TYPE-16/18 can
    /// check their resolved storage after struct fields have been read.
    pub delta_inputs: Vec<DeltaInput>,
    /// Written `set<E>` and `dict<K, V>` key positions checked against TYPE-1
    /// after struct fields have resolved.
    pub key_type_inputs: Vec<KeyTypeInput>,
    /// Written generic struct applications checked for unstable keys (TYPE-1).
    pub struct_applications: Vec<(crate::body::TermKey, WrittenType)>,
    /// `instantiate` requests checked for unstable keys (TYPE-1).
    pub instantiation_checks: Vec<InstantiationCheck>,
    /// What each declaration's `serves` names (SVC-10): one entry for
    /// each of `declarations`, in the same order, empty for what is no
    /// adaptor.
    pub served: Vec<Vec<Served>>,
    /// Concrete callable and operator-candidate instances requested by
    /// this module's `instantiate` declarations (GEN-8).
    pub instantiation_requests: Vec<InstantiationRequest>,
    /// The generic arguments each call writes after its callee's name,
    /// `count<i64>(3)` (GEN-8), in the order the calls are read.
    pub call_arguments: Vec<CallArguments>,
    /// The typed body of each value function: one entry for each of
    /// `declarations`, in the same order, `None` for a declaration that
    /// is no value function or has no body.
    pub bodies: Vec<Option<Body>>,
    /// The typed block of each named test: one entry for each of
    /// `tests`, in the same order, `None` for a test with no block.
    pub test_bodies: Vec<Option<Body>>,
    /// The value each constant is written with, read as a value of the
    /// constant's type (UNIT-13): one entry for each of `declarations`,
    /// in the same order, `None` for a declaration that is no constant.
    pub constants: Vec<Option<DefaultExpr>>,
    /// An application's run statement, as it is written (RUN-1): its
    /// first, where it writes more than one. `None` for a module, and
    /// for an application that writes none.
    pub run: Option<RunStatement>,
    /// That statement, typed. `None` where it could not be read.
    pub run_body: Option<Run>,
    /// What an application sets its run's store with, as it is
    /// written, in the order written (UNIT-14): "`inject global_state`,
    /// and then calls of `put` on it", between its declarations and
    /// its run statement. Empty for a module, and for an application
    /// that writes none. One that stands where none may is reported
    /// and is not here.
    pub store: Vec<StoreStatement>,
    /// Those statements, typed: `inject global_state` as the one local
    /// it binds, and each call as a statement. `None` where there are
    /// none.
    pub store_body: Option<Body>,
    /// Each `bind` of an application and of the module's tests, as it is
    /// written (SVC-11), in the order written. One that stands where none
    /// may is reported and is not here.
    pub binds: Vec<BindStatement>,
    /// Those statements, typed: one entry for each of `binds`, in the
    /// same order, a body of the one statement [`crate::hir::Stmt::Bind`].
    /// `None` for one that could not be read.
    pub bind_bodies: Vec<Option<Body>>,
    /// The defaults each declaration writes: one entry for each of
    /// `declarations`, in the same order. A callable's has one for each
    /// of its parameters (UNIT-8), and a struct's one for each of its
    /// own `fields` (TYPE-4), `None` for one with no default. It is
    /// empty for any other declaration. A default names no parameter
    /// and no field (UNIT-7). It can declare local bindings of its own.
    pub defaults: Vec<Vec<Option<DefaultExpr>>>,
    /// The `expect` lines of each declaration, read where it is declared
    /// (FN-20): one entry for each of `declarations`, in the same order,
    /// with no line for a declaration that has none.
    pub expectations: Vec<crate::hir::Expectations>,
    /// What the body of each temporal function describes (FN-2): one
    /// entry for each of `declarations`, in the same order, `None` for
    /// a declaration that is no temporal function or has no body
    /// written in HGL.
    pub phases: Vec<Option<Phase>>,
    /// Which declarations are sources (SOURCE-1), as phase
    /// classification found them: one entry for each of `declarations`,
    /// in the same order ([`Module::is_source`]).
    pub sources: Vec<bool>,
    /// The module's declaration scope: for each name, the positions in
    /// `declarations` of what it is bound to. One, or the two of a
    /// temporal and value pair (FN-4).
    pub scope: HashMap<String, Vec<usize>>,
    /// The module's `instantiate` items, each with the position of its
    /// file in `files`. They declare nothing, and name what they request.
    pub instantiations: Vec<(usize, OwnerId)>,
    /// The module's `errors` blocks, each with the position of its file
    /// in `files`, in file and source order (ERR-16).
    pub error_blocks: Vec<(usize, OwnerId)>,
    /// The codes the module's own `errors` block declares: the first
    /// block's, less each code the block writes twice or the catalogue
    /// already has as an execution code (ERR-16).
    pub error_codes: Vec<ErrorCode>,
    /// The codes the module accepts besides the catalogue's execution
    /// codes: its own and those of every module it imports, directly or
    /// through their imports (ERR-16). Ask [`Module::accepts_code`].
    pub(crate) accepted_codes: HashSet<String>,
    /// The calls in each declaration's body that a membership its
    /// `requires` states authorises, whose candidate each instance of
    /// it selects for itself (GEN-3, GEN-7, GEN-5): one entry
    /// for each of `declarations`, in the same order. The body defers
    /// each callee and retains its value phase where known.
    /// `Program::make_instance` selects the candidate.
    pub selecting: Vec<Vec<crate::program_tables::Selecting>>,
    /// [`Module::selecting`] for each declaration's `expect` lines
    /// (FN-20): the calls of its conditions that a membership authorises,
    /// whose candidate each instance selects as it places its lines.
    pub expect_selecting: Vec<Vec<crate::program_tables::Selecting>>,
    /// [`Module::selecting`] for each callable's defaults (UNIT-8), whose
    /// calls select where a call that leaves a default out places it
    /// (`Program::specialize_parameter_default`).
    pub default_selecting: Vec<Vec<crate::program_tables::Selecting>>,
    /// The checked body of each directly invoked anonymous function the
    /// declarations, constants and defaults write. The cycle check reads
    /// a call's body from here, by where the call is written (UNIT-8).
    pub direct_anonymous: Vec<DirectAnonymous>,
    /// Readings for the warning passes, including those made only in an
    /// instance. A tentative reading takes back its own entries (GEN-7).
    pub warning_reads: std::cell::RefCell<Vec<WarningRead>>,
    /// For each declaration, whether source flow can reach the end of a
    /// graph and no known temporal return already required a result on
    /// that path (FN-7, CTRL-14).
    pub graph_return_checks: Vec<Option<crate::program_tables::GraphReturnCheck>>,
}

/// Who owns each field of [`Program`] and [`Module`]: what is *declared*, which stays
/// as it is once bodies are typed, or the *typing*: what typing finds, some of it while
/// the signatures are still prepared. It runs nothing. The patterns have no `..`, so a
/// new field does not compile until it is given an owner here.
///
/// [`Program`] and [`Module`] have a method for each public field of the typing.
const _: fn(&Program, &Module) = |program, module| {
    let Program {
        // Declared: set when the program is made.
        limits: _,
        tuning: _,
        // Declared.
        module_by_header: _,
        sources: _,
        body_tree: _,
        has_dependent_type_queries: _,
        struct_constants: _,
        constant_values: _,
        read_struct_constants: _,
        rejected_recursive_fields: _,
        argument_typed: _,
        // Declared: summaries of the struct fields, made when first asked for.
        type_value_storage: _,
        float_key_storage: _,
        // Declared: set after the signatures are prepared, before a body is typed.
        left_out: _,
        pack_branch_reports: _,
        // Both: each module is told apart below, and the source of a query is kept
        // where a declaration is read and where a body is typed.
        modules: _,
        query_sources: _,
        bare_defaults: _,
        // The typing.
        journal: _,
        dispatch_tables: _,
        witness_paths: _,
        deferred_type_fits: _,
        callback_phase_bodies: _,
        graph_sources: _,
        deferred_list_sizes: _,
        generic_field_loops: _,
        layout_queries: _,
        key_orders: _,
        comparisons: _,
        inferred_key_exprs: _,
        const_demands: _,
        runtime_store_keys: _,
        runtime_store_key_owners: _,
        changing_store_slots: _,
        selected_store_routes: _,
        store_input_contexts: _,
        generic_store_bodies: _,
        generic_payload_bodies: _,
        instance_sites: _,
        selected_const_demands: _,
        unplanned_module_patterns: _,
        instance_set: _,
        deferred_uses: _,
        given_entries: _,
        requirement_side: _,
        requirement_uses: _,
        cold_pool_reads: _,
        rejected_instances: _,
        instance_call_fits: _,
        equalities: _,
        reported_parts: _,
        declared_tests: _,
        deferred_keys: _,
        judged_branches: _,
        skipped_branches: _,
    } = program;
    let Module {
        // Declared.
        path: _,
        application: _,
        files: _,
        declarations: _,
        tests: _,
        prelude_names: _,
        uses: _,
        references: _,
        contextual_type_reports: _,
        default_type_reports: _,
        paired_default_names: _,
        field_name_arguments: _,
        folded_structs: _,
        hidden_callables: _,
        hidden_callable_sites: _,
        hidden_declarations: _,
        decisions: _,
        bindings: _,
        pack_key_loops: _,
        decided: _,
        details: _,
        dependent_packs: _,
        requires: _,
        annotation_keys: _,
        annotation_slots: _,
        application_keys: _,
        delta_inputs: _,
        key_type_inputs: _,
        struct_applications: _,
        instantiation_checks: _,
        served: _,
        call_arguments: _,
        run: _,
        store: _,
        binds: _,
        phases: _,
        sources: _,
        scope: _,
        instantiations: _,
        error_blocks: _,
        error_codes: _,
        accepted_codes: _,
        // Both: read with the declarations, and typing puts the type it resolved in
        // the place of an open one (`Module::resolve_annotation`).
        written: _,
        // The typing.
        pass_types: _,
        instantiation_requests: _,
        bodies: _,
        test_bodies: _,
        constants: _,
        run_body: _,
        store_body: _,
        bind_bodies: _,
        defaults: _,
        expectations: _,
        selecting: _,
        expect_selecting: _,
        default_selecting: _,
        direct_anonymous: _,
        warning_reads: _,
        graph_return_checks: _,
    } = module;
};

/// The typing, read. A field that only this crate sees is read by a method for its
/// question, such as [`Program::declared_test`] or [`Program::retained_operand`].
impl Program {
    /// True where an adaptor that serves the interface `declaration` of `module`
    /// assigns an output for it: a channel with no result type has none (SVC-9
    /// item 6), and neither has a `publish` (SVC-50 item 3).
    pub fn has_output(&self, (module, declaration): (usize, usize)) -> bool {
        let module = &self.modules[module];
        match module.declarations[declaration].kind.interface() {
            Some(InterfaceKind::Channel) => matches!(
                module.details.get(declaration),
                Some(Detail::Callable(signature)) if signature.result.is_some()
            ),
            Some(InterfaceKind::Publish) => false,
            _ => true,
        }
    }

    /// GEN-39: the choices of each dispatch reached.
    pub fn dispatch_tables(&self) -> &[DispatchTable] {
        &self.dispatch_tables
    }

    /// GEN-10b: what is left of the current call's witness allowance, `None`
    /// outside a call.
    pub fn witness_paths(&self) -> Option<WitnessPaths> {
        self.witness_paths.get()
    }

    /// TYPE-18: the generic bodies whose fit accepted an open type identity.
    pub fn deferred_type_fits(&self) -> &HashSet<(usize, usize)> {
        &self.deferred_type_fits
    }

    /// FN-4, FN-17: the graphs that select a pair with a value callback still unbound.
    pub fn callback_phase_bodies(&self) -> &HashSet<(usize, usize)> {
        &self.callback_phase_bodies
    }

    /// GEN-7: the sources of deferred expressions in each graph.
    pub fn graph_sources(&self) -> &HashMap<OwnerId, crate::program_tables::ReadSources> {
        &self.graph_sources
    }

    /// TYPE-10: the graphs with list sizes that an instance decides.
    pub fn deferred_list_sizes(&self) -> &HashSet<(usize, usize)> {
        &self.deferred_list_sizes
    }

    /// CTRL-12: the declarations with a loop over fields that only an instance knows.
    pub fn generic_field_loops(&self) -> &HashSet<(usize, usize)> {
        &self.generic_field_loops
    }

    /// TYPE-18: the checked type queries of struct layouts.
    pub fn layout_queries(&self) -> &crate::program_tables::LayoutQueries {
        &self.layout_queries
    }

    /// OPS-12: how two constants are compared, and what was selected for it.
    pub fn comparisons(&self) -> &crate::program_tables::ConstantComparisons {
        &self.comparisons
    }

    /// FN-1: the `const` slots that compile-time checks read, by declaration.
    pub fn const_demands(&self) -> &crate::program_tables::Demands {
        &self.const_demands
    }

    /// TIME-12: the slots of a cycle whose store key can differ between its calls.
    pub fn changing_store_slots(&self) -> &crate::program_tables::ChangingSlots {
        &self.changing_store_slots
    }

    /// TIME-12: what each concrete call route proves of its store keys.
    pub fn selected_store_routes(&self) -> Ref<'_, HashMap<RouteKey, Option<StoreRoute>>> {
        self.selected_store_routes.borrow()
    }

    /// TIME-12: the fixed store inputs of the instances being checked, innermost last.
    pub fn store_input_contexts(&self) -> Ref<'_, Vec<crate::program_tables::StoreInputContext>> {
        self.store_input_contexts.borrow()
    }

    /// TIME-12: the bodies that read a generic value to fix a store key.
    pub fn generic_store_bodies(&self) -> &HashSet<(usize, usize)> {
        &self.generic_store_bodies
    }

    /// TIME-12: the bodies that use a fixed store key with a payload of a generic type.
    pub fn generic_payload_bodies(&self) -> &HashSet<(usize, usize)> {
        &self.generic_payload_bodies
    }

    /// GEN-7: the lookup ranges that the checks of instances share, by module.
    pub fn instance_sites(&self) -> &[crate::program_tables::InstanceSites] {
        &self.instance_sites
    }

    /// FN-1: what each selected call demands of its `const` slots.
    pub fn selected_const_demands(&self) -> Ref<'_, HashMap<InstanceSlot, SelectedDemand>> {
        self.selected_const_demands.borrow()
    }

    /// GEN-2: the instances made of generic declarations.
    pub fn instance_set(&self) -> Ref<'_, crate::instance_set::InstanceSet> {
        self.instance_set.borrow()
    }

    /// GEN-7: what each generic declaration leaves to its instances. The analyser has a
    /// method `deferred_uses` for one declaration.
    pub fn all_deferred_uses(&self) -> Ref<'_, crate::program_tables::Deferred> {
        self.deferred_uses.borrow()
    }

    /// GEN-17: the pack and key of each entry that the operator being read is given.
    pub fn given_entries(&self) -> Ref<'_, Vec<(Location, crate::types::ConstantValue)>> {
        self.given_entries.borrow()
    }

    /// GEN-16i: what each body uses of the requirements its declaration states.
    pub fn requirement_uses(
        &self,
    ) -> Ref<'_, HashMap<OwnerId, crate::program_tables::RequirementUses>> {
        self.requirement_uses.borrow()
    }

    /// GEN-3: the calls and applications whose `requires` does not hold.
    pub fn rejected_instances(&self) -> Ref<'_, Vec<RejectedInstance>> {
        self.rejected_instances.borrow()
    }

    /// OPS-2: what `==` selects for each part that a structural `==` compares.
    pub fn equalities(&self) -> Ref<'_, Vec<Equality>> {
        self.equalities.borrow()
    }

    /// OPS-2: the parts reported to have no one `==`.
    pub fn reported_parts(&self) -> Ref<'_, ReportedParts> {
        self.reported_parts.borrow()
    }

    /// CTRL-16: the branches that the declaration itself reads.
    pub fn judged_branches(&self) -> Ref<'_, HashSet<Site>> {
        self.judged_branches.borrow()
    }

    /// CTRL-16: the branches that the declaration itself does not select.
    pub fn skipped_branches(&self) -> Ref<'_, HashSet<Site>> {
        self.skipped_branches.borrow()
    }
}

/// The typing of one module, read. A list with an entry for each declaration is in the
/// order of [`Module::declarations`]. The written types, with what typing resolved, are
/// read by [`Module::annotations`], [`Module::annotation`] and [`Module::keyed_annotations`].
impl Module {
    /// CTRL-16: the written types that each pass of a loop has for itself.
    pub fn pass_types(&self) -> &HashMap<OwnerId, Vec<WrittenType>> {
        &self.pass_types
    }

    /// GEN-8: the instances that the `instantiate` declarations ask for.
    pub fn instantiation_requests(&self) -> &[InstantiationRequest] {
        &self.instantiation_requests
    }

    /// The typed body of each declaration that has one.
    pub fn bodies(&self) -> &[Option<Body>] {
        &self.bodies
    }

    /// TST-2: the typed block of each named test.
    pub fn test_bodies(&self) -> &[Option<Body>] {
        &self.test_bodies
    }

    /// UNIT-13: the typed value of each constant.
    pub fn constants(&self) -> &[Option<DefaultExpr>] {
        &self.constants
    }

    /// RUN-1: the typed run statement.
    pub fn run_body(&self) -> Option<&Run> {
        self.run_body.as_ref()
    }

    /// UNIT-14: the typed statements that set the store of the run.
    pub fn store_body(&self) -> Option<&Body> {
        self.store_body.as_ref()
    }

    /// SVC-11: each typed `bind`.
    pub fn bind_bodies(&self) -> &[Option<Body>] {
        &self.bind_bodies
    }

    /// UNIT-8, TYPE-4: the typed defaults of each declaration.
    pub fn defaults(&self) -> &[Vec<Option<DefaultExpr>>] {
        &self.defaults
    }

    /// FN-20: the typed `expect` lines of each declaration.
    pub fn expectations(&self) -> &[crate::hir::Expectations] {
        &self.expectations
    }

    /// GEN-3: the calls of each body that an instance selects for.
    pub fn selecting(&self) -> &[Vec<crate::program_tables::Selecting>] {
        &self.selecting
    }

    /// FN-20: the calls of the `expect` lines that an instance selects for.
    pub fn expect_selecting(&self) -> &[Vec<crate::program_tables::Selecting>] {
        &self.expect_selecting
    }

    /// UNIT-8: the calls of the defaults that an instance selects for.
    pub fn default_selecting(&self) -> &[Vec<crate::program_tables::Selecting>] {
        &self.default_selecting
    }

    /// UNIT-8: the checked body of each anonymous function that is called where it is written.
    pub fn direct_anonymous(&self) -> &[DirectAnonymous] {
        &self.direct_anonymous
    }

    /// What the warning passes ask of the readings.
    pub fn warning_reads(&self) -> Ref<'_, Vec<WarningRead>> {
        self.warning_reads.borrow()
    }

    /// FN-7: for each graph, whether its end can be reached with no result.
    pub fn graph_return_checks(&self) -> &[Option<crate::program_tables::GraphReturnCheck>] {
        &self.graph_return_checks
    }
}

/// Where a typed piece of a module stands. The number is a position in the
/// list of the module that the variant names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Home {
    /// The body of a declaration, in [`Module::declarations`].
    Declaration(usize),
    /// A default: its declaration, and its position among that one's
    /// [`Module::defaults`] (UNIT-8, TYPE-4).
    Default(usize, usize),
    /// The value of a constant, in [`Module::declarations`] (UNIT-13).
    Constant(usize),
    /// The `expect` lines of a declaration, in [`Module::declarations`] (FN-20).
    Expect(usize),
    /// The block of a named test, in [`Module::tests`] (TST-2).
    Test(usize),
    /// A `bind`, in [`Module::binds`] (SVC-11).
    Bind(usize),
    /// The statements that set the store of the run (UNIT-14).
    Store,
    /// The run statement (RUN-1).
    Run,
}

/// What typing made of what stands at a [`Home`].
#[derive(Debug, Clone, Copy)]
pub enum Typed<'a> {
    /// Statements, with their locals.
    Body(&'a Body),
    /// The value of a default or of a constant.
    Value(&'a DefaultExpr),
    /// The `expect` lines of one declaration.
    Expectations(&'a Expectations),
    /// The run statement.
    Run(&'a Run),
}

/// The entries of `list` that are there, each with its position.
fn present<T>(list: &[Option<T>]) -> impl Iterator<Item = (usize, &T)> {
    list.iter()
        .enumerate()
        .filter_map(|(index, entry)| Some((index, entry.as_ref()?)))
}

impl Program {
    /// Every typed body of the program: those of each module
    /// ([`Module::typed`]), and then those of `instances`, which is what
    /// [`Program::instances`] lends. The caller holds that loan, as an
    /// iterator cannot borrow from one that it owns.
    pub fn typed_bodies<'a>(
        &'a self,
        instances: &'a InstanceSet,
    ) -> impl Iterator<Item = &'a Body> {
        self.modules
            .iter()
            .flat_map(|module| module.typed())
            .filter_map(|(_, typed)| match typed {
                Typed::Body(body) => Some(body),
                Typed::Value(_) | Typed::Expectations(_) | Typed::Run(_) => None,
            })
            .chain(instances.instances().iter().map(|instance| instance.body()))
    }
}

impl Module {
    /// Each typed piece of the module once, with its place: the bodies of the
    /// declarations, the tests' blocks, the store's statements, the `bind`s,
    /// the run statement, the constants, the defaults, and the `expect` lines
    /// of each declaration that has any.
    pub fn typed(&self) -> impl Iterator<Item = (Home, Typed<'_>)> {
        // No `..`: a new field does not compile until this walk gives it or
        // leaves it out.
        let Module {
            bodies,
            test_bodies,
            store_body,
            bind_bodies,
            run_body,
            constants,
            defaults,
            expectations,
            // Each is the body of an anonymous function that one of those holds.
            direct_anonymous: _,
            // No typed code.
            path: _,
            application: _,
            files: _,
            declarations: _,
            tests: _,
            prelude_names: _,
            uses: _,
            references: _,
            contextual_type_reports: _,
            default_type_reports: _,
            paired_default_names: _,
            field_name_arguments: _,
            folded_structs: _,
            hidden_callables: _,
            hidden_callable_sites: _,
            hidden_declarations: _,
            decisions: _,
            bindings: _,
            pack_key_loops: _,
            decided: _,
            details: _,
            dependent_packs: _,
            requires: _,
            written: _,
            pass_types: _,
            annotation_keys: _,
            annotation_slots: _,
            application_keys: _,
            delta_inputs: _,
            key_type_inputs: _,
            struct_applications: _,
            instantiation_checks: _,
            served: _,
            instantiation_requests: _,
            call_arguments: _,
            run: _,
            store: _,
            binds: _,
            phases: _,
            sources: _,
            scope: _,
            instantiations: _,
            error_blocks: _,
            error_codes: _,
            accepted_codes: _,
            selecting: _,
            expect_selecting: _,
            default_selecting: _,
            warning_reads: _,
            graph_return_checks: _,
        } = self;
        let store = store_body
            .iter()
            .map(|body| (Home::Store, Typed::Body(body)));
        let run = run_body.iter().map(|run| (Home::Run, Typed::Run(run)));
        let defaults = defaults.iter().enumerate().flat_map(|(declaration, own)| {
            // `move` gives the inner closure its own copy of `declaration`.
            present(own)
                .map(move |(index, value)| (Home::Default(declaration, index), Typed::Value(value)))
        });
        let expectations = expectations
            .iter()
            .enumerate()
            .filter(|(_, expected)| !expected.lines.is_empty())
            .map(|(index, expected)| (Home::Expect(index), Typed::Expectations(expected)));
        present(bodies)
            .map(|(index, body)| (Home::Declaration(index), Typed::Body(body)))
            .chain(present(test_bodies).map(|(index, body)| (Home::Test(index), Typed::Body(body))))
            .chain(store)
            .chain(present(bind_bodies).map(|(index, body)| (Home::Bind(index), Typed::Body(body))))
            .chain(run)
            .chain(
                present(constants)
                    .map(|(index, value)| (Home::Constant(index), Typed::Value(value))),
            )
            .chain(defaults)
            .chain(expectations)
    }

    /// True when `code` is an accepted code of the module: an execution
    /// code of the catalogue, a code of its registry, or one of a module
    /// it imports, directly or through their imports (ERR-16).
    pub fn accepts_code(&self, code: &str) -> bool {
        hgl_diagnostics::catalogue::is_execution(code) || self.accepted_codes.contains(code)
    }

    /// Qualifies a name with this module's path and its named test's
    /// identity when the declaration belongs to a test (TST-1).
    pub fn qualified_declaration_name(&self, name: &str, test_owner: Option<usize>) -> String {
        match test_owner {
            Some(owner) => format!("{}::{}::{name}", self.path, self.tests[owner].name),
            None => format!("{}::{name}", self.path),
        }
    }

    /// True where the body of `declaration` has a call whose candidate
    /// is selected for each instance of the declaration: its candidate
    /// is known only in an instance (`Program::make_instance`), so the
    /// body is written for each.
    pub fn selects_per_instance(&self, declaration: usize) -> bool {
        self.selecting
            .get(declaration)
            .is_some_and(|calls| !calls.is_empty())
    }

    /// True where `declaration` is a source: a temporal function whose
    /// own body has a `yield` (SOURCE-1: "A temporal `fn` whose body has a
    /// `yield` is a source"). A `yield` in an anonymous function inside
    /// it is that function's. An instance of a generic source is one too.
    pub fn is_source(&self, declaration: usize) -> bool {
        self.sources.get(declaration).copied().unwrap_or(false)
    }

    /// The declarations `name` is bound to in the module's scope: none,
    /// one, or the two functions of a temporal and value pair (FN-4).
    pub fn lookup(&self, name: &str) -> impl Iterator<Item = &Declaration> {
        // `into_iter().flatten()` walks the list when the name is bound
        // and nothing when it is not.
        self.scope
            .get(name)
            .into_iter()
            .flatten()
            .map(|&index| &self.declarations[index])
    }

    /// The declarations `name` is bound to in the named test's own scope
    /// (TST-1, FN-4). `test` is its position in [`Module::tests`].
    pub fn lookup_in_test(&self, test: usize, name: &str) -> impl Iterator<Item = &Declaration> {
        self.tests
            .get(test)
            .and_then(|test| test.scope.get(name))
            .into_iter()
            .flatten()
            .map(|&index| &self.declarations[index])
    }

    /// Where the path of an application is written, in the line that
    /// heads its file (UNIT-14). `None` for a module.
    pub fn application_at(&self) -> Option<Location> {
        self.path_at().filter(|_| self.application)
    }

    /// Where the module's or application's path is written, in the line that
    /// heads its first file (UNIT-1, UNIT-14).
    pub fn path_at(&self) -> Option<Location> {
        Some(self.files.first()?.path_at)
    }
}

/// One file of a module.
#[derive(Debug, Clone)]
pub struct ModuleFile {
    /// The file.
    pub file: FileId,
    /// Its part name; `None` for the module's unnamed file.
    pub part: Option<String>,
    /// The names its `use` lines bind. They bind in this file only
    /// (UNIT-2).
    pub imports: Vec<Import>,
    /// UNIT-2: first binding and first alias, indexed into the written list.
    pub(crate) import_indices: HashMap<String, (usize, Option<usize>)>,
    /// The module or application path from the file header (UNIT-14).
    pub(crate) path_at: Location,
    /// The position of the file's header in the body store
    /// (`crate::body::BodyStore::files`).
    pub header: usize,
}

#[cfg(test)]
thread_local! {
    /// UNIT-2: binding candidates read by the resolver through the file index.
    pub(crate) static IMPORT_CANDIDATES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl ModuleFile {
    fn indexed_candidate(&self, index: usize) -> &Import {
        #[cfg(test)]
        IMPORT_CANDIDATES.set(IMPORT_CANDIDATES.get() + 1);
        &self.imports[index]
    }

    /// UNIT-2: keep the first occurrence even when duplicates are diagnosed.
    pub(crate) fn import(&self, name: &str) -> Option<&Import> {
        self.import_indices
            .get(name)
            .map(|&(index, _)| self.indexed_candidate(index))
    }

    /// A qualified name searches only module aliases (UNIT-2).
    pub(crate) fn alias(&self, name: &str) -> Option<&Import> {
        self.import_indices
            .get(name)?
            .1
            .map(|index| self.indexed_candidate(index))
    }
}

/// One name bound by a `use` line.
#[derive(Debug, Clone)]
pub struct Import {
    /// The name bound: an imported declaration's, or an alias.
    pub name: String,
    /// Where the name is written.
    pub at: Location,
    /// What the name is.
    pub kind: ImportKind,
    /// The path of the module imported from, written with dots.
    pub from: String,
    /// Where that path is written.
    pub from_at: Location,
    /// The position of that module in [`Program::modules`]; `None` when
    /// no file names it.
    pub module: Option<usize>,
}

/// A local that takes the name of a module declaration, of a `use` of its
/// file or of a prelude declaration, as resolution bound it (UNIT-12).
#[derive(Debug, Clone)]
pub(crate) struct HiddenDeclaration {
    /// The function, test or statement the local is bound in.
    pub(crate) owner: OwnerId,
    /// The name both have.
    pub(crate) name: Box<str>,
    /// Where the local is bound.
    pub(crate) at: Location,
    /// Where the other is declared, or the `use` that binds it.
    pub(crate) hidden: Location,
    /// True where the other is a function or an operator. A local of a
    /// function type then has `name.hides_function` as its one warning.
    pub(crate) callable: bool,
}

/// The two forms of `use` (UNIT-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportKind {
    /// `use m::{name}`: the name of a public declaration of `m`.
    Selective,
    /// `use m as name`: a qualifier for `name::declaration`.
    Alias,
}

/// What the body of a temporal function describes (FN-2). It follows
/// from the body alone: "Generic selection, target choice, and optimizer
/// decisions cannot change the role."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Phase {
    /// Composition: the function is a graph. Its body describes typed
    /// connections and reads no payload.
    Graph,
    /// Runtime: the function is a node. Its body holds state and hooks
    /// that run when the node is evaluated.
    Node,
}

impl Phase {
    /// `graph` or `node`.
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Graph => "graph",
            Phase::Node => "node",
        }
    }
}

/// The two roles of a function (FN-1). A temporal and a value function
/// may share a name (FN-4); two of one role may not (UNIT-5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    /// `fn`: temporal inputs and a temporal result.
    Temporal,
    /// `const fn`: ordinary values.
    Value,
}

impl Role {
    /// `temporal` or `value`.
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Temporal => "temporal",
            Role::Value => "value",
        }
    }
}

/// The option every interface has and none declares (SVC-3 item 1).
pub const INTERFACE_PATH: &str = "path";

/// The option every channel has and none declares (SVC-47): each tick of
/// what it is given is a reset.
pub const CHANNEL_RESET: &str = "reset";

/// The one configuration parameter a `request` declares (SVC-7 item 4).
pub const REQUEST_TIMEOUT: &str = "timeout";

/// The kind of an interface: the word its declaration begins with
/// (SVC-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterfaceKind {
    /// `feed`: one output that every client reads (SVC-4).
    Feed,
    /// `subscribe`: a stream for each key (SVC-5).
    Subscribe,
    /// `request`: a request and its reply (SVC-6).
    Request,
    /// `publish`: a stream of each client, with no output (SVC-50).
    Publish,
    /// `channel`: a link to what is outside a run (SVC-13).
    Channel,
}

impl InterfaceKind {
    /// The kind `word` names, or `None` for another word.
    pub(crate) fn of(word: &str) -> Option<InterfaceKind> {
        Some(match word {
            "feed" => InterfaceKind::Feed,
            "subscribe" => InterfaceKind::Subscribe,
            "request" => InterfaceKind::Request,
            "publish" => InterfaceKind::Publish,
            "channel" => InterfaceKind::Channel,
            _ => return None,
        })
    }

    /// The word that names the kind.
    pub fn as_str(self) -> &'static str {
        match self {
            InterfaceKind::Feed => "feed",
            InterfaceKind::Subscribe => "subscribe",
            InterfaceKind::Request => "request",
            InterfaceKind::Publish => "publish",
            InterfaceKind::Channel => "channel",
        }
    }
}

/// What a declaration is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclarationKind {
    /// `fn` or `const fn`.
    Function(Role),
    /// GEN-39a: a graph function with candidates and an optional default block.
    Dispatch,
    /// MESH-1: a temporal computation by key.
    Mesh,
    /// `native fn` or `native const fn` with no body: the shared
    /// declaration (NATIVE-3).
    NativeFunction(Role),
    /// `native fn` or `native const fn` with a contract body: an
    /// implementation part. It completes the declaration of its name and
    /// role (NATIVE-2) and binds no name of its own.
    NativeImplementation(Role),
    /// `operator`.
    Operator,
    /// `impl fn` or `impl const fn`: a temporal or a value candidate of
    /// the operator it names (GEN-4). It binds no name of its own
    /// (UNIT-12). The operator is filled in once it is found.
    Implementation(Role, Option<OperatorRef>),
    /// `native impl fn` or `native impl const fn` with no body: a
    /// candidate whose body a provider supplies (NATIVE-1).
    NativeCandidate(Role, Option<OperatorRef>),
    /// The same with a contract body: an implementation part. It
    /// completes a native candidate of its name and role (NATIVE-2).
    NativeCandidateImplementation(Role),
    /// `struct`.
    Struct,
    /// `enum`.
    Enum,
    /// `native type`.
    NativeType,
    /// `const name: T = expression`: a constant (UNIT-13).
    Constant,
    /// An interface (SVC-2). To its callers it is a temporal function
    /// with no body (SVC-3 item 5, SVC-3a).
    Interface(InterfaceKind),
    /// `adaptor` (SVC-10). It is no function: only a `bind` names it.
    Adaptor,
    /// `native adaptor` with no body: the shared declaration (SVC-30).
    NativeAdaptor,
    /// `native adaptor` with a contract body: a part's implementation. It
    /// completes the native adaptor of its name (SVC-30 item 4) and binds
    /// no name of its own.
    NativeAdaptorImplementation,
}

impl DeclarationKind {
    /// GEN-4a.4 extends HGL implementations to dispatch and mesh. NATIVE-1
    /// still gives a native candidate an operator as its target.
    pub fn takes_candidate(self, candidate: Self) -> bool {
        self == Self::Operator
            || self.chooses_per_program() && matches!(candidate, Self::Implementation(..))
    }

    /// GEN-39d, GEN-40: a call names the public declaration alone, and each
    /// program has a table of the implementations that it can choose.
    pub fn chooses_per_program(self) -> bool {
        matches!(self, Self::Dispatch | Self::Mesh)
    }

    /// The kind of an interface (SVC-2), or `None` for what is none.
    pub fn interface(self) -> Option<InterfaceKind> {
        match self {
            DeclarationKind::Interface(kind) => Some(kind),
            _ => None,
        }
    }

    /// True for an adaptor's declaration, HGL or native: what a `bind`
    /// names (SVC-11).
    pub fn is_adaptor(self) -> bool {
        matches!(
            self,
            DeclarationKind::Adaptor | DeclarationKind::NativeAdaptor
        )
    }

    /// True for what an `instantiate` item can name (GEN-8): an operator, or a
    /// function that binds its name. An interface has no candidates.
    pub fn instantiates(self) -> bool {
        self == Self::Operator || self.binding_role().is_some() && self.interface().is_none()
    }

    /// The declaration's role, when it is a function that binds its
    /// name, or an interface, which is called as a temporal function
    /// (SVC-3).
    pub fn binding_role(self) -> Option<Role> {
        match self {
            DeclarationKind::Function(role) | DeclarationKind::NativeFunction(role) => Some(role),
            DeclarationKind::Mesh | DeclarationKind::Dispatch | DeclarationKind::Interface(_) => {
                Some(Role::Temporal)
            }
            _ => None,
        }
    }

    /// True when the declaration binds its name in the module's scope.
    /// An operator's candidate and a native implementation attach to
    /// another declaration instead.
    pub fn binds_name(self) -> bool {
        !matches!(
            self,
            DeclarationKind::Implementation(..)
                | DeclarationKind::NativeImplementation(_)
                | DeclarationKind::NativeCandidate(..)
                | DeclarationKind::NativeCandidateImplementation(_)
                | DeclarationKind::NativeAdaptorImplementation
        )
    }

    /// The role of a function, whatever its form: `None` for an
    /// operator, which has none (FN-1), and for what is no function.
    pub fn role(self) -> Option<Role> {
        match self {
            DeclarationKind::Function(role)
            | DeclarationKind::NativeFunction(role)
            | DeclarationKind::NativeImplementation(role)
            | DeclarationKind::Implementation(role, _)
            | DeclarationKind::NativeCandidate(role, _)
            | DeclarationKind::NativeCandidateImplementation(role) => Some(role),
            DeclarationKind::Mesh | DeclarationKind::Dispatch | DeclarationKind::Interface(_) => {
                Some(Role::Temporal)
            }
            _ => None,
        }
    }

    /// The role of a declaration whose body is a function's, written in HGL:
    /// a function, a mesh, a dispatch or an operator's HGL candidate. `None`
    /// for a native one, whose body is a contract (NATIVE-3), for an adaptor,
    /// which is no function (SVC-10), and for what has no body.
    pub fn body_role(self) -> Option<Role> {
        match self {
            DeclarationKind::Function(role) | DeclarationKind::Implementation(role, _) => {
                Some(role)
            }
            DeclarationKind::Mesh | DeclarationKind::Dispatch => Some(Role::Temporal),
            _ => None,
        }
    }

    /// What the declaration is to one who names it, with its article:
    /// `a function`, `an operator`.
    pub fn article(self) -> &'static str {
        match self {
            DeclarationKind::Function(_) | DeclarationKind::NativeFunction(_) => "a function",
            DeclarationKind::Dispatch => "a dispatch",
            DeclarationKind::Mesh => "a mesh",
            DeclarationKind::Operator => "an operator",
            DeclarationKind::NativeImplementation(_)
            | DeclarationKind::Implementation(..)
            | DeclarationKind::NativeCandidate(..)
            | DeclarationKind::NativeCandidateImplementation(_)
            | DeclarationKind::NativeAdaptorImplementation => "an implementation",
            DeclarationKind::Struct | DeclarationKind::Enum | DeclarationKind::NativeType => {
                "a type"
            }
            DeclarationKind::Constant => "a constant",
            DeclarationKind::Interface(_) => "an interface",
            DeclarationKind::Adaptor | DeclarationKind::NativeAdaptor => "an adaptor",
        }
    }

    /// For a candidate of an operator, HGL or native: its role and the
    /// operator it was found to name (GEN-4).
    pub fn candidate(self) -> Option<(Role, Option<OperatorRef>)> {
        match self {
            DeclarationKind::Implementation(role, operator)
            | DeclarationKind::NativeCandidate(role, operator) => Some((role, operator)),
            _ => None,
        }
    }

    /// A few words for messages and listings: `temporal function`,
    /// `struct`.
    pub fn describe(self) -> String {
        match self {
            DeclarationKind::Function(role) => format!("{} function", role.as_str()),
            DeclarationKind::NativeFunction(role) => {
                format!("native {} function", role.as_str())
            }
            DeclarationKind::NativeImplementation(role) => {
                format!("native {} implementation", role.as_str())
            }
            DeclarationKind::Dispatch => "dispatch".to_string(),
            DeclarationKind::Mesh => "mesh".to_string(),
            DeclarationKind::Operator => "operator".to_string(),
            DeclarationKind::Implementation(role, _) => {
                format!("{} operator implementation", role.as_str())
            }
            DeclarationKind::NativeCandidate(role, _) => {
                format!("native {} operator implementation", role.as_str())
            }
            DeclarationKind::NativeCandidateImplementation(role) => {
                format!("native {} operator implementation part", role.as_str())
            }
            DeclarationKind::Struct => "struct".to_string(),
            DeclarationKind::Enum => "enum".to_string(),
            DeclarationKind::NativeType => "native type".to_string(),
            DeclarationKind::Constant => "constant".to_string(),
            DeclarationKind::Interface(kind) => kind.as_str().to_string(),
            DeclarationKind::Adaptor => "adaptor".to_string(),
            DeclarationKind::NativeAdaptor => "native adaptor".to_string(),
            DeclarationKind::NativeAdaptorImplementation => {
                "native adaptor implementation".to_string()
            }
        }
    }
}

/// Where an operator is declared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OperatorRef {
    /// The position of its module in [`Program::modules`].
    pub module: usize,
    /// The position of the operator in that module's
    /// [`Module::declarations`].
    pub declaration: usize,
}

/// One declaration of a module.
#[derive(Debug, Clone)]
pub struct Declaration {
    /// Its name. For an `impl fn`, the name of the operator it
    /// implements.
    pub name: String,
    /// Where the name is written.
    pub at: Location,
    /// What it is.
    pub kind: DeclarationKind,
    /// True when the declaration is marked `export` (UNIT-3).
    pub exported: bool,
    /// True for a declaration in the module's test scope or a named test's own scope (TST-1).
    pub test_only: bool,
    /// The position in [`Module::tests`] of the named test that declares it (TST-1).
    /// A declaration from an unnamed context has no individual test owner.
    pub test_owner: Option<usize>,
    /// The position of its file in [`Module::files`].
    pub file: usize,
    /// The whole written range, recorded before analysis.
    pub(crate) span: Span,
    /// The declaration's owner in the body store (#1254), whose site
    /// index finds what is written at a span (#1469). A stand-in has the
    /// owner of what it reads: a test's, a store or run statement's, an
    /// `instantiate` item's. `None` for a stand-in for a written query
    /// that no declaration or `instantiate` item holds.
    pub owner: Option<OwnerId>,
}

impl Declaration {
    /// The byte span the whole declaration covers in its source file.
    pub fn span(&self) -> Span {
        self.span
    }

    /// An implementation inherits the public operator's configuration defaults
    /// (GEN-6). Only their defining declaration owns the open generic calls.
    pub fn declares_default(&self, default: &DefaultExpr) -> bool {
        let at = default.value.at;
        let span = self.span;
        at.file == self.at.file && span.start <= at.span.start && at.span.end <= span.end
    }

    /// True when another module may import the declaration (UNIT-3).
    pub fn is_public(&self) -> bool {
        self.exported
    }

    /// The owner of an actual declaration. A cold query supplies its own root.
    /// The source owner assigned during declaration collection.
    pub fn typing_owner(&self) -> OwnerId {
        // Typing only runs on analysed programs: a declaration without its
        // owner is a broken builder/reader invariant (#1555).
        self.owner
            .expect("a typing read must have its written body, owner and site")
    }

    /// A temporal function named `name` that stands in for what is no
    /// declaration and is read as a graph's body is: a test (TST-3), a
    /// run statement (RUN-1), or an application's store statements
    /// (UNIT-14). `file` is the position of its file in
    /// [`Module::files`]; `test_only` is true for a test.
    pub fn stand_in(
        name: &str,
        at: Location,
        file: usize,
        span: Span,
        owner: Option<OwnerId>,
        test_only: bool,
    ) -> Declaration {
        Declaration {
            name: name.to_string(),
            at,
            kind: DeclarationKind::Function(Role::Temporal),
            exported: false,
            test_only,
            test_owner: None,
            file,
            span,
            owner,
        }
    }
}

/// One named test.
#[derive(Debug, Clone)]
pub struct Test {
    /// Its name, or the declaration and ordinal of a documentation example.
    pub name: String,
    /// Whether the test comes from a documentation fence (SDOC-9).
    pub documentation_example: bool,
    /// True for an integration test (TST-17): one that may run in real
    /// time, and "is run only when it is asked for".
    pub integration: bool,
    /// The time limit `@timeout(5s)` gives an integration test, in
    /// microseconds (TST-17: "the duration `@timeout(5s)` gives on the
    /// line before it, or one minute where none is written"). `None`
    /// where none is written, and where what is written is no valid
    /// duration, which the lexer has reported.
    pub timeout: Option<i64>,
    /// Where the name or opening documentation fence is written.
    pub at: Location,
    /// The position of its file in [`Module::files`].
    pub file: usize,
    /// The whole written range, recorded before analysis.
    pub(crate) span: Span,
    /// The test's owner in the body store (#1254).
    pub owner: OwnerId,
    /// Names private to this test, as positions in the module's declarations.
    pub(crate) scope: HashMap<String, Vec<usize>>,
}

impl Test {
    /// The byte span the whole test covers in its source file.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// A statement an application sets its run's store with, as it is
/// written (UNIT-14).
#[derive(Debug, Clone)]
pub struct StoreStatement {
    /// Where the statement starts.
    pub at: Location,
    /// The position of its file in [`Module::files`].
    pub file: usize,
    /// The whole written range, recorded before analysis.
    pub(crate) span: Span,
    /// The statement's owner in the body store (#1254).
    pub owner: OwnerId,
    /// What starts the application supplied it, and the application does
    /// not write it (`ParsedFile::supplied_configuration`, RUN-6).
    pub(crate) supplied: bool,
}

impl StoreStatement {
    /// The byte span the statement covers in its source file.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// A `bind`, as it is written (SVC-11).
#[derive(Debug, Clone)]
pub struct BindStatement {
    /// Where the statement starts.
    pub at: Location,
    /// The position of its file in [`Module::files`].
    pub file: usize,
    /// The test it binds for, by its position in [`Module::tests`];
    /// `None` for an application's (SVC-11 item 2).
    pub test: Option<usize>,
    /// The whole written range, recorded before analysis.
    pub(crate) span: Span,
    /// The statement's owner in the body store.
    pub owner: OwnerId,
}

impl BindStatement {
    /// The byte span the statement covers in its source file.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// An application's run statement, as it is written.
#[derive(Debug, Clone)]
pub struct RunStatement {
    /// Where its word, `run` or `eval`, is written.
    pub at: Location,
    /// The position of its file in [`Module::files`].
    pub file: usize,
    /// The whole written range, recorded before analysis.
    pub(crate) span: Span,
    /// The statement's owner in the body store (#1254).
    pub owner: OwnerId,
}

impl RunStatement {
    /// The byte span the statement covers in its source file.
    pub fn span(&self) -> Span {
        self.span
    }
}

/// One error code declared in a module's `errors` block (ERR-16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorCode {
    /// The code string the literal gives.
    pub code: String,
    /// Its position in the module's `files` (its part).
    pub file: usize,
    /// Where the code literal is written.
    pub at: Location,
}

/// One use of a name, and what it is bound to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameUse {
    /// The name.
    pub name: String,
    /// Where it is used.
    pub at: Location,
    /// What it is bound to.
    pub binding: Binding,
    /// Whether this use is in a documentation example or one of its helpers (SDOC-9).
    pub(crate) documentation_example: bool,
}

/// What a name is bound to (UNIT-10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Binding {
    /// A binding of the declaration the use stands in: a local, a
    /// parameter, a generic parameter.
    Local {
        /// Where it is declared.
        at: Location,
        /// What declares it.
        kind: LocalKind,
    },
    /// Declarations of a module: the use's own, or one it imports from.
    /// One declaration, or the two of a temporal and value pair (FN-4).
    Declarations {
        /// The position of the module in [`Program::modules`].
        module: usize,
        /// The positions of the declarations in its
        /// [`Module::declarations`].
        declarations: Vec<usize>,
    },
}

/// What declares a binding inside a declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalKind {
    /// `let`.
    Let,
    /// `var`.
    Var,
    /// `state`.
    State,
    /// `cache`.
    Cache,
    /// `inject`, with the capability it binds (TIME-8).
    Inject(Injectable),
    /// The names of a `for` pattern.
    Iteration,
    /// A parameter of a function, or of an anonymous function.
    Parameter,
    /// A generic parameter, or the name an `each ... in` constraint
    /// binds.
    GenericParameter,
    /// The key bound by `each` or `any` over `arg_keys(Ps)` (GEN-17).
    PackKey,
    /// The iteration binding of a pack comprehension over `arg_keys(Ps)` (FN-19).
    PackIterationKey,
}

impl LocalKind {
    /// The capability an `inject` binds, or `None` for any other
    /// binding.
    pub fn injected(self) -> Option<Injectable> {
        match self {
            LocalKind::Inject(injectable) => Some(injectable),
            _ => None,
        }
    }

    /// FN-14: whether an anonymous function may capture this binding.
    pub fn capture_allowed(self) -> bool {
        matches!(
            self,
            Self::Parameter
                | Self::GenericParameter
                | Self::Let
                | Self::Iteration
                | Self::PackIterationKey
        )
    }

    /// A few words for messages: `a parameter`, `a \`var\``.
    pub fn describe(self) -> &'static str {
        match self {
            LocalKind::Let => "a `let`",
            LocalKind::Var => "a `var`",
            LocalKind::State => "a `state`",
            LocalKind::Cache => "a `cache`",
            LocalKind::Inject(_) => "an injected capability",
            LocalKind::Iteration => "an iteration binding",
            LocalKind::Parameter => "a parameter",
            LocalKind::GenericParameter => "a generic parameter",
            LocalKind::PackKey | LocalKind::PackIterationKey => "a pack key",
        }
    }
}

/// A named pack declared for a function parameter, `...{As for f without key}` (FN-8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependentPack {
    /// The parameter taking the function that these arguments are for.
    pub function: Location,
    /// The generic value parameters that supply exclusions, in written order.
    pub without: Vec<Location>,
}

/// What a `name<...>(...)` that reads two ways was decided to be
/// (GEN-14). The parser guesses a constructor; the analyser confirms the
/// guess when `name` is a generic type, function or operator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision {
    /// Where the node starts.
    pub at: Location,
    /// `Some(true)`: generic arguments and a call's arguments, of a
    /// generic type's constructor or of a generic function or operator
    /// (GEN-8). `Some(false)`: comparisons. `None`: `name` is left for
    /// the prelude, so it is not known which.
    pub constructor: Option<bool>,
}

/// A name nothing binds. See [`Module::prelude_names`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreludeName {
    /// The name.
    pub name: String,
    /// Where it is used.
    pub at: Location,
}

#[cfg(test)]
mod tests {
    use hgl_diagnostics::Diagnostics;

    use super::*;

    /// Each method gives the field of its name: the same place in memory, not an
    /// equal value.
    macro_rules! reads {
        ($of:ident, field: $($name:ident),*) => {
            $(assert!(std::ptr::eq($of.$name(), &$of.$name), stringify!($name));)*
        };
        ($of:ident, slice: $($name:ident),*) => {
            $(assert!(std::ptr::eq($of.$name(), $of.$name.as_slice()), stringify!($name));)*
        };
        // Both are there, so a method that always gives `None` fails.
        ($of:ident, option: $($name:ident),*) => {
            $(assert!(
                $of.$name()
                    .zip($of.$name.as_ref())
                    .is_some_and(|(read, field)| std::ptr::eq(read, field)),
                stringify!($name)
            );)*
        };
        ($of:ident, cell: $($name:ident),*) => {
            $(assert!(std::ptr::eq(&*$of.$name(), &*$of.$name.borrow()), stringify!($name));)*
        };
    }

    #[test]
    fn each_typing_field_of_a_program_is_read_by_its_method() {
        let program = Program::default();
        reads!(program, field:
            deferred_type_fits, callback_phase_bodies, graph_sources,
            deferred_list_sizes, generic_field_loops, layout_queries,
            comparisons, const_demands, changing_store_slots,
            generic_store_bodies, generic_payload_bodies
        );
        reads!(program, slice: dispatch_tables, instance_sites);
        reads!(program, cell:
            selected_store_routes, store_input_contexts, selected_const_demands,
            instance_set, given_entries, requirement_uses, rejected_instances,
            equalities, reported_parts, judged_branches, skipped_branches
        );
        // Its name is taken by a method of the analyser.
        let deferred = program.all_deferred_uses();
        assert!(std::ptr::eq(&*deferred, &*program.deferred_uses.borrow()));
        assert_eq!(program.witness_paths(), None);
    }

    /// GEN-10b: an allowance used exactly differs from one that a path beyond
    /// it was asked of.
    #[test]
    fn the_witness_counter_tells_a_used_allowance_from_an_overrun() {
        let program = Program::default();
        let limit = TEST_WITNESS_LIMIT.replace(2);
        {
            let _allowance = WitnessAllowance::enter(&program);
            assert_eq!(program.witness_paths(), Some(WitnessPaths::Left(2)));
            assert!(program.start_witness_path());
            assert!(program.start_witness_path());
            assert_eq!(program.witness_paths(), Some(WitnessPaths::Left(0)));
            assert!(!program.start_witness_path());
            assert_eq!(program.witness_paths(), Some(WitnessPaths::PastLimit));
        }
        assert_eq!(program.witness_paths(), None);
        TEST_WITNESS_LIMIT.set(limit);
    }

    #[test]
    fn each_typing_field_of_a_module_is_read_by_its_method() {
        let store = crate::body::test_inputs::store("module m\n");
        let mut program = crate::assemble::assemble(&store, &[], &mut Diagnostics::new());
        let module = &mut program.modules[0];
        // An empty list has no memory of its own, so lists of one type are filled.
        let body = Body {
            locals: Vec::new(),
            statements: Vec::new(),
        };
        for bodies in [
            &mut module.bodies,
            &mut module.test_bodies,
            &mut module.bind_bodies,
        ] {
            *bodies = vec![Some(body.clone())];
        }
        for calls in [
            &mut module.selecting,
            &mut module.expect_selecting,
            &mut module.default_selecting,
        ] {
            *calls = vec![Vec::new()];
        }
        module.store_body = Some(body);
        let at = module.files[0].path_at;
        module.run_body = Some(Run {
            real_time: false,
            locals: Vec::new(),
            call: crate::hir::Expr::unsettled(
                crate::hir::ExprKind::Literal(crate::hir::Value::Null),
                Type::Unknown,
                at,
            ),
            at,
        });
        module.written = vec![WrittenType {
            at,
            ty: Type::Signal,
        }];
        module.resolve_annotation(0, Type::TypeValue);

        let module = &program.modules[0];
        reads!(module, field: pass_types);
        reads!(module, slice:
            instantiation_requests, bodies, test_bodies, constants, bind_bodies,
            defaults, expectations, selecting, expect_selecting,
            default_selecting, direct_anonymous, graph_return_checks
        );
        reads!(module, cell: warning_reads);
        reads!(module, option: run_body, store_body);
        // TYPE-18: the type that typing resolved.
        let written: Vec<_> = module.annotations().map(|written| &written.ty).collect();
        assert_eq!(written, [&Type::TypeValue]);
    }

    /// Each kind of declaration, with its role as a name, its role as a body
    /// and what it is called.
    #[test]
    fn each_kind_of_declaration_has_its_roles_and_its_article() {
        use DeclarationKind::*;
        use Role::{Temporal, Value};
        let (temporal, value) = (Some(Temporal), Some(Value));
        let table = [
            (Function(Temporal), temporal, temporal, "a function"),
            (Function(Value), value, value, "a function"),
            (Dispatch, temporal, temporal, "a dispatch"),
            (Mesh, temporal, temporal, "a mesh"),
            (NativeFunction(Temporal), temporal, None, "a function"),
            (NativeFunction(Value), value, None, "a function"),
            (
                NativeImplementation(Temporal),
                None,
                None,
                "an implementation",
            ),
            (Operator, None, None, "an operator"),
            (
                Implementation(Temporal, None),
                None,
                temporal,
                "an implementation",
            ),
            (
                Implementation(Value, None),
                None,
                value,
                "an implementation",
            ),
            (
                NativeCandidate(Temporal, None),
                None,
                None,
                "an implementation",
            ),
            (
                NativeCandidateImplementation(Value),
                None,
                None,
                "an implementation",
            ),
            (Struct, None, None, "a type"),
            (Enum, None, None, "a type"),
            (NativeType, None, None, "a type"),
            (Constant, None, None, "a constant"),
            (
                Interface(InterfaceKind::Feed),
                temporal,
                None,
                "an interface",
            ),
            (Adaptor, None, None, "an adaptor"),
            (NativeAdaptor, None, None, "an adaptor"),
            (NativeAdaptorImplementation, None, None, "an implementation"),
        ];
        // The roles of one kind are one variant.
        let variants: HashSet<_> = table
            .iter()
            .map(|(kind, ..)| std::mem::discriminant(kind))
            .collect();
        assert_eq!(variants.len(), 17);
        for (kind, binding, body, article) in table {
            assert_eq!(kind.binding_role(), binding, "{kind:?}");
            assert_eq!(kind.body_role(), body, "{kind:?}");
            assert_eq!(kind.article(), article, "{kind:?}");
        }
    }

    /// A module with one of each home gives each once, and a place with
    /// nothing typed gives none.
    #[test]
    fn a_module_gives_each_typed_piece_once() {
        let store = crate::body::test_inputs::store("module m\n");
        let mut program = crate::assemble::assemble(&store, &[], &mut Diagnostics::new());
        let module = &mut program.modules[0];
        assert_eq!(module.typed().count(), 0);

        let at = module.files[0].path_at;
        let value = |number: i64| {
            crate::hir::Expr::unsettled(
                crate::hir::ExprKind::Literal(crate::hir::Value::Int(number)),
                Type::Unknown,
                at,
            )
        };
        // Each piece holds a number of its own, so that it is known again.
        let body = |number| Body {
            locals: Vec::new(),
            statements: vec![crate::hir::Stmt::Expr(value(number))],
        };
        let default = |number| DefaultExpr {
            value: value(number),
            locals: Vec::new(),
        };
        module.bodies = vec![None, Some(body(0))];
        module.test_bodies = vec![Some(body(1)), None];
        module.store_body = Some(body(2));
        module.bind_bodies = vec![None, None, Some(body(3))];
        module.run_body = Some(Run {
            real_time: false,
            locals: Vec::new(),
            call: value(4),
            at,
        });
        module.constants = vec![Some(default(5)), None];
        module.defaults = vec![Vec::new(), vec![None, Some(default(6))]];
        module.expectations = vec![
            Expectations::default(),
            Expectations {
                lines: vec![crate::hir::Expectation {
                    condition: value(7),
                    written: String::new(),
                    code: String::new(),
                    at,
                }],
                locals: Vec::new(),
            },
        ];
        let number = |expr: &crate::hir::Expr| match expr.kind {
            crate::hir::ExprKind::Literal(crate::hir::Value::Int(number)) => number,
            _ => panic!("a number was put there"),
        };
        let first = |body: &Body| match &body.statements[..] {
            [crate::hir::Stmt::Expr(expr)] => number(expr),
            _ => panic!("one expression was put there"),
        };
        let module = &program.modules[0];
        let found: Vec<_> = module
            .typed()
            .map(|(home, typed)| {
                let held = match typed {
                    Typed::Body(body) => first(body),
                    Typed::Value(value) => number(&value.value),
                    Typed::Expectations(expected) => number(&expected.lines[0].condition),
                    Typed::Run(run) => number(&run.call),
                };
                (home, held)
            })
            .collect();
        assert_eq!(
            found,
            [
                (Home::Declaration(1), 0),
                (Home::Test(0), 1),
                (Home::Store, 2),
                (Home::Bind(2), 3),
                (Home::Run, 4),
                (Home::Constant(0), 5),
                (Home::Default(1, 1), 6),
                (Home::Expect(1), 7),
            ]
        );
        let bodies: Vec<_> = program
            .typed_bodies(&program.instances())
            .map(first)
            .collect();
        assert_eq!(bodies, [0, 1, 2, 3]);
    }
}
