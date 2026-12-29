//! Key membership and quantifiers over `arg_keys(Ts)` (GEN-17c, GEN-10a). Part of
//! the `requires` checks ([`super`]): what is known of the keys of a pack
//! that holds a pack of the caller's, by its bounds and by what the
//! caller's own `requires` states (GEN-7c, GEN-10).

use super::{
    Condition, ConstraintKey, PackScope, after_unresolved, conjoined_terms, constraint_constant,
    constraint_key, guaranteed_member, holds_with_packs, pack_view,
};
use crate::body::operators::{BinaryOperator, UnaryOperator};
use crate::body::terms::{CollectionMode, CoreName, Head, Operand, Predicate, Term};
use crate::declared::same_type;
use crate::hir::{PackKey, TypePackArgument};
use crate::program::Binding;
use crate::types::{Argument, Constant, ConstantValue, Pack, Signature, Type};
use crate::values::dependent_packs::reads_names;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::pack_lengths::{keyed_by_name, pack_lengths};
use crate::values::read_state::PackEntry;
use crate::values::shared_packs::reflected_widths;
use crate::values::{BOOL, SourceUse, Typer};
use hgl_diagnostics::Location;

/// What a declaration says of the entries of a type pack of its own.
#[derive(Default)]
pub(super) struct StatedPack {
    /// The fewest types it takes.
    fewest: u64,
    /// The most it takes, where there is a most.
    most: Option<u64>,
    /// Whether an entry may be under a name.
    named: bool,
    /// Each constant key the `requires` states, and whether it has it.
    keys: Vec<(PackKey, bool)>,
}

impl StatedPack {
    /// GEN-10a: every admitted width is zero.
    pub(super) fn is_empty(&self) -> bool {
        self.most == Some(0)
    }
}

/// The key that a constant is: a `str`, or an `i64` that is no less than 0
/// (GEN-17a).
fn pack_key(value: &ConstantValue) -> Option<PackKey> {
    match value {
        ConstantValue::Str(name) => Some(PackKey::Name(name.clone())),
        ConstantValue::Int(position) => usize::try_from(*position).ok().map(PackKey::Position),
        _ => None,
    }
}

/// GEN-17a: whether a call of `signature` may give the type pack at `pack`
/// entries under names: a named pack takes it, or a function type reads it.
pub(super) fn takes_names(signature: &Signature, pack: Location) -> bool {
    signature.parameters.iter().any(|parameter| {
        parameter.pack == Some(Pack::Named)
            && parameter
                .type_pack(&signature.generics)
                .is_some_and(|index| signature.generics[index].at == pack)
            || reads_names(&parameter.ty, pack)
    })
}

/// Whether no entry of `pack` stands for a pack of the caller's.
fn exact(pack: &TypePackArgument) -> bool {
    pack.types
        .iter()
        .all(|ty| pack.element_source(ty).0.is_none())
}

/// GEN-17c: whether `pack` has `key`. An entry that is the marker of a pack
/// of the caller's stands for as many types as that one takes, which `caller`
/// says: a position that only some of those lengths reach is not told
/// (GEN-10). `names` is whether the pack's entries may be under names that a
/// function or a named pack of the call gives.
pub(super) fn has_key(
    pack: &TypePackArgument,
    key: &ConstantValue,
    names: bool,
    caller: &dyn Fn(Location) -> StatedPack,
) -> Option<bool> {
    if exact(pack) {
        return Some(pack.member(key).is_some());
    }
    let Some(key) = pack_key(key) else {
        return Some(false);
    };
    let (mut fewest, mut most) = (0u64, Some(0u64));
    for ty in &pack.types {
        let (low, high) = match pack.element_source(ty).0 {
            Some(source) => {
                let source = caller(source);
                (source.fewest, source.most)
            }
            None => (1, Some(1)),
        };
        fewest = fewest.saturating_add(low);
        most = most.zip(high).map(|(most, high)| most.saturating_add(high));
    }
    // GEN-32 (proposed): the call gave each of the types its key.
    if pack.keys_from_arguments {
        return Some(pack.keys.contains(&key));
    }
    // A pack with no entry has no key, by name or by position.
    if most == Some(0) {
        return Some(false);
    }
    if let PackKey::Position(position) = key
        && most.is_some_and(|most| position as u64 >= most)
    {
        return Some(false);
    }
    if !names {
        return match key {
            PackKey::Position(position) => ((position as u64) < fewest).then_some(true),
            PackKey::Name(_) => Some(false),
        };
    }
    // The caller's pack whole, given on with its names: `need(rest, f)`.
    let source = pack.forwarded_from.filter(|_| pack.keys_forwarded)?;
    let source = caller(source);
    let stated = source.keys.iter().find(|(stated, _)| *stated == key);
    // Where the keys stated are as many as its entries, it has no other.
    let all = most.is_some_and(|most| present(&source.keys).count() as u64 >= most);
    stated.map(|(_, has)| *has).or(all.then_some(false))
}

/// Each key that `keys` states a pack has, once.
fn present(keys: &[(PackKey, bool)]) -> impl Iterator<Item = &PackKey> {
    let earlier = |at: usize, key: &PackKey| keys[..at].iter().any(|(own, has)| *has && own == key);
    let stated = keys.iter().enumerate().filter(|(_, (_, has))| *has);
    stated.filter_map(move |(at, (key, _))| (!earlier(at, key)).then_some(key))
}

impl Typer<'_> {
    /// FN-19: a spread retains its keys where no entry can be
    /// consumed by another slot.
    pub(in crate::values) fn spread_keys_avoid_slots(
        &self,
        source: Location,
        slots: &[crate::values::slots::Slot<'_>],
        assigned: &[crate::values::slots::Assigned],
        receiver: usize,
    ) -> bool {
        let source = self.stated_pack(source);
        let known_names = present(&source.keys)
            .filter(|key| matches!(key, PackKey::Name(_)))
            .count() as u64;
        let all_named = source.most.is_some_and(|most| known_names >= most);
        // GEN-17a: the position of an unnamed entry is below the width.
        // Count distinct exclusions instead of walking a potentially large bound.
        let no_positions = all_named
            || source.most.is_some_and(|most| {
                let excluded: std::collections::HashSet<_> = source
                    .keys
                    .iter()
                    .filter_map(|(key, has)| match key {
                        PackKey::Position(at) if !has && (*at as u64) < most => Some(*at),
                        _ => None,
                    })
                    .collect();
                excluded.len() as u64 == most
            });
        slots
            .iter()
            .enumerate()
            .all(|(index, slot)| match slot.pack {
                Some(Pack::Named) => index == receiver,
                Some(Pack::Positional) => no_positions,
                None if assigned.iter().any(|entry| entry.slot == Some(index)) => true,
                None => {
                    let has_name = source.keys.iter().find_map(|(key, has)| {
                        matches!(key, PackKey::Name(name) if name == slot.name).then_some(*has)
                    });
                    (no_positions || slot.configuration) && !has_name.unwrap_or(!all_named)
                }
            })
    }

    /// GEN-17: whether an admission read already has evidence for a key.
    pub(in crate::values) fn admission_has_pack_key(&self, member: &Type, guards: usize) -> bool {
        let Type::PackMember {
            pack,
            key,
            by_position,
            ..
        } = member
        else {
            return false;
        };
        let pack = *pack;
        let signature = self.env.signature;
        signature
            .parameters
            .iter()
            .map(|parameter| &parameter.ty)
            .chain(&signature.result)
            .any(|ty| ty.any_part(&|part| same_type(part, member) == Some(true), &|_| false))
            // A minimum length proves positions in a tuple or a positional pack.
            || guaranteed_member(self.env.program, pack, key, *by_position)
                && (*by_position || !keyed_by_name(self.env.program, pack))
            || pack_key(&key.value)
                .is_some_and(|key| self.stated_pack(pack).keys.contains(&(key, true)))
            || self.flow.admission_guards()[..guards]
                .iter()
                .any(|(guard, selected)| {
                    self.guard_establishes_key(guard, *selected, pack, &key.value)
                })
    }

    /// CTRL-16: a selected Boolean arm can establish the key its guard tests.
    fn guard_establishes_key(
        &self,
        guard: &SourceUse,
        selected: bool,
        pack: Location,
        key: &ConstantValue,
    ) -> bool {
        let guard = guard.ungrouped();
        if let Some((short, left, right)) = guard.value_connective() {
            let holds = |part| self.guard_establishes_key(part, selected, pack, key);
            return if selected == short {
                holds(&left) && holds(&right)
            } else {
                holds(&left) || holds(&right)
            };
        }
        match guard.term() {
            Term::Apply {
                head: Head::Identity(CoreName::Unary(UnaryOperator::Not)),
                ..
            } => guard
                .operand(Operand::Sole)
                .is_some_and(|inner| self.guard_establishes_key(&inner, !selected, pack, key)),
            Term::Apply {
                head:
                    Head::Identity(CoreName::Binary(
                        operator @ (BinaryOperator::Equal | BinaryOperator::NotEqual),
                    )),
                ..
            } => {
                let equal = selected == (*operator == BinaryOperator::Equal);
                [
                    (Operand::Left, Operand::Right),
                    (Operand::Right, Operand::Left),
                ]
                .into_iter()
                .any(|(constant, inner)| {
                    let Some(constant) = guard.operand(constant) else {
                        return false;
                    };
                    let Ok(ConstantValue::Bool(value)) =
                        self.source_constant(&constant.ungrouped(), Some(&BOOL))
                    else {
                        return false;
                    };
                    guard.operand(inner).is_some_and(|inner| {
                        self.guard_establishes_key(&inner, equal == value, pack, key)
                    })
                })
            }
            _ => {
                selected
                    && self
                        .tested_guard_key(&guard, pack)
                        .is_some_and(|tested| tested.same(key) == Some(true))
            }
        }
    }

    /// GEN-17c: a value membership guard stores the pack in the synthesized
    /// domain's input. That domain has no written argument list.
    fn tested_guard_key(&self, guard: &SourceUse, pack: Location) -> Option<ConstantValue> {
        if guard.predicate() != Some(Predicate::Membership) {
            return None;
        }
        let (key, domain) = guard.predicate_pair()?;
        let subject = domain.view().entries().next()?.ungrouped();
        let binding = self.env.program.binding_of(subject.owner, subject.used)?;
        if !matches!(binding, Binding::Local { at, .. } if *at == pack) {
            return None;
        }
        self.source_constant(&key.ungrouped(), None).ok()
    }

    /// What the declaration of the body says of `pack`, a type pack of its
    /// own: its bounds (GEN-10), those of a function type that reads it
    /// (GEN-17), and the keys that the `requires` states it has or has not
    /// (GEN-7c, GEN-17c).
    pub(super) fn stated_pack(&self, pack: Location) -> StatedPack {
        let program = self.env.program;
        let signature = self.env.signature;
        let declared = pack_lengths(program, pack).unwrap_or((0, None));
        let (fewest, most) = reflected_widths(signature, pack, declared);
        let mut stated = StatedPack {
            fewest,
            most,
            named: takes_names(signature, pack),
            keys: Vec::new(),
        };
        let Some(own) = self.env.declaration.written_condition(program) else {
            return stated;
        };
        let mut conjuncts = Vec::new();
        conjoined_terms(
            &own,
            &|node| node.predicate() != Some(Predicate::And),
            &mut conjuncts,
        );
        for node in conjuncts {
            let Some((node, negated)) = peel_negation(node) else {
                continue;
            };
            let key = self
                .quantified_key(&node, pack)
                .or_else(|| self.stated_key(&node, pack).map(|key| (key, true)));
            stated
                .keys
                .extend(key.map(|(key, present)| (key, present != negated)));
        }
        // Each key is an entry of its own. A position counts the entries
        // before it, those under names too where a function has them.
        let mut entries = present(&stated.keys).count() as u64;
        for (key, has) in &stated.keys {
            if let PackKey::Position(at) = key {
                let at = *at as u64;
                if *has {
                    entries = entries.max(at.saturating_add(1));
                } else if !stated.named {
                    // An entry under a name has no position, so a pack that
                    // may have one can be longer than its positions.
                    stated.most = stated.most.into_iter().chain([at]).min();
                }
            }
        }
        stated.fewest = stated.fewest.max(entries);
        stated
    }

    /// GEN-10a, GEN-17c: a singleton key test supplies membership evidence.
    fn quantified_key(&self, node: &SourceUse, pack: Location) -> Option<(PackKey, bool)> {
        let view = self.view_of(node.iteration_domain()?, pack)?;
        if view.bare_name() != Some("arg_keys") {
            return None;
        }
        let (operand, present) = quantified_operand(node)?;
        let key = pack_key(&self.source_constant(&operand, None).ok()?)?;
        Some((key, present))
    }

    /// The key that `node` says is in `arg_keys` of the pack at `pack`.
    fn stated_key(&self, node: &SourceUse, pack: Location) -> Option<PackKey> {
        pack_key(&self.tested_key(node, pack)?)
    }

    /// The constant a membership test uses, including a symbolic key.
    fn tested_key(&self, node: &SourceUse, pack: Location) -> Option<ConstantValue> {
        if node.predicate() != Some(Predicate::Membership) {
            return None;
        }
        let (key, domain) = node.predicate_pair()?;
        if self.view_of(domain, pack)?.bare_name() != Some("arg_keys") {
            return None;
        }
        self.source_constant(&key.ungrouped(), None).ok()
    }

    /// The view that `domain` is of the pack at `pack`: `types(Us)` or
    /// `arg_keys(Us)`.
    fn view_of(&self, domain: SourceUse, pack: Location) -> Option<SourceUse> {
        let (view, name) = pack_view(domain)?;
        let binding = self.env.program.binding_of(name.owner, name.used)?;
        matches!(binding, Binding::Local { at, .. } if *at == pack).then_some(view)
    }
}

/// GEN-10a, GEN-17c: judge a quantifier over `arg_keys` using the
/// supplied keys and the enclosing bindings. A later pass may still
/// settle the verdict when a previous pass left it open (EXPR-6).
pub(super) fn keys_hold(
    node: &SourceUse,
    of: &Condition,
    scope: &PackScope<'_>,
    keys: &[ConstraintKey<'_>],
    pack_at: Option<Location>,
    pack: &TypePackArgument,
) -> Option<bool> {
    let existential = node.quantifier() == Some(CollectionMode::Any);
    let bound = node.quantifier_name()?;
    let body = node.iteration_body()?;
    let mut held = Some(!existential);
    let at = Location::new(scope.file, bound.span);
    let exact = exact(pack);
    // GEN-10a: an empty pack has no passes. For a mixed capture, keep
    // the representative keys aligned with the types used by projection.
    if !exact
        && !pack.keys_from_arguments
        && pack.types.iter().all(|ty| {
            pack.element_source(ty)
                .0
                .is_some_and(|source| (scope.caller_pack)(source).is_empty())
        })
    {
        return held;
    }
    if let Some((operand, present)) = quantified_operand(node) {
        let bound = constraint_key(&operand, keys);
        // GEN-17: a representative key cannot witness membership.
        if bound.is_some_and(|key| !key.exact) {
            return None;
        }
        if !exact
            && let Some(value @ (ConstantValue::Int(_) | ConstantValue::Str(_))) =
                constraint_constant(&operand, bound, of, Some(scope))
        {
            let names = (scope.takes_names)(pack);
            return has_key(pack, &value, names, scope.caller_pack).map(|has| has == present);
        }
    }
    let mut nested = keys.to_vec();
    for (position, key) in pack.keys.iter().enumerate() {
        let value = match key {
            PackKey::Name(name) => ConstantValue::Str(name.clone()),
            PackKey::Position(position) => ConstantValue::Int(i64::try_from(*position).ok()?),
        };
        nested.push(ConstraintKey {
            name: bound.text.as_ref(),
            at,
            argument: Argument::Constant(Constant {
                text: bound.text.as_ref().to_string(),
                value,
            }),
            // GEN-17: the pass's key names an entry of the pack, which
            // the nullable-tie replay reads as it reads the pack.
            entry: pack_at.map(|pack| PackEntry {
                name: at,
                pack,
                position,
                key: Some(key.clone()),
            }),
            exact,
        });
        // GEN-17: written operands such as Field<key> take this
        // pass's key before falling back to an enclosing type binding.
        let written = |operand: &SourceUse| {
            (scope.annotation)(operand, &nested).or_else(|| (of.annotation)(operand))
        };
        let here = Condition {
            annotation: &written,
            ..*of
        };
        let checked = after_unresolved(Some(scope), held.is_none(), || {
            holds_with_packs(&body, &here, Some(scope), &nested)
        });
        nested.pop();
        match checked {
            Some(value) if value == existential => return Some(value),
            Some(_) => {}
            None => held = None,
        }
    }
    held
}

/// GEN-10a, GEN-17c: `any k { k == x }` asks for membership and
/// `each k { k != x }` asks for absence, including over an empty pack.
fn quantified_operand(node: &SourceUse) -> Option<(SourceUse, bool)> {
    let present = match node.quantifier()? {
        CollectionMode::Any => true,
        CollectionMode::All => false,
        _ => return None,
    };
    let bound = node.quantifier_name()?;
    let name = bound.text.as_ref();
    let (compared, negated) = peel_negation(node.iteration_body()?)?;
    let equal = present != negated;
    let predicate = if equal {
        Predicate::Equal
    } else {
        Predicate::NotEqual
    };
    if compared.predicate() != Some(predicate) {
        return None;
    }
    let (left, right) = compared.predicate_pair()?;
    let (left, right) = (left.ungrouped(), right.ungrouped());
    let left_is_key = left.bare_name() == Some(name);
    let right_is_key = right.bare_name() == Some(name);
    let operand = match (left_is_key, right_is_key) {
        (true, false) => right,
        (false, true) => left,
        _ => return None,
    };
    let is_key = |part: SourceUse| part.bare_name() == Some(name);
    if operand.operations().any(is_key) {
        return None;
    }
    Some((operand, present))
}

/// GEN-15: read through groups and count negations by their parity.
fn peel_negation(node: SourceUse) -> Option<(SourceUse, bool)> {
    let mut node = node.condition_term();
    let mut negated = false;
    while node.predicate() == Some(Predicate::Not) {
        node = node.operand(Operand::Sole)?.condition_term();
        negated = !negated;
    }
    Some((node, negated))
}
