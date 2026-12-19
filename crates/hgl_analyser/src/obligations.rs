//! What a generic declaration leaves to its instances: GEN-7's instance
//! entries, recorded where the declaration is admitted, each with its
//! place. Part of the analyser, between the check of a body where it is
//! declared and each instance's reading ([`crate::instance`]).
//!
//! GEN-7 checks a generic body in two places: where it is declared, for
//! what holds whatever generic arguments it is given (D1 to D4), and in
//! each instance, for what those arguments decide (I1 to I11), and
//! makes no check in both. An instance discharges what its declaration
//! recorded and reads nothing else: it reads its body again with the
//! concrete types and values in place only where an obligation needs a
//! reading for the inputs the making call gives
//! ([`Obligation::needs_reading`]).
//!
//! Two kinds are recorded:
//!
//! - **Deferred uses** (I1, I3). Where the declaration's body uses a
//!   result whose type each instance's selected candidate gives (GEN-7:
//!   "In the instance the call is of the type its selected candidate
//!   gives"), a check that the provisional type fails is not made where
//!   it is declared. The typer records the use at its place, and every
//!   instance reads it with the selected type. A `requires` of a struct
//!   applied to such a value (#681), and a membership trial given one
//!   (#734), are two. An `expect` line's call of what each instance
//!   answers is a third (FN-20, `values/expectations.rs`): a selection
//!   (I1, I2), and a use of a result its answer gives (I3). Each
//!   instance reads its lines again, and not its body for them
//!   ([`Need::Lines`]).
//! - **Facts of the body** that only an instance's inputs decide, read
//!   off the typed declaration ([`Program::obligations`]): what a test's
//!   candidates select (I1), what a callback asks (I2), the shape a node
//!   reads (I3), a body bound to no result (I4), a constant index (I5),
//!   a pass (I6), and a constant a check reads (I8).

use std::collections::HashMap;
use std::sync::Arc;

use hgl_diagnostics::Location;

use crate::Program;
use crate::body::{OwnerId, Slot, Use};
use crate::instance::InstanceInputs;
use crate::types::{Argument, Signature};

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

/// What an instance gives that decides whether an obligation needs a
/// reading.
pub(crate) struct Given<'a> {
    pub(crate) generics: &'a [Argument],
    pub(crate) inputs: &'a InstanceInputs<'a>,
    /// The functions the instance keeps as compile-time captures.
    pub(crate) functions: bool,
    /// The forwarded pack entries the body reads.
    pub(crate) pack_entries: bool,
    /// The instance's concrete signature.
    pub(crate) signature: &'a Signature,
}

impl Obligation {
    /// Whether an instance with `given` must read its body again to
    /// discharge this obligation.
    pub(crate) fn needs_reading(
        &self,
        program: &Program,
        (module, declaration): (usize, usize),
        given: &Given<'_>,
    ) -> bool {
        match self.need {
            Need::Always => true,
            Need::TestScope => given.inputs.test_candidates.is_some(),
            Need::Functions => given.functions,
            Need::NoResult => given.generics.contains(&Argument::NoResult),
            Need::PackEntries => given.pack_entries,
            Need::Constants => !given.inputs.constants.is_empty(),
            Need::Generics => !given.generics.is_empty(),
            Need::EndpointShape => crate::values::node_endpoint_reads(
                &program.modules[module],
                declaration,
                Some(given.signature),
            ),
            Need::Lines => false,
        }
    }
}

/// The uses each declaration's admission deferred to its instances, by
/// where the declaration is written ([`Program::defer_to_instances`]).
#[derive(Debug, Clone, Default)]
pub(crate) struct Deferred {
    by_declaration: HashMap<OwnerId, Vec<Obligation>>,
    /// Each declaration's obligations, read once ([`Program::obligations`]).
    read: HashMap<OwnerId, Arc<Vec<Obligation>>>,
}

impl Program {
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
    /// `need` names, once for each origin and entry.
    fn defer_with_need(
        &self,
        declaration: OwnerId,
        origin: (OwnerId, Option<Use>),
        entry: Entry,
        at: Location,
        need: Need,
    ) {
        let mut deferred = self.deferred_uses.borrow_mut();
        let uses = deferred.by_declaration.entry(declaration).or_default();
        let obligation = Obligation {
            origin,
            entry,
            at,
            need,
        };
        if !uses
            .iter()
            .any(|old| old.origin == obligation.origin && old.entry == entry)
        {
            uses.push(obligation);
            deferred.read.remove(&declaration);
        }
    }

    /// The uses the declaration written at `declaration` deferred to its
    /// instances, in the order recorded.
    pub fn deferred_uses(&self, declaration: Location) -> Vec<Obligation> {
        // Public diagnostic query. The analyser itself already has the owner.
        self.modules
            .iter()
            .flat_map(|module| &module.declarations)
            .find(|item| item.at == declaration)
            .map(|item| self.deferred_in(item.typing_owner()))
            .unwrap_or_default()
    }

    /// GEN-7: uses left to the concrete reading of this declaration.
    pub(crate) fn deferred_in(&self, declaration: OwnerId) -> Vec<Obligation> {
        self.deferred_uses
            .borrow()
            .by_declaration
            .get(&declaration)
            .cloned()
            .unwrap_or_default()
    }

    /// Every obligation `declaration` of `module` leaves to its instances:
    /// the uses its admission deferred, and the facts of its typed body
    /// that only an instance's inputs decide, the deferred uses first.
    /// Read once for each declaration.
    pub fn obligations(&self, (module, declaration): (usize, usize)) -> Arc<Vec<Obligation>> {
        let owner = self.modules[module].declarations[declaration].typing_owner();
        if let Some(read) = self.deferred_uses.borrow().read.get(&owner) {
            return Arc::clone(read);
        }
        let read = Arc::new(self.read_obligations((module, declaration)));
        self.deferred_uses
            .borrow_mut()
            .read
            .insert(owner, Arc::clone(&read));
        read
    }

    /// [`Program::obligations`], read from the typed declaration.
    fn read_obligations(&self, (module, declaration): (usize, usize)) -> Vec<Obligation> {
        let declared = &self.modules[module];
        let at = declared.declarations[declaration].at;
        let key = (module, declaration);
        let owner = declared.declarations[declaration].typing_owner();
        let mut found = self.deferred_in(owner);
        let Some(Some(body)) = declared.bodies.get(declaration) else {
            return found;
        };
        let origin = (owner, self.body_tree.owner(owner).root(Slot::Body));
        let mut fact = |present: bool, entry: Entry, need: Need| {
            if present {
                found.push(Obligation {
                    origin,
                    entry,
                    at,
                    need,
                });
            }
        };
        let generic = matches!(
            declared.details.get(declaration),
            Some(crate::Detail::Callable(signature)) if !signature.generics.is_empty()
        );
        // TST-1: a test's candidates select in the instance it sees.
        fact(true, Entry::Select, Need::TestScope);
        // FN-4, FN-17: a callback bound to no result can change how the
        // instance reads its tail expression or an explicit return.
        fact(
            self.callback_phase_bodies.contains(&key),
            Entry::Asks,
            Need::Functions,
        );
        // TIME-1, ERR-14, TYPE-11: a node's read whose admission or
        // result form depends on an input's shape.
        fact(
            crate::values::node_endpoint_reads(declared, declaration, None),
            Entry::ResultUse,
            Need::EndpointShape,
        );
        // GEN-1: a type parameter bound to none.
        fact(true, Entry::NoResult, Need::NoResult);
        // GEN-21: a constant index a generic value parameter decides.
        fact(
            generic && crate::values::has_dependent_index(self, key, body),
            Entry::ConstantIndex,
            Need::Generics,
        );
        // CTRL-12, CTRL-16: loops over a struct's fields, and the passes
        // of a forwarded pack, unroll in the instance.
        fact(
            self.generic_field_loops.contains(&key),
            Entry::Pass,
            Need::Always,
        );
        fact(
            crate::values::has_forwarded_calls(body),
            Entry::Pass,
            Need::PackEntries,
        );
        // FN-1, TIME-8, TYPE-10, TYPE-18, FMT-3: a check that reads a
        // constant the instance decides: a const input, a store key, a
        // list extent awaiting a concrete category, a type query's
        // operand, a format pattern.
        fact(true, Entry::ValueCheck, Need::Constants);
        fact(
            self.generic_store_bodies.contains(&key) || self.deferred_list_sizes.contains(&key),
            Entry::ValueCheck,
            Need::Always,
        );
        fact(
            crate::type_values::has_instance_query(self, key),
            Entry::ValueCheck,
            Need::Always,
        );
        fact(
            generic && crate::formatting::has_dependent_formatting(self, key, body),
            Entry::ValueCheck,
            Need::Generics,
        );
        found
    }
}
