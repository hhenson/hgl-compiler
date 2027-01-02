//! Notifications on additional walks at the same time (TIME-2, TIME-3).
//!
//! On the first walk stamps suffice. After it completes, a stamp from this
//! cycle cannot say which walk published a value, or whether only keys
//! changed this time. Keep the actual notifications until the walk finishes,
//! including across waits. No scalar output needs a second stamp.

use crate::memory::{Link, Stored};
use crate::numbers::ByNumber;
use crate::outer::MOST_SPLITS;
use crate::views::News;

/// The outputs of one graph or of all members of one host. A link's offset
/// distinguishes the value and designation of a resolver in the same frame.
#[derive(Default)]
pub(crate) struct Publications {
    outputs: ByNumber<u64, News>,
    splits: ByNumber<u32, [News; MOST_SPLITS]>,
    /// One bit per split whose entry arrived or left on this walk (MAP-8, TIME-10).
    split_names: ByNumber<u32, u8>,
}

fn output<T: Stored>(slot: u32, link: Link<T>) -> u64 {
    u64::from(slot) << 32 | u64::from(link.offset())
}

impl Publications {
    pub(crate) fn clear(&mut self) {
        self.outputs.clear();
        self.splits.clear();
        self.split_names.clear();
    }

    pub(crate) fn record<T: Stored>(&mut self, slot: u32, link: Link<T>, news: News) {
        self.outputs.insert(output(slot, link), news);
    }

    /// The same for a part of an output, at its offset (TYPE-5).
    pub(crate) fn part(&mut self, slot: u32, offset: u32, news: News) {
        let part = u64::from(slot) << 32 | u64::from(offset);
        self.outputs.insert(part, news);
    }

    pub(crate) fn split(&mut self, slot: u32, split: usize, news: News) {
        // A replacement reports the old entry leaving and then the new
        // one arriving. Keep the stronger notification (MAP-7, MAP-10).
        if news == News::None {
            return;
        }
        let ports = self.splits.entry(slot).or_insert([News::None; MOST_SPLITS]);
        if ports[split] != News::Value {
            ports[split] = news;
        }
    }

    /// Records that a member's split entry arrived or left on this walk (MAP-8, TIME-10).
    pub(crate) fn split_name(&mut self, slot: u32, split: usize) {
        *self.split_names.entry(slot).or_insert(0) |= 1 << split;
    }

    pub(crate) fn frame(&self, slot: u32) -> Report<'_> {
        Report { all: self, slot }
    }
}

/// A view of the publications of one frame.
#[derive(Clone, Copy)]
pub(crate) struct Report<'a> {
    all: &'a Publications,
    slot: u32,
}

impl Report<'_> {
    pub(crate) fn output<T: Stored>(self, link: Link<T>) -> News {
        self.all
            .outputs
            .get(&output(self.slot, link))
            .copied()
            .unwrap_or(News::None)
    }

    /// Whether the part of an output at this offset was published or lost.
    pub(crate) fn part(self, offset: u32) -> bool {
        let part = u64::from(self.slot) << 32 | u64::from(offset);
        self.all.outputs.get(&part) == Some(&News::Value)
    }

    pub(crate) fn split(self, split: u8) -> News {
        self.all
            .splits
            .get(&self.slot)
            .map_or(News::None, |ports| ports[split as usize])
    }

    /// Whether this split entry arrived or left on this walk (MAP-8, TIME-10).
    pub(crate) fn split_name(self, split: u8) -> bool {
        self.all
            .split_names
            .get(&self.slot)
            .is_some_and(|bits| bits & (1 << split) != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::Publications;
    use crate::views::News::{Keys, None, Value};

    /// MAP-10. Even a key-only replacement cannot hide a value loss.
    #[test]
    fn a_split_reports_the_strongest_change_in_either_order() {
        let mut all = Publications::default();
        for (weak, strong) in [(None, Keys), (None, Value), (Keys, Value)] {
            all.clear();
            all.split(0, 0, strong);
            all.split(0, 0, weak);
            all.split(0, 1, weak);
            all.split(0, 1, strong);
            assert_eq!(all.frame(0).split(0), strong);
            assert_eq!(all.frame(0).split(1), strong);
        }
    }
}
