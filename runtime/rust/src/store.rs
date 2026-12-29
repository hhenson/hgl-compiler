//! `global_state`: the store of a run, values of any type under keys of text (CAP-6,
//! TIME-12).
//!
//! It wakes nobody and orders nobody: a value that is put is there for whatever is
//! evaluated after that. What a graph puts there as it is wired lies in its plan, and
//! each run begins with a copy of that (FN-9, CRUN-7).

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, DefaultHasher};

use crate::piece::{Fault, Place};

/// A value of the type that its key is bound to, or none yet.
trait Slot: Any + Send + Sync {
    fn is_there(&self) -> bool;
    fn copied(&self) -> Box<dyn Slot>;
}

impl<T: Clone + Send + Sync + 'static> Slot for Option<T> {
    fn is_there(&self) -> bool {
        self.is_some()
    }

    fn copied(&self) -> Box<dyn Slot> {
        Box::new(self.clone())
    }
}

/// What a store holds. The hash has no seed, and nothing goes through the entries but to
/// copy them all: so two runs of a program do the same.
#[derive(Default)]
pub(crate) struct Entries(HashMap<Box<str>, Box<dyn Slot>, BuildHasherDefault<DefaultHasher>>);

// By hand: a `Box<dyn Slot>` is copied by its type.
impl Clone for Entries {
    fn clone(&self) -> Self {
        let entries = self.0.iter();
        Entries(
            entries
                .map(|(key, slot)| (key.clone(), (**slot).copied()))
                .collect(),
        )
    }
}

/// CAP-6, CRUN-8, TIME-12: reject the run's key before looking it up or
/// binding its type. ERR-17 reports the place of the store operation.
fn check_key(key: &str, place: Place) -> Result<(), Fault> {
    if key == "run.output" {
        return Err(Fault::new("store.reserved_key", place));
    }
    Ok(())
}

impl Entries {
    /// The place of a key, bound to `T` now if it was to nothing. It fails at `place`
    /// where the key has another type.
    fn slot<T>(&mut self, key: &str, place: Place) -> Result<&mut Option<T>, Fault>
    where
        T: Clone + Send + Sync + 'static,
    {
        check_key(key, place)?;
        if !self.0.contains_key(key) {
            self.0.insert(key.into(), Box::new(None::<T>));
        }
        let slot = self.0.get_mut(key).expect("it was put there");
        // Through the trait's own box, which is a `Slot` too, would be another type.
        let slot: &mut dyn Any = &mut **slot;
        slot.downcast_mut()
            .ok_or(Fault::new("store.key_type", place))
    }
}

/// The store of a run, or of a graph as it is wired: see
/// [`Cx::global_state`](crate::Cx::global_state) and
/// [`Wiring::global_state`](crate::Wiring::global_state).
///
/// The first [`get`](Self::get) or [`put`](Self::put) of a key binds its type. Another
/// type then fails with `store.key_type`. HGL's `i64?` is an `Option<i64>`, and another
/// type than `i64`. All three operations fail with `store.reserved_key` for
/// the run's own key `"run.output"` (CAP-6, CRUN-8, TIME-12).
#[derive(Default)]
pub struct Store {
    /// Nothing is borrowed from it for longer than a call.
    entries: RefCell<Entries>,
}

impl Store {
    pub(crate) fn new(entries: Entries) -> Self {
        let entries = RefCell::new(entries);
        Store { entries }
    }

    /// Join independently wired mesh plans in registration order.
    /// A read without a value must not erase an earlier write (CAP-6).
    pub(crate) fn include(&mut self, entries: Entries) {
        let slots = &mut self.entries.get_mut().0;
        for (key, slot) in entries.0 {
            if let Some(old) = slots.get(&key) {
                assert_eq!((**old).type_id(), (*slot).type_id(), "store.key_type");
                if !slot.is_there() {
                    continue;
                }
            }
            slots.insert(key, slot);
        }
    }

    pub(crate) fn snapshot(&self) -> Self {
        Self::new(self.entries.borrow().clone())
    }

    pub(crate) fn into_entries(self) -> Entries {
        self.entries.into_inner()
    }

    /// `get<T>(global_state, key)`, for the call at `place`: a copy of the value. A key
    /// that has none fails with `value.missing_key`, and stays without.
    pub fn get<T>(&self, key: &str, place: Place) -> Result<T, Fault>
    where
        T: Clone + Send + Sync + 'static,
    {
        let mut entries = self.entries.borrow_mut();
        let value = entries.slot::<T>(key, place)?.clone();
        value.ok_or(Fault::new("value.missing_key", place))
    }

    /// `has(global_state, key)`: whether the key has a value, whatever its type. A null
    /// is one.
    pub fn has(&self, key: &str, place: Place) -> Result<bool, Fault> {
        check_key(key, place)?;
        let entries = self.entries.borrow();
        Ok(entries.0.get(key).is_some_and(|slot| (**slot).is_there()))
    }

    /// `put(global_state, key, value)`, for the call at `place`.
    pub fn put<T>(&self, key: &str, value: T, place: Place) -> Result<(), Fault>
    where
        T: Clone + Send + Sync + 'static,
    {
        let mut entries = self.entries.borrow_mut();
        *entries.slot(key, place)? = Some(value);
        Ok(())
    }
}
