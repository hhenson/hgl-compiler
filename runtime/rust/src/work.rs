//! How much work a run does, in numbers that no clock and no load of the host changes.
//!
//! The feature `work-counts` turns them on, and so do the engine's own tests. A
//! production build has neither: [`Cx::count`] and [`Given::count`] are empty there, and a
//! run has no place for the numbers. Each run counts for itself, in its [`Given`], which
//! every graph of it reaches. What only the engine's own tests count is in `trial`.

use crate::given::Given;
use crate::piece::Cx;

/// What a run did since it was made: what `Run::work` gives with the feature `work-counts`.
///
/// Members are those of a `map`. The members of a mesh, the branches, the children of a
/// `capture` and the steps of a `reduce` are not among them, but their nodes are in
/// [`evaluated`](Self::evaluated).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// Nodes that were due and had their turn, in every graph of the run. Those that
    /// [`filtered`](Self::filtered) counts are among them.
    pub evaluated: u64,
    /// Walks of a member. One that waits is walked again, and counts again.
    pub members_visited: u64,
    /// Nodes whose body did not run, as only a passive input had news (TIME-3).
    pub filtered: u64,
    /// Members that started. One whose start failed is not among them.
    pub started: u64,
    /// Members that were stopped, also where a `stop` failed.
    pub stopped: u64,
}

impl Given {
    /// Adds to the work of the run.
    #[inline(always)]
    pub(crate) fn count(&self, add: impl FnOnce(&mut Work)) {
        #[cfg(any(test, feature = "work-counts"))]
        {
            let mut work = self.work.get();
            add(&mut work);
            self.work.set(work);
        }
        #[cfg(not(any(test, feature = "work-counts")))]
        let _ = add;
    }
}

impl Cx<'_> {
    /// Adds to the work of the run that the node is in.
    #[inline(always)]
    pub(crate) fn count(&self, add: impl FnOnce(&mut Work)) {
        #[cfg(any(test, feature = "work-counts"))]
        self.given().count(add);
        #[cfg(not(any(test, feature = "work-counts")))]
        let _ = add;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::Work;
    use crate::common::members::Act::{Remove, Set};
    use crate::common::members::{MAP, dict};
    use crate::common::{START, chained};
    use crate::{Driver, FOREVER, Join, Next, Run, Wiring};

    /// A `map` whose members have two nodes: two keys come, one ticks, and one leaves.
    fn start() -> Run {
        let mut wiring = Wiring::new();
        let d = vec![
            (0, vec![Set(1, 1), Set(2, 2)]),
            (1, vec![Set(1, 3)]),
            (2, vec![Remove(2)]),
        ];
        let d = dict(&mut wiring, d);
        let made = wiring.map(MAP, Join::Inner, (d,), |inner, (x,)| chained(inner, x, 2));
        wiring.result(made);
        Run::start(&Arc::new(wiring.plan()), START, FOREVER).expect("it starts")
    }

    fn cycle(run: &mut Run) {
        let Next::Cycle(now) = run.next(Driver::Simulation) else {
            panic!("a cycle follows");
        };
        run.cycle(now).expect("no node fails");
    }

    /// The source and the host have a turn in each cycle, and of the members those that
    /// are due. The end stops the member that is left. Another run has its own numbers.
    #[test]
    fn each_run_counts_its_own_work() {
        let (mut run, mut other) = (start(), start());
        assert_eq!(run.work(), Work::default());
        let mut expected = Work {
            evaluated: 2 + 2 * 2,
            members_visited: 2,
            started: 2,
            ..Work::default()
        };
        cycle(&mut run);
        assert_eq!(run.work(), expected);
        assert_eq!(other.work(), Work::default());
        cycle(&mut other);

        cycle(&mut run);
        expected.evaluated += 2 + 2;
        expected.members_visited += 1;
        assert_eq!(run.work(), expected);
        cycle(&mut run);
        expected.evaluated += 2;
        expected.stopped += 1;
        assert_eq!(run.work(), expected);

        run.end().expect("no stop fails");
        expected.stopped += 1;
        assert_eq!(run.work(), expected);
        // It had its first cycle alone.
        assert_eq!((other.work().evaluated, other.work().stopped), (6, 0));
        other.end().expect("no stop fails");
    }
}
