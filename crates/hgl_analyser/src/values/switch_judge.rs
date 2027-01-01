//! What the labels of a `switch` cover and which repeat (CTRL-6). Part of
//! the typing pass ([`super`]).
//!
//! [`Judgement`] is the one judge. The reader of a `switch` gives it each
//! label as it reads it, and the checks of typed cases give it the labels
//! that [`super::label_values`] prepares. It is pure: it works out no value,
//! types nothing and reports nothing. Its caller says what an answer means.

use std::collections::HashMap;

use hgl_diagnostics::Location;

use crate::hir::LabelValue;
use crate::program::Program;
use crate::types::{ConstantValue, Detail, Scalar, Type};

/// A selector's type that labels can cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Domain {
    /// Both values of a `bool`.
    Bool,
    /// An enum of this many members.
    Enum(usize),
}

impl Domain {
    /// The domain of `ty`; `None` for a type that no number of labels covers.
    pub(crate) fn of(program: &Program, ty: &Type) -> Option<Domain> {
        if *ty == Type::Scalar(Scalar::Bool) {
            return Some(Domain::Bool);
        }
        enum_members(program, ty).map(Domain::Enum)
    }
}

/// How many members the enum `ty` has; `None` for a type that is no enum.
pub(super) fn enum_members(program: &Program, ty: &Type) -> Option<usize> {
    let Type::Named {
        module,
        declaration,
        ..
    } = ty
    else {
        return None;
    };
    match program.modules[*module].details.get(*declaration) {
        Some(Detail::Enum(read)) => Some(read.members.len()),
        _ => None,
    }
}

/// What a label can cover of a [`Domain`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Named {
    /// A side of a `bool`.
    Side(bool),
    /// A member of an enum.
    Member,
}

impl Named {
    /// What a label of the constant `value` covers, as source gives it. A
    /// member of another enum than the selector's counts too: that label has
    /// rejected, and the value it leaves out is no second error (ERR-9).
    pub(super) fn of(value: &ConstantValue) -> Option<Named> {
        match value {
            ConstantValue::Bool(side) => Some(Named::Side(*side)),
            ConstantValue::Member(_) => Some(Named::Member),
            _ => None,
        }
    }
}

/// CTRL-6: when two labels are "compared by resolved value".
pub(crate) trait SameLabel {
    /// Whether the two are known to be one value.
    fn same_label(&self, other: &Self) -> bool;

    /// What finds an equal label with no search: two labels with a key are
    /// one value where their keys are equal, and a label with a key is never
    /// one value with a label without. `None` where only the comparison says.
    fn key(&self) -> Option<LabelValue>;
}

impl SameLabel for LabelValue {
    fn same_label(&self, other: &Self) -> bool {
        self == other
    }

    fn key(&self) -> Option<LabelValue> {
        Some(self.clone())
    }
}

/// As the selector's `==` compares them when the program runs.
impl SameLabel for ConstantValue {
    fn same_label(&self, other: &Self) -> bool {
        self.equals(other) == Some(true)
    }

    fn key(&self) -> Option<LabelValue> {
        None
    }
}

/// One label, as its reader found it.
#[derive(Debug, Clone)]
pub(crate) struct Observed<V> {
    /// Where the label is written.
    pub(crate) at: Location,
    /// Its value; `None` for one not known here, which repeats none.
    pub(crate) value: Option<V>,
    /// What that value covers.
    pub(crate) named: Option<Named>,
    /// Whether an instance gives the label a value that is not known here
    /// (GEN-7 I8).
    pub(crate) waits: bool,
}

/// Whether the labels of a `switch` leave a value of its selector out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Coverage {
    /// The values of the labels name every value of the selector.
    Covered,
    /// They leave values out.
    NotCovered {
        /// How many; `None` where no number of labels covers the selector,
        /// or there is no label.
        left: Option<usize>,
    },
    /// They cover it in each instance that gives the labels still without a
    /// value distinct ones, as a valid instance must (GEN-7 I8).
    Waits,
}

impl Coverage {
    /// Whether the labels cover the selector, here or in each valid instance.
    pub(crate) fn may_cover(self) -> bool {
        !matches!(self, Coverage::NotCovered { .. })
    }
}

/// What is known of the labels of one `switch`, given in the order written.
/// A `default` has no part in it: a caller that has one asks whether it can
/// be reached.
#[derive(Debug)]
pub(crate) struct Judgement<V> {
    /// The labels that are the first of their value, and the first that
    /// covers a value an earlier label has without covering it.
    first: Vec<(V, Location, Option<Named>)>,
    /// Of each value with a key, its first label, and whether a label of it
    /// covers ([`SameLabel::key`]).
    by_key: HashMap<LabelValue, (Location, bool)>,
    repeats: Vec<(Location, Location)>,
    waiting: usize,
    /// Whether any label was given.
    labelled: bool,
}

impl<V: SameLabel> Judgement<V> {
    /// The judgement of no label.
    pub(crate) fn new() -> Self {
        Judgement {
            first: Vec::new(),
            by_key: HashMap::new(),
            repeats: Vec::new(),
            waiting: 0,
            labelled: false,
        }
    }

    /// CTRL-6: takes the next label. Gives the first label of its value
    /// where it repeats one.
    pub(crate) fn observe(&mut self, label: Observed<V>) -> Option<Location> {
        self.labelled = true;
        self.waiting += usize::from(label.waits);
        let value = label.value?;
        let names = label.named.is_some();
        // The first label of this value, and whether one of it covers.
        let (first, covered) = if let Some(key) = value.key() {
            let known = self.by_key.get(&key).copied();
            let (at, covered) = known.unwrap_or((label.at, false));
            self.by_key.insert(key, (at, covered || names));
            (known.map(|_| at), covered)
        } else {
            let same = (self.first.iter()).filter(|(other, ..)| other.same_label(&value));
            same.fold((None, false), |(first, covered), (_, at, named)| {
                (first.or(Some(*at)), covered || named.is_some())
            })
        };
        if let Some(first) = first {
            self.repeats.push((label.at, first));
        }
        if first.is_none() || names && !covered {
            self.first.push((value, label.at, label.named));
        }
        first
    }

    /// Each label that repeats the value of an earlier one, with the first
    /// label of that value, in the order written.
    pub(crate) fn repeats(&self) -> &[(Location, Location)] {
        &self.repeats
    }

    /// What the labels cover of a selector of `domain`.
    pub(crate) fn coverage(&self, domain: Option<Domain>) -> Coverage {
        self.coverage_beside(domain, self.waiting)
    }

    /// The same where `waiting` labels, as the caller counts them, have
    /// their value from an instance.
    pub(super) fn coverage_beside(&self, domain: Option<Domain>, waiting: usize) -> Coverage {
        // A switch of a `default` alone has no covering labels, even over an
        // enum with no members.
        let left = match domain.filter(|_| self.labelled) {
            None => return Coverage::NotCovered { left: None },
            Some(Domain::Bool) => {
                let (true_taken, false_taken) = self.sides();
                usize::from(!true_taken) + usize::from(!false_taken)
            }
            Some(Domain::Enum(members)) => {
                let named = (self.first.iter())
                    .filter(|(.., named)| *named == Some(Named::Member))
                    .count();
                members.saturating_sub(named)
            }
        };
        if left == 0 {
            Coverage::Covered
        } else if waiting >= left {
            Coverage::Waits
        } else {
            Coverage::NotCovered { left: Some(left) }
        }
    }

    /// ERR-9: whether the labels that repeat are as many as the values left
    /// out. Each has rejected, so a value left out for it is no second error.
    pub(super) fn repeats_excuse(&self, domain: Option<Domain>) -> bool {
        matches!(
            self.coverage(domain),
            Coverage::NotCovered { left: Some(left) } if self.repeats.len() >= left
        )
    }

    /// Which sides of a `bool` the labels name, `true` and then `false`.
    pub(super) fn sides(&self) -> (bool, bool) {
        let names = |side| (self.first.iter()).any(|(.., named)| *named == Some(Named::Side(side)));
        (names(true), names(false))
    }

    /// Whether the label at `at` is the first that names its enum member.
    pub(super) fn names_member(&self, at: Location) -> bool {
        (self.first.iter()).any(|(_, other, named)| *other == at && *named == Some(Named::Member))
    }
}

/// CTRL-6: judges the labels of a `switch`, given in the order written.
pub(crate) fn judge_switch<V: SameLabel>(
    labels: impl IntoIterator<Item = Observed<V>>,
) -> Judgement<V> {
    let mut judged = Judgement::new();
    for label in labels {
        judged.observe(label);
    }
    judged
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::MemberOf;
    use hgl_source::{SourceMap, Span};

    const NOT_COUNTED: Coverage = Coverage::NotCovered { left: None };

    fn left(left: usize) -> Coverage {
        Coverage::NotCovered { left: Some(left) }
    }

    /// The place of the label written `n`th.
    fn at(n: u32) -> Location {
        let file = SourceMap::new().add("m.hgl", "").unwrap();
        Location::new(file, Span::new(n, n + 1))
    }

    fn member(name: &str) -> ConstantValue {
        ConstantValue::Member(MemberOf {
            of: None,
            name: name.to_string(),
        })
    }

    /// Labels as source gives them; `None` for one that waits for an instance.
    fn judged(labels: &[Option<ConstantValue>]) -> Judgement<ConstantValue> {
        judge_switch((1..).zip(labels).map(|(n, value)| Observed {
            at: at(n),
            value: value.clone(),
            named: value.as_ref().and_then(Named::of),
            waits: value.is_none(),
        }))
    }

    /// CTRL-6: each side of a `bool`, or each member, covers the selector,
    /// and a value named twice counts once.
    #[test]
    fn values_cover_a_bool_and_an_enum() {
        let (yes, no) = (ConstantValue::Bool(true), ConstantValue::Bool(false));
        let both = judged(&[Some(no), Some(yes.clone())]);
        assert_eq!(both.coverage(Some(Domain::Bool)), Coverage::Covered);
        assert_eq!(both.sides(), (true, true));
        let one = judged(&[Some(yes.clone()), Some(yes)]);
        assert_eq!(one.coverage(Some(Domain::Bool)), left(1));
        assert_eq!(one.sides(), (true, false));
        let members = judged(&[Some(member("a")), Some(member("b")), Some(member("a"))]);
        assert_eq!(members.coverage(Some(Domain::Enum(2))), Coverage::Covered);
        assert_eq!(members.coverage(Some(Domain::Enum(4))), left(2));
        assert!(members.names_member(at(2)) && !members.names_member(at(3)));
    }

    /// CTRL-6: no labels cover an `i64`, and no label covers nothing, even of
    /// an enum with no members.
    #[test]
    fn what_has_no_count_is_not_covered() {
        assert_eq!(
            judged(&[Some(ConstantValue::Int(1)), None]).coverage(None),
            NOT_COUNTED
        );
        assert_eq!(judged(&[]).coverage(Some(Domain::Enum(0))), NOT_COUNTED);
    }

    /// GEN-7 I8: labels that wait are enough where they can name each value
    /// left out.
    #[test]
    fn labels_that_wait_can_cover_the_rest() {
        let judged = judged(&[Some(member("a")), None]);
        assert_eq!(judged.coverage(Some(Domain::Enum(2))), Coverage::Waits);
        assert_eq!(judged.coverage(Some(Domain::Enum(3))), left(2));
        let beside = |waiting| judged.coverage_beside(Some(Domain::Enum(3)), waiting);
        assert!(beside(2).may_cover() && !beside(1).may_cover());
    }

    /// CTRL-6: a repeat is told with the first label of its value. NUM-5:
    /// signed zeros are one value, and a NaN is none.
    #[test]
    fn repeats_name_the_first_label_of_the_value() {
        let values = [7.0, 0.0, f64::NAN, 7.0, -0.0, f64::NAN, 7.0];
        let labels = values.map(|value| Some(ConstantValue::Float(value)));
        let expected = [(at(4), at(1)), (at(5), at(2)), (at(7), at(1))];
        assert_eq!(judged(&labels).repeats(), expected);
    }

    /// ERR-9: a repeat excuses one value left out, and no more.
    #[test]
    fn a_repeat_excuses_one_value() {
        let judged = judged(&[Some(member("a")), Some(member("a"))]);
        assert!(judged.repeats_excuse(Some(Domain::Enum(2))));
        assert!(!judged.repeats_excuse(Some(Domain::Enum(3))));
        assert!(!judged.repeats_excuse(None));
    }

    /// A label that covers nothing does not hide that a later one of the same
    /// value covers: position 0 of another enum, and then of the selector's.
    #[test]
    fn a_label_that_covers_nothing_hides_no_cover() {
        let label = |n, named| Observed {
            at: at(n),
            value: Some(LabelValue::Member(0)),
            named,
            waits: false,
        };
        let judged = judge_switch([label(1, None), label(2, Some(Named::Member))]);
        assert_eq!(judged.coverage(Some(Domain::Enum(1))), Coverage::Covered);
        assert_eq!(judged.repeats(), [(at(2), at(1))]);
    }
}
