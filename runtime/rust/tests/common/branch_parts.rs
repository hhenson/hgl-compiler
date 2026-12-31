//! What a selection gives that has parts or entries (CTRL-13), against a model that
//! knows no engine: a connection, what it held before, and what the selected source
//! holds now.
//!
//! The readers tell of every run, so one that nothing woke is found too (TIME-3).

use std::collections::BTreeMap;

use hgl_engine::collections::SetEdit;
use hgl_engine::composite::Both;
use hgl_engine::{Cx, Dict, Fault, In, Join, NodeDesc, Out, Piece, Set, Wire, Wiring, stored};

use super::branches::{IF, SWITCH};
use super::composites::{Quote, Split};
use super::members::Act::{self, Clear, Remove};
use super::members::{MAP, Random, desc, dict, drive, maybe, said, say};

/// The connections of a `Quote` or of a tuple of two.
pub type Two = Both<Wire<i64>, Both<Wire<i64>, ()>>;

/// Two connections as those of one composite.
pub fn two(first: Wire<i64>, second: Wire<i64>) -> Two {
    Both {
        first,
        rest: Both {
            first: second,
            rest: (),
        },
    }
}

node! {
    /// `when valid(x) { return x }`
    Same, 31, {}, (x: i64) -> i64,
    |_own, out, _cx| {
        if let Some(x) = x.value() {
            out.write(*x);
        }
    }
}

/// Writes a node with a number that tells of each run.
macro_rules! tells {
    ($(#[$about:meta])* $name:ident, $in:ty, |$input:ident| $text:expr) => {
        stored! {
            $(#[$about])*
            pub struct $name {}
        }
        impl Piece for $name {
            const DESC: &'static NodeDesc = &desc(stringify!($name), 30);
            const SINK: bool = true;
            type Consts = i64;
            type In = ($in,);
            type Out = ();

            fn init(_: &i64) -> Result<Self, Fault> {
                Ok($name {})
            }

            fn run(
                &mut self,
                number: &i64,
                ($input,): (In<'_, $in>,),
                _: &mut Out<'_, ()>,
                _: &mut Cx<'_>,
            ) -> Result<(), Fault> {
                say(format!("{} {}", number, $text));
                Ok(())
            }
        }
    };
}
tells! {
    /// The value that its input published, or that it lost one.
    Tells, i64, |x| match x.value() {
        Some(value) if x.modified() => value.to_string(),
        None if x.lost() => "lost".to_owned(),
        _ => "woken for nothing".to_owned(),
    }
}
tells! {
    /// The change of a dictionary, or that it lost its value.
    TellsDict, Dict<i64, i64>, |book| if book.modified() {
        let updated = book.updated().map(|(key, entry)| (key, *entry.value().unwrap()));
        let updated: BTreeMap<_, _> = updated.collect();
        let mut removed: Vec<_> = book.removed().collect();
        removed.sort_unstable();
        change(&updated, &removed)
    } else if book.lost() {
        "lost".to_owned()
    } else {
        "woken for nothing".to_owned()
    }
}

tells! {
    /// The same of a set.
    TellsSet, Set<i64>, |set| match set.delta() {
        Some(mut delta) => {
            delta.added.sort_unstable();
            delta.removed.sort_unstable();
            format!("{:?} without {:?}", delta.added, delta.removed)
        }
        None if set.lost() => "lost".to_owned(),
        None => "woken for nothing".to_owned(),
    }
}

fn change(updated: &BTreeMap<i64, i64>, removed: &[i64]) -> String {
    format!("{updated:?} without {removed:?}")
}

/// Wires a reader of `x` that tells of it as `number`.
pub fn tell(w: &mut Wiring, number: i64, x: Wire<i64>) {
    w.node::<Tells>(number, (x,));
}

/// What the readers of `w` tell, by cycle.
fn told(mut w: Wiring) -> Vec<String> {
    said();
    let result = w.replay::<i64>(vec![]);
    w.result(result);
    let mut cells = Vec::new();
    let ended = drive(
        w,
        |_| {},
        |time, _: In<'_, i64>| {
            let mut lines = said();
            lines.sort();
            cells.extend(lines.into_iter().map(|line| format!("{time}: {line}")));
        },
    );
    assert_eq!(ended, Ok(()));
    cells
}

/// One change of a source: nothing, a value, or its loss.
fn step(random: &mut Random) -> Option<Option<i64>> {
    match random.below(8) {
        0 => Some(None),
        1..=3 => Some(Some(random.below(4))),
        _ => None,
    }
}

/// The script of steps, for a source.
fn script<T: Clone>(steps: &[Option<T>]) -> Vec<(i64, T)> {
    let steps = (0..).zip(steps);
    steps
        .filter_map(|(time, step)| Some((time, step.clone()?)))
        .collect()
}

/// CTRL-2, CTRL-13. Four connections, two of them at a time as one value: taken as
/// they are, crossed by a branch, or in a branch of a branch. The third case has no
/// value, and the selector loses its own.
pub fn random_parts(seed: u64, steps: i64) {
    let mut random = Random::new(seed);
    let key: Vec<_> = (0..steps).map(|_| step(&mut random)).collect();
    let sources: [Vec<_>; 4] =
        std::array::from_fn(|_| (0..steps).map(|_| step(&mut random)).collect());

    let mut w = Wiring::new();
    let selector = maybe(&mut w, script(&key));
    let [a, b, c, d] = sources.each_ref().map(|steps| maybe(&mut w, script(steps)));
    let (first, second) = (two(a, b), two(c, d));
    let on = w.replay(vec![(0, true)]);
    let given = w.switch(SWITCH, selector, |cases| {
        cases.case(0, |i| i.outer_whole(&first));
        cases.case(1, |i| i.outer_whole(&second));
        cases.case(2, |i| two(i.replay(vec![]), i.replay(vec![])));
        cases.default(|i| {
            // Crossed, through another selection.
            let (on, second) = (i.outer(on), i.outer_whole(&second));
            i.if_then(IF, on, |i| {
                let second = i.outer_whole(&second);
                two(second.rest.first, second.first)
            })
        });
    });
    tell(&mut w, 0, given.first);
    tell(&mut w, 1, given.rest.first);

    // Which sources the parts are of, for each value of the selector.
    let leads = |key: i64| match key {
        0 => Some([0, 1]),
        1 => Some([2, 3]),
        2 => None,
        _ => Some([3, 2]),
    };
    let (mut selected, mut held) = (None, [None; 4]);
    let mut had = [None; 2];
    let mut expected = Vec::new();
    for time in 0..steps as usize {
        let before = selected;
        if let Some(step) = key[time] {
            selected = step;
        }
        for (held, steps) in held.iter_mut().zip(&sources) {
            if let Some(step) = steps[time] {
                *held = step;
            }
        }
        for part in 0..2 {
            let source = selected.and_then(leads).map(|leads| leads[part]);
            let now = source.and_then(|source| held[source]);
            let ticked = selected != before
                || source.is_some_and(|source: usize| sources[source][time].is_some());
            match (had[part], now) {
                (_, Some(value)) if ticked => expected.push(format!("{time}: {part} {value}")),
                (Some(_), None) => expected.push(format!("{time}: {part} lost")),
                _ => {}
            }
            had[part] = now;
        }
    }
    assert_eq!(told(w), expected, "seed {seed}");
}

/// The same of two dictionaries. A copy that is kept from the changes holds what the
/// selected one holds.
pub fn random_dicts(seed: u64, steps: i64) {
    let mut random = Random::new(seed);
    let key: Vec<_> = (0..steps).map(|_| step(&mut random)).collect();
    let sources: [Vec<Option<Vec<Act>>>; 2] = std::array::from_fn(|_| {
        let acts = (0..steps).map(|_| match random.below(8) {
            0 => Some(vec![Clear]),
            1..=4 => {
                let first = random.below(3);
                Some(vec![
                    Act::Set(first, random.below(4)),
                    Remove(first + 1 + random.below(2)),
                ])
            }
            _ => None,
        });
        acts.collect()
    });

    let mut w = Wiring::new();
    let selector = maybe(&mut w, script(&key));
    let [a, b] = sources.each_ref().map(|steps| dict(&mut w, script(steps)));
    let given = w.switch(SWITCH, selector, |cases| {
        cases.case(0, |i| i.outer(a));
        cases.case(1, |i| i.outer(b));
        cases.case(2, |i| i.replay_edits(vec![]));
        cases.default(|i| {
            // The same entries, given by a node of the branch.
            let b = i.outer(b);
            i.map(MAP, Join::Inner, (b,), |m, (entry,)| {
                m.node::<Same>((), (entry,))
            })
        });
    });
    w.node::<TellsDict>(0, (given,));
    // CTRL-13. In a branch that stays selected its samples are ticks of that branch.
    let on = w.replay(vec![(0, true)]);
    let within = w.if_then(IF, on, |i| i.outer(given));
    w.node::<TellsDict>(1, (within,));

    let lead = |key: i64| match key {
        0 => Some(0),
        2 => None,
        _ => Some(1),
    };
    let (mut selected, mut held) = (None, [None, None]);
    let mut had: Option<BTreeMap<i64, i64>> = None;
    let mut expected = Vec::new();
    for time in 0..steps as usize {
        let before = selected;
        if let Some(step) = key[time] {
            selected = step;
        }
        // What each source published, if it did.
        let mut ticks = [None, None];
        for source in 0..2 {
            let Some(acts) = &sources[source][time] else {
                continue;
            };
            let was: Option<BTreeMap<_, _>> = held[source].take();
            let (mut book, mut updated) = (was.clone().unwrap_or_default(), BTreeMap::new());
            for act in acts {
                match *act {
                    Act::Set(key, value) => {
                        book.insert(key, value);
                        updated.insert(key, value);
                    }
                    Remove(key) => {
                        book.remove(&key);
                    }
                    Clear => book.clear(),
                }
            }
            if was.as_ref() != Some(&book) || !updated.is_empty() {
                ticks[source] = Some(updated);
            }
            held[source] = Some(book);
        }
        let source = selected.and_then(lead);
        let now = source.and_then(|source| held[source].clone());
        let updated = if selected == before {
            source.and_then(|source: usize| ticks[source].clone())
        } else {
            now.clone()
        };
        match (&had, &now) {
            (_, Some(now)) => {
                if let Some(updated) = updated {
                    let had = had.iter().flat_map(BTreeMap::keys).copied();
                    let removed: Vec<_> = had.filter(|key| !now.contains_key(key)).collect();
                    expected.push(format!("{time}: 0 {}", change(&updated, &removed)));
                }
            }
            (Some(_), None) => expected.push(format!("{time}: 0 lost")),
            (None, None) => {}
        }
        had = now;
    }
    let both = expected.iter().flat_map(|line| {
        let within = line.replacen(": 0 ", ": 1 ", 1);
        [line.clone(), within]
    });
    assert_eq!(told(w), both.collect::<Vec<_>>(), "seed {seed}");
}

/// TYPE-5, CTRL-13. A list, and a composite that one node of the branch gives whole.
pub fn lists_and_nodes() {
    let mut w = Wiring::new();
    let on = w.replay(vec![(0, true), (2, false), (4, true)]);
    let x = w.replay(vec![(0, 5), (1, 6)]);
    let y = w.replay(vec![(3, 9)]);
    let row = w.if_else(
        IF,
        on,
        |i| {
            let (x, y) = (i.outer(x), i.outer(y));
            [x, y]
        },
        |i| {
            let x = i.outer(x);
            let split = i.node::<Split>((), (x,));
            let quote = i.parts::<Quote>(split);
            [quote.first, quote.rest.first]
        },
    );
    tell(&mut w, 0, row[0]);
    tell(&mut w, 1, row[1]);
    assert_eq!(
        told(w),
        ["0: 0 5", "1: 0 6", "2: 0 5", "2: 1 7", "4: 0 6", "4: 1 9"]
    );
}

/// CTRL-13. A selection between two sets with the same members, or between two empty
/// dictionaries, ticks and names no change. So does one around it that stays as it is.
pub fn equal_samples() {
    let mut w = Wiring::new();
    let outer = w.replay(vec![(0, true)]);
    let inner = w.replay(vec![(0, true), (1, false)]);
    let set = |w: &mut Wiring| w.replay_edits::<Set<i64>>(vec![(0, SetEdit::Whole(vec![1, 2]))]);
    let (a, b) = (set(&mut w), set(&mut w));
    let empty = |w: &mut Wiring| dict(w, vec![(0, vec![Clear])]);
    let (c, d) = (empty(&mut w), empty(&mut w));
    let sets = w.if_then(IF, outer, |i| {
        let (inner, a, b) = (i.outer(inner), i.outer(a), i.outer(b));
        i.if_else(IF, inner, |j| j.outer(a), |j| j.outer(b))
    });
    let dicts = w.if_then(IF, outer, |i| {
        let (inner, c, d) = (i.outer(inner), i.outer(c), i.outer(d));
        i.if_else(IF, inner, |j| j.outer(c), |j| j.outer(d))
    });
    w.node::<TellsSet>(0, (sets,));
    w.node::<TellsDict>(1, (dicts,));
    assert_eq!(
        told(w),
        [
            "0: 0 [1, 2] without []",
            "0: 1 {} without []",
            "1: 0 [] without []",
            "1: 1 {} without []"
        ]
    );
}
