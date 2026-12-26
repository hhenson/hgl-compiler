//! What a scheduler does with its pending wakes, against a plain model, and how
//! many of them it reads for that. What a program sees is in
//! `tests/graph/waits.rs`.

use std::collections::{BTreeMap, BTreeSet};

use super::{Pending, name};
use crate::common::members::Random;
use crate::trial;
use crate::views::Time;

/// The same wakes, in the plainest form.
#[derive(Default)]
struct Model {
    tagged: BTreeMap<String, Time>,
    untagged: BTreeSet<Time>,
}

impl Model {
    fn first(&self) -> Option<Time> {
        let tagged = self.tagged.values().min();
        tagged
            .into_iter()
            .chain(self.untagged.first())
            .min()
            .copied()
    }
}

/// Every wake is where it can be found, and each heap is one.
fn check(pending: &Pending, model: &Model) {
    assert_eq!(pending.first(), model.first());
    for (heap, tagged) in [(&pending.tagged, true), (&pending.untagged, false)] {
        for (place, (time, slot)) in heap.iter().enumerate() {
            let of = &pending.slots[*slot as usize];
            assert_eq!((of.tagged, of.place as usize), (tagged, place));
            assert!(place == 0 || heap[(place - 1) / 2].0 <= *time);
            let tag = tagged.then_some(&*of.tag);
            assert_eq!(pending.find(of.name, *time, tag), Some(*slot));
            let same = match tag {
                Some(tag) => model.tagged.get(tag) == Some(time),
                None => model.untagged.contains(time),
            };
            assert!(same, "{tag:?} at {time}");
        }
    }
    assert_eq!(pending.tagged.len(), model.tagged.len());
    assert_eq!(pending.untagged.len(), model.untagged.len());
}

#[test]
fn random_wakes_agree_with_the_model() {
    let (seeds, steps) = if cfg!(miri) { (2, 60) } else { (20, 3000) };
    for seed in 0..seeds {
        let mut random = Random::new(seed);
        let (mut pending, mut model) = (Pending::default(), Model::default());
        let tags = [3, 40, 400][seed as usize % 3];
        let mut now = 0;
        for _ in 0..steps {
            let time = now + 1 + random.below(tags);
            // The empty text is a tag too.
            let tag = match random.below(tags) {
                0 => String::new(),
                tag => format!("tag {tag}"),
            };
            match random.below(20) {
                0..8 => {
                    pending.ask(time, Some(&tag));
                    model.tagged.insert(tag, time);
                }
                8..13 => {
                    pending.ask(time, None);
                    model.untagged.insert(time);
                }
                13..15 => {
                    pending.cancel(Some(&tag));
                    model.tagged.remove(&tag);
                }
                15 => {
                    pending.cancel(None);
                    model.untagged.pop_first();
                }
                16 if random.below(20) == 0 => {
                    pending.clear();
                    model = Model::default();
                }
                _ => {
                    now += random.below(4);
                    pending.take_due(now);
                    model.tagged.retain(|_, time| *time > now);
                    model.untagged.retain(|time| *time > now);
                }
            }
            check(&pending, &model);
        }
    }
}

/// A tag whose number is a time, and a wake without a tag for that time: they have
/// one name, and are told apart. No program can be expected to meet this.
#[test]
fn two_wakes_of_one_name_are_told_apart() {
    let tag = Some("a");
    let time = name(0, tag).cast_signed();
    for tag_first in [false, true] {
        let mut pending = Pending::default();
        let mut asks = [(time, None), (5, tag)];
        if tag_first {
            asks.reverse();
        }
        for (time, tag) in asks {
            pending.ask(time, tag);
        }
        assert_eq!(pending.named.len(), 1);
        let both = |pending: &Pending| (pending.tagged.len(), pending.untagged.len());
        assert_eq!(both(&pending), (1, 1));
        pending.ask(time, None);
        pending.ask(7, tag);
        assert_eq!(both(&pending), (1, 1));
        assert_eq!(pending.tagged[0].0, 7);
        pending.cancel(tag);
        assert_eq!(both(&pending), (0, 1));
        pending.ask(9, tag);
        pending.cancel(None);
        assert_eq!((both(&pending), pending.tagged[0].0), ((1, 0), 9));
        pending.cancel(tag);
        assert_eq!((both(&pending), pending.named.len()), ((0, 0), 0));
    }
}

/// With 10,000 wakes pending, one step reads at most 64 of them, whichever wake it
/// is for and wherever that goes.
#[test]
fn a_step_reads_few_of_many_wakes() {
    const LIMIT: usize = 64;
    let many: Time = if cfg!(miri) { 200 } else { 10_000 };
    for tagged in [false, true] {
        let tag = |nth: Time| format!("order {nth}");
        let mut pending = Pending::default();
        let mut most = [0; 4];
        let mut step = |kind: usize, pending: &mut Pending, run: &dyn Fn(&mut Pending)| {
            trial::counts();
            run(pending);
            most[kind] = most[kind].max(trial::counts().wakes);
        };
        let ask = |pending: &mut Pending, time, nth| {
            pending.ask(time, tagged.then(|| tag(nth)).as_deref());
        };
        // Times in no order, each once.
        let time = |nth: Time| 1_000_000 + nth * 7919 % many;
        for nth in 0..many {
            step(0, &mut pending, &|pending| ask(pending, time(nth), nth));
        }
        for nth in 0..many {
            // It goes to the front, to the end, and back.
            for time in [1 + nth % 2, 9_000_000, time(nth)] {
                if tagged {
                    step(1, &mut pending, &|pending| ask(pending, time, nth));
                } else {
                    step(1, &mut pending, &|pending| ask(pending, 1 + nth % 2, nth));
                    step(2, &mut pending, &|pending| pending.cancel(None));
                }
            }
            if tagged {
                step(2, &mut pending, &|pending| pending.cancel(Some(&tag(nth))));
                step(0, &mut pending, &|pending| ask(pending, time(nth), nth));
            }
        }
        for now in 0..many {
            step(3, &mut pending, &|pending| {
                pending.take_due(1_000_000 + now)
            });
        }
        assert_eq!(pending.first(), None);
        println!("most entries read, tagged {tagged}: ask, move, cancel, deliver {most:?}");
        assert!(
            most.iter().all(|most| (1..=LIMIT).contains(most)),
            "{most:?}"
        );
    }
}
