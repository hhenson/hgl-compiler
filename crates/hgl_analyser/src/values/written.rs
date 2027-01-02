//! What the typing pass asks of a written operand (`written_use`). Carry the
//! use, including a group's origin, across calls to other readers and
//! candidate trials.

use crate::body::terms::{
    Aggregate, CollectionMode, CoreName, Head, Literal, Match, NameKey, Operand, Role,
};
use crate::body::{Term, TokenSite, walk};
pub(super) use crate::written_use::{OperandUses, Written, modifier, same_operand};

/// The parts of a slice as they are written, in brackets or in a call.
#[derive(Clone, Copy)]
pub(super) struct WrittenSlice<'w> {
    /// The whole slice.
    pub(super) node: Written<'w>,
    /// What is sliced.
    pub(super) base: Written<'w>,
    pub(super) begin: Option<Written<'w>>,
    pub(super) end: Option<Written<'w>>,
    pub(super) step: Option<Written<'w>>,
    /// The option `closed`, which a written call alone gives.
    pub(super) closed: Option<Written<'w>>,
}

impl<'w> WrittenSlice<'w> {
    /// The parts of `x[a:b:c]`, `None` where `x` is missing.
    pub(super) fn brackets(node: Written<'w>) -> Option<Self> {
        Some(Self {
            node,
            base: node.operand(Operand::Base)?,
            begin: node.operand(Operand::Begin),
            end: node.operand(Operand::End),
            step: node.operand(Operand::Step),
            closed: None,
        })
    }

    /// Whether `part` is the step, which is an `i64`, and not an end, which
    /// is an `i64?` (EXPR-35).
    pub(super) fn is_step(&self, part: Written<'_>) -> bool {
        self.step.is_some_and(|step| step.site() == part.site())
    }
}

impl<'a> Written<'a> {
    /// Keep a use in a trial or deferred selection beyond this borrow.
    pub(super) fn retain(self) -> super::SourceUse {
        super::SourceUse {
            store: self.store.clone(),
            owner: self.owner,
            used: self.used,
        }
    }

    /// EXPR-35: `x[a:b:c]`, and no grouping around one.
    pub(super) fn slices(self) -> bool {
        self.direct()
            && matches!(
                self.term(),
                Term::Apply {
                    head: Head::Identity(CoreName::Slice),
                    ..
                }
            )
    }

    /// UNIT-10: the identifier written by a bare, unqualified lexical
    /// reference at this occurrence (neither grouped, qualified nor applied).
    pub(super) fn bare_name(self) -> Option<&'a str> {
        let own = self.own();
        if own.used.at != self.body().term_site(own.used.term) {
            return None;
        }
        let Term::Ref(NameKey::Lexical(path)) = self.body().term(own.used.term) else {
            return None;
        };
        let [token] = path.as_slice() else {
            return None;
        };
        token.is_identifier().then_some(token.text.as_ref())
    }

    /// The identifier written here, including a qualified reference.
    pub(super) fn name(self) -> Option<&'a TokenSite> {
        walk::name(self.body(), self.used)
    }

    /// EXPR-2: labels and values in argument order. Configuration, generic
    /// arguments and spreads are separate inputs.
    pub(super) fn arguments(self) -> impl Iterator<Item = (Option<&'a TokenSite>, Self)> {
        self.inputs().iter().filter_map(move |input| {
            let label = match &input.role {
                Role::Labelled(name) => Some(name),
                Role::Positional => None,
                _ => return None,
            };
            // EXPR-2: skip tokens recovered outside an argument.
            if self.body().origin(input.at).form != crate::body::WrittenForm::Arg {
                return None;
            }
            Some((label, self.child_use(input.value)?))
        })
    }

    /// EXPR-8: placeholders written as sequence entries or as parts of colon entries.
    pub(super) fn sequence_holes(self) -> Vec<Self> {
        let mut holes = Vec::new();
        for entry in self.entries().filter(|entry| entry.direct()) {
            if entry.pair() {
                holes.extend(entry.entries().filter(|part| part.is_placeholder()));
            } else if entry.is_placeholder() {
                holes.push(entry);
            }
        }
        holes
    }

    /// A written placeholder (EXPR-8, TST-7).
    pub(super) fn is_placeholder(self) -> bool {
        self.direct() && matches!(self.term(), Term::Atom(Literal::Absent))
    }

    /// A null literal through grouping (TYPE-14).
    pub(super) fn null(self) -> bool {
        matches!(self.ungrouped().term(), Term::Atom(Literal::Null))
    }

    /// TYPE-7: a member without a receiver.
    pub(super) fn implied(self) -> bool {
        matches!(
            self.term(),
            Term::Apply {
                head: Head::Identity(CoreName::GetAttr),
                ..
            }
        ) && self.operand(Operand::Base).is_none()
    }

    /// EXPR-9: the empty sequence and brace literals need an expected type.
    pub(super) fn empty_collection(self) -> bool {
        matches!(
            self.aggregate(),
            Some(Aggregate::Sequence | Aggregate::Braces)
        ) && self.inputs().is_empty()
    }

    /// EXPR-17 and CTRL-10: only these values inherit a collection context.
    pub(super) fn contextual_values(self) -> impl Iterator<Item = Self> {
        let mut one = None;
        let mut branches = &[][..];
        match self.term() {
            Term::Iterate {
                collect: CollectionMode::List,
                body,
                ..
            } => one = self.child_use(*body),
            Term::Region {
                tail: Some(tail), ..
            } => {
                // CTRL-10: a block tail wraps the expression in a statement.
                // Follow that edge before EXPR-1 strips any parentheses.
                let mut value = self.to(*tail).own().used;
                if let Some(inner) = self.body().origin(value.at).wrapped {
                    value.at = inner;
                }
                one = self.child_use(value);
            }
            Term::Select { arms, .. }
                if arms
                    .first()
                    .is_some_and(|arm| matches!(arm.test, Match::Boolean(_))) =>
            {
                branches = arms
            }
            _ => {}
        }
        one.into_iter().chain(
            branches
                .iter()
                .filter_map(move |arm| self.child_use(arm.body)),
        )
    }

    /// EXPR-9 and TYPE-5 distinguish keyed braces from an explicit set.
    pub(super) fn keyed(self) -> bool {
        self.aggregate() == Some(Aggregate::Braces)
            && walk::form(self.body(), self.used) == crate::body::WrittenForm::Keyed
    }

    /// ERR-13: an unqualified tag selects the result side through EXPR-1 grouping.
    pub(super) fn tagged_payload(self) -> Option<(bool, Self)> {
        let success = crate::constant_terms::result_tag(self.body(), self.used)?;
        let mut arguments = self.arguments();
        let (name, payload) = arguments.next()?;
        (name.is_none() && arguments.next().is_none()).then_some((success, payload))
    }
}

#[cfg(test)]
mod tests {
    use super::{Written, same_operand};
    use crate::body::{OwnerId, Slot};

    /// Rule 3 (#1647): `bare_name` reads `NameKey::Lexical`, excluding
    /// qualified paths, grouped names, and specializations, and
    /// `same_operand` compares lowered terms across interior comments.
    #[test]
    fn bare_name_and_same_operand_ignore_interior_comments() {
        let store = crate::tests::store(concat!(
            "module m\n",
            "const fn f<A, B, ...Ps>(xs: ...{Ps}) -> i64\n",
            "    requires a::Row in struct || a /* c */ :: /* c */ Row in abstract struct\n",
            "        || Pair<A, B> in struct || Pair<A, /* c */ B> in abstract struct\n",
            "        || Ps[0] in struct || Ps[/* c */ 0] in abstract struct\n",
            "        || (A) in struct || A in abstract struct\n",
            "    => 0\n",
        ));
        let owner = OwnerId(0);
        let root = Written {
            store: &store,
            owner,
            used: store.owner(owner).root(Slot::Requires).unwrap(),
        };
        let mut operands = Vec::new();
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            if let Some(element) = node.operand(crate::body::terms::Operand::Element) {
                operands.push(element);
            } else {
                for slot in [
                    crate::body::terms::Operand::Right,
                    crate::body::terms::Operand::Left,
                ] {
                    if let Some(child) = node.operand(slot) {
                        stack.push(child);
                    }
                }
            }
        }
        assert_eq!(operands.len(), 8);
        assert_eq!(operands[0].bare_name(), None);
        assert_eq!(operands[2].bare_name(), None);
        assert_eq!(operands[6].bare_name(), None);
        assert_eq!(operands[7].bare_name(), Some("A"));
        assert!(same_operand(operands[0], operands[1]));
        assert!(same_operand(operands[2], operands[3]));
        assert!(same_operand(operands[4], operands[5]));
        assert!(!same_operand(operands[6], operands[7]));
        assert!(!same_operand(operands[0], operands[2]));
    }
}
