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
//! up to a limit.

use std::borrow::Cow;
use std::collections::HashMap;
use std::rc::Rc;

use hgl_diagnostics::Location;

use super::places::{ALL, Area, END, Line, Places, Run, Runs, solved};
use super::{Id, KeyTrial, RED_ZONE, STACK_GROWTH, Shape, may_be_own_atomic, structure};
use crate::instance_set::bounded_instance_key;
use crate::program::Program;
use crate::substitution::{Specialization, substitute_within};
use crate::types::{Argument, ConstantValue, NamedKind, Type};

/// What a type written in a struct is, by the number and the places of the
/// struct's arguments.
#[derive(Clone, Default)]
pub(super) struct Shown {
    /// The numbers of arguments with which a window, a `signal`, or an
    /// atomic passed through a keyed field makes the type nonordinary.
    pub(super) found: Runs,
    /// Those with which it is no type: an application in it does not fit
    /// (GEN-10c), or a pack has no member with a key it asks for (GEN-17).
    pub(super) lost: Runs,
    /// The places whose argument it shows outside any `delta`.
    pub(super) places: Places,
    /// Places reached by a concrete trial of a symbolic key.
    keyed: Places,
    /// The numbers with which a symbolic key selects one member of the pack
    /// outside any `delta` (GEN-17, TYPE-12).
    pub(super) selected: Runs,
    /// The places beside the pack whose argument such a key can select, where
    /// a field puts it before or behind the pack that it forwards: the `H` of
    /// `Pick<k, H, ...Us>`. An ordinary type at one is enough for the key.
    pub(super) beside: Places,
}

/// [`Shown`], of a type that may stand in the pattern of an expansion.
#[derive(Clone, Default)]
struct Part {
    shown: Shown,
    /// The numbers of arguments with which it shows the one type that the
    /// pack's lone name is in a pattern (GEN-30).
    each: Runs,
    /// Counts with a remaining atomic wrapper written in this argument.
    atomic: Runs,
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
        for run in other.selected.iter() {
            new |= self.selected.add(run);
        }
        for area in other.keyed.iter() {
            new |= self.keyed.add(area);
        }
        for area in other.beside.iter() {
            new |= self.beside.add(area);
        }
        for area in other.places.iter() {
            new |= self.places.add(area);
        }
        new
    }
}

impl Part {
    /// Adds what `other` shows.
    fn add(&mut self, other: &Part) {
        self.shown.add(&other.shown);
        for run in other.atomic.iter() {
            self.atomic.add(run);
        }
        for run in other.each.iter() {
            self.each.add(run);
        }
    }

    /// What it shows where the number of arguments is in `run`.
    fn within(&self, run: Run) -> Part {
        if run == ALL {
            return self.clone();
        }
        let restrict = |places: &Places| {
            let mut restricted = Places::default();
            for area in places.iter() {
                for left in solved(area, &[Line::count(run)]) {
                    restricted.add(left);
                }
            }
            restricted
        };
        Part {
            shown: Shown {
                found: self.shown.found.within(run),
                lost: self.shown.lost.within(run),
                places: restrict(&self.shown.places),
                keyed: restrict(&self.shown.keyed),
                selected: self.shown.selected.within(run),
                beside: restrict(&self.shown.beside),
            },
            each: self.each.within(run),
            atomic: self.atomic.within(run),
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

    /// True where `ty` spreads the struct's pack by its bare name, `...Us`.
    /// Its lone name in a pattern is written the same (GEN-30).
    fn is_pack(&self, ty: &Type) -> bool {
        matches!((ty, self.shape.pack), (Type::Parameter { at, .. }, Some((pack, _)))
            if self.shape.read.generics[pack].at == *at)
    }

    /// The numbers of the struct's arguments that make each span as long as
    /// the run beside it.
    fn fitting(&self, spans: &[(Span, Run)]) -> Option<Run> {
        let lines: Vec<Line> = spans
            .iter()
            .map(|(span, run)| Line {
                // The pack holds what the other parameters leave.
                fixed: i128::from(span.single) - i128::from(span.spread) * i128::from(self.fixed()),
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

    /// The trial shared by all positional uses of the value parameter.
    pub(super) fn key_trial(&mut self, at: Location) -> Option<KeyTrial> {
        let trial = self
            .trials
            .iter()
            .find(|(key, _)| *key == at)
            .map(|(_, trial)| *trial);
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
    /// `None` for constants too long to tell apart.
    fn entry(&mut self, id: Id, given: Vec<Argument>) -> Option<usize> {
        let key = bounded_instance_key(id, &given, &[], &[])?;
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
        self.left = self.left.saturating_sub(all.places.len());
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
                part.shown.found = Runs::of(scope.counts());
                part.shown.lost = self.part(scope, value, alone).shown.lost;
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
                let Some((slot, _)) = scope.shape.pack else {
                    return part;
                };
                if scope.shape.read.generics[slot].at == *pack {
                    let fixed = scope.fixed();
                    let index = match key.value {
                        ConstantValue::Int(index) => index,
                        ConstantValue::Parameter { at, .. } => match self.key_trial(at) {
                            Some(KeyTrial::Index(index)) => index,
                            trial => {
                                let offset = match trial {
                                    Some(KeyTrial::Outside(offset)) => offset as u64,
                                    _ => 0,
                                };
                                let last = fixed.saturating_add(offset);
                                part.shown.lost = Runs::of((fixed, last));
                                part.shown.selected = Runs::of((last.saturating_add(1), END));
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
                    if matches!(key.value, ConstantValue::Parameter { .. }) {
                        part.shown.keyed.add(area);
                    }
                    part.shown.lost = Runs::of((fixed, fixed.saturating_add(offset)));
                }
            }
            Type::Tuple(elements) => {
                for element in elements {
                    let shown = self.argument(scope, element, alone);
                    part.add(&shown.everywhere(scope));
                }
            }
            Type::Atomic(inner) => {
                part = self.part(scope, inner, alone);
                if !may_be_own_atomic(inner) {
                    part.atomic = Runs::of(scope.counts());
                }
            }
            Type::List { element: inner, .. }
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
            // argument is still a type or none.
            Type::Delta(inner)
            | Type::Endpoint(inner)
            | Type::StripNull(inner)
            | Type::Trace { cell: inner, .. } => {
                part.shown.lost = self.part(scope, inner, alone).shown.lost;
            }
            // The rest hold no type or are the type of no value.
            _ => {}
        }
        part
    }

    /// `ty` as an element of a tuple or an argument of a struct.
    fn argument(&mut self, scope: &Scope<'_>, ty: &Type, alone: bool) -> Given {
        let one = match ty {
            Type::Expansion { pattern, .. } => self.part(scope, pattern, true),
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
        for run in given.iter().flat_map(|given| given.part.shown.lost.iter()) {
            part.shown.lost.add(run);
        }
        let spread: Vec<bool> = given.iter().map(|given| given.spread).collect();
        let sum = |spread: &[bool]| {
            spread
                .iter()
                .fold(Span::default(), |sum, &one| sum.with(one))
        };
        let whole = sum(&spread);
        // What is in front of each argument, and what is behind it.
        let (mut front, mut sides) = (Span::default(), Vec::with_capacity(spread.len()));
        for &one in &spread {
            let next = front.with(one);
            let back = Span {
                single: whole.single - next.single,
                spread: whole.spread - next.spread,
            };
            sides.push((front, back));
            front = next;
        }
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
        for run in shown.found.iter() {
            if let Some(run) = scope.fitting(&[(whole, run)]) {
                part.shown.found.add(run);
            }
        }
        for run in shown.lost.iter() {
            if let Some(run) = scope.fitting(&[(whole, run)]) {
                part.shown.lost.add(run);
            }
        }
        if let Some((slot, _)) = shape.pack
            && shown.selected.iter().next().is_some()
        {
            let mut selected = Runs::default();
            for run in shown.selected.iter() {
                if let Some(run) = scope.fitting(&[(whole, run)]) {
                    selected.add(run);
                }
            }
            let behind = read.generics.len() - slot - 1;
            let pack = Area {
                front: (slot as u64, END),
                back: (behind as u64, END),
            };
            let choices: Vec<Area> = std::iter::once(pack).chain(shown.beside.iter()).collect();
            let mut beside = Places::default();
            for (given, &(front, back)) in given.iter().zip(&sides) {
                for run in choices.iter().filter_map(|&area| {
                    scope.fitting(&[
                        (front, (0, area.front.1)),
                        (
                            front.with(given.spread),
                            (area.front.0.saturating_add(1), END),
                        ),
                        (back, (0, area.back.1)),
                        (
                            back.with(given.spread),
                            (area.back.0.saturating_add(1), END),
                        ),
                    ])
                }) {
                    // An argument that is ordinary whatever the outer ones
                    // are is the member. One that shows an outer argument is
                    // it where that one is ordinary, and one that is none
                    // itself never is.
                    let mut ordinary = Runs::of(run);
                    let part = &given.part;
                    for none in (part.each.iter())
                        .chain(part.atomic.iter())
                        .chain(part.shown.found.iter())
                        .chain(part.shown.places.iter().map(Area::counts))
                    {
                        ordinary.remove(none);
                    }
                    for run in ordinary.iter() {
                        selected.remove(run);
                    }
                    for area in part.shown.places.iter() {
                        beside.add(area);
                    }
                }
            }
            // An ordinary nested choice must show an outer argument when
            // every eligible one either shows one or is no ordinary type.
            let nonempty = (scope.fixed().saturating_add(1), END);
            for run in selected.within(nonempty).iter() {
                part.shown.selected.add(run);
            }
            if part.shown.selected.iter().next().is_some() {
                part.shown.beside = beside;
            }
        }
        for (given, &(front, back)) in given.iter().zip(&sides) {
            if given.shows_nothing() {
                continue;
            }
            let projection = |area: Area| {
                if given.spread {
                    given.where_seen(scope, (front, back), area)
                } else {
                    scope
                        .fitting(&[(front, area.front), (back, area.back)])
                        .map_or_else(Part::default, |run| given.part.within(run))
                }
            };
            for area in shown.places.iter() {
                // Keep atomics exposed by ordinary fields available to a
                // surrounding keyed projection.
                part.add(&projection(area));
            }
            for area in shown.keyed.iter() {
                let projected = projection(area);
                // TYPE-12: this atomic is passed to the nested field through
                // its parameter. A declaration's own atomic remains ordinary.
                for run in projected.atomic.iter() {
                    part.shown.found.add(run);
                }
                for area in projected.shown.places.iter() {
                    part.shown.keyed.add(area);
                }
            }
        }
        part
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
            && part.shown.selected.iter().next().is_none()
            && part.each.iter().next().is_none()
            && part.atomic.iter().next().is_none()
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

    /// What an expansion shows where the places in `area` of the list it
    /// stands in are seen, with `front` and `back` beside it in that list.
    fn where_seen(&self, scope: &Scope<'_>, (front, back): (Span, Span), area: Area) -> Part {
        let mut part = Part::default();
        let Some((slot, _)) = scope.shape.pack else {
            return part;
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
        let rest = Part {
            each: Runs::default(),
            ..self.part.clone()
        };
        for seen in solved(own, &lines) {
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
