//! What a generic body's own `requires` says of a call the body makes
//! (GEN-7c), beyond the finite domains ([`super::finite`]): a condition the
//! callee states as the body does holds for everything the body admits,
//! and a trial the body's own condition excludes is not one it admits. Also
//! the relation `T is S` (GEN-3e), judged of a type of the body by the same
//! condition: what the body states of a T holds for the callee, and lets it
//! be given where an S is expected (GEN-7d).

mod entries;

pub(super) use entries::StatedEntry;

use super::equated::unwritten;
use super::fields::FieldCondition;
use super::options::{written_marks, written_options};
use super::pack_predicates::quantified_type;
use super::{
    Categories, FiniteDomains, StatedPack, StatedPart, Told, category_holds, conjoined_terms,
    field_view, forwarded_parameter, guaranteed_member, identity, named_operator, pack_view,
    required, required_of_body, requires_holds, strip_null_where_resolved,
};
use crate::body::TokenSite;
use crate::body::terms::{CollectionMode, Operand, Predicate};
use crate::constant::ConstantSubstitution;
use crate::constant::Scope;
use crate::declared::MemberTypes;
use crate::declared::{
    names_parameter, parents_above, same_type, substitute_with_members, substitute_within,
};
use crate::hir::{PackKey, TypePackArgument};
use crate::program::{Binding, LocalKind, Program};
use crate::types::{
    Argument, Constant, ConstantValue, GenericKind, GenericParameter, NamedKind, Type,
};
use crate::values::equal_types::EqualTypes;
use crate::values::fit::{abstract_struct, is_or_inherits, known_same, never_null, whole};
use crate::values::inference::unsaid;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::pack_lengths::{keyed_by_name, normalize_pack_members, pack_lengths};
use crate::values::read_flow::{StatedOf, Trial};
use crate::values::requirements::RequirementSource;
use crate::values::{SourceUse, Typer};
use hgl_diagnostics::Location;
use hgl_source::Span;
use std::borrow::Borrow;
use std::cell::RefCell;

/// The callee's side of a comparison: its generic parameters and what the
/// call gives each, with each quantifier's name as the body's own.
#[derive(Clone)]
struct Given<'g> {
    program: &'g Program,
    parameters: &'g [GenericParameter],
    generics: &'g [Argument],
    type_packs: &'g [TypePackArgument],
    names: Vec<(Location, Argument)>,
    /// Whether what is compared stands under no `!`, so that a condition that
    /// follows from the body's own will do. Under one the two have to be the same.
    follows: bool,
    /// A universal binder on the caller's side and the field it describes.
    field: Option<(Location, &'g Argument)>,
    /// The one entry of a callee's pack that a quantifier over its keys visits.
    entry: Option<KeyedEntry>,
}

/// GEN-17: the entry `Ts[k]` of the callee's pack, on a pass whose key `k` the
/// body does not know: the packs before it in the call shift its position.
#[derive(Clone)]
struct KeyedEntry {
    /// The callee's pack `Ts`.
    pack: Location,
    /// Where its quantifier binds `k`.
    key: Location,
    /// What the body calls the type of that entry.
    ty: Type,
}

impl KeyedEntry {
    /// Whether the member of `pack` under `key` is this entry.
    fn is(&self, pack: Location, key: &Constant) -> bool {
        pack == self.pack
            && matches!(key.value, ConstantValue::Parameter { at, .. } if at == self.key)
    }
}

/// Whether a `!` stands above a relation or a quantifier of `condition`.
fn negates(condition: &SourceUse) -> bool {
    let condition = condition.condition_term();
    match condition.predicate() {
        Some(Predicate::Not) => true,
        Some(Predicate::And | Predicate::Or) => condition.parts().any(|side| negates(&side)),
        _ => false,
    }
}

/// GEN-7c, GEN-36, GEN-39b.7: match the Boolean structure and relations of two
/// requirements. The caller supplies the scope of calls and operands.
pub(in crate::values) fn matching_condition(
    left: &SourceUse,
    right: &SourceUse,
    leaf: &dyn Fn(&SourceUse, &SourceUse) -> bool,
    term: &dyn Fn(&SourceUse, &SourceUse) -> bool,
) -> bool {
    let (predicate, left) = left.condition_term().matching_predicate();
    let (other, right) = right.condition_term().matching_predicate();
    if left.quantifier().is_some() || right.quantifier().is_some() {
        return left.quantifier() == right.quantifier() && leaf(&left, &right);
    }
    if predicate != other {
        return false;
    }
    let sides = |side| {
        left.operand(side)
            .zip(right.operand(side))
            .is_some_and(|(a, b)| matching_condition(&a, &b, leaf, term))
    };
    match predicate {
        Some(Predicate::Not) => sides(Operand::Sole),
        Some(Predicate::And | Predicate::Or) => sides(Operand::Left) && sides(Operand::Right),
        None | Some(Predicate::Call) => leaf(&left, &right),
        Some(relation) => {
            let either_order = matches!(relation, Predicate::Equal | Predicate::NotEqual);
            matching_sides(&left, &right, either_order, term)
        }
    }
}

/// Whether two relations have the same operands, an equality in either order.
fn matching_sides(
    left: &SourceUse,
    right: &SourceUse,
    either_order: bool,
    term: &dyn Fn(&SourceUse, &SourceUse) -> bool,
) -> bool {
    let (Some((a, b)), Some((c, d))) = (left.predicate_pair(), right.predicate_pair()) else {
        return false;
    };
    let same = |left: &SourceUse, right: &SourceUse| matching_term(left, right, term);
    same(&a, &c) && same(&b, &d) || either_order && same(&a, &d) && same(&b, &c)
}

/// GEN-16, GEN-40: two requirements of one operator as they are written, with
/// the same inputs, options and result. [`Typer::same_condition`] compares
/// what a body and its callee are given instead.
pub(in crate::values) fn matching_requirement(
    program: &Program,
    left: &SourceUse,
    right: &SourceUse,
    term: &dyn Fn(&SourceUse, &SourceUse) -> bool,
) -> bool {
    let inputs = |call: &SourceUse| call.requirement_operands().collect::<Vec<_>>();
    let options = |call: &SourceUse| {
        let mut options = written_options(call);
        options.sort_by(|(a, _), (b, _)| a.text.cmp(&b.text));
        options
    };
    let marks = |call: &SourceUse| {
        written_marks(call)
            .map(|mark| mark.map(|(mark, _)| mark))
            .collect::<Vec<_>>()
    };
    let named = named_operator(program, left);
    let (left_inputs, right_inputs) = (inputs(left), inputs(right));
    let (left_options, right_options) = (options(left), options(right));
    named.is_some()
        && named == named_operator(program, right)
        && left_inputs.len() == right_inputs.len()
        && left_inputs
            .iter()
            .zip(&right_inputs)
            .all(|(a, b)| matching_term(a, b, term))
        // GEN-16g: and the same modifiers before them.
        && marks(left) == marks(right)
        && left_options.len() == right_options.len()
        && left_options
            .iter()
            .zip(&right_options)
            .all(|((name, a), (other, b))| name.text == other.text && matching_term(a, b, term))
        && match (
            left.operand(Operand::Result),
            right.operand(Operand::Result),
        ) {
            (Some(a), Some(b)) => matching_term(&a, &b, term),
            (None, None) => true,
            _ => false,
        }
}

/// Sets match member by member. Categories do not depend on bindings.
fn matching_term(
    callee: &SourceUse,
    own: &SourceUse,
    term: &dyn Fn(&SourceUse, &SourceUse) -> bool,
) -> bool {
    if callee.constraint_set() && own.constraint_set() {
        let (members, own): (Vec<_>, Vec<_>) = (callee.parts().collect(), own.parts().collect());
        // GEN-3: order within a set is immaterial. Keep the linear
        // path for matching lists, then compare in both directions.
        let same = |a: &SourceUse, b: &SourceUse| matching_term(a, b, term);
        return members.len() == own.len()
            && (members.iter().zip(&own).all(|(a, b)| same(a, b))
                || members.iter().all(|a| own.iter().any(|b| same(a, b)))
                    && own.iter().all(|b| members.iter().any(|a| same(a, b))));
    }
    if callee.category_operand() && own.category_operand() {
        return super::Categories::written(callee) == super::Categories::written(own);
    }
    term(callee, own)
}

impl Given<'_> {
    fn map(&self) -> Vec<(Location, &Argument)> {
        let names = self.names.iter().map(|(at, name)| (*at, name));
        let own = self.parameters.iter().map(|generic| generic.at);
        own.zip(self.generics).chain(names).collect()
    }

    /// The body's own pack that the call gives the callee's pack at `pack`,
    /// whole and alone: the two then have the same types (GEN-10d).
    fn pack_given(&self, pack: Location) -> Option<Location> {
        let slot = self.parameters.iter().position(|slot| slot.at == pack)?;
        let given = (self.type_packs.iter()).find(|given| given.parameter == slot)?;
        match given.types.as_slice() {
            [ty @ Type::Parameter { .. }] => given.element_source(ty).0,
            _ => None,
        }
    }

    /// The same where the two have the same keys too, `0` to the last. A pack
    /// of named inputs can have names for keys (GEN-17, GEN-32), which a
    /// tuple of its types does not have.
    fn positional_pack_given(&self, pack: Location) -> Option<Location> {
        let source = self.pack_given(pack)?;
        let slot = self.parameters.iter().position(|slot| slot.at == pack)?;
        let given = (self.type_packs.iter()).find(|given| given.parameter == slot)?;
        // The names of its entries are given on with it (GEN-17a).
        if given.key_source == Some(source) {
            return Some(source);
        }
        let positional = (given.keys.iter()).all(|key| matches!(key, PackKey::Position(_)))
            && !keyed_by_name(self.program, pack)
            && !keyed_by_name(self.program, source);
        positional.then_some(source)
    }

    /// Whether the call gives a type for each generic parameter of the
    /// callee that `written` names, and each member that it names is one of
    /// a pack of the body's. One that is not given would stand in the type
    /// as the body's own, where a declaration calls itself.
    fn supplies(&self, written: &Type) -> bool {
        let slot = |at| self.parameters.iter().position(|slot| slot.at == at);
        let entry = |part: &Type| {
            matches!(part, Type::PackMember { pack, key, sequence: None, .. }
                if self.entry.as_ref().is_some_and(|entry| entry.is(*pack, key)))
        };
        // A key that the body does not know says nothing outside its entry.
        let unknown = |constant: &Constant| {
            (self.entry.as_ref()).is_some_and(|entry| constant.value.names_one_of(&[entry.key]))
        };
        !written.any_part_within(
            &|part| match part {
                Type::PackMember { .. } if entry(part) => false,
                Type::PackMember { pack, .. } => {
                    slot(*pack).is_some() && self.positional_pack_given(*pack).is_none()
                }
                Type::Parameter { at, .. } => slot(*at).is_some_and(|slot| {
                    matches!(self.parameters[slot].kind, GenericKind::Pack { .. })
                        || !matches!(self.generics.get(slot), Some(Argument::Type(_)))
                }),
                Type::Function(function) => (function.named_pack.as_ref())
                    .is_some_and(|reflected| slot(reflected.at).is_some()),
                _ => false,
            },
            &unknown,
            &|part| !entry(part),
        )
    }

    /// `ty`, written in the callee, with what the call gives in place, and
    /// each member of a pack passed on whole that of the body's pack.
    fn placed(&self, ty: &Type, own: &[GenericParameter]) -> Type {
        let map = self.map();
        let constant_at = |at| match map.iter().find(|(of, _)| *of == at)?.1 {
            Argument::Constant(constant) => Some(constant.value.clone()),
            _ => None,
        };
        // The key of the two quantifiers is one, by the name the body gives it.
        let named = |key: &Constant| {
            map.iter().find_map(|(at, given)| match given {
                Argument::Constant(given) if matches!(key.value, ConstantValue::Parameter { at: of, .. } if of == *at) => {
                    Some(given.clone())
                }
                _ => None,
            })
        };
        let member = |pack, _: &str, key: &Constant| {
            if let Some(entry) = self.entry.as_ref().filter(|entry| entry.is(pack, key)) {
                return Some(entry.ty.clone());
            }
            let pack = self.positional_pack_given(pack)?;
            Some(Type::PackMember {
                pack,
                name: own.iter().find(|generic| generic.at == pack)?.name.clone(),
                key: named(key).unwrap_or_else(|| Constant {
                    text: key.text.clone(),
                    value: key.value.substituted(&constant_at),
                }),
                by_position: false,
                sequence: None,
            })
        };
        let mut placed = substitute_with_members(ty, &map, &member, 1);
        crate::values::pack_lengths::normalize_pack_members(self.program, &mut placed);
        placed
    }
}

impl super::PackPredicate {
    /// GEN-7b, GEN-10: test just this entry. Giving the pack a made-up
    /// length would also settle unrelated predicates about other entries.
    pub(super) fn admits(
        &self,
        typer: &Typer<'_>,
        given: &[(Location, &Argument)],
        key: &Constant,
        by_position: bool,
        ty: &Type,
    ) -> bool {
        let program = typer.env.program;
        let argument = self.argument(ty, key);
        let mut bindings = given.to_vec();
        bindings.push((self.bound, &argument));
        // GEN-17a.1, GEN-17b.2: an explicit integer key is known even
        // for a pack that accepts names. GEN-17c, GEN-32: a tuple position
        // also identifies that key if the declaration requires it.
        let generics = &typer.env.signature.generics;
        let constants = match &key.value {
            ConstantValue::Str(_) => bindings.as_slice(),
            ConstantValue::Int(i)
                if *i >= 0 && (!by_position || typer.states_pack_key(self.pack, &key.value)) =>
            {
                bindings.as_slice()
            }
            _ => given,
        };
        let value_of = |name: &str| {
            let at = if name == self.name {
                self.bound
            } else {
                generics.iter().find(|g| g.name == name)?.at
            };
            match constants.iter().find(|(slot, _)| *slot == at)?.1 {
                Argument::Constant(value) if super::known_constant(&value.value) => {
                    Some(value.value.clone())
                }
                _ => None,
            }
        };
        let scope = Scope {
            program,
            file: typer.env.file,
            parameter: &|at| {
                if at == self.bound {
                    return crate::constant::given_type(program, &value_of(&self.name)?);
                }
                typer
                    .value_parameter(at)
                    .map(|ty| substitute_within(&ty, &bindings))
            },
            arguments: constants,
            type_packs: &[],
            present: &[],
            constants: &typer.constants,
        };
        let member = |pack, _: &str, index: &Constant| {
            (pack == self.pack && index.value.same(&key.value) == Some(true)).then(|| ty.clone())
        };
        let written = |node: &SourceUse| {
            if let Some(at) = super::queried_parameter(program, node)
                && let Some((_, Argument::Type(ty))) = given.iter().find(|(slot, _)| *slot == at)
            {
                return Some(ty.clone());
            }
            let read = program.written_of(node.owner, node.used)?;
            let projected =
                substitute_with_members(&read.ty, &bindings, &member, crate::declared::weight(ty));
            (whole(&projected) && !names_parameter(&projected)).then_some(projected)
        };
        // A named operation or an unresolved operand cannot exclude a trial.
        super::holds(
            &self.body,
            &super::Condition {
                program,
                stated: &[],
                value_of: &value_of,
                constant: &|node, name| {
                    let expected = crate::constant::given_type(program, &value_of(name)?);
                    crate::constant::read((node.owner, node.used), expected.as_ref(), &scope).ok()
                },
                compares: &|operator, (left, right), _| {
                    crate::constant::compares(
                        operator,
                        (left.owner, left.used),
                        (right.owner, right.used),
                        &scope,
                    )
                },
                type_of: &|_| None,
                declared: &|_| None,
                annotation: &written,
                callable: &|_| None,
                caller_type: &written,
                field_category: &|_, _| None,
                unvalued: &std::cell::Cell::new(None),
                open_alternatives: true,
            },
        ) != Some(false)
    }
}

/// The combinations a call in a generic body is judged for
/// ([`Typer::call_trials`]).
pub(in crate::values) struct CallTrials {
    /// The finite choices that the combinations are made of.
    pub(in crate::values) memberships: Vec<(Location, Vec<Argument>)>,
    /// Each combination left. More than the limit are for the caller to report.
    pub(in crate::values) trials: Vec<Vec<(Location, Argument)>>,
    /// Whether the connected parameters were left out because they have too
    /// many combinations. A trial that fails may then be one that the
    /// `requires` excludes, so the report names the limit instead.
    pub(in crate::values) past_limit: bool,
}

impl Typer<'_> {
    /// GEN-3b.5, GEN-7: the combinations to judge a call for. They include
    /// the parameters that the `requires` connects to the call's own, which
    /// can exclude a choice. The call's own choices are the whole proof where
    /// the connected parameters contradict each other, which supplies no
    /// evidence, or where they have more combinations than can be tried.
    pub(in crate::values) fn call_trials(
        &self,
        domains: &FiniteDomains,
        relevant: &[Location],
        dependencies: &[Location],
        forwarded_values: &[Location],
    ) -> CallTrials {
        let mut memberships =
            self.call_memberships(domains, relevant, dependencies, forwarded_values);
        let used = |(at, _): &(Location, Vec<Argument>)| {
            relevant.contains(at) || dependencies.contains(at)
        };
        // Count before listing any combination: a chain that is too long is
        // never enumerated.
        let past_limit = domains.past_limit(&memberships);
        if !past_limit {
            let trials = self.admitted_trials(domains, &memberships);
            // Connected parameters that have a combination of their own rule
            // out each choice of the call, as in
            // `T in {f64} && T != U && U == f64`.
            let decided = !trials.is_empty() || {
                let connected: Vec<_> = (memberships.iter())
                    .filter(|one| !used(one))
                    .cloned()
                    .collect();
                connected.is_empty() || !self.admitted_trials(domains, &connected).is_empty()
            };
            if decided {
                return CallTrials {
                    memberships,
                    trials,
                    past_limit,
                };
            }
        }
        memberships.retain(used);
        let trials = self.admitted_trials(domains, &memberships);
        CallTrials {
            memberships,
            trials,
            past_limit,
        }
    }

    /// GEN-3b.5, GEN-7: another parameter can exclude a choice without
    /// appearing in an operand, as U does in T != U. Independent conditions
    /// need not multiply the trials of this call.
    fn call_memberships(
        &self,
        domains: &FiniteDomains,
        relevant: &[Location],
        dependencies: &[Location],
        forwarded_values: &[Location],
    ) -> Vec<(Location, Vec<Argument>)> {
        let seeds = relevant.iter().chain(dependencies).copied();
        let related = match self.env.declaration.stated_condition(self.env.program) {
            Some(condition) => {
                // GEN-10h: the type of a loop's field is no parameter of the
                // declaration. What its conditions read can exclude it too.
                let mut seeds: Vec<_> = seeds.collect();
                for field in self.flow.fields() {
                    if let Type::Parameter { at: subject, .. } = &field.over
                        && seeds.contains(&field.at)
                    {
                        for fact in self.field_conditions(&condition, *subject) {
                            seeds.extend(fact.term.generic_reads(self.env.program));
                        }
                    }
                }
                self.related_parameters(&condition, &self.env.signature.generics, seeds)
            }
            None => seeds.collect(),
        };
        let mut memberships: Vec<_> = domains
            .parameter_memberships()
            .filter(|(at, choices)| {
                // GEN-3b.5: an empty domain supplies no evidence. Keep it
                // only for a parameter used directly by the call.
                related.contains(at) && (!choices.is_empty() || relevant.contains(at))
            })
            .map(|(at, choices)| (at, choices.to_vec()))
            .collect();
        // GEN-13b: a connected type(N) can rule out an operand type
        // even when the call never reads N. A value already gives its type.
        // GEN-7c: a callee receives a forwarded value symbolically.
        // Its type-only evidence is checked by stated_type_trials, including
        // the GEN-7 diagnostic when no stated type survives.
        for generic in &self.env.signature.generics {
            let at = generic.at;
            if !related.contains(&at)
                || forwarded_values.contains(&at)
                || generic.stated_types.is_none()
                || memberships.iter().any(|(slot, _)| *slot == at)
            {
                continue;
            }
            let GenericKind::Value(declared) = &generic.kind else {
                continue;
            };
            // GEN-3b.5, GEN-13b: an equality can already supply N.
            // A type-only trial would hide its value from other predicates.
            if let Some((_, value @ Argument::Constant(constant))) =
                self.flow.bound().iter().find(|(slot, _)| *slot == at)
                && super::known_constant(&constant.value)
            {
                memberships.push((at, vec![value.clone()]));
                continue;
            }
            let types = self
                .untyped_parameter_types(at)
                .into_iter()
                .filter(|ty| {
                    !whole(declared)
                        || names_parameter(declared)
                        || same_type(ty, declared) != Some(false)
                })
                .map(Argument::Type)
                .collect();
            memberships.push((at, types));
        }
        memberships
    }

    /// The combinations of `memberships` to judge a call for. More than the
    /// limit are left whole for the caller to report.
    pub(in crate::values) fn admitted_trials<V: Clone + Borrow<Argument>>(
        &self,
        domains: &FiniteDomains,
        memberships: &[(Location, Vec<V>)],
    ) -> Vec<Vec<(Location, V)>> {
        let mut trials = domains.ordinary_trials(memberships);
        if trials.len() <= crate::INSTANCES {
            trials.retain(|trial| self.admits_trial(trial));
            self.drop_impossible_arm_trials(&mut trials);
        }
        trials
    }

    /// GEN-3b.5, GEN-7c, GEN-7d: drop any trial that only survives because an
    /// alternative of an `||` leaves another parameter or `type(N)` no type.
    /// When every alternative is contradictory, keep the trials so a global
    /// contradiction supplies no vacuous evidence.
    fn drop_impossible_arm_trials<V: Borrow<Argument>>(
        &self,
        trials: &mut Vec<Vec<(Location, V)>>,
    ) {
        if trials.is_empty() {
            return;
        }
        let Some(condition) = self.env.declaration.stated_condition(self.env.program) else {
            return;
        };
        if !condition
            .operations()
            .any(|node| matches!(node.predicate(), Some(Predicate::Or | Predicate::Not)))
        {
            return;
        }
        let expanded = condition_arms(&condition);
        if !expanded.complete || expanded.arms.len() <= 1 {
            return;
        }
        let live: Vec<_> = expanded
            .arms
            .iter()
            .filter(|arm| !self.arm_contradictory(arm))
            .collect();
        if live.is_empty() || live.len() == expanded.arms.len() {
            return;
        }
        trials.retain(|trial| live.iter().any(|arm| self.admits_trial_in(trial, arm)));
    }

    /// Whether the body's own `requires` leaves `trial` open. GEN-7c: a
    /// call is judged for what the body admits, so not for the `i64` of
    /// `T in {i64, f64} && T != i64`. A named operator requirement is not
    /// told here: a module read later may add the candidate it asks for.
    pub(in crate::values) fn admits_trial<V: Borrow<Argument>>(
        &self,
        trial: &[(Location, V)],
    ) -> bool {
        self.admits_trial_in(trial, &[])
    }

    /// [`Self::admits_trial`] where the relations of `arm` hold too, one of
    /// [`condition_arms`].
    pub(in crate::values) fn admits_trial_in<V: Borrow<Argument>>(
        &self,
        trial: &[(Location, V)],
        arm: &[ArmTerm],
    ) -> bool {
        let program = self.env.program;
        let generics = &self.env.signature.generics;
        let own = program.modules.iter().enumerate().find_map(|(at, module)| {
            let declaration = module
                .declarations
                .iter()
                .position(|declared| declared.at == self.env.declaration.at)?;
            std::ptr::eq(module, self.env.module).then_some((at, declaration))
        });
        let Some(own) = own else {
            return true;
        };
        let selected = |at| {
            trial
                .iter()
                .find(|(slot, _)| *slot == at)
                .map(|(_, value)| value.borrow())
        };
        let mut value_types = Vec::new();
        let arguments: Vec<_> = generics
            .iter()
            .enumerate()
            .map(|(slot, generic)| {
                let given = selected(generic.at).or_else(|| {
                    self.flow
                        .bound()
                        .iter()
                        .find(|(at, _)| *at == generic.at)
                        .map(|(_, given)| given)
                });
                match (&generic.kind, given) {
                    // GEN-13b: a trial of type(N) does not bind N.
                    (GenericKind::Value(_), Some(Argument::Type(ty))) => {
                        value_types.push((slot, ty.clone()));
                        Argument::Constant(unsaid())
                    }
                    (_, Some(argument)) => argument.clone(),
                    (GenericKind::Value(_), None) => Argument::Constant(unsaid()),
                    (_, None) => Argument::Type(Type::Unknown),
                }
            })
            .collect();
        let map: Vec<_> = generics
            .iter()
            .map(|generic| generic.at)
            .zip(&arguments)
            .collect();
        let parameter = |at| {
            let generic = generics.iter().find(|generic| generic.at == at)?;
            match &generic.kind {
                GenericKind::Value(ty) => Some(substitute_within(ty, &map)),
                _ => None,
            }
        };
        let scope = Scope {
            program,
            file: self.env.file,
            parameter: &parameter,
            arguments: &map,
            type_packs: &[],
            present: &[],
            constants: &self.constants,
        };
        if declared_requirement(&scope, own, (&arguments, &[]), &value_types) == Some(false) {
            return false;
        }
        let given = (&arguments[..], &[][..]);
        if arm.iter().any(|(term, holds)| {
            declared_condition_with_field(&scope, own, given, (term, None), &value_types)
                == Some(!holds)
        }) {
            return false;
        }
        // GEN-10h: S itself may still be open. Its selected field has a
        // concrete trial type, so judge the each body with that type.
        for field in self.flow.fields() {
            let Type::Parameter { at: subject, .. } = &field.over else {
                continue;
            };
            let Some(Argument::Type(ty)) = selected(field.at) else {
                continue;
            };
            let Some(condition) = self.env.declaration.stated_condition(program) else {
                continue;
            };
            for fact in self.field_conditions(&condition, *subject) {
                if declared_condition_with_field(
                    &scope,
                    own,
                    (&arguments, &[]),
                    (&fact.term, Some((&fact.name, ty))),
                    &value_types,
                ) == Some(false)
                {
                    return false;
                }
            }
        }
        true
    }

    /// The parts of `condition`, the `requires` of `callee`, that the body's
    /// own `requires` settles, with `generics` in place. GEN-7c: one that it
    /// states as a conjunct holds for everything the body admits, and one
    /// whose opposite it states fails for everything.
    pub(in crate::values) fn stated_parts(
        &self,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[TypePackArgument]),
        condition: &SourceUse,
    ) -> Vec<StatedPart> {
        let mut stated = Vec::new();
        self.against_own(callee, (generics, type_packs), |own, conjuncts, given| {
            let mut left = vec![condition.condition_term()];
            while let Some(part) = left.pop() {
                // GEN-13: what the body states of the type of one value is
                // tried type by type ([`Typer::prove_stated_types`]).
                let of_a_value = part
                    .predicate_pair()
                    .is_some_and(|(a, b)| a.type_query_operand() != b.type_query_operand());
                if !of_a_value
                    && (conjuncts
                        .iter()
                        .any(|own| self.same_condition(&part, own, given))
                        || self.stated_for_field(&part, own, given)
                        || self.stated_by_projection(&part, given))
                {
                    stated.push((part.site(), true));
                } else if !of_a_value && self.stated_to_fail(&part, own, given) {
                    stated.push((part.site(), false));
                } else if matches!(
                    part.predicate(),
                    Some(Predicate::Not | Predicate::And | Predicate::Or)
                ) {
                    left.extend(part.parts().map(|side| side.condition_term()));
                }
            }
        });
        stated
    }

    /// Gives `read` the body's own `requires`, the conjuncts of it, and the
    /// callee's side of a comparison with them. Reads nothing where either
    /// declaration states no `requires`.
    fn against_own(
        &self,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[TypePackArgument]),
        read: impl FnOnce(&SourceUse, &[SourceUse], &Given<'_>),
    ) {
        let program = self.env.program;
        let slots = super::arguments_by_slot(program, callee, (generics, type_packs));
        let (generics, type_packs) = (&*slots.0, &*slots.1);
        let (Some((parameters, _)), Some(own)) = (
            required(program, callee),
            self.env.declaration.stated_condition(program),
        ) else {
            return;
        };
        if parameters.len() != generics.len() {
            return;
        }
        let mut conjuncts = Vec::new();
        conjoined_terms(
            &own,
            &|node| node.predicate() != Some(Predicate::And),
            &mut conjuncts,
        );
        let given = Given {
            program,
            parameters,
            generics,
            type_packs,
            names: Vec::new(),
            follows: true,
            field: None,
            entry: None,
        };
        read(&own, &conjuncts, &given);
    }

    /// GEN-7b, GEN-7c: whether `own`, the body's condition, states the
    /// opposite of `part`, a relation of the callee's: `N != 0` or
    /// `!(N == 0)` of `N == 0`. Each side of an `||` has to state it.
    fn stated_to_fail(&self, part: &SourceUse, own: &SourceUse, given: &Given<'_>) -> bool {
        if !part.relation() {
            return false;
        }
        // What only follows from the body's condition is not its opposite.
        let given = Given {
            follows: false,
            ..given.clone()
        };
        let opposite = |term: &SourceUse| {
            matches!(
                (part.predicate(), term.predicate()),
                (Some(Predicate::Equal), Some(Predicate::NotEqual))
                    | (Some(Predicate::NotEqual), Some(Predicate::Equal))
            ) && matching_sides(part, term, true, &|a, b| self.same_term(a, b, &given))
        };
        let said = said_by_sides(own, true, &|term, positive| {
            if self.same_condition(part, term, &given) {
                Some(positive)
            } else {
                opposite(term).then_some(!positive)
            }
        });
        said == Some(false)
    }

    /// GEN-7a, GEN-7c: the equality used during inference must also hold at
    /// admission. For V == list<W>, list<V> and list<list<W>> coincide.
    /// An `any` holds where its body does so for one element (GEN-10a).
    fn stated_by_projection(&self, part: &SourceUse, given: &Given<'_>) -> bool {
        if part.quantifier() == Some(CollectionMode::Any) {
            return self.any_by_projection(part, given) == Some(true);
        }
        if !matches!(
            part.predicate(),
            Some(Predicate::Equal | Predicate::Membership)
        ) {
            return false;
        }
        let placed = |node: &SourceUse| {
            let ty = &given.program.written_of(node.owner, node.used)?.ty;
            given
                .supplies(ty)
                .then(|| given.placed(ty, &self.env.signature.generics))
        };
        let same = |left: &Type, right: &Type| {
            (names_parameter(left) || names_parameter(right))
                && self.flow.equal_types().is_some_and(|equal| {
                    equal.projections([left, right]).any(|[a, b]| {
                        crate::values::quantifiers::known_type(&a)
                            && crate::values::quantifiers::known_type(&b)
                            && same_type(&a, &b) == Some(true)
                    })
                })
        };
        identity::one_type(part, placed, same) == Some(true)
    }

    /// [`Self::stated_by_projection`] of an `any` over one relation, whose
    /// elements are what the call gives. One that is not known proves nothing,
    /// and hides no other. A nested `any` is left to the ordinary passes: to
    /// walk every combination here would have no limit.
    fn any_by_projection(&self, any: &SourceUse, given: &Given<'_>) -> Option<bool> {
        let (name, body) = (any.quantifier_name()?, any.iteration_body()?);
        let body = body.condition_term();
        if !matches!(
            body.predicate(),
            Some(Predicate::Equal | Predicate::Membership)
        ) {
            return None;
        }
        let domain = any.iteration_domain()?;
        let pack = pack_view(domain.clone()).and_then(|(_, pack)| {
            let Binding::Local { at, .. } = given.program.binding_of(pack.owner, pack.used)? else {
                return None;
            };
            let slot = given.parameters.iter().position(|slot| slot.at == *at)?;
            let pack = (given.type_packs.iter()).find(|pack| pack.parameter == slot)?;
            Some((*at, pack))
        });
        // GEN-10a: a pack of the body's own that is passed on may be empty,
        // and then gives no element that could hold.
        let present = |ty: &Type| match ty {
            Type::Parameter { at, .. } | Type::Expansion { pack: at, .. } => {
                pack_lengths(given.program, *at).is_none() || self.given_pack(*at).fewest > 0
            }
            _ => true,
        };
        let guaranteed = |element: &Argument| match (element, pack) {
            (Argument::Type(ty), Some(_)) => present(ty),
            // A key may be that of an entry which only some instances have.
            (Argument::Constant(key), Some(pack)) => self.always_has_key(pack, &key.value),
            (Argument::NoResult, Some(_)) => false,
            (_, None) => true,
        };
        let found: Vec<_> = given.generics.iter().cloned().map(Some).collect();
        let (elements, _) = crate::values::quantifiers::view_elements_with_completeness(
            given.program,
            domain,
            &name.text,
            given.parameters,
            given.type_packs,
            &found,
        )?;
        let at = Location::new(any.view().at().file, name.span);
        Some(elements.into_iter().filter(guaranteed).any(|element| {
            let mut given = given.clone();
            given.names.push((at, element));
            self.stated_by_projection(&body, &given)
        }))
    }

    /// GEN-7c, GEN-10h: a directly stated predicate needs no finite
    /// domain. Replace only the binder of this loop's own subject.
    fn stated_for_field(&self, part: &SourceUse, own: &SourceUse, given: &Given<'_>) -> bool {
        self.flow.fields().iter().any(|field| {
            let Type::Parameter { at, .. } = &field.over else {
                return false;
            };
            let selected = Argument::Type(field.ty());
            self.field_conditions(own, *at).iter().any(|fact| {
                let placed = Given {
                    field: Some((fact.at(), &selected)),
                    ..given.clone()
                };
                self.same_condition(part, &fact.term, &placed)
            })
        })
    }

    /// Compare alternatives using the right arm's name for both field types.
    pub(super) fn same_field_condition(
        &self,
        left: &FieldCondition,
        right: &FieldCondition,
    ) -> bool {
        let ty = Type::Parameter {
            at: right.at(),
            name: right.name.text.to_string(),
        };
        let given = Given {
            program: self.env.program,
            parameters: &[],
            generics: &[],
            type_packs: &[],
            names: vec![(left.at(), Argument::Type(ty))],
            // The two arms have to state the same, neither only what follows.
            follows: false,
            field: None,
            entry: None,
        };
        self.same_condition(&left.term, &right.term, &given)
    }

    /// Whether `callee`, a condition of the callee, is `own`, one of the
    /// body's, by what the names, types and constants in them stand for.
    /// A named operator requirement is answered by the body's own (GEN-16).
    fn same_condition(&self, callee: &SourceUse, own: &SourceUse, given: &Given<'_>) -> bool {
        if given.follows && self.any_of_each(callee, own, given) {
            return true;
        }
        let given = &Given {
            follows: given.follows && !negates(callee),
            ..given.clone()
        };
        let same_leaf = |callee: &SourceUse, own: &SourceUse| {
            if callee.quantifier().is_some() {
                return self
                    .same_field_test(callee, own, given)
                    .or_else(|| self.same_pack_test(callee, own, given))
                    .unwrap_or(false);
            }
            // The pass of a quantifier over a pack has no answer to record:
            // an instance answers it for the types it has (GEN-7e).
            if callee.predicate() == Some(Predicate::Call) {
                return (!given.names.is_empty() || given.entry.is_some())
                    && self.same_requirement(callee, own, given);
            }
            self.same_value(callee, own, given).unwrap_or(false)
        };
        matching_condition(callee, own, &same_leaf, &|a, b| self.same_term(a, b, given))
    }

    /// GEN-7c, GEN-10a: what `each` states of a pack that has an entry in every
    /// instance holds for some entry, which is what `any` asks.
    fn any_of_each(&self, callee: &SourceUse, own: &SourceUse, given: &Given<'_>) -> bool {
        let (callee, own) = (callee.condition_term(), own.condition_term());
        let entry = || {
            let (_, pack) = pack_view(own.iteration_domain()?)?;
            match self.binding(&pack)? {
                Binding::Local { at, .. } => Some(self.given_pack(*at).fewest > 0),
                _ => None,
            }
        };
        callee.quantifier() == Some(CollectionMode::Any)
            && own.quantifier() == Some(CollectionMode::All)
            && entry() == Some(true)
            && (self.same_pack_test(&callee, &own, given) == Some(true)
                || self.witness_by_key(&callee, &own, given) == Some(true))
    }

    /// GEN-7c, GEN-10a: an equality to one literal can excuse at most
    /// one key. With two entries, another key must satisfy the other arm.
    fn witness_by_key(
        &self,
        callee: &SourceUse,
        own: &SourceUse,
        given: &Given<'_>,
    ) -> Option<bool> {
        let (view, pack) = pack_view(callee.iteration_domain()?)?;
        if self.binding(&view).is_some() || view.bare_name() != Some("types") {
            return None;
        }
        let Binding::Local { at, .. } = self.binding(&pack)? else {
            return None;
        };
        let source = given.pack_given(*at)?;
        let each = self.pack_predicate(own)?;
        if each.of_types || each.pack != source || self.given_pack(source).fewest < 2 {
            return None;
        }
        let body = each.body.condition_term();
        if body.predicate() != Some(Predicate::Or) {
            return None;
        }
        let (left, right) = body.predicate_pair()?;
        let except_one = |arm: &SourceUse| {
            let arm = arm.condition_term();
            if arm.predicate() != Some(Predicate::Equal) {
                return false;
            }
            let Some((a, b)) = arm.predicate_pair() else {
                return false;
            };
            [(&a, &b), (&b, &a)].into_iter().any(|(key, value)| {
                matches!(self.binding(key), Some(Binding::Local { at, .. }) if *at == each.bound)
                    && matches!(
                        self.source_constant(value, None),
                        Ok(ConstantValue::Int(_) | ConstantValue::Str(_))
                    )
            })
        };
        let other = if except_one(&left) {
            right
        } else if except_one(&right) {
            left
        } else {
            return None;
        };
        let bound = Location::new(callee.view().at().file, callee.quantifier_name()?.span);
        let member = Type::PackMember {
            pack: source,
            name: self
                .env
                .signature
                .generics
                .iter()
                .find(|p| p.at == source)?
                .name
                .clone(),
            key: Constant {
                text: each.name.clone(),
                value: ConstantValue::Parameter {
                    name: each.name,
                    at: each.bound,
                },
            },
            by_position: false,
            sequence: None,
        };
        let mut given = given.clone();
        given.names.push((bound, Argument::Type(member)));
        Some(self.same_condition(&callee.iteration_body()?, &other, &given))
    }

    /// GEN-10: two quantifiers over the fields of one type whose bodies are
    /// one condition of the field's type.
    fn same_field_test(
        &self,
        callee: &SourceUse,
        own: &SourceUse,
        given: &Given<'_>,
    ) -> Option<bool> {
        let (_, subject) = field_view(callee.iteration_domain()?)?;
        let (_, own_subject) = field_view(own.iteration_domain()?)?;
        let (subject, own_subject) = (self.type_name(&subject)?, self.type_name(&own_subject)?);
        let subject = substitute_within(&subject, &given.map());
        // GEN-10h: in a nested field_types(T), T denotes this pass's field.
        let own_subject = match given.field {
            Some(field) => substitute_within(&own_subject, &[field]),
            None => own_subject,
        };
        if same_type(&subject, &own_subject) != Some(true) {
            return Some(false);
        }
        let bound = |node: &SourceUse| {
            let name = node.quantifier_name()?;
            Some((
                Location::new(node.view().at().file, name.span),
                name.text.to_string(),
            ))
        };
        let ((at, _), (own_at, name)) = (bound(callee)?, bound(own)?);
        let mut given = given.clone();
        given
            .names
            .push((at, Argument::Type(Type::Parameter { name, at: own_at })));
        Some(self.same_condition(&callee.iteration_body()?, &own.iteration_body()?, &given))
    }

    /// GEN-10: two quantifiers over the types, or the keys, of a pack that
    /// the body passes on whole, whose bodies are one condition of each.
    fn same_pack_test(
        &self,
        callee: &SourceUse,
        own: &SourceUse,
        given: &Given<'_>,
    ) -> Option<bool> {
        let (view, pack) = pack_view(callee.iteration_domain()?)?;
        let (own_view, own_pack) = pack_view(own.iteration_domain()?)?;
        let local = |name: &SourceUse| match self.binding(name)? {
            Binding::Local { at, .. } => Some(*at),
            _ => None,
        };
        if self.binding(&view).is_some()
            || self.binding(&own_view).is_some()
            || view.bare_name() != own_view.bare_name()
        {
            return Some(false);
        }
        let (pack, by_key) = (local(&pack)?, view.bare_name() == Some("arg_keys"));
        let source = if by_key {
            given.positional_pack_given(pack)
        } else {
            given.pack_given(pack)
        };
        if source? != local(&own_pack)? {
            return Some(false);
        }
        self.same_bound_body(callee, own, given, by_key)
    }

    /// GEN-3, GEN-10a: repeated questions about the same reflected pack
    /// have one answer, even if they rename the bound entry.
    pub(super) fn same_reflected_predicate(&self, left: &SourceUse, right: &SourceUse) -> bool {
        let same =
            |a: &SourceUse, b: &SourceUse| crate::values::written::same_operand(a.view(), b.view());
        if left.quantifier().is_none() || left.quantifier() != right.quantifier() {
            return same(left, right);
        }
        let domain = |node: &SourceUse| pack_view(node.iteration_domain()?);
        let (Some((view, pack)), Some((other, source))) = (domain(left), domain(right)) else {
            return false;
        };
        if view.bare_name() != other.bare_name() || !same(&pack, &source) {
            return false;
        }
        if left.quantifier_name().map(|n| &n.text) == right.quantifier_name().map(|n| &n.text)
            && let Some((a, b)) = left.iteration_body().zip(right.iteration_body())
            && same(&a, &b)
        {
            return true;
        }
        let given = Given {
            program: self.env.program,
            parameters: &[],
            generics: &[],
            type_packs: &[],
            names: Vec::new(),
            follows: false,
            field: None,
            entry: None,
        };
        self.same_bound_body(left, right, &given, view.bare_name() == Some("arg_keys"))
            == Some(true)
    }

    fn same_bound_body(
        &self,
        callee: &SourceUse,
        own: &SourceUse,
        given: &Given<'_>,
        by_key: bool,
    ) -> Option<bool> {
        let bound = |node: &SourceUse| {
            let name = node.quantifier_name()?;
            let at = Location::new(node.view().at().file, name.span);
            Some((at, name.text.to_string()))
        };
        let ((at, _), (own_at, name)) = (bound(callee)?, bound(own)?);
        let one = if by_key {
            Argument::Constant(Constant {
                text: name.clone(),
                value: ConstantValue::Parameter { name, at: own_at },
            })
        } else {
            Argument::Type(Type::Parameter { name, at: own_at })
        };
        let mut given = given.clone();
        given.names.push((at, one));
        Some(self.same_condition(&callee.iteration_body()?, &own.iteration_body()?, &given))
    }

    /// GEN-16: two requirements of one operator, supplied alike. The callee
    /// may be of another module, `core` included.
    fn same_requirement(&self, callee: &SourceUse, own: &SourceUse, given: &Given<'_>) -> bool {
        let program = self.env.program;
        let written = |node: &SourceUse| Some(&program.written_of(node.owner, node.used)?.ty);
        let read = |call: &SourceUse, type_at: &dyn Fn(&Type) -> Option<Type>| {
            // GEN-16b.5: compare both statements without regard to phase.
            // Each instance selects the candidate allowed at its use.
            self.requirement_read(call, false, &|node| {
                type_at(written(node)?).map(strip_null_where_resolved)
            })
        };
        let generics = &self.env.signature.generics;
        let asked = read(callee, &|ty| {
            given.supplies(ty).then(|| given.placed(ty, generics))
        });
        let (Some(asked), Some(stated)) = (asked, read(own, &|ty| Some(ty.clone()))) else {
            return false;
        };
        let (operator, operands, result, asking) = asked;
        let (stated, own_operands, own_result, own_asking) = stated;
        let same =
            |(ty, own): (&Type, &Type)| whole(ty) && whole(own) && same_type(ty, own) == Some(true);
        operator == stated
            && asking == own_asking
            && asking.marks == own_asking.marks
            && operands.len() == own_operands.len()
            && operands.iter().zip(&own_operands).all(same)
            && match (&result, &own_result) {
                (Some(result), Some(own)) => same((result, own)),
                (None, None) => true,
                _ => false,
            }
    }

    /// The type a bare name of a generic parameter, or of a quantifier's
    /// field type, stands for.
    fn type_name(&self, node: &SourceUse) -> Option<Type> {
        let Binding::Local { at, .. } = self.binding(node)? else {
            return None;
        };
        Some(Type::Parameter {
            name: node.bare_name()?.to_string(),
            at: *at,
        })
    }

    /// Compare the types and constants in the two scopes of a relation.
    fn same_term(&self, callee: &SourceUse, own: &SourceUse, given: &Given<'_>) -> bool {
        // GEN-13: `type(N)` of one value is one type.
        if let (Some(callee), Some(own)) = (callee.queried_name(), own.queried_name()) {
            return self.same_value(&callee, &own, given).unwrap_or(false);
        }
        self.same_written_type(callee, own, given)
            .or_else(|| self.same_value(callee, own, given))
            .unwrap_or(false)
    }

    /// `None` where either is no type the call supplies whole.
    fn same_written_type(
        &self,
        callee: &SourceUse,
        own: &SourceUse,
        given: &Given<'_>,
    ) -> Option<bool> {
        let program = self.env.program;
        let written = &program.written_of(callee.owner, callee.used)?.ty;
        let own = &program.written_of(own.owner, own.used)?.ty;
        if !given.supplies(written) {
            return None;
        }
        let ty = given.placed(written, &self.env.signature.generics);
        let selected;
        let own = if let Some(field) = given.field {
            selected = substitute_within(own, &[field]);
            &selected
        } else {
            own
        };
        Some(whole(&ty) && whole(own) && same_type(&ty, own) == Some(true))
    }

    /// Whether two operands are one constant. A value the body passes on is
    /// the body's where both declare one type for it, or the callee none, so
    /// that no conversion comes between them (EXPR-5).
    fn same_value(&self, callee: &SourceUse, own: &SourceUse, given: &Given<'_>) -> Option<bool> {
        // The key that a quantifier over `arg_keys(Ps)` binds in each.
        if let Some(Binding::Local { at, .. }) = self.binding(callee)
            && let Some((_, Argument::Constant(key))) =
                given.names.iter().find(|(name, _)| name == at)
        {
            return Some(matches!(self.binding(own), Some(Binding::Local { at, .. })
                    if key.value.names_one_of(&[*at])));
        }
        // GEN-17: nor is the key of an entry beside others known to be the body's.
        if let (Some(entry), Some(Binding::Local { at, .. })) = (&given.entry, self.binding(callee))
            && *at == entry.key
        {
            return Some(false);
        }
        if let Some(at) = self.value_name(callee) {
            let slot = given.parameters.iter().position(|slot| slot.at == at)?;
            let passed = forwarded_parameter(&given.generics[slot])?;
            let mut generics = self.env.signature.generics.iter();
            let source = generics.find(|generic| generic.at == passed)?;
            let (GenericKind::Value(ty), GenericKind::Value(own_ty)) =
                (&given.parameters[slot].kind, &source.kind)
            else {
                return None;
            };
            let ty = substitute_within(ty, &given.map());
            // A bare `N` of the callee has the type of the value it is given.
            let one = ty.is_untold()
                || whole(&ty) && whole(own_ty) && same_type(&ty, own_ty) == Some(true);
            return Some(one && self.value_name(own) == Some(passed));
        }
        // TYPE-7: `.a` is read against the option it stands beside.
        if callee.view().implied() && own.view().implied() {
            return Some(crate::values::written::same_operand(
                callee.view(),
                own.view(),
            ));
        }
        let read = |node| self.source_constant(node, None).ok();
        let (value, own) = (read(callee)?, read(own)?);
        let parameters: Vec<_> = (given.parameters.iter().map(|slot| slot.at))
            .chain(given.entry.as_ref().map(|entry| entry.key))
            .collect();
        let settled = !matches!(value, ConstantValue::Type(_)) && !value.names_one_of(&parameters);
        Some(settled && value.same(&own) == Some(true))
    }

    /// The generic value parameter `node` names.
    fn value_name(&self, node: &SourceUse) -> Option<Location> {
        match self.binding(node)? {
            Binding::Local {
                at,
                kind: LocalKind::GenericParameter,
            } => Some(*at),
            _ => None,
        }
    }
}

impl Typer<'_> {
    /// GEN-3b.5, GEN-7d: borrow the parameter's type from each shared
    /// trial. Empty or incomplete trials prove nothing about its parents.
    pub(super) fn every_trial_type(
        trials: &[Trial],
        parameter: Location,
        admits: impl Fn(&Type) -> bool,
    ) -> bool {
        !trials.is_empty()
            && trials.len() <= crate::INSTANCES
            && trials.iter().all(|trial| {
                trial.iter().any(|(at, given)| {
                    *at == parameter && matches!(given.as_ref(), Argument::Type(ty) if admits(ty))
                })
            })
    }

    /// GEN-7d, GEN-3b.5: the types and values that the `requires` leaves for
    /// the parameters of the declaration being read, in each combination
    /// that it admits: one list for each group of parameters that its
    /// conjuncts relate. Empty where it bounds none, or where a group has
    /// more than can be tried: that proves nothing. `None` where a group has
    /// no combination left.
    pub(super) fn trials_stated(
        &self,
        domains: &FiniteDomains,
        equal: &EqualTypes,
    ) -> Option<Vec<Vec<Trial>>> {
        let Some(condition) = self.env.declaration.stated_condition(self.env.program) else {
            return Some(Vec::new());
        };
        if domains.contradictory() || self.denies_equal_types(&condition, equal) {
            return None;
        }
        let generics = &self.env.signature.generics;
        let mut links = self.parameter_links(&condition, generics);
        domains.link_trial_parameters(&mut links);
        let mut memberships = domains.shared_memberships();
        let mut groups = Vec::new();
        let mut too_many = false;
        // GEN-3b.5: each independent group must admit a combination.
        // Check them separately so their trial counts do not multiply.
        while let Some(&(seed, _)) = memberships.last() {
            let group = links.related([seed]);
            // extract_if moves this group out, leaving the others for later.
            let members: Vec<_> = memberships
                .extract_if(.., |(of, _)| group.contains(of))
                .collect();
            let trials = self.admitted_trials(domains, &members);
            if trials.is_empty() {
                return None;
            }
            if trials.len() > crate::INSTANCES {
                too_many = true;
            } else {
                groups.push(trials);
            }
        }
        Some(if too_many { Vec::new() } else { groups })
    }

    /// GEN-3b.5, GEN-7d.1: whether the types and values in `equal` make
    /// `condition` false. That rules out every combination, even without a
    /// finite domain.
    fn denies_equal_types(&self, condition: &SourceUse, equal: &EqualTypes) -> bool {
        let denied = |node: &SourceUse, positive: bool| {
            let written = |node: &SourceUse| {
                let ty = self.env.written_of(node.owner, node.used)?;
                whole(ty).then(|| ty.clone())
            };
            let same = |left: &Type, right: &Type| {
                equal.equates(
                    &Argument::Type(left.clone()),
                    &Argument::Type(right.clone()),
                )
            };
            let told = |answer: Option<bool>| answer == Some(!positive);
            if told(identity::one_type(node, written, same)) || told(self.one_value(node, equal)) {
                return Some(());
            }
            // A value relation has no type to project. Do not expand its
            // chain of equalities just to have one_type reject the subject.
            written(&node.predicate_pair()?.0)?;
            let named: Vec<_> = node.generic_reads(self.env.program).collect();
            let denied = equal.readings(named).any(|reading| {
                let map: Vec<_> = reading.iter().map(|(at, given)| (*at, given)).collect();
                // One too large to make is unknown, and proves nothing.
                let project = |node: &SourceUse| {
                    let ty = substitute_within(&written(node)?, &map);
                    whole(&ty).then(|| strip_null_where_resolved(ty))
                };
                told(identity::one_type(node, project, same))
            });
            denied.then_some(())
        };
        said_by_sides(condition, true, &denied).is_some()
    }

    /// TYPE-10, GEN-3b.5: what the relation `node` comes to where its left
    /// operand is one value by `equal` with the right, or with a member of the
    /// set.
    fn one_value(&self, node: &SourceUse, equal: &EqualTypes) -> Option<bool> {
        identity::one_and_the_same(node, |left, right| {
            (self.equal_constants(left, right))
                .is_some_and(|(one, other)| equal.equates(&unwritten(one), &unwritten(other)))
        })
    }

    /// GEN-3e, GEN-7d: the structs that the `requires` of the declaration
    /// being read says a type of its body is, or inherits from: under
    /// `T is S` S itself, and under a membership each that "every listed
    /// type that the rest of the `requires` does not rule out" is. Only a
    /// struct the condition names, or one above it, can be one.
    pub(super) fn structs_stated(&self) -> Vec<(StatedOf, Type)> {
        let program = self.env.program;
        let generics = &self.env.signature.generics;
        let mut found: Vec<(StatedOf, Type)> = Vec::new();
        let Some(condition) = self.env.declaration.stated_condition(program) else {
            return found;
        };
        let named = structs_named(program, &condition);
        if named.is_empty() {
            return found;
        }
        let domains = self.finite_domains();
        // GEN-3e, GEN-10: unrelated choices can repeat the same struct
        // in every trial. Share its arguments before forming the product.
        let trials = self.admitted_trials(&domains, &domains.shared_memberships());
        let listed = |at: Location, parent: &Type| {
            Self::every_trial_type(&trials, at, |ty| {
                is_or_inherits(program, ty, parent) == Some(true)
            })
        };
        // The type of a field has a name that no condition writes.
        let field = Type::Parameter {
            name: "_".to_string(),
            at: Location::new(condition.view().at().file, Span::empty(0)),
        };
        let types = generics
            .iter()
            .filter(|generic| matches!(generic.kind, GenericKind::Type | GenericKind::Plain));
        let mut subjects = Vec::new();
        for generic in types {
            subjects.push((StatedOf::Fields(generic.at), &field, Some(generic.at)));
        }
        let own = self.own_types(&condition);
        for ty in &own {
            subjects.push((StatedOf::Type(ty.clone()), ty, None));
        }
        // One subject represents the universal fact for a pack. Its
        // minimum may be large, so retain the fact once for all indices.
        for generic in generics {
            let Some((minimum, _)) = pack_lengths(program, generic.at) else {
                continue;
            };
            subjects.push((
                StatedOf::PackElements {
                    pack: generic.at,
                    minimum,
                    positional: !keyed_by_name(program, generic.at),
                },
                &field,
                None,
            ));
        }
        let questions = Questions::new(program);
        for (of, ty, fields_of) in subjects {
            for parent in &named {
                let known = |(known, above): &(StatedOf, Type)| {
                    *known == of && is_or_inherits(program, above, parent) == Some(true)
                };
                let subject = Subject {
                    program,
                    ty,
                    other: parent,
                    asked: Question::Inherits,
                    questions: &questions,
                    fields_of,
                    all_elements_of: match of {
                        StatedOf::PackElements { pack, .. } => Some(pack),
                        _ => None,
                    },
                    condition: &condition,
                };
                let holds = !found.iter().any(known)
                    && (questions.settle(&|| subject.said_by(&condition, true)) == Some(true)
                        || fields_of.is_none()
                            && matches!(ty, Type::Parameter { at, .. } if listed(*at, parent)));
                if holds {
                    found.push((of.clone(), parent.clone()));
                }
            }
        }
        found
    }
}

impl Typer<'_> {
    /// The types of the body that `condition` can speak of: each type
    /// parameter, and each member of a pack that the condition or the
    /// signature names, each once.
    fn own_types(&self, condition: &SourceUse) -> Vec<Type> {
        let signature = &self.env.signature;
        let found = RefCell::new(Vec::new());
        for generic in &signature.generics {
            if matches!(generic.kind, GenericKind::Type | GenericKind::Plain) {
                found.borrow_mut().push(Type::Parameter {
                    name: generic.name.clone(),
                    at: generic.at,
                });
            }
        }
        let members = |ty: &Type| {
            ty.any_part(
                &|part| {
                    if matches!(part, Type::PackMember { .. }) {
                        let mut member = part.clone();
                        normalize_pack_members(self.env.program, &mut member);
                        let mut found = found.borrow_mut();
                        if !found.contains(&member) {
                            found.push(member);
                        }
                    }
                    false
                },
                &|_| false,
            );
        };
        let parameters = signature.parameters.iter().map(|parameter| &parameter.ty);
        parameters.chain(&signature.result).for_each(members);
        for relation in condition.operations().filter(SourceUse::relation) {
            if let Some((left, right)) = relation.predicate_pair() {
                for operand in [left, right] {
                    let operand = operand.ungrouped();
                    if let Some(read) = self.env.program.written_of(operand.owner, operand.used) {
                        members(&read.ty);
                    }
                }
            }
        }
        found.into_inner()
    }
}

/// The structs that the relations of `condition` name, each once, then
/// those they inherit from.
fn structs_named(program: &Program, condition: &SourceUse) -> Vec<Type> {
    let mut found: Vec<Type> = Vec::new();
    let is_struct = |ty: &Type| {
        matches!(
            ty,
            Type::Named {
                kind: NamedKind::Struct,
                ..
            }
        )
    };
    for relation in condition.operations().filter(SourceUse::relation) {
        let Some((left, right)) = relation.predicate_pair() else {
            continue;
        };
        let right = right.ungrouped();
        let sides = if right.constraint_set() {
            right.parts().collect()
        } else {
            vec![left, right]
        };
        for side in sides {
            let side = side.ungrouped();
            if let Some(read) = program.written_of(side.owner, side.used)
                && is_struct(&read.ty)
                && !found.contains(&read.ty)
            {
                found.push(read.ty.clone());
            }
        }
    }
    // What is stated by one struct alone is stated of those above it.
    let named = if found.len() > 1 { found.len() } else { 0 };
    for index in 0..named {
        let named = found[index].clone();
        parents_above(program, &named, &mut |above| {
            if let Some(above) = above
                && is_struct(above)
                && !found.contains(above)
            {
                found.push(above.clone());
            }
            true
        });
    }
    found
}

/// What the equality or the membership `node` comes to for a type that names a
/// parameter of the caller, `of_caller` reading each operand: false where no
/// instance makes the two one type, and by a `T is S` that the caller states:
/// under `T is Flat` no T is a `Round` that inherits from `Shape` alone
/// (GEN-7c, condition 2).
pub(super) fn stated_equality(
    node: &SourceUse,
    program: &Program,
    of_caller: &dyn Fn(&SourceUse) -> Option<Type>,
) -> Option<bool> {
    let (left, right) = node.predicate_pair()?;
    let (left, right) = (left.ungrouped(), right.ungrouped());
    let symbolic = |operand: &SourceUse| of_caller(operand).filter(names_parameter);
    let is = |ty: &Type, other: &SourceUse| {
        let other = of_caller(other)?;
        // GEN-7c: no `list<U>` is an `i64`, whatever the instance gives U.
        if !identity::types_may_meet(ty, &other, &|at| program.is_type_pack(at)) {
            return Some(false);
        }
        (whole(&other) && !names_parameter(&other))
            .then(|| Questions::new(program).answer(ty, &other, Question::Equal))?
    };
    match node.predicate()? {
        relation @ (Predicate::Equal | Predicate::NotEqual) => {
            let same = match symbolic(&left) {
                Some(ty) => is(&ty, &right),
                None => is(&symbolic(&right)?, &left),
            }?;
            Some(same == (relation == Predicate::Equal))
        }
        Predicate::Membership if right.constraint_set() => {
            let ty = symbolic(&left)?;
            let mut held = Some(false);
            for member in right.parts() {
                match is(&ty, &member) {
                    Some(true) => return Some(true),
                    Some(false) => {}
                    None => held = None,
                }
            }
            held
        }
        _ => None,
    }
}

/// GEN-3e: whether `ty` is `parent`, or a struct that inherits from it. A type
/// that names a generic parameter of the caller is told by what the caller
/// states of it (GEN-7c). `None` where that does not say.
pub(super) fn is_or_inherits_as_stated(
    program: &Program,
    ty: &Type,
    parent: &Type,
) -> Option<bool> {
    let read = |ty: &Type| strip_null_where_resolved(ty.clone());
    Questions::new(program).answer(&read(ty), &read(parent), Question::Inherits)
}

/// GEN-7d: a stated category fixes a non-null shape even when the
/// particular struct or enum is still open.
impl crate::values::fit::PayloadFacts for Program {
    fn has_named_category(&self, ty: &Type) -> bool {
        let named = Categories::ANY_STRUCT.union(Categories::ENUM);
        category_holds(self, ty, named) == Some(true)
    }
}

/// What is asked of a type and another.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Question {
    /// Whether it is that one, or inherits from it.
    Inherits,
    /// Whether it is that one.
    Equal,
    /// Whether the other type can be this type or one of its descendants.
    /// Only an exclusion travels down an unknown number of parent links.
    Contains,
}

/// The questions that one leads to: what `T == U` says of a T is what is said
/// of that U. A `requires` may state such equalities in a chain of any length
/// or in a ring, so each question is listed once, and all are asked again
/// until none has a new answer.
struct Questions<'a> {
    program: &'a Program,
    asked: RefCell<Vec<Asked>>,
}

/// A question, with its answer where it has one.
struct Asked {
    ty: Type,
    other: Type,
    asked: Question,
    answer: Option<bool>,
}

impl<'a> Questions<'a> {
    fn new(program: &'a Program) -> Self {
        Self {
            program,
            asked: RefCell::default(),
        }
    }

    /// The answer to one question.
    fn answer(&self, ty: &Type, other: &Type, asked: Question) -> Option<bool> {
        self.settle(&|| self.ask(ty, other, asked))
    }

    /// What `answer` comes to with the questions it asks answered.
    fn settle(&self, answer: &dyn Fn() -> Option<bool>) -> Option<bool> {
        loop {
            let found = answer();
            if found.is_some() || !self.look() {
                return found;
            }
        }
    }

    /// The answer known so far. A new question is listed, and is answered in
    /// the next [`Questions::look`].
    fn ask(&self, ty: &Type, other: &Type, asked: Question) -> Option<bool> {
        // GEN-3, ERR-9: a failed constant in a type is incomparable,
        // even with itself. Such a question could never match its own
        // entry and would be enqueued again on every pass.
        let unresolved = |ty: &Type| ty.any_part(&|_| false, &|c| c.value.same(&c.value).is_none());
        if unresolved(ty) || unresolved(other) {
            return None;
        }
        let mut questions = self.asked.borrow_mut();
        let known = (questions.iter())
            .find(|known| known.asked == asked && known.ty == *ty && known.other == *other);
        if let Some(known) = known {
            return known.answer;
        }
        questions.push(Asked {
            ty: ty.clone(),
            other: other.clone(),
            asked,
            answer: None,
        });
        None
    }

    /// Asks each open question once more, and says whether that gave an
    /// answer or a question. The way back answers a chain in one turn: the
    /// last question listed is the one the others wait for.
    fn look(&self) -> bool {
        let listed = self.asked.borrow().len();
        let mut answered = false;
        let mut index = 0;
        while index < self.asked.borrow().len() {
            answered |= self.look_at(index);
            index += 1;
        }
        for index in (0..index).rev() {
            answered |= self.look_at(index);
        }
        answered || self.asked.borrow().len() > listed
    }

    fn look_at(&self, index: usize) -> bool {
        let (ty, other, asked) = {
            let questions = self.asked.borrow();
            let question = &questions[index];
            if question.answer.is_some() {
                return false;
            }
            (question.ty.clone(), question.other.clone(), question.asked)
        };
        let answer = match asked {
            Question::Inherits => self.told(&ty, &other),
            // GEN-3b.5, GEN-7c: one equality of a reflected member
            // cannot settle a call before the other bounds on its key
            // have been intersected by stated_member_choices. This also
            // keeps an unrelated member out of an ordinary trial.
            Question::Equal if matches!(ty, Type::PackMember { .. }) => None,
            Question::Equal => self.stated(&ty, &other, asked),
            Question::Contains => is_or_inherits(self.program, &other, &ty)
                .or_else(|| self.stated(&ty, &other, asked)),
        };
        self.asked.borrow_mut()[index].answer = answer;
        answer.is_some()
    }

    /// Whether `ty` is `parent`, or inherits from it, by the two types or by
    /// what is stated of `ty`.
    fn told(&self, ty: &Type, parent: &Type) -> Option<bool> {
        let known = is_or_inherits(self.program, ty, parent);
        if known.is_some() || !whole(parent) {
            return known;
        }
        self.stated(ty, parent, Question::Inherits)
            .or_else(|| match ty {
                // What is a `parent` that has no `?` has none to lose, so
                // `strip_null(T)` is that T.
                Type::StripNull(inner) if never_null(parent) => {
                    (self.ask(inner, parent, Question::Inherits)).filter(|held| *held)
                }
                _ => None,
            })
    }

    /// What the declaration of the generic parameter that `ty` names states
    /// of `ty`, a `T`, a `Ps[k]` or a type written with one: the answer to
    /// `asked` about `ty` and `other` for every type its `requires` admits.
    fn stated(&self, ty: &Type, other: &Type, asked: Question) -> Option<bool> {
        let at = parameter_named(ty)?;
        for (index, module) in self.program.modules.iter().enumerate() {
            for (position, declaration) in module.declarations.iter().enumerate() {
                if declaration.at.file != at.file {
                    continue;
                }
                let Some((parameters, condition)) =
                    required_of_body(self.program, (index, position))
                else {
                    continue;
                };
                if parameters.iter().any(|generic| generic.at == at) {
                    let subject = Subject {
                        program: self.program,
                        ty,
                        other,
                        asked,
                        questions: self,
                        fields_of: None,
                        all_elements_of: None,
                        condition: &condition,
                    };
                    return subject.said_by(&condition, true);
                }
            }
        }
        None
    }
}

/// The one generic parameter that `ty` names. `None` for a type that names
/// none, or more.
fn parameter_named(ty: &Type) -> Option<Location> {
    let named = RefCell::new(Vec::new());
    ty.any_part(
        &|part| {
            if let Type::Parameter { at, .. } | Type::PackMember { pack: at, .. } = part {
                let mut named = named.borrow_mut();
                if !named.contains(at) {
                    named.push(*at);
                }
            }
            false
        },
        &|_| false,
    );
    match named.into_inner().as_slice() {
        [at] => Some(*at),
        _ => None,
    }
}

/// What holds wherever `node` does, or, with `positive` false, wherever it
/// does not, by what `leaf` says of each term that is no `!`, `&&` or `||`.
/// GEN-15: a conjunction says what either side does; a disjunction only what
/// both say.
fn said_by_sides<T: PartialEq>(
    node: &SourceUse,
    positive: bool,
    leaf: &dyn Fn(&SourceUse, bool) -> Option<T>,
) -> Option<T> {
    let node = &node.condition_term();
    match node.predicate() {
        Some(Predicate::Not) => said_by_sides(&node.operand(Operand::Sole)?, !positive, leaf),
        Some(kind @ (Predicate::And | Predicate::Or)) => {
            let (left, right) = node.predicate_pair()?;
            let left = said_by_sides(&left, positive, leaf);
            if (kind == Predicate::And) == positive {
                return left.or_else(|| said_by_sides(&right, positive, leaf));
            }
            left.filter(|left| said_by_sides(&right, positive, leaf).as_ref() == Some(left))
        }
        _ => leaf(node, positive),
    }
}

/// A type that a `requires` may speak of, and what is asked of it.
#[derive(Clone, Copy)]
struct Subject<'a> {
    program: &'a Program,
    ty: &'a Type,
    other: &'a Type,
    asked: Question,
    /// Where a question about another type is asked.
    questions: &'a Questions<'a>,
    /// The struct parameter that `ty` is the type of a field of, in a loop
    /// over them.
    fields_of: Option<Location>,
    /// A universal pack subject is established by an `each`, which
    /// binds the subject to a single element for checking its body.
    all_elements_of: Option<Location>,
    /// The whole `requires` that states it.
    condition: &'a SourceUse,
}

impl Subject<'_> {
    /// The answer that holds wherever `node` does, or, with `positive`
    /// false, wherever it does not ([`said_by_sides`]).
    fn said_by(&self, node: &SourceUse, positive: bool) -> Option<bool> {
        said_by_sides(node, positive, &|node, positive| match node.predicate() {
            Some(
                relation @ (Predicate::Is
                | Predicate::Equal
                | Predicate::NotEqual
                | Predicate::Membership),
            ) => self.said_by_relation(node, relation, positive),
            None if positive && node.quantifier() == Some(CollectionMode::All) => {
                self.said_by_each(node)
            }
            _ => None,
        })
    }

    fn said_by_relation(
        &self,
        node: &SourceUse,
        relation: Predicate,
        positive: bool,
    ) -> Option<bool> {
        let (left, right) = node.predicate_pair()?;
        let written = |node: &SourceUse| {
            let node = node.ungrouped();
            Some(&self.program.written_of(node.owner, node.used)?.ty)
        };
        let names = |node: &SourceUse| written(node).is_some_and(|ty| self.is_subject(ty));
        // GEN-7c: which one type it is, a call is tried for with each that an
        // equality or a membership lists ([`Typer::admitted_trials`]).
        if self.asked != Question::Inherits
            && !matches!(
                relation,
                Predicate::Is | Predicate::Equal | Predicate::NotEqual
            )
        {
            return None;
        }
        match relation {
            Predicate::Is => {
                if !names(&left) {
                    return None;
                }
                let parent = written(&right)?;
                if positive {
                    self.under(parent)
                } else if self.asked == Question::Contains {
                    // A descendant may have another parent.
                    None
                } else {
                    // Where it is no S, it is nothing that is one.
                    let within = (self.questions).ask(self.other, parent, Question::Inherits);
                    (within == Some(true)).then_some(false)
                }
            }
            Predicate::Equal | Predicate::NotEqual => {
                let other = if names(&left) {
                    written(&right)?
                } else if names(&right) {
                    written(&left)?
                } else {
                    return None;
                };
                if positive == (relation == Predicate::Equal) {
                    self.of(other)
                } else if self.asked == Question::Contains {
                    // U != Round still allows U == Shape.
                    None
                } else {
                    self.excluded(known_same(self.other, other)?)
                }
            }
            _ => {
                if !names(&left) {
                    return None;
                }
                let right = right.ungrouped();
                if right.category_operand() {
                    return self.in_category(Categories::written(&right), positive);
                }
                if !right.constraint_set() {
                    return None;
                }
                let members: Vec<_> = right.parts().collect();
                if positive {
                    let mut said = members.iter().map(|member| self.of(written(member)?));
                    let first = said.next()??;
                    return said.all(|next| next == Some(first)).then_some(first);
                }
                self.excluded(members.iter().any(|member| {
                    written(member).is_some_and(|ty| known_same(self.other, ty) == Some(true))
                }))
            }
        }
    }

    /// Whether `ty`, as a `requires` writes it, is the type asked about.
    fn is_subject(&self, ty: &Type) -> bool {
        self.all_elements_of.is_none()
            && names_parameter(ty)
            && (same_type(ty, self.ty) == Some(true)
                || matches!(
                    (ty, self.ty),
                    (Type::PackMember { .. }, Type::PackMember { .. })
                ) && {
                    let mut written = ty.clone();
                    normalize_pack_members(self.program, &mut written);
                    same_type(&written, self.ty) == Some(true)
                })
    }

    /// The answer of a type that is `ty`.
    fn of(&self, ty: &Type) -> Option<bool> {
        if self.is_subject(ty) {
            return None;
        }
        match self.asked {
            Question::Inherits | Question::Contains => {
                self.questions.ask(ty, self.other, self.asked)
            }
            // GEN-7c: follow T == U through U's own bounds. Questions
            // remembers pending pairs so a cycle gives no proof.
            Question::Equal => known_same(ty, self.other)
                .or_else(|| self.questions.ask(ty, self.other, Question::Equal)),
        }
    }

    /// The answer of every type that is `parent`, or inherits from it.
    fn under(&self, parent: &Type) -> Option<bool> {
        if self.asked == Question::Inherits
            && (self.questions).ask(parent, self.other, Question::Inherits) == Some(true)
        {
            return Some(true);
        }
        // GEN-7c.2: T is U and U is Flat exclude Round, but U != Round
        // alone does not. Ask about descendants separately from equality.
        if self.asked == Question::Contains
            || (self.asked == Question::Equal && abstract_struct(self.program, parent).is_none())
        {
            return self
                .questions
                .ask(parent, self.other, Question::Contains)
                .filter(|possible| !possible);
        }
        if !abstract_struct(self.program, parent)? {
            // GEN-3e, condition 3: "the relation holds for that type alone".
            return self.of(parent);
        }
        // A struct may inherit from two abstract ones. Any other type is one
        // of these only where it is under `parent` itself.
        let alone = self.asked == Question::Equal || !abstract_struct(self.program, self.other)?;
        (alone && is_or_inherits(self.program, self.other, parent) == Some(false)).then_some(false)
    }

    /// The answer where the subject is known not to be the type asked
    /// about, `outside` being whether that is known. A child of an abstract
    /// struct may still be one of it.
    fn excluded(&self, outside: bool) -> Option<bool> {
        (outside && abstract_struct(self.program, self.other) == Some(false)).then_some(false)
    }

    /// GEN-3b: what the category of the subject says of it.
    fn in_category(&self, category: Categories, positive: bool) -> Option<bool> {
        let own = category_holds(self.program, self.other, category)?;
        let open = abstract_struct(self.program, self.other)?
            && !category.intersection(Categories::ANY_STRUCT).is_empty();
        (own != positive && !open).then_some(false)
    }

    /// GEN-17: whether every instance has the member of `pack` at `key`: a
    /// position below its minimum, or a key that the `requires` says it has,
    /// `k in arg_keys(Ps)`.
    fn present(&self, pack: Location, key: &Constant, by_position: bool) -> bool {
        let local = |name: &SourceUse| match self.program.binding_of(name.owner, name.used) {
            Some(Binding::Local { at, .. }) => Some(*at),
            _ => None,
        };
        let mut relations = Vec::new();
        conjoined_terms(self.condition, &SourceUse::relation, &mut relations);
        guaranteed_member(self.program, pack, key, by_position)
            || relations.iter().any(|relation| {
                let ConstantValue::Parameter { at, .. } = &key.value else {
                    return false;
                };
                relation.predicate() == Some(Predicate::Membership)
                    && relation.predicate_pair().is_some_and(|(left, right)| {
                        local(&left.ungrouped()) == Some(*at)
                            && pack_view(right).is_some_and(|(view, name)| {
                                view.bare_name() == Some("arg_keys") && local(&name) == Some(pack)
                            })
                    })
            })
    }

    /// GEN-10, GEN-17: what an `each` over the pack that the subject is a
    /// member of states of each member, and one over the fields of a struct
    /// of each field. "Within an `each` whose view may be empty it states
    /// nothing of a type parameter of the declaration."
    fn said_by_each(&self, node: &SourceUse) -> Option<bool> {
        let bound = node.quantifier_name()?;
        let at = Location::new(node.view().at().file, bound.span);
        let named = (bound.text.as_ref(), at);
        let domain = node.iteration_domain()?;
        let body = node.iteration_body()?;
        if let Some((_, subject)) = field_view(domain.clone()) {
            let Binding::Local { at: over, .. } =
                self.program.binding_of(subject.owner, subject.used)?
            else {
                return None;
            };
            let same = self.fields_of? == *over;
            let one = quantified_type(named, None);
            let field = Subject {
                ty: &one,
                fields_of: None,
                ..*self
            };
            return same.then(|| field.said_by(&body, true))?;
        }
        let (view, name) = pack_view(domain)?;
        let Binding::Local { at: pack, .. } = self.program.binding_of(name.owner, name.used)?
        else {
            return None;
        };
        let name = if let Some(of) = self.all_elements_of {
            if of != *pack {
                return None;
            }
            name.bare_name()?.to_string()
        } else {
            let Type::PackMember {
                pack: of,
                key,
                name,
                by_position,
                sequence: None,
            } = self.ty
            else {
                return None;
            };
            // An `each` says nothing of a member the pack may not have.
            if of != pack || !self.present(*pack, key, *by_position) {
                return None;
            }
            name.clone()
        };
        let over_keys = view.bare_name() == Some("arg_keys");
        let ty = quantified_type(named, over_keys.then_some((*pack, name.as_str())));
        Subject {
            ty: &ty,
            all_elements_of: None,
            ..*self
        }
        .said_by(&body, true)
    }
}

/// GEN-6: what the operator's condition says of the types and values
/// bound by the candidate's declared parameters. Callability requirements
/// and options the declaration leaves open still need call-site facts.
/// GEN-13b: a membership trial may know a value's type alone.
fn declared_requirement(
    scope: &Scope,
    operator: (usize, usize),
    given: (&[Argument], &[TypePackArgument]),
    value_types: &[(usize, Type)],
) -> Option<bool> {
    let (_, condition) = required_of_body(scope.program, operator)?;
    declared_condition_with_field(scope, operator, given, (&condition, None), value_types)
}

/// [`declared_requirement`] of `condition` alone, a part of the `requires` of
/// the declaration `owner`. `value_types` has the values known by their type
/// alone, by slot (GEN-13b).
pub(in crate::values) fn declared_condition(
    scope: &Scope,
    owner: (usize, usize),
    given: (&[Argument], &[TypePackArgument]),
    condition: &SourceUse,
    value_types: &[(usize, Type)],
) -> Option<bool> {
    declared_condition_with_field(scope, owner, given, (condition, None), value_types)
}

/// A relation of a condition, and whether it holds or is denied.
pub(in crate::values) type ArmTerm = (SourceUse, bool);

/// GEN-7 D1 and D2: the alternatives of a requirement and whether all
/// their terms fit within the limit on combinations.
pub(in crate::values) struct ConditionArms {
    /// Each alternative lists relations that must hold together.
    pub(super) arms: Vec<Vec<ArmTerm>>,
    /// False if any subexpression lost terms during expansion.
    pub(super) complete: bool,
}

/// GEN-7: a disjunction contributes the alternatives of each side. A
/// conjunction combines them. Endpoint checks can still use partial facts.
pub(in crate::values) fn condition_arms(condition: &SourceUse) -> ConditionArms {
    let mut complete = true;
    let arms = expand_arms(condition, true, &mut complete, false);
    ConditionArms { arms, complete }
}

/// GEN-6h.2: a partial alternative can still suggest a call because
/// the matcher checks the full guard. Only this search folds duplicates.
pub(in crate::values) fn proposal_arms(condition: &SourceUse) -> Vec<Vec<ArmTerm>> {
    let mut complete = true;
    expand_arms(condition, true, &mut complete, true)
}

/// Carry one completeness flag through both sides, including under negation.
/// Once an inner expansion loses a term, an outer one cannot recover it.
fn expand_arms(
    condition: &SourceUse,
    positive: bool,
    complete: &mut bool,
    deduplicate: bool,
) -> Vec<Vec<ArmTerm>> {
    let condition = &condition.condition_term();
    match condition.predicate() {
        Some(Predicate::Not) => match condition.operand(Operand::Sole) {
            Some(inner) => expand_arms(&inner, !positive, complete, deduplicate),
            None => {
                *complete = false;
                vec![Vec::new()]
            }
        },
        Some(joined @ (Predicate::And | Predicate::Or)) => {
            let Some((left, right)) = condition.predicate_pair() else {
                *complete = false;
                return vec![Vec::new()];
            };
            // GEN-6h.2, GEN-7 D1: grouping a branch does not change
            // its facts. Collapse duplicates before the product limit
            // can discard a later conjunct.
            if deduplicate
                && crate::values::written::same_operand(
                    left.view().ungrouped(),
                    right.view().ungrouped(),
                )
            {
                return expand_arms(&left, positive, complete, deduplicate);
            }
            let mut left = expand_arms(&left, positive, complete, deduplicate);
            let right = expand_arms(&right, positive, complete, deduplicate);
            if (joined == Predicate::And) != positive {
                if left.len() + right.len() > crate::INSTANCES {
                    *complete = false;
                    return vec![Vec::new()];
                }
                left.extend(right);
                return left;
            }
            if left.len().saturating_mul(right.len()) > crate::INSTANCES {
                *complete = false;
                return left;
            }
            left.iter()
                .flat_map(|one| right.iter().map(move |other| [&one[..], other].concat()))
                .collect()
        }
        _ => vec![vec![(condition.clone(), positive)]],
    }
}

/// GEN-10h: a field trial binds the quantified type in the same
/// declaration scope that dispatch uses for a standalone condition.
/// GEN-13b: `value_types` has the values known by their type alone, by slot.
fn declared_condition_with_field(
    scope: &Scope,
    owner: (usize, usize),
    (arguments, type_packs): (&[Argument], &[TypePackArgument]),
    (condition, field): (&SourceUse, Option<(&TokenSite, &Type)>),
    value_types: &[(usize, Type)],
) -> Option<bool> {
    requires_holds(
        scope.program,
        owner,
        arguments,
        condition,
        &Told {
            named_types: &[],
            reads: None,
            field,
            stated: &[],
            stated_entries: &[],
            deferred: &[],
            reflected_views: &[],
            value_types,
            used_value_type: None,
            options: &[],
            constant: &|node, ty| crate::constant::read((node.owner, node.used), ty, scope).ok(),
            compares: &|operator, (left, right), given| {
                let scope = Scope {
                    arguments: given,
                    ..*scope
                };
                let (left, right) = ((left.owner, left.used), (right.owner, right.used));
                crate::constant::compares(operator, left, right, &scope)
            },
            callable: &|_| None,
            quantified: &|_, _, _| None,
            field_category: &|_, _| None,
            unvalued: &std::cell::Cell::new(None),
            open_alternatives: true,
            type_packs,
            caller_pack: &|_| StatedPack::default(),
            member_fault: None,
            nested_member: None,
        },
    )
}
