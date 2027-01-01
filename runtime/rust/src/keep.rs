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

/// See the module. It and [`Keep`] are `pub` only because [`Keeps`] names them.
pub enum After<T> {
    /// What ends the evaluation of a collection, once this one has begun to
    /// edit it.
    Finish(fn(&mut T)),
    /// Who wants the value from before the first change.
    Keep(Keep<T>),
}

/// The place for one value that goes.
pub struct Keep<T> {
    boxed: fn(T) -> Box<Value>,
    erased: fn(&T) -> &Value,
    /// `None` for a value that is replaced whole: it moves here.
    snapshot: Option<Snapshot>,
    /// One thread sets it, once in a walk. A `Cell` would do, but would keep an
    /// [`Out`](crate::Out) from going to another thread.
    kept: OnceLock<Box<Value>>,
}

impl<T> Keep<T> {
    /// Takes the value that another one replaces.
    pub(crate) fn save(&self, old: T) {
        self.set((self.boxed)(old));
    }

    /// Copies a value that is about to change in place.
    pub(crate) fn before_edit(&self, value: &T, stamp: Time) {
        if let Some(snapshot) = self.snapshot {
            self.set(snapshot((self.erased)(value), stamp));
        }
    }

    /// The first one counts: it is from before the walk.
    fn set(&self, old: Box<Value>) {
        let _ = self.kept.set(old);
    }
}

fn boxed<T: Stored>(value: T) -> Box<Value> {
    Box::new(value)
}

fn erased<T: Stored>(value: &T) -> &Value {
    value
}

fn taken<T: Stored>(after: &mut dyn Any) -> Option<Box<Value>> {
    match after.downcast_mut::<After<T>>() {
        Some(After::Keep(keep)) => keep.kept.take(),
        _ => None,
    }
}

/// The [`Keep`] of one walk, for code that does not know the type of its value.
pub(crate) struct Kept {
    /// The offset of the output whose value it wants.
    at: u32,
    /// An [`After`] of that type.
    after: Box<dyn Any>,
    taken: fn(&mut dyn Any) -> Option<Box<Value>>,
}

impl Kept {
    /// For the output at `link`, which has a value.
    pub(crate) fn new<T: Stored>(link: Link<T>, snapshot: Option<Snapshot>) -> Self {
        #[cfg(test)]
        crate::trial::count(|counts| counts.mesh += 1);
        Kept {
            at: link.offset(),
            after: Box::new(After::<T>::Keep(Keep {
                boxed: boxed::<T>,
                erased: erased::<T>,
                snapshot,
                kept: OnceLock::new(),
            })),
            taken: taken::<T>,
        }
    }

    /// What the output at `link` has to do. Of a node with two outputs only one
    /// is the result.
    pub(crate) fn at<T: Stored>(&self, link: Link<T>) -> Option<&After<T>> {
        (self.at == link.offset()).then(|| {
            let after = self.after.downcast_ref();
            after.expect("an output has one type")
        })
    }

    /// The value that went, if the walk changed it.
    pub(crate) fn into_value(mut self) -> Option<Box<Value>> {
        (self.taken)(&mut *self.after)
    }
}

/// Who keeps a value that goes, in the walk of a host that copies a result. `()` is
/// nobody: it has no size, and the code for it asks nothing. So only
/// [`Job::Keep`](crate::flow::Job) does any work for a mesh. It is `pub` only because
/// `BranchResult` names it.
pub trait Keeps: Copy {
    /// What the output or the leaf at `link` has to do.
    fn at<T: Stored>(&self, link: Link<T>) -> Option<&After<T>>;
}

impl Keeps for () {
    #[inline]
    fn at<T: Stored>(&self, _: Link<T>) -> Option<&After<T>> {
        None
    }
}

impl Keeps for &Kept {
    fn at<T: Stored>(&self, link: Link<T>) -> Option<&After<T>> {
        #[cfg(test)]
        crate::trial::count(|counts| counts.mesh += 1);
        Kept::at(self, link)
    }
}
