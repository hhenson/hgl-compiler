//! Software counters for the table benchmark's steady single-entry update.
//! Count one access per logical field read, including repeat visits to a
//! word. Count distinct 64-byte regions by field address within each tick.
//! These are neither hardware cache misses nor generated load instructions.
//! The default build compiles out the recording calls. The engine's own tests
//! count the visits to a list of touched slots (`trial::Counts`).

#[derive(Clone, Copy)]
pub(super) enum Field {
    Word,
    Key,
    Entry,
    Stamp,
    Index,
    Touched,
}

#[inline(always)]
pub(super) fn record<T>(field: Field, value: &T) {
    #[cfg(test)]
    if matches!(field, Field::Touched) {
        crate::trial::count(|counts| counts.touches += 1);
    }
    #[cfg(feature = "table-reads")]
    counters::record(field, std::ptr::from_ref(value).addr() / 64);
    #[cfg(not(feature = "table-reads"))]
    let _ = (field, value);
}

/// Notes a slot that a walk over a whole collection gave, for the engine's own tests.
#[inline(always)]
pub(super) fn walked() {
    #[cfg(test)]
    crate::trial::count(|counts| counts.walked += 1);
}

#[cfg(feature = "table-reads")]
pub use counters::{start, tick, totals};

#[cfg(feature = "table-reads")]
mod counters {
    use super::Field;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Counts {
        reads: [u64; 7],
        regions: Vec<usize>,
    }

    thread_local! {
        static COUNTS: RefCell<Option<Counts>> = const { RefCell::new(None) };
    }

    /// Start a sample on this thread, after filling the table.
    pub fn start() {
        COUNTS.set(Some(Counts::default()));
    }

    /// Begin another tick in the same sample.
    pub fn tick() {
        COUNTS.with_borrow_mut(|counts| counts.as_mut().unwrap().regions.clear());
    }

    pub(super) fn record(field: Field, region: usize) {
        COUNTS.with_borrow_mut(|counts| {
            if let Some(counts) = counts {
                counts.reads[field as usize] += 1;
                if !counts.regions.contains(&region) {
                    counts.regions.push(region);
                    counts.reads[6] += 1;
                }
            }
        });
    }

    /// Stop counting. Word, key, entry, stamp, index, touched and regions.
    pub fn totals() -> [u64; 7] {
        COUNTS.take().unwrap().reads
    }
}
