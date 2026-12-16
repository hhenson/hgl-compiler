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
use super::requirements::{Condition, category_holds, holds};

/// One requirement, where a candidate's condition writes it, that had no
/// answer because of a tie.
#[derive(Clone)]
pub(super) struct TiedSite {
    /// Where the condition writes the requirement.
    site: Site,
    /// The types it was asked with.
    operands: Vec<Type>,
    /// Where each generic parameter its operands name is declared: the
    /// `T` of `via(list<T>)`.
    mentioned: Vec<Location>,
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
            mentioned: mentioned(program, &asked),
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

/// Where the generic parameters that `operands` are written with are
/// declared.
fn mentioned(program: &Program, operands: &[(SourceUse, Type)]) -> Vec<Location> {
    // `any_part` takes a `Fn`, which may only change what it captures
    // through a `RefCell`.
    let found = std::cell::RefCell::new(Vec::new());
    for (operand, _) in operands {
        let Some(read) = program.written_of(operand.owner, operand.used) else {
            continue;
        };
        read.ty.any_part(
            &|part| {
                if let Type::Parameter { at, .. } = part {
                    found.borrow_mut().push(*at);
                }
                false
            },
            &|_| false,
        );
    }
    found.into_inner()
}

/// The most other `T?` bindings whose reads are tried in every
/// combination. A condition with more keeps its tied sites.
const MOST_OTHER_READS: usize = 12;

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

/// Of the sites a failed trial found tied, those that hold for the
/// reading trial. `bound` is what the failed trial gave the candidate's
/// generic parameters.
///
/// GEN-5: a site does not hold where the condition calls for the read of
/// each `T?` binding its operands name: with that binding whole and no
/// requirement answered, the condition is false whichever of the other
/// `T?` bindings are read. `A == B` calls for the read of an `A` that is
/// a `str?` beside a `B` that is a `str`, and the read is then not a way
/// round the tie. It calls for none beside a `B` that is a `str?` too,
/// and neither does a condition on other bindings, as `B == i64` or
/// `C == D`: those reads would be a way round it.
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
    // Whether the condition is false with the parameters `read` picks,
    // by position, read as their `T` and the rest as the trial bound them.
    let ruled_out = |read: &dyn Fn(usize) -> bool| {
        let arguments: Vec<Argument> = bound
            .iter()
            .enumerate()
            .map(|(index, argument)| match argument {
                Argument::Type(Type::Nullable(value)) if read(index) => {
                    Argument::Type(value.as_ref().clone())
                }
                other => other.clone(),
            })
            .collect();
        // `zip` pairs each parameter's place with what it stands for here.
        let map: Vec<(Location, &Argument)> = own.iter().copied().zip(&arguments).collect();
        let named = |name: &str| {
            let index = generics.iter().position(|generic| generic.name == name)?;
            match arguments.get(index)? {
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
        holds(condition, &partial) == Some(false)
    };
    let nullable: Vec<usize> = (0..bound.len().min(generics.len()))
        .filter(|&index| matches!(bound[index], Argument::Type(Type::Nullable(_))))
        .collect();
    let read_by_condition: Vec<Location> = condition.generic_reads(program).collect();
    let called_for = |index: usize| {
        // Only a binding the condition reads can change what it says.
        let others: Vec<usize> = nullable
            .iter()
            .copied()
            .filter(|&other| other != index && read_by_condition.contains(&generics[other].at))
            .collect();
        others.len() <= MOST_OTHER_READS
            // Each bit of `chosen` says whether one of `others` is read.
            && (0..1_usize << others.len()).all(|chosen| {
                ruled_out(&|at| {
                    others
                        .iter()
                        .position(|&other| other == at)
                        .is_some_and(|bit| chosen >> bit & 1 == 1)
                })
            })
    };
    sites
        .into_iter()
        .filter(|tied| {
            let mut on = nullable
                .iter()
                .copied()
                .filter(|&index| tied.mentioned.contains(&generics[index].at))
                .peekable();
            on.peek().is_none() || !on.all(called_for)
        })
        .collect()
}
