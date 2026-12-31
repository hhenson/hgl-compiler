//! What a declaration's `requires` says of a bracket or a member read of a
//! value whose type is one of its own type parameters, `v[0]` and `v.bid` of a
//! `T` (GEN-19: "Such a read is a call of an identity, `getitem_` or
//! `getattr_`"). The reader of the read itself ([`super::super::members`])
//! judges each type the `requires` leaves. Part of the `requires` checks
//! ([`super`]).

use super::fields::field_view;
use super::{Categories, RequirementSource, guaranteed_member, pack_view};
use crate::body::terms::{CollectionMode, Predicate};
use crate::declared::{names_parameter, same_type};
use crate::program::{Binding, OperatorRef};
use crate::types::{Argument, Constant, ConstantValue, Type};
use crate::values::operands::{DeclarationOperands, SourceOperands};
use crate::values::pack_lengths::names_pack;
use crate::values::{SourceUse, Typer};

/// A read of a part of a value of a type parameter (GEN-19).
pub(in crate::values) struct PartRead<'r> {
    /// The type parameter, or the member of a type pack.
    pub(in crate::values) of: &'r Type,
    /// The identity that the read calls, where the program has core.
    pub(in crate::values) operator: Option<OperatorRef>,
    /// The type of the index, or the `str` that a member's name is.
    pub(in crate::values) key: &'r Type,
    /// Whether a field of a struct answers it: a member, and no index.
    pub(in crate::values) member: bool,
}

/// One proof that the read has a candidate (GEN-7b, condition 2): the types
/// that each have to admit it. None are left where a category or a named
/// operator requirement states the read itself.
type Proof = Vec<Type>;

impl Typer<'_> {
    /// GEN-7b, condition 2: the proofs that this declaration's `requires`
    /// offers of `read`. The read is known where each type of one of them
    /// admits it. None says that nothing is known of the type.
    pub(in crate::values) fn part_read_proofs(&self, read: &PartRead<'_>) -> Vec<Proof> {
        let program = self.env.program;
        let Some(condition) = self.env.declaration.written_condition(program) else {
            return Vec::new();
        };
        let mut proofs = self.finite_part_types(read.of);
        proofs.extend(self.stated_part_reads(&condition, read.of, read));
        proofs
    }

    /// GEN-10, GEN-17: whether the `requires` speaks of the pack that `member`
    /// is of, and what it says of `member` is not told where it is declared:
    /// an instance may have no such entry, and no types are listed for it.
    pub(in crate::values) fn untold_entry(&self, member: &Type) -> bool {
        let Type::PackMember {
            pack,
            key,
            by_position,
            ..
        } = member
        else {
            return false;
        };
        let program = self.env.program;
        let Some(condition) = self.env.declaration.written_condition(program) else {
            return false;
        };
        !guaranteed_member(program, *pack, key, *by_position)
            && names_pack(program, &condition, *pack)
            && self.finite_part_types(member).is_empty()
    }

    /// GEN-3b: the types that the whole `requires` leaves for `of`, without
    /// those that another part of it rules out. One proof, or none.
    fn finite_part_types(&self, of: &Type) -> Vec<Proof> {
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
        // GEN-3b.5: an empty domain supplies no evidence.
        let mut distinct: Vec<Type> = Vec::new();
        for ty in types {
            if !distinct.contains(&ty) {
                distinct.push(ty);
            }
        }
        if distinct.is_empty() || distinct.iter().any(bare_parameter) {
            return Vec::new();
        }
        vec![distinct]
    }

    /// The proofs in `node` where it holds, with `subject` what it calls the
    /// type read: an `each` over the pack of that type has a name of its own.
    /// A conjunction offers those of each side. Under `||` each side has to
    /// prove the read, so a proof of the whole is one of each.
    fn stated_part_reads(
        &self,
        node: &SourceUse,
        subject: &Type,
        read: &PartRead<'_>,
    ) -> Vec<Proof> {
        let node = &node.condition_term();
        if node.quantifier() == Some(CollectionMode::All) {
            return self.quantified_part_reads(node, subject, read);
        }
        let written = |node: &SourceUse| self.env.written_of(node.owner, node.used).cloned();
        let names = |node: &SourceUse| {
            written(node).is_some_and(|ty| same_type(&ty, subject) == Some(true))
        };
        // A bare parameter's own bounds are joined in the finite domains.
        let listed = |types: Option<Vec<Type>>| {
            types
                .filter(|types| !types.is_empty() && !types.iter().any(bare_parameter))
                .into_iter()
                .collect()
        };
        match node.predicate() {
            Some(connective @ (Predicate::And | Predicate::Or)) => {
                let Some((left, right)) = node.predicate_pair() else {
                    return Vec::new();
                };
                let mut left = self.stated_part_reads(&left, subject, read);
                let right = self.stated_part_reads(&right, subject, read);
                if connective == Predicate::And {
                    left.extend(right);
                    return left;
                }
                left.iter()
                    .flat_map(|one| right.iter().map(|other| [&one[..], other].concat()))
                    .collect()
            }
            Some(Predicate::Membership) => match node.predicate_pair() {
                Some((left, right)) if names(&left) => {
                    if right.ungrouped().category_operand() {
                        let within = Categories::written(&right.ungrouped());
                        let stated = read.member && within.within(Categories::ANY_STRUCT);
                        return stated.then(Vec::new).into_iter().collect();
                    }
                    listed(
                        right
                            .constraint_set()
                            .then(|| right.parts().map(|part| written(&part)).collect())
                            .flatten(),
                    )
                }
                _ => Vec::new(),
            },
            Some(Predicate::Equal) => match node.predicate_pair() {
                Some((left, right)) if names(&left) => listed(written(&right).map(|ty| vec![ty])),
                Some((left, right)) if names(&right) => listed(written(&left).map(|ty| vec![ty])),
                _ => Vec::new(),
            },
            // GEN-3e: a T that is an S has the fields of S.
            Some(Predicate::Is) => match node.predicate_pair() {
                Some((left, right)) if names(&left) => listed(written(&right).map(|ty| vec![ty])),
                _ => Vec::new(),
            },
            // GEN-16: the named requirement of the call that the read is.
            Some(Predicate::Call) => {
                let stated = self.requirement_of(node, &[]).is_some_and(
                    |(operator, operands, _, asking)| {
                        Some(operator) == read.operator
                            && asking.options.is_empty()
                            && matches!(&operands[..], [of, key]
                                if same_type(of, subject) == Some(true) && key == read.key)
                    },
                );
                stated.then(Vec::new).into_iter().collect()
            }
            _ => Vec::new(),
        }
    }

    /// GEN-10: an `each` over the types or the keys of the pack that the type
    /// read is a member of speaks of that member, and one over the fields of
    /// a type says that it is a struct.
    fn quantified_part_reads(
        &self,
        node: &SourceUse,
        subject: &Type,
        read: &PartRead<'_>,
    ) -> Vec<Proof> {
        // GEN-10h: over the fields of what is no struct no `each` holds.
        let fields_of = |name: &SourceUse| {
            matches!((self.binding(name), subject),
                (Some(Binding::Local { at, .. }), Type::Parameter { at: of, .. }) if at == of)
        };
        if let Some((_, of)) = node.iteration_domain().and_then(field_view) {
            let stated = read.member && fields_of(&of);
            return stated.then(Vec::new).into_iter().collect();
        }
        let Type::PackMember { pack, name, .. } = subject else {
            return Vec::new();
        };
        if node.iteration_domain().and_then(pack_view).is_none() {
            return Vec::new();
        }
        let Some(each) = (self.pack_predicate(node)).filter(|each| each.pack == *pack) else {
            return Vec::new();
        };
        let bound = if each.of_types {
            Type::Parameter {
                name: each.name.clone(),
                at: each.bound,
            }
        } else {
            Type::PackMember {
                pack: *pack,
                name: name.clone(),
                key: Constant {
                    text: each.name.clone(),
                    value: ConstantValue::Parameter {
                        name: each.name.clone(),
                        at: each.bound,
                    },
                },
                by_position: false,
                sequence: None,
            }
        };
        self.stated_part_reads(&each.body, &bound, read)
    }
}

/// A type of which nothing is known without the `requires`.
fn bare_parameter(ty: &Type) -> bool {
    names_parameter(ty) && matches!(ty, Type::Parameter { .. } | Type::PackMember { .. })
}
