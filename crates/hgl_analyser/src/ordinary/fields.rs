//! What the fields of a struct show of its arguments, whatever they are and
//! however many.
//!
//! Part of [`super`]. "An `atomic` that a struct's own declaration writes
//! [...] leaves the struct one", and one in its argument does not, "where
//! the parameter it is given for stands outside the argument of a `delta`"
//! (TYPE-12). So an argument that is no ordinary value type makes the struct
//! none exactly where a field shows it, and each argument does so by itself.
//! A struct is therefore read once for the constants it is given, and the
//! answer is the places its fields show ([`Places`]), for every number of
//! arguments at once: no argument stands in for another, and none is counted
//! up to a limit. An `atomic` that the declaration writes itself is not
//! noted here, also not where a key selects it.

use std::borrow::Cow;
use std::collections::HashMap;
use std::rc::Rc;

use hgl_diagnostics::Location;

use super::offsets::{Even, Key, Selected, Side, Tie, tie};
use super::places::{ALL, Area, END, Line, Places, Run, Runs, common, solved};
use super::{Id, KeyTrial, RED_ZONE, STACK_GROWTH, Shape, structure};
use crate::instance_set::bounded_instance_key;
use crate::limits::Limits;
use crate::program::Program;
use crate::substitution::{Specialization, substitute_within};
use crate::types::{Argument, ConstantValue, GenericKind, NamedKind, Type};

/// What a type written in a struct is, by the number and the places of the
/// struct's arguments.
#[derive(Clone, Default)]
pub(super) struct Shown {
    /// The numbers of arguments with which a window or a `signal` that a
    /// declaration writes makes the type nonordinary. An `atomic` written
    /// there does not (TYPE-12).
    pub(super) found: Runs,
    /// Those with which it is no type: an application in it does not fit
    /// (GEN-10c), or a pack has no member with a key it asks for (GEN-17).
    pub(super) lost: Runs,
    /// Upper bounds on untried symbolic keys that must hold for the type to
    /// fit, even inside a `delta` (GEN-17a).
    pub(super) bounds: Vec<KeyBound>,
    /// The places whose argument it shows outside any `delta`.
    pub(super) places: Places,
    /// What the symbolic keys in it ask, each by itself.
    pub(super) selections: Vec<Selection>,
}

/// A bound on an untried symbolic key required for a pack indexing to fit,
/// by the numbers of arguments with which it applies (GEN-17a).
#[derive(Clone)]
pub(super) struct KeyBound {
    /// The numbers of arguments with which the indexing is present.
    pub(super) counts: Runs,
    /// The bound on the key's offset.
    pub(super) tie: Tie,
}

/// What one use of a symbolic key asks outside any `delta`: that one of the
/// members it can select is ordinary (GEN-17, TYPE-12).
#[derive(Clone, Default)]
pub(super) struct Selection {
    /// The numbers of arguments with which it asks that.
    pub(super) counts: Runs,
    /// The members. One ordinary type among them is enough for the key.
    pub(super) choices: Vec<Choice>,
}

/// A member that a symbolic key can select, by what makes it ordinary. A
/// field can build one from several arguments, before or behind the pack that
/// it forwards: the `tuple<H, G>` of `Pick<k, tuple<H, G>, ...Us>` is ordinary
/// where the types given for both are.
#[derive(Clone)]
pub(super) struct Choice {
    /// The numbers of arguments with which it is there and is not ruled out.
    pub(super) counts: Runs,
    /// The places whose arguments have to be ordinary, each of them.
    pub(super) places: Places,
    /// The part of the pack in which one type has to be ordinary too, any
    /// one. `None` where the pack is not asked.
    pub(super) member: Option<Reach>,
    /// What an untried key has to be, by the number of arguments, to select
    /// this member. The other choices of the key are held to the same key.
    pub(super) ties: Vec<Tie>,
}

/// The arguments with at least so many in front and so many behind. A key
/// that is none of the tried ones selects its member among them (GEN-17a).
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Reach {
    /// The least number of arguments in front.
    pub(super) front: u64,
    /// The least number of arguments behind.
    pub(super) back: u64,
    /// The one place among them that the key selects, where that is known.
    pub(super) at: Option<Selected>,
}

impl Reach {
    /// The least that holds what is in either. It tells the place only where
    /// that is the same.
    fn or(self, other: Reach) -> Reach {
        Reach {
            front: self.front.min(other.front),
            back: self.back.min(other.back),
            at: self.at.filter(|_| self.at == other.at),
        }
    }
}

/// How many choices one key holds apart, and how many selections a struct
/// (GEN-13). Past them a key is taken to find an ordinary member, which the
/// concrete instance checks.
const CHOICES: usize = 64;

impl Choice {
    /// True where both ask the same of the arguments.
    fn asks_as(&self, other: &Choice) -> bool {
        let holds = |all: &Places, some: &Places| {
            let mut all = all.clone();
            some.iter().all(|area| !all.add(area))
        };
        self.member == other.member
            && self.ties.len() == other.ties.len()
            && self.ties.iter().all(|tie| other.ties.contains(tie))
            && holds(&self.places, &other.places)
            && holds(&other.places, &self.places)
    }

    /// True where it says what its key is.
    fn is_tied(&self) -> bool {
        !self.ties.is_empty() || self.member.is_some_and(|reach| reach.at.is_some())
    }

    /// This for whatever key, which asks no more.
    fn untied(mut self) -> Choice {
        self.ties.clear();
        self.member = self.member.map(|reach| Reach { at: None, ..reach });
        self
    }

    /// The ways in which this is ordinary where its own type has symbolic
    /// keys too, as `Pick<k, ...Us>` given to another `Pick`: each of its
    /// `selections` then needs one of its members beside what this asks.
    fn with_nested(self, selections: &[Selection]) -> Vec<Choice> {
        let mut ways = vec![self];
        for selection in selections {
            let mut next = Selection::default();
            for way in &ways {
                let free = way.counts.without(&selection.counts);
                next.choose(&Choice {
                    counts: free,
                    ..way.clone()
                });
                let asked = way.counts.both(&selection.counts);
                for choice in &selection.choices {
                    let mut places = way.places.clone();
                    for area in choice.places.iter() {
                        places.add(area);
                    }
                    let mut ties = way.ties.clone();
                    tie(&mut ties, &choice.ties);
                    next.choose(&Choice {
                        counts: asked.both(&choice.counts),
                        places,
                        ties,
                        // Each asks for a member of its own. One where
                        // either looks is the less that both ask.
                        member: match (way.member, choice.member) {
                            (Some(one), Some(other)) => Some(one.or(other)),
                            (one, other) => one.or(other),
                        },
                    });
                }
            }
            ways = next.choices;
        }
        ways
    }
}

impl Selection {
    /// Adds a member that the key can select, where some number of arguments
    /// has it.
    fn choose(&mut self, choice: &Choice) {
        if choice.counts.is_empty() {
            return;
        }
        if let Some(own) = self.choices.iter_mut().find(|own| own.asks_as(choice)) {
            for run in choice.counts.iter() {
                own.counts.add(run);
            }
            return;
        }
        // Choices that differ in their keys alone are one before any is given
        // up.
        if self.choices.len() >= CHOICES && self.choices.iter().any(Choice::is_tied) {
            for own in std::mem::take(&mut self.choices) {
                self.choose(&own.untied());
            }
            return self.choose(&choice.clone().untied());
        }
        match self.choices.len() {
            0..CHOICES => self.choices.push(choice.clone()),
            CHOICES => self.choices.push(Choice {
                counts: Runs::of(ALL),
                places: Places::default(),
                member: None,
                ties: Vec::new(),
            }),
            _ => {}
        }
    }

    /// Adds the member that is `all` together, with a number of arguments in
    /// `run` and a key that `ties` hold for. A type of the pack that it shows
    /// is one in `reach`. Where it is ordinary whatever the arguments are,
    /// nothing is asked any more but that the key is such a one.
    fn offer(&mut self, run: Run, all: &Part, reach: Reach, ties: &[Tie]) {
        // One that is no ordinary type itself never is the member, whatever
        // the outer arguments are.
        let mut ordinary = Runs::of(run);
        for none in all.shown.found.iter() {
            ordinary.remove(none);
        }
        // One that shows no outer argument, and has no symbolic key of its
        // own, is it.
        let mut settled = ordinary.without(&all.each);
        for shows in all.shown.places.iter().map(Area::counts) {
            settled.remove(shows);
        }
        for selection in &all.shown.selections {
            settled = settled.without(&selection.counts);
        }
        if ties.is_empty() {
            self.counts = self.counts.without(&settled);
        } else {
            self.choose(&Choice {
                counts: settled.clone(),
                places: Places::default(),
                member: None,
                ties: ties.to_vec(),
            });
        }
        let ordinary = ordinary.without(&settled);
        let (alone, beside) = (ordinary.without(&all.each), ordinary.both(&all.each));
        for (counts, member) in [(alone, None), (beside, Some(reach))] {
            let choice = Choice {
                counts,
                places: all.shown.places.clone(),
                member,
                ties: ties.to_vec(),
            };
            for way in choice.with_nested(&all.shown.selections) {
                self.choose(&way);
            }
        }
    }

    /// True where both ask the same.
    fn asks_as(&self, other: &Selection) -> bool {
        let same = |one: &Runs, other: &Runs| {
            one.without(other).is_empty() && other.without(one).is_empty()
        };
        let holds = |all: &[Choice], some: &[Choice]| {
            some.iter().all(|one| {
                all.iter()
                    .any(|own| own.asks_as(one) && same(&own.counts, &one.counts))
            })
        };
        same(&self.counts, &other.counts)
            && holds(&self.choices, &other.choices)
            && holds(&other.choices, &self.choices)
    }

    /// What it asks where the number of arguments is in `run`.
    fn within(&self, run: Run) -> Selection {
        let choices = self.choices.iter().map(|choice| Choice {
            counts: choice.counts.within(run),
            ..choice.clone()
        });
        Selection {
            counts: self.counts.within(run),
            choices: choices.filter(|choice| !choice.counts.is_empty()).collect(),
        }
    }
}

/// [`Shown`], of a type that may stand in the pattern of an expansion.
#[derive(Clone, Default)]
struct Part {
    shown: Shown,
    /// The numbers of arguments with which it shows the one type that the
    /// pack's lone name is in a pattern (GEN-30).
    each: Runs,
}

impl Shown {
    /// Adds what `other` shows. True where some of it is new.
    fn add(&mut self, other: &Shown) -> bool {
        let mut new = false;
        for run in other.found.iter() {
            new |= self.found.add(run);
        }
        for run in other.lost.iter() {
            new |= self.lost.add(run);
        }
        for bound in &other.bounds {
            new |= self.bound(bound);
        }
        for selection in &other.selections {
            new |= self.select(selection);
        }
        for area in other.places.iter() {
            new |= self.places.add(area);
        }
        new
    }

    /// Adds a key bound needed for the type to fit. True where it is new.
    /// One past the limit is left to the concrete instance (GEN-13).
    fn bound(&mut self, bound: &KeyBound) -> bool {
        if bound.counts.is_empty() {
            return false;
        }
        if let Some(own) = self.bounds.iter_mut().find(|own| own.tie == bound.tie) {
            let mut new = false;
            for run in bound.counts.iter() {
                new |= own.counts.add(run);
            }
            return new;
        }
        if self.bounds.len() < CHOICES {
            self.bounds.push(bound.clone());
            return true;
        }
        false
    }

    /// Adds what a symbolic key asks beside what the others ask. True where
    /// it is new. One past the limit is left to the concrete instance.
    fn select(&mut self, selection: &Selection) -> bool {
        let new = !selection.counts.is_empty()
            && self.selections.len() < CHOICES
            && !self.selections.iter().any(|own| own.asks_as(selection));
        if new {
            self.selections.push(selection.clone());
        }
        new
    }
}

impl Part {
    /// Adds what `other` shows.
    fn add(&mut self, other: &Part) {
        self.shown.add(&other.shown);
        for run in other.each.iter() {
            self.each.add(run);
        }
    }

    /// What it shows where the number of arguments is in `run`.
    fn within(&self, run: Run) -> Part {
        if run == ALL {
            return self.clone();
        }
        let mut places = Places::default();
        for area in self.shown.places.iter() {
            for left in solved(area, &[Line::count(run)]) {
                places.add(left);
            }
        }
        Part {
            shown: Shown {
                found: self.shown.found.within(run),
                lost: self.shown.lost.within(run),
                bounds: (self.shown.bounds.iter())
                    .filter_map(|bound| {
                        let counts = bound.counts.within(run);
                        (!counts.is_empty()).then_some(KeyBound {
                            counts,
                            tie: bound.tie,
                        })
                    })
                    .collect(),
                places,
                selections: (self.shown.selections.iter())
                    .map(|selection| selection.within(run))
                    .filter(|selection| !selection.counts.is_empty())
                    .collect(),
            },
            each: self.each.within(run),
        }
    }
}

impl Line {
    /// The number of arguments, the one at the place among them, is in `run`.
    fn count(run: Run) -> Line {
        Line {
            fixed: 1,
            front: 1,
            back: 1,
            run,
        }
    }
}

/// How many arguments a part of a list written in a struct is.
#[derive(Clone, Copy, Default)]
struct Span {
    /// Those that are no expansion.
    single: u64,
    /// How often the struct's pack is spread.
    spread: u64,
}

impl Span {
    /// This part with one argument more.
    fn with(self, spread: bool) -> Span {
        Span {
            single: self.single + u64::from(!spread),
            spread: self.spread + u64::from(spread),
        }
    }

    /// All the arguments, of which `spread` says whether each is an
    /// expansion; then for each, what is in front of it and what is behind it.
    fn around(spread: &[bool]) -> (Span, Vec<(Span, Span)>) {
        let whole = spread
            .iter()
            .fold(Span::default(), |sum, &one| sum.with(one));
        let (mut front, mut sides) = (Span::default(), Vec::with_capacity(spread.len()));
        for &one in spread {
            let next = front.with(one);
            let back = Span {
                single: whole.single - next.single,
                spread: whole.spread - next.spread,
            };
            sides.push((front, back));
            front = next;
        }
        (whole, sides)
    }
}

/// The struct whose fields are read, and what it is read with.
struct Scope<'a> {
    shape: Shape<'a>,
    /// Its value parameters, with their constants.
    constants: Vec<(Location, &'a Argument)>,
    /// The entry that is read, which reads others.
    reader: usize,
}

impl Scope<'_> {
    /// How many arguments the parameters beside the pack take.
    fn fixed(&self) -> u64 {
        let packs = usize::from(self.shape.pack.is_some());
        (self.shape.read.generics.len() - packs) as u64
    }

    /// How many arguments the struct may have.
    fn counts(&self) -> Run {
        let fixed = self.fixed();
        (fixed, self.shape.pack.map_or(fixed, |_| END))
    }

    /// The places of the arguments that the parameter `slot` takes.
    fn taken(&self, slot: usize) -> Area {
        let one = |count: usize| (count as u64, count as u64);
        let behind = self.shape.read.generics.len() - slot - 1;
        match self.shape.pack {
            Some((pack, _)) if slot == pack => Area {
                front: (pack as u64, END),
                back: (behind as u64, END),
            },
            Some((pack, _)) if slot > pack => Area {
                front: ALL,
                back: one(behind),
            },
            _ => Area {
                front: one(slot),
                back: ALL,
            },
        }
    }

    /// The whole pack, where the struct has one.
    fn reach(&self) -> Reach {
        self.shape.pack.map_or_else(Reach::default, |(slot, _)| {
            let own = self.taken(slot);
            Reach {
                front: own.front.0,
                back: own.back.0,
                at: None,
            }
        })
    }

    /// How many arguments `span` is, by the number of the struct's own.
    fn number(&self, span: Span) -> Even {
        // The pack holds what the other parameters leave.
        Even {
            fixed: i128::from(span.single) - i128::from(span.spread) * i128::from(self.fixed()),
            times: i128::from(span.spread),
        }
    }

    /// The least and the greatest offset with which a key selects, by `at`,
    /// the argument with `beside` between it and that end, in a list of
    /// `whole`. Then where in the struct's own list the type is, where the
    /// argument is an expansion of the pack.
    fn selected(
        &self,
        at: Selected,
        whole: Span,
        beside: Span,
        spread: bool,
    ) -> Option<([Tie; 2], Option<Selected>)> {
        let less = at.less.of(self.number(whole))?;
        let first = less.plus(self.number(beside))?;
        let last = less.plus(self.number(beside.with(spread)))?.and(-1)?;
        let tie = |least, bound| Tie {
            key: at.key,
            least,
            bound,
        };
        let pack = self.reach();
        let before = match at.side {
            Side::Front => pack.front,
            Side::Back => pack.back,
        };
        let own = first.and(-i128::from(before));
        let own = own.filter(|_| spread).map(|less| Selected { less, ..at });
        Some(([tie(true, first), tie(false, last)], own))
    }

    /// True where `at` is the struct's first type pack, which absorbs whatever
    /// arguments the other parameters leave in a flat application (GEN-10d).
    fn is_first_pack(&self, at: Location) -> bool {
        matches!(self.shape.pack, Some((pack, _)) if self.shape.read.generics[pack].at == at)
    }

    /// True where `ty` spreads the struct's first pack by its bare name, `...Us`.
    /// Its lone name in a pattern is written the same (GEN-30).
    fn is_pack(&self, ty: &Type) -> bool {
        matches!(ty, Type::Parameter { at, .. } if self.is_first_pack(*at))
    }

    /// The numbers of the struct's arguments that make each span as long as
    /// the run beside it.
    fn fitting(&self, spans: &[(Span, Run)]) -> Option<Run> {
        let lines: Vec<Line> = spans
            .iter()
            .map(|(span, run)| Line {
                fixed: self.number(*span).fixed,
                front: span.spread,
                back: 0,
                run: *run,
            })
            .collect();
        let whole = Area {
            front: self.counts(),
            back: (0, 0),
        };
        solved(whole, &lines).first().map(|area| area.front)
    }

    /// The numbers of this struct's arguments for which `whole` falls in one
    /// of `counts`.
    fn fitted_runs(&self, whole: Span, counts: &Runs) -> Runs {
        let mut fitted = Runs::default();
        for run in counts.iter() {
            if let Some(run) = self.fitting(&[(whole, run)]) {
                fitted.add(run);
            }
        }
        fitted
    }

    /// What a tie of an inner struct says in terms of this struct's arguments,
    /// where the inner struct takes `whole`.
    fn outer_tie(&self, whole: Span, inner: &Tie) -> Option<Tie> {
        let bound = inner.bound.of(self.number(whole))?;
        Some(Tie { bound, ..*inner })
    }
}

/// One struct with its constants.
struct Entry {
    id: Id,
    /// An argument for each parameter: the constant of a value parameter.
    given: Vec<Argument>,
    /// What is known of it so far.
    shown: Rc<Shown>,
    /// The entries that read this one, and are read again where it grows.
    readers: Vec<usize>,
}

/// The structs read so far.
///
/// A struct may hold itself (TYPE-6). It is then read with what is known of
/// it, and again while that grows, so the answer is the least that holds.
/// Each answer on the way, and one cut short, shows nothing that is not so.
pub(super) struct Fields<'p> {
    program: &'p Program,
    trials: &'p [(Location, KeyTrial)],
    next_key: Option<Location>,
    known: HashMap<String, usize>,
    entries: Vec<Entry>,
    /// The entries to read again.
    waiting: Vec<usize>,
    /// How much may still be read (GEN-13).
    left: usize,
}

impl<'p> Fields<'p> {
    pub(super) fn new(program: &'p Program, trials: &'p [(Location, KeyTrial)]) -> Self {
        Self {
            program,
            trials,
            next_key: None,
            known: HashMap::new(),
            entries: Vec::new(),
            waiting: Vec::new(),
            left: crate::INSTANCES,
        }
    }

    /// The first positional key whose value this walk has yet to try.
    pub(super) fn next_key(&self) -> Option<Location> {
        self.next_key
    }

    /// The least offset that each key tried may have, in the order of
    /// [`Key`].
    pub(super) fn offsets(&self) -> Vec<u64> {
        let offsets = self.trials.iter().map(|(_, trial)| match trial {
            KeyTrial::Front(offset) | KeyTrial::Back(offset) => *offset,
            // No tie is on a key that is known.
            KeyTrial::Index(_) => 0,
        });
        offsets.collect()
    }

    /// The trial shared by all positional uses of the value parameter, with
    /// its place among the trials.
    pub(super) fn key_trial(&mut self, at: Location) -> Option<(Key, KeyTrial)> {
        let trial = self
            .trials
            .iter()
            .enumerate()
            .find(|(_, (key, _))| *key == at)
            .map(|(place, (_, trial))| (place, *trial));
        if trial.is_none() {
            self.next_key.get_or_insert(at);
        }
        trial
    }

    /// What the struct `id` shows, with the constants among `given`.
    pub(super) fn shown(&mut self, id: Id, given: Vec<Argument>) -> Rc<Shown> {
        let Some(at) = self.entry(id, given) else {
            return Rc::default();
        };
        while let Some(next) = self.waiting.pop() {
            self.read(next);
        }
        Rc::clone(&self.entries[at].shown)
    }

    /// The entry of the struct `id` with `given`, read where it is new.
    /// `None` for constants too long to tell apart. That is not reported, so it
    /// is the default bound and no limit of the program (GEN-13).
    fn entry(&mut self, id: Id, given: Vec<Argument>) -> Option<usize> {
        let key = bounded_instance_key(&Limits::DEFAULT, id, &given, &[], &[])?;
        if let Some(&at) = self.known.get(&key) {
            return Some(at);
        }
        let at = self.entries.len();
        self.known.insert(key, at);
        self.entries.push(Entry {
            id,
            given,
            shown: Rc::default(),
            readers: Vec::new(),
        });
        // A struct in a struct is read by this function calling itself;
        // `stacker` gives the thread more stack where it runs low.
        stacker::maybe_grow(RED_ZONE, STACK_GROWTH, || self.read(at));
        Some(at)
    }

    /// Reads the fields of the entry `at`, and has those that read it read
    /// again where they show more than was known.
    fn read(&mut self, at: usize) {
        if self.left == 0 {
            return;
        }
        self.left -= 1;
        let program = self.program;
        let Some(read) = structure(program, self.entries[at].id) else {
            return;
        };
        let given = self.entries[at].given.clone();
        let constants: Vec<(Location, &Argument)> = read
            .generics
            .iter()
            .zip(&given)
            .filter(|(_, argument)| matches!(argument, Argument::Constant(_)))
            .map(|(generic, argument)| (generic.at, argument))
            .collect();
        let scope = Scope {
            shape: Shape::of(read),
            constants,
            reader: at,
        };
        let mut shown = Shown::default();
        // A field inherited through a pack has no type among the members,
        // so each parent is looked at as the struct it is.
        let members = read.members.iter().map(|member| &member.ty);
        for ty in members.chain(&read.parents) {
            let placed = if scope.constants.is_empty() {
                Cow::Borrowed(ty)
            } else {
                // GEN-17: a key is worked out before its member is found.
                let placed = substitute_within(ty, &scope.constants);
                Cow::Owned(program.resolve_instance_type(placed))
            };
            shown.add(&self.part(&scope, &placed, false).shown);
        }
        let mut all = Shown::clone(&self.entries[at].shown);
        if !all.add(&shown) {
            return;
        }
        let size = all.places.len() + all.selections.len() + all.bounds.len();
        self.left = self.left.saturating_sub(size);
        self.entries[at].shown = Rc::new(all);
        for &reader in &self.entries[at].readers {
            if !self.waiting.contains(&reader) {
                self.waiting.push(reader);
            }
        }
    }

    /// What `ty`, written in the struct of `scope`, shows. `alone` says that
    /// it stands in a pattern of the struct's pack, whose lone name is then
    /// one type (GEN-30).
    fn part(&mut self, scope: &Scope<'_>, ty: &Type, alone: bool) -> Part {
        let mut part = Part::default();
        match ty {
            Type::Signal => part.shown.found = Runs::of(scope.counts()),
            Type::RollingWindow { value, .. } => {
                let inner = self.part(scope, value, alone);
                part.shown.found = Runs::of(scope.counts());
                part.shown.lost = inner.shown.lost;
                part.shown.bounds = inner.shown.bounds;
            }
            Type::Parameter { .. } if alone && scope.is_pack(ty) => {
                part.each = Runs::of(scope.counts());
            }
            Type::Parameter { at, .. } => {
                let generics = &scope.shape.read.generics;
                if let Some(slot) = generics.iter().position(|generic| generic.at == *at) {
                    part.shown.places.add(scope.taken(slot));
                }
            }
            Type::PackMember { pack, key, .. } => {
                return self.pack_member(scope, *pack, &key.value);
            }
            Type::Tuple(elements) => {
                for element in elements {
                    let shown = self.argument(scope, element, alone);
                    part.add(&shown.everywhere(scope));
                }
            }
            // TYPE-12: an `atomic` that a declaration writes leaves the struct
            // ordinary, so only what its payload shows counts.
            Type::Atomic(inner)
            | Type::List { element: inner, .. }
            | Type::Set(inner)
            | Type::Keyed(inner, _)
            | Type::Nullable(inner) => {
                return self.part(scope, inner, alone);
            }
            Type::Dict {
                key: one,
                value: other,
            }
            | Type::Result {
                value: one,
                error: other,
            } => {
                part = self.part(scope, one, alone);
                part.add(&self.part(scope, other, alone));
            }
            Type::Named {
                module,
                declaration,
                arguments,
                kind: NamedKind::Struct,
                ..
            } => return self.applied(scope, (*module, *declaration), arguments, alone),
            // A `delta` is ordinary whatever its argument is, but the
            // argument is still a type or none, so any key upper bound stays
            // with it (GEN-17a).
            Type::Delta(inner)
            | Type::Endpoint(inner)
            | Type::StripNull(inner)
            | Type::Trace { cell: inner, .. } => {
                let inner = self.part(scope, inner, alone);
                part.shown.lost = inner.shown.lost;
                part.shown.bounds = inner.shown.bounds;
            }
            // The rest hold no type or are the type of no value.
            _ => {}
        }
        part
    }

    /// What a pack indexing `pack[key]` written in the struct of `scope` shows
    /// and requires of its key (GEN-10d, GEN-17a, TYPE-12). In a flat
    /// application, the first pack takes whatever arguments the other
    /// parameters leave, and every later pack holds one argument.
    fn pack_member(&mut self, scope: &Scope<'_>, pack: Location, key: &ConstantValue) -> Part {
        let mut part = Part::default();
        let Some(slot) = scope.shape.read.generics.iter().position(|generic| {
            generic.at == pack && matches!(generic.kind, GenericKind::Pack { .. })
        }) else {
            return part;
        };
        if !scope.is_first_pack(pack) {
            return self.later_pack_member(scope, slot, key);
        }
        let fixed = scope.fixed();
        let index = match *key {
            ConstantValue::Int(index) => index,
            ConstantValue::Parameter { at, .. } => match self.key_trial(at) {
                Some((_, KeyTrial::Index(index))) => index,
                trial => {
                    // GEN-17a: an index counts from one end, so those past a
                    // tried offset leave out the types up to it at that end.
                    // The member is as far from it as the index, with the
                    // parameters beyond the pack, and the offset is below the
                    // pack's length even inside a `delta`.
                    let pack = scope.reach();
                    let selected = |key, side, before: u64| {
                        let less = Even {
                            fixed: -i128::from(before),
                            times: 0,
                        };
                        Some(Selected { key, side, less })
                    };
                    let (front, back, at) = match trial {
                        Some((key, KeyTrial::Front(offset))) => {
                            (offset, 0, selected(key, Side::Front, pack.front))
                        }
                        Some((key, KeyTrial::Back(offset))) => {
                            (0, offset, selected(key, Side::Back, pack.back))
                        }
                        _ => (0, 0, None),
                    };
                    let reach = Reach {
                        front: pack.front.saturating_add(front),
                        back: pack.back.saturating_add(back),
                        at,
                    };
                    let last = fixed.saturating_add(front.max(back));
                    part.shown.lost = Runs::of((fixed, last));
                    let counts = Runs::of((last.saturating_add(1), END));
                    if let Some((key, KeyTrial::Front(_) | KeyTrial::Back(_))) = trial {
                        part.shown.bounds.push(KeyBound {
                            counts: counts.clone(),
                            tie: Tie {
                                key,
                                least: false,
                                bound: Even {
                                    fixed: -i128::from(fixed) - 1,
                                    times: 1,
                                },
                            },
                        });
                    }
                    part.shown.selections.push(Selection {
                        counts: counts.clone(),
                        choices: vec![Choice {
                            counts,
                            places: Places::default(),
                            member: Some(reach),
                            ties: Vec::new(),
                        }],
                    });
                    return part;
                }
            },
            _ => return part,
        };
        let own = scope.taken(slot);
        let (area, offset) = if let Ok(index) = u64::try_from(index) {
            let front = own.front.0.saturating_add(index);
            (
                Area {
                    front: (front, front),
                    ..own
                },
                index,
            )
        } else {
            let from_end = index.unsigned_abs() - 1;
            let back = own.back.0.saturating_add(from_end);
            (
                Area {
                    back: (back, back),
                    ..own
                },
                from_end,
            )
        };
        part.shown.places.add(area);
        part.shown.lost = Runs::of((fixed, fixed.saturating_add(offset)));
        part
    }

    /// What `Ps[key]` shows for a pack after the first, which holds one
    /// argument in a flat application (GEN-10d, GEN-17a). Only indices `0` and
    /// `-1` are in bounds, and either selects that argument.
    fn later_pack_member(&mut self, scope: &Scope<'_>, slot: usize, key: &ConstantValue) -> Part {
        let mut part = Part::default();
        let own = scope.taken(slot);
        let counts = Runs::of(scope.counts());
        let index = match *key {
            ConstantValue::Int(index) => index,
            ConstantValue::Parameter { at, .. } => match self.key_trial(at) {
                Some((_, KeyTrial::Index(index))) => index,
                Some((_, KeyTrial::Front(offset) | KeyTrial::Back(offset))) if offset > 0 => {
                    part.shown.lost = counts;
                    return part;
                }
                Some((key_id, KeyTrial::Front(0) | KeyTrial::Back(0))) => {
                    let tie = Tie {
                        key: key_id,
                        least: false,
                        bound: Even { fixed: 0, times: 0 },
                    };
                    part.shown.bounds.push(KeyBound {
                        counts: counts.clone(),
                        tie,
                    });
                    let mut places = Places::default();
                    places.add(own);
                    part.shown.selections.push(Selection {
                        counts: counts.clone(),
                        choices: vec![Choice {
                            counts,
                            places,
                            member: None,
                            ties: vec![tie],
                        }],
                    });
                    return part;
                }
                _ => {
                    // Any valid key (0 or -1) selects this single argument.
                    part.shown.places.add(own);
                    return part;
                }
            },
            _ => return part,
        };
        if index == 0 || index == -1 {
            part.shown.places.add(own);
        } else {
            part.shown.lost = counts;
        }
        part
    }
    /// `ty` as an element of a tuple or an argument of a struct.
    fn argument(&mut self, scope: &Scope<'_>, ty: &Type, alone: bool) -> Given {
        let one = match ty {
            Type::Expansion { pack, pattern } if scope.is_first_pack(*pack) => {
                self.part(scope, pattern, true)
            }
            // GEN-10d: a later pack holds one argument in a flat application,
            // so its expansion produces one type rather than spreading the first pack.
            Type::Expansion { pattern, .. } => {
                return Given {
                    spread: false,
                    part: self.part(scope, pattern, false),
                };
            }
            _ if !alone && scope.is_pack(ty) => Part {
                each: Runs::of(scope.counts()),
                ..Part::default()
            },
            _ => {
                return Given {
                    spread: false,
                    part: self.part(scope, ty, alone),
                };
            }
        };
        // With no type in the pack the pattern is not written at all.
        let some = (scope.fixed().saturating_add(1), END);
        Given {
            spread: true,
            part: one.within(some),
        }
    }

    /// What an application of the struct `id` to `arguments` shows.
    fn applied(&mut self, scope: &Scope<'_>, id: Id, arguments: &[Argument], alone: bool) -> Part {
        let mut part = Part::default();
        let Some(read) = structure(self.program, id) else {
            return part;
        };
        let shape = Shape::of(read);
        let given: Vec<Given> = arguments
            .iter()
            .map(|argument| match argument {
                Argument::Type(ty) => self.argument(scope, ty, alone),
                Argument::Constant(_) | Argument::NoResult => Given::default(),
            })
            .collect();
        for given in &given {
            for run in given.part.shown.lost.iter() {
                part.shown.lost.add(run);
            }
            for bound in &given.part.shown.bounds {
                part.shown.bound(bound);
            }
        }
        let spread: Vec<bool> = given.iter().map(|given| given.spread).collect();
        let (whole, sides) = Span::around(&spread);
        let mut unfit = Runs::of(scope.counts());
        let constants = shape.constants(arguments, &spread);
        if let Some(constants) = &constants {
            let mut spans = vec![(whole, shape.arity())];
            for &(at, slot) in constants {
                spans.push((sides[at].0, shape.takes(0..slot)));
                spans.push((sides[at].1, shape.takes(slot + 1..read.generics.len())));
            }
            if let Some(fits) = scope.fitting(&spans) {
                unfit.remove(fits);
            }
        }
        for run in unfit.iter() {
            part.shown.lost.add(run);
        }
        let Some(entry) =
            constants.and_then(|constants| self.entry(id, shape.given(&constants, arguments)))
        else {
            return part;
        };
        // Nested reads end one after another, so a spent allowance stops the
        // ones still open here.
        if self.left == 0 {
            return part;
        }
        if !self.entries[entry].readers.contains(&scope.reader) {
            self.entries[entry].readers.push(scope.reader);
        }
        let shown = Rc::clone(&self.entries[entry].shown);
        for run in scope.fitted_runs(whole, &shown.found).iter() {
            part.shown.found.add(run);
        }
        for run in scope.fitted_runs(whole, &shown.lost).iter() {
            part.shown.lost.add(run);
        }
        for bound in &shown.bounds {
            if let Some(tie) = scope.outer_tie(whole, &bound.tie) {
                part.shown.bound(&KeyBound {
                    counts: scope.fitted_runs(whole, &bound.counts),
                    tie,
                });
            }
        }
        if !shown.selections.is_empty() {
            applied_selections(scope, &shown.selections, &given, (whole, &sides), &mut part);
        }
        for (given, &sides) in given.iter().zip(&sides) {
            if given.shows_nothing() {
                continue;
            }
            for area in shown.places.iter() {
                part.add(&project_given(scope, given, sides, area));
            }
        }
        part
    }
}

/// Projects an argument `given` at `sides` into `area` of an applied struct.
fn project_given(
    scope: &Scope<'_>,
    given: &Given,
    (front, back): (Span, Span),
    area: Area,
) -> Part {
    if given.spread {
        given.where_seen(scope, (front, back), area)
    } else {
        scope
            .fitting(&[(front, area.front), (back, area.back)])
            .map_or_else(Part::default, |run| given.part.within(run))
    }
}

/// Translates each symbolic-key `selection` of an applied struct into `part`
/// in terms of the outer `scope` and its `given` arguments.
fn applied_selections(
    scope: &Scope<'_>,
    selections: &[Selection],
    given: &[Given],
    (whole, sides): (Span, &[(Span, Span)]),
    part: &mut Part,
) {
    // The arguments that a key can select in a part of the pack, each with
    // the numbers with which it does, where its own types of the pack then
    // are, and what the key then is.
    let members = |reach: Reach| -> Vec<(Run, &Part, Reach, Vec<Tie>)> {
        given
            .iter()
            .zip(sides)
            .filter_map(|(given, &(front, back))| {
                let run = scope.fitting(&[
                    (
                        front.with(given.spread),
                        (reach.front.saturating_add(1), END),
                    ),
                    (back.with(given.spread), (reach.back.saturating_add(1), END)),
                ])?;
                let mut own = if given.spread {
                    Given::reached(scope, (front, back), reach)?
                } else {
                    scope.reach()
                };
                let tied = reach.at.and_then(|at| {
                    let beside = match at.side {
                        Side::Front => front,
                        Side::Back => back,
                    };
                    scope.selected(at, whole, beside, given.spread)
                });
                let mut ties = Vec::new();
                if let Some((ends, at)) = tied {
                    ties.extend(ends);
                    own.at = at;
                }
                Some((run, &given.part, own, ties))
            })
            .collect()
    };
    let empty = Part::default();
    for selection in selections {
        let mut asked = Selection {
            counts: scope.fitted_runs(whole, &selection.counts),
            choices: Vec::new(),
        };
        for choice in &selection.choices {
            // What one choice shows has to be ordinary together.
            let mut shared = Part::default();
            for area in choice.places.iter() {
                for (given, &sides) in given.iter().zip(sides) {
                    shared.add(&project_given(scope, given, sides, area));
                }
            }
            let members = match choice.member {
                Some(reach) => members(reach),
                None => vec![(ALL, &empty, scope.reach(), Vec::new())],
            };
            let shared_ties: Vec<Tie> = choice
                .ties
                .iter()
                .filter_map(|inner| scope.outer_tie(whole, inner))
                .collect();
            let counts = scope.fitted_runs(whole, &choice.counts);
            for (run, member, own, own_ties) in counts
                .iter()
                .flat_map(|counts| members.iter().map(move |one| (counts, one)))
                .filter_map(|(counts, (run, member, own, ties))| {
                    Some((common(counts, *run)?, member, *own, ties))
                })
            {
                let mut all = shared.within(run);
                all.add(&member.within(run));
                let mut ties = shared_ties.clone();
                tie(&mut ties, own_ties);
                asked.offer(run, &all, own, &ties);
            }
        }
        // An ordinary nested choice must show an outer argument when every
        // eligible one either shows one or is no ordinary type.
        let nonempty = (scope.fixed().saturating_add(1), END);
        part.shown.select(&asked.within(nonempty));
    }
}

/// An element of a tuple or an argument of a struct, and what it shows. In
/// an expansion's, [`Part::each`] is the type of the pack that the pattern
/// is written for.
#[derive(Default)]
struct Given {
    spread: bool,
    part: Part,
}

impl Given {
    /// True where showing the argument shows nothing.
    fn shows_nothing(&self) -> bool {
        let part = &self.part;
        part.shown.places.is_empty()
            && part.shown.found.iter().next().is_none()
            && part.shown.selections.is_empty()
            && part.each.iter().next().is_none()
    }

    /// What it shows where each type it is written for is seen, as those of
    /// a tuple are.
    fn everywhere(self, scope: &Scope<'_>) -> Part {
        if !self.spread {
            return self.part;
        }
        let every = Area {
            front: ALL,
            back: ALL,
        };
        self.where_seen(scope, Default::default(), every)
    }

    /// The least part of the struct's pack that holds each type an expansion
    /// has in `reach` of the list it stands in. `None` where it has none.
    fn reached(scope: &Scope<'_>, sides: (Span, Span), reach: Reach) -> Option<Reach> {
        let area = Area {
            front: (reach.front, END),
            back: (reach.back, END),
        };
        let seen = Self::seen(scope, sides, area).into_iter();
        seen.map(|area| Reach {
            front: area.front.0,
            back: area.back.0,
            at: None,
        })
        .reduce(Reach::or)
    }

    /// The places of the struct's pack whose types an expansion puts in
    /// `area` of the list it stands in, with `front` and `back` beside it in
    /// that list.
    fn seen(scope: &Scope<'_>, (front, back): (Span, Span), area: Area) -> Vec<Area> {
        let Some((slot, _)) = scope.shape.pack else {
            return Vec::new();
        };
        let own = scope.taken(slot);
        let fixed = i128::from(scope.fixed());
        // The type at a place of the struct's own list is as far into each
        // expansion of the pack as it is into the pack.
        let side = |span: Span, before: u64| {
            i128::from(span.single) + i128::from(span.spread) * (1 - fixed) - i128::from(before)
        };
        let lines = [
            Line {
                fixed: side(front, own.front.0),
                front: front.spread + 1,
                back: front.spread,
                run: area.front,
            },
            Line {
                fixed: side(back, own.back.0),
                front: back.spread,
                back: back.spread + 1,
                run: area.back,
            },
        ];
        solved(own, &lines)
    }

    /// What an expansion shows where the places in `area` of the list it
    /// stands in are seen, with what is beside it in that list as `sides`.
    fn where_seen(&self, scope: &Scope<'_>, sides: (Span, Span), area: Area) -> Part {
        let mut part = Part::default();
        let rest = Part {
            each: Runs::default(),
            ..self.part.clone()
        };
        for seen in Self::seen(scope, sides, area) {
            for run in self.part.each.iter() {
                for area in solved(seen, &[Line::count(run)]) {
                    part.shown.places.add(area);
                }
            }
            // What is not of the one type is shown once a type is seen.
            part.add(&rest.within(seen.counts()));
        }
        part
    }
}
