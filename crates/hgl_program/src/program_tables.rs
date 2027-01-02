//! The tables [`Program`](crate::Program) keeps for the passes: their stored data and its
//! accessors, beside the program in the model (layer 3 of
//! `docs/architecture/analyser-layers.md`). The pass that fills a table
//! keeps the logic that fills and reads it; this module only says what
//! is stored, so the model names no pass (hgl-compiler#2016, stage 3 of
//! #1951).

use crate::Program;
use crate::apart::Table;
use crate::instance_set::{ConstInput, TypeKey};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, OnceLock, RwLock};

use hgl_diagnostics::Location;

use crate::body::{BodyStore, OwnerId, Site, TokenSite, Use, walk};
use crate::hir::{self, Answer, BinaryOperator, Callee, Expr, Form, PackInput};
use crate::program::{Binding, OperatorRef};
use crate::types::{Argument, ConstantValue, Detail, FunctionType, Type};

// Const inputs (FN-1, TIME-12 proposed): filled by `const_inputs`.

type Declaration = (usize, usize);
/// A parameter of a declaration, by position.
type Slot = (Declaration, usize);

/// The ordinary const slots a compile-time check reads, by declaration
/// ([`Program::const_demands`](crate::Program::const_demands)).
pub type Demands = HashMap<Declaration, BTreeMap<usize, Demand>>;

/// The `const` slots of a cycle whose key can differ between its calls
/// (TIME-12, proposed: "Where a function calls itself, directly or through other
/// functions, and the key can differ between the calls on the way round
/// ... the call that uses it fails with that code as it is evaluated"):
/// those its calls change, exchange or give anew. "A key handed round
/// unchanged is as fixed as in a function that does not call itself."
pub type ChangingSlots = HashSet<Slot>;

/// Store proofs are keyed without key values, so changing strings never
/// create more instances. `None` also guards a proof currently being read.
pub(crate) type StoreRoutes = Table<HashMap<RouteKey, Option<StoreRoute>>>;

/// A call route, and the test candidates in view.
pub type RouteKey = (String, Option<crate::TestCandidateScope>);

/// The store-key slots one concrete call route proves fixed, and those
/// it changes (TIME-12, proposed).
#[derive(Clone, Debug)]
pub struct StoreRoute {
    /// The slots the route proves fixed.
    pub fixed: HashSet<usize>,
    /// The slots the route changes.
    pub changing: HashSet<usize>,
}

/// Lexical provenance survives when an instance replaces a parameter read
/// with a literal at the original read's source location.
#[derive(Clone, Debug, Default)]
pub struct StoreInputContext {
    /// Where the checked callable declares its `const` parameters.
    pub parameters: HashSet<Location>,
    /// Where it declares those of them this call route fixes.
    pub fixed: HashSet<Location>,
}

/// Selected value calls or the resolved demand for a generic instance and slot.
pub(crate) type SelectedDemands = Table<HashMap<InstanceSlot, SelectedDemand>>;

/// An instance, by its key and test candidates, and one of its slots.
pub type InstanceSlot = (String, Option<crate::TestCandidateScope>, usize);

/// A call to follow: its callee, the entries it gives a pack, and the slot.
pub(crate) type FollowedCall = (Callee, Option<Vec<PackInput>>, usize);

/// What a selected call demands of a slot: read or not, or the calls
/// still to follow.
#[derive(Clone, Debug)]
pub enum SelectedDemand {
    /// Whether the slot is read.
    Read(bool),
    /// The calls that decide it. Cached on Program, which can move
    /// between threads after analysis.
    Calls(Arc<[FollowedCall]>),
}

/// A deferred operator can select a body that only uses this value at run time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Demand {
    /// A key may be compared during source checking when its value is known.
    StoreKey,
    /// Read only where a deferred operator selects the body that reads it.
    IfSelected,
    /// Always read.
    Always,
}

// Obligations (GEN-7): filled by `obligations`.

/// The GEN-7 instance entry an obligation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Entry {
    /// I1: the candidate of a use of an operator, selected with the
    /// instance's types and candidates (GEN-5, TST-1).
    Select,
    /// I2: what the selected candidate, or a function the instance is
    /// given, asks of the call (FN-15, FN-17, FN-20).
    Asks,
    /// I3: the type a selected candidate gives, and each use the body
    /// makes of it.
    ResultUse,
    /// I4: a body that gives no result, a type parameter bound to none
    /// (GEN-1).
    NoResult,
    /// I5: a constant index of a fixed-size list, where a generic value
    /// parameter decides the size or the index (GEN-21).
    ConstantIndex,
    /// I6: what a generic argument unrolls or selects (CTRL-15, CTRL-16).
    Pass,
    /// I8: a rule that rejects for the value of a constant, where a
    /// generic argument decides it (UNIT-13).
    ValueCheck,
    /// I9: a hook reads a member of a delta whose layout may change.
    DeltaMember,
    /// I11, and I9 of a read: what the body does with a type parameter
    /// bound to `signal` (TYPE-12, TYPE-16).
    Signal,
}

impl Entry {
    /// The entry's name in GEN-7's list.
    pub fn name(self) -> &'static str {
        match self {
            Entry::Select => "I1",
            Entry::Asks => "I2",
            Entry::ResultUse => "I3",
            Entry::NoResult => "I4",
            Entry::ConstantIndex => "I5",
            Entry::Pass => "I6",
            Entry::ValueCheck => "I8",
            Entry::DeltaMember => "I9",
            Entry::Signal => "I11",
        }
    }
}

/// Which input of an instance makes an obligation need a reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Need {
    /// Every instance.
    Always,
    /// An instance seen with a test's candidates (TST-1).
    TestScope,
    /// An instance given a function at a parameter of function type (FN-17).
    Functions,
    /// An instance whose generic arguments bind a type parameter to none.
    NoResult,
    /// An instance whose generic arguments bind a type parameter to
    /// `signal` (TYPE-12).
    Signal,
    /// An instance whose generic arguments bind a type parameter to no
    /// ordinary value type, whose `?` marks omission (TYPE-14, TYPE-16a).
    Omission,
    /// An instance given the entries its forwarded packs hold (FN-19).
    PackEntries,
    /// An instance given the const inputs a check reads (FN-1).
    Constants,
    /// An instance with generic arguments.
    Generics,
    /// An instance whose concrete signature gives a node's endpoint read
    /// a shape its admission depends on (TIME-1, ERR-14, TYPE-11).
    EndpointShape,
    /// No reading of the body: an `expect` line's use, which every
    /// instance discharges as it reads its lines again (FN-20,
    /// `Program::checked_instance`).
    Lines,
}

/// One thing a declaration leaves to its instances: the entry, where in
/// the declaration it is, and which instances must read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Obligation {
    /// GEN-7: the source of the check. Whole-body facts use the body
    /// root, or the owner alone for a declaration with no body root.
    pub origin: (OwnerId, Option<Use>),
    /// GEN-7's entry.
    pub entry: Entry,
    /// The place in the declaration: the use, or the declaration where
    /// the fact is the body's as a whole.
    pub at: Location,
    /// Which instances must read it.
    pub need: Need,
}

/// GEN-16i: what the reading of a body where it is declared says of the
/// named operator requirements its declaration states.
#[derive(Debug, Clone, Default)]
pub struct RequirementUses {
    /// The requirements credited with a use, by their positions in the declaration.
    pub stated: std::collections::HashSet<usize>,
    /// Requirements passed over because another requirement matched a use's options.
    pub other_options: std::collections::HashSet<usize>,
    /// The uses of an operator of which it is known which requirements state
    /// them, or that none does: by the operator and where the first operand
    /// is written, or the operator's name where it is given as a function.
    pub judged: std::collections::HashSet<((usize, usize), Location)>,
    /// The requirement that states the call of another operator, by the
    /// position of the one that call's candidate asks for (GEN-7b,
    /// condition 6). The first such call stands.
    pub asked: std::collections::HashMap<usize, String>,
    /// Only first insertions change the evidence a trial must undo.
    inserted: Vec<RequirementUse>,
}

/// GEN-16i: the key of one new fact about a requirement.
#[derive(Debug, Clone)]
enum RequirementUse {
    Stated(usize),
    OtherOptions(usize),
    Judged(((usize, usize), Location)),
    Asked(usize),
}

impl RequirementUses {
    /// The checkpoint before a speculative read.
    pub fn mark(&self) -> usize {
        self.inserted.len()
    }

    /// Record the requirement that states this use.
    pub fn state(&mut self, index: usize) {
        if self.stated.insert(index) {
            self.inserted.push(RequirementUse::Stated(index));
        }
    }

    /// Record a requirement passed over in favor of an option match.
    pub fn skip_options(&mut self, index: usize) {
        if self.other_options.insert(index) {
            self.inserted.push(RequirementUse::OtherOptions(index));
        }
    }

    /// Record a use whose matching requirements are known.
    pub fn judge(&mut self, site: ((usize, usize), Location)) {
        if self.judged.insert(site) {
            self.inserted.push(RequirementUse::Judged(site));
        }
    }

    /// Keep the first call asking for this requirement.
    pub fn ask(&mut self, index: usize, text: &str) {
        if let std::collections::hash_map::Entry::Vacant(slot) = self.asked.entry(index) {
            slot.insert(text.to_owned());
            self.inserted.push(RequirementUse::Asked(index));
        }
    }

    /// Undo only what this trial added, leaving earlier uses intact. An
    /// earlier rollback may have gone back past `mark` already, as where a
    /// reading apart ends after a trial in it was taken back.
    pub(crate) fn truncate(&mut self, mark: usize) {
        let kept = mark.min(self.inserted.len());
        for key in self.inserted.drain(kept..) {
            match key {
                RequirementUse::Stated(index) => {
                    self.stated.remove(&index);
                }
                RequirementUse::OtherOptions(index) => {
                    self.other_options.remove(&index);
                }
                RequirementUse::Judged(site) => {
                    self.judged.remove(&site);
                }
                RequirementUse::Asked(index) => {
                    self.asked.remove(&index);
                }
            }
        }
    }
}

/// The uses each declaration's admission deferred to its instances, by
/// where the declaration is written ([`Program::defer_to_instances`](crate::Program::defer_to_instances)).
#[derive(Debug, Clone, Default)]
pub struct Deferred {
    by_declaration: HashMap<OwnerId, Vec<Obligation>>,
    /// Each declaration's obligations, read once (the analyser's `Program::obligations`).
    read: HashMap<OwnerId, Arc<Vec<Obligation>>>,
}

impl Deferred {
    /// Records `obligation` among what `declaration` leaves to its
    /// instances, once per origin, entry, need and (for selections) call site.
    pub(crate) fn record(&mut self, declaration: OwnerId, obligation: Obligation) {
        let uses = self.by_declaration.entry(declaration).or_default();
        // GEN-7r, UNIT-8: two defaults can defer the same callee
        // conjunct at different calls. For other entries the origin already
        // identifies the use, even if its diagnostic moves.
        if !uses.iter().any(|old| {
            old.origin == obligation.origin
                && old.entry == obligation.entry
                && old.need == obligation.need
                && (old.entry != Entry::Select || old.at == obligation.at)
        }) {
            uses.push(obligation);
            self.read.remove(&declaration);
        }
    }

    /// The uses `declaration` deferred, in the order recorded.
    pub fn of(&self, declaration: OwnerId) -> Option<&Vec<Obligation>> {
        self.by_declaration.get(&declaration)
    }

    /// The obligations of `declaration` as last read, if they are still current.
    pub fn read(&self, declaration: OwnerId) -> Option<Arc<Vec<Obligation>>> {
        self.read.get(&declaration).cloned()
    }

    /// Puts back the first `recorded` uses of `declaration`, and what was read
    /// of them.
    fn restore(
        &mut self,
        declaration: OwnerId,
        recorded: usize,
        read: Option<Arc<Vec<Obligation>>>,
    ) {
        if recorded == 0 {
            self.by_declaration.remove(&declaration);
        } else if let Some(uses) = self.by_declaration.get_mut(&declaration) {
            uses.truncate(recorded);
        }
        match read {
            Some(read) => self.read.insert(declaration, read),
            None => self.read.remove(&declaration),
        };
    }

    /// Keeps `obligations` as what `declaration`'s obligations read.
    pub(crate) fn keep_read(&mut self, declaration: OwnerId, obligations: Arc<Vec<Obligation>>) {
        self.read.insert(declaration, obligations);
    }
}

impl crate::Program {
    /// Records that the declaration written at `declaration` left `use_`
    /// to each of its instances (GEN-7). A typer that reads a body where
    /// it is declared calls this in place of a check a provisional type
    /// fails. A reading that is taken back may have recorded one: an
    /// extra obligation costs a reading, never a check.
    pub fn defer_to_instances(
        &self,
        declaration: OwnerId,
        (owner, used): (OwnerId, Use),
        entry: Entry,
        at: Location,
    ) {
        self.defer_origin_to_instances(declaration, (owner, Some(used)), entry, at);
    }

    /// [`Program::defer_to_instances`] for a use in an `expect` line of
    /// `declaration` (FN-20): each instance reads its lines again, and
    /// reads its body again for this use nowhere ([`Need::Lines`]).
    pub fn defer_line_to_instances(
        &self,
        declaration: OwnerId,
        (owner, used): (OwnerId, Use),
        entry: Entry,
        at: Location,
    ) {
        self.defer_with_need(declaration, (owner, Some(used)), entry, at, Need::Lines);
    }

    /// [`Program::defer_to_instances`] for a use whose type changes only
    /// where a `T?` marks omission ([`Need::Omission`]).
    pub fn defer_omission_to_instances(
        &self,
        declaration: OwnerId,
        origin: (OwnerId, Option<Use>),
        entry: Entry,
        at: Location,
    ) {
        self.defer_with_need(declaration, origin, entry, at, Need::Omission);
    }

    /// [`Program::defer_to_instances`] for a fact of the declaration's
    /// body as a whole, which has no one use to name: the origin is the
    /// declaration's own owner.
    pub fn defer_body_to_instances(&self, declaration: OwnerId, entry: Entry, at: Location) {
        self.defer_origin_to_instances(declaration, (declaration, None), entry, at);
    }

    /// Records `origin` among what `declaration` leaves to its instances,
    /// each of which reads its body again for it ([`Need::Always`]).
    fn defer_origin_to_instances(
        &self,
        declaration: OwnerId,
        origin: (OwnerId, Option<Use>),
        entry: Entry,
        at: Location,
    ) {
        self.defer_with_need(declaration, origin, entry, at, Need::Always);
    }

    /// Records `origin` among what `declaration` leaves to the instances
    /// `need` names. See [`Deferred::record`] for how repeated reads are shared.
    fn defer_with_need(
        &self,
        declaration: OwnerId,
        origin: (OwnerId, Option<Use>),
        entry: Entry,
        at: Location,
        need: Need,
    ) {
        let obligation = Obligation {
            origin,
            entry,
            at,
            need,
        };
        self.note_deferred(declaration);
        self.deferred_uses
            .borrow_mut()
            .record(declaration, obligation);
    }

    /// Keeps `read` as the obligations of `declaration`, until one more is
    /// recorded.
    pub fn keep_obligations(&self, declaration: OwnerId, read: Arc<Vec<Obligation>>) {
        self.note_deferred(declaration);
        self.deferred_uses.borrow_mut().keep_read(declaration, read);
    }

    /// Notes what `declaration` has deferred, before that is written.
    fn note_deferred(&self, declaration: OwnerId) {
        self.note_undo(|| {
            let deferred = self.deferred_uses.borrow();
            let recorded = deferred.of(declaration).map_or(0, Vec::len);
            let read = deferred.read(declaration);
            move |program: &Program| {
                let mut deferred = program.deferred_uses.borrow_mut();
                deferred.restore(declaration, recorded, read);
            }
        });
    }
}

// Buffer pools (TIME-13): filled by `values/type_queries`, taken by `pools`.

/// The operand of a `type(...)`, which is typed and then dropped, since
/// nothing of it is evaluated (TYPE-18).
#[derive(Clone, Debug, PartialEq)]
pub struct Cold {
    /// The operand, as one reading of the query has it: an instance of a
    /// generic declaration reads its own branches of it (GEN-7, CTRL-16).
    pub value: Expr,
    /// The locals its reads name, those declared inside it among them.
    pub locals: Vec<hir::Local>,
    /// The owner that writes the query, and the query there.
    pub query: (OwnerId, Use),
}

impl Program {
    /// True where the reference `used` names a constant that is written
    /// with the type `pool`, or core's `make_buffer_pool`.
    pub fn names_pool(&self, owner: OwnerId, used: Use, pool: &Type) -> bool {
        let Some(Binding::Declarations {
            module,
            declarations,
        }) = self.binding_of(owner, used)
        else {
            return false;
        };
        declarations.iter().any(|&declaration| {
            matches!(
                self.modules[*module].details.get(declaration),
                Some(Detail::Constant(ty)) if ty == pool
            ) || self.makes_buffer_pool((*module, declaration))
        })
    }

    /// Keeps the operand `value` of the `type(...)` at `at`, where it names
    /// a buffer pool or one of `locals` is one. A place is read once for each
    /// instance of what it is in, and each reading that differs is kept.
    /// `arguments` are those of the instance read, and `generics` where its
    /// declaration writes the parameters they are of.
    pub fn keep_cold_pools(
        &self,
        at: Location,
        query: (OwnerId, Use),
        value: &Expr,
        locals: &[hir::Local],
        (arguments, generics): (&[(Location, Argument)], &[Location]),
    ) {
        let Some(pool) = self.buffer_pool_type() else {
            return;
        };
        // One made with a pool for a type is left out, as `pools` leaves out
        // its body: the call that gives it one is what is reported (ERR-9).
        let given = |argument: &Argument| match argument {
            Argument::Type(ty) => ty.any_part(&|part| *part == pool, &|_| false),
            _ => false,
        };
        let mut arguments = arguments.iter();
        if arguments.any(|(at, argument)| generics.contains(at) && given(argument)) {
            return;
        }
        let (owner, used) = query;
        let named = locals.iter().any(|local| local.ty.is_or_admits(&pool))
            || walk::references(self.body_tree.owner(owner), used)
                .any(|used| self.names_pool(owner, used, &pool));
        if named {
            let cold = Cold {
                value: value.clone(),
                locals: locals.to_vec(),
                query,
            };
            self.note_length(|program| &program.cold_pool_reads, at);
            let mut reads = self.cold_pool_reads.borrow_mut();
            let kept = reads.entry(at).or_default();
            if !kept.contains(&cold) {
                kept.push(cold);
            }
        }
    }

    /// Takes the operands kept, in the order written, and those of one place
    /// in the order read.
    pub fn take_cold_pools(&self) -> Vec<Cold> {
        let mut kept: Vec<_> = self.cold_pool_reads.take().into_iter().collect();
        kept.sort_by_key(|(at, _)| (at.file.index(), at.span.start));
        kept.into_iter().flat_map(|(_, reads)| reads).collect()
    }
}

// Layout and storage summaries (TYPE-1, TYPE-18): filled by
// `layout_applications`, `key_types` and `type_values`.

/// A query's location and the identities of the arguments it is checked with.
pub type QueryKey = (Location, Vec<(Location, String)>);
/// The identity each checked query answers.
pub(crate) type Values = HashMap<QueryKey, Type>;

/// A program may be lowered with different instance limits. Later lowerings
/// can add checked applications and parallel readers retain stable answers.
#[derive(Clone, Debug, Default)]
pub struct LayoutQueries(pub OnceLock<Arc<RwLock<Values>>>);

impl LayoutQueries {
    /// The checked identities, made empty on first use.
    pub fn table(&self) -> &Arc<RwLock<Values>> {
        self.0.get_or_init(Default::default)
    }
}

/// A summary of the program made once, the first time it is asked for,
/// and kept: [`FloatStorage`] and [`TypeStorage`]. The analysis that
/// fills the bodies later leaves it as it is.
#[derive(Clone, Debug)]
pub struct Summary<T>(OnceLock<T>);

// Written out, not derived: a derived `Default` would ask `T: Default`.
impl<T> Default for Summary<T> {
    fn default() -> Self {
        Self(OnceLock::new())
    }
}

impl<T> Summary<T> {
    /// The summary, made by `make` where it is not made yet.
    pub fn made_by(&self, make: impl FnOnce() -> T) -> &T {
        self.0.get_or_init(make)
    }
}

/// Which value TYPE-1 checks for stored floats (TYPE-16a,c).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FloatUse {
    /// The ordinary value itself.
    Whole,
    /// What the type publishes in one cycle.
    Update,
}

/// Summary of whether a type directly holds `f64`, or depends on generic
/// parameters / indexed pack members that could supply one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoredFloats {
    /// The type holds an `f64`.
    pub has_float: bool,
    /// The generic parameters that could supply one, and how they are stored.
    pub parameters: HashSet<(Location, FloatUse)>,
    /// An indexed pack member could supply one.
    pub indexed: bool,
    /// The generic parameters the indexing keys read.
    pub keys: HashSet<Location>,
}

/// Cached fixed-point summary of which structs directly or generically hold `f64`.
#[derive(Debug, Clone)]
pub struct FloatStorage {
    /// Each struct's summary for its ordinary value and for its delta.
    pub structs: HashMap<(usize, usize, FloatUse), StoredFloats>,
}

/// Summary of whether a type directly holds a `Type`, or depends on
/// generic parameters / indexed pack members that could supply one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoredTypes {
    /// The type holds a `Type`.
    pub type_value: bool,
    /// The generic parameters that could supply one.
    pub parameters: HashSet<Location>,
    /// An indexed pack member could supply one.
    pub indexed: bool,
    /// The generic parameters the indexing keys read.
    pub keys: HashSet<Location>,
}

/// One immutable summary of the struct fields resolved by the declaration pass.
/// Compute even generic-only storage: `Box<Type>` can hold a Type although
/// no declared field directly names Type (TYPE-18).
#[derive(Debug, Clone)]
pub struct TypeStorage {
    /// Each struct's summary.
    pub structs: HashMap<(usize, usize), StoredTypes>,
}

// Comparisons of constants (OPS-2, OPS-12): selected by `values::part_equalities`.

/// OPS-2, OPS-12: the typing pass supplies scoped selection and evaluation.
pub type CompareConstants = fn(
    &Program,
    &Type,
    Option<crate::TestCandidateScope>,
    BinaryOperator,
    [&ConstantValue; 2],
    &ComparisonSelections,
) -> Comparison;

/// OPS-14: whether a part of the type is compared by an order, its own or that
/// of its parts, and not by its `==`. `None` where candidates take it, or a
/// part of it, with no one of them selected (GEN-5).
pub type HasOrder = fn(&Program, &Type, Option<crate::TestCandidateScope>) -> Option<bool>;

/// GEN-8c: the value of a typed expression of constants, run with the bodies
/// its calls select. `None` where it is none, or is not worked out.
pub type EvaluateClosed = fn(&Program, &crate::hir::Expr) -> Option<ConstantValue>;

/// A scoped selection reused by all comparisons of one type.
#[derive(Clone, Debug)]
pub enum ComparisonSelection {
    /// Core structural equality compares each part. Of two scalars, core's
    /// own equality or order is the one selected.
    Structural,
    /// [`Comparison::Ordered`], with no body of core to run.
    Ordered,
    /// [`Comparison::NoOrder`].
    NoOrder,
    /// A selected compare_ candidate and the site of the comparison probe.
    Selected(Answer, Location),
}

/// A cached answer, including an unsuccessful selection.
pub type ComparisonEntry = (Type, BinaryOperator, Option<Arc<ComparisonSelection>>);

/// The selections of one structural comparison, unsuccessful ones too.
/// Each pair evaluates with its own operands.
#[derive(Default)]
pub struct ComparisonSelections {
    /// The answer for each operand type and operator in the caller's view.
    pub answers: RefCell<Vec<ComparisonEntry>>,
}

/// The result of checking a constant comparison in its candidate scope.
pub enum Comparison {
    /// Core equality may compare the fields directly, and core's order two
    /// scalars.
    Structural,
    /// OPS-14: core's order decides, and its outcome is not worked out here.
    /// Two are equivalent where each part is, by its own order where it has
    /// one, and a value without parts where the two are equal.
    Ordered,
    /// OPS-14: the type has no order, so as a part it counts by its `==`.
    NoOrder,
    /// The selected candidate returned a value.
    Value(ConstantValue),
    /// The selected candidate failed during evaluation (ERR-9).
    Failed,
    /// The selection or its value is still unknown.
    Deferred,
}

/// An operator, with the candidates in view.
type Comparing = (Option<crate::TestCandidateScope>, BinaryOperator);

/// Where an evaluated expression is written, and the candidates in view.
type EvaluatedAt = (Location, Option<crate::TestCandidateScope>);

/// Declarations, each by its module and its position there.
type Declared = Arc<[(usize, usize)]>;

/// The selections of [`ConstantComparisons`] for types of one key.
type KeptComparisons = Vec<(Type, Arc<ComparisonSelection>)>;

/// How the program compares two constants. What is selected for a type is
/// kept for every later comparison once the signatures are read.
#[derive(Clone, Debug, Default)]
pub struct ConstantComparisons {
    /// Given by the pipeline, so that a constant's reader names no later pass.
    pub compare: Option<CompareConstants>,
    /// Given by the pipeline too: `values::part_orders` answers it with the
    /// equalities of `values::part_equalities`, which asks it here.
    pub has_order: Option<HasOrder>,
    /// Given by the pipeline too: it types the bodies that a call in a bound
    /// of a range runs, before the typing pass has come to them.
    pub evaluate: Option<EvaluateClosed>,
    /// What `evaluate` gave, by where the expression is and the candidates in
    /// view of it.
    evaluated: RefCell<HashMap<EvaluatedAt, Option<ConstantValue>>>,
    /// The signatures are read: what is selected from now on stays so.
    settled: bool,
    /// By the key of the type too, which finds it among any number of types.
    selected: RefCell<HashMap<(Comparing, TypeKey), KeptComparisons>>,
    /// Whether a view has a candidate outside core for an operator.
    declared: RefCell<HashMap<Comparing, bool>>,
    /// The candidates outside core, in every view, of each comparison operator
    /// of core that was asked for.
    outside: RefCell<HashMap<(usize, usize), Declared>>,
    /// The types being compared, one inside another.
    comparing: RefCell<Vec<Type>>,
}

impl ConstantComparisons {
    /// Keep what is selected from now on.
    pub fn settle(&mut self) {
        self.settled = true;
    }

    /// Drop what is kept, and keep nothing until [`Self::settle`] is called
    /// again: the declarations are about to change.
    pub fn forget(&mut self) {
        self.settled = false;
        self.selected.get_mut().clear();
        self.declared.get_mut().clear();
        self.outside.get_mut().clear();
    }

    /// The candidates of core's `operator`, a comparison, that the program
    /// declares outside core, by module and declaration, which `find` looks for
    /// the first time.
    pub fn outside_core(
        &self,
        operator: (usize, usize),
        find: impl FnOnce() -> Vec<(usize, usize)>,
    ) -> Declared {
        let kept = self.outside.borrow().get(&operator).cloned();
        kept.unwrap_or_else(|| {
            let found: Declared = find().into();
            if self.settled {
                self.outside.borrow_mut().insert(operator, found.clone());
            }
            found
        })
    }

    /// What `evaluate` gives for the expression at `at`, asked once.
    pub fn evaluate_once(
        &self,
        at: EvaluatedAt,
        evaluate: impl FnOnce() -> Option<ConstantValue>,
    ) -> Option<ConstantValue> {
        if let Some(kept) = self.evaluated.borrow().get(&at) {
            return kept.clone();
        }
        let value = evaluate();
        self.evaluated.borrow_mut().insert(at, value.clone());
        value
    }

    /// What `compare` gives for two values of `ty`. `None` while two of that
    /// type are being compared: a `requires` of a candidate may compare two
    /// (GEN-3), and its own selection would ask for it again without end.
    pub fn compare_once<R>(&self, ty: &Type, compare: impl FnOnce() -> R) -> Option<R> {
        if self.comparing.borrow().contains(ty) {
            return None;
        }
        self.comparing.borrow_mut().push(ty.clone());
        let compared = compare();
        self.comparing.borrow_mut().pop();
        Some(compared)
    }

    /// What was selected for two values of `ty` in `view`.
    pub fn selected(
        &self,
        view: Option<crate::TestCandidateScope>,
        operator: BinaryOperator,
        (key, ty): (&TypeKey, &Type),
    ) -> Option<Arc<ComparisonSelection>> {
        let selected = self.selected.borrow();
        let kept = selected.get(&((view, operator), key.clone()))?;
        (kept.iter().find(|(compared, _)| compared == ty)).map(|(_, selection)| selection.clone())
    }

    /// Keep a successful selection. A later reading can still settle a
    /// comparison for which none was found, so that is not kept.
    pub fn keep(
        &self,
        view: Option<crate::TestCandidateScope>,
        operator: BinaryOperator,
        (key, ty): (&TypeKey, &Type),
        selection: &Arc<ComparisonSelection>,
    ) {
        if self.settled {
            (self.selected.borrow_mut())
                .entry(((view, operator), key.clone()))
                .or_default()
                .push((ty.clone(), selection.clone()));
        }
    }

    /// Whether `view` has a candidate outside core for `operator`, which
    /// `find` looks for through every module the first time.
    pub fn declared(
        &self,
        view: Option<crate::TestCandidateScope>,
        operator: BinaryOperator,
        find: impl FnOnce() -> bool,
    ) -> bool {
        let kept = self.declared.borrow().get(&(view, operator)).copied();
        kept.unwrap_or_else(|| {
            let found = find();
            if self.settled {
                self.declared.borrow_mut().insert((view, operator), found);
            }
            found
        })
    }
}

// Typing's retained sources and sites (GEN-7): filled by `values`.

/// The role of a typed expression whose source a later check still needs.
/// A capture shares its report location with the call it covers (ERR-7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Read {
    /// ERR-7: an operation awaiting its concrete phase.
    Capture,
    /// FN-19: a pack selection in a temporal read.
    Pack,
    /// EXPR-7: the key of a collection projection.
    Key,
    /// TYPE-7: a constructor waiting for a concrete operand type.
    EnumInput,
    /// GEN-12: an argument that needs a settled parameter type.
    Contextual,
    /// GEN-13, GEN-32: a named call with dependent defaults or pack labels
    /// that graph settlement may need again.
    Defaults,
    /// FN-1: a projected value read with substituted const inputs.
    Projection,
    /// GEN-7, GEN-19: a dot awaiting the type of its base, or brackets that
    /// a program's candidate may read.
    Member,
    /// CTRL-16: the selected branch can replace a written argument.
    Branch,
    /// TIME-8, TIME-12, FMT-3: a call checked again after graph inference.
    Checked,
    /// GEN-7: an operand of a graph symbol awaiting its candidate.
    Symbol,
    /// EXPR-10: an option of a graph symbol awaiting its candidate.
    Option,
    /// GEN-7, EXPR-6: a Boolean operation awaiting its operands.
    Logic,
    /// GEN-7, EXPR-2: the argument list of a deferred named operator call.
    Operator,
    /// TYPE-7, TYPE-14, EXPR-9: a leaf that can take its type from its
    /// place later: an implied member, an empty collection or `null`.
    /// GEN-2e: also a field's tail that took its generic arguments from a
    /// struct that a later field can still widen.
    Leaf,
    /// CTRL-10, EXPR-2: such a leaf as a tail, below the statement or
    /// argument wrapper that shares its span. Read from the leaf's record.
    Tail,
    /// FN-19, TIME-9: a pack selection an endpoint reads, wrapper included.
    /// Read from the pack read's record.
    Selection,
    /// GEN-8: a call written with explicit generic arguments.
    Generics,
    /// ERR-3, ERR-12, ERR-14: a temporal input read by the name of a `let`
    /// that holds it. A null or tag test proves its fact of that name alone.
    Held,
    /// EXPR-3, EXPR-18: the unassigned left operand of a compound
    /// assignment whose first value still awaits graph placement.
    UnassignedPlace,
}

impl Read {
    /// The record this role reads: two roles share their reader's record.
    pub fn stored(self) -> Self {
        match self {
            Self::Tail => Self::Leaf,
            Self::Selection => Self::Pack,
            role => role,
        }
    }
}

/// These HIR roles lack a separate identity after cloning.
pub(crate) type ReadKey = (OwnerId, Read, Location);

/// What is known at each entry kept for its graph instance (GEN-7).
pub type KeptEntries = HashMap<(OwnerId, Location), Vec<hir::ArgumentFact>>;

/// GEN-5, GEN-7: where brackets of a graph stand, for the instance that
/// settles what they read and selects their candidate.
#[derive(Clone, Debug)]
pub struct KeptBrackets {
    /// The type that the place expects, where it says one.
    pub expected: Option<Type>,
    /// Whether the place is one of a lifted call (FN-12).
    pub lifted: bool,
    /// Whether they are the place that an assignment writes (GEN-20a).
    pub writing: bool,
}

/// The sources retained by one body reading. HIR clones keep their typed
/// location and role. Only the typer keeps the corresponding use. A trial
/// can fill this table without rollback because the site depends solely
/// on the written occurrence, never on the selected type or candidate.
#[derive(Clone, Debug, Default)]
pub struct ReadSources {
    // Allocate only for a read with deferred operands. A graph instance
    // shares the lexical records until it reads another operand.
    /// The site of each retained read.
    pub records: Option<Arc<HashMap<ReadKey, Site>>>,
    /// The entries of dictionaries that the instance reads again in the
    /// place their column settles (EXPR-9), each with what is known there
    /// (ERR-3, ERR-12, TIME-4). Two readings of one keep what both know.
    /// GEN-2e: also the block tails of a field that a later one can widen.
    pub entries: Option<Arc<KeptEntries>>,
    /// The brackets that a program's candidate may read (GEN-19), each with
    /// its place. The last reading of one says what its place expects.
    pub brackets: Option<Arc<HashMap<(OwnerId, Location), KeptBrackets>>>,
    /// The dictionaries given to a lifted call whose keys wait for the
    /// instance (EXPR-33, GEN-7). The last reading of one says whether it is.
    pub lifted_dictionaries: Option<Arc<HashSet<(OwnerId, Location)>>>,
}

impl ReadSources {
    /// Whether the lexical graph needs to pass anything to its instances.
    pub fn is_empty(&self) -> bool {
        self.records.is_none() && self.lifted_dictionaries.is_none()
    }
}

/// GEN-7: stable slots in the published module tables, grouped by owner.
/// A declaration never includes the declarations nested inside a test.
#[derive(Debug, Clone, Default)]
pub struct InstanceSites {
    /// The annotation slots.
    pub annotations: Index,
    /// The application slots.
    pub applications: Index,
    /// The `var` locals' name-use slots, by owner.
    pub variables: HashMap<OwnerId, Vec<usize>>,
}

/// Entries sorted by owner and written preorder. One origin can hold
/// several terms, so the last component keeps publication order for ties.
#[derive(Debug, Clone, Default)]
pub struct Index(pub Vec<(OwnerId, u32, usize)>);

// Module tables of typing (GEN-3, GEN-7, FN-7): filled by `values`.

/// The place of an operator's call given to a value function that lifting
/// calls (FN-12). GEN-5c, condition 6: such a place is asked of the value
/// that lifting passes, and what the call writes of the connection itself.
#[derive(Debug, Clone, PartialEq)]
pub struct LiftedPlace {
    /// What the value function's parameter expects.
    pub place: Type,
    /// The operator's result with what the call writes and what the place
    /// binds put in, and the rest unknown. A candidate's result meets this as
    /// it is: a type parameter the place binds is the type so bound.
    pub known: Type,
}

impl LiftedPlace {
    /// The place with each of its types as `project` has it, as an instance
    /// puts its generic arguments in them (GEN-7).
    pub fn project(&self, project: impl Fn(&Type) -> Type) -> Self {
        Self {
            place: project(&self.place),
            known: project(&self.known),
        }
    }

    /// The place of a call that asks for `requested` itself, by what it writes
    /// or a default it takes (GEN-5c): that is asked of the connection.
    pub fn asking(self, requested: Option<&Type>) -> Self {
        Self {
            known: requested.cloned().unwrap_or(self.known),
            ..self
        }
    }
}

/// A call of an operator, in the body of a generic declaration, that
/// an applicable generic candidate or a stated membership authorises.
/// Each instance selects its own with its types (`values::Typer::select_per_instance`;
/// GEN-3, GEN-7: "Each instance then selects its own candidate").
#[derive(Debug, Clone, PartialEq)]
pub struct Selecting {
    /// Where the call is written, matching the corresponding body expression.
    pub at: Location,
    /// Where it names its operator, or where its symbol stands: what a
    /// report of it points at.
    pub name: Location,
    /// The operator called.
    pub operator: OperatorRef,
    /// The generic arguments of the public operator signature.
    pub operator_generics: Vec<Argument>,
    /// GEN-17: public packs used by inherited defaults after selection.
    pub operator_type_packs: Vec<hir::TypePackArgument>,
    /// The public arguments written at the call, with holes for inferred
    /// ones. GEN-5c.5 asks which types the caller supplied.
    pub said: Option<Vec<Option<Argument>>>,
    /// How the call is written.
    pub form: Form,
    /// Its arguments as written, each with its name where it is given
    /// one, and the value the generic body reads it as.
    pub arguments: Vec<Given>,
    /// The output the call asks of a candidate in the generic body
    /// (`values::call_terms::Wanted::place`).
    pub place: Option<Type>,
    /// GEN-3, GEN-7: project each result membership before intersecting
    /// them in a trial or an instance.
    pub result_sets: Vec<Vec<Type>>,
    /// Whether `place` is the type the call writes for the operator's
    /// result (`values::call_terms::Wanted::explicit_result`).
    pub explicit_result: bool,
    /// The parameter of a value function that takes the call's result as
    /// lifting passes it (`values::call_terms::Wanted::lifted`).
    pub lifted: Option<LiftedPlace>,
    /// True in composition, where a call selects among the temporal
    /// candidates too (GEN-5).
    pub graph: bool,
    /// The lexical locals used to check a call inside a static anonymous
    /// body. Other calls use the declaration's own body.
    pub scope: Option<std::sync::Arc<[hir::Local]>>,
    /// The result type used to check the body when a candidate admitted it.
    pub result: Option<Type>,
    /// A place that takes the selected candidate's result in its own form.
    pub result_read: Option<InstanceResultRead>,
    /// An ERR-3 test of this call or its immutable binding.
    pub tag_test: Option<InstanceTagTest>,
}

/// An ERR-3 test of a provisional call's result, or of the immutable
/// binding it initializes, that each instance checks again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InstanceTagTest {
    /// Whether the test asks for success.
    pub success: bool,
    /// Where the test is written.
    pub at: Location,
    /// The binding tested, where it is one.
    pub local: Option<hir::LocalId>,
    /// Whether the test keeps the result's type.
    pub keeps_result_type: bool,
}

/// The source place of a provisional call, including its failure scope.
#[derive(Debug, Clone, PartialEq)]
pub struct InstanceResultRead {
    /// The nullable type and its destination, or a comparison with null.
    pub expected: Option<(Type, String)>,
    /// The configuration read that scopes its failure.
    pub scope: hir::ConfigurationRead,
}

/// GEN-16h: readings of a constant option in its declaring scope, by
/// the distinct generic value types of the visible candidates.
#[derive(Debug, Clone, PartialEq)]
pub struct OptionReadings {
    /// The contexts that accepted the expression, before candidate guards.
    pub fits: Vec<(Type, crate::types::Constant)>,
    /// ERR-9: a failed evaluation belongs only to a candidate taking this type.
    pub failed: Vec<Type>,
    /// The unplaced type for inference (GEN-2b) and value for precision (GEN-5h).
    pub original: Option<(Type, crate::types::Constant)>,
    /// GEN-13: bindings to reread the source when a dependent slot resolves.
    pub scope: Option<Vec<(Location, Type, Option<Argument>)>>,
}

/// One argument of an operator's call, before a candidate is selected.
#[derive(Debug, Clone, PartialEq)]
pub struct Given {
    /// How it is written: in a position, or by a name. Which parameter
    /// of a candidate that is, is the candidate's to say (GEN-6).
    pub key: Key,
    /// GEN-6: a synthetic tie witness has no written argument.
    pub node: Option<SourceUse>,
    /// GEN-16h: a requirement option read in its declaring scope, once
    /// for each distinct generic value type the candidates accept.
    pub constant: Option<Arc<OptionReadings>>,
    /// True when it is read as the type of the parameter it is given
    /// to: see `values::candidates::typed_by_place`.
    pub by_place: bool,
    /// The type it has alone, where it is a constructor or a call that
    /// takes its generic arguments from its place
    /// (`values::candidates::adapting`). `value` stands where the selected
    /// candidate takes that type, and is otherwise read again as the type
    /// of its parameter (GEN-2b, GEN-2e, GEN-5d).
    pub alone: Option<Type>,
    /// FN-17: read this static argument against the candidate's template.
    pub by_function: bool,
    /// A matching membership can leave this input for other arguments
    /// to resolve. It still has its original type for admission (GEN-3).
    pub type_evidence: bool,
    /// FN-17: an operator candidate can derive a different reflected input
    /// type for the same bare function name.
    pub dependent_callback: Option<Box<DependentCallback>>,
    /// Its value, read with nothing expected of it.
    pub value: Expr,
    /// GEN-18b: the function parameter of the enclosing body that this
    /// argument gives on, where `value` is the function an instance has in
    /// its place. Its laws are still those the body states.
    pub gives_on: Option<usize>,
    /// An explicitly typed packed input or a known public collection
    /// pattern that constrains the reading of a contextual operand.
    pub explicit: Option<Type>,
    /// GEN-2b, GEN-8b: the type the call writes for this entry of the
    /// operator's type pack. The operator's `requires` reads it,
    /// whatever a candidate takes the argument as.
    pub spelled: Option<Type>,
    /// GEN-7: what the call's symbolic place says of this input, known only
    /// in the private read of a generic default. Without a candidate, the
    /// written argument is read again there and keeps its closed parts.
    pub symbolic_place: Option<Type>,
    /// True when that reading has been taken back, the argument being
    /// read again as the selected candidate's parameter: `value` is
    /// then not what stands.
    pub retried: bool,
}

/// Context from the enclosing operator for an independent bare callback trial.
#[derive(Debug, Clone, PartialEq)]
pub struct DependentCallback {
    /// GEN-5m: the types this trial's dependent arguments supply in written order.
    pub inferred: Vec<Option<Type>>,
    /// The public callback template, with the ordinary enclosing inputs resolved.
    pub template: FunctionType,
    /// Positions of the arguments captured by the public dependent pack.
    pub supplied: Vec<usize>,
    /// Callback parameters supplied by the enclosing operator (FN-8).
    pub excluded: Vec<String>,
    /// Known bindings of the public operator's generics (GEN-2).
    pub substitutions: Vec<(Location, Argument)>,
    /// Generic value arguments the public call takes from defaults (GEN-8).
    pub defaulted: Vec<usize>,
    /// Source settings for checking the complete public call after the trial.
    pub call: Option<ReflectedCall>,
}

/// How a call writes an argument.
#[derive(Debug, Clone, PartialEq)]
pub enum Key {
    /// With no name: the place it stands in, from 0.
    Position(usize),
    /// An unnamed spread entry and the public slot it fills, if any.
    ForwardedPosition(Option<usize>),
    /// `name: value` in the parentheses.
    Name(String),
    /// A name written after the function a dependent pack is for: that
    /// function's own, whatever the declaration names (FN-18).
    Callback(String),
    /// A brace entry naming an ordinary parameter.
    Brace(String),
    /// A named compile-time option, from braces or parentheses.
    Generic(String),
    /// A brace entry naming a configuration parameter (FN-18).
    Configuration(String),
}

/// The source settings needed to check the public signature after a candidate
/// has independently determined a bare callback's type (GEN-4, GEN-17).
#[derive(Debug, Clone, PartialEq)]
pub struct ReflectedCall {
    /// The operator's name as the call writes it.
    pub name: TokenSite,
    /// The call's argument list.
    pub list: SourceUse,
    /// Generics known from the call before reading any candidate's callback.
    pub found: Vec<Option<Argument>>,
    /// Whether the call writes generic arguments.
    pub said: bool,
}

/// An operand whose lifetime can outlast the typer that first read it.
#[derive(Clone)]
pub struct SourceUse {
    /// The analysis this occurrence belongs to.
    pub store: Arc<BodyStore>,
    /// The owner of both indices in the use.
    pub owner: OwnerId,
    /// The term and its written occurrence, including grouping.
    pub used: Use,
}

impl PartialEq for SourceUse {
    fn eq(&self, other: &Self) -> bool {
        self.owner == other.owner
            && self.used == other.used
            && Arc::ptr_eq(&self.store, &other.store)
    }
}

impl std::fmt::Debug for SourceUse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        Site {
            owner: self.owner,
            origin: walk::own(self.store.owner(self.owner), self.used).at,
        }
        .fmt(f)
    }
}

/// A graph whose tail returns if all these switches cover their enums
/// or both values of a `bool`, which an instance settles (FN-7, CTRL-6).
#[derive(Debug, Clone)]
pub struct GraphReturnCheck(pub Vec<Location>);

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

/// The values analysis can use, and whether reading another hit its budget.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReadInputs {
    /// The values that could be read.
    pub values: Vec<ConstInput>,
    /// The budget another reading passed.
    pub limit: Option<ConstInputFault>,
    /// A text the instance reads passed the budget, a conditional one
    /// included: a walk that makes the instance ends there (GEN-13).
    /// Lowering, which needs only `limit`, still writes the call.
    pub outgrown: bool,
}

impl Program {
    /// Whether a compile-time check in this declaration needs const inputs.
    pub fn needs_const_inputs(&self, declaration: Declaration) -> bool {
        self.const_demands
            .get(&declaration)
            .is_some_and(|slots| slots.values().any(|demand| *demand != Demand::StoreKey))
    }
}
