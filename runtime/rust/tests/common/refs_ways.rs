//! A dictionary that is itself an entry, and leaves (MAP-10, END-10, TIME-10). Each
//! graph that can read it must hear of that: the member whose entry it is, and the
//! members in that one, whichever way they are given the dictionary
//! (hgl-compiler#3177).
//!
//! All of them read it at once in one program, and must tell the same.

use std::collections::{BTreeMap, BTreeSet};

use hgl_engine::{Cx, Dict, Fault, In, Join, NodeDesc, Out, Piece, Time, Wire, Wiring, stored};

use super::members::Act::{Remove, Set};
use super::members::{
    Act, INNER, MAP, OUTER, Random, Row, Script, dict, digits, drive, maybe, said,
};
use super::refs::{Entry, Item, Sample, desc};
use super::refs_model::{Plus, renumber, told};

node! {
    /// Its input, if that is above 4. Until then it gives nothing, and later it keeps
    /// what it gave.
    Above4, 40, {},
    (v: i64) -> i64,
    |_own, out, _cx| {
        if let Some(&value) = v.value() && value > 4 {
            out.write(value);
        }
    }
}

/// How a graph is given the dictionary.
#[derive(Clone, Copy, Debug)]
enum Way {
    /// With [`Wiring::outer`], as a whole.
    Whole,
    /// With [`Wiring::outer_dict`], by key.
    ByKey,
}
use Way::{ByKey, Whole};

/// From the member whose entry it is to the graph that reads it: a step for each
/// `map` between them.
const WAYS: [&[Way]; 7] = [
    &[],
    &[Whole],
    &[ByKey],
    &[Whole, Whole],
    &[Whole, ByKey],
    &[ByKey, ByKey],
    &[Whole, Whole, ByKey],
];

/// What a graph reads, as wires of it.
#[derive(Clone, Copy)]
struct Sources {
    /// Where the graph is.
    at: Wire<i64>,
    d: Wire<Dict<i64, i64>>,
    key: Wire<i64>,
    take: Wire<i64>,
    /// One key, for the members between.
    one: Wire<Dict<i64, i64>>,
}

impl Sources {
    /// The same in a graph inside, that is given the dictionary this way.
    fn inside(self, inner: &mut Wiring, way: Way) -> Self {
        Sources {
            at: inner.outer(self.at),
            d: match way {
                Whole => inner.outer(self.d),
                ByKey => inner.outer_dict(self.d),
            },
            key: inner.outer(self.key),
            take: inner.outer(self.take),
            one: inner.outer(self.one),
        }
    }
}

/// Wires what reads the dictionary, at the end of the way. Gives any node.
fn reads(wiring: &mut Wiring, from: Sources, way: &[Way]) -> Wire<i64> {
    if let Some((first, rest)) = way.split_first() {
        let made = wiring.map(INNER, Join::Inner, (from.one,), |inner, _| {
            let from = from.inside(inner, *first);
            reads(inner, from, rest)
        });
        return wiring.select(made, from.key);
    }
    let selects = wiring.select(from.d, from.key);
    let entry = wiring.node::<Entry>((), (from.key, from.d));
    let entry = wiring.follow(entry);
    let keeps = wiring.node::<Sample>((), (from.take, selects));
    let keeps = wiring.follow(keeps);
    // The members of a `map` over it stop when it leaves.
    let made = wiring.map(MAP, Join::Inner, (from.d,), |inner, (v,)| {
        inner.node::<Item>((), (v,))
    });
    let of_member = wiring.select(made, from.key);
    let keeps_member = wiring.node::<Sample>((), (from.take, of_member));
    let keeps_member = wiring.follow(keeps_member);
    for (letter, wire) in [
        ('s', selects),
        ('n', entry),
        ('k', keeps),
        ('m', of_member),
        ('l', keeps_member),
    ] {
        told(wiring, from.at, letter, wire);
    }
    selects
}

/// What is done to the program, and when.
#[derive(Default)]
struct Scripts {
    /// The digits of each number are an entry of the dictionary of dictionaries.
    /// A digit up to 4 is a key without a value.
    numbers: Script<Vec<Act>>,
    /// The keys whose member lives without such an entry.
    others: Script<Vec<Act>>,
    key: Script<Option<i64>>,
    take: Script<Option<i64>>,
}

/// Runs it. Gives the sorted lines of each way, without the number of the way.
fn run(scripts: &Scripts) -> Vec<Vec<String>> {
    let mut wiring = Wiring::new();
    let graph = &mut wiring;
    let numbers = dict(graph, scripts.numbers.clone());
    let others = dict(graph, scripts.others.clone());
    let one = dict(graph, vec![(0, vec![Set(1, 1)])]);
    let [key, take] = [&scripts.key, &scripts.take].map(|script| maybe(graph, script.clone()));
    let entries = graph.map(MAP, Join::Inner, (numbers,), |inner, (number,)| {
        let row = inner.node::<Row>((), (number,));
        inner.map(MAP, Join::Inner, (row,), |inner, (v,)| {
            inner.node::<Above4>((), (v,))
        })
    });
    let made = graph.map(OUTER, Join::Outer, (entries, others), |inner, (d, _)| {
        let member = inner.key();
        let (key, take) = (inner.outer(key), inner.outer(take));
        let one = inner.outer(one);
        for (nth, way) in (1..).zip(WAYS) {
            let at = inner.node::<Plus>(nth * 100, (member,));
            let from = Sources {
                at,
                d,
                key,
                take,
                one,
            };
            reads(inner, from, way);
        }
        inner.node::<Item>((), (member,))
    });
    wiring.result(made);
    said();
    let ended = drive(wiring, |_| {}, |_, _: In<'_, Dict<i64, i64>>| {});
    assert_eq!(ended, Ok(()));
    let mut lines = vec![Vec::new(); WAYS.len()];
    for line in said() {
        // `time at letter what`, and the first digit of `at` is the way.
        let (time, rest) = line.split_once(' ').expect("a line has a time");
        let way: usize = rest[..1].parse().expect("a line has a way");
        lines[way - 1].push(format!("{time} {}", &rest[1..]));
    }
    lines.iter_mut().for_each(|lines| lines.sort_unstable());
    lines
}

/// The case of hgl-compiler#3177. The entry of key 1 has only a key without a value,
/// and leaves. It comes back with a value, in the same slot of a new dictionary: what
/// was kept of the old one does not name it (END-10), and `d[key]` does (TIME-10).
///
/// `take` says when it is kept, and `kept` what is told of that after the start.
fn comes_back(take: Script<Option<i64>>, kept: &[&str]) {
    let scripts = Scripts {
        numbers: vec![
            (0, vec![Set(1, 3)]),
            (1, vec![Remove(1)]),
            (2, vec![Set(1, 9)]),
            (3, vec![Set(1, 8)]),
            (6, vec![Set(1, 7)]),
        ],
        others: vec![(0, vec![Set(1, 1)])],
        key: vec![(0, Some(0))],
        take,
    };
    let selected = [
        "00000 ref true true",
        "00001 ref true true",
        "00002 9",
        "00002 ref true true",
        "00003 8",
        "00006 7",
    ];
    let kept = [&["00000 ref true true"], kept].concat();
    for (way, lines) in WAYS.iter().zip(run(&scripts)) {
        for (letters, expected) in [("snm", &selected[..]), ("kl", &kept)] {
            for letter in letters.chars() {
                assert_eq!(of(&lines, letter), expected, "{letter} of {way:?}");
            }
        }
    }
}

/// What is told of one reader, without its letter and where it is.
fn of(lines: &[String], letter: char) -> Vec<String> {
    let lines = lines.iter().filter(|line| line[9..].starts_with(letter));
    lines
        .map(|line| line[..5].to_owned() + &line[10..])
        .collect()
}

/// What was kept has expired, and nobody is told, then or later. The next write is a
/// change, also where the new entry lies as the old one did (END-10). The one after
/// that names the same entry, and is none.
pub fn leaves_without_a_value() {
    comes_back(vec![(0, Some(1))], &[]);
    let kept = ["00004 8", "00004 ref true true", "00006 7"];
    comes_back(vec![(0, Some(1)), (4, Some(1)), (5, Some(1))], &kept);
}

/// The same where another key comes back: the members of the old one are gone.
pub fn comes_back_with_another_key() {
    let scripts = Scripts {
        numbers: vec![
            (0, vec![Set(1, 3)]),
            (1, vec![Remove(1)]),
            (2, vec![Set(1, 90)]),
        ],
        others: vec![(0, vec![Set(1, 1)])],
        key: vec![(0, Some(0)), (3, Some(1)), (4, Some(0))],
        take: vec![(0, Some(1))],
    };
    for (way, lines) in WAYS.iter().zip(run(&scripts)) {
        let moves = [
            "00000 ref true true",
            "00001 ref true true",
            "00003 9",
            "00003 ref true true",
            "00004 lost",
            "00004 ref true true",
        ];
        for letter in ['s', 'n', 'm'] {
            assert_eq!(of(&lines, letter), moves, "{letter} of {way:?}");
        }
        for letter in ['k', 'l'] {
            assert_eq!(
                of(&lines, letter),
                ["00000 ref true true"],
                "{letter} of {way:?}"
            );
        }
    }
}

/// What is kept in a cycle reads as what is selected in it (END-10): `k` as `s`, and `l`
/// as `m`. `lives` has the members of each cycle, and `takes` those in which it is kept.
/// No comparison of the ways shows that, as all of them share the node that keeps.
fn keeps_what_is_selected(lines: &[String], lives: &[BTreeSet<i64>], takes: &BTreeSet<Time>) {
    // What each reader of each member has.
    let mut shown: BTreeMap<(i64, char), Option<i64>> = BTreeMap::new();
    let mut lines = lines.iter().peekable();
    for (now, live) in (0..).zip(lives) {
        shown.retain(|(member, _), _| live.contains(member));
        let mut told: BTreeMap<_, Option<i64>> = BTreeMap::new();
        let of_now = |line: &&String| line[..5].parse() == Ok(now);
        while let Some(line) = lines.next_if(of_now) {
            let member = line[6..8].parse().expect("a line has a member");
            let letter = line[9..].chars().next().expect("a line has a letter");
            // It is a value, or that it was lost, or that another endpoint is named. That
            // comes with the value there, if it has one.
            let value = told.entry((member, letter)).or_default();
            *value = value.or(line[11..].parse().ok());
        }
        shown.extend(told);
        for member in live.iter().filter(|_| takes.contains(&now)) {
            let of = |letter| shown.get(&(*member, letter)).copied().flatten();
            assert_eq!(of('k'), of('s'), "at {now} in {member}");
            assert_eq!(of('l'), of('m'), "at {now} in {member}");
        }
    }
}

/// One run at random. Every way tells what the first one does: there the dictionary is
/// the member's own entry.
pub fn random_ways(seed: u64, steps: Time) {
    let mut random = Random::new(seed);
    let mut scripts = Scripts::default();
    let mut numbers = BTreeMap::new();
    // How often an entry left that had keys and no value.
    let mut silent = 0;
    let mut written: BTreeMap<(i64, i64), bool> = BTreeMap::new();
    let (mut others, mut takes) = (BTreeSet::new(), BTreeSet::new());
    let mut lives = Vec::new();
    for now in 0..steps {
        if random.below(2) == 0 {
            let before = numbers.clone();
            let acts = renumber(&mut random, &mut numbers, &mut BTreeSet::new());
            for key in before.keys().filter(|key| !numbers.contains_key(key)) {
                let of_key = written.range((*key, 0)..=(*key, i64::MAX));
                let values: Vec<_> = of_key.map(|(_, has)| *has).collect();
                silent += u64::from(!values.is_empty() && !values.contains(&true));
            }
            written.retain(|(key, _), _| numbers.contains_key(key));
            for (&key, &number) in &numbers {
                for (nth, digit) in digits(number) {
                    if digit == 0 {
                        written.remove(&(key, nth));
                    } else {
                        *written.entry((key, nth)).or_default() |= digit > 4;
                    }
                }
            }
            scripts.numbers.push((now, acts));
        }
        if random.below(8) == 0 {
            let key = random.below(5);
            let act = match random.below(4) {
                0 => {
                    others.remove(&key);
                    Remove(key)
                }
                _ => {
                    others.insert(key);
                    Set(key, 1)
                }
            };
            scripts.others.push((now, vec![act]));
        }
        if random.below(4) == 0 {
            let key = (random.below(8) != 0).then(|| random.below(3));
            scripts.key.push((now, key));
        }
        if random.below(4) == 0 {
            scripts.take.push((now, Some(1)));
            takes.insert(now);
        }
        lives.push(numbers.keys().chain(&others).copied().collect());
    }
    assert!(silent > 0 || steps < 100, "seed {seed} shows nothing");
    let lines = run(&scripts);
    assert!(!lines[0].is_empty());
    keeps_what_is_selected(&lines[0], &lives, &takes);
    for (way, lines_of_way) in WAYS.iter().zip(&lines).skip(1) {
        let pairs = lines[0].iter().zip(lines_of_way);
        let same = pairs.take_while(|(a, b)| a == b).count();
        let part = |lines: &[String]| lines[same..lines.len().min(same + 5)].join("\n  ");
        assert!(
            same == lines[0].len() && same == lines_of_way.len(),
            "with seed {seed}, by {way:?}\n  {}\nand at the entry\n  {}",
            part(lines_of_way),
            part(&lines[0])
        );
    }
}
