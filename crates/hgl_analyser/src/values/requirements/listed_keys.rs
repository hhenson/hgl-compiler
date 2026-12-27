//! A closed list of conditions over the keys of a type pack that are read by
//! every instance, where the call gives the callee a pack of the generic body
//! it is written in (GEN-7c, GEN-10a, GEN-17). The general reader,
//! [`super::holds_with_packs`], has that pack as one entry with one key,
//! whatever number of types an instance gives it.
//!
//! The list: quantifiers `each k in arg_keys(Ps) { .. }` joined by `&&`, the
//! body of each made of these, joined by `&&`:
//!
//! - `k in arg_keys(Qs)`,
//! - `k == n`, `n` an integer as it is written,
//! - `Qs[k] == Rs[k]`, the two types bare.
//!
//! A true equality of an integer parameter with a literal leaves the list
//! unchanged, inside or outside an `each` (GEN-2d, GEN-7c).
//!
//! [`listed`] gives no answer for a condition with any other part, however
//! little of it that is, and none where one of the packs is not plain
//! ([`Reader::plain`]), a member may be missing, or two types are not the same
//! as written. The general reader then has the whole condition. Neither calls
//! the other, so a form that is not listed cannot be judged by the lengths.

use super::pack_view;
use crate::body::Site;
use crate::body::terms::{CollectionMode, Predicate};
use crate::declared::MemberTypes;
use crate::hir::{PackKey, TypePackArgument};
use crate::program::{Binding, Program};
use crate::types::{Argument, Constant, ConstantValue, Type};
use crate::values::SourceUse;
use crate::values::fit::whole;
use crate::values::operands::SourceOperands;
use crate::values::pack_lengths::{keyed_by_name, only_bounded, pack_lengths};
use hgl_diagnostics::Location;

/// The types a call gives the pack that a view names, as the general reader
/// has them.
type Given<'r> = dyn Fn(&SourceUse, &SourceUse) -> Option<&'r TypePackArgument> + 'r;

/// One part of the body of a quantifier that binds `k`.
enum Part<'r> {
    /// `k in arg_keys(Qs)`.
    Key(&'r TypePackArgument),
    /// `k == n`.
    Position(u64),
    /// `Qs[k] == Rs[k]`.
    Same(&'r TypePackArgument, &'r TypePackArgument),
}

/// What the instances make of a part, over all keys of a pack.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Verdict {
    /// It holds in each.
    Always,
    /// It holds in none.
    Never,
    /// The bounds admit an instance in which it does not hold.
    Sometimes,
}

/// What the closed list says of `condition`, a `requires` whose packs `given`
/// reads and whose parts at `stated` the caller states too. `None` where it
/// says nothing and the general reader is to be asked; `Some(None)` where the
/// condition is listed and is not known to hold.
pub(super) fn listed<'r>(
    program: &'r Program,
    condition: &SourceUse,
    stated: &'r [Site],
    (packs, given): (&'r [(Location, &'r TypePackArgument)], &'r Given<'r>),
    arguments: &'r [(Location, &'r Argument)],
) -> Option<Option<bool>> {
    // With no pack of a caller's, each key and each type is the instance's.
    if !packs.iter().any(|(_, pack)| forwards(pack)) {
        return None;
    }
    let reader = Reader {
        program,
        stated,
        packs,
        given,
        arguments,
    };
    match reader.verdict(condition, None, false)? {
        Verdict::Never => return Some(Some(false)),
        Verdict::Always => return Some(Some(true)),
        Verdict::Sometimes => {}
    }
    // The bounds say which instances there are only where the caller's
    // `requires` says nothing of its packs.
    let mut sources = packs
        .iter()
        .flat_map(|(_, pack)| sources(pack, &pack.types));
    sources
        .all(|source| only_bounded(program, source))
        .then_some(None)
}

/// Whether a pack of the caller's is among the types of `pack`.
fn forwards(pack: &TypePackArgument) -> bool {
    !pack.tuple_sources.is_empty() || pack.forwarded_from.is_some()
}

/// The packs of the caller's among `types`, entries of `pack`.
fn sources<'t>(
    pack: &'t TypePackArgument,
    types: &'t [Type],
) -> impl Iterator<Item = Location> + 't {
    types.iter().filter_map(|ty| pack.element_source(ty).0)
}

struct Reader<'r> {
    program: &'r Program,
    stated: &'r [Site],
    packs: &'r [(Location, &'r TypePackArgument)],
    given: &'r Given<'r>,
    arguments: &'r [(Location, &'r Argument)],
}

impl<'r> Reader<'r> {
    /// GEN-7c: apart from known true integer equalities, only quantifiers
    /// are listed outside an `each`, and only parts over its key inside it.
    /// Even a stated part must be listed.
    fn verdict(
        &self,
        node: &SourceUse,
        binding: Option<(Location, &'r TypePackArgument)>,
        stated: bool,
    ) -> Option<Verdict> {
        let node = &node.condition_term();
        let stated = stated || self.stated.contains(&node.site());
        if node.predicate() == Some(Predicate::And) {
            let (left, right) = node.predicate_pair()?;
            // Even after Never, an unlisted right side gives the whole
            // condition back to the general reader.
            let left = self.verdict(&left, binding, stated)?;
            let right = self.verdict(&right, binding, stated)?;
            return Some(match (left, right) {
                (Verdict::Never, _) | (_, Verdict::Never) => Verdict::Never,
                (Verdict::Sometimes, _) | (_, Verdict::Sometimes) => Verdict::Sometimes,
                _ => Verdict::Always,
            });
        }
        if node.predicate() == Some(Predicate::Equal) {
            let (left, right) = node.predicate_pair()?;
            let (left, right) = (left.ungrouped(), right.ungrouped());
            if self.matches_integer(&left, &right) || self.matches_integer(&right, &left) {
                return Some(Verdict::Always);
            }
        }
        if let Some((bound, over)) = binding {
            let part = self.part(node, bound)?;
            return if stated {
                Some(Verdict::Always)
            } else {
                self.judge(&part, over)
            };
        }
        if node.quantifier() != Some(CollectionMode::All) {
            return None;
        }
        let over = self.keys_of(&node.iteration_domain()?)?;
        let name = node.quantifier_name()?;
        let bound = Location::new(node.view().at().file, name.span);
        self.verdict(&node.iteration_body()?, Some((bound, over)), stated)
    }

    /// GEN-2d: use the argument at this call, including a default. Look it
    /// up by declaration so a key with the same name cannot stand for it.
    fn matches_integer(&self, name: &SourceUse, literal: &SourceUse) -> bool {
        let Some(number) = literal.whole_number() else {
            return false;
        };
        let Some(at) = self.local(name) else {
            return false;
        };
        let Some((_, Argument::Constant(argument))) = self
            .arguments
            .iter()
            .find(|(parameter, _)| *parameter == at)
        else {
            return false;
        };
        matches!(argument.value, ConstantValue::Int(value) if u64::try_from(value) == Ok(number))
    }

    /// `node` as one of the listed parts over the key bound at `bound`.
    fn part(&self, node: &SourceUse, bound: Location) -> Option<Part<'r>> {
        let (left, right) = node.predicate_pair()?;
        let (left, right) = (left.ungrouped(), right.ungrouped());
        let key = |operand: &SourceUse| {
            operand.is_name() && !operand.qualified() && self.local(operand) == Some(bound)
        };
        match node.predicate()? {
            Predicate::Membership if key(&left) => Some(Part::Key(self.keys_of(&right)?)),
            Predicate::Equal if key(&left) => Some(Part::Position(right.whole_number()?)),
            Predicate::Equal if key(&right) => Some(Part::Position(left.whole_number()?)),
            Predicate::Equal => Some(Part::Same(
                self.member_of(&left, bound)?,
                self.member_of(&right, bound)?,
            )),
            _ => None,
        }
    }

    /// Where the name that `node` refers to is declared, for a local one.
    fn local(&self, node: &SourceUse) -> Option<Location> {
        match self.program.binding_of(node.owner, node.used)? {
            Binding::Local { at, .. } => Some(*at),
            _ => None,
        }
    }

    /// The pack that `node`, an `arg_keys(Ps)`, is of.
    fn keys_of(&self, node: &SourceUse) -> Option<&'r TypePackArgument> {
        let (view, name) = pack_view(node.clone())?;
        if view.bare_name() != Some("arg_keys") {
            return None;
        }
        self.plain(self.local(&name)?, (self.given)(&view, &name)?)
    }

    /// The pack that `node`, a bare `Ps[k]` with `k` bound at `bound`, is of.
    fn member_of(&self, node: &SourceUse, bound: Location) -> Option<&'r TypePackArgument> {
        let read = self.program.written_of(node.owner, node.used)?;
        let Type::PackMember {
            pack,
            key:
                Constant {
                    value: ConstantValue::Parameter { at, .. },
                    ..
                },
            ..
        } = &read.ty
        else {
            return None;
        };
        let given = self.packs.iter().find(|(of, _)| of == pack)?.1;
        (*at == bound).then(|| self.plain(*pack, given))?
    }

    /// `pack`, given for the callee's at `at`, where each entry is one type or
    /// a bare pack of the caller's with bounds, there is an entry, and the
    /// keys are the positions, in the caller's packs too.
    fn plain(&self, at: Location, pack: &'r TypePackArgument) -> Option<&'r TypePackArgument> {
        let numbered = |(position, key): (usize, &PackKey)| *key == PackKey::Position(position);
        let entry = |ty: &Type| match (pack.element_source(ty).0, ty) {
            (Some(source), Type::Parameter { .. }) => {
                pack_lengths(self.program, source).is_some() && !keyed_by_name(self.program, source)
            }
            (None, Type::Parameter { at, .. }) => !self.program.is_type_pack(*at),
            (Some(_), _) | (None, Type::Expansion { .. }) => false,
            (None, _) => true,
        };
        let plain = !pack.types.is_empty()
            && pack.types.len() == pack.keys.len()
            && pack.keys.iter().enumerate().all(numbered)
            && !pack.infer_from_arguments
            && pack.reflected.is_none()
            && (pack.forwarded_from.is_none() || pack.holds_its_source())
            && pack.types.iter().all(entry)
            && !keyed_by_name(self.program, at);
        plain.then_some(pack)
    }

    /// What the instances make of `part` for the keys of `over`, `0` to the
    /// last. `None` where that is not told.
    fn judge(&self, part: &Part<'r>, over: &TypePackArgument) -> Option<Verdict> {
        let keys = Count::of(over, &over.types);
        let program = self.program;
        let verdict = |always, never| match (always, never) {
            (true, _) => Verdict::Always,
            (_, true) => Verdict::Never,
            _ => Verdict::Sometimes,
        };
        Some(match part {
            Part::Key(of) => {
                let of = Count::of(of, &of.types);
                let always = of.covers(program, &keys);
                verdict(always, keys.covers(program, &of.and_one()))
            }
            Part::Position(position) => {
                // Only a pack of the key `0` alone, or of none, has no other.
                let most = Count::exactly(u64::from(*position == 0));
                let always = most.covers(program, &keys);
                verdict(always, keys.covers(program, &most.and_one()))
            }
            Part::Same(left, right) => {
                // Each entry that is alike in both, after others that are, is
                // the same types under the same keys in each instance.
                let pairs = left.types.iter().zip(&right.types);
                let alike = pairs.take_while(|(left, right)| left == right && whole(left));
                let shared = Count::of(left, &left.types[..alike.count()]);
                (shared.covers(program, &keys)).then_some(Verdict::Always)?
            }
        })
    }
}

/// How many types a list of entries stands for: so many, and those of the
/// caller's packs in it.
struct Count {
    fixed: u64,
    sources: Vec<Location>,
}

impl Count {
    fn of(pack: &TypePackArgument, types: &[Type]) -> Self {
        let sources: Vec<_> = sources(pack, types).collect();
        Self {
            fixed: (types.len() - sources.len()) as u64,
            sources,
        }
    }

    fn exactly(fixed: u64) -> Self {
        Self {
            fixed,
            sources: Vec::new(),
        }
    }

    fn and_one(mut self) -> Self {
        self.fixed = self.fixed.saturating_add(1);
        self
    }

    /// Whether this is no less than `other` in every instance.
    fn covers(&self, program: &Program, other: &Self) -> bool {
        let bounds = |at: &Location| pack_lengths(program, *at).unwrap_or((0, None));
        let mut most = Some(other.fixed);
        let mut own = self.sources.clone();
        for source in &other.sources {
            // A pack that both hold has one length in an instance.
            if let Some(shared) = own.iter().position(|at| at == source) {
                own.swap_remove(shared);
            } else {
                most = most
                    .zip(bounds(source).1)
                    .and_then(|(sum, of)| sum.checked_add(of));
            }
        }
        let fewest = (own.iter()).fold(self.fixed, |sum, at| sum.saturating_add(bounds(at).0));
        most.is_some_and(|most| fewest >= most)
    }
}
