//! What an evaluation still has to do once the value of its output changes:
//! end the edit of a collection, or keep the value that goes for a reader that
//! has yet to compare with it (CTRL-13).
//!
//! Only a walk that the host of a `mesh` makes keeps a value, and only that of
//! the one node that gives a member's result ([`Job::Keep`](crate::flow::Job)).
//! An [`Out`](crate::Out) has one word for both, since they never meet: the
//! first edit in place has copied the value before it begins.

use std::any::Any;
use std::sync::OnceLock;

use crate::memory::{Link, Stored};
use crate::views::Time;

/// A value whose type only its reader knows.
pub(crate) type Value = dyn Any + Send + Sync;
/// Copies the state of a value that is edited in place, as it was published at
/// that time.
pub(crate) type Snapshot = fn(&Value, Time) -> Box<Value>;
/// TYPE-5. Where an output lies, and the offset of the part of it that is wanted.
/// `None` where that is the whole output.
type Part<T> = Option<(Link<T>, u32)>;

/// See the module.
pub(crate) enum After<'k, T> {
    /// What ends the evaluation of a collection, once this one has begun to
    /// edit it.
    Finish(fn(&mut T)),
    /// Who wants the value from before the first change.
    Keep(Keep<'k, T>),
}

/// What an output does for a [`Kept`]. The type of its value is known here alone.
pub(crate) struct Keep<'k, T> {
    kept: &'k Kept,
    part: Part<T>,
    save: fn(&Kept, Part<T>, T),
    edit: fn(&Kept, &T, Time),
}

impl<T> Keep<'_, T> {
    /// Takes the value that another one replaces.
    pub(crate) fn save(&self, old: T) {
        (self.save)(self.kept, self.part, old);
    }

    /// Copies a value that is about to change in place. One with parts is edited
    /// through [`before_parts`](Self::before_parts).
    pub(crate) fn before_edit(&self, value: &T, stamp: Time) {
        if self.part.is_none() {
            (self.edit)(self.kept, value, stamp);
        }
    }

    /// The same for a value with parts, by what copies all of it or one part.
    pub(crate) fn before_parts(
        &self,
        value: &T,
        whole: impl FnOnce(&T) -> T,
        part: impl FnOnce(&T, Link<T>, u32) -> Option<Box<Value>>,
    ) {
        match self.part {
            None => self.save(whole(value)),
            Some((at, offset)) => self.kept.set(part(value, at, offset)),
        }
    }
}

/// The place for one value that goes in a walk.
pub(crate) struct Kept {
    /// The offset of the result whose value it wants: an output, or a part of one.
    at: u32,
    /// `None` for a value that is replaced whole: it moves here.
    snapshot: Option<Snapshot>,
    /// One thread sets it, once in a walk. A `Cell` would do, but would keep an
    /// [`Out`](crate::Out) from going to another thread.
    kept: OnceLock<Box<Value>>,
}

impl Kept {
    /// For the result at the offset `at`, which has a value.
    pub(crate) fn new(at: u32, snapshot: Option<Snapshot>) -> Self {
        #[cfg(test)]
        crate::trial::count(|counts| counts.mesh += 1);
        Kept {
            at,
            snapshot,
            kept: OnceLock::new(),
        }
    }

    /// What the output at `link` has to do. Of a node with two outputs only one
    /// is the result, or has it as a part.
    pub(crate) fn after<T: Stored>(&self, link: Link<T>) -> Option<After<'_, T>> {
        let part = if self.at == link.offset() {
            None
        } else if link.inside().holds(self.at) {
            Some((link, self.at))
        } else {
            return None;
        };
        Some(After::Keep(Keep {
            kept: self,
            part,
            save: |kept, part, old| {
                kept.set(match part {
                    None => Some(Box::new(old)),
                    Some((at, offset)) => old.into_part(at, offset),
                });
            },
            edit: |kept, value, stamp| {
                kept.set(kept.snapshot.map(|snapshot| snapshot(value, stamp)));
            },
        }))
    }

    /// The first one counts: it is from before the walk.
    fn set(&self, old: Option<Box<Value>>) {
        if let Some(old) = old {
            let _ = self.kept.set(old);
        }
    }

    /// The value that went, if the walk changed it.
    pub(crate) fn into_value(self) -> Option<Box<Value>> {
        self.kept.into_inner()
    }
}
