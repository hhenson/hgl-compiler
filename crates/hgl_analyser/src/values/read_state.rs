//! The data a typing read keeps, below its readers (layer 7, typing: state).
//!
//! [`super::typer::Typer`] and [`super::read_flow::Flow`] hold these as
//! fields. What fills them and decides from them stays with its reader,
//! as an `impl` in its file or a function there: anonymous bodies in
//! [`super::anonymous`], children in [`super::children`], pair phases in
//! [`super::call_reads`], ties in [`super::nullable_ties`], and memoised
//! readings in [`super::readings`].

use crate::values::operands::SourceOperands;
use std::cell::OnceCell;
use std::collections::HashMap;
use std::rc::Rc;

use hgl_diagnostics::Location;

use super::env::{Env, InstanceArguments};
use super::modes::Modes;
use super::operands::SourceUse;
use super::read_flow::Flow;
use super::read_results::{Observations, ResultsMark, Sinks};
use super::requirement_solver::{SolverContext, SolverFootprint, Tested};
use super::selection::SelectionMark;
use super::typer::{CapturedOutput, Fact};
use crate::body::Site;
use crate::hir::{
    self, BinaryOperator, Callee, Expr, Hook, LabelValue, Local, LocalId, PackKey, Stmt,
    UnaryOperator, ValueCategory,
};
use crate::program::{PatternKey, PendingPattern};
use crate::types::{Argument, ConstantValue, FunctionType, Signature, Type};

// ---- How a value is used ----

/// How a flow expression's result is used.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ValueUse {
    /// A statement or the tail of a function with no result (FN-7).
    Discarded,
    Required,
    /// The inferred tail of a callback can give no result (FN-17).
    Inferred,
}

impl ValueUse {
    pub(super) fn is_used(self) -> bool {
        self != Self::Discarded
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ExpressionFit {
    Value,
    /// TIME-7: a dictionary written to a result publishes each entry.
    Publication,
    /// TIME-7: a direct index at a fixed-list publication may pass on an input.
    FixedListPublication,
    InputPattern,
    /// GEN-2b: a component fitted to a written operator input pattern.
    OperatorInput(Location),
    /// TYPE-10: an unsized list parameter accepts a sized block tail.
    ListParameter,
    /// FN-12: keep the connection until the whole argument is lifted.
    LiftedParameter,
    /// GEN-5c, GEN-2b: a public input before selection, with the site
    /// to report if the call fixed its type in writing.
    LiftedPattern(Option<Location>),
    /// ERR-12, TYPE-14: an intrinsic presence test needs no payload type.
    NullTest,
}

// ---- Anonymous bodies (FN-7, FN-14) ----

impl ExpressionFit {
    /// GEN-5c.6: ask a call for the value that lifting passes.
    pub(super) fn lifts(self) -> bool {
        matches!(self, Self::LiftedParameter | Self::LiftedPattern(_))
    }
}

/// Ordinary fixed values known by an immediate call, by their lexical local.
pub(super) type ImmediateBindings = Vec<(LocalId, Rc<Expr>)>;

/// The fixed signature and lexical boundary of an anonymous body.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Anonymous {
    /// The result the body must give, if any.
    pub(super) result: Option<Type>,
    /// FN-17: infer whether a complete, unwritten result exists.
    pub(super) infer_result: bool,
    /// The first of its own locals. Earlier locals would be captures.
    pub(super) first_local: LocalId,
}

/// The values and calls learned while reading an anonymous body.
pub(super) struct AnonymousFlow {
    /// FN-7: a direct call kept only in the module has no instance selection replay.
    pub(super) direct_only: bool,
    /// Known ordinary values of a direct call's inputs and immutable locals.
    pub(super) immediate_values: Option<ImmediateBindings>,
    /// Direct calls whose category can be revisited along a reached path.
    pub(super) immediate_calls: Vec<(Location, Rc<ImmediateCall>)>,
    /// The children of an enclosing hook's inputs a direct call's body
    /// reads, given it as inputs of its own (FN-14, TIME-1). `None`
    /// where the body is not a direct call's in a hook.
    pub(super) lift: Option<ChildLift>,
}

/// A nested direct call's typed body before its lexical locals are discarded.
pub(super) struct ImmediateCall {
    pub(super) first_local: LocalId,
    pub(super) locals: Vec<Local>,
    pub(super) statements: Vec<Stmt>,
    pub(super) nested_calls: Vec<(Location, Rc<Self>)>,
}

/// The reads of an enclosing hook's temporal children by a direct call's
/// body (TIME-1): each is evaluated where the call is, and the body is
/// given its value, not the whole input, which reads every field.
pub(super) struct ChildLift {
    /// What the hook had proved where the call is written. A child is
    /// lifted only where these admit it; one a test in the body admits
    /// is read where that test is.
    pub(super) facts: Vec<Fact>,
    /// Each child lifted, in the order the body is given them.
    pub(super) reads: Vec<LiftedChild>,
}

/// A child of an enclosing hook's input that a direct call's body is given.
#[derive(Clone)]
pub(super) struct LiftedChild {
    /// The child, as the hook names it.
    pub(super) path: ChildPath,
    /// True where it is read whole, a struct, a tuple or a fixed list.
    pub(super) whole: bool,
    /// The local of the body that holds it.
    pub(super) input: LocalId,
    /// Its read where the call is.
    pub(super) read: Expr,
}

// ---- Children of a temporal input (TIME-1) ----

/// Which entry of an input pack a child path or deferred guard starts at.
/// Before fitting, a negative position on a positional pack stays relative
/// to the pack's end (`FromEnd(k)` for `-k`, `k >= 1`) so it is neither lost
/// nor confused with a fixed position (FN-19, TIME-4).
#[derive(Debug, Clone, PartialEq)]
pub(super) enum EntryKey {
    Key(PackKey),
    FromEnd(u64),
    /// GEN-7a: two projections using the same constant parameter select
    /// the same entry, even though only the instance knows its position.
    Parameter(Location),
    /// FN-19d: an entry of a slice of the pack. Only the instance says which
    /// of the pack's own it is, and it can be any.
    Sliced,
}

impl EntryKey {
    /// True where two pack entry selectors can denote the same entry for
    /// some pack length within `bounds = (minimum, maximum)`.
    pub(super) fn may_match(&self, other: &Self, (minimum, maximum): (u64, Option<u64>)) -> bool {
        if self == other {
            return true;
        }
        let (pos, from_end) = match (self, other) {
            (Self::Parameter(_) | Self::Sliced, _) | (_, Self::Parameter(_) | Self::Sliced) => {
                return true;
            }
            (Self::Key(PackKey::Position(pos)), Self::FromEnd(from_end))
            | (Self::FromEnd(from_end), Self::Key(PackKey::Position(pos))) => {
                (u64::try_from(*pos).ok(), *from_end)
            }
            _ => return false,
        };
        let Some(required) = pos.and_then(|pos| pos.checked_add(from_end)) else {
            return false;
        };
        // Required length must fit in `i64` and lie within the pack's bounds.
        i64::try_from(required).is_ok()
            && required >= minimum
            && maximum.is_none_or(|max| required <= max)
    }
}

/// TIME-4, GEN-7a: true where two opposite-sign integer positions can name
/// the same element of a fixed-length list `list<T, N>` or tuple, whose
/// length `N = pos - neg` must fit in a positive `i64`.
pub(super) fn opposite_sign_possible_length(a: i64, b: i64) -> bool {
    match (a >= 0, b >= 0) {
        (true, false) => a.checked_sub(b).is_some(),
        (false, true) => b.checked_sub(a).is_some(),
        _ => false,
    }
}

/// What the length of a collection waits for (GEN-7a).
#[derive(Debug, Clone)]
pub(super) enum LengthTerm {
    /// How many types the pack declared here has.
    Pack(Location),
    /// A constant with no value yet: a generic value parameter, `N`, or an
    /// expression of one that is no sum, `N * M`.
    Constant(ConstantValue),
}

// A constant has no `==` of its own: two are one where they are known to be.
impl PartialEq for LengthTerm {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Pack(left), Self::Pack(right)) => left == right,
            (Self::Constant(left), Self::Constant(right)) => left.same(right) == Some(true),
            _ => false,
        }
    }
}

/// The length of a fixed list or a tuple as a sum, each term with how many
/// times it counts: `N + 1`, or 2 and the length of `Ts` for
/// `tuple<i64, ...Ts, i64>`.
#[derive(Debug, Clone, Default)]
pub(super) struct Length {
    terms: Vec<(LengthTerm, i128)>,
    constant: i128,
}

impl Length {
    /// The size `value` of a list; `None` where nothing is known of it, not
    /// even that it is the same as itself.
    pub(super) fn of(value: &ConstantValue) -> Option<Self> {
        let sum = match value {
            ConstantValue::Int(value) => {
                return Some(Self {
                    terms: Vec::new(),
                    constant: i128::from(*value),
                });
            }
            ConstantValue::Unary(UnaryOperator::Negate, inner) => {
                Self::of(inner).and_then(|inner| Self::default().plus(&inner, -1))
            }
            ConstantValue::Binary(operator, left, right) => Self::of(left)
                .zip(Self::of(right))
                .and_then(|(left, right)| match operator {
                    BinaryOperator::Add => left.plus(&right, 1),
                    BinaryOperator::Subtract => left.plus(&right, -1),
                    BinaryOperator::Multiply if left.terms.is_empty() => {
                        Self::default().plus(&right, left.constant)
                    }
                    BinaryOperator::Multiply if right.terms.is_empty() => {
                        Self::default().plus(&left, right.constant)
                    }
                    _ => None,
                }),
            _ => None,
        };
        sum.or_else(|| {
            (value.same(value) == Some(true)).then(|| Self {
                terms: vec![(LengthTerm::Constant(value.clone()), 1)],
                constant: 0,
            })
        })
    }

    /// Counts one more element.
    pub(super) fn add_one(&mut self) {
        self.constant += 1;
    }

    /// Counts the types of the pack declared at `pack`.
    pub(super) fn add_pack(&mut self, pack: Location) {
        let term = LengthTerm::Pack(pack);
        match self.terms.iter_mut().find(|(known, _)| *known == term) {
            Some((_, times)) => *times += 1,
            None => self.terms.push((term, 1)),
        }
    }

    /// This less `count` elements.
    fn less(&self, count: i128) -> Option<Self> {
        let mut rest = self.clone();
        rest.constant = rest.constant.checked_sub(count)?;
        Some(rest)
    }

    /// How many times `term` counts.
    fn times(&self, term: &LengthTerm) -> i128 {
        self.terms
            .iter()
            .find(|(known, _)| known == term)
            .map_or(0, |(_, times)| *times)
    }

    /// This and `times` of `other`; `None` where a number overflows.
    fn plus(&self, other: &Self, times: i128) -> Option<Self> {
        let mut sum = self.clone();
        sum.constant = sum
            .constant
            .checked_add(other.constant.checked_mul(times)?)?;
        for (term, count) in &other.terms {
            let count = count.checked_mul(times)?;
            match sum.terms.iter_mut().find(|(known, _)| known == term) {
                Some((_, known)) => *known = known.checked_add(count)?,
                None => sum.terms.push((term.clone(), count)),
            }
        }
        sum.terms.retain(|(_, count)| *count != 0);
        Some(sum)
    }
}

/// What the steps of one path ask of the lengths they count from, for a guard
/// written from one end to admit a read written from the other (TIME-4).
/// The lengths are one instance's, so they are asked together (GEN-7a).
#[derive(Debug, Default)]
pub(super) struct LengthConstraints {
    /// Each is a sum that is zero.
    equal: Vec<Length>,
    /// Each is a sum that is not below zero.
    at_least: Vec<Length>,
}

impl LengthConstraints {
    /// Asks that positions `guard` and `read` of a collection of `length`
    /// elements are both in it, and are one.
    pub(super) fn same_element(&mut self, length: &Length, guard: i64, read: i64) {
        for position in [guard, read].map(i128::from) {
            let fewest = if position < 0 {
                -position
            } else {
                position + 1
            };
            self.at_least.extend(length.less(fewest));
        }
        if (guard < 0) != (read < 0) {
            let exact = (i128::from(guard) - i128::from(read)).abs();
            self.equal.extend(length.less(exact));
        }
    }

    /// False where no lengths meet every constraint at once. `bounds` gives
    /// the fewest and the most a term can come to. True also where the
    /// arithmetic is given up: the instance then decides.
    pub(super) fn can_hold(self, bounds: &dyn Fn(&LengthTerm) -> (i128, i128)) -> bool {
        self.solve(bounds).unwrap_or(true)
    }

    /// [`LengthConstraints::can_hold`], or `None` where a number overflows.
    fn solve(mut self, bounds: &dyn Fn(&LengthTerm) -> (i128, i128)) -> Option<bool> {
        if !whole_numbers_meet(self.equal.clone())? {
            return Some(false);
        }
        // Each equality gives one term by the others, everywhere else.
        for at in 0..self.equal.len() {
            let row = self.equal[at].clone();
            let Some((term, times)) = row.terms.first() else {
                if row.constant != 0 {
                    return Some(false);
                }
                continue;
            };
            let others = self.equal.iter_mut().enumerate();
            for other in others
                .filter_map(|(other, sum)| (other != at).then_some(sum))
                .chain(&mut self.at_least)
            {
                let count = other.times(term);
                if count != 0 {
                    // Scaled by a positive number, a sum keeps its sign.
                    *other = Length::default()
                        .plus(other, times.checked_abs()?)?
                        .plus(&row, count.checked_mul(-times.signum())?)?;
                }
            }
        }
        // An equality is a sum neither below zero nor above it.
        let mut sums = self.at_least;
        for sum in &self.equal {
            sums.push(sum.clone());
            sums.push(Length::default().plus(sum, -1)?);
        }
        let mut ranges: Vec<(LengthTerm, (i128, i128))> = Vec::new();
        for (term, _) in sums.iter().flat_map(|sum| &sum.terms) {
            if !ranges.iter().any(|(known, _)| known == term) {
                ranges.push((term.clone(), bounds(term)));
            }
        }
        // Each pass narrows the ranges by every sum. One that narrows for
        // ever is left to the instance after as many passes as there are
        // sums to carry a bound across.
        for _ in 0..=sums.len() {
            let before = ranges.clone();
            for sum in &sums {
                let mut most = sum.constant;
                for (term, times) in &sum.terms {
                    let (_, (low, high)) = ranges.iter().find(|(known, _)| known == term)?;
                    let end = if *times > 0 { high } else { low };
                    most = most.checked_add(times.checked_mul(*end)?)?;
                }
                if most < 0 {
                    return Some(false);
                }
                for (term, times) in &sum.terms {
                    let (_, (low, high)) = ranges.iter_mut().find(|(known, _)| known == term)?;
                    // The others give at most `most` less this one's part, so
                    // it can stand no further than this from its best end.
                    let room = most / times.checked_abs()?;
                    if *times > 0 {
                        *low = (*low).max(high.checked_sub(room)?);
                    } else {
                        *high = (*high).min(low.checked_add(room)?);
                    }
                    if low > high {
                        return Some(false);
                    }
                }
            }
            if ranges == before {
                break;
            }
        }
        Some(true)
    }
}

/// False where no whole numbers, of any size, make every sum of `equal` zero
/// at once: `2 * M + 2 * K - 1` is never zero, and `2 * M + N - 4` and
/// `2 * K + N - 3` never both are. `None` where a number overflows.
fn whole_numbers_meet(mut equal: Vec<Length>) -> Option<bool> {
    while let Some(mut row) = equal.pop() {
        // Euclid's algorithm on the row's counts. Its least counted term is
        // written as a new whole number less what it divides out of the
        // others, in every sum. The counts left over are smaller each time,
        // until one term is left, or none.
        while let Some((term, least)) = row
            .terms
            .iter()
            .min_by_key(|(_, times)| times.unsigned_abs())
            .cloned()
        {
            let last = row.terms.len() == 1;
            if last && row.constant.checked_rem(least)? != 0 {
                return Some(false);
            }
            // What to add for each time the term counts. The last term is
            // replaced by its value, and any other stands for the new number.
            let mut change = Length::default();
            for (other, times) in &row.terms {
                let share = if *other != term {
                    times.checked_div(least)?.checked_neg()?
                } else if last {
                    -1
                } else {
                    0
                };
                change.terms.push((other.clone(), share));
            }
            if last {
                change.constant = row.constant.checked_div(least)?.checked_neg()?;
            }
            for sum in std::iter::once(&mut row).chain(&mut equal) {
                *sum = sum.plus(&change, sum.times(&term))?;
            }
        }
        if row.constant != 0 {
            return Some(false);
        }
    }
    Some(true)
}

/// A child of a temporal input that the program names when it is
/// compiled: the input, and each step from it to the child in turn.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ChildPath {
    /// The temporal input.
    pub(super) input: LocalId,
    /// Which physical input of a pack the path starts at.
    pub(super) entry: Option<EntryKey>,
    /// The steps from it, outermost first. None for the input itself.
    pub(super) steps: Vec<Step>,
}

/// One step from a collection to a child of it, named as a constant.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Step {
    /// A struct's field, by its position among the struct's members.
    Field(usize),
    /// A list's or a tuple's position, or a dictionary's integer key.
    Position(i64),
    /// A constant position on a fixed-length collection whose size depends
    /// on generic arguments (`list<T, N>` or a variable-length tuple pack),
    /// where opposite-sign indices can alias in an instance (TIME-4, GEN-7a).
    DependentPosition(i64),
    /// GEN-7a: two guards count the same position from opposite ends.
    /// Keep both indices (front, back) so a later read needs the same length.
    BothEnds(i64, i64),
    /// A dictionary's key of another kind, by its value: a string, a
    /// bool, a float or a member of the key's enum.
    Key(LabelValue),
    /// A step into a pack's entry that only the instance names, `legs[K]`
    /// of a guard or a read through a slice (GEN-7a).
    Awaited,
}

impl Step {
    /// TIME-4, GEN-7a: the position two guards can both name. An awaited
    /// index takes the constraint from the other guard. Lengths shared by
    /// several steps are checked together by [`LengthConstraints`].
    pub(super) fn intersection(&self, other: &Self) -> Option<Self> {
        match (self, other) {
            (Self::Awaited, step) | (step, Self::Awaited) => Some(step.clone()),
            (Self::DependentPosition(a), Self::DependentPosition(b))
                if opposite_sign_possible_length(*a, *b) =>
            {
                Some(Self::BothEnds(*a.max(b), *a.min(b)))
            }
            (Self::BothEnds(a, b), Self::DependentPosition(i))
            | (Self::DependentPosition(i), Self::BothEnds(a, b))
                if i == a || i == b =>
            {
                Some(Self::BothEnds(*a, *b))
            }
            _ => (self == other).then(|| self.clone()),
        }
    }
}

/// One step of a child's path as it is written, before the shape it is
/// read from is known (GEN-7).
#[derive(Debug, Clone)]
pub(super) enum WrittenStep {
    /// A member, by the name written.
    Member(String),
    /// A member whose name each instance gives (GEN-8c).
    InstanceMember(ConstantValue),
    /// A constant index or key. It can name a generic value parameter.
    Constant(ConstantValue),
    /// An index known only when the program runs (TIME-1).
    Runtime,
}

// A constant has no `==` of its own: two are one where they are known to be.
impl PartialEq for WrittenStep {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Member(left), Self::Member(right)) => left == right,
            (Self::Constant(left), Self::Constant(right))
            | (Self::InstanceMember(left), Self::InstanceMember(right)) => {
                left.same(right) == Some(true)
            }
            (Self::Runtime, Self::Runtime) => true,
            _ => false,
        }
    }
}

impl WrittenStep {
    /// False where a child read by this step is another than the one a
    /// guard names by `guard`, whatever the shape turns out to be. A
    /// constant that names a generic value parameter can still be the same.
    fn may_be(&self, guard: &Self) -> bool {
        match (self, guard) {
            (Self::Member(read), Self::Member(guard)) => read == guard,
            (Self::Constant(read), Self::Constant(guard)) => {
                read.equals(guard) != Some(false)
                    || matches!(
                        (read, guard),
                        (ConstantValue::Int(a), ConstantValue::Int(b))
                            if opposite_sign_possible_length(*a, *b)
                    )
            }
            // GEN-8c: the instance says which member it is.
            (Self::InstanceMember(_), Self::Member(_) | Self::InstanceMember(_))
            | (Self::Member(_), Self::InstanceMember(_)) => true,
            _ => false,
        }
    }
}

/// What a test tells us about a path before fitting (TIME-1, TIME-9).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum DeferredProof {
    /// The endpoint is valid. Its payload might be atomic (TYPE-9).
    Valid,
    /// A guard below this path or its own `all_valid` proves it has children.
    Collection,
    /// Its immediate children are all valid.
    AllValid,
}

/// GEN-7: a prefix can match even if only the instance says which
/// member or element a step selects.
pub(super) fn may_prefix(guard: &[WrittenStep], read: &[WrittenStep]) -> bool {
    guard.len() <= read.len()
        && read
            .iter()
            .zip(guard)
            .all(|(read, guard)| read.may_be(guard))
}

/// The input and path captured by an inferred `let` (ERR-14). A path
/// with a runtime index still has a known root.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ChildOrigin {
    pub(super) input: LocalId,
    pub(super) entry: Option<EntryKey>,
    /// FN-19d: an entry of a slice of the pack, which waits for the instance.
    pub(super) sliced: bool,
    pub(super) steps: Option<Vec<Step>>,
    /// GEN-7: the path needs the instance to supply a receiver shape.
    pub(super) dependent: bool,
    /// GEN-7, ERR-14: a pack child whose steps await the entry's type.
    pub(super) deferred: Option<Vec<WrittenStep>>,
    /// The steps to the collection the last step is into, where each is
    /// named when the program is compiled, whether or not the last one is:
    /// `xs` of `xs[i]`. A dependent dot path keeps its nearest known
    /// ancestor here. `None` for the input itself.
    pub(super) parent: Option<Vec<Step>>,
    /// True where the last step is into a dictionary or an unsized list,
    /// which may not hold the child it names.
    pub(super) may_be_absent: bool,
}

// ---- Packs bound to a local ----

/// FN-19d: the pack that a slice of one is. It holds no value: each entry is
/// the parameter pack's own.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PackSlice {
    /// The parameter pack sliced, through any slice between.
    pub(super) origin: LocalId,
    /// The entries taken of it, in the order of the walk, each by its place
    /// among the instance's inputs. The slice's own keys are their places
    /// here, counted from 0. `None` until an instance says how many entries
    /// the pack has.
    pub(super) taken: Option<Vec<usize>>,
    /// The fewest and the most entries it takes, of a pack of any length its
    /// declaration admits (GEN-10). The fewest is 0 where that is not known.
    pub(super) extent: (u64, Option<u64>),
}

/// The compile-time shape of a pack bound by `let` (FN-19).
#[derive(Debug, Clone, PartialEq)]
pub(super) enum BoundPack {
    /// This binding awaits the instance or a condition's constant value.
    /// Keep the comprehension for declaration-time requirement trials.
    Deferred(Option<SourceUse>),
    /// This binding refers to the same entries as another pack.
    Alias(LocalId),
    /// Each entry is initialized once, in pass order, in its own local.
    Entries(Vec<(PackKey, LocalId, Rc<Expr>)>),
    /// Entries of a parameter pack that a slice of it takes (FN-19d).
    Slice(PackSlice),
}

// ---- The phases of a pair call (FN-4) ----

/// Per call site, each lexical scope and expected type has its own result.
pub(super) type PairResults<T> = HashMap<Site, Vec<(PairScope, Option<Type>, T)>>;

/// One pair call, including its tentative and committed readings.
/// Descendant probes can reuse categories in the same lexical scope.
#[derive(Clone)]
pub(super) struct PairPhases {
    pub(super) scope: Location,
    pub(super) call: SourceUse,
    pub(super) categories: PairResults<(ValueCategory, bool)>,
    pub(super) probe_types: PairResults<Type>,
    /// The value signature's inferred result when checking a callback-dependent
    /// pair. A discarded reading has no flow or bindings to replay.
    pub(super) independent_value_results: PairResults<Option<Type>>,
    /// #1649: each local's reads by preorder, for membership in a call.
    pub(super) local_reads: OnceCell<HashMap<Location, Vec<u32>>>,
}

// Rollback compares the selection context, not the memoized probe answers.
impl PartialEq for PairPhases {
    fn eq(&self, other: &Self) -> bool {
        self.scope == other.scope && self.call == other.call
    }
}

impl std::fmt::Debug for PairPhases {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PairPhases")
            .field("scope", &self.scope)
            .field("call", &self.call.span())
            .finish_non_exhaustive()
    }
}

/// The state a phase read starts with. A repeated read can be in a
/// different block, branch, or candidate trial, with different local
/// types, assignments or proof of presence.
#[derive(Clone)]
pub(super) struct PairScope {
    pub(super) locals: Vec<Local>,
    pub(super) assigned: Vec<bool>,
    pub(super) facts: Vec<Fact>,
    pub(super) aliases: HashMap<LocalId, LocalId>,
    pub(super) children: HashMap<LocalId, ChildOrigin>,
    pub(super) captures: HashMap<LocalId, CapturedOutput>,
    pub(super) anonymous: Option<Anonymous>,
    pub(super) immediate_values: Option<ImmediateBindings>,
    pub(super) hook: Option<Hook>,
    pub(super) callable: Option<Site>,
    pub(super) naming: Option<Location>,
    pub(super) binding_child: Option<Location>,
    pub(super) designating: Option<Location>,
    pub(super) lifted_call: Option<Location>,
    pub(super) range_bindings: Vec<LocalId>,
    pub(super) generic_bindings: Vec<(Location, Argument)>,
    /// CTRL-16: the names of the loop passes, each with its constant.
    pub(super) pass_bindings: Vec<(Location, Argument)>,
    pub(super) instance: Option<InstanceArguments>,
    pub(super) evaluation: PairEvaluation,
    pub(super) returned: bool,
    pub(super) projected_locals: bool,
}

/// Reading a callback, a pack pass, or an eval can change the context of
/// nested expressions without changing their written location.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct PairEvaluation {
    pub(super) graph: bool,
    pub(super) compile_time: bool,
    pub(super) testing: bool,
    pub(super) value_code: bool,
    pub(super) evaluating: bool,
    pub(super) integration: bool,
    pub(super) generating: bool,
    pub(super) valued: u32,
    pub(super) under_test: usize,
}

// ---- Ties on a nullable operand (GEN-5, GEN-16) ----

/// GEN-10: on a pass of `each E in types(Ps)` or `any E in types(Ps)`,
/// the name `E` stands for one entry of the pack `Ps`. GEN-17: on a pass
/// of `each k in arg_keys(Ps)`, `k` is that entry's key, and `Ps[k]` the
/// entry. A requirement in the body is asked with one of these for each
/// such quantifier it is in.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PackEntry {
    /// Where the quantifier's name is bound.
    pub(super) name: Location,
    /// The generic parameter that declares the pack.
    pub(super) pack: Location,
    /// The entry's position in the pack.
    pub(super) position: usize,
    /// GEN-17: the entry's key, where the name stands for that and not
    /// for its type. The key can name an entry of another pack too:
    /// `Ts[k]` on a pass of `each k in arg_keys(Ps)`.
    pub(super) key: Option<PackKey>,
}

/// One requirement as it is asked: where it is written, and the types it
/// is supplied with and asked to give. A quantifier asks one that is
/// written once with other types on each pass, in its operands or in its
/// result arrow alone (GEN-10).
#[derive(Clone, PartialEq)]
pub(super) struct Ask {
    pub(super) site: Site,
    pub(super) operands: Vec<Type>,
    pub(super) result: Option<Type>,
}

/// What a declaration's generic parameters stand for once the reads under
/// judgement are made.
#[derive(Default)]
pub(super) struct AsRead {
    /// The parameters a read changes, each with what it is bound to then.
    pub(super) changed: Vec<(Location, Argument)>,
    /// The declaration's inferred type packs, read or not: how many types
    /// one takes says which parts of a supplied type are its own (GEN-10).
    /// `Rc` shares them, unchanged, among the copies made for each
    /// requirement and quantifier pass.
    pub(super) packs: Rc<[PackAsRead]>,
    /// GEN-17: the key a quantifier pass binds, by where it is bound.
    pub(super) members: Vec<(Location, PackKey)>,
}

/// One type pack as [`AsRead`] has it.
#[derive(Clone)]
pub(super) struct PackAsRead {
    pub(super) at: Location,
    /// How many types it takes.
    pub(super) length: usize,
    /// The types it takes once the reads are made, where those are other
    /// types.
    pub(super) read: Option<Vec<Type>>,
    /// GEN-17: each type's name or position, in the same order.
    pub(super) keys: Vec<PackKey>,
    /// GEN-17a, condition 5: true when the pack was declared by position.
    pub(super) positional: bool,
}

/// What the requirements of the conditions being judged do about ties.
#[derive(Default)]
pub(super) enum Asking {
    /// The conditions of a candidate for a call. A tie is no more than a
    /// requirement that does not hold.
    #[default]
    Call,
    /// The same, noting each requirement as it is asked.
    Noting,
    /// The conditions of a candidate for a requirement. A tie of one whose
    /// operands change once `as_read` is read is a tie on the outer
    /// requirement's operand. A tie on a `T?` the candidate writes itself,
    /// or infers from the requested result, is not. `at_read` is the trial
    /// as the outer reads make it, where they change it.
    Requirement {
        as_read: AsRead,
        at_read: Option<Rc<AtRead>>,
    },
    /// The same conditions at another reading, asked whether they could
    /// hold. One that ties, and whose operands change once `as_read` is
    /// read, is taken to hold. One that does not hold there is told so,
    /// though the reading under judgement gives it other types: the
    /// conditions then fail for more than the tie, and the read is called
    /// for (#1832). While `searching` for a tie none is told, so that each
    /// one is come to.
    Proof { as_read: AsRead, searching: bool },
}

/// A candidate trial for a requirement as the outer reads make it: its
/// generic arguments, its inferred type packs, and its parameters.
pub(super) struct AtRead {
    pub(super) generics: Vec<Argument>,
    pub(super) type_packs: Vec<hir::TypePackArgument>,
    pub(super) taken: Signature,
    /// The operands it is supplied once read, by argument.
    pub(super) read: Vec<Type>,
    /// What the read call asks of its result, and the types the
    /// operator's own requirement admits for it (GEN-8). `None` where
    /// that call would be rejected before any candidate is tried.
    pub(super) call: ReadCall,
    /// The `result<T, error>` the read call asks for, where the trial is
    /// for its success alone and `call` has that `T`.
    pub(super) success: Option<Type>,
}

/// What one trial of a candidate's conditions knows of nullable ties.
#[derive(Default)]
pub(super) struct TieFrame {
    /// The requirements that do not hold for the trial's reading.
    pub(super) blocked: Vec<Ask>,
    pub(super) asking: Asking,
    /// What `asking` took note of. For a proof, a requirement that tied
    /// stands here with the types it is asked with once read.
    pub(super) noted: Vec<Ask>,
    /// The candidate's generic parameters whose read a requirement in
    /// `blocked` refused.
    pub(super) refused: Vec<usize>,
    /// The types the requirement being tested is asked with once the
    /// outer reads are made, where those are other types.
    pub(super) supplied_read: Option<Vec<Type>>,
    /// The result it is asked to give once they are made, where that is
    /// another type.
    pub(super) result_read: Option<Type>,
    /// What the call it names asks of its result once they are made
    /// (GEN-8), where they are.
    pub(super) read_call: Option<ReadCall>,
}

/// What the call a requirement names asks of its result once the outer
/// reads are made, and the types the operator's own requirement admits
/// for it (GEN-8). `None` where that call would be rejected before any
/// candidate is tried (GEN-13).
pub(super) type ReadCall = Option<(Option<Type>, Option<Vec<Type>>)>;

/// What the typer knows of nullable ties.
#[derive(Default)]
pub(super) struct NullableTies {
    /// How many requirement tests so far have had no answer for a tie.
    /// Not rolled back: a test compares it before and after.
    pub(super) count: u32,
    /// The requirements counted, so that a kept answer is counted again
    /// for the next candidate that asks it. One that tied only below
    /// itself is counted again for the same outer reads, of its operands
    /// and of its result (#1886, #1902).
    pub(super) requirements: Vec<(Tested, Option<OuterReads>)>,
    /// Each requirement tested with outer reads, with those reads: whether
    /// it ties below itself depends on them, so a kept answer tells it only
    /// for the same reads.
    pub(super) tested_reads: Vec<(Tested, OuterReads)>,
    pub(super) frame: TieFrame,
    /// The construct whose search for readings was last reported as too
    /// long.
    pub(super) limited: Option<Location>,
    /// The quantifier passes the requirement about to be tested is asked
    /// on (GEN-10). Its test takes them.
    pub(super) passes: Vec<PackEntry>,
}

/// The types a requirement under test is asked with once the outer reads
/// are made, and the result it is asked to give then, where that is
/// another.
pub(super) type OuterReads = (Vec<Type>, Option<Type>);

// ---- Memoised readings (#1039) ----

/// The readings kept for this construct, by written occurrence.
#[derive(Default)]
pub(super) struct Readings<'a> {
    pub(super) by_node: HashMap<Site, Vec<Reading<'a>>>,
    /// How many readings for trials that will be taken back are under
    /// way ([`Typer::trial_expression`]).
    pub(super) trials: u32,
    /// How many times a reading was used again whose effects were not
    /// applied: an impure one, in a trial. A reading around such a use
    /// is not judged pure: what it would have changed was not seen.
    pub(super) unapplied: u64,
}

impl Readings<'_> {
    /// Forgets every reading: a construct begins or ends.
    pub(super) fn clear(&mut self) {
        self.by_node.clear();
    }
}

/// What was expected of a reading.
#[derive(PartialEq)]
pub(super) enum Expected {
    /// A value of this type (`Typer::expression`).
    Value(Type, ExpressionFit),
    /// A call of an operator whose result is this closed type, however
    /// its place is typed, read for this use and this fit
    /// ([`Typer::closed_result`]).
    Closed(Type, ValueUse, ExpressionFit),
    /// A function of this template (FN-17).
    Callback(FunctionType),
}

/// What a reading gave.
#[derive(Clone)]
pub(super) enum Read {
    /// The expression read.
    Value(Expr),
    /// The anonymous function read, and the type it was found to have.
    Callback(Option<(Callee, FunctionType)>),
}

/// One kept reading.
pub(super) struct Reading<'a> {
    /// GEN-5, ERR-10: selection and warning facts follow the cached HIR.
    pub(super) observations: Observations,
    pub(super) expected: Expected,
    pub(super) context: Context<'a>,
    pub(super) read: Read,
    /// FMT-3: these deferred calls have no effect on typing. Replay them
    /// with their HIR even when the original trial was taken back.
    pub(super) patterns: Box<[(PatternKey, PendingPattern)]>,
    /// True when it reported nothing.
    pub(super) clean: bool,
    /// True when it left typing unchanged and all observations can be replayed.
    pub(super) pure: bool,
}

/// The reader's state where a reading begins: what the reading reads
/// besides its syntax and its expected type (see [`super::readings`]).
pub(super) struct Context<'a> {
    /// The environment, held so that it is compared while it lives.
    pub(super) env: Rc<Env<'a>>,
    /// The modes the reading is in.
    pub(super) modes: Modes,
    /// The locals, facts, and assignment and return state.
    pub(super) flow: Flow,
    /// The values a direct anonymous call knows of its inputs.
    pub(super) immediate_values: Option<ImmediateBindings>,
    /// The pair call whose phases are being learnt (FN-4).
    pub(super) pair_scope: Option<Site>,
    /// The capture categories an open graph declaration is checked with.
    pub(super) callback_captures: Vec<ValueCategory>,
    /// How many pair role probes the reading is inside (FN-4).
    pub(super) probing_pair_role: u32,
    /// Which result sinks are collecting.
    pub(super) sinks: Sinks,
    /// The requirement tests underway (GEN-10, GEN-16).
    pub(super) solver: SolverContext,
    /// Whether the construct's allowance was spent: a reading made then
    /// reads less.
    pub(super) spent: bool,
    /// First observation and journal entry of this reading.
    pub(super) results: ResultsMark,
    /// First deferred format call made by this reading.
    pub(super) patterns: usize,
    /// What the reading may change besides the flow: compared after it.
    pub(super) footprint: Footprint,
}

/// The counts and positions a reading that records something moves.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Footprint {
    /// GEN-16i: evidence of which requirements the body uses.
    pub(super) requirement_uses: usize,
    /// TYPE-25.7: what deferred calls say of the keys they pass on.
    pub(super) deferred_keys: usize,
    /// OPS-2: direct calls and type queries kept for a later part check.
    pub(super) deferred_bodies: usize,
    pub(super) type_queries: usize,
    pub(super) immediate_calls: Option<usize>,
    pub(super) graph_immediate_values: Option<usize>,
    pub(super) selection: SelectionMark,
    pub(super) probe_saw_temporal: bool,
    pub(super) solver: SolverFootprint,
    pub(super) spent: bool,
    pub(super) unapplied: u64,
}
