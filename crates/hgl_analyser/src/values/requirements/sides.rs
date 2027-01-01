//! Judges a use in a generic body once for each side of an `||` in the
//! declaration's `requires` (GEN-7b, condition 2, and GEN-7c, condition 2).
//! Part of the `requires` checks ([`super`]).
//!
//! The readers of what a body states take the terms that hold together, so an
//! `||` gives them nothing. Where the whole condition does not prove a use, the
//! same readers are asked again with one side in the place of the `||`, and each
//! side has to prove it. A denied `&&` has sides in the same way (GEN-15).
//!
//! An `||` within an `each` is one of each entry: the next entry may meet the
//! other side. A side of it is assumed only of the one entry that a use names,
//! and never of the pack, so `each T { A || B }` does not become
//! `each T { A } || each T { B }`.

use super::{
    PackPredicate, StatedMemberTypes, StatedPackKey, StatedPackMember, conjoined_relations,
    type_tests,
};
use crate::body::Use;
use crate::body::terms::{Operand, Predicate, Term, TermId};
use crate::declared::{same_type, substitute_with_members};
use crate::program::OperatorRef;
use crate::types::{ConstantValue, GenericKind, Type};
use crate::values::operands::{DeclarationOperands, SourceOperands};
use crate::values::read_flow::EntrySide;
use crate::values::requirement_solver::{Answered, Asking};
use crate::values::{SourceUse, Typer};
use hgl_diagnostics::Location;
use hgl_source::FileId;
use std::cell::RefCell;
use std::sync::Arc;

/// One way in which the `requires` holds, as far as it has been split.
#[derive(Clone)]
struct Side {
    /// The condition with one side in the place of each `||` split so far.
    condition: SourceUse,
    /// What is assumed of the entry that the use names.
    entries: Vec<EntrySide>,
}

/// What the sides of a `requires` say of a use between them.
pub(in crate::values) enum BySides {
    /// Each one proves it.
    Proved,
    Unproved,
    /// There are more than [`crate::INSTANCES`] combinations of them. A split
    /// puts two in the place of one.
    PastLimit,
}

/// What a side says of a use.
enum Judged {
    Proved,
    /// The side leaves nothing that an instance could be (GEN-3b, condition 5).
    Empty,
    Open,
}

impl<'a> Typer<'a> {
    /// Whether [`Self::each_side`] may prove what the whole `requires` does
    /// not: the body is read where it is declared, and its condition has an
    /// `||` or a `!`.
    pub(in crate::values) fn has_sides(&self) -> bool {
        self.flow.side().is_none()
            && self.env.instance().is_empty()
            && self
                .env
                .declaration
                .stated_condition(self.env.program)
                .is_some_and(|condition| {
                    condition.operations().any(|node| {
                        matches!(node.predicate(), Some(Predicate::Or | Predicate::Not))
                    })
                })
    }

    /// GEN-7b, GEN-7c: whether `judge` proves a use for each side of the
    /// declaration's `requires`. `types` are those the use names. What `judge`
    /// reads is taken back.
    pub(in crate::values) fn each_side(
        &mut self,
        types: &[&Type],
        judge: &mut dyn FnMut(&mut Self) -> bool,
    ) -> BySides {
        if !self.has_sides() {
            return BySides::Unproved;
        }
        let Some(condition) = self.env.declaration.stated_condition(self.env.program) else {
            return BySides::Unproved;
        };
        let entry = self.lone_entry(types);
        let whole = Side {
            condition,
            entries: Vec::new(),
        };
        let Some(sides) = self.split(&whole, entry.as_ref()) else {
            return BySides::Unproved;
        };
        let mut pending = Vec::from(sides);
        let mut combinations = pending.len();
        let mut proved = false;
        while let Some(side) = pending.pop() {
            match self.under_side(&side, judge) {
                Judged::Proved => proved = true,
                Judged::Empty => {}
                Judged::Open => match self.split(&side, entry.as_ref()) {
                    Some(_) if combinations == most_combinations() => return BySides::PastLimit,
                    Some(sides) => {
                        combinations += 1;
                        pending.extend(sides);
                    }
                    None => return BySides::Unproved,
                },
            }
        }
        BySides::proved(proved)
    }

    /// What `judge` makes of a use where `side` is the whole `requires`.
    fn under_side(&mut self, side: &Side, judge: &mut dyn FnMut(&mut Self) -> bool) -> Judged {
        let program = self.env.program;
        let mark = self.mark();
        // What the trial rejects or leaves to an instance is none of the body's.
        let apart = program.read_apart();
        program.assume_side(Some(side.condition.clone()));
        self.flow
            .assume_side(Some(side.condition.clone()), side.entries.clone());
        self.bind_side();
        let judged = if self.flow.nothing_left() {
            Judged::Empty
        } else if self.independent_selection(&mut *judge) {
            Judged::Proved
        } else {
            Judged::Open
        };
        program.assume_side(None);
        self.take_back(mark, false);
        drop(apart);
        judged
    }

    /// The two sides of the first `||` of `side`: one that the condition is
    /// or joins by `&&`, or else one that an `each` states of `entry`.
    fn split(&self, side: &Side, entry: Option<&Type>) -> Option<[Side; 2]> {
        if let Some((of, sides)) = disjunction(&side.condition, true) {
            return Some(sides.map(|by| Side {
                condition: with_side(&side.condition, of, by),
                entries: side.entries.clone(),
            }));
        }
        self.split_entry(side, entry?)
    }

    /// The same of an `||` that an `each` over its pack states of `entry`.
    fn split_entry(&self, side: &Side, entry: &Type) -> Option<[Side; 2]> {
        let with = |index: usize, one: &EntrySide, of: TermId, by: Use| {
            let mut entries = side.entries.clone();
            let assumed = EntrySide {
                body: with_side(&one.body, of, by),
                ..one.clone()
            };
            if let Some(known) = entries.get_mut(index) {
                *known = assumed;
            } else {
                entries.push(assumed);
            }
            Side {
                condition: side.condition.clone(),
                entries,
            }
        };
        for (index, one) in side.entries.iter().enumerate() {
            if let Some((of, sides)) = disjunction(&one.body, true) {
                return Some(sides.map(|by| with(index, one, of, by)));
            }
        }
        let Type::PackMember { pack, .. } = entry else {
            return None;
        };
        for each in self.pack_predicates(&side.condition) {
            let split = side.entries.iter().any(|known| known.bound == each.bound);
            if each.pack != *pack || split {
                continue;
            }
            if let Some((of, sides)) = disjunction(&each.body, true) {
                let one = EntrySide {
                    entry: entry.clone(),
                    name: each.name,
                    bound: each.bound,
                    of_types: each.of_types,
                    body: each.body,
                };
                return Some(sides.map(|by| with(side.entries.len(), &one, of, by)));
            }
        }
        None
    }

    /// GEN-10h, GEN-17: the one entry of a type pack of the declaration that
    /// `types` name. `None` where they name two, or a pack as a whole: a side
    /// that one entry meets says nothing of another.
    pub(super) fn lone_entry(&self, types: &[&Type]) -> Option<Type> {
        let packs = self.own_packs();
        if packs.is_empty() {
            return None;
        }
        let found: RefCell<Option<Type>> = RefCell::default();
        let other = |part: &Type| match part {
            Type::PackMember { pack, .. } if packs.contains(pack) => {
                let mut found = found.borrow_mut();
                match &*found {
                    Some(known) => known != part,
                    None => {
                        *found = Some(part.clone());
                        false
                    }
                }
            }
            part => names_whole_pack(part, &packs),
        };
        if types.iter().any(|ty| ty.any_part(&other, &|_| false)) {
            return None;
        }
        found.into_inner()
    }

    /// Where the type packs of the declaration being read are declared.
    pub(super) fn own_packs(&self) -> Vec<Location> {
        let generics = self.env.signature.generics.iter();
        generics
            .filter(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
            .map(|generic| generic.at)
            .collect()
    }

    /// GEN-10h: what is assumed of an entry, as predicates of it.
    pub(super) fn entry_predicates(&self) -> Vec<(Type, PackPredicate)> {
        let sides = self.flow.entry_sides().iter();
        sides.filter_map(entry_predicate).collect()
    }

    /// GEN-3, GEN-10h: the types that is assumed of an entry to be one of.
    pub(super) fn entry_members(&self) -> Vec<StatedPackMember> {
        let mut members = Vec::new();
        for (entry, each) in self.entry_predicates() {
            let Type::PackMember { pack, key, .. } = &entry else {
                continue;
            };
            members.extend(
                self.entry_bounds(&each)
                    .into_iter()
                    .map(|types| StatedPackMember {
                        pack: *pack,
                        key: StatedPackKey::One(key.clone()),
                        types: StatedMemberTypes::Alternatives(types),
                        unless: Vec::new(),
                    }),
            );
        }
        members
    }

    /// Each closed list of types that the body of `each` states of the entry.
    fn entry_bounds(&self, each: &PackPredicate) -> Vec<Vec<Type>> {
        let mut relations = Vec::new();
        conjoined_relations(&each.body, &mut relations);
        let bounds = relations.iter().filter_map(|relation| {
            let types = if each.of_types {
                self.stated_element_bound(relation, each.bound)?
            } else {
                let member = self.stated_member_bound(relation)?;
                let of_key = matches!(&member.key, StatedPackKey::One(key)
                    if matches!(key.value, ConstantValue::Parameter { at, .. } if at == each.bound));
                (member.pack == each.pack && of_key).then_some(member.types)?
            };
            let types = types.values();
            types.iter().all(type_tests::closed).then(|| types.to_vec())
        });
        bounds.collect()
    }

    /// GEN-3b.5, GEN-7b: the types that `requires` leaves for `entry` where
    /// `side` holds of it. `None` where nothing lists them.
    fn types_left_for_entry(&self, side: &Side, entry: &Type) -> Option<Vec<Type>> {
        let Type::PackMember {
            pack,
            key,
            by_position,
            ..
        } = entry
        else {
            return None;
        };
        let assumed = side.entries.iter().filter_map(entry_predicate);
        let each: Vec<_> = (self.pack_predicates(&side.condition).into_iter())
            .filter(|each| each.pack == *pack)
            .chain(assumed.map(|(_, each)| each))
            .collect();
        let mut bounds = each.iter().flat_map(|each| self.entry_bounds(each));
        let mut types = bounds.next()?;
        for bound in bounds {
            types.retain(|ty| {
                let mut others = bound.iter();
                others.any(|other| same_type(ty, other) != Some(false))
            });
        }
        types.retain(|ty| {
            let mut each = each.iter();
            each.all(|each| each.admits(self, &[], key, *by_position, ty))
        });
        Some(types)
    }

    /// GEN-7b, condition 2, GEN-10h: whether a requirement of `operator` holds
    /// for the one entry of a pack that its types name, in each way that the
    /// body's `each` leaves it: for every type listed there, or by what else
    /// that side states.
    pub(super) fn holds_for_entry(
        &mut self,
        (operator, asking): (OperatorRef, &Asking),
        (file, operands): (FileId, &[(SourceUse, Type)]),
        result: Option<&Type>,
    ) -> BySides {
        let types: Vec<_> = operands.iter().map(|(_, ty)| ty).chain(result).collect();
        let Some(entry) = self.lone_entry(&types) else {
            return BySides::Unproved;
        };
        let Some(condition) = self.env.declaration.stated_condition(self.env.program) else {
            return BySides::Unproved;
        };
        let mut pending = vec![Side {
            condition,
            entries: Vec::new(),
        }];
        let mut combinations = pending.len();
        let mut proved = false;
        while let Some(side) = pending.pop() {
            let listed = self.types_left_for_entry(&side, &entry);
            if listed.as_ref().is_some_and(Vec::is_empty) {
                continue;
            }
            let held = listed.is_some_and(|types| {
                types.iter().all(|ty| {
                    let placed = |of: &Type| with_entry(of, &entry, ty);
                    let given = operands.iter().map(|(node, of)| (node.clone(), placed(of)));
                    let given = given.collect();
                    let result = result.map(placed);
                    self.meets((operator, asking), (file, given), result.as_ref())
                })
            }) || !side.entries.is_empty() && {
                let mark = self.mark();
                let outer = self.flow.side().cloned();
                self.flow.assume_side(outer, side.entries.clone());
                let given = (file, operands.to_vec());
                let held = self.meets((operator, asking), given, result);
                self.take_back(mark, false);
                held
            };
            if held {
                proved = true;
            } else if let Some(sides) = self.split_entry(&side, &entry) {
                if combinations == most_combinations() {
                    return BySides::PastLimit;
                }
                combinations += 1;
                pending.extend(sides);
            } else {
                return BySides::Unproved;
            }
        }
        BySides::proved(proved)
    }

    /// Whether one candidate, or what is assumed of an entry, meets the
    /// requirement. Nothing it reads or keeps remains.
    fn meets(
        &mut self,
        asked: (OperatorRef, &Asking),
        given: (FileId, Vec<(SourceUse, Type)>),
        result: Option<&Type>,
    ) -> bool {
        let mark = self.mark();
        let cycles = self.solver.cycles();
        // An answer kept for another candidate was given under other facts.
        let aside = self.solver.set_answers_aside();
        let answered = self.answered(asked, given, result, true, false);
        self.solver.put_answers_back(aside);
        let held = self.solver.cycles() == cycles
            && matches!(
                answered,
                Some(Answered::Selected { .. } | Answered::Stated(_) | Answered::StatedOfMember)
            );
        self.take_back(mark, false) && held
    }
}

impl BySides {
    /// What is known once no side is left open: a `requires` whose every side is
    /// empty proves nothing.
    fn proved(proved: bool) -> Self {
        if proved { Self::Proved } else { Self::Unproved }
    }
}

/// How many combinations of sides are tried for one use. A test sets a smaller
/// number, as each of them is a reading of the use.
fn most_combinations() -> usize {
    #[cfg(test)]
    if let Some(most) = tests::MOST.get() {
        return most;
    }
    crate::INSTANCES
}

/// Whether `part` is a pack of `packs` itself, and no entry of it.
fn names_whole_pack(part: &Type, packs: &[Location]) -> bool {
    match part {
        Type::Parameter { at, .. } | Type::Expansion { pack: at, .. } => packs.contains(at),
        Type::Function(function) => {
            (function.named_pack.as_ref()).is_some_and(|reflected| packs.contains(&reflected.at))
        }
        _ => false,
    }
}

/// What `side` assumes of its entry, as an `each` would state it.
fn entry_predicate(side: &EntrySide) -> Option<(Type, PackPredicate)> {
    let Type::PackMember { pack, .. } = &side.entry else {
        return None;
    };
    let each = PackPredicate {
        name: side.name.clone(),
        pack: *pack,
        bound: side.bound,
        of_types: side.of_types,
        body: side.body.clone(),
    };
    Some((side.entry.clone(), each))
}

/// `of` with `ty` in the place of `entry`.
fn with_entry(of: &Type, entry: &Type, ty: &Type) -> Type {
    let Type::PackMember { pack, key, .. } = entry else {
        return of.clone();
    };
    let member = |at, _: &str, index: &crate::types::Constant| {
        (at == *pack && index.value.same(&key.value) == Some(true)).then(|| ty.clone())
    };
    substitute_with_members(of, &[], &member, crate::declared::weight(ty))
}

/// The first `||` that `node` is, or joins to the rest by `&&`, with its two
/// sides. Under a `!`, `positive` is false and an `&&` is one (GEN-15).
fn disjunction(node: &SourceUse, positive: bool) -> Option<(TermId, [Use; 2])> {
    let node = node.condition_term();
    match node.predicate()? {
        Predicate::Not => disjunction(&node.operand(Operand::Sole)?, !positive),
        both @ (Predicate::And | Predicate::Or) => {
            let (left, right) = node.predicate_pair()?;
            if (both == Predicate::And) == positive {
                disjunction(&left, positive).or_else(|| disjunction(&right, positive))
            } else {
                Some((node.used.term, [left.used, right.used]))
            }
        }
        _ => None,
    }
}

/// `condition` with its part `by` in the place of the term `of` around it. The
/// two share each other term, by which the program knows what a name means.
fn with_side(condition: &SourceUse, of: TermId, by: Use) -> SourceUse {
    if condition.condition_term().used.term == of {
        return condition.to(by);
    }
    let mut store = (*condition.store).clone();
    let body = Arc::make_mut(&mut store.owners[condition.owner.index()]);
    for term in &mut body.terms {
        if let Term::Apply { inputs, .. } = term {
            for input in inputs.iter_mut().filter(|input| input.value.term == of) {
                input.value = by;
            }
        }
    }
    SourceUse {
        store: Arc::new(store),
        ..condition.clone()
    }
}

#[cfg(test)]
mod tests {
    use crate::codes;
    use hgl_diagnostics::Severity;

    thread_local! {
        /// The number of combinations tried, where a test sets one.
        pub(super) static MOST: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    }

    /// Judges `source` where eight combinations are tried: accepted, or refused
    /// with `code` and with the limit named.
    fn judge(source: &str, code: Option<&str>) {
        let (diagnostics, ()) =
            crate::tests::analyse_with_core(source, || MOST.set(Some(8)), || MOST.set(None));
        let errors: Vec<_> = (diagnostics.as_slice().iter())
            .filter(|report| report.severity == Severity::Error)
            .collect();
        let found: Vec<_> = errors.iter().map(|report| report.code.as_str()).collect();
        let wanted: Vec<_> = code.into_iter().collect();
        assert_eq!(found, wanted, "{diagnostics:?}");
        let named = errors.iter().all(|report| {
            let mut texts = report.notes.iter().chain([&report.message]);
            texts.any(|text| text.contains("combinations of stated"))
        });
        assert!(named, "{diagnostics:?}");
    }

    /// A use of `used` after `count` alternatives that say nothing of it: with
    /// the one that proves it there are `2^(count + 1)` combinations.
    fn after_alternatives(used: &str, count: usize) -> String {
        let names: Vec<_> = (0..count).map(|index| format!("A{index}")).collect();
        let apart: Vec<_> = (names.iter())
            .map(|name| format!("({name} in {{i64}} || {name} == str)"))
            .collect();
        let (names, apart) = (names.join(", "), apart.join(" && "));
        format!(
            "{used}\nconst fn many<{names}, T>(v: T) -> i64\n    \
             requires {apart} && (T in {{str}} || T == f64) => used(v)\n"
        )
    }

    /// GEN-7c: a call whose proof takes as many combinations as are tried, and
    /// one that takes more.
    #[test]
    fn a_call_past_the_limit_of_sides_names_it() {
        let used = "const fn used<T>(v: T) -> i64 requires T in {str, f64} => 1";
        judge(&after_alternatives(used, 2), None);
        judge(&after_alternatives(used, 3), Some(codes::REQUIRES_UNMET));
    }

    /// GEN-7b: the same of a use of an operator.
    #[test]
    fn an_operator_past_the_limit_of_sides_names_it() {
        let used = "operator used<T>(v: T) -> i64\nimpl const fn used(v: str) -> i64 => 1\n\
             impl const fn used(v: f64) -> i64 => 2";
        judge(&after_alternatives(used, 2), None);
        judge(
            &after_alternatives(used, 3),
            Some(codes::OPERATOR_NO_CANDIDATE),
        );
    }

    /// GEN-7b, GEN-10: the same of an entry of a pack, which a second operator's
    /// candidate asks for.
    #[test]
    fn an_entry_past_the_limit_of_sides_names_it() {
        let entry = |count: usize| {
            let apart = "(left(T) -> i64 || right(T) -> i64) && ".repeat(count);
            format!(
                "operator left<T>(x: T) -> i64\n\
                 operator right<T>(x: T) -> i64\n\
                 operator shown<T>(x: T) -> i64\n\
                 impl const fn shown(x: str) -> i64 => 1\n\
                 operator all_shown<T>(x: T) -> i64\n\
                 impl const fn all_shown<...Ts{{2:*}}>(x: tuple<...Ts>) -> i64\n    \
                 requires each T in types(Ts) {{ shown(T) -> i64 }} => 1\n\
                 const fn many<...Ts{{2:*}}>(x: tuple<...Ts>) -> i64\n    \
                 requires each T in types(Ts) {{ {apart}(T in {{str}} || shown(T) -> i64) }} => all_shown(x)\n"
            )
        };
        judge(&entry(2), None);
        judge(&entry(3), Some(codes::OPERATOR_NO_CANDIDATE));
    }
}
