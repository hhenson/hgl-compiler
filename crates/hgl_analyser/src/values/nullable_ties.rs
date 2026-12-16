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
    /// The operands of a nullable type that are written as a bare name,
    /// as the `R` of `eq_(L, R)`.
    names: Vec<String>,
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
                && tied.operands.iter().zip(operands).any(|(whole, (_, now))| {
                    matches!(whole, Type::Nullable(value) if value.as_ref() == now)
                })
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
            names: asked
                .iter()
                .filter(|(_, ty)| matches!(ty, Type::Nullable(_)))
                .filter_map(|(operand, _)| operand.bare_name().map(str::to_string))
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

/// Of the sites a failed trial found tied, those that hold for the
/// reading trial. `bound` is what the failed trial gave the candidate's
/// generic parameters.
///
/// GEN-5: a site does not hold where the condition, with no requirement
/// answered, rules out both the bindings as they are and the site's own
/// operands whole beside every other `T?` read. `A == B` rules out a
/// `str?` beside a `str` so, and the read is then not a way round the
/// tie. It does not rule out two `str?`, and `B == i64` says nothing of
/// an `A`: those reads would be.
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
    // Whether the condition is false with the named parameters as the
    // trial bound them and every other `T?` read as its `T`.
    let own: Vec<Location> = generics.iter().map(|generic| generic.at).collect();
    let ruled_out = |whole: &[&String]| {
        let arguments: Vec<Argument> = generics
            .iter()
            .zip(bound)
            .map(|(generic, argument)| match argument {
                Argument::Type(Type::Nullable(value)) if !whole.contains(&&generic.name) => {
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
    // Every parameter whole: `&&` can stop before a later tied site is
    // reached, so the sites found do not name all that would be read.
    let all: Vec<&String> = generics.iter().map(|generic| &generic.name).collect();
    let all_ruled_out = ruled_out(&all);
    sites
        .into_iter()
        .filter(|tied| {
            tied.names.is_empty()
                || !(all_ruled_out && ruled_out(&tied.names.iter().collect::<Vec<_>>()))
        })
        .collect()
}
