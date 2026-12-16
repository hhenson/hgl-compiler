//! A named operator requirement whose candidates tie on a nullable
//! operand has no one answer (GEN-5, GEN-16), and a call does not get one
//! by reading that operand (ERR-12).
//!
//! This is part of the analyser's candidate admission. `solving` tells
//! it which requirements tie, and `candidates` keeps what one candidate
//! found while its whole operands were tried, for the trial that reads
//! them.

use crate::Type;
use crate::body::Site;
use crate::declared::substitute_within;
use crate::program::Program;
use crate::types::{Argument, GenericParameter};
use hgl_diagnostics::Location;

use super::Typer;
use super::fit::whole as is_whole;
use super::inference::placed;
use super::operands::SourceUse;
use super::requirement_solver::Tested;
use super::requirements::{Condition, category_holds, holds, strip_null};
use crate::body::terms::Predicate;

/// One requirement, where a candidate's condition writes it, that had no
/// answer because of a tie.
#[derive(Clone)]
pub(super) struct TiedSite {
    /// Where the condition writes the requirement.
    site: Site,
    /// The types it was asked with, each `T?` read that the candidate's
    /// condition calls for reading ([`held_for_reading`]).
    operands: Vec<Type>,
    /// Each operand as the condition writes it, with its generic
    /// parameters in place: the `list<T>` of `via(list<T>)`.
    templates: Vec<Option<Type>>,
}

/// Whether `ty` is a `T?` or holds one, as `list<str?>` does. A read of
/// a `T?` argument can change such an operand of a requirement.
pub(super) fn holds_nullable(ty: &Type) -> bool {
    ty.any_part(&|part| matches!(part, Type::Nullable(_)), &|_| false)
}

/// Whether `now` is `whole`, or `whole` with a `T?` read as its `T` at
/// any depth.
fn read_of(whole: &Type, now: &Type) -> bool {
    let both = |whole: &Type, now: &Type| read_of(whole, now);
    let all = |whole: &[Type], now: &[Type]| {
        whole.len() == now.len() && whole.iter().zip(now).all(|(a, b)| read_of(a, b))
    };
    if whole == now {
        return true;
    }
    match (whole, now) {
        (Type::Nullable(value), Type::Nullable(read)) => both(value, read) || both(value, now),
        (Type::Nullable(value), _) => both(value, now),
        (Type::Tuple(whole), Type::Tuple(now)) => all(whole, now),
        (
            Type::List { element, size },
            Type::List {
                element: read,
                size: same,
            },
        ) => size == same && both(element, read),
        (Type::Set(whole), Type::Set(now))
        | (Type::Endpoint(whole), Type::Endpoint(now))
        | (Type::Atomic(whole), Type::Atomic(now))
        | (Type::Delta(whole), Type::Delta(now))
        | (Type::StripNull(whole), Type::StripNull(now)) => both(whole, now),
        (
            Type::Dict { key, value },
            Type::Dict {
                key: read_key,
                value: read,
            },
        ) => both(key, read_key) && both(value, read),
        (
            Type::Result { value, error },
            Type::Result {
                value: read,
                error: read_error,
            },
        ) => both(value, read) && both(error, read_error),
        (
            Type::Named {
                module,
                declaration,
                arguments,
                ..
            },
            Type::Named {
                module: read_module,
                declaration: read_declaration,
                arguments: read,
                ..
            },
        ) => {
            (module, declaration) == (read_module, read_declaration)
                && arguments.len() == read.len()
                && arguments.iter().zip(read).all(|pair| match pair {
                    (Argument::Type(whole), Argument::Type(now)) => both(whole, now),
                    (whole, now) => whole == now,
                })
        }
        _ => false,
    }
}

/// A [`TiedSite`] with the module and declaration of the candidate whose
/// condition writes it.
pub(super) type CandidateTie = ((usize, usize), TiedSite);

/// What the typer knows of nullable ties.
#[derive(Default)]
pub(super) struct NullableTies {
    /// How many requirement tests so far have had no answer for a tie.
    /// Not rolled back: a test compares it before and after.
    count: u32,
    /// The requirements counted, so that a kept answer is counted again
    /// for the next candidate that asks it.
    requirements: Vec<Tested>,
    /// The sites found tied by the candidate trial underway.
    found: Vec<TiedSite>,
    /// The sites that the candidate trial underway may not have answered
    /// by reading a tied operand.
    held: Vec<TiedSite>,
}

/// What [`NullableTies::begin_requirement`] set aside for one test.
pub(super) struct RequirementScope {
    found: Vec<TiedSite>,
    held: Vec<TiedSite>,
    count: u32,
}

impl NullableTies {
    /// Whether the requirement at `node`, asked with `operands`, is one
    /// that tied with a `T?` and is now asked with the `T` read from it.
    /// The same requirement with that operand still whole, or with only
    /// another operand read, is tested as any other.
    pub(super) fn blocks(&self, node: &SourceUse, operands: &[(SourceUse, Type)]) -> bool {
        self.held.iter().any(|tied| {
            tied.site == node.site()
                && tied
                    .operands
                    .iter()
                    .zip(operands)
                    .any(|(whole, (_, now))| whole != now && read_of(whole, now))
        })
    }

    /// Begin the test of a requirement a condition writes. The candidates
    /// it tries have conditions of their own, so what the trial underway
    /// has found and holds is set aside.
    pub(super) fn begin_requirement(&mut self) -> RequirementScope {
        RequirementScope {
            found: std::mem::take(&mut self.found),
            held: std::mem::take(&mut self.held),
            count: self.count,
        }
    }

    /// End that test, and keep its site for the trial underway where it
    /// had no answer for a tie. `asked` is `None` for one that no read
    /// could change, or that stands under a negation.
    pub(super) fn end_requirement(
        &mut self,
        program: &Program,
        scope: RequirementScope,
        node: &SourceUse,
        asked: Option<Vec<(SourceUse, Type)>>,
    ) {
        self.found = scope.found;
        self.held = scope.held;
        let Some(asked) = asked.filter(|_| self.count > scope.count) else {
            return;
        };
        self.found.push(TiedSite {
            site: node.site(),
            templates: asked
                .iter()
                .map(|(operand, _)| {
                    let read = program.written_of(operand.owner, operand.used)?;
                    Some(read.ty.clone())
                })
                .collect(),
            operands: asked.into_iter().map(|(_, ty)| ty).collect(),
        });
    }

    /// The count to give [`NullableTies::answered`] once the requirement
    /// about to be tested has its candidates.
    pub(super) fn count(&self) -> u32 {
        self.count
    }

    /// Count a kept answer again where it was a tie.
    pub(super) fn kept(&mut self, key: Option<&Tested>) {
        if key.is_some_and(|key| self.requirements.contains(key)) {
            self.count += 1;
        }
    }

    /// Count a requirement that `selected` candidates answer. Several
    /// that tie on a nullable operand give it no answer, and so does a
    /// tie below it that left none. A tie below a requirement that is
    /// answered is not counted.
    pub(super) fn answered(
        &mut self,
        before: u32,
        selected: usize,
        nullable_operand: bool,
        key: Option<&Tested>,
    ) {
        let tied = match selected {
            0 => self.count > before,
            1 => false,
            _ => nullable_operand,
        };
        self.count = before + u32::from(tied);
        if let Some(key) = key.filter(|key| tied && !self.requirements.contains(key)) {
            self.requirements.push(key.clone());
        }
    }
}

impl Typer<'_> {
    /// Run one part of a candidate's trial, holding what `earlier` forms
    /// found tied for that candidate, and give the sites it finds tied.
    pub(super) fn with_nullable_ties<T>(
        &mut self,
        candidate: (usize, usize),
        earlier: &[CandidateTie],
        trial: impl FnOnce(&mut Self) -> T,
    ) -> (T, Vec<TiedSite>) {
        let held = earlier
            .iter()
            .filter(|(of, _)| *of == candidate)
            .map(|(_, tied)| tied.clone())
            .collect();
        let found = std::mem::take(&mut self.nullable_ties.found);
        let held = std::mem::replace(&mut self.nullable_ties.held, held);
        let result = trial(self);
        self.nullable_ties.held = held;
        (
            result,
            std::mem::replace(&mut self.nullable_ties.found, found),
        )
    }
}

/// Whether `ty` is written with one of the generic parameters declared
/// at `parameters`.
fn mentions_any(ty: &Type, parameters: &[Location]) -> bool {
    ty.any_part(
        &|part| matches!(part, Type::Parameter { at, .. } if parameters.contains(at)),
        &|_| false,
    )
}

/// The parts of `condition` that `&&` joins. One that is false makes the
/// condition false.
fn conjuncts(condition: &SourceUse, found: &mut Vec<SourceUse>) {
    let node = condition.condition_term();
    match node.predicate_pair() {
        Some((left, right)) if node.predicate() == Some(Predicate::And) => {
            conjuncts(&left, found);
            conjuncts(&right, found);
        }
        _ => found.push(node),
    }
}

/// How a trial has a generic parameter: `Some(true)` read, `Some(false)`
/// as it was bound, `None` not decided yet.
type Reading = Option<bool>;

/// The most evaluations of one condition a search for its reads makes.
/// A search that would take more shows nothing, and the tie stays.
const MOST_EVALUATIONS: usize = 1 << 16;

/// Whether `verdict` is false however the parameters `open` are read.
///
/// `verdict` gives `None` while it cannot tell, so the search decides a
/// parameter only where the answer still needs one: a condition that is
/// false already, as `A == D` of a `str?` and a `str`, takes one
/// evaluation however many other parameters it names.
fn false_however_read(
    verdict: &dyn Fn(&[Reading]) -> Option<bool>,
    reading: &mut [Reading],
    open: &[usize],
    left: &mut usize,
) -> bool {
    if *left == 0 {
        return false;
    }
    *left -= 1;
    match verdict(reading) {
        Some(held) => !held,
        None => {
            // Not told with every parameter decided: it may hold.
            let Some((&next, rest)) = open.split_first() else {
                return false;
            };
            let ruled_out = [false, true].into_iter().all(|read| {
                reading[next] = Some(read);
                false_however_read(verdict, reading, rest, left)
            });
            reading[next] = None;
            ruled_out
        }
    }
}

/// The sites a failed trial found tied, as they hold for the reading
/// trial. `bound` is what the failed trial gave the candidate's generic
/// parameters.
///
/// GEN-5: a `T?` binding that the condition calls for reading is read
/// before a site is held, so the site holds only against reads beyond
/// those. The condition calls for the read of a binding where a part it
/// joins with `&&`, or the whole of it, is false with that binding whole
/// and no requirement answered, however the other bindings are read.
/// `A == B` calls for the read of an `A` that is a `str?` beside a `B`
/// that is a `str`. It calls for none beside a `B` that is a `str?` too,
/// and neither does a condition on other bindings, as `B == i64` or
/// `C == D`. Each binding is judged alone: a site that names an `A` and
/// a `B` can have the read of `A` and still hold against that of `B`.
pub(super) fn held_for_reading(
    program: &Program,
    condition: Option<&SourceUse>,
    generics: &[GenericParameter],
    bound: &[Argument],
    sites: Vec<TiedSite>,
) -> Vec<TiedSite> {
    let Some(condition) = condition else {
        return sites;
    };
    let own: Vec<Location> = generics.iter().map(|generic| generic.at).collect();
    // What a parameter stands for under `reading`; `None` undecided.
    let argument = |index: usize, reading: &[Reading]| -> Option<Argument> {
        let as_bound = bound.get(index)?;
        if !(*reading.get(index)?)? {
            return Some(as_bound.clone());
        }
        Some(match as_bound {
            Argument::Type(Type::Nullable(value) | Type::Result { value, .. }) => {
                Argument::Type(value.as_ref().clone())
            }
            other => other.clone(),
        })
    };
    // What `part` of the condition says under `reading`, with no
    // requirement answered.
    let verdict = |part: &SourceUse, reading: &[Reading]| {
        let arguments: Vec<Option<Argument>> = (0..generics.len())
            .map(|index| argument(index, reading))
            .collect();
        // An undecided parameter stays out of the map, so a type written
        // with it is not whole and what compares it is not told.
        let map: Vec<(Location, &Argument)> = own
            .iter()
            .zip(&arguments)
            .filter_map(|(at, argument)| Some((*at, argument.as_ref()?)))
            .collect();
        let named = |name: &str| {
            let index = generics.iter().position(|generic| generic.name == name)?;
            match arguments.get(index)?.as_ref()? {
                Argument::Type(ty) => Some(ty.clone()),
                _ => None,
            }
        };
        let partial: Condition = Condition {
            program,
            value_of: &|_| None,
            constant: &|_, _| None,
            type_of: &named,
            annotation: &|node| {
                let read = program.written_of(node.owner, node.used)?;
                let ty = placed(substitute_within(&read.ty, &map), &own);
                is_whole(&ty).then_some(ty)
            },
            callable: &|_| None,
            category: &|node, category| {
                let ty = named(node.name()?.text.as_ref())?;
                category_holds(program, &ty, category)
            },
            unvalued: &std::cell::Cell::new(false),
        };
        holds(part, &partial)
    };
    let mut parts = Vec::new();
    conjuncts(condition, &mut parts);
    if parts.len() > 1 {
        parts.push(condition.clone());
    }
    let called_for = |index: usize| {
        parts.iter().any(|part| {
            let named: Vec<Location> = part.generic_reads(program).collect();
            // A part that does not name the binding calls for no read of it.
            if !named.contains(&generics[index].at) {
                return false;
            }
            // A `T?` or a `result` another parameter is bound to can be read too.
            let open: Vec<usize> = (0..bound.len().min(generics.len()))
                .filter(|&other| other != index && named.contains(&generics[other].at))
                .filter(|&other| {
                    matches!(
                        bound[other],
                        Argument::Type(Type::Nullable(_) | Type::Result { .. })
                    )
                })
                .collect();
            let mut reading = vec![Some(false); generics.len()];
            for &other in &open {
                reading[other] = None;
            }
            let mut left = MOST_EVALUATIONS;
            false_however_read(&|read| verdict(part, read), &mut reading, &open, &mut left)
        })
    };
    sites
        .into_iter()
        .map(|mut tied| {
            let read: Vec<usize> = (0..bound.len().min(generics.len()))
                .filter(|&index| matches!(bound[index], Argument::Type(Type::Nullable(_))))
                .filter(|&index| {
                    let at = [generics[index].at];
                    tied.templates
                        .iter()
                        .flatten()
                        .any(|ty| mentions_any(ty, &at))
                })
                .filter(|&index| called_for(index))
                .collect();
            if read.is_empty() {
                return tied;
            }
            let mut reading = vec![Some(false); generics.len()];
            for &index in &read {
                reading[index] = Some(true);
            }
            let arguments: Vec<Option<Argument>> = (0..generics.len())
                .map(|index| argument(index, &reading))
                .collect();
            let map: Vec<(Location, &Argument)> = own
                .iter()
                .zip(&arguments)
                .filter_map(|(at, argument)| Some((*at, argument.as_ref()?)))
                .collect();
            let read: Vec<Location> = read.iter().map(|&index| generics[index].at).collect();
            for (operand, written) in tied.operands.iter_mut().zip(&tied.templates) {
                if let Some(written) = written.as_ref().filter(|ty| mentions_any(ty, &read)) {
                    // GEN-3: resolved as the requirement solver resolves
                    // the operand it asks with, or the two do not compare.
                    // One that does not resolve keeps its whole type.
                    if let Some(ty) = strip_null(placed(substitute_within(written, &map), &own)) {
                        *operand = ty;
                    }
                }
            }
            tied
        })
        .collect()
}
