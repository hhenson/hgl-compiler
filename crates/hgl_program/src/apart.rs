//! Readings whose result lives apart from the program ([`Program::read_apart`]).
//!
//! A reading writes some tables of the program through a shared reference.
//! One made only to be observed has to leave them as they were. Copying the
//! tables for that costs as much as the program is large, for each such
//! reading, so a write made meanwhile notes how to undo it, and the end of
//! the reading undoes what was noted, newest first. It costs what the
//! reading writes.
//!
//! [`Table`] keeps this whole: other crates can read one, and every write
//! goes through a method of [`Program`] that notes it.

use std::cell::{Cell, Ref, RefCell, RefMut};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use crate::Program;
use crate::body::{OwnerId, Site};
use crate::hir::Answer;
use crate::instance_set::Decision;
use crate::program::{CollectionComparison, Equality, RejectedInstance, WitnessAllowance};
use crate::program_tables::{InstanceSlot, RequirementUses, RouteKey, SelectedDemand, StoreRoute};
use crate::types::Type;
use crate::{InstanceKey, TestCandidateScope};
use hgl_diagnostics::Location;

/// A table that a reading writes through a shared reference to the program.
#[derive(Debug, Clone, Default)]
pub struct Table<T>(RefCell<T>);

impl<T> Table<T> {
    /// The table, to read.
    pub fn borrow(&self) -> Ref<'_, T> {
        self.0.borrow()
    }

    /// The table, to write. The caller notes how to undo the write
    /// ([`Program::note_undo`]).
    pub(crate) fn borrow_mut(&self) -> RefMut<'_, T> {
        self.0.borrow_mut()
    }

    /// The table of a program that nothing else reads, so that no reading
    /// apart from it is open.
    pub fn get_mut(&mut self) -> &mut T {
        self.0.get_mut()
    }
}

impl<T: Default> Table<T> {
    /// Takes the whole table, for the pass that consumes it.
    pub(crate) fn take(&self) -> T {
        self.0.take()
    }
}

type Undo = Box<dyn FnOnce(&Program) + Send>;

/// Which table of a program with a record for each key.
type Keyed<K, V> = fn(&Program) -> &Table<HashMap<K, V>>;

/// How to undo what the open readings wrote, newest last.
#[derive(Default)]
pub(crate) struct Journal {
    /// How many readings are open, one inside another.
    open: Cell<usize>,
    undo: RefCell<Vec<Undo>>,
}

/// A copy of the program is no part of a reading that is open in the original.
impl Clone for Journal {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for Journal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Journal({} open)", self.open.get())
    }
}

#[cfg(any(test, feature = "test_hooks"))]
thread_local! {
    /// The readings made apart and the writes undone for them, on this test
    /// thread.
    pub static READ_APART: Cell<[usize; 2]> = const { Cell::new([0; 2]) };
}

/// One open reading. Where it is dropped, the program is as it was.
struct Apart<'a> {
    program: &'a Program,
    /// How much was noted before it.
    undo: usize,
    // These tables only grow, or give up what was added last.
    equalities: usize,
    rejected_instances: usize,
    reported_parts: usize,
}

impl Drop for Apart<'_> {
    fn drop(&mut self) {
        let program = self.program;
        while program.journal.undo.borrow().len() > self.undo {
            // The borrow ends here: undoing writes the tables.
            let undo = program.journal.undo.borrow_mut().pop();
            if let Some(undo) = undo {
                undo(program);
                #[cfg(any(test, feature = "test_hooks"))]
                READ_APART.set({
                    let [readings, undone] = READ_APART.get();
                    [readings, undone + 1]
                });
            }
        }
        program.journal.open.set(program.journal.open.get() - 1);
        (program.equalities.borrow_mut()).truncate(self.equalities);
        program.keep_rejected_instances(self.rejected_instances);
        program.truncate_reported_parts(self.reported_parts);
    }
}

impl Program {
    /// Keeps what is read while the result lives apart from the program: a
    /// reading writes these tables through a shared reference, and a reading
    /// made only to be observed (CORE-11) leaves nothing in them that a
    /// later one could answer to. It has its own witness allowance too.
    #[must_use]
    pub fn read_apart(&self) -> impl Sized + use<'_> {
        // No `..`: a new table does not compile until it is named here.
        let Program {
            journal,
            // Put back to their length.
            equalities,
            rejected_instances,
            reported_parts,
            // Each write notes how to undo it.
            instance_set: _,
            instance_call_fits: _,
            deferred_uses: _,
            requirement_uses: _,
            query_sources: _,
            cold_pool_reads: _,
            private_operator_uses: _,
            declared_tests: _,
            deferred_keys: _,
            judged_branches: _,
            skipped_branches: _,
            selected_store_routes: _,
            selected_const_demands: _,
            // The allowance below puts this back.
            witness_paths: _,
            // Emptied where the operator's use has been read.
            given_entries: _,
            // Put back where the side has been judged.
            requirement_side: _,
            // `Typer::take_back` does, a module's `warning_reads` among them.
            unplanned_module_patterns: _,
            modules: _,
            application_views: _,
            // `StoreInputScope` does.
            store_input_contexts: _,
            // Made once and kept: the same whichever reading asks first.
            layout_queries: _,
            type_value_storage: _,
            float_key_storage: _,
            rejected_recursive_fields: _,
            key_orders: _,
            comparisons: _,
            runtime_store_key_owners: _,
            // Not written through a shared reference.
            limits: _,
            tuning: _,
            dispatch_tables: _,
            has_dependent_type_queries: _,
            struct_constants: _,
            read_struct_constants: _,
            deferred_type_fits: _,
            callback_phase_bodies: _,
            graph_sources: _,
            deferred_list_sizes: _,
            generic_field_loops: _,
            inferred_key_exprs: _,
            module_by_header: _,
            sources: _,
            const_demands: _,
            runtime_store_keys: _,
            changing_store_slots: _,
            generic_store_bodies: _,
            generic_payload_bodies: _,
            instance_sites: _,
            pack_branch_reports: _,
            body_tree: _,
            left_out: _,
            argument_typed: _,
        } = self;
        #[cfg(any(test, feature = "test_hooks"))]
        READ_APART.set({
            let [readings, undone] = READ_APART.get();
            [readings + 1, undone]
        });
        journal.open.set(journal.open.get() + 1);
        let apart = Apart {
            program: self,
            undo: journal.undo.borrow().len(),
            equalities: equalities.borrow().len(),
            rejected_instances: rejected_instances.borrow().len(),
            reported_parts: reported_parts.borrow().len(),
        };
        (WitnessAllowance::enter(self), apart)
    }

    /// Notes how to undo a write, which `undo` tells before the write is
    /// made. Outside a reading apart nothing asks for it.
    pub(crate) fn note_undo<F>(&self, undo: impl FnOnce() -> F)
    where
        F: FnOnce(&Program) + Send + 'static,
    {
        if self.journal.open.get() > 0 {
            let undo = Box::new(undo());
            self.journal.undo.borrow_mut().push(undo);
        }
    }

    /// Notes what `key` has in a table, before that is written.
    pub(crate) fn note_entry<K, V>(&self, table: Keyed<K, V>, key: &K)
    where
        K: Clone + Eq + Hash + Send + 'static,
        V: Clone + Send + 'static,
    {
        self.note_undo(|| {
            let (key, before) = (key.clone(), table(self).borrow().get(key).cloned());
            move |program: &Program| {
                let mut table = table(program).borrow_mut();
                match before {
                    Some(value) => table.insert(key, value),
                    None => table.remove(&key),
                };
            }
        });
    }

    /// Notes how many records `key` has in a table, before one is added.
    pub(crate) fn note_length<K, V>(&self, table: Keyed<K, Vec<V>>, key: K)
    where
        K: Copy + Eq + Hash + Send + 'static,
        V: 'static,
    {
        self.note_undo(|| {
            let before = table(self).borrow().get(&key).map(Vec::len);
            move |program: &Program| {
                let mut table = table(program).borrow_mut();
                match before {
                    Some(before) => {
                        if let Some(records) = table.get_mut(&key) {
                            records.truncate(before);
                        }
                    }
                    None => {
                        table.remove(&key);
                    }
                }
            }
        });
    }

    /// Adds `item` to a table.
    pub(crate) fn add_to<T>(&self, table: fn(&Program) -> &Table<HashSet<T>>, item: T)
    where
        T: Copy + Eq + Hash + Send + 'static,
    {
        if table(self).borrow_mut().insert(item) {
            self.note_undo(|| {
                move |program: &Program| {
                    table(program).borrow_mut().remove(&item);
                }
            });
        }
    }

    /// Notes that the declaration itself reads the branch at `site`
    /// ([`Program::judged_branches`]).
    pub fn judge_branch(&self, site: Site) {
        self.add_to(|program| &program.judged_branches, site);
    }

    /// Notes that the declaration itself does not select the branch at `site`
    /// ([`Program::skipped_branches`]).
    pub fn skip_branch(&self, site: Site) {
        self.add_to(|program| &program.skipped_branches, site);
    }

    /// Records a call or an application whose `requires` does not hold, once
    /// ([`Program::rejected_instances`]).
    pub fn reject_instance(&self, rejected: RejectedInstance) {
        let mut recorded = self.rejected_instances.borrow_mut();
        if !recorded.contains(&rejected) {
            recorded.push(rejected);
        }
    }

    /// Forgets the instances rejected since there were `kept` of them.
    pub fn keep_rejected_instances(&self, kept: usize) {
        self.rejected_instances.borrow_mut().truncate(kept);
    }

    /// The uses that `owner` has of the requirements it states, to add one.
    pub fn requirement_uses_of(&self, owner: OwnerId) -> RefMut<'_, RequirementUses> {
        self.note_undo(|| {
            let stated = self.requirement_uses.borrow();
            let before = stated.get(&owner).map_or(0, RequirementUses::mark);
            move |program: &Program| program.restore_requirement_uses(owner, before)
        });
        RefMut::map(self.requirement_uses.borrow_mut(), |stated| {
            stated.entry(owner).or_default()
        })
    }

    /// Enters `ty` as compared, before its `==` is answered, so that one met
    /// again on the way is not answered a second time. False where it was
    /// entered before ([`Program::equalities`]).
    pub fn enter_equality(&self, ty: &Type, scope: Option<TestCandidateScope>) -> bool {
        let mut recorded = self.equalities.borrow_mut();
        let entered = (recorded.iter()).any(|one| one.ty == *ty && one.test_candidates == scope);
        if !entered {
            recorded.push(Equality {
                ty: ty.clone(),
                test_candidates: scope,
                answer: Answer::Unread,
                collection_comparison: CollectionComparison::Plain,
                past_size: false,
            });
        }
        !entered
    }

    /// Gives the type that [`Program::enter_equality`] entered its answer.
    pub fn answer_equality(&self, answered: Equality) {
        let mut recorded = self.equalities.borrow_mut();
        if let Some(equality) = recorded
            .iter_mut()
            .find(|one| one.ty == answered.ty && one.test_candidates == answered.test_candidates)
        {
            *equality = answered;
        }
    }

    /// Keeps what a selected call demands of a slot
    /// ([`Program::selected_const_demands`]).
    pub fn keep_demand(&self, slot: InstanceSlot, demand: SelectedDemand) {
        self.note_entry(|program| &program.selected_const_demands, &slot);
        (self.selected_const_demands.borrow_mut()).insert(slot, demand);
    }

    /// Keeps what a call route proves of the store's keys, `None` while it is
    /// being read ([`Program::selected_store_routes`]).
    pub fn keep_store_route(&self, route: RouteKey, proof: Option<StoreRoute>) {
        self.note_entry(|program| &program.selected_store_routes, &route);
        (self.selected_store_routes.borrow_mut()).insert(route, proof);
    }

    /// Notes that `key` is asked for the first time.
    pub(crate) fn note_instance(&self, declaration: (usize, usize), key: &InstanceKey) {
        self.note_undo(|| {
            let key = key.clone();
            move |program: &Program| program.instance_set.borrow_mut().forget(declaration, &key)
        });
    }

    /// OPS-12: keeps the direct equality calls that a reading for a test
    /// observed, where the report wants them.
    pub fn observe_equalities(
        &self,
        observed: impl IntoIterator<Item = ((TestCandidateScope, Location), Decision)>,
    ) {
        if self.instance_set.borrow().test_equalities.is_none() {
            return;
        }
        for (at, decision) in observed {
            let mut set = self.instance_set.borrow_mut();
            let Some(equalities) = &mut set.test_equalities else {
                return;
            };
            let before = equalities.0.insert(at, decision);
            self.note_undo(|| {
                move |program: &Program| {
                    let mut set = program.instance_set.borrow_mut();
                    if let Some(equalities) = &mut set.test_equalities {
                        match before {
                            Some(decision) => equalities.0.insert(at, decision),
                            None => equalities.0.remove(&at),
                        };
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::Naming;
    use hgl_source::Span;

    fn at(start: u32) -> Location {
        let mut sources = hgl_source::SourceMap::new();
        let file = sources.add("m.hgl", "module m\n").unwrap();
        Location::new(file, Span::new(start, start + 1))
    }

    /// One write of each kind that a reading can make, told apart by `n`.
    fn write(program: &Program, n: u32) {
        let owner = OwnerId(n);
        let site = Site {
            owner,
            origin: crate::body::OriginId(n),
        };
        program.declare_test(
            at(0),
            if n == 0 {
                Naming::Nothing
            } else {
                Naming::Itself
            },
        );
        program.declare_test(at(n), Naming::Within);
        program.defer_keys(OwnerId(0), at(n), vec![(at(n), Type::Signal)]);
        program.defer_keys(owner, at(n), Vec::new());
        program.judge_branch(site);
        program.skip_branch(site);
        program.requirement_uses_of(OwnerId(0)).state(n as usize);
        program.requirement_uses_of(owner).state(7);
        program.defer_body_to_instances(OwnerId(0), crate::program_tables::Entry::Select, at(n));
        program.keep_demand((format!("{n}"), None, 0), SelectedDemand::Read(true));
        program.keep_demand(("0".into(), None, 0), SelectedDemand::Read(n == 0));
        program.keep_store_route((format!("{n}"), None), None);
        program.record_reported_part((owner, at(n), Type::Signal));
        program.reject_instance(RejectedInstance {
            at: at(n),
            callee: (0, 0),
            generics: Vec::new(),
            type_packs: Vec::new(),
            arguments: None,
            reported_in_callee: false,
        });
        let ty = Type::Tuple(vec![Type::Signal; n as usize]);
        assert!(program.enter_equality(&ty, None));
    }

    /// What [`write`] changes, in an order that does not depend on a hash.
    fn state(program: &Program) -> String {
        fn sorted<T: std::fmt::Debug>(items: impl IntoIterator<Item = T>) -> Vec<String> {
            let mut items: Vec<_> = items.into_iter().map(|item| format!("{item:?}")).collect();
            items.sort();
            items
        }
        let uses = program.requirement_uses.borrow();
        let deferred = program.deferred_uses.borrow();
        [
            sorted(program.declared_tests.borrow().iter()),
            sorted(program.deferred_keys.borrow().iter()),
            sorted(program.judged_branches.borrow().iter()),
            sorted(program.skipped_branches.borrow().iter()),
            sorted(
                uses.iter()
                    .map(|(owner, uses)| (owner, sorted(&uses.stated))),
            ),
            sorted(deferred.of(OwnerId(0))),
            sorted(program.selected_const_demands.borrow().iter()),
            sorted(program.selected_store_routes.borrow().iter()),
            sorted(program.reported_parts.borrow().since(0)),
            sorted(program.rejected_instances.borrow().iter()),
            sorted(program.equalities.borrow().iter()),
        ]
        .concat()
        .join("\n")
    }

    /// CORE-11: a reading apart leaves each table as it was, one inside
    /// another too, and what it costs is what it writes.
    #[test]
    fn a_reading_apart_undoes_its_own_writes_alone() {
        let program = Program::default();
        write(&program, 0);
        let before = state(&program);
        {
            let _apart = program.read_apart();
            write(&program, 1);
            let outer = state(&program);
            assert_ne!(outer, before);
            {
                let _inner = program.read_apart();
                program.declare_test(at(1), Naming::Itself);
                program.defer_keys(OwnerId(1), at(2), Vec::new());
                assert_ne!(state(&program), outer);
            }
            assert_eq!(state(&program), outer);
            // A copy is no part of the reading.
            let copy = program.clone();
            drop(copy.read_apart());
            assert_eq!(state(&copy), outer);
        }
        assert_eq!(state(&program), before);
        // What stands in the tables before costs a reading nothing.
        let undone = |program: &Program| {
            READ_APART.set([0; 2]);
            let apart = program.read_apart();
            write(program, 1);
            drop(apart);
            READ_APART.get()
        };
        let few = undone(&program);
        for n in 2..50 {
            write(&program, n);
        }
        assert_eq!(undone(&program), few);
    }

    /// GEN-16i, CORE-11: a trial taken back inside a reading apart drops uses
    /// that the reading noted. Its end undoes what is left, and keeps the use
    /// that the owner had before.
    #[test]
    fn a_reading_apart_ends_after_a_trial_in_it_was_taken_back() {
        let owner = OwnerId(0);
        // What the trial goes back to, and whether the reading goes on then.
        for (before, goes_on) in [(1, false), (1, true), (0, false), (0, true)] {
            let program = Program::default();
            if before == 1 {
                program.requirement_uses_of(owner).state(0);
            }
            program.defer_keys(owner, at(0), Vec::new());
            let stood = state(&program);
            {
                let _apart = program.read_apart();
                program.requirement_uses_of(owner).state(1);
                program.requirement_uses_of(owner).state(2);
                program.defer_keys(owner, at(1), Vec::new());
                program.defer_keys(owner, at(2), Vec::new());
                // As `Typer::take_back` does.
                program.restore_requirement_uses(owner, before);
                program.restore_deferred_keys(owner, 1);
                assert_eq!(state(&program), stood);
                if goes_on {
                    program.requirement_uses_of(owner).state(3);
                    program.defer_keys(owner, at(3), Vec::new());
                    assert_ne!(state(&program), stood);
                }
            }
            assert_eq!(state(&program), stood);
            let stated = program.requirement_uses.borrow();
            assert_eq!(stated.get(&owner).map_or(0, RequirementUses::mark), before);
        }
    }
}
