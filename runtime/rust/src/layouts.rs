//! The layouts of one round of a dispatch (GEN-39g.6).
//!
//! ```text
//! a call into the round --[Layouts::new]--> its own table
//! it, and each call on the round --[Layouts::refer]--> the number of a layout
//! ```
//!
//! A candidate may call its own dispatch again on a part of its value: an
//! option on an option. Which graph that starts is known only when the value
//! comes, and it may be one that is being wired. So wiring makes each layout
//! once and gives it a number, and a call refers to it by that number. A call
//! that gives on what it was given finds its own layout again. One that
//! changes an ordinary value on the way asks for another one each time, which
//! ends in wiring or at the bound.

use std::collections::HashMap;
use std::hash::Hash;

use crate::reserve::{Limit, reserve};

/// A layout, by its place in the table of its round.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayoutNumber(usize);

impl LayoutNumber {
    /// Its place, in the order in which the layouts were first asked for.
    pub fn index(self) -> usize {
        self.0
    }
}

/// The layouts that one call into a round has. Two such calls have a table
/// each, so they share none.
///
/// `O` is what a call gives of ordinary values. The implementation's number
/// stands for its generic arguments and the functions it is given, which are
/// known when the program is compiled. `T` is what wiring makes of a layout.
pub struct Layouts<O, T> {
    bound: usize,
    numbers: HashMap<(usize, O), LayoutNumber>,
    made: Vec<Option<T>>,
    failed: bool,
}

impl<O: Eq + Hash, T> Layouts<O, T> {
    /// An empty table that holds at most `bound` layouts.
    pub fn new(bound: usize) -> Self {
        Self {
            bound,
            numbers: HashMap::new(),
            made: Vec::new(),
            failed: false,
        }
    }

    /// The layout of `implementation` for the values `given`. The first call
    /// to ask for it makes it with `make`, which wires the calls inside it with
    /// the same table: one that asks for this layout again is given its number.
    ///
    /// Fails with `graph.instance_limit` at `at`, the call that asks for one
    /// more than the bound. The table is then of no further use: wiring failed.
    pub fn refer(
        &mut self,
        implementation: usize,
        given: O,
        at: &'static str,
        make: impl FnOnce(&mut Self, LayoutNumber) -> Result<T, Limit>,
    ) -> Result<LayoutNumber, Limit> {
        let laid = self.lay(implementation, given, at, make);
        self.failed |= laid.is_err();
        laid
    }

    fn lay(
        &mut self,
        implementation: usize,
        given: O,
        at: &'static str,
        make: impl FnOnce(&mut Self, LayoutNumber) -> Result<T, Limit>,
    ) -> Result<LayoutNumber, Limit> {
        let key = (implementation, given);
        let next = LayoutNumber(self.made.len());
        let (number, new) = reserve(&mut self.numbers, self.bound, key, at, || next)?;
        if new {
            self.made.push(None);
            let layout = make(self, number)?;
            self.made[number.0] = Some(layout);
        }
        Ok(number)
    }

    /// The layouts in the order of their numbers, once the call into the round
    /// is wired. `None` where any call for one failed.
    pub fn finish(self) -> Option<Vec<T>> {
        if self.failed {
            return None;
        }
        self.made.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{LayoutNumber, Layouts, Limit};

    /// What a hand-wired layout says it is: the implementation, the depth it
    /// was given, and the layout that its call on a part refers to.
    type Laid = (usize, i64, Option<usize>);

    /// `worth{depth}(what)`, whose candidate 1 calls `worth{next}(what.on)`
    /// while `next` gives a depth, and whose candidate 0 calls nothing.
    fn worth(
        layouts: &mut Layouts<i64, Laid>,
        depth: i64,
        next: fn(i64) -> Option<i64>,
        at: &'static str,
    ) -> Result<LayoutNumber, Limit> {
        layouts.refer(0, depth, at, |_, _| Ok((0, depth, None)))?;
        layouts.refer(1, depth, at, |layouts, _| {
            let inner = match next(depth) {
                Some(depth) => Some(worth(layouts, depth, next, "on a part")?.index()),
                None => None,
            };
            Ok((1, depth, inner))
        })
    }

    /// GEN-39g.6: a call on a part that gives on what it was given adds nothing
    /// to lay out, and refers to the layout it stands in.
    #[test]
    fn the_same_values_refer_to_one_layout() {
        let mut layouts = Layouts::new(2);
        let first = worth(&mut layouts, 3, Some, "into the round").unwrap();
        assert_eq!(first.index(), 1);
        assert_eq!(layouts.finish().unwrap(), [(0, 3, None), (1, 3, Some(1))]);
    }

    /// GEN-39g.6: two calls from outside share no layout, equal ones too.
    #[test]
    fn each_call_into_a_round_has_its_own() {
        let mut made = 0;
        for _ in 0..2 {
            let mut layouts = Layouts::new(1);
            layouts
                .refer(0, 3, "into the round", |_, _| {
                    made += 1;
                    Ok(())
                })
                .unwrap();
        }
        assert_eq!(made, 2);
    }

    /// GEN-39g.6, CTRL-1: a value changed on the way adds a layout each time,
    /// and an ordinary `if` can end them.
    #[test]
    fn changed_values_add_layouts_until_an_if_ends_them() {
        let mut layouts = Layouts::new(6);
        let next = |depth: i64| (depth > 0).then_some(depth - 1);
        worth(&mut layouts, 2, next, "into the round").unwrap();
        let laid = layouts.finish().unwrap();
        let depths: Vec<_> = laid.iter().map(|&(_, depth, _)| depth).collect();
        assert_eq!(depths, [2, 2, 1, 1, 0, 0]);
        assert_eq!(laid[1].2, Some(3));
        assert_eq!(laid[5].2, None);
    }

    /// GEN-39g.6: wiring fails where the layouts pass the bound, at the call
    /// that passes it and not at the one that led into the round.
    #[test]
    fn the_call_past_the_bound_fails() {
        let mut layouts = Layouts::new(6);
        let next = |depth: i64| Some(depth - 1);
        let failed = worth(&mut layouts, 9, next, "into the round");
        assert_eq!(
            failed,
            Err(Limit {
                code: "graph.instance_limit",
                at: "on a part",
            })
        );
        assert!(layouts.finish().is_none());
        // At the call into the round no layout is being made.
        let mut layouts = Layouts::new(1);
        layouts.refer(0, 1, "first", |_, _| Ok(())).unwrap();
        assert!(layouts.refer(0, 2, "second", |_, _| Ok(())).is_err());
        assert!(layouts.finish().is_none());
    }
}
