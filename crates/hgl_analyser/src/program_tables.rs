//! The tables [`Program`](crate::Program) keeps for the passes: their stored data and its
//! accessors, beside the program in the model (layer 3 of
//! `docs/architecture/analyser-layers.md`). The pass that fills a table
//! keeps the logic that fills and reads it; this module only says what
//! is stored, so the model names no pass (hgl-compiler#2016, stage 3 of
//! #1951).

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, OnceLock, RwLock};

use hgl_diagnostics::Location;

use crate::body::{OwnerId, Site, Use};
use crate::hir::{Callee, PackInput};
use crate::types::Type;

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
    /// instances, once for each origin and entry.
    pub(crate) fn record(&mut self, declaration: OwnerId, obligation: Obligation) {
        let uses = self.by_declaration.entry(declaration).or_default();
        if !uses
            .iter()
            .any(|old| old.origin == obligation.origin && old.entry == obligation.entry)
        {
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

// Layout and storage summaries (TYPE-1, TYPE-18): filled by
// `layout_queries`, `key_types` and `type_values`.

/// A query's location and the identities of the arguments it is checked with.
pub(crate) type QueryKey = (Location, Vec<(Location, String)>);
/// The identity each checked query answers.
pub(crate) type Values = HashMap<QueryKey, Type>;

/// A program may be lowered with different instance limits. Later lowerings
/// can add checked applications and parallel readers retain stable answers.
#[derive(Clone, Debug, Default)]
pub(crate) struct LayoutQueries(pub(crate) OnceLock<Arc<RwLock<Values>>>);

/// Summary of whether a type directly holds `f64`, or depends on generic
/// parameters / indexed pack members that could supply one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct StoredFloats {
    /// The type holds an `f64`.
    pub(crate) has_float: bool,
    /// The generic parameters that could supply one.
    pub(crate) parameters: HashSet<Location>,
    /// An indexed pack member could supply one.
    pub(crate) indexed: bool,
    /// The generic parameters the indexing keys read.
    pub(crate) keys: HashSet<Location>,
}

/// Cached fixed-point summary of which structs directly or generically hold `f64`.
#[derive(Debug, Clone)]
pub(crate) struct FloatStorage {
    /// Each struct's summary.
    pub(crate) structs: HashMap<(usize, usize), StoredFloats>,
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
    /// EXPR-15: an assignment whose place a later check reports.
    Assignment,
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
