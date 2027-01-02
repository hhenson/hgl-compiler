//! Which types are ordinary value types (TYPE-12): "written with no
//! `rolling_window`, `atomic`, or `signal` at any depth", the argument of
//! a `delta` aside, and a struct by its fields.
//!
//! ```text
//! checked types --[never]--> channels: a `T?` that is a value, or one that
//!                            marks what may be left out (TYPE-14), and a
//!                            `rolling_window` or `signal` guaranteed outside
//!                            any `delta` (SVC-41)
//! ```
//!
//! A type may name type packs whose lengths are not known. It is none
//! "whatever its generic arguments" (SVC-41) where it is none for each
//! length that the packs may have. A pack has one length wherever the type
//! names it (GEN-10d), so all that the type says of the lengths is one set
//! of conditions, a [`Goal`]: the bounds of each pack (GEN-10c), every
//! application given as many arguments as it takes, and nothing that is no
//! ordinary value type shown. `read::lengths` then tells whether some
//! lengths meet it, as it does for the lists of arguments the reader checks.
//!
//! `fields` reads what a struct shows of its arguments, `places` holds where
//! in a list they stand, and `offsets` what a key that is not known has to be
//! to select them. This asks the program for the fields of a
//! struct, so it stands after the structs have been read against one
//! another.

mod fields;
mod offsets;
mod places;

use hgl_diagnostics::Location;

use self::fields::{Fields, Reach};
use self::offsets::{Bound, Even, Row, Selected, Side, Tie, some_offsets_fit};
use self::places::{ALL, Area, END, Run};
use crate::pack_types::type_pack_bounds;
use crate::program::Program;
use crate::read::lengths::{Range, Stretch, Tries, Undecided, some_lengths_fit};
use crate::types::{Argument, ConstantValue, Detail, GenericKind, NamedKind, StructType, Type};

/// How much stack is left when the search asks for more.
const RED_ZONE: usize = 128 * 1024;
/// How much it asks for.
const STACK_GROWTH: usize = 4 * 1024 * 1024;

/// A struct's declaration: its module and its place there.
type Id = (usize, usize);

/// True where no lengths of the type packs make each type what is asked of
/// it: one choice of lengths has to meet all of `asked` (SVC-41, GEN-10d).
/// The lengths are those with which the types `beside` them are types too.
///
/// False where only a generic argument says, and where there is too much to
/// look at (GEN-13).
pub(crate) fn never(program: &Program, asked: &[(&Type, Ask<'_>)], beside: &[&Type]) -> bool {
    // Where the types beside the channel or inside a struct leave no
    // lengths, judge the channel by what its types write themselves.
    [(true, beside), (false, &[])]
        .into_iter()
        .any(|(strict, beside)| {
            let mut budget = KEY_TRIAL_LIMIT;
            let evidence = try_keys(program, asked, beside, strict, &mut Vec::new(), &mut budget);
            evidence == Evidence::Rejected
        })
}

/// What a walk takes a positional i64 key to be. An index counts from the
/// front of its pack or, below zero, from the back (GEN-17a), and the untried
/// ones are told apart by that end: what is beyond an offset from one end
/// leaves out the types up to it there, and none at the other.
#[derive(Clone, Copy)]
enum KeyTrial {
    /// This index.
    Index(i64),
    /// Any index from the front with at least so many types before its own.
    Front(u64),
    /// Any index from the back with at least so many types behind its own.
    Back(u64),
}

/// Total walks across the branches of one declaration proof (GEN-13).
const KEY_TRIAL_LIMIT: usize = 128;

#[derive(PartialEq, Eq)]
enum Evidence {
    Impossible,
    Rejected,
    Possible,
}

/// Explore shared key choices under a GEN-13 work limit. Every use of a
/// parameter gets the same trial, including field uses after substitution.
fn try_keys(
    program: &Program,
    asked: &[(&Type, Ask<'_>)],
    beside: &[&Type],
    strict: bool,
    trials: &mut Vec<(Location, KeyTrial)>,
    budget: &mut usize,
) -> Evidence {
    if *budget == 0 {
        return Evidence::Possible;
    }
    *budget -= 1;
    let mut walk = Walk {
        program,
        fields: Fields::new(program, trials),
        packs: Vec::new(),
        expanding: Vec::new(),
        strict,
    };
    let goals = Goal::all(asked.iter().map(|&(ty, ask)| walk.goal(ty, ask)).collect());
    if trials.is_empty() && goals.is_met() && walk.fields.next_key().is_none() {
        return Evidence::Possible;
    }
    let types = asked.iter().map(|(ty, _)| ty).chain(beside);
    let fit = Goal::all(types.map(|ty| walk.goal(ty, Ask::Fit)).collect());
    match walk.met(&[&fit]) {
        Ok(false) => return Evidence::Impossible,
        Err(_) => return Evidence::Possible,
        Ok(true) => {}
    }
    if walk.met(&[&fit, &goals]) == Ok(false) {
        return Evidence::Rejected;
    }
    let Some(key) = walk.fields.next_key() else {
        return Evidence::Possible;
    };
    // Each trial needs fresh field summaries for its key choices.
    drop(walk);
    if !asked.iter().any(|(_, ask)| matches!(ask, Ask::Ordinary)) {
        return Evidence::Possible;
    }

    let mut rejected = false;
    for from_front in [true, false] {
        // GEN-17a: the untried indices of this end are ruled out together, by
        // the pack lengths they need, the types they leave out and the one
        // place that each use of the key then selects (`offsets`). That is
        // asked at doubling offsets, and past an index that no length has, so
        // that most of the budget goes to the indices.
        let mut next = 0;
        let mut ruled_out = false;
        for offset in 0..KEY_TRIAL_LIMIT as u64 {
            let (beyond, index) = if from_front {
                (KeyTrial::Front(offset), offset as i64)
            } else {
                (KeyTrial::Back(offset), -1 - offset as i64)
            };
            if offset == next {
                next = (2 * offset).max(1);
                trials.push((key, beyond));
                let evidence = try_keys(program, asked, beside, strict, trials, budget);
                trials.pop();
                ruled_out |= evidence == Evidence::Rejected;
                // Establish a fitting key before reporting a channel fault.
                if evidence == Evidence::Impossible || (ruled_out && rejected) {
                    break;
                }
            }
            trials.push((key, KeyTrial::Index(index)));
            let evidence = try_keys(program, asked, beside, strict, trials, budget);
            trials.pop();
            match evidence {
                Evidence::Possible => return Evidence::Possible,
                Evidence::Rejected => {
                    rejected = true;
                    if ruled_out {
                        break;
                    }
                }
                Evidence::Impossible => next = offset + 1,
            }
        }
    }
    if *budget == 0 {
        return Evidence::Possible;
    }
    if rejected {
        Evidence::Rejected
    } else {
        Evidence::Impossible
    }
}

/// What is asked of a type for some lengths of its packs.
#[derive(Clone, Copy)]
pub(crate) enum Ask<'a> {
    /// That it is a type: that each application in it fits.
    Fit,
    /// That it is an ordinary value type (TYPE-12).
    Ordinary,
    /// That no part of it outside a `delta` satisfies this.
    Without(&'a dyn Fn(&Type) -> bool),
}

/// A condition on the lengths of the packs.
#[derive(Clone, PartialEq)]
enum Goal {
    /// So many arguments in a stretch of a list.
    Fits(Stretch),
    /// A bound on the offset of an untried key, by the lengths (GEN-17a).
    Tied(Bound),
    /// Each of these. With none it is met whatever the lengths.
    All(Vec<Goal>),
    /// One of these. With none it is not met whatever the lengths.
    Any(Vec<Goal>),
}

impl Goal {
    const MET: Goal = Goal::All(Vec::new());
    const UNMET: Goal = Goal::Any(Vec::new());

    fn is_met(&self) -> bool {
        matches!(self, Goal::All(goals) if goals.is_empty())
    }

    fn is_unmet(&self) -> bool {
        matches!(self, Goal::Any(goals) if goals.is_empty())
    }

    fn all(mut goals: Vec<Goal>) -> Goal {
        if goals.iter().any(Goal::is_unmet) {
            return Goal::UNMET;
        }
        goals.retain(|goal| !goal.is_met());
        match goals.len() {
            1 => goals.remove(0),
            _ => Goal::All(goals),
        }
    }

    fn any(mut goals: Vec<Goal>) -> Goal {
        if goals.iter().any(Goal::is_met) {
            return Goal::MET;
        }
        goals.retain(|goal| !goal.is_unmet());
        match goals.len() {
            1 => goals.remove(0),
            _ => Goal::Any(goals),
        }
    }
}

/// A struct's parameters, as a list of arguments is given to them.
struct Shape<'a> {
    read: &'a StructType,
    /// Where its type pack is, and how many types that takes (GEN-10c).
    pack: Option<(usize, Run)>,
}

impl<'a> Shape<'a> {
    fn of(read: &'a StructType) -> Self {
        let mut generics = read.generics.iter().enumerate();
        let pack = generics.find_map(|(slot, generic)| match generic.kind {
            GenericKind::Pack { minimum, maximum } => Some((slot, (minimum, end(maximum)))),
            _ => None,
        });
        Self { read, pack }
    }

    /// How many arguments the parameters in `slots` take: one each, and the
    /// pack among them what it holds.
    fn takes(&self, slots: std::ops::Range<usize>) -> Run {
        let count = slots.len() as u64;
        match self.pack {
            Some((pack, (least, most))) if slots.contains(&pack) => (
                least.saturating_add(count - 1),
                most.saturating_add(count - 1),
            ),
            _ => (count, count),
        }
    }

    /// How many arguments an application has.
    fn arity(&self) -> Run {
        self.takes(0..self.read.generics.len())
    }

    /// The place of each constant among `arguments`, of which `spread` says
    /// which are expansions, with the value parameter that takes it (GEN-14).
    /// A pack holds types, so every constant goes to a value parameter and
    /// every value parameter has one, in order. `None` where they are not as
    /// many, which no lengths mend.
    fn constants(&self, arguments: &[Argument], spread: &[bool]) -> Option<Vec<(usize, usize)>> {
        let constants: Vec<usize> = (0..arguments.len())
            .filter(|&at| matches!(arguments[at], Argument::Constant(_)))
            .collect();
        if !spread.contains(&true) {
            // The number of arguments alone says which parameter takes each.
            let taker = |at: usize| {
                (0..self.read.generics.len())
                    .find(|&slot| self.read.taken(slot, arguments.len()).contains(&at))
            };
            let given = constants.into_iter();
            return Some(given.filter_map(|at| Some((at, taker(at)?))).collect());
        }
        let values: Vec<usize> = (0..self.read.generics.len())
            .filter(|&slot| matches!(self.read.generics[slot].kind, GenericKind::Value(_)))
            .collect();
        (constants.len() == values.len()).then(|| constants.into_iter().zip(values).collect())
    }

    /// An argument for each parameter: the constants that the value
    /// parameters take, by [`Self::constants`], and nothing for the rest.
    fn given(&self, constants: &[(usize, usize)], arguments: &[Argument]) -> Vec<Argument> {
        let mut given = vec![Argument::NoResult; self.read.generics.len()];
        for &(at, slot) in constants {
            given[slot] = arguments[at].clone();
        }
        given
    }
}

/// The most as the second of a [`Run`].
fn end(most: Option<u64>) -> u64 {
    most.unwrap_or(END)
}

/// A pack that the type names, and the lengths it may have.
struct Pack {
    at: Location,
    /// `None` where the parameter is no pack.
    lengths: Option<Run>,
}

/// How many arguments a part of a list is.
#[derive(Clone, Default)]
struct Sum {
    /// Those that are no expansion.
    single: u64,
    /// How often each pack is spread, by its place in [`Walk::packs`]; one
    /// past the end is spread not at all.
    times: Vec<u64>,
}

impl Sum {
    /// This part with one argument more, an expansion of `pack` or a single.
    fn with(&self, pack: Option<usize>) -> Sum {
        let mut sum = self.clone();
        let Some(pack) = pack else {
            sum.single += 1;
            return sum;
        };
        if sum.times.len() <= pack {
            sum.times.resize(pack + 1, 0);
        }
        sum.times[pack] += 1;
        sum
    }
}

/// An argument of an application, and what is around it.
struct Place<'a> {
    argument: &'a Argument,
    /// The pack whose expansion it is.
    pack: Option<usize>,
    front: Sum,
    back: Sum,
}

/// Turns a type into the conditions under which it is what is asked.
struct Walk<'p> {
    program: &'p Program,
    fields: Fields<'p>,
    packs: Vec<Pack>,
    /// The packs in whose patterns the walk stands: the lone name of one is
    /// a single type there, and only `...Ts` is all of them (GEN-30).
    expanding: Vec<Location>,
    /// Whether an application in a field of a struct must fit too.
    strict: bool,
}

impl Walk<'_> {
    /// The place in [`Self::packs`] of the pack declared at `at`, where the
    /// parameter there is one.
    fn pack(&mut self, at: Location) -> Option<usize> {
        let known = self.packs.iter().position(|pack| pack.at == at);
        let index = known.unwrap_or_else(|| {
            let lengths = type_pack_bounds(self.program, at);
            self.packs.push(Pack {
                at,
                lengths: lengths.map(|(least, most)| (least, end(most))),
            });
            self.packs.len() - 1
        });
        self.packs[index].lengths.map(|_| index)
    }

    /// The pack that `ty`, among the arguments of a list, spreads.
    fn spread(&mut self, ty: &Type) -> Option<usize> {
        match ty {
            Type::Expansion { pack, .. } => self.pack(*pack),
            Type::Parameter { at, .. } if !self.expanding.contains(at) => self.pack(*at),
            _ => None,
        }
    }

    /// The condition that `sum` is in `run`.
    fn fits(&self, sum: &Sum, run: Run) -> Goal {
        let (mut least, mut most) = (sum.single, sum.single);
        for (&times, pack) in sum.times.iter().zip(&self.packs) {
            let (from, to) = pack.lengths.unwrap_or(ALL);
            if times > 0 {
                least = least.saturating_add(times.saturating_mul(from));
                most = most.saturating_add(times.saturating_mul(to));
            }
        }
        if run.0 > run.1 || most < run.0 || (run.1 != END && least > run.1) {
            return Goal::UNMET;
        }
        if least >= run.0 && (run.1 == END || most <= run.1) {
            return Goal::MET;
        }
        Goal::Fits(Stretch {
            single: sum.single,
            times: sum.times.clone(),
            takes: (run.0, (run.1 != END).then_some(run.1)),
        })
    }

    /// The condition that `sum` is not in `run`.
    fn avoids(&self, sum: &Sum, run: Run) -> Goal {
        Goal::any(vec![self.below(sum, run.0), self.past(sum, run.1)])
    }

    /// The condition that `sum` is less than `least`.
    fn below(&self, sum: &Sum, least: u64) -> Goal {
        match least.checked_sub(1) {
            Some(most) => self.fits(sum, (0, most)),
            None => Goal::UNMET,
        }
    }

    /// The condition that `sum` is more than `most`, where that is a limit.
    fn past(&self, sum: &Sum, most: u64) -> Goal {
        match most.checked_add(1) {
            Some(least) => self.fits(sum, (least, END)),
            None => Goal::UNMET,
        }
    }

    /// The condition that `tie` holds in a list of `whole`, with `beside`
    /// added to its bound. Numbers too great to hold ask nothing (GEN-13).
    fn tied(&self, tie: &Tie, whole: &Sum, beside: &Sum) -> Goal {
        let bound = || {
            let count = |whole: u64, beside: u64| {
                let times = tie.bound.times.checked_mul(i128::from(whole))?;
                times.checked_add(i128::from(beside))
            };
            let of = |sum: &Sum, pack: usize| sum.times.get(pack).copied().unwrap_or(0);
            let times: Option<Vec<i128>> = (0..self.packs.len())
                .map(|pack| count(of(whole, pack), of(beside, pack)))
                .collect();
            Some(Bound {
                key: tie.key,
                least: tie.least,
                fixed: count(whole.single, beside.single)?.checked_add(tie.bound.fixed)?,
                times: times?,
            })
        };
        bound().map_or(Goal::MET, Goal::Tied)
    }

    /// The condition that the key of `at` selects `place`, in a list of
    /// `whole`: its offset is at least what is beside the place at that end,
    /// and less than that with the place.
    fn selects(&self, at: &Selected, place: &Place<'_>, whole: &Sum) -> Goal {
        let beside = match at.side {
            Side::Front => &place.front,
            Side::Back => &place.back,
        };
        let tie = |least, bound| Tie {
            key: at.key,
            least,
            bound,
        };
        let first = self.tied(&tie(true, at.less), whole, beside);
        let last = at.less.and(-1).map_or(Goal::MET, |less| {
            self.tied(&tie(false, less), whole, &beside.with(place.pack))
        });
        Goal::all(vec![first, last])
    }

    /// The condition under which `ty` is what is asked.
    fn goal(&mut self, ty: &Type, ask: Ask<'_>) -> Goal {
        if let Ask::Without(test) = ask
            && test(ty)
        {
            return Goal::UNMET;
        }
        let ordinary = matches!(ask, Ask::Ordinary);
        // A type that is no part of a value is not asked to be one.
        let aside = if ordinary { Ask::Fit } else { ask };
        match ty {
            Type::RollingWindow { .. } | Type::Signal if ordinary => Goal::UNMET,
            // SVC-41, TYPE-9: reject here only if the wrapper must remain.
            // Otherwise check the payload below and each instance in turn.
            Type::Atomic(payload) if ordinary && !may_be_own_atomic(payload) => Goal::UNMET,
            // A `delta` is ordinary whatever its argument is.
            Type::Delta(inner) => self.goal(inner, Ask::Fit),
            Type::Named {
                module,
                declaration,
                arguments,
                kind: NamedKind::Struct,
                ..
            } => self.applied((*module, *declaration), arguments, ask),
            Type::Named { arguments, .. } => {
                let types = arguments.iter().filter_map(|argument| match argument {
                    Argument::Type(ty) => Some(ty),
                    _ => None,
                });
                Goal::all(types.map(|ty| self.element(ty, ask)).collect())
            }
            Type::Tuple(elements) => {
                Goal::all(elements.iter().map(|ty| self.element(ty, ask)).collect())
            }
            Type::List { element: inner, .. }
            | Type::Set(inner)
            | Type::Nullable(inner)
            | Type::Atomic(inner)
            | Type::Keyed(inner, _)
            | Type::RollingWindow { value: inner, .. } => self.goal(inner, ask),
            Type::Dict {
                key: one,
                value: other,
            }
            | Type::Result {
                value: one,
                error: other,
            } => Goal::all(vec![self.goal(one, ask), self.goal(other, ask)]),
            Type::Endpoint(inner) | Type::StripNull(inner) | Type::Trace { cell: inner, .. } => {
                self.goal(inner, aside)
            }
            Type::Function(function) => {
                Goal::all(function.types().map(|ty| self.goal(ty, aside)).collect())
            }
            Type::Expansion { .. } => self.element(ty, ask),
            // GEN-17, GEN-17a: a pack has the member that a key asks for.
            Type::PackMember {
                pack,
                key,
                by_position,
                ..
            } => {
                let Some(pack_index) = self.pack(*pack) else {
                    return Goal::MET;
                };
                let length = Sum::default().with(Some(pack_index));
                let positional = || {
                    *by_position || !crate::pack_types::pack_is_keyed_by_name(self.program, *pack)
                };
                match key.value {
                    ConstantValue::Int(index) if index >= 0 => {
                        self.past(&length, index.unsigned_abs())
                    }
                    ConstantValue::Int(index) if positional() => {
                        self.past(&length, index.unsigned_abs() - 1)
                    }
                    ConstantValue::Parameter { at, .. } if positional() => {
                        match self.fields.key_trial(at) {
                            Some((_, KeyTrial::Index(index))) => {
                                let offset = if index < 0 {
                                    index.unsigned_abs() - 1
                                } else {
                                    index as u64
                                };
                                self.past(&length, offset)
                            }
                            Some((key, KeyTrial::Front(offset) | KeyTrial::Back(offset))) => {
                                // The offset is less than the length.
                                let tie = Tie {
                                    key,
                                    least: false,
                                    bound: Even {
                                        fixed: -1,
                                        times: 1,
                                    },
                                };
                                Goal::all(vec![
                                    self.past(&length, offset),
                                    self.tied(&tie, &length, &Sum::default()),
                                ])
                            }
                            None => self.past(&length, 0),
                        }
                    }
                    // GEN-17b.5: even an unknown key needs a member.
                    ConstantValue::Parameter { .. } => self.past(&length, 0),
                    _ => Goal::MET,
                }
            }
            Type::TypeValue
            | Type::Scalar(_)
            | Type::Parameter { .. }
            | Type::Signal
            | Type::Error
            | Type::ErrorContext
            | Type::Unknown
            | Type::Hole => Goal::MET,
        }
    }

    /// [`Self::goal`] of an element of a tuple, or of an argument. GEN-30:
    /// an expansion writes its pattern once for each type, so for none it
    /// writes nothing.
    fn element(&mut self, ty: &Type, ask: Ask<'_>) -> Goal {
        let Type::Expansion { pack, pattern } = ty else {
            return self.goal(ty, ask);
        };
        self.expanding.push(*pack);
        let one = self.goal(pattern, ask);
        self.expanding.pop();
        match self.pack(*pack) {
            Some(pack) => {
                let types = Sum::default().with(Some(pack));
                Goal::any(vec![self.fits(&types, (0, 0)), one])
            }
            None => one,
        }
    }

    /// [`Self::goal`] of the struct `id` with `arguments`.
    fn applied(&mut self, id: Id, arguments: &[Argument], ask: Ask<'_>) -> Goal {
        // What an argument of a value is, is asked where a field shows it.
        let aside = if matches!(ask, Ask::Ordinary) {
            Ask::Fit
        } else {
            ask
        };
        let mut goals = Vec::new();
        for argument in arguments {
            if let Argument::Type(ty) = argument {
                goals.push(self.element(ty, aside));
            }
        }
        let Some(read) = structure(self.program, id) else {
            return Goal::all(goals);
        };
        let shape = Shape::of(read);
        let (places, whole) = self.places(arguments);
        let spread: Vec<bool> = places.iter().map(|place| place.pack.is_some()).collect();
        let Some(constants) = shape.constants(arguments, &spread) else {
            return Goal::UNMET;
        };
        goals.push(self.fits(&whole, shape.arity()));
        for &(at, slot) in &constants {
            let behind = shape.takes(slot + 1..read.generics.len());
            goals.push(self.fits(&places[at].front, shape.takes(0..slot)));
            goals.push(self.fits(&places[at].back, behind));
        }
        let shown = self.fields.shown(id, shape.given(&constants, arguments));
        if self.strict {
            goals.extend(shown.lost.iter().map(|run| self.avoids(&whole, run)));
            for bound in &shown.bounds {
                let tie = self.tied(&bound.tie, &whole, &Sum::default());
                goals.extend(
                    bound
                        .counts
                        .iter()
                        .map(|run| Goal::any(vec![self.avoids(&whole, run), tie.clone()])),
                );
            }
        }
        if let Ask::Ordinary = ask {
            goals.extend(shown.found.iter().map(|run| self.avoids(&whole, run)));
            // The arguments that can be ordinary, for a key to select one.
            let mut members = Vec::new();
            let selects = !shown.selections.is_empty();
            // Each argument that is not ordinary for every length.
            let mut read_places = Vec::new();
            for place in &places {
                let Argument::Type(ty) = place.argument else {
                    continue;
                };
                let goal = self.element(ty, ask);
                if selects && !goal.is_unmet() {
                    let some = match place.pack {
                        Some(pack) => self.past(&Sum::default().with(Some(pack)), 0),
                        None => Goal::MET,
                    };
                    members.push((Goal::all(vec![goal.clone(), some]), place));
                }
                if !goal.is_met() {
                    let areas = shown.places.iter();
                    let hidden = areas.map(|area| self.hidden(place, &whole, area));
                    goals.push(Goal::any(vec![goal.clone(), Goal::all(hidden.collect())]));
                    read_places.push((place, goal));
                }
            }
            if selects {
                // A key selects one member, so an ordinary witness suffices for
                // it here, and each use of a key needs its own. The concrete
                // instance still checks its actual key. A member that a field
                // builds from several arguments is one where each of them is.
                // An argument is a possible member if its segment reaches
                // past what the key leaves out at both ends, the fixed
                // parameters among that. Where the place that the key selects
                // is known, the key has to be the one that is in the segment.
                let member_in = |reach: Reach| {
                    let ways = members.iter().map(|(goal, place)| {
                        let selected = reach.at.as_ref();
                        Goal::all(vec![
                            goal.clone(),
                            self.past(&place.front.with(place.pack), reach.front),
                            self.past(&place.back.with(place.pack), reach.back),
                            selected.map_or(Goal::MET, |at| self.selects(at, place, &whole)),
                        ])
                    });
                    Goal::any(ways.collect())
                };
                for selection in &shown.selections {
                    let choices = selection.choices.iter().map(|choice| {
                        let counts = choice.counts.iter();
                        let mut asks = vec![Goal::any(
                            counts.map(|run| self.fits(&whole, run)).collect(),
                        )];
                        for (place, goal) in &read_places {
                            for area in choice.places.iter() {
                                asks.push(Goal::any(vec![
                                    goal.clone(),
                                    self.hidden(place, &whole, area),
                                ]));
                            }
                        }
                        let ties = choice.ties.iter();
                        asks.extend(ties.map(|tie| self.tied(tie, &whole, &Sum::default())));
                        asks.extend(choice.member.map(&member_in));
                        Goal::all(asks)
                    });
                    let ordinary_member = Goal::any(choices.collect());
                    goals.extend(selection.counts.iter().map(|run| {
                        Goal::any(vec![self.avoids(&whole, run), ordinary_member.clone()])
                    }));
                }
            }
        }
        Goal::all(goals)
    }

    /// Each of `arguments` with what is around it, and how many they are.
    fn places<'a>(&mut self, arguments: &'a [Argument]) -> (Vec<Place<'a>>, Sum) {
        let mut places = Vec::with_capacity(arguments.len());
        let mut sum = Sum::default();
        for argument in arguments {
            let pack = match argument {
                Argument::Type(ty) => self.spread(ty),
                Argument::Constant(_) | Argument::NoResult => None,
            };
            let next = sum.with(pack);
            places.push(Place {
                argument,
                pack,
                front: sum,
                back: Sum::default(),
            });
            sum = next;
        }
        let mut back = Sum::default();
        for place in places.iter_mut().rev() {
            let next = back.with(place.pack);
            place.back = back;
            back = next;
        }
        (places, sum)
    }

    /// The condition that no argument `place` stands for is in `area`, a part
    /// of what a struct shows.
    ///
    /// Those in the area have at least so many in front and behind, and at
    /// most so many. An expansion has none there exactly where one of the
    /// four bounds, or two of them together, leaves none of its types.
    fn hidden(&self, place: &Place<'_>, whole: &Sum, area: Area) -> Goal {
        let mut ways = vec![
            self.past(&place.front, area.front.1),
            self.past(&place.back, area.back.1),
        ];
        // A list that ends before its first is empty: such an expansion holds
        // no type, which `element` has as a way of its own.
        let mut up_to = |sum: &Sum, most: u64| {
            if most > 0 {
                ways.push(self.fits(sum, (0, most)));
            }
        };
        up_to(&place.front.with(place.pack), area.front.0);
        up_to(&place.back.with(place.pack), area.back.0);
        if place.pack.is_some() {
            up_to(whole, area.front.0.saturating_add(area.back.0));
            let most = area.front.1.checked_add(area.back.1);
            let most = most.and_then(|most| most.checked_add(1));
            ways.push(most.map_or(Goal::UNMET, |most| self.past(whole, most)));
        }
        Goal::any(ways)
    }

    /// Whether some length for each pack meets all of `goals`. Undecided
    /// past the limit of the tries.
    fn met(&self, goals: &[&Goal]) -> Result<bool, Undecided> {
        let lengths: Vec<Range> = self
            .packs
            .iter()
            .map(|pack| pack.lengths.unwrap_or(ALL))
            .map(|(least, most)| (least, (most != END).then_some(most)))
            .collect();
        // GEN-10c: a pack whose bounds leave no length has none.
        if lengths
            .iter()
            .any(|&(least, most)| most.is_some_and(|most| most < least))
        {
            return Ok(false);
        }
        let unknowns = Unknowns {
            lengths,
            offsets: self.fields.offsets(),
        };
        let taken = Taken::default();
        search(&unknowns, goals.to_vec(), taken, &mut Tries::default())
    }
}

/// What a search looks for.
struct Unknowns {
    /// The lengths that each pack may have.
    lengths: Vec<Range>,
    /// The least offset of each key tried.
    offsets: Vec<u64>,
}

/// What a search has to meet by the choices it took.
#[derive(Clone, Default)]
struct Taken<'a> {
    stretches: Vec<Stretch>,
    ties: Vec<&'a Bound>,
}

impl Taken<'_> {
    /// False where no lengths and offsets meet the ties and fit the stretches
    /// together. Without a tie the lengths alone say.
    fn some_keys_fit(&self, unknowns: &Unknowns) -> bool {
        if self.ties.is_empty() {
            return true;
        }
        let (packs, keys) = (unknowns.lengths.len(), unknowns.offsets.len());
        let count = packs + keys;
        let one = |at: usize| {
            let mut counts = vec![0; count];
            counts[at] = 1;
            counts
        };
        // Each row is made when it is read, which ends at a limit (GEN-13).
        let lengths = unknowns.lengths.iter().enumerate();
        let lengths = lengths.flat_map(|(at, &(least, most))| {
            let most = most.map(i128::from);
            Row::between(&one(at), count, i128::from(least), most)
        });
        let offsets = unknowns.offsets.iter().enumerate();
        let offsets = offsets.flat_map(|(key, &least)| {
            Row::between(&one(packs + key), count, i128::from(least), None)
        });
        let stretches = self.stretches.iter().flat_map(|stretch| {
            let left = |takes: u64| i128::from(takes) - i128::from(stretch.single);
            let (least, most) = (left(stretch.takes.0), stretch.takes.1.map(left));
            Row::between(&stretch.times, count, least, most)
        });
        // One too great to hold is left out, which asks less.
        let ties = self.ties.iter();
        let ties = ties.filter_map(|tie| Row::bound(tie, packs, keys));
        some_offsets_fit(lengths.chain(offsets).chain(stretches).chain(ties))
    }
}

/// Whether some of the `unknowns` meet the `open` goals and what is `taken`.
/// With ties, true says only that nothing was found to rule them out.
///
/// What holds of every choice is taken first, so a choice is tried only with
/// lengths that all of it leaves. The choice with the fewest ways is next.
fn search<'a>(
    unknowns: &Unknowns,
    mut open: Vec<&'a Goal>,
    mut taken: Taken<'a>,
    tries: &mut Tries,
) -> Result<bool, Undecided> {
    let lengths = &unknowns.lengths;
    let mut choices: Vec<&Goal> = Vec::new();
    while let Some(goal) = open.pop() {
        match goal {
            Goal::Fits(stretch) => {
                let mut stretch = stretch.clone();
                stretch.times.resize(lengths.len(), 0);
                if !taken.stretches.contains(&stretch) {
                    taken.stretches.push(stretch);
                }
            }
            Goal::Tied(bound) if taken.ties.contains(&bound) => {}
            Goal::Tied(bound) => taken.ties.push(bound),
            Goal::All(goals) => open.extend(goals),
            Goal::Any(ways) if ways.is_empty() => return Ok(false),
            Goal::Any(_) if choices.contains(&goal) => {}
            Goal::Any(_) => choices.push(goal),
        }
    }
    if !some_lengths_fit(lengths, &taken.stretches, tries)? || !taken.some_keys_fit(unknowns) {
        return Ok(false);
    }
    let ways = |goal: &Goal| match goal {
        Goal::Any(ways) => ways.len(),
        _ => 1,
    };
    let next = (0..choices.len()).min_by_key(|&at| ways(choices[at]));
    let Some(Goal::Any(ways)) = next.map(|at| choices.swap_remove(at)) else {
        return Ok(true);
    };
    for way in ways {
        let mut open = choices.clone();
        open.push(way);
        let taken = taken.clone();
        // One call for each choice; `stacker` gives the thread more stack
        // where it runs low.
        let met = stacker::maybe_grow(RED_ZONE, STACK_GROWTH, || {
            search(unknowns, open, taken, tries)
        });
        if met? {
            return Ok(true);
        }
        tries.fail()?;
    }
    Ok(false)
}

/// True where some argument for the parameters that `payload` names makes it
/// a type that is its own atomic (TYPE-9).
fn may_be_own_atomic(payload: &Type) -> bool {
    match payload {
        Type::Parameter { .. } | Type::PackMember { .. } => true,
        // With a scalar inside, each of these is that scalar or a type that
        // publishes whole, however they nest: `delta<atomic<i64>>` is `i64`
        // (TYPE-9, TYPE-16).
        Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Nullable(inner)
        | Type::Keyed(inner, _)
        | Type::StripNull(inner)
            if may_be_own_atomic(inner) =>
        {
            true
        }
        other => !matches!(Type::atomic(other.clone()), Type::Atomic(_)),
    }
}

/// The struct declared at `id`.
fn structure(program: &Program, (module, declaration): Id) -> Option<&StructType> {
    match program.modules.get(module)?.details.get(declaration)? {
        Detail::Struct(read) => Some(read),
        _ => None,
    }
}
