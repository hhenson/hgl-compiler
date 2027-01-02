//! Local bindings, facts and control state of a typing read. A speculative
//! read snapshots the whole value so each field participates in rollback.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use hgl_diagnostics::Location;

use super::equal_types::EqualTypes;
use super::read_state::{BoundPack, ChildOrigin};
use super::{CapturedOutput, Fact, SourceUse};
use crate::{
    declared::same_type,
    hir::{
        Expr, ExprKind, FIELD_LOOP_LOCAL_PREFIX, Held, HeldEntry, Local, LocalId, PackKey, Stmt,
        ValueCategory,
    },
    program::LocalKind,
    substitution::EqualConstants,
    types::{Argument, Type},
};

/// The declaration index and assignment flags saved across a settled call.
pub(super) type SettledPath = (Rc<HashMap<Location, LocalId>>, Rc<Vec<bool>>);

/// The range over which a graph loop's body is read once for all of its passes
/// (CTRL-16), with any concrete passes evaluated at loop entry.
#[derive(Clone, PartialEq)]
#[cfg_attr(debug_assertions, derive(Debug))]
pub(super) struct RangeDomain {
    /// The written range expression.
    pub(super) domain: SourceUse,
    /// Concrete pass values when evaluated at entry (including bounds computed
    /// by own operators or value calls); `None` when bounds depend on an
    /// enclosing loop binder or generic parameter.
    pub(super) passes: Option<std::ops::Range<i64>>,
}

/// The local state a read owns. Modes and the requirement solver have separate state.
/// Other files read it through accessors and change it by the operations below.
// `PartialEq` compares two readers' states: the rollback check, and the
// context a memoised reading was read in (`super::readings`).
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(debug_assertions, derive(Debug))]
pub(super) struct Flow {
    /// The parameters and locals found so far.
    // Rc::make_mut copies only on a write while a snapshot still exists.
    // A TIME-3 header probe usually reads earlier locals without editing them.
    locals: Rc<Vec<Local>>,
    /// The local each declaration is, by where its name is declared.
    declared: Rc<HashMap<Location, LocalId>>,
    /// For each local, whether every path to here has given it a value
    /// (EXPR-3).
    assigned: Rc<Vec<bool>>,
    /// True when every path to here has returned from the function
    /// (CTRL-5).
    returned: bool,
    /// True once a statement this pass does not read has been met: it
    /// may return, so the function is not said to end with no value.
    unsure: bool,
    /// Inside a branch of an `if` whose condition is a connection, how
    /// many locals there were where the nearest such `if` began: a
    /// `var` before that is declared outside it (CTRL-14).
    temporal: Option<usize>,
    /// For a switch or a conditional whose tail would return on every
    /// path, the switches whose enum coverage must still be proved
    /// (CTRL-6, CTRL-14).
    returning_tails: HashMap<Location, Vec<Location>>,
    /// Names of active graph range passes with constant bounds (CTRL-16).
    unrolled_range_bindings: Vec<LocalId>,
    /// Those of the ranges whose body is read once for all of their passes,
    /// each with the range it is over and any concrete passes evaluated at
    /// loop entry (CTRL-16).
    range_domains: Vec<(LocalId, RangeDomain)>,
    /// Those of the ranges whose passes only an instance has (GEN-7j).
    pending_ranges: Vec<LocalId>,
    /// How many passes each range has that is being read one pass at a time,
    /// from the outermost (CTRL-16).
    range_counts: Vec<usize>,
    /// The local that is a node's injected `out`, its result (TIME-7).
    out: Option<LocalId>,
    /// Facts on the current path. Immutable bindings and input validity
    /// stay fixed during an evaluation. At a join keep what every path
    /// reaching it proves (ERR-3, ERR-12, EXPR-34, TIME-4).
    present: Vec<Fact>,
    /// Inferred bindings whose type depends on per-instance operator selection.
    provisional_locals: HashMap<LocalId, Type>,
    /// Immutable bindings whose initializer has already been rejected (ERR-9).
    rejected_locals: HashSet<Location>,
    /// Inferred bindings of a generic value parameter of no one known
    /// type, each with where that is declared (GEN-7d).
    untyped_locals: HashMap<LocalId, Location>,
    /// Inferred hook locals whose held value is non-nullable in at least
    /// one admitted instance (TYPE-14, GEN-7d).
    held_null_rejections: HashSet<Location>,
    /// Hook bindings that read a value even when given an endpoint (ERR-14).
    typed_lets: HashSet<Location>,
    /// The locals a capability has been bound to, each with the
    /// capability it is: `let bound = clock` (TIME-8: "Binding one to a
    /// `let` ... [is a use]"). The local is then the capability under
    /// another name, and is held to the same rule, whether or not core
    /// has given the capability a type.
    aliases: HashMap<LocalId, LocalId>,
    /// Where each inferred `let` holding a child endpoint comes from
    /// (ERR-14). Known paths still require the same guards at a read.
    bound_children: HashMap<LocalId, ChildOrigin>,
    /// EXPR-34.9: immutable bindings whose presence is known at graph build.
    cast_bindings: HashSet<Location>,
    /// The locals a capture is bound to, each with what its `.value`
    /// is (ERR-7: "What it gives is bound with `let` and read through
    /// two connections").
    captures: HashMap<LocalId, CapturedOutput>,
    /// True once `start`, or a handler an input's wake runs, has used the
    /// node's scheduler or alarm, which may then wake it (TIME-3).
    driven: bool,
    /// True while such a handler is read: its header subscribes to an
    /// input and has no `scheduled()` alone or as a top-level conjunct.
    input_woken: bool,
    /// Where the node writes `modified([])`, which subscribes to no
    /// input: the node's scheduler or alarm is what wakes the handler
    /// (TIME-3). The hooks may be written in any order, so each is
    /// judged when the whole node has been read.
    undriven: Vec<Location>,
    /// Active computed-pack passes, from the outermost to the current one.
    pack_passes: Vec<(String, PackKey)>,
    /// GEN-17: loop binding and pack during a declaration admission read.
    symbolic_keys: Vec<(Location, Location)>,
    /// CTRL-16: the name's constant in each struct field pass and each range
    /// pass being read.
    field_passes: Vec<(Location, Argument)>,
    /// GEN-10h: the field selected by each pending struct loop.
    fields: Vec<FieldBinding>,
    /// CTRL-16: first binders that might be field names once a graph
    /// instance supplies the sequence type. They have no field bounds yet.
    possible_field_names: Vec<LocalId>,
    /// Packs bound by `let`. Only their individual entries reach lowering.
    bound_packs: HashMap<LocalId, BoundPack>,
    /// Guards and chosen sides of the active declaration admission reads.
    admission_guards: Vec<(SourceUse, bool)>,
    /// Pack members read in the current admission arms.
    arm_pack_lookups: Vec<ArmPackLookup>,
    /// The generic value parameters of the declaration being read that
    /// its `requires` binds, each where it is declared with the constant
    /// it is bound to (GEN-3: "A positive conjunctive equality may bind
    /// one unresolved generic from known data"): `M` of `requires M ==
    /// .slow` is `.slow` where the body gives it to an option.
    bound: Vec<(Location, Argument)>,
    /// The constants its `requires` says are the same: a generic value
    /// parameter and what it stands for in a type (GEN-7, D1).
    equated: EqualConstants,
    /// The structs its `requires` says a type is, or inherits from (GEN-3e,
    /// GEN-7d).
    stated_structs: Vec<(StatedOf, Type)>,
    /// The combinations of types and values that its `requires` leaves, for
    /// each group of related parameters (GEN-3b.5, GEN-7d). `Rc` shares one
    /// list between the copies of this state.
    stated_trials: Rc<[Vec<Trial>]>,
    /// Exact type relationships used in declaration-time conversions (GEN-7d).
    equal_types: Rc<EqualTypes>,
    /// Whether it rules out every combination, so that what it lists
    /// authorizes nothing (GEN-3b.5).
    nothing_left: bool,
    /// The one side of an `||` of the `requires` that a use is judged by
    /// (GEN-7b, GEN-7c). A reading kept under another is none of this one.
    side: Option<SourceUse>,
    /// What is assumed of an entry of a type pack in that trial (GEN-10h).
    entry_sides: Vec<EntrySide>,
}

/// GEN-7b, condition 2: one side of an `||` within an `each`, assumed of one
/// entry of the pack and of no other.
#[derive(Clone, PartialEq)]
#[cfg_attr(debug_assertions, derive(Debug))]
pub(super) struct EntrySide {
    /// The entry, as a use names its type.
    pub(super) entry: Type,
    /// The name that the `each` binds, and where.
    pub(super) name: String,
    pub(super) bound: Location,
    /// Whether the name is a type, and not a key.
    pub(super) of_types: bool,
    /// The body of the `each` with that side alone.
    pub(super) body: SourceUse,
}

/// One combination of what a `requires` leaves for the parameters it bounds,
/// each where it is declared. Rc shares choices within a group (GEN-7d, GEN-10).
pub(super) type Trial = Vec<(Location, Rc<Argument>)>;

/// A conversion map borrows each argument from its group so independent
/// choices can reuse even a large constant across the product (GEN-7d).
type BorrowedTrial<'a> = Vec<(Location, &'a Argument)>;

/// GEN-17: a written member and the guard assumptions when it was read.
#[derive(Clone, PartialEq)]
#[cfg_attr(debug_assertions, derive(Debug))]
pub(super) struct ArmPackLookup {
    /// The reflected member type.
    pub(super) member: Type,
    /// The prefix of the admission guard stack that applied to the lookup.
    pub(super) guards: usize,
}

/// A type of a body that its `requires` can state a struct for.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum StatedOf {
    /// A type parameter, `T`, or the member of a pack at a key, `Ps[k]`.
    Type(Type),
    /// Every element of this pack meets the bound. Its minimum proves
    /// which positional reads reach an element (GEN-7d, GEN-10).
    PackElements {
        pack: Location,
        minimum: u64,
        positional: bool,
    },
    /// The type of each field of the struct parameter declared here, in a
    /// loop over them.
    Fields(Location),
}

/// CTRL-15, GEN-19b: the constant name and the optional second local
/// select the same field type, including its finite bounds (GEN-10h).
#[derive(Clone, PartialEq)]
#[cfg_attr(debug_assertions, derive(Debug))]
pub(super) struct FieldBinding {
    /// The local holding the field name.
    pub(super) name: LocalId,
    /// The type of the struct being traversed.
    pub(super) over: Type,
    /// Identity of the field type, at the value binder or the sole name.
    pub(super) at: Location,
    /// How diagnostics display that type.
    pub(super) label: String,
    /// Types allowed by the enclosing positive bounds, if finite.
    pub(super) choices: Option<Vec<Type>>,
}

impl FieldBinding {
    /// The symbolic field type before a concrete pass.
    pub(super) fn ty(&self) -> Type {
        Type::Parameter {
            at: self.at,
            name: self.label.clone(),
        }
    }
}

/// Where the loops being read stand: [`Flow::leave_loop`] cuts back to it.
pub(super) struct LoopMark {
    ranges: usize,
    range_domains: usize,
    pending_ranges: usize,
    fields: usize,
    possible_field_names: usize,
    stated_trials: Rc<[Vec<Trial>]>,
    equal_types: Rc<EqualTypes>,
    nothing_left: bool,
}

/// What a read asks of its flow.
impl Flow {
    /// Remember an immutable binding of a plain connection cast (EXPR-34).
    pub(super) fn record_cast(&mut self, local: LocalId) {
        self.cast_bindings.insert(self.locals[local].at);
    }

    /// Whether this name holds a cast settled while wiring (EXPR-34).
    pub(super) fn holds_cast(&self, local: LocalId) -> bool {
        self.cast_bindings.contains(&self.locals[local].at)
    }

    /// The parameters and locals found so far.
    pub(super) fn locals(&self) -> &[Local] {
        &self.locals
    }

    /// The local each declaration is, by where its name is declared.
    pub(super) fn declared(&self) -> &HashMap<Location, LocalId> {
        &self.declared
    }

    /// For each local, whether every path to here has given it a value (EXPR-3).
    pub(super) fn assigned(&self) -> &[bool] {
        &self.assigned
    }

    /// Whether every path to here has returned (CTRL-5).
    pub(super) fn returned(&self) -> bool {
        self.returned
    }

    /// Whether a statement this pass does not read may have returned.
    pub(super) fn unsure(&self) -> bool {
        self.unsure
    }

    /// How many locals there were where the nearest `if` selected at runtime
    /// began (CTRL-14).
    pub(super) fn temporal(&self) -> Option<usize> {
        self.temporal
    }

    /// The switches each tail's return waits for (CTRL-6, CTRL-14).
    pub(super) fn returning_tails(&self) -> &HashMap<Location, Vec<Location>> {
        &self.returning_tails
    }

    /// The names of the graph range passes being read (CTRL-16).
    pub(super) fn unrolled_range_bindings(&self) -> &[LocalId] {
        &self.unrolled_range_bindings
    }

    /// The local that is the node's injected `out` (TIME-7).
    pub(super) fn out(&self) -> Option<LocalId> {
        self.out
    }

    /// What tests have proved here (ERR-12, TIME-4).
    pub(super) fn present(&self) -> &[Fact] {
        &self.present
    }

    /// The bindings whose type an instance's selection decides.
    pub(super) fn provisional_locals(&self) -> &HashMap<LocalId, Type> {
        &self.provisional_locals
    }

    /// The bindings of a generic value parameter of no one known type (GEN-7d).
    pub(super) fn untyped_locals(&self) -> &HashMap<LocalId, Location> {
        &self.untyped_locals
    }

    /// The capability each local bound to one is (TIME-8).
    pub(super) fn aliases(&self) -> &HashMap<LocalId, LocalId> {
        &self.aliases
    }

    /// Where each `let` that holds a child endpoint comes from (ERR-14).
    pub(super) fn bound_children(&self) -> &HashMap<LocalId, ChildOrigin> {
        &self.bound_children
    }

    /// Whether `local` is a `let` that holds a child endpoint (ERR-14). The
    /// locals of an instance say so themselves: where the child comes from is
    /// known only while the body is read (GEN-7).
    pub(super) fn holds_child(&self, local: LocalId) -> bool {
        self.locals[local].holds == Some(Held::Child) || self.bound_children.contains_key(&local)
    }

    /// What the `.value` of each bound capture is (ERR-7).
    pub(super) fn captures(&self) -> &HashMap<LocalId, CapturedOutput> {
        &self.captures
    }

    /// Whether `start`, or a handler an input's wake runs, has used the
    /// node's scheduler or alarm (TIME-3).
    pub(super) fn driven(&self) -> bool {
        self.driven
    }

    /// The computed-pack passes being read, the outermost first.
    pub(super) fn pack_passes(&self) -> &[(String, PackKey)] {
        &self.pack_passes
    }

    /// The ranges being read whose passes are read as one, each with the
    /// name it binds, from the outermost.
    pub(super) fn range_domains(&self) -> &[(LocalId, RangeDomain)] {
        &self.range_domains
    }

    /// The names of the ranges being read whose passes only an instance has
    /// (GEN-7j, CTRL-16).
    pub(super) fn pending_ranges(&self) -> &[LocalId] {
        &self.pending_ranges
    }

    /// How many passes each range has that is read one pass at a time.
    pub(super) fn range_counts(&self) -> &[usize] {
        &self.range_counts
    }

    /// The constant each loop pass being read gives its name: a struct's
    /// field, or a range's value (CTRL-16).
    pub(super) fn field_passes(&self) -> &[(Location, Argument)] {
        &self.field_passes
    }

    /// Pending field bindings, outermost first.
    pub(super) fn fields(&self) -> &[FieldBinding] {
        &self.fields
    }

    /// First binders of graph loops whose layout is still unknown.
    pub(super) fn possible_field_names(&self) -> &[LocalId] {
        &self.possible_field_names
    }

    /// The packs bound by `let`.
    pub(super) fn bound_packs(&self) -> &HashMap<LocalId, BoundPack> {
        &self.bound_packs
    }

    /// Guard assumptions within the active admission arms (CTRL-16).
    pub(super) fn admission_guards(&self) -> &[(SourceUse, bool)] {
        &self.admission_guards
    }

    /// Pack lookups already read in the active arms (GEN-17, ERR-9).
    pub(super) fn arm_pack_lookups(&self) -> &[ArmPackLookup] {
        &self.arm_pack_lookups
    }

    /// The generic value parameters with a constant (GEN-3).
    pub(super) fn bound(&self) -> &[(Location, Argument)] {
        &self.bound
    }

    /// The constants that the `requires` says are the same (GEN-7, D1).
    pub(super) fn equated(&self) -> &EqualConstants {
        &self.equated
    }

    /// The structs that a type of the body is known to be, or to inherit
    /// from (GEN-7d).
    pub(super) fn stated_structs(&self) -> &[(StatedOf, Type)] {
        &self.stated_structs
    }

    /// GEN-7d, GEN-3b.5: each combination that the `requires` leaves for the
    /// parameters `named`, with those related to them. `None` where it bounds
    /// none of them, or where there are more than can be tried.
    pub(super) fn stated_trials(&self, named: &[Location]) -> Option<Vec<BorrowedTrial<'_>>> {
        // Every trial of a group gives the same parameters.
        let groups = self
            .stated_trials
            .iter()
            .filter(|trials| (trials.iter().take(1).flatten()).any(|(at, _)| named.contains(at)));
        let mut all: Option<Vec<BorrowedTrial<'_>>> = None;
        for group in groups {
            let so_far = all.unwrap_or_else(|| vec![Vec::new()]);
            let count = so_far.len().saturating_mul(group.len());
            if count > crate::INSTANCES {
                return None;
            }
            let mut combined = Vec::with_capacity(count);
            for trial in &so_far {
                for more in group {
                    let mut map = Vec::with_capacity(trial.len() + more.len());
                    map.extend_from_slice(trial);
                    map.extend(more.iter().map(|(at, given)| (*at, given.as_ref())));
                    combined.push(map);
                }
            }
            all = Some(combined);
        }
        all
    }

    /// Symbolic types for conversion checking, unless the bounds rule out every trial.
    pub(super) fn equal_types(&self) -> Option<Rc<EqualTypes>> {
        (!self.nothing_left).then(|| Rc::clone(&self.equal_types))
    }

    /// GEN-7d: only parameters with finite choices need a trial.
    pub(super) fn trial_parameters(&self) -> impl Iterator<Item = Location> + '_ {
        self.stated_trials
            .iter()
            .filter_map(|group| group.first())
            .flatten()
            .map(|(at, _)| *at)
    }

    /// Whether the `requires` rules out all that it lists (GEN-3b.5).
    pub(super) fn nothing_left(&self) -> bool {
        self.nothing_left
    }

    /// The type of the parameter `at` in each combination that is left
    /// (GEN-3b.5), none where the `requires` lists none for it.
    pub(super) fn types_left(&self, at: Location) -> Vec<Type> {
        let mut types: Vec<Type> = Vec::new();
        for (of, given) in self.stated_trials.iter().flatten().flatten() {
            if let Argument::Type(ty) = given.as_ref()
                && *of == at
                && !types.contains(ty)
            {
                types.push(ty.clone());
            }
        }
        types
    }

    /// The type of the parameter `at` in every combination that is left,
    /// where that is one type (GEN-3b.5).
    pub(super) fn only_type_left(&self, at: Location) -> Option<Type> {
        let mut types = self
            .stated_trials
            .iter()
            .flatten()
            .flatten()
            .filter_map(|(of, given)| match given.as_ref() {
                Argument::Type(ty) if *of == at => Some(ty),
                _ => None,
            });
        let only = types.next()?;
        types
            .all(|ty| same_type(ty, only) == Some(true))
            .then(|| only.clone())
    }
}

/// The locals: declared, settled, and handed over where a read ends.
impl Flow {
    /// Adds a local that a name declares. `assigned` says whether it has a
    /// value from the start (EXPR-3).
    pub(super) fn declare(&mut self, local: Local, assigned: bool) -> LocalId {
        let at = local.at;
        let id = self.add_local(local, assigned);
        Rc::make_mut(&mut self.declared).insert(at, id);
        id
    }

    /// Adds a local the reader makes for itself: it has a value, and no
    /// declaration is found as it ([`Flow::declared`]).
    pub(super) fn declare_unnamed(&mut self, local: Local) -> LocalId {
        self.add_local(local, true)
    }

    /// Holds `value`, which is evaluated once and read more than once, in a
    /// `let` of `category` with no written name, declared in `statements`. It
    /// gives the read of that local.
    pub(super) fn hold(
        &mut self,
        value: Expr,
        category: ValueCategory,
        statements: &mut Vec<Stmt>,
    ) -> Expr {
        let local = self.locals.len();
        let (ty, at) = (value.ty.clone(), value.at);
        self.declare_unnamed(Local {
            name: format!("{FIELD_LOOP_LOCAL_PREFIX}{local}"),
            at,
            kind: LocalKind::Let,
            ty: ty.clone(),
            category,
            holds: None,
        });
        statements.push(Stmt::Declare {
            local,
            value: Some(value),
        });
        Expr {
            kind: ExprKind::Local(local),
            ty,
            at,
            category,
            widened: false,
        }
    }

    fn add_local(&mut self, local: Local, assigned: bool) -> LocalId {
        let id = self.locals.len();
        Rc::make_mut(&mut self.locals).push(local);
        Rc::make_mut(&mut self.assigned).push(assigned);
        id
    }

    /// Reads on with `locals`, another scope's. Their declarations are
    /// found once [`Flow::index_locals`] has read them.
    pub(super) fn replace_locals(&mut self, locals: Vec<Local>) {
        self.locals = Rc::new(locals);
    }

    /// Exchanges the locals with a graph's, for one reading in its scope.
    pub(super) fn swap_locals(&mut self, locals: &mut Vec<Local>) {
        std::mem::swap(Rc::make_mut(&mut self.locals), locals);
    }

    /// Finds each local by its declaration again, all of them assigned.
    pub(super) fn index_locals(&mut self) {
        self.declared = Rc::new(
            self.locals
                .iter()
                .enumerate()
                .map(|(id, local)| (local.at, id))
                .collect(),
        );
        self.assigned = Rc::new(vec![true; self.locals.len()]);
    }

    /// What [`Flow::index_locals`] replaces, for a call settled while its
    /// body is still being read. [`Flow::leave_settled`] puts it back.
    pub(super) fn settled_path(&self) -> SettledPath {
        (self.declared.clone(), self.assigned.clone())
    }

    /// Goes back to the path that [`Flow::settled_path`] kept. A local
    /// declared since is in scope no more.
    pub(super) fn leave_settled(&mut self, (declared, assigned): SettledPath) {
        self.declared = declared;
        self.assigned = Rc::new(restored(&assigned, self.locals.len(), true));
    }

    /// ERR-14: a written type makes this binding a whole read.
    pub(super) fn record_typed_let(&mut self, at: Location) {
        self.typed_lets.insert(at);
    }

    /// The hook bindings with a written type, for the TIME-7 pass.
    pub(super) fn typed_lets(&self) -> &HashSet<Location> {
        &self.typed_lets
    }

    /// Leaves every local out of scope (UNIT-7).
    pub(super) fn leave_locals_out(&mut self) {
        self.locals = Rc::default();
        self.declared = Rc::default();
        self.assigned = Rc::default();
        self.held_null_rejections.clear();
        self.typed_lets.clear();
    }

    /// Hands over the locals at the end of a read.
    pub(super) fn take_locals(&mut self) -> Vec<Local> {
        Rc::unwrap_or_clone(std::mem::take(&mut self.locals))
    }

    /// Hands over one default's locals and leaves nothing of it to the next
    /// (UNIT-7).
    pub(super) fn take_default_locals(&mut self) -> Vec<Local> {
        self.declared = Rc::default();
        self.assigned = Rc::default();
        self.returned = false;
        self.take_locals()
    }

    /// Says whether a local holds a value or a connection (EXPR-3).
    pub(super) fn settle_category(&mut self, local: LocalId, category: ValueCategory) {
        Rc::make_mut(&mut self.locals)[local].category = category;
    }

    /// Gives a local the type its initializer settled to.
    pub(super) fn settle_type(&mut self, local: LocalId, ty: Type) {
        Rc::make_mut(&mut self.locals)[local].ty = ty;
    }
}

/// What a new local is.
impl Flow {
    /// The local is a capability under another name (TIME-8).
    pub(super) fn record_alias(&mut self, local: LocalId, capability: LocalId) {
        self.aliases.insert(local, capability);
    }

    /// The local holds the child endpoint `origin` (ERR-14).
    pub(super) fn record_child(&mut self, local: LocalId, origin: ChildOrigin) {
        if matches!(self.locals[local].ty, Type::Endpoint(_)) {
            Rc::make_mut(&mut self.locals)[local].holds = Some(Held::Child);
        }
        self.bound_children.insert(local, origin);
    }

    /// The local holds `entry`, a whole entry of a pack of temporal inputs,
    /// whose identity is `origin` (ERR-14, FN-19).
    pub(super) fn record_held_entry(
        &mut self,
        local: LocalId,
        entry: HeldEntry,
        origin: ChildOrigin,
    ) {
        Rc::make_mut(&mut self.locals)[local].holds = Some(Held::Entry(entry));
        self.bound_children.insert(local, origin);
    }

    /// The local holds the endpoint of the temporal input declared at
    /// `input` (ERR-14).
    pub(super) fn record_held_input(&mut self, local: LocalId, input: Location) {
        Rc::make_mut(&mut self.locals)[local].holds = Some(Held::Input(input));
    }

    /// The local holds a capture whose `.value` is `output` (ERR-7).
    pub(super) fn record_capture(&mut self, local: LocalId, output: CapturedOutput) {
        self.captures.insert(local, output);
    }

    /// The local's type waits for an instance's selection, `ty` until then.
    pub(super) fn record_provisional(&mut self, local: LocalId, ty: Type) {
        self.provisional_locals.insert(local, ty);
    }

    /// Remember a rejected initializer while this reading owns the binding.
    pub(super) fn record_rejected_local(&mut self, local: LocalId) {
        self.rejected_locals.insert(self.locals[local].at);
    }

    /// Whether an expression's root reads an already rejected binding.
    pub(super) fn reads_rejected_local(&self, value: &Expr) -> bool {
        let root = value.place_root();
        if let ExprKind::Block {
            value: Some(tail), ..
        } = &root.kind
        {
            return self.reads_rejected_local(tail);
        }
        matches!(root.kind, ExprKind::Local(local) | ExprKind::Narrowed(local)
            if self.locals.get(local).is_some_and(|local| self.rejected_locals.contains(&local.at)))
    }

    /// The local holds the generic value parameter declared at `parameter`,
    /// of no one known type (GEN-7d).
    pub(super) fn record_untyped(&mut self, local: LocalId, parameter: Location) {
        self.untyped_locals.insert(local, parameter);
    }

    /// A written null does not fit this held value in every instance.
    pub(super) fn record_held_null_rejection(&mut self, local: LocalId) {
        self.held_null_rejections.insert(self.locals[local].at);
    }

    /// Whether some instance rejects a null assigned to this held value.
    pub(super) fn rejects_held_null(&self, local: LocalId) -> bool {
        self.held_null_rejections.contains(&self.locals[local].at)
    }

    /// The local names a pack (FN-19).
    pub(super) fn record_pack(&mut self, local: LocalId, pack: BoundPack) {
        self.bound_packs.insert(local, pack);
    }

    /// GEN-7b: this read represents any pass of the pack key loop.
    /// The surrounding speculative read restores the enclosing bindings.
    pub(super) fn bind_symbolic_key(&mut self, key: Location, pack: Location) {
        self.symbolic_keys.push((key, pack));
    }

    /// GEN-7c.5: the key bindings whose values a pass will supply.
    pub(super) fn symbolic_key_names(&self) -> impl Iterator<Item = Location> + '_ {
        self.symbolic_keys.iter().map(|&(key, _)| key)
    }

    /// The pack whose key this iteration binding represents (GEN-17).
    pub(super) fn symbolic_pack(&self, key: Location) -> Option<Location> {
        self.symbolic_keys
            .iter()
            .find_map(|(at, pack)| (*at == key).then_some(*pack))
    }

    /// A guard assumption holds until its admission read is taken back.
    pub(super) fn assume_admission_guard(&mut self, guard: SourceUse, selected: bool) {
        self.admission_guards.push((guard, selected));
    }

    /// Keep lookups with their guard context as their types flow into locals.
    pub(super) fn record_arm_pack_lookups(&mut self, members: Vec<Type>) {
        let guards = self.admission_guards.len();
        self.arm_pack_lookups.extend(
            members
                .into_iter()
                .map(|member| ArmPackLookup { member, guards }),
        );
    }
}

/// What tests have proved where the pass is reading.
impl Flow {
    /// Adds proved facts. They hold until [`Flow::cut_facts`].
    pub(super) fn prove(&mut self, facts: impl IntoIterator<Item = Fact>) {
        self.present.extend(facts);
    }

    /// Cuts the facts back to the first `frame`, where a branch or a block
    /// ends.
    pub(super) fn cut_facts(&mut self, frame: usize) {
        self.present.truncate(frame);
    }

    /// Mark the facts and bindings in scope before reading a block or arm.
    pub(super) fn proof_frame(&self) -> (usize, LocalId) {
        (self.present.len(), self.locals.len())
    }

    /// Take the path's new proofs for the join, leaving its siblings the
    /// entry facts. Only bindings visible on entry survive (ERR-3, ERR-12,
    /// EXPR-34, TIME-4). A child's binding is the root of its path.
    pub(super) fn take_proofs(&mut self, (frame, outside): (usize, LocalId)) -> Vec<Fact> {
        fn root(fact: &Fact) -> LocalId {
            match fact {
                Fact::Present(local)
                | Fact::Valid(local)
                | Fact::Success(local)
                | Fact::Failure(local)
                | Fact::Struct(local, _) => *local,
                Fact::AllValid(path) | Fact::ChildValid(path) | Fact::ChildAdmitted(path) => {
                    path.input
                }
                Fact::DeferredPackGuard { pack, .. } | Fact::DeferredChildGuard { pack, .. } => {
                    *pack
                }
            }
        }
        self.present
            .drain(frame..)
            .filter(|fact| root(fact) < outside)
            .collect()
    }

    /// Reads on with the facts of another place, and gives those known
    /// here, for the caller to put back.
    pub(super) fn replace_facts(&mut self, facts: Vec<Fact>) -> Vec<Fact> {
        std::mem::replace(&mut self.present, facts)
    }
}

/// The path being read: what is assigned on it, and whether it returned. A
/// path that has ended is given as those two.
impl Flow {
    /// Gives a local its value (CTRL-11).
    pub(super) fn assign(&mut self, local: LocalId) {
        Rc::make_mut(&mut self.assigned)[local] = true;
    }

    /// Takes every local as assigned, after a form that is not read.
    pub(super) fn assign_all(&mut self) {
        Rc::make_mut(&mut self.assigned).fill(true);
    }

    /// Begins a path on which nothing has returned.
    pub(super) fn begin_path(&mut self) {
        self.returned = false;
    }

    /// Goes back to the path as it stood at `assigned` and `returned`. A
    /// local declared since is `since`: assigned, when its block has ended;
    /// not assigned, when it is a `switch` case's (UNIT-12).
    pub(super) fn resume(&mut self, assigned: &[bool], returned: bool, since: bool) {
        self.assigned = Rc::new(restored(assigned, self.locals.len(), since));
        self.returned = returned;
    }

    /// Reads on where two branches meet (CTRL-5, CTRL-11).
    pub(super) fn join(&mut self, first: (&[bool], bool), second: (&[bool], bool)) {
        self.assigned = Rc::new(joined(first, second, self.locals.len()));
        self.returned = first.1 && second.1;
    }

    /// Reads on after an operand that may not be evaluated, where this path
    /// meets the one that skipped it (EXPR-6).
    pub(super) fn join_skipped(&mut self, assigned: &[bool], returned: bool) {
        self.assigned = Rc::new(joined(
            (&self.assigned, self.returned),
            (assigned, returned),
            self.locals.len(),
        ));
        self.returned = returned;
    }

    /// Reads on after a `switch` that leaves no value out, from the end of
    /// each case (CTRL-11).
    pub(super) fn join_cases(&mut self, ends: &[(Vec<bool>, bool)]) {
        self.assigned = Rc::new(
            (0..self.locals.len())
                .map(|local| {
                    // A local a later case declares is not assigned at the end
                    // of an earlier one.
                    ends.iter().all(|(assigned, returned)| {
                        *returned || assigned.get(local).copied().unwrap_or(false)
                    })
                })
                .collect(),
        );
        self.returned = ends.iter().all(|(_, returned)| *returned);
    }

    /// Enters a branch selected at runtime: a `var` of now is declared
    /// outside it (CTRL-14).
    pub(super) fn enter_runtime_branch(&mut self) {
        self.temporal = Some(self.locals.len());
    }

    /// Leaves it for `outer`, what [`Flow::temporal`] was before.
    pub(super) fn leave_runtime_branch(&mut self, outer: Option<usize>) {
        self.temporal = outer;
    }

    /// Enters an anonymous function: a `return` is its own (CTRL-5).
    pub(super) fn enter_function(&mut self) {
        self.temporal = None;
        self.returned = false;
        self.unsure = false;
    }
}

/// The generic value parameters with a constant, and the loop passes that
/// bind more of them.
impl Flow {
    /// Sets what the declaration's `requires` binds (GEN-3) and equates
    /// (GEN-7, D1).
    pub(super) fn bind_generics(
        &mut self,
        bound: Vec<(Location, Argument)>,
        equated: EqualConstants,
    ) {
        self.bound = bound;
        self.equated = equated;
    }

    /// Sets which structs the `requires` says its types are (GEN-7d).
    pub(super) fn state_structs(&mut self, stated: Vec<(StatedOf, Type)>) {
        self.stated_structs = stated;
    }

    /// Sets the combinations that the `requires` leaves (GEN-7d), `None`
    /// where it rules out every one.
    pub(super) fn state_trials(&mut self, stated: Option<Vec<Vec<Trial>>>) {
        self.nothing_left = stated.is_none();
        self.stated_trials = stated.unwrap_or_default().into();
    }

    /// Judges by one side of the `requires`, and by what it says of an entry
    /// (GEN-7b, GEN-7c), until the reading is taken back.
    pub(super) fn assume_side(&mut self, side: Option<SourceUse>, entries: Vec<EntrySide>) {
        self.side = side;
        self.entry_sides = entries;
    }

    /// The side of the `requires` that is being tried.
    pub(super) fn side(&self) -> Option<&SourceUse> {
        self.side.as_ref()
    }

    /// What is assumed of an entry of a type pack.
    pub(super) fn entry_sides(&self) -> &[EntrySide] {
        &self.entry_sides
    }

    /// Sets the exact relationships used to check conversions (GEN-7d).
    pub(super) fn state_equal_types(&mut self, types: EqualTypes) {
        self.equal_types = Rc::new(types);
    }

    /// Enters the pass of a pack's `key`, which `name` reads as `bound`
    /// (FN-19, CTRL-16). Gives what [`Flow::leave_pack_pass`] takes.
    pub(super) fn enter_pack_pass(
        &mut self,
        bound: (Location, Argument),
        name: String,
        key: PackKey,
    ) -> usize {
        let outer = self.bound.len();
        self.bound.push(bound);
        self.pack_passes.push((name, key));
        outer
    }

    /// Leaves the pass [`Flow::enter_pack_pass`] entered.
    pub(super) fn leave_pack_pass(&mut self, outer: usize) {
        self.pack_passes.pop();
        self.bound.truncate(outer);
    }

    /// Enters the pass of a struct's field, which the name declared at `at`
    /// reads as `field` (CTRL-16).
    pub(super) fn enter_field_pass(&mut self, at: Location, field: Argument) {
        self.field_passes.push((at, field));
    }

    /// Leaves the pass [`Flow::enter_field_pass`] entered.
    pub(super) fn leave_field_pass(&mut self) {
        self.field_passes.pop();
    }

    /// Where the loops being read stand, for [`Flow::leave_loop`].
    pub(super) fn loop_mark(&self) -> LoopMark {
        LoopMark {
            ranges: self.unrolled_range_bindings.len(),
            range_domains: self.range_domains.len(),
            pending_ranges: self.pending_ranges.len(),
            fields: self.fields.len(),
            possible_field_names: self.possible_field_names.len(),
            // Share the outer conversion bounds until a field loop replaces them.
            stated_trials: Rc::clone(&self.stated_trials),
            equal_types: Rc::clone(&self.equal_types),
            nothing_left: self.nothing_left,
        }
    }

    /// Binds the names of a range with constant bounds (CTRL-16).
    pub(super) fn bind_range(&mut self, names: &[LocalId]) {
        self.unrolled_range_bindings.extend_from_slice(names);
    }

    /// The range that `name`, bound by [`Flow::bind_range`], is over: its
    /// passes are read as one.
    pub(super) fn bind_range_domain(&mut self, name: LocalId, domain: RangeDomain) {
        self.range_domains.push((name, domain));
    }

    /// The passes of the range that binds `name` are each instance's (GEN-7j).
    pub(super) fn bind_pending_range(&mut self, name: LocalId) {
        self.pending_ranges.push(name);
    }

    /// Enters one of the `count` passes of a range, which the name declared at
    /// `at` reads as `value` (CTRL-16).
    pub(super) fn enter_range_pass(&mut self, at: Location, value: Argument, count: usize) {
        self.enter_field_pass(at, value);
        self.range_counts.push(count);
    }

    /// Leaves the pass [`Flow::enter_range_pass`] entered.
    pub(super) fn leave_range_pass(&mut self) {
        self.range_counts.pop();
        self.leave_field_pass();
    }

    /// Register a selection until the loop ends.
    pub(super) fn bind_field(&mut self, field: FieldBinding) {
        self.fields.push(field);
    }

    /// Keep a possible field name in scope until the end of its loop.
    pub(super) fn bind_possible_field_name(&mut self, name: LocalId) {
        self.possible_field_names.push(name);
    }

    /// Keep the finite domain available to type checks below selection.
    pub(super) fn set_field_choices(&mut self, choices: Vec<Type>) {
        if let Some(field) = self.fields.last_mut() {
            field.choices = Some(choices);
        }
    }

    /// Leaves the loop entered at `outer`.
    pub(super) fn leave_loop(&mut self, outer: LoopMark) {
        self.unrolled_range_bindings.truncate(outer.ranges);
        self.range_domains.truncate(outer.range_domains);
        self.pending_ranges.truncate(outer.pending_ranges);
        self.fields.truncate(outer.fields);
        self.possible_field_names
            .truncate(outer.possible_field_names);
        self.stated_trials = outer.stated_trials;
        self.equal_types = outer.equal_types;
        self.nothing_left = outer.nothing_left;
    }
}

/// The facts of a body.
impl Flow {
    /// The path has returned (CTRL-5).
    pub(super) fn record_return(&mut self) {
        self.returned = true;
    }

    /// A statement was not read, and may return.
    pub(super) fn record_unread(&mut self) {
        self.unsure = true;
    }

    /// The tail at `at` returns once the coverage of `switches` is proved;
    /// `None` where it waits for none (CTRL-6, CTRL-14).
    pub(super) fn record_returning_tail(&mut self, at: Location, switches: Option<Vec<Location>>) {
        match switches {
            Some(switches) => self.returning_tails.insert(at, switches),
            None => self.returning_tails.remove(&at),
        };
    }

    /// The local is the node's injected `out` (TIME-7).
    pub(super) fn record_out(&mut self, local: LocalId) {
        self.out = Some(local);
    }

    /// `start`, or a handler an input's wake runs, uses the node's
    /// scheduler or alarm (TIME-3).
    pub(super) fn record_driven(&mut self) {
        self.driven = true;
    }

    /// Whether the handler being read is one an input's wake runs with no
    /// wake of the scheduler or alarm due (TIME-3).
    pub(super) fn input_woken(&self) -> bool {
        self.input_woken
    }

    /// Notes whether the handler now read is one an input's wake runs.
    pub(super) fn set_input_woken(&mut self, woken: bool) {
        self.input_woken = woken;
    }

    /// The node writes `modified([])` at `selector`; one is kept once
    /// (TIME-3).
    pub(super) fn record_undriven(&mut self, selector: Location) {
        if !self.undriven.contains(&selector) {
            self.undriven.push(selector);
        }
    }

    /// Hands over the selectors [`Flow::record_undriven`] kept.
    pub(super) fn take_undriven(&mut self) -> Vec<Location> {
        std::mem::take(&mut self.undriven)
    }
}

/// ERR-12, TYPE-9: proving the payload present leaves an atomic connection
/// atomic. TYPE-14: an input's omission suffix says nothing about its value.
pub(crate) fn non_null_read(ty: &Type) -> Option<Cow<'_, Type>> {
    nullable_payload(ty.omission_removed())
}

/// Given a type with any omission marker removed, borrow the ordinary
/// payload or rebuild the atomic wrapper around its non-null payload.
pub(super) fn nullable_payload(ty: &Type) -> Option<Cow<'_, Type>> {
    match ty {
        Type::Nullable(inner) => Some(Cow::Borrowed(inner)),
        Type::Atomic(payload) => match payload.as_ref() {
            Type::Nullable(inner) => Some(Cow::Owned(Type::atomic((**inner).clone()))),
            _ => None,
        },
        _ => None,
    }
}

impl Flow {
    /// ERR-12: whether the path proves the local is present.
    pub(super) fn proves_presence(&self, local: LocalId) -> bool {
        // EXPR-34: "A null is no S".
        self.present.contains(&Fact::Present(local)) || self.proved_struct(local).is_some()
    }

    /// EXPR-34: the struct that tests have proved `local` holds here.
    pub(super) fn proved_struct(&self, local: LocalId) -> Option<&Type> {
        self.present.iter().rev().find_map(|fact| match fact {
            Fact::Struct(proved, ty) if *proved == local => Some(ty),
            _ => None,
        })
    }

    /// Restores the snapshot, optionally retaining assignment and return
    /// effects on the enclosing path (EXPR-5, CTRL-5, CTRL-11, TIME-8).
    pub(super) fn restore(&mut self, saved: Self, keep_flow: bool) {
        let mut read = std::mem::replace(self, saved);
        if keep_flow {
            // The retained effects can refer to locals already in scope.
            // New declarations and their aliases go with the discarded read.
            let enclosing = self.locals.len();
            if read.locals.len() > enclosing {
                Rc::make_mut(&mut read.locals).truncate(enclosing);
            }
            if read.assigned.len() > enclosing {
                Rc::make_mut(&mut read.assigned).truncate(enclosing);
            }
            read.aliases.retain(|local, _| *local < enclosing);
            self.keep_path(read);
        }
    }

    fn keep_path(&mut self, read: Self) {
        self.locals = read.locals;
        self.assigned = read.assigned;
        self.aliases = read.aliases;
        self.returned = read.returned;
        self.unsure = read.unsure;
        self.returning_tails = read.returning_tails;
    }

    /// Checks the whole state, allowing only the path effects kept by restore.
    #[cfg(debug_assertions)]
    pub(super) fn check(
        &mut self,
        current: &mut Self,
        keep_flow: bool,
        changed: &mut Vec<&'static str>,
    ) {
        if keep_flow {
            let local_identity_changed = self.locals.len() != current.locals.len()
                || self
                    .locals
                    .iter()
                    .zip(current.locals.iter())
                    .any(|(before, after)| {
                        before.name != after.name
                            || before.at != after.at
                            || before.kind != after.kind
                            || (before.ty != after.ty
                                && format!("{:?}", before.ty) != format!("{:?}", after.ty))
                    });
            if local_identity_changed {
                changed.push("locals");
            }
            if current
                .aliases
                .keys()
                .any(|local| *local >= self.locals.len())
            {
                changed.push("aliases");
            }
            // Mask the path in both snapshots with the same rule as restore.
            self.keep_path(Self::default());
            current.keep_path(Self::default());
        }
        // HGL type equality is not reflexive for unevaluated constants.
        if self != current && format!("{self:?}") != format!("{current:?}") {
            changed.push("flow");
        }
    }
}

/// What was assigned at `before`, for as many locals as there are now.
/// One declared since is `since`: assigned, when its block has ended
/// and it is in scope no more; not assigned, when it is a `switch`
/// case's, which is in scope after the `switch` (UNIT-12) on paths that
/// did not declare it.
fn restored(before: &[bool], count: usize, since: bool) -> Vec<bool> {
    let mut assigned = before.to_vec();
    assigned.resize(count, since);
    assigned
}

/// What is assigned where two paths meet: a local both assign, a path
/// that has returned counting as assigning all (CTRL-5: "Definite
/// assignment ignores paths that have already returned").
fn joined(first: (&[bool], bool), second: (&[bool], bool), count: usize) -> Vec<bool> {
    let on = |(assigned, returned): (&[bool], bool), local: usize| {
        returned || assigned.get(local).copied().unwrap_or(true)
    };
    (0..count)
        .map(|local| on(first, local) && on(second, local))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::LocalKind;
    use crate::types::Scalar;
    use hgl_source::{SourceMap, Span};

    /// GEN-7d, GEN-10: combining independent trials shares the singleton
    /// argument across every selection of the other group (#5007).
    #[test]
    fn independent_trials_share_the_same_argument() {
        let file = SourceMap::new().add("m.hgl", "PT").unwrap();
        let p = Location::new(file, Span::new(0, 1));
        let t = Location::new(file, Span::new(1, 2));
        let tag = Rc::new(Argument::Type(crate::values::equal_types::text_tag(
            350_000,
        )));
        let mut flow = Flow::default();
        let choices = [Scalar::I64, Scalar::Str]
            .into_iter()
            .map(|kind| vec![(t, Rc::new(Argument::Type(Type::Scalar(kind))))])
            .collect();
        flow.state_trials(Some(vec![vec![vec![(p, Rc::clone(&tag))]], choices]));
        let trials = flow.stated_trials(&[p, t]).unwrap();
        assert_eq!(trials.len(), 2);
        for (trial, choice) in trials.iter().zip(&flow.stated_trials[1]) {
            assert_eq!(trial.len(), 2);
            assert!(std::ptr::eq(trial[0].1, tag.as_ref()));
            assert!(std::ptr::eq(trial[1].1, choice[0].1.as_ref()));
        }
    }

    // CTRL-5, CTRL-11, EXPR-5 and TIME-8: a reread can keep effects on
    // existing locals while discarding new declarations and their facts.
    #[test]
    fn rollback_can_keep_the_enclosing_path() {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "ab").unwrap();
        let at = Location::new(file, Span::new(0, 1));
        let nested_at = Location::new(file, Span::new(1, 2));
        let local = Local {
            name: "a".into(),
            at,
            kind: LocalKind::Var,
            ty: Type::Scalar(Scalar::I64),
            category: ValueCategory::Value,
            holds: None,
        };
        let saved = Flow {
            locals: Rc::new(vec![local.clone()]),
            assigned: Rc::new(vec![false]),
            declared: Rc::new(HashMap::from([(at, 0)])),
            present: vec![Fact::Present(0)],
            temporal: Some(1),
            ..Flow::default()
        };
        let mut read = saved.clone();
        // TIME-3: probing a header shares the preceding handlers' locals
        // until a write actually needs an independent copy.
        assert!(Rc::ptr_eq(&read.locals, &saved.locals));
        assert!(Rc::ptr_eq(&read.declared, &saved.declared));
        assert!(Rc::ptr_eq(&read.assigned, &saved.assigned));
        read.settle_category(0, ValueCategory::Connection);
        read.declare(
            Local {
                at: nested_at,
                ..local
            },
            true,
        );
        read.assign(0);
        read.aliases = HashMap::from([(0, 0), (1, 0)]);
        read.present = vec![Fact::Valid(1)];
        read.temporal = None;
        read.returned = true;

        let mut full = read.clone();
        full.restore(saved.clone(), false);
        assert_eq!(full.locals, saved.locals);
        assert_eq!(full.assigned, saved.assigned);
        assert!(full.aliases.is_empty());
        assert!(!full.returned);

        read.restore(saved.clone(), true);
        assert_eq!(read.locals.len(), 1);
        assert_eq!(read.locals[0].category, ValueCategory::Connection);
        assert_eq!(read.assigned(), [true]);
        assert_eq!(read.aliases, HashMap::from([(0, 0)]));
        assert!(read.returned);

        for flow in [full, read] {
            assert_eq!(flow.declared, saved.declared);
            assert_eq!(flow.present, saved.present);
            assert_eq!(flow.temporal, saved.temporal);
        }
    }
}
