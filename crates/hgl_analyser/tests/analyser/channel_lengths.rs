//! What a channel carries, for each length its type packs may have
//! (SVC-41, TYPE-12, GEN-10, GEN-17, GEN-30).
//!
//! The compiler answers for all lengths at once. This writes structs and
//! channels that look random, works each channel out by writing its type
//! for one choice of lengths after another, as the rules say it, and
//! compares. The numbers are a fixed sequence, so each run is the same.

use std::fmt::Write as _;

use crate::common;

/// The most types a pack of a channel holds here.
const LONGEST: usize = 3;
/// How many programs are checked, and the channels of each.
const FILES: usize = 3;
const CHANNELS: usize = 150;

/// A type as a struct or a channel writes it.
#[derive(Clone, Debug)]
enum Ty {
    I64,
    /// `atomic<Pair>`
    Atomic,
    /// `rolling_window<i64, 2>`
    Window,
    /// A type parameter of the struct, by its slot.
    Param(usize),
    /// The lone name of the pack whose pattern this stands in.
    Lone(usize),
    /// `...Ps`
    Spread(usize),
    /// `...pattern`, of the pack.
    Each(usize, Box<Ty>),
    /// `Ps[key]`
    Member(Key),
    Tuple(Vec<Ty>),
    Delta(Box<Ty>),
    Apply(usize, Vec<Ty>),
    /// A constant given to a value parameter.
    Const(Key),
}

/// A constant: a number, or the value parameter of the struct.
#[derive(Clone, Copy, Debug)]
enum Key {
    Number(usize),
    Own,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Slot {
    Type,
    Value,
    Pack(usize, Option<usize>),
}

struct Struct {
    slots: Vec<Slot>,
    fields: Vec<Ty>,
}

/// What an argument is, once the lengths are known.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Given {
    /// Whether the type is an ordinary value type.
    Type(bool),
    Value(usize),
}

/// What the names in a type stand for.
#[derive(Clone, Default)]
struct Names {
    singles: Vec<Option<Given>>,
    packs: Vec<Vec<bool>>,
    lone: Option<(usize, bool)>,
    key: usize,
}

/// A type with its lengths in place: `None` where it is none, or whether it
/// is an ordinary value type, and whether it is written with a window.
type Judged = Option<(bool, bool)>;

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % limit as u64) as usize
    }
}

impl Key {
    fn number(self, names: &Names) -> usize {
        match self {
            Key::Number(number) => number,
            Key::Own => names.key,
        }
    }

    fn text(self) -> String {
        match self {
            Key::Number(number) => format!("N{number}"),
            Key::Own => "k".to_string(),
        }
    }
}

impl Ty {
    fn text(&self) -> String {
        let list = |types: &[Ty]| {
            let types: Vec<String> = types.iter().map(Ty::text).collect();
            types.join(", ")
        };
        match self {
            Ty::I64 => "i64".to_string(),
            Ty::Atomic => "atomic<Pair>".to_string(),
            Ty::Window => "rolling_window<i64, 2>".to_string(),
            Ty::Param(slot) => format!("A{slot}"),
            Ty::Lone(pack) => format!("P{pack}"),
            Ty::Spread(pack) => format!("...P{pack}"),
            Ty::Each(_, pattern) => format!("...{}", pattern.text()),
            Ty::Member(key) => format!("P0[{}]", key.text()),
            Ty::Tuple(types) => format!("tuple<{}>", list(types)),
            Ty::Delta(inner) => format!("delta<{}>", inner.text()),
            Ty::Apply(at, types) => format!("S{at}<{}>", list(types)),
            Ty::Const(key) => key.text(),
        }
    }

    /// The arguments that this one of a list stands for. `top` says that it
    /// is an argument of the channel's type, where an `atomic` counts.
    fn given(&self, all: &[Struct], names: &Names, top: bool) -> Option<Vec<(Given, bool)>> {
        let one = |(ordinary, window)| vec![(Given::Type(ordinary), window)];
        match self {
            Ty::Const(key) => Some(vec![(Given::Value(key.number(names)), false)]),
            Ty::Spread(pack) => {
                let types = names.packs[*pack].iter();
                Some(types.map(|&own| (Given::Type(own), false)).collect())
            }
            Ty::Each(pack, pattern) => names.packs[*pack]
                .iter()
                .map(|&own| {
                    let names = Names {
                        lone: Some((*pack, own)),
                        ..names.clone()
                    };
                    let (ordinary, window) = pattern.judged(all, &names, top)?;
                    Some((Given::Type(ordinary), window))
                })
                .collect(),
            other => other.judged(all, names, top).map(one),
        }
    }

    fn judged(&self, all: &[Struct], names: &Names, top: bool) -> Judged {
        Some(match self {
            Ty::I64 => (true, false),
            Ty::Atomic => (!top, false),
            Ty::Window => (false, true),
            Ty::Param(slot) => match names.singles[*slot]? {
                Given::Type(ordinary) => (ordinary, false),
                Given::Value(_) => return None,
            },
            Ty::Lone(pack) => match names.lone {
                Some((of, ordinary)) if of == *pack => (ordinary, false),
                _ => panic!("a lone name stands in its pattern"),
            },
            Ty::Member(key) => (*names.packs[0].get(key.number(names))?, false),
            Ty::Tuple(types) => {
                let mut judged = (true, false);
                for ty in types {
                    for (given, window) in ty.given(all, names, top)? {
                        judged.0 &= given == Given::Type(true);
                        judged.1 |= window;
                    }
                }
                judged
            }
            Ty::Delta(inner) => {
                inner.judged(all, names, top)?;
                (true, false)
            }
            Ty::Apply(at, types) => {
                let mut arguments = Vec::new();
                let mut written = false;
                for ty in types {
                    for (given, window) in ty.given(all, names, top)? {
                        arguments.push(given);
                        written |= window;
                    }
                }
                (all[*at].judged(all, &arguments)?, written)
            }
            Ty::Spread(_) | Ty::Each(..) | Ty::Const(_) => panic!("stands in a list"),
        })
    }
}

impl Struct {
    /// Whether it is an ordinary value type with `arguments`; `None` where
    /// it does not take them.
    fn judged(&self, all: &[Struct], arguments: &[Given]) -> Option<bool> {
        let pack = self
            .slots
            .iter()
            .position(|slot| matches!(slot, Slot::Pack(..)));
        let singles = self.slots.len() - usize::from(pack.is_some());
        let held = arguments.len().checked_sub(singles)?;
        let mut names = Names::default();
        let mut next = arguments.iter().copied();
        for slot in &self.slots {
            let single = match slot {
                Slot::Pack(least, most) => {
                    if held < *least || most.is_some_and(|most| held > most) {
                        return None;
                    }
                    let types = next.by_ref().take(held).map(|given| match given {
                        Given::Type(ordinary) => Some(ordinary),
                        Given::Value(_) => None,
                    });
                    names.packs.push(types.collect::<Option<_>>()?);
                    None
                }
                Slot::Type => match next.next()? {
                    Given::Value(_) => return None,
                    given => Some(given),
                },
                Slot::Value => match next.next()? {
                    Given::Type(_) => return None,
                    Given::Value(value) => {
                        names.key = value;
                        Some(Given::Value(value))
                    }
                },
            };
            names.singles.push(single);
        }
        if next.next().is_some() {
            return None;
        }
        let mut ordinary = true;
        for field in &self.fields {
            ordinary &= field.judged(all, &names, false)?.0;
        }
        Some(ordinary)
    }

    /// True where some number of ordinary arguments, no more than `most`
    /// and with 1 for each value, is taken.
    fn is_taken(&self, all: &[Struct], most: usize) -> bool {
        (0..=most).any(|held| {
            let arguments: Vec<Given> = self
                .slots
                .iter()
                .flat_map(|slot| match slot {
                    Slot::Pack(..) => vec![Given::Type(true); held],
                    Slot::Type => vec![Given::Type(true)],
                    Slot::Value => vec![Given::Value(1)],
                })
                .collect();
            self.judged(all, &arguments).is_some()
        })
    }

    fn text(&self, at: usize) -> String {
        let slots = self
            .slots
            .iter()
            .enumerate()
            .map(|(slot, kind)| match kind {
                Slot::Type => format!("A{slot}"),
                Slot::Value => "const k: i64".to_string(),
                Slot::Pack(least, most) => format!("...P0{{{least}:{}}}", bound(*most)),
            });
        let slots: Vec<String> = slots.collect();
        // Every parameter is used, so that its kind is settled.
        let used = (0..self.slots.len()).filter(|&slot| self.slots[slot] == Slot::Type);
        let used = used.map(|slot| format!("A{slot}"));
        let used: Vec<String> = used.collect();
        let mut text = format!(
            "struct S{at}<{}> {{ used: delta<tuple<{}>>",
            slots.join(", "),
            used.join(", ")
        );
        for (index, field) in self.fields.iter().enumerate() {
            write!(text, "\n f{index}: {}", field.text()).expect("a string takes text");
        }
        text + " }\n"
    }
}

fn bound(most: Option<usize>) -> String {
    most.map_or("*".to_string(), |most| most.to_string())
}

/// What the types that [`Writer`] writes may name.
#[derive(Clone, Copy)]
struct Scope<'a> {
    /// The struct's parameters; none in a channel.
    slots: &'a [Slot],
    packs: usize,
    /// The pack whose pattern the type stands in.
    lone: Option<usize>,
    /// How many of the structs are declared before.
    structs: usize,
}

struct Writer<'a> {
    random: &'a mut Random,
    all: &'a [Struct],
}

impl Writer<'_> {
    /// A type, with others inside it no deeper than `depth`.
    fn ty(&mut self, scope: Scope<'_>, depth: usize) -> Ty {
        let inside = depth > 0;
        match self.random.below(12) {
            0..=2 if inside => {
                let count = 1 + self.random.below(3);
                Ty::Tuple(self.list(scope, depth, count))
            }
            3..=6 if inside && scope.structs > 0 => self.apply(scope, depth),
            7 if inside => Ty::Delta(Box::new(self.ty(scope, depth - 1))),
            8 if scope.slots.contains(&Slot::Type) => loop {
                let slot = self.random.below(scope.slots.len());
                if scope.slots[slot] == Slot::Type {
                    break Ty::Param(slot);
                }
            },
            9 if !scope.slots.is_empty() && scope.packs > 0 => {
                let own = scope.slots.contains(&Slot::Value) && self.random.below(2) == 0;
                let number = self.random.below(3);
                Ty::Member(if own { Key::Own } else { Key::Number(number) })
            }
            10 => match self.random.below(6) {
                0 => Ty::Window,
                1..=3 => Ty::Atomic,
                _ => Ty::I64,
            },
            _ => scope.lone.map_or(Ty::I64, Ty::Lone),
        }
    }

    fn list(&mut self, scope: Scope<'_>, depth: usize, count: usize) -> Vec<Ty> {
        (0..count).map(|_| self.element(scope, depth)).collect()
    }

    /// An element of a list, an expansion more often than not.
    fn element(&mut self, scope: Scope<'_>, depth: usize) -> Ty {
        if scope.packs == 0 || self.random.below(5) < 2 {
            return self.ty(scope, depth.saturating_sub(1));
        }
        let pack = self.random.below(scope.packs);
        // An expansion inside a pattern spreads by itself (GEN-30).
        if depth == 0 || self.random.below(3) == 0 {
            return Ty::Spread(pack);
        }
        let inside = Scope {
            lone: Some(pack),
            ..scope
        };
        let mut pattern = vec![Ty::Lone(pack), self.element(inside, depth - 1)];
        if self.random.below(2) == 0 {
            pattern.reverse();
        }
        Ty::Each(pack, Box::new(Ty::Tuple(pattern)))
    }

    fn apply(&mut self, scope: Scope<'_>, depth: usize) -> Ty {
        let at = self.random.below(scope.structs);
        let own = scope.slots.contains(&Slot::Value);
        let mut arguments = Vec::new();
        for slot in &self.all[at].slots {
            if *slot == Slot::Value {
                let number = self.random.below(3);
                let own = own && self.random.below(2) == 0;
                arguments.push(Ty::Const(if own { Key::Own } else { Key::Number(number) }));
            } else if self.random.below(6) > 0 {
                arguments.push(self.element(scope, depth));
            }
        }
        // An application writes one argument at least.
        if arguments.is_empty() || self.random.below(4) == 0 {
            arguments.push(self.element(scope, depth));
        }
        Ty::Apply(at, arguments)
    }
}

/// Structs, each of which may hold those before it.
fn structs(random: &mut Random) -> Vec<Struct> {
    let mut all: Vec<Struct> = Vec::new();
    while all.len() < 8 {
        let mut slots = vec![Slot::Type; random.below(3)];
        if random.below(4) > 0 {
            let least = random.below(3);
            let most = (random.below(3) == 0).then(|| least + random.below(3));
            slots.insert(random.below(slots.len() + 1), Slot::Pack(least, most));
        }
        if random.below(3) == 0 {
            slots.insert(random.below(slots.len() + 1), Slot::Value);
        }
        if slots.is_empty() {
            continue;
        }
        let packs = usize::from(slots.iter().any(|slot| matches!(slot, Slot::Pack(..))));
        let scope = Scope {
            slots: &slots,
            packs,
            lone: None,
            structs: all.len(),
        };
        let count = 1 + random.below(3);
        let mut writer = Writer { random, all: &all };
        let fields = (0..count).map(|_| writer.ty(scope, 2)).collect();
        let made = Struct { slots, fields };
        // One that takes nothing is reported where it is declared.
        if made.is_taken(&all, 5) {
            all.push(made);
        }
    }
    all
}

/// SVC-41: a channel rejects where it is declared exactly where it does for
/// every length that makes its type one.
#[test]
fn a_channel_is_judged_as_by_trying_every_length() {
    let mut random = Random(1);
    let (mut rejected, mut accepted, mut skipped) = (0, 0, 0);
    for _ in 0..FILES {
        let all = structs(&mut random);
        let mut text = "module m\nstruct Pair { a: i64\n b: i64 }\n".to_string();
        for number in 0..4 {
            writeln!(text, "const N{number}: i64 = {number}").expect("a string takes text");
        }
        for (at, one) in all.iter().enumerate() {
            text += &one.text(at);
        }
        let first = text.lines().count();
        let mut expected = Vec::new();
        while expected.len() < CHANNELS {
            let bounds: Vec<(usize, usize)> = (0..1 + random.below(3))
                .map(|_| {
                    let least = random.below(3);
                    (least, least + random.below(LONGEST + 1 - least))
                })
                .collect();
            let scope = Scope {
                slots: &[],
                packs: bounds.len(),
                lone: None,
                structs: all.len(),
            };
            let mut writer = Writer {
                random: &mut random,
                all: &all,
            };
            let sent = writer.ty(scope, 3);
            let received = (writer.random.below(2) == 0).then(|| writer.ty(scope, 3));
            let is_list = |ty: &Ty| matches!(ty, Ty::Tuple(_) | Ty::Apply(..));
            if !is_list(&sent) || !received.iter().all(is_list) {
                continue;
            }
            let mut lengths = vec![Vec::new()];
            for &(least, most) in &bounds {
                lengths = lengths
                    .into_iter()
                    .flat_map(|chosen: Vec<usize>| {
                        (least..=most).map(move |length| [&chosen[..], &[length]].concat())
                    })
                    .collect();
            }
            let judged: Vec<bool> = lengths
                .into_iter()
                .filter_map(|lengths| {
                    let packs = lengths.into_iter().map(|length| vec![true; length]);
                    let names = Names {
                        packs: packs.collect(),
                        ..Names::default()
                    };
                    let (ordinary, mut window) = sent.judged(&all, &names, true)?;
                    if let Some(received) = &received {
                        window |= received.judged(&all, &names, true)?.1;
                    }
                    Some(ordinary && !window)
                })
                .collect();
            // A type that no lengths make one is reported as that, or not
            // told by what its fields hold.
            if judged.is_empty() {
                continue;
            }
            let rejects = !judged.contains(&true);
            let packs = bounds.iter().enumerate();
            let packs: Vec<String> = packs
                .map(|(pack, (least, most))| format!("...P{pack}{{{least}:{most}}}"))
                .collect();
            writeln!(
                text,
                "channel c{}<{}>(send: {}?){}",
                expected.len(),
                packs.join(", "),
                sent.text(),
                received.map_or(String::new(), |ty| format!(" -> {}", ty.text()))
            )
            .expect("a string takes text");
            expected.push(rejects);
        }
        let checked = common::check(&[("m.hgl", &text)]);
        let lines: Vec<&str> = text.lines().collect();
        let mut reported = vec![Vec::new(); lines.len() + 1];
        for finding in checked.judging() {
            let line = finding
                .at
                .split(':')
                .nth(1)
                .and_then(|line| line.parse().ok());
            let line: usize = line.expect("a finding has its line");
            assert!(
                line > first,
                "{}: {}\n{text}",
                finding.code,
                lines[line - 1]
            );
            reported[line].push(finding.code.as_str());
        }
        for (index, &rejects) in expected.iter().enumerate() {
            let line = first + index + 1;
            let codes = &reported[line];
            // Another report is of a type that this test does not judge.
            if codes.iter().any(|code| *code != "local:type/channel.type") {
                skipped += 1;
                continue;
            }
            assert_eq!(!codes.is_empty(), rejects, "{}\n{text}", lines[line - 1]);
            if rejects {
                rejected += 1
            } else {
                accepted += 1
            }
        }
    }
    // Both answers are tested, and few channels are left out.
    assert!(
        rejected > 20 && accepted > 20 && skipped < 20,
        "{rejected} {accepted} {skipped}"
    );
}
