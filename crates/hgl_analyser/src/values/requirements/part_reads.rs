//! What a declaration's `requires` says of a bracket or a member of a value
//! whose type is one of its own type parameters, `v[0]` and `v.bid` of a `T`
//! (GEN-19: "Such a read is a call of an identity, `getitem_` or `getattr_`";
//! GEN-20 for an assignment to one). The reader of the part itself
//! ([`super::super::members`]) judges each type the `requires` leaves. Part of
//! the `requires` checks ([`super`]).

use super::fields::field_view;
use super::pack_predicates::{PackPredicate, quantified_type};
use super::solving::{RED_ZONE, STACK_GROWTH};
use super::{Categories, Requirement, RequirementSource, condition_arms, pack_view};
use crate::body::terms::{CollectionMode, Operand, Predicate};
use crate::declared::{names_parameter, same_type};
use crate::program::{Binding, OperatorRef};
use crate::types::{Argument, Type};
use crate::values::candidates::{Given, GivenOperands, is_integer_written, typed_by_place};
use crate::values::fit::whole;
use crate::values::operands::{DeclarationOperands, SourceOperands};
use crate::values::read_state::ExpressionFit;
use crate::values::typer::ReadOnlyType;
use crate::values::{SourceUse, Typer};
use hgl_diagnostics::Location;

/// A read of a part of a value of a type parameter (GEN-19), or an assignment
/// to one (GEN-20a).
pub(in crate::values) struct PartUse<'r> {
    /// The type parameter, or the member of a type pack.
    pub(in crate::values) of: &'r Type,
    /// The identity that the use calls, where the program has core and core
    /// declares it.
    pub(in crate::values) operator: Option<OperatorRef>,
    /// The type of the index, or the `str` that a member's name is.
    pub(in crate::values) key: &'r Type,
    /// The type that the place of a read expects, which its call is asked for
    /// (GEN-5).
    pub(in crate::values) expected: Option<&'r Type>,
    /// Whether it is a member, which a field of a struct answers.
    pub(in crate::values) member: bool,
    /// Whether the part is assigned: the call then gives the value too.
    pub(in crate::values) writing: bool,
    /// Whether the part is a place that is assigned, by a compound assignment
    /// too, which reads it first (GEN-20d).
    pub(in crate::values) assigned: bool,
    /// The value that an assignment gives, where the identity is declared.
    pub(in crate::values) value: Option<Given>,
}

/// What one type has of a part that a generic body uses.
pub(in crate::values) enum HasPart {
    Yes,
    /// It is read, and is not the place that the use assigns (GEN-20b): with
    /// each type that it is so for.
    ReadOnly(Vec<ReadOnlyType>),
    No,
}

/// What a condition says of a part of the type used.
#[derive(Clone, Copy, PartialEq)]
enum Said {
    /// Every type it leaves has the part, or it states the call.
    Has,
    /// It names a type that has no such part.
    Lacks,
    /// It names a type whose part is assigned here and only read (GEN-20b). No
    /// requirement of a getter or a setter makes that a place.
    ReadOnly,
    /// The type is a struct, and nothing says which: each instance has one,
    /// whose fields are all its members (GEN-19, condition 6).
    Struct,
    /// It speaks of nothing that the part turns on.
    Nothing,
}

impl Said {
    /// What two conditions that both hold say. A type that has no such part
    /// has none for being a struct.
    fn both_say(self, other: Self) -> Self {
        let either = |said| self == said || other == said;
        [Self::ReadOnly, Self::Has, Self::Lacks, Self::Struct]
            .into_iter()
            .find(|&said| either(said))
            .unwrap_or(Self::Nothing)
    }

    /// What two conditions say of which one holds (GEN-7b, condition 2).
    fn either_says(self, other: Self) -> Self {
        let either = |said| self == said || other == said;
        [Self::ReadOnly, Self::Lacks, Self::Nothing, Self::Struct]
            .into_iter()
            .find(|&said| either(said))
            .unwrap_or(Self::Has)
    }
}

impl PartUse<'_> {
    /// What a condition says that holds of the type used only as a struct.
    fn of_struct(&self, holds: bool) -> Said {
        if self.member && holds {
            Said::Struct
        } else {
            Said::Nothing
        }
    }
}

/// GEN-3: whether a listed type has the part, as the reader of it answers.
type Judge<'j, 'a> = dyn FnMut(&mut Typer<'a>, &Type) -> HasPart + 'j;

/// What a listed type says of the part, beside the rest of the `requires`.
type Listed<'j, 'a> = dyn FnMut(&mut Typer<'a>, &Type) -> Said + 'j;

/// How many read-only types are listed for one parameter, each with what it was
/// found through. A chain of parameters can double them at each link, by the
/// ways to one type or by wrapping it. More are listed by type alone, and more
/// types than this are the one [`ReadOnlyType::unlisted`].
const READ_ONLY_TYPES: usize = 64;

impl<'a> Typer<'a> {
    /// GEN-7b, condition 2: whether this declaration's `requires` makes the
    /// use `part` known. A member of a type that it says is a struct, and of
    /// which it lists nothing that lacks the member, is left to each instance.
    pub(in crate::values) fn states_part(
        &mut self,
        part: &PartUse<'_>,
        judge: &mut Judge<'_, 'a>,
    ) -> HasPart {
        let program = self.env.program;
        let Some(condition) = self.env.declaration.written_condition(program) else {
            return HasPart::No;
        };
        let left = self.finite_part_types(part.of);
        // One that a single condition lists may be ruled out by another: it
        // is, where the types left are known and none of them is read-only.
        let settled = !leave_type_open(&left);
        let mut read_only = Vec::new();
        let mut said = self.types_say(left, part, &mut |typer: &mut Self, ty: &Type| {
            let has = judge(typer, ty);
            typer.listed_says(has, part.of, &condition, &mut read_only)
        });
        if said != Said::Has && !(settled && said == Said::ReadOnly) {
            let mut listed = |typer: &mut Self, ty: &Type| match judge(typer, ty) {
                HasPart::ReadOnly(_) if settled => Said::Lacks,
                has => typer.listed_says(has, part.of, &condition, &mut read_only),
            };
            said = said.both_say(self.term_says(&condition, true, part.of, part, &mut listed));
            // GEN-3b.5, GEN-7b.2: a term can list a type that lacks the
            // part but another term rules out. Conversely, a struct bound
            // can hide a type fixed through another parameter (GEN-19).
            if !settled
                && matches!(said, Said::Nothing | Said::Struct | Said::Lacks)
                && let Type::Parameter { at, .. } = part.of
            {
                let surviving = self.arms_say(&condition, *at, part, &mut listed);
                if surviving != Said::Nothing {
                    said = surviving;
                }
            }
        }
        match said {
            Said::Has | Said::Struct => HasPart::Yes,
            Said::ReadOnly => HasPart::ReadOnly(read_only),
            Said::Lacks | Said::Nothing => HasPart::No,
        }
    }

    /// GEN-7b.2: a receiver can be fixed through another parameter.
    /// Each alternative inherits the surrounding conjunctions and the
    /// equalities established by denying inequalities.
    fn arms_say(
        &mut self,
        condition: &SourceUse,
        at: Location,
        part: &PartUse<'_>,
        listed: &mut Listed<'_, 'a>,
    ) -> Said {
        let expanded = condition_arms(condition);
        let surviving = expanded
            .arms
            .iter()
            .filter_map(|arm| {
                let facts = self.arm_facts(arm)?;
                let types = facts.listed(part.of, at, &mut Vec::new());
                let mut said = self.types_say(types, part, listed);
                if said == Said::Nothing {
                    said = part.of_struct(facts.all_structs_or(at, |_| false));
                }
                // GEN-16: one alternative can state the operator while
                // another establishes it through the receiver's type.
                for (term, holds) in arm {
                    if *holds
                        && (term.predicate() == Some(Predicate::Call)
                            || term.quantifier() == Some(CollectionMode::All))
                    {
                        said = said.both_say(self.term_says(term, true, part.of, part, listed));
                    }
                }
                Some(said)
            })
            .reduce(Said::either_says)
            .unwrap_or(Said::Nothing);
        // GEN-19, GEN-20b: retained equalities can still establish a
        // missing or read-only part. Dropped terms may contain another
        // such receiver, so partial evidence cannot justify acceptance.
        if expanded.complete || matches!(surviving, Said::Lacks | Said::ReadOnly) {
            surviving
        } else {
            Said::Nothing
        }
    }

    /// What a type listed for `of` says that `has` the part. Of those that
    /// only read it, the ones that `condition` leaves are kept in `read_only`.
    fn listed_says(
        &self,
        has: HasPart,
        of: &Type,
        condition: &SourceUse,
        read_only: &mut Vec<ReadOnlyType>,
    ) -> Said {
        let found = match has {
            HasPart::Yes => return Said::Has,
            HasPart::No => return Said::Lacks,
            HasPart::ReadOnly(found) => found,
        };
        let unlisted = |found: &[ReadOnlyType]| found.iter().any(ReadOnlyType::is_unlisted);
        if unlisted(read_only) || unlisted(&found) {
            *read_only = vec![ReadOnlyType::unlisted()];
            return Said::ReadOnly;
        }
        let mut said = Said::Lacks;
        for found in found {
            if found.is_among(read_only) {
                said = Said::ReadOnly;
            } else if self.leaves_type(of, condition, &found) {
                said = Said::ReadOnly;
                read_only.push(found);
                if read_only.len() > READ_ONLY_TYPES {
                    let listed = std::mem::take(read_only);
                    *read_only = ReadOnlyType::each_type_once(listed, READ_ONLY_TYPES);
                    if unlisted(read_only) {
                        break;
                    }
                }
            }
        }
        said
    }

    /// GEN-7b, condition 4: the type of the value that a named requirement of
    /// the assignment `part`, at `at`, gives it, where those that state it
    /// agree. Each of them is used there (GEN-16i).
    pub(in crate::values) fn stated_part_value(
        &mut self,
        part: &PartUse<'_>,
        at: Location,
    ) -> Option<Type> {
        let operator = part.operator?;
        let mut requirements = self.requirements();
        requirements.extend(self.member_requirements(&[part.of]));
        requirements.retain(|requirement| {
            requirement.operator == operator
                && matches!(&requirement.operands[..], [of, key, _]
                    if same_type(of, part.of) == Some(true) && key == part.key)
        });
        requirements.retain(|requirement| {
            (requirement.operands.last()).is_some_and(|value| self.takes_value(part, value))
        });
        // GEN-7b.7: an exact match takes precedence over a contextual fit.
        let exact = |requirement: &Requirement| {
            (part.value.as_ref())
                .is_some_and(|given| requirement.operands.last() == Some(given.ty()))
        };
        if requirements.iter().any(exact) {
            requirements.retain(exact);
        }
        // GEN-10h: what an `each` states of a pack has no index of its own.
        let own = requirements.iter().map(|requirement| requirement.index);
        self.note_stated(
            operator,
            at,
            own.filter(|&index| index != usize::MAX)
                .map(|index| (index, true)),
        );
        let mut values = requirements
            .iter()
            .filter_map(|requirement| requirement.operands.last());
        let first = values.next()?;
        values.all(|value| value == first).then(|| first.clone())
    }

    /// GEN-7b, condition 4: whether the value that the assignment `part` gives
    /// is one of `ty`, as an argument of the call is: a value of that type, or
    /// one written so that its place gives its type (EXPR-5). Nothing is said
    /// of a value whose type is not known.
    fn takes_value(&mut self, part: &PartUse<'_>, ty: &Type) -> bool {
        let Some(given) = &part.value else {
            return false;
        };
        if given.ty() == ty {
            return true;
        }
        match &given.node {
            Some(node) if typed_by_place(node) || is_integer_written(node) => {
                let tried = self.operand_fit(node, None, ty, ExpressionFit::Value, true);
                tried.value.admitted()
            }
            _ => !whole(given.ty()),
        }
    }

    /// GEN-3b.5: whether every one of `types` has the part. An empty list, or
    /// a type of which nothing is known, supplies no evidence. Beside such a
    /// type, one that is only read still decides an assignment (GEN-20b).
    fn types_say(
        &mut self,
        types: Vec<Type>,
        part: &PartUse<'_>,
        listed: &mut Listed<'_, 'a>,
    ) -> Said {
        let open = leave_type_open(&types);
        if open && !part.assigned {
            return Said::Nothing;
        }
        let mut said = Said::Has;
        for ty in &types {
            // A type can lead to another parameter, and that to a third.
            let of_type = stacker::maybe_grow(RED_ZONE, STACK_GROWTH, || listed(self, ty));
            said = said.either_says(of_type);
        }
        if open && said != Said::ReadOnly {
            Said::Nothing
        } else {
            said
        }
    }

    /// GEN-3b.5: whether the whole `requires`, `condition`, leaves `found` for
    /// the type `of`, as the `bytes` of `T in {bytes, U} && T != bytes` is not
    /// left. An entry of a pack is held to each `each` over the pack and to
    /// what is stated of the entry itself (GEN-10).
    fn leaves_type(&self, of: &Type, condition: &SourceUse, found: &ReadOnlyType) -> bool {
        match of {
            Type::Parameter { at, .. } => {
                let mut trial = vec![(*at, Argument::Type(found.ty.clone()))];
                trial.extend(found.given.iter().cloned());
                self.admits_trial(&trial)
            }
            Type::PackMember {
                pack,
                key,
                by_position,
                ..
            } => {
                let given: Vec<_> = found.given.iter().map(|(at, given)| (*at, given)).collect();
                // The whole `requires` binds no name to the entry.
                let entire = PackPredicate {
                    name: String::new(),
                    pack: *pack,
                    bound: self.env.declaration.at,
                    of_types: true,
                    body: condition.clone(),
                };
                self.pack_predicates(condition)
                    .iter()
                    .chain([&entire])
                    .filter(|predicate| predicate.pack == *pack)
                    .all(|predicate| predicate.admits(self, &given, key, *by_position, &found.ty))
            }
            _ => true,
        }
    }

    /// GEN-3b: the types that the whole `requires` leaves for `of`, without
    /// those that another part of it rules out.
    fn finite_part_types(&self, of: &Type) -> Vec<Type> {
        let domains = self.finite_domains();
        let types: Vec<Type> = match of {
            Type::Parameter { at, .. } => {
                let trials = self.call_trials(&domains, &[*at], &[], &[]);
                if trials.past_limit {
                    return Vec::new();
                }
                let given = trials.trials.iter().flatten();
                given
                    .filter(|(of, _)| of == at)
                    .filter_map(|(_, given)| match given {
                        Argument::Type(ty) => Some(ty.clone()),
                        _ => None,
                    })
                    .collect()
            }
            _ => self
                .stated_member_choices(&[of], &[], &[], &[], &domains)
                .unwrap_or_default()
                .into_iter()
                .flat_map(|(_, types)| types)
                .collect(),
        };
        let mut distinct: Vec<Type> = Vec::new();
        for ty in types {
            if !distinct.contains(&ty) {
                distinct.push(ty);
            }
        }
        distinct
    }

    /// What `node` says where it holds, or where it fails if `positive` is
    /// false. The `subject` is the name used here for the receiver type.
    /// An `each` over its pack has a name of its own.
    fn term_says(
        &mut self,
        node: &SourceUse,
        positive: bool,
        subject: &Type,
        part: &PartUse<'_>,
        listed: &mut Listed<'_, 'a>,
    ) -> Said {
        let node = &node.condition_term();
        // GEN-3, GEN-10: a denied inequality states equality, including
        // inside an each where the subject is the bound pack element.
        let predicate = match (node.predicate(), positive) {
            (Some(Predicate::Not), _) => {
                let Some(inner) = node.operand(Operand::Sole) else {
                    return Said::Nothing;
                };
                return self.term_says(&inner, !positive, subject, part, listed);
            }
            (Some(Predicate::NotEqual), false) => Some(Predicate::Equal),
            (Some(Predicate::And), false) => Some(Predicate::Or),
            (Some(Predicate::Or), false) => Some(Predicate::And),
            (_, false) => return Said::Nothing,
            (_, true) if node.quantifier() == Some(CollectionMode::All) => {
                return self.each_says(node, subject, part, listed);
            }
            (predicate, true) => predicate,
        };
        let env = std::rc::Rc::clone(&self.env);
        let written = |node: &SourceUse| env.written_of(node.owner, node.used).cloned();
        let names = |node: &SourceUse| {
            written(node).is_some_and(|ty| same_type(&ty, subject) == Some(true))
        };
        let types: Option<Vec<Type>> = match predicate {
            Some(connective @ (Predicate::And | Predicate::Or)) => {
                let Some((left, right)) = node.predicate_pair() else {
                    return Said::Nothing;
                };
                let first = self.term_says(&left, positive, subject, part, listed);
                let both = connective == Predicate::And;
                // A type that is only read decides an assignment wherever it
                // is listed.
                if !part.assigned && first == if both { Said::Has } else { Said::Lacks } {
                    return first;
                }
                let second = self.term_says(&right, positive, subject, part, listed);
                return if both {
                    first.both_say(second)
                } else {
                    first.either_says(second)
                };
            }
            // A bare parameter's own bounds are joined in the finite domains.
            Some(Predicate::Membership) => match node.predicate_pair() {
                Some((left, right)) if names(&left) => {
                    if right.ungrouped().category_operand() {
                        let within = Categories::written(&right.ungrouped());
                        return part.of_struct(within.within(Categories::ANY_STRUCT));
                    }
                    let within = right.constraint_set().then(|| right.parts());
                    within.and_then(|types| types.map(|part| written(&part)).collect())
                }
                _ => None,
            },
            Some(Predicate::Equal) => node.predicate_pair().and_then(|(left, right)| {
                let other = if names(&left) {
                    right
                } else {
                    names(&right).then_some(left)?
                };
                Some(vec![written(&other)?])
            }),
            // GEN-3e: a T that is an S has the fields of S.
            Some(Predicate::Is) => node
                .predicate_pair()
                .filter(|(left, _)| names(left))
                .and_then(|(_, right)| Some(vec![written(&right)?])),
            // GEN-16: the named requirement of the call that the use is.
            Some(Predicate::Call) => {
                let stated =
                    self.requirement_of(node, &[])
                        .is_some_and(|(operator, operands, ..)| {
                            Some(operator) == part.operator
                                && operands.len() == 2 + usize::from(part.writing)
                                && same_type(&operands[0], subject) == Some(true)
                                && operands[1] == *part.key
                                && (!part.writing || self.takes_value(part, &operands[2]))
                        });
                return if stated { Said::Has } else { Said::Nothing };
            }
            _ => None,
        };
        self.types_say(types.unwrap_or_default(), part, listed)
    }

    /// GEN-10: an `each` over the types or the keys of the pack that the type
    /// used is a member of speaks of that member, and one over the fields of a
    /// type says that it is a struct: it holds of nothing else.
    fn each_says(
        &mut self,
        node: &SourceUse,
        subject: &Type,
        part: &PartUse<'_>,
        listed: &mut Listed<'_, 'a>,
    ) -> Said {
        if let Some((_, of)) = node.iteration_domain().and_then(field_view) {
            return part.of_struct(matches!((self.binding(&of), subject),
                (Some(Binding::Local { at, .. }), Type::Parameter { at: of, .. }) if at == of));
        }
        let Type::PackMember { pack, name, .. } = subject else {
            return Said::Nothing;
        };
        if node.iteration_domain().and_then(pack_view).is_none() {
            return Said::Nothing;
        }
        let Some(each) = (self.pack_predicate(node)).filter(|each| each.pack == *pack) else {
            return Said::Nothing;
        };
        let keys_of = (!each.of_types).then_some((*pack, name.as_str()));
        let bound = quantified_type((&each.name, each.bound), keys_of);
        self.term_says(&each.body, true, &bound, part, listed)
    }
}

/// Whether `types` leaves open what the type is: it is empty, or one of them
/// is a parameter.
fn leave_type_open(types: &[Type]) -> bool {
    types.is_empty() || types.iter().any(bare_parameter)
}

/// A type of which nothing is known without the `requires`.
fn bare_parameter(ty: &Type) -> bool {
    names_parameter(ty) && matches!(ty, Type::Parameter { .. } | Type::PackMember { .. })
}
