//! The tables [`Program`](crate::Program) keeps for the passes: their stored data and its
//! accessors, beside the program in the model (layer 3 of
//! `docs/architecture/analyser-layers.md`). The pass that fills a table
//! keeps the logic that fills and reads it; this module only says what
//! is stored, so the model names no pass (hgl-compiler#2016, stage 3 of
//! #1951).

use crate::Program;
use crate::instance_set::ConstInput;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, OnceLock, RwLock};

use hgl_diagnostics::Location;

use crate::body::{BodyStore, OwnerId, Site, TokenSite, Use, walk};
use crate::hir::{self, Callee, Expr, Form, PackInput};
use crate::program::{Binding, OperatorRef};
use crate::types::{Argument, Detail, FunctionType, Type};

// Const inputs (FN-1, TIME-12 proposed): filled by `const_inputs`.

type Declaration = (usize, usize);
type Slot = (Declaration, usize);

/// The ordinary const slots a compile-time check reads, by declaration
/// ([`Program::const_demands`](crate::Program::const_demands)).
pub(crate) type Demands = HashMap<Declaration, BTreeMap<usize, Demand>>;

/// The `const` slots of a cycle whose key can differ between its calls
/// (TIME-12, proposed: "Where a function calls itself, directly or through other
/// functions, and the key can differ between the calls on the way round
/// ... the call that uses it fails with that code as it is evaluated"):
/// those its calls change, exchange or give anew. "A key handed round
/// unchanged is as fixed as in a function that does not call itself."
pub(crate) type ChangingSlots = HashSet<Slot>;

/// Store proofs are keyed without key values, so changing strings never
/// create more instances. `None` also guards a proof currently being read.
pub(crate) type StoreRoutes =
    RefCell<HashMap<(String, Option<crate::TestCandidateScope>), Option<StoreRoute>>>;

/// The store-key slots one concrete call route proves fixed, and those
/// it changes (TIME-12, proposed).
#[derive(Clone, Debug)]
pub(crate) struct StoreRoute {
    /// The slots the route proves fixed.
    pub(crate) fixed: HashSet<usize>,
    /// The slots the route changes.
    pub(crate) changing: HashSet<usize>,
}

/// Lexical provenance survives when an instance replaces a parameter read
/// with a literal at the original read's source location.
#[derive(Clone, Debug, Default)]
pub(crate) struct StoreInputContext {
    /// Where the checked callable declares its `const` parameters.
    pub(crate) parameters: HashSet<Location>,
    /// Where it declares those of them this call route fixes.
    pub(crate) fixed: HashSet<Location>,
}

/// Selected value calls or the resolved demand for a generic instance and slot.
pub(crate) type SelectedDemands = RefCell<HashMap<InstanceSlot, SelectedDemand>>;

/// An instance, by its key and test candidates, and one of its slots.
pub(crate) type InstanceSlot = (String, Option<crate::TestCandidateScope>, usize);

/// A call to follow: its callee, the entries it gives a pack, and the slot.
pub(crate) type FollowedCall = (Callee, Option<Vec<PackInput>>, usize);

/// What a selected call demands of a slot: read or not, or the calls
/// still to follow.
#[derive(Clone, Debug)]
pub(crate) enum SelectedDemand {
    /// Whether the slot is read.
    Read(bool),
    /// The calls that decide it. Cached on Program, which can move
    /// between threads after analysis.
    Calls(Arc<[FollowedCall]>),
}

/// A deferred operator can select a body that only uses this value at run time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Demand {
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
    pub(crate) origin: (OwnerId, Option<Use>),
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
pub(crate) struct RequirementUses {
    /// The requirements that state a use, whatever options either names, by
    /// their positions among those of the declaration.
    pub(crate) stated: std::collections::HashSet<usize>,
    /// The uses of an operator of which it is known which requirements state
    /// them, or that none does: by the operator and where the first operand
    /// is written, or the operator's name where it is given as a function.
    pub(crate) judged: std::collections::HashSet<((usize, usize), Location)>,
    /// The requirement that states the call of another operator, by the
    /// position of the one that call's candidate asks for (GEN-7b,
    /// condition 6). The first such call stands.
    pub(crate) asked: std::collections::HashMap<usize, String>,
    /// Only first insertions change the evidence a trial must undo.
    inserted: Vec<RequirementUse>,
}

/// GEN-16i: the key of one new fact about a requirement.
#[derive(Debug, Clone)]
enum RequirementUse {
    Stated(usize),
    Judged(((usize, usize), Location)),
    Asked(usize),
}

impl RequirementUses {
    /// The checkpoint before a speculative read.
    pub(crate) fn mark(&self) -> usize {
        self.inserted.len()
    }

    /// Record the requirement that states this use.
    pub(crate) fn state(&mut self, index: usize) {
        if self.stated.insert(index) {
            self.inserted.push(RequirementUse::Stated(index));
        }
    }

    /// Record a use whose matching requirements are known.
    pub(crate) fn judge(&mut self, site: ((usize, usize), Location)) {
        if self.judged.insert(site) {
            self.inserted.push(RequirementUse::Judged(site));
        }
    }

    /// Keep the first call asking for this requirement.
    pub(crate) fn ask(&mut self, index: usize, text: &str) {
        if let std::collections::hash_map::Entry::Vacant(slot) = self.asked.entry(index) {
            slot.insert(text.to_owned());
            self.inserted.push(RequirementUse::Asked(index));
        }
    }

    /// Undo only what this trial added, leaving earlier uses intact.
    pub(crate) fn truncate(&mut self, mark: usize) {
        for key in self.inserted.drain(mark..) {
            match key {
                RequirementUse::Stated(index) => {
                    self.stated.remove(&index);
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
pub(crate) struct Deferred {
    by_declaration: HashMap<OwnerId, Vec<Obligation>>,
    /// Each declaration's obligations, read once ([`Program::obligations`](crate::Program::obligations)).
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
    pub(crate) fn of(&self, declaration: OwnerId) -> Option<&Vec<Obligation>> {
        self.by_declaration.get(&declaration)
    }

    /// The obligations of `declaration` as last read, if they are still current.
    pub(crate) fn read(&self, declaration: OwnerId) -> Option<Arc<Vec<Obligation>>> {
        self.read.get(&declaration).cloned()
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
    pub(crate) fn defer_to_instances(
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
    pub(crate) fn defer_line_to_instances(
        &self,
        declaration: OwnerId,
        (owner, used): (OwnerId, Use),
        entry: Entry,
        at: Location,
    ) {
        self.defer_with_need(declaration, (owner, Some(used)), entry, at, Need::Lines);
    }

    /// [`Program::defer_to_instances`] for a fact of the declaration's
    /// body as a whole, which has no one use to name: the origin is the
    /// declaration's own owner.
    pub(crate) fn defer_body_to_instances(&self, declaration: OwnerId, entry: Entry, at: Location) {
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
        self.deferred_uses
            .borrow_mut()
            .record(declaration, obligation);
    }

    /// Keeps `read` as the obligations of `declaration`, until one more is
    /// recorded.
    pub(crate) fn keep_obligations(&self, declaration: OwnerId, read: Arc<Vec<Obligation>>) {
        self.deferred_uses.borrow_mut().keep_read(declaration, read);
    }
}

// Buffer pools (TIME-13): filled by `values/type_queries`, taken by `pools`.

/// The operand of a `type(...)`, which is typed and then dropped, since
/// nothing of it is evaluated (TYPE-18).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Cold {
    /// The operand, as one reading of the query has it: an instance of a
    /// generic declaration reads its own branches of it (GEN-7, CTRL-16).
    pub(crate) value: Expr,
    /// The locals its reads name, those declared inside it among them.
    pub(crate) locals: Vec<hir::Local>,
    /// The owner that writes the query, and the query there.
    pub(crate) query: (OwnerId, Use),
}

impl Program {
    /// True where the reference `used` names a constant that is written
    /// with the type `pool`, or core's `make_buffer_pool`.
    pub(crate) fn names_pool(&self, owner: OwnerId, used: Use, pool: &Type) -> bool {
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
    pub(crate) fn keep_cold_pools(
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
            let mut reads = self.cold_pool_reads.borrow_mut();
            let kept = reads.entry(at).or_default();
            if !kept.contains(&cold) {
                kept.push(cold);
            }
        }
    }

    /// Takes the operands kept, in the order written, and those of one place
    /// in the order read.
    pub(crate) fn take_cold_pools(&self) -> Vec<Cold> {
        let mut kept: Vec<_> = self.cold_pool_reads.take().into_iter().collect();
        kept.sort_by_key(|(at, _)| (at.file.index(), at.span.start));
        kept.into_iter().flat_map(|(_, reads)| reads).collect()
    }
}

// Layout and storage summaries (TYPE-1, TYPE-18): filled by
// `layout_applications`, `key_types` and `type_values`.

/// A query's location and the identities of the arguments it is checked with.
pub(crate) type QueryKey = (Location, Vec<(Location, String)>);
/// The identity each checked query answers.
pub(crate) type Values = HashMap<QueryKey, Type>;

/// A program may be lowered with different instance limits. Later lowerings
/// can add checked applications and parallel readers retain stable answers.
#[derive(Clone, Debug, Default)]
pub(crate) struct LayoutQueries(pub(crate) OnceLock<Arc<RwLock<Values>>>);

impl LayoutQueries {
    /// The checked identities, made empty on first use.
    pub(crate) fn table(&self) -> &Arc<RwLock<Values>> {
        self.0.get_or_init(Default::default)
    }
}

/// A summary of the program made once, the first time it is asked for,
/// and kept: [`FloatStorage`] and [`TypeStorage`]. The analysis that
/// fills the bodies later leaves it as it is.
#[derive(Clone, Debug)]
pub(crate) struct Summary<T>(OnceLock<T>);

// Written out, not derived: a derived `Default` would ask `T: Default`.
impl<T> Default for Summary<T> {
    fn default() -> Self {
        Self(OnceLock::new())
    }
}

impl<T> Summary<T> {
    /// The summary, made by `make` where it is not made yet.
    pub(crate) fn made_by(&self, make: impl FnOnce() -> T) -> &T {
        self.0.get_or_init(make)
    }
}

/// Which value TYPE-1 checks for stored floats (TYPE-16a,c).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum FloatUse {
    /// The ordinary value itself.
    Whole,
    /// What the type publishes in one cycle.
    Update,
}

/// Summary of whether a type directly holds `f64`, or depends on generic
/// parameters / indexed pack members that could supply one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct StoredFloats {
    /// The type holds an `f64`.
    pub(crate) has_float: bool,
    /// The generic parameters that could supply one, and how they are stored.
    pub(crate) parameters: HashSet<(Location, FloatUse)>,
    /// An indexed pack member could supply one.
    pub(crate) indexed: bool,
    /// The generic parameters the indexing keys read.
    pub(crate) keys: HashSet<Location>,
}

/// Cached fixed-point summary of which structs directly or generically hold `f64`.
#[derive(Debug, Clone)]
pub(crate) struct FloatStorage {
    /// Each struct's summary for its ordinary value and for its delta.
    pub(crate) structs: HashMap<(usize, usize, FloatUse), StoredFloats>,
}

/// Summary of whether a type directly holds a `Type`, or depends on
/// generic parameters / indexed pack members that could supply one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct StoredTypes {
    /// The type holds a `Type`.
    pub(crate) type_value: bool,
    /// The generic parameters that could supply one.
    pub(crate) parameters: HashSet<Location>,
    /// An indexed pack member could supply one.
    pub(crate) indexed: bool,
    /// The generic parameters the indexing keys read.
    pub(crate) keys: HashSet<Location>,
}

/// One immutable summary of the struct fields resolved by the declaration pass.
/// Compute even generic-only storage: `Box<Type>` can hold a Type although
/// no declared field directly names Type (TYPE-18).
#[derive(Debug, Clone)]
pub(crate) struct TypeStorage {
    /// Each struct's summary.
    pub(crate) structs: HashMap<(usize, usize), StoredTypes>,
}

// Typing's retained sources and sites (GEN-7): filled by `values`.

/// The role of a typed expression whose source a later check still needs.
/// A capture shares its report location with the call it covers (ERR-7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Read {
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
    /// GEN-13: a named call whose dependent defaults can be omitted.
    Defaults,
    /// FN-1: a projected value read with substituted const inputs.
    Projection,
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
    Leaf,
    /// CTRL-10, EXPR-2: such a leaf as a tail, below the statement or
    /// argument wrapper that shares its span. Read from the leaf's record.
    Tail,
    /// FN-19, TIME-9: a pack selection an endpoint reads, wrapper included.
    /// Read from the pack read's record.
    Selection,
    /// GEN-8: a call written with explicit generic arguments.
    Generics,
}

impl Read {
    /// The record this role reads: two roles share their reader's record.
    pub(crate) fn stored(self) -> Self {
        match self {
            Self::Tail => Self::Leaf,
            Self::Selection => Self::Pack,
            role => role,
        }
    }
}

/// These HIR roles lack a separate identity after cloning.
pub(crate) type ReadKey = (OwnerId, Read, Location);

/// The sources retained by one body reading. HIR clones keep their typed
/// location and role. Only the typer keeps the corresponding use. A trial
/// can fill this table without rollback because the site depends solely
/// on the written occurrence, never on the selected type or candidate.
#[derive(Clone, Debug, Default)]
pub(crate) struct ReadSources {
    // Allocate only for a read with deferred operands. A graph instance
    // shares the lexical records until it reads another operand.
    /// The site of each retained read.
    pub(crate) records: Option<Arc<HashMap<ReadKey, Site>>>,
}

impl ReadSources {
    /// Whether the lexical graph needs to pass anything to its instances.
    pub(crate) fn is_empty(&self) -> bool {
        self.records.is_none()
    }
}

/// GEN-7: stable slots in the published module tables, grouped by owner.
/// A declaration never includes the declarations nested inside a test.
#[derive(Debug, Clone, Default)]
pub(crate) struct InstanceSites {
    /// The annotation slots.
    pub(crate) annotations: Index,
    /// The application slots.
    pub(crate) applications: Index,
    /// The `var` locals' name-use slots, by owner.
    pub(crate) variables: HashMap<OwnerId, Vec<usize>>,
}

/// Entries sorted by owner and written preorder. One origin can hold
/// several terms, so the last component keeps publication order for ties.
#[derive(Debug, Clone, Default)]
pub(crate) struct Index(pub(crate) Vec<(OwnerId, u32, usize)>);

// Module tables of typing (GEN-3, GEN-7, FN-7): filled by `values`.

/// A call of an operator, in the body of a generic declaration, that
/// an applicable generic candidate or a stated membership authorises.
/// Each instance selects its own with its types (`values::Typer::select_per_instance`;
/// GEN-3, GEN-7: "Each instance then selects its own candidate").
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Selecting {
    /// Where the call is written, matching the corresponding body expression.
    pub(crate) at: Location,
    /// Where it names its operator, or where its symbol stands: what a
    /// report of it points at.
    pub(crate) name: Location,
    /// The operator called.
    pub(crate) operator: OperatorRef,
    /// The generic arguments of the public operator signature.
    pub(crate) operator_generics: Vec<Argument>,
    /// How the call is written.
    pub(crate) form: Form,
    /// Its arguments as written, each with its name where it is given
    /// one, and the value the generic body reads it as.
    pub(crate) arguments: Vec<Given>,
    /// The output the call asks of a candidate in the generic body
    /// (`values::candidates::Wanted::place`).
    pub(crate) place: Option<Type>,
    /// What the operator's own requirement admits for its result there
    /// (`values::candidates::Wanted::among`).
    pub(crate) among: Option<Vec<Type>>,
    /// Whether `place` is the type the call writes for the operator's
    /// result (`values::candidates::Wanted::explicit_result`).
    pub(crate) explicit_result: bool,
    /// True in composition, where a call selects among the temporal
    /// candidates too (GEN-5).
    pub(crate) graph: bool,
    /// The lexical locals used to check a call inside a static anonymous
    /// body. Other calls use the declaration's own body.
    pub(crate) scope: Option<std::sync::Arc<[hir::Local]>>,
    /// The result type used to check the body when a candidate admitted it.
    pub(crate) result: Option<Type>,
    /// A place that takes the selected candidate's result in its own form.
    pub(crate) result_read: Option<InstanceResultRead>,
    /// An ERR-3 test of this call or its immutable binding.
    pub(crate) tag_test: Option<InstanceTagTest>,
}

/// An ERR-3 test of a provisional call's result, or of the immutable
/// binding it initializes, that each instance checks again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct InstanceTagTest {
    /// Whether the test asks for success.
    pub(crate) success: bool,
    /// Where the test is written.
    pub(crate) at: Location,
    /// The binding tested, where it is one.
    pub(crate) local: Option<hir::LocalId>,
    /// Whether the test keeps the result's type.
    pub(crate) keeps_result_type: bool,
}

/// The source place of a provisional call, including its failure scope.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct InstanceResultRead {
    /// The nullable type and its destination, or a comparison with null.
    pub(crate) expected: Option<(Type, String)>,
    /// The configuration read that scopes its failure.
    pub(crate) scope: hir::ConfigurationRead,
}

/// GEN-16h: readings of a constant option in its declaring scope, by
/// the distinct generic value types of the visible candidates.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OptionReadings {
    /// The contexts that accepted the expression, before candidate guards.
    pub(crate) fits: Vec<(Type, crate::types::Constant)>,
    /// ERR-9: a failed evaluation belongs only to a candidate taking this type.
    pub(crate) failed: Vec<Type>,
    /// The unplaced type for inference (GEN-2b) and value for precision (GEN-5h).
    pub(crate) original: Option<(Type, crate::types::Constant)>,
    /// GEN-13: bindings to reread the source when a dependent slot resolves.
    pub(crate) scope: Option<Vec<(Location, Type, Option<Argument>)>>,
}

/// One argument of an operator's call, before a candidate is selected.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Given {
    /// How it is written: in a position, or by a name. Which parameter
    /// of a candidate that is, is the candidate's to say (GEN-6).
    pub(crate) key: Key,
    /// GEN-6: a synthetic tie witness has no written argument.
    pub(crate) node: Option<SourceUse>,
    /// GEN-16h: a requirement option read in its declaring scope, once
    /// for each distinct generic value type the candidates accept.
    pub(crate) constant: Option<Arc<OptionReadings>>,
    /// True when it is read as the type of the parameter it is given
    /// to: see `values::candidates::typed_by_place`.
    pub(crate) by_place: bool,
    /// FN-17: read this static argument against the candidate's template.
    pub(crate) by_function: bool,
    /// A matching membership can leave this input for other arguments
    /// to resolve. It still has its original type for admission (GEN-3).
    pub(crate) type_evidence: bool,
    /// FN-17: an operator candidate can derive a different reflected input
    /// type for the same bare function name.
    pub(crate) dependent_callback: Option<Box<DependentCallback>>,
    /// Its value, read with nothing expected of it.
    pub(crate) value: Expr,
    /// GEN-18b: the function parameter of the enclosing body that this
    /// argument gives on, where `value` is the function an instance has in
    /// its place. Its laws are still those the body states.
    pub(crate) gives_on: Option<usize>,
    /// An explicitly typed packed input or a known public collection
    /// pattern that constrains the reading of a contextual operand.
    pub(crate) explicit: Option<Type>,
    /// GEN-2b, GEN-8b: the type the call writes for this entry of the
    /// operator's type pack. The operator's `requires` reads it,
    /// whatever a candidate takes the argument as.
    pub(crate) spelled: Option<Type>,
    /// True when that reading has been taken back, the argument being
    /// read again as the selected candidate's parameter: `value` is
    /// then not what stands.
    pub(crate) retried: bool,
}

/// Context from the enclosing operator for an independent bare callback trial.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DependentCallback {
    /// GEN-5m: the types this trial's dependent arguments supply in written order.
    pub(crate) inferred: Vec<Option<Type>>,
    /// The public callback template, with the ordinary enclosing inputs resolved.
    pub(crate) template: FunctionType,
    /// Positions of the arguments captured by the public dependent pack.
    pub(crate) supplied: Vec<usize>,
    /// Callback parameters supplied by the enclosing operator (FN-8).
    pub(crate) excluded: Vec<String>,
    /// Known bindings of the public operator's generics (GEN-2).
    pub(crate) substitutions: Vec<(Location, Argument)>,
    /// Generic value arguments the public call takes from defaults (GEN-8).
    pub(crate) defaulted: Vec<usize>,
    /// Source settings for checking the complete public call after the trial.
    pub(crate) call: Option<ReflectedCall>,
}

/// How a call writes an argument.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Key {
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
pub(crate) struct ReflectedCall {
    /// The operator's name as the call writes it.
    pub(crate) name: TokenSite,
    /// The call's argument list.
    pub(crate) list: SourceUse,
    /// Generics known from the call before reading any candidate's callback.
    pub(crate) found: Vec<Option<Argument>>,
    /// Whether the call writes generic arguments.
    pub(crate) said: bool,
}

/// An operand whose lifetime can outlast the typer that first read it.
#[derive(Clone)]
pub(crate) struct SourceUse {
    /// The analysis this occurrence belongs to.
    pub(crate) store: Arc<BodyStore>,
    /// The owner of both indices in the use.
    pub(crate) owner: OwnerId,
    /// The term and its written occurrence, including grouping.
    pub(crate) used: Use,
}

/// A graph whose tail returns if all these switches cover their enums
/// or both values of a `bool`, which an instance settles (FN-7, CTRL-6).
#[derive(Debug, Clone)]
pub(crate) struct GraphReturnCheck(pub(crate) Vec<Location>);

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
pub(crate) struct ReadInputs {
    pub(crate) values: Vec<ConstInput>,
    pub(crate) limit: Option<ConstInputFault>,
    /// A text the instance reads passed the budget, a conditional one
    /// included: a walk that makes the instance ends there (GEN-13).
    /// Lowering, which needs only `limit`, still writes the call.
    pub(crate) outgrown: bool,
}

impl Program {
    /// Whether a compile-time check in this declaration needs const inputs.
    pub fn needs_const_inputs(&self, declaration: Declaration) -> bool {
        self.const_demands
            .get(&declaration)
            .is_some_and(|slots| slots.values().any(|demand| *demand != Demand::StoreKey))
    }
}
