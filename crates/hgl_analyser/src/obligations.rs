//! What a generic declaration leaves to its instances: GEN-7's instance
//! entries, recorded where the declaration is admitted, each with its
//! place. Part of the analyser, between the check of a body where it is
//! declared and each instance's reading ([`crate::instance`]).
//!
//! GEN-7 checks a generic body in two places: where it is declared, for
//! what holds whatever generic arguments it is given (D1 to D4), and in
//! each instance, for what those arguments decide (I1 to I14), and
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
//!   a pass (I6), a constant a check reads (I8), and what it does with a
//!   type parameter bound to `signal` (I9, I11).
//!
//! [`Entry`] labels what is recorded, with I1 to I6, I8, I9 and I11 alone.
//! A label does not bound what the reading checks. A node's read that
//! depends on an endpoint's shape is labelled I3, and its reading also
//! judges I12 (GEN-7q).

use easy_ext::ext;
use std::sync::Arc;

use hgl_diagnostics::Location;

use crate::Program;
use crate::body::{OwnerId, Slot};
use crate::instance::{InstanceInputs, never_nullable};
use crate::types::{Argument, Signature};

pub use crate::program_tables::{Entry, Need, Obligation};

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

/// Whether an obligation needs another reading.
#[ext(ObligationReading)]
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
            Need::Signal => crate::signals::binds_signal(given.generics, given.inputs.type_packs),
            Need::Omission => given.generics.iter().any(
                |argument| matches!(argument, Argument::Type(ty) if never_nullable(program, ty)),
            ) || given
                .inputs
                .type_packs
                .iter()
                .flat_map(|pack| &pack.types)
                .any(|ty| never_nullable(program, ty)),
            Need::PackEntries => given.pack_entries,
            Need::Constants => !given.inputs.constants.is_empty(),
            Need::Generics => !given.generics.is_empty(),
            Need::EndpointShape => crate::values::node_endpoint_reads(
                &program.modules[module],
                declaration,
                Some((given.signature, given.generics)),
            ),
            Need::Lines => false,
        }
    }
}

/// What an instance must still show.
#[ext(Obligations)]
impl Program {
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

    /// Every obligation `declaration` of `module` leaves to its instances:
    /// the uses its admission deferred, and the facts of its typed body
    /// that only an instance's inputs decide, the deferred uses first.
    /// Read once for each declaration.
    pub fn obligations(&self, (module, declaration): (usize, usize)) -> Arc<Vec<Obligation>> {
        let owner = self.modules[module].declarations[declaration].typing_owner();
        if let Some(read) = self.deferred_uses.borrow().read(owner) {
            return read;
        }
        let read = Arc::new(self.read_obligations((module, declaration)));
        self.keep_obligations(owner, Arc::clone(&read));
        read
    }
}

/// Obligations by owner.
#[ext(ObligationReads)]
impl Program {
    /// GEN-7: uses left to the concrete reading of this declaration.
    pub(crate) fn deferred_in(&self, declaration: OwnerId) -> Vec<Obligation> {
        self.deferred_uses
            .borrow()
            .of(declaration)
            .cloned()
            .unwrap_or_default()
    }

    /// Whether `declaration` leaves its instances a use that its admission
    /// deferred, or a part of an `expect` line that only an instance
    /// settles (FN-20): each instance is then read, and says what it finds.
    pub(crate) fn leaves_uses(&self, (module, declaration): (usize, usize)) -> bool {
        let unit = &self.modules[module];
        let owner = unit.declarations[declaration].typing_owner();
        !self.deferred_in(owner).is_empty()
            || unit
                .expectations
                .get(declaration)
                .is_some_and(|lines| !lines.lines.is_empty())
                && self
                    .obligations((module, declaration))
                    .iter()
                    .any(|obligation| obligation.need == Need::Lines)
    }

    /// [`Program::obligations`], read from the typed declaration.
    pub(crate) fn read_obligations(
        &self,
        (module, declaration): (usize, usize),
    ) -> Vec<Obligation> {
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
        // result form depends on the shape of an input or of its child.
        fact(
            crate::values::node_endpoint_reads(declared, declaration, None),
            Entry::ResultUse,
            Need::EndpointShape,
        );
        // GEN-1: a type parameter bound to none.
        fact(true, Entry::NoResult, Need::NoResult);
        // TYPE-12, TYPE-16: a type parameter bound to `signal`.
        fact(generic, Entry::Signal, Need::Signal);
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
        // FN-1, TIME-12, TYPE-10, TYPE-18, FMT-3: a check that reads a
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
        if generic {
            let left = line_entries(self, key);
            found.extend(left.into_iter().map(|entry| Obligation {
                origin: (owner, None),
                entry,
                at,
                need: Need::Lines,
            }));
        }
        found
    }
}

/// What the `expect` lines of a generic `declaration` leave to its
/// instances beside the calls each selects (FN-20): I5, an index a
/// generic argument decides (GEN-21); and I8, a check that reads a
/// constant one gives, a `switch` label (CTRL-6) or a pattern (FMT-3),
/// or whether the declaration's failure is an `error`. A pack's entries
/// are read by the forwarding walk (FN-19).
fn line_entries(program: &Program, (module, declaration): (usize, usize)) -> Vec<Entry> {
    let key = (module, declaration);
    let Some(lines) = program.modules[module]
        .expectations
        .get(declaration)
        .filter(|lines| !lines.lines.is_empty())
    else {
        return Vec::new();
    };
    let lines = lines.as_body();
    let mut found = Vec::new();
    if crate::values::has_dependent_index(program, key, &lines) {
        found.push(Entry::ConstantIndex);
    }
    if crate::values::has_generic_value_label(&lines)
        || crate::formatting::has_dependent_lines(program, key, &lines)
        || crate::values::has_dependent_failure(program, key)
    {
        found.push(Entry::ValueCheck);
    }
    found
}
