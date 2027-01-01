//! Selection state and ranking over the readings supplied by the typing pass.
//!
//! The typer provides candidate evidence and an exact-match comparison.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use hgl_diagnostics::Location;
use petgraph::{
    Direction::{Incoming, Outgoing},
    algo::toposort,
    graph::DiGraph,
};

use crate::declared::{names_parameter, substitute_with_packs};
use crate::hir::{Expr, ExprKind, TypePackArgument, Value, ValueCategory, dictionary_entries};
use crate::program::{Declaration, DeclarationKind, OperatorRef, Program};
use crate::type_facts::mentions_any;
use crate::types::{
    Argument, Constant, ConstantValue, Detail, GenericKind, GenericParameter, NamedKind, Signature,
    Type,
};

/// A value candidate of an operator: the positions of its module and of
/// its declaration there, and its signature.
pub(super) type Candidate<'a> = (usize, usize, &'a Signature);

/// What a call in a generic body comes to where a generic parameter of
/// the body bears on its candidate ([`super::Typer::select_per_instance`]).
pub(super) enum Settled {
    /// None does: the call is read as any other.
    Elsewhere,
    /// The one candidate selected takes all the body admits (GEN-7b). It
    /// checks the body, though a narrower one may win in an instance.
    Provisional,
    /// The body's `requires` authorises it, and each instance selects
    /// its candidate: what it gives in the body.
    Deferred(Type),
    /// Nothing the body's `requires` states settles it, or a member it
    /// admits has no candidate: the report, at the declaration.
    Rejected(hgl_diagnostics::Diagnostic),
}

/// Candidate selection and cached pair probes for one typing read.
/// The caller supplies the lexical context of a pair probe.
pub(super) struct Selector<'a, P> {
    /// Operand categories learned while probing one pair's arguments.
    pub(super) pair_phases: Option<P>,
    /// An open callback can change a committed named-pair selection (FN-4).
    unsettled_callback_pair: bool,
    /// Hypothetical capture categories used only to check an open graph declaration.
    pub(super) callback_captures: Vec<ValueCategory>,
    /// Nesting depth of `anonymous_pair_category` role probes; lets nested
    /// pair calls skip redundant committed reads during a tentative probe (FN-4).
    pub(super) probing_pair_role: u32,
    /// Set during a tentative role probe when a short-circuited inner pair
    /// selected its temporal definition; rolled back with [`super::Mark`].
    pub(super) probe_saw_temporal: bool,
    /// The operator of core's module each symbol met so far stands for,
    /// by the operator's name; `None` for one the program has not.
    identities: HashMap<&'static str, Option<OperatorRef>>,
    /// The candidates of each operator called so far, by the operator's
    /// module and declaration and whether the temporal ones are among
    /// them. A chain of symbols asks for the same operator's at every
    /// link.
    candidates: HashMap<(usize, usize, bool), Vec<Candidate<'a>>>,
}

/// Observations that a tentative read can undo without copying the caches.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct SelectionMark {
    unsettled_callback_pair: bool,
    probe_saw_temporal: bool,
}

/// Selection context checked by the debug rollback invariant.
#[cfg(debug_assertions)]
#[derive(Debug, PartialEq)]
pub(super) struct SelectionSnapshot<P> {
    pair_phases: Option<P>,
    unsettled_callback_pair: bool,
    callback_captures: Vec<ValueCategory>,
    probing_pair_role: u32,
    probe_saw_temporal: bool,
}

#[cfg(debug_assertions)]
impl<P> SelectionSnapshot<P> {
    /// Exclude the intentionally retained probe evidence from the comparison.
    pub(super) fn keep_role_evidence(&mut self, before: &Self) {
        self.probe_saw_temporal = before.probe_saw_temporal;
    }
}

impl<P> Default for Selector<'_, P> {
    fn default() -> Self {
        Self {
            pair_phases: None,
            unsettled_callback_pair: false,
            callback_captures: Vec::new(),
            probing_pair_role: 0,
            probe_saw_temporal: false,
            identities: HashMap::new(),
            candidates: HashMap::new(),
        }
    }
}

impl<'a, P> Selector<'a, P> {
    /// Record whether a pair still needs a concrete callback phase (FN-4).
    pub(super) fn observe_callback_pair(&mut self, open: bool) {
        self.unsettled_callback_pair |= open;
    }

    /// Whether a committed pair still needs a concrete callback phase (FN-4).
    pub(super) fn unsettled_callback_pair(&self) -> bool {
        self.unsettled_callback_pair
    }

    /// Save the observations mutable during a tentative read.
    pub(super) fn mark(&self) -> SelectionMark {
        SelectionMark {
            unsettled_callback_pair: self.unsettled_callback_pair,
            probe_saw_temporal: self.probe_saw_temporal,
        }
    }

    /// Undo unsettled-pair observations from a tentative or size read.
    pub(super) fn restore_unsettled(&mut self, mark: SelectionMark) {
        self.unsettled_callback_pair = mark.unsettled_callback_pair;
    }

    /// Restore role evidence, with the same exception as the enclosing path.
    pub(super) fn restore_role(&mut self, mark: SelectionMark, keep_flow: bool) {
        if !keep_flow {
            self.probe_saw_temporal = mark.probe_saw_temporal;
        }
    }

    /// Snapshot all selection context checked on debug rollback.
    #[cfg(debug_assertions)]
    pub(super) fn snapshot(&self) -> SelectionSnapshot<P>
    where
        P: Clone,
    {
        SelectionSnapshot {
            pair_phases: self.pair_phases.clone(),
            unsettled_callback_pair: self.unsettled_callback_pair,
            callback_captures: self.callback_captures.clone(),
            probing_pair_role: self.probing_pair_role,
            probe_saw_temporal: self.probe_saw_temporal,
        }
    }

    /// Find the Core operator named by a symbol (GEN-4).
    pub(super) fn identity(
        &mut self,
        program: &Program,
        name: &'static str,
    ) -> Option<OperatorRef> {
        let found = self.identities.entry(name).or_insert_with(|| {
            let core = program.core()?;
            let module = &program.modules[core];
            let declaration = module
                .scope
                .get(name)?
                .iter()
                .copied()
                .find(|&declaration| {
                    module.declarations[declaration].kind == DeclarationKind::Operator
                })?;
            Some(OperatorRef {
                module: core,
                declaration,
            })
        });
        *found
    }

    /// Collect the operator's candidates visible at this call (GEN-5, TST-1),
    /// which `caller` makes.
    pub(super) fn candidates(
        &mut self,
        program: &'a Program,
        caller: &Declaration,
        operator: OperatorRef,
        all: bool,
        test_candidates: Option<crate::TestCandidateScope>,
    ) -> Vec<Candidate<'a>> {
        let key = (operator.module, operator.declaration, all);
        if let Some(found) = self.candidates.get(&key) {
            return found.clone();
        }
        let mut candidates = Vec::new();
        // GEN-5: "A call in a value function or a runtime body selects among
        // the value candidates. A call in a test's or an application's value
        // code (TST-3, UNIT-14) selects among all of them ... A call in
        // composition selects among all of them".
        for (module, declaration, candidate) in
            crate::test_candidates::operator_candidates(program, operator, all)
        {
            let declared = &program.modules[module];
            // TST-1: a test-declared candidate is visible to every test
            // of its module and to the bodies those tests call.
            // UNIT-14: an application's is visible to it alone.
            if declared.application || candidate.test_owner.is_some() {
                program.record_private_operator_use(caller);
            }
            if !crate::TestCandidateScope::sees(program, test_candidates, module, candidate) {
                continue;
            }
            if let Some(Detail::Callable(signature)) = declared.details.get(declaration) {
                candidates.push((module, declaration, signature));
            }
        }
        self.candidates.insert(key, candidates.clone());
        candidates
    }
}

/// Which reading of a call's integer literals R1 and R3 leave.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum LiteralReading {
    /// Every one is the `i64` it is.
    Kept,
    /// One is taken as an `f64`, by a candidate that reads fewer results.
    Widened,
    /// None: a candidate that its condition alone excludes keeps every
    /// literal, beside those that read the fewest results.
    Neither,
}

/// R1, then R3 (GEN-5f, GEN-5h, GEN-5i): the fewest result reads of a
/// candidate admitted with every literal `kept` and with one `widened`,
/// and of one whose types are `fitting` with every literal kept.
pub(super) fn literal_reading(
    kept: Option<usize>,
    fitting: Option<usize>,
    widened: Option<usize>,
) -> LiteralReading {
    match (kept, widened) {
        (_, None) => LiteralReading::Kept,
        (Some(kept), Some(widened)) if kept <= widened => LiteralReading::Kept,
        (_, Some(widened)) if fitting.is_some_and(|reads| reads <= widened) => {
            LiteralReading::Neither
        }
        _ => LiteralReading::Widened,
    }
}

/// Rank admitted readings by result reads, nullable reads, exactness and
/// specificity, and give the pending candidates that could change the
/// selection (ERR-15, GEN-5, GEN-7, GEN-12).
pub(super) fn rank<C>(
    known: Vec<(Vec<usize>, C)>,
    possible: Vec<(usize, C)>,
    generic_operand: bool,
    reads_nullable: impl Fn(&C) -> bool,
    exact: impl Fn(&C, &C) -> Specific,
    structurally_outranks: impl Fn(&C, &C) -> bool,
) -> (Vec<C>, Vec<C>) {
    // ERR-15: rank only candidates taking the fewest result payloads.
    let fewest = known.iter().map(|(reads, _)| reads.len()).min();
    let mut selected = known
        .into_iter()
        .filter_map(|(reads, chosen)| (Some(reads.len()) == fewest).then_some(chosen))
        .collect::<Vec<_>>();
    // GEN-5k (R4): taking every `T?` operand whole outranks reading one.
    // Two that each read one are not compared, however many each reads.
    let takes_whole = |left: &C, right: &C| !reads_nullable(left) && reads_nullable(right);
    retain_preferred(&mut selected, takes_whole);
    // GEN-5: compare exact matches before declared specificity.
    retain_preferred(&mut selected, |left, right| {
        exact(left, right) == Specific::More
    });
    retain_structurally_preferred(&mut selected, |left, right| {
        exact(left, right) == Specific::Same && structurally_outranks(left, right)
    });
    // GEN-7: keep the generic body's provisional structural match
    // when an exact candidate may win only after substitution.
    let settles = |left: &C, right: &C| {
        if takes_whole(left, right) || takes_whole(right, left) {
            return takes_whole(left, right);
        }
        match exact(left, right) {
            Specific::More => true,
            Specific::Same => structurally_outranks(left, right),
            Specific::Less | Specific::Neither => {
                generic_operand && structurally_outranks(left, right)
            }
        }
    };
    let pending = possible
        .into_iter()
        .filter(|(reads, unknown)| {
            fewest.is_none_or(|fewest| {
                *reads < fewest
                    || *reads == fewest
                        && !selected.iter().any(|admitted| settles(admitted, unknown))
            })
        })
        .map(|(_, unknown)| unknown)
        .collect();
    (selected, pending)
}

/// How specific one type of a candidate's signature is beside another's
/// in the same place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Specific {
    /// As specific: the same shape, variables where the other has them.
    Same,
    /// More: concrete, or structured, where the other has a variable.
    More,
    /// Less.
    Less,
    /// Neither: more specific in one part and less in another, or of
    /// another shape altogether.
    Neither,
}

impl Specific {
    /// The two together: what holds of a whole whose parts are these.
    pub(super) fn and(self, other: Specific) -> Specific {
        match (self, other) {
            (Specific::Same, other) | (other, Specific::Same) => other,
            (Specific::More, Specific::More) => Specific::More,
            (Specific::Less, Specific::Less) => Specific::Less,
            _ => Specific::Neither,
        }
    }
}

/// A type expanded at the admitted arity, with its declared form retained
/// so a tuple's pack stays distinguishable even when it captures no entries.
#[derive(Clone, Copy)]
struct RankingType<'a> {
    ty: &'a Type,
    pattern: Option<&'a Type>,
    // GEN-41 checks inheritance with the call's bindings, while GEN-12
    // compares the variables and type shapes the candidate declared.
    taken: Option<&'a Type>,
    generics: &'a [GenericParameter],
    pack_length: &'a dyn Fn(usize) -> Option<usize>,
}

impl<'a> RankingType<'a> {
    fn child(self, ty: &'a Type, index: usize) -> Self {
        Self {
            ty,
            pattern: self.pattern.and_then(|pattern| type_part(pattern, index)),
            taken: self.taken.and_then(|taken| type_part(taken, index)),
            ..self
        }
    }

    /// TYPE-16: the atomic's twin, `W` for a `delta<atomic<W?>>`, which
    /// is admitted where that delta is expected. `None` for any other type.
    fn atomic_twin(self) -> Option<Self> {
        let Type::Delta(of) = self.ty else {
            return None;
        };
        let Type::Atomic(held) = of.as_ref() else {
            return None;
        };
        let Type::Nullable(inner) = held.as_ref() else {
            return None;
        };
        Some(self.child(of, 0).child(held, 0).child(inner, 0))
    }

    /// What this candidate writes where a type holds the value `constant`.
    fn written_value(self, constant: &Constant) -> WrittenValue {
        let own: Vec<_> = self.generics.iter().map(|generic| generic.at).collect();
        if constant.value.names_one_of(&own) {
            WrittenValue::Generic
        } else {
            WrittenValue::Fixed
        }
    }

    fn tuple_source(self) -> Option<&'a [Type]> {
        match self.pattern? {
            Type::Tuple(elements) => Some(elements),
            _ => None,
        }
    }

    /// GEN-12b: the type variable this occurrence names, or `None` for
    /// an element of an expanded pack, whose entries need not share a type.
    fn variable(self, at: Location) -> Option<Location> {
        let pack = self
            .generics
            .iter()
            .any(|generic| generic.at == at && matches!(generic.kind, GenericKind::Pack { .. }));
        (!pack).then_some(at)
    }

    /// The pack a tuple's element spreads: `...Ts`, held as the pack's
    /// parameter, or a pattern's, `...list<Ts>` (GEN-30).
    fn pack_index(self, element: &Type) -> Option<usize> {
        let generics = self.generics;
        let (Type::Parameter { at, .. } | Type::Expansion { pack: at, .. }) = element else {
            return None;
        };
        generics
            .iter()
            .position(|generic| generic.at == *at)
            .filter(|&index| matches!(generics[index].kind, GenericKind::Pack { .. }))
    }

    /// Whether the declared tuple needed a pack to reach this arity.
    /// A still-forwarded pack has no settled arity to compare.
    fn has_tuple_pack(self) -> Option<bool> {
        let mut has_pack = false;
        for element in self.tuple_source()? {
            if let Some(index) = self.pack_index(element) {
                (self.pack_length)(index)?;
                has_pack = true;
            }
        }
        Some(has_pack)
    }

    fn tuple_children(self, elements: &'a [Type]) -> impl Iterator<Item = Self> {
        // Follow the same expansion as ranking_type: the written pack
        // element corresponds to each of the entries it captured.
        let written = self
            .tuple_source()
            .into_iter()
            .flatten()
            .flat_map(move |element| {
                let length = self
                    .pack_index(element)
                    .and_then(self.pack_length)
                    .unwrap_or(1);
                // Each entry of a pattern's expansion is the pattern.
                let element = match element {
                    Type::Expansion { pattern, .. } => pattern.as_ref(),
                    other => other,
                };
                std::iter::repeat_n(Some(element), length)
            })
            .chain(std::iter::repeat(None));
        let taken = match self.taken {
            Some(Type::Tuple(elements)) => elements.as_slice(),
            _ => &[],
        };
        elements
            .iter()
            .zip(written)
            .enumerate()
            .map(move |(index, (ty, written))| Self {
                ty,
                pattern: written,
                taken: taken.get(index),
                ..self
            })
    }
}

/// The component at `index` of a type used in a component-wise comparison.
fn type_part(ty: &Type, index: usize) -> Option<&Type> {
    match ty {
        Type::Nullable(inner)
        | Type::Set(inner)
        | Type::Endpoint(inner)
        | Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::List { element: inner, .. }
        | Type::RollingWindow { value: inner, .. } => Some(inner),
        Type::Tuple(elements) => elements.get(index),
        Type::Dict { key, value } => [key.as_ref(), value.as_ref()].get(index).copied(),
        Type::Result { value, error } => [value.as_ref(), error.as_ref()].get(index).copied(),
        // The inputs in order, then the result after the last input.
        Type::Function(function) => match function.parameters.get(index) {
            Some(input) => Some(input.ty()),
            None if index == function.parameters.len() => function.result.as_ref(),
            None => None,
        },
        Type::Named { arguments, .. } => match arguments.get(index)? {
            Argument::Type(argument) => Some(argument),
            Argument::Constant(_) | Argument::NoResult => None,
        },
        _ => None,
    }
}

/// The supplied type at this shape, following the payload through any
/// lifting or result and nullable reads already admitted before R6.
fn supplied_as<'a>(mut supplied: &'a Type, shape: &Type) -> Option<&'a Type> {
    while std::mem::discriminant(supplied) != std::mem::discriminant(shape) {
        supplied = match supplied {
            Type::Nullable(inner) | Type::Atomic(inner) | Type::Result { value: inner, .. } => {
                inner
            }
            _ => return None,
        };
    }
    Some(supplied)
}

/// The original argument at a parameter, or what a written aggregate gives
/// at one part of its type: each of its entries there.
pub(super) struct Supplied<'a>(Vec<Witness<'a>>);

/// One value that a call supplies. Its type is `None` where nothing tells it:
/// a written `ok(...)` or `err(...)` has none before its place gives it one,
/// and so has a collection or a block of them (ERR-2).
#[derive(Clone, Copy)]
struct Witness<'a> {
    ty: Option<&'a Type>,
    value: Option<&'a Expr>,
}

impl<'a> Supplied<'a> {
    /// GEN-41: a written null or empty collection supplies no struct to
    /// widen, even when the call gives the literal a complete type.
    /// Keep every pack entry until descent reveals which ones supply a struct.
    pub(super) fn of(entries: impl Iterator<Item = (&'a Type, &'a Expr)>) -> Option<Self> {
        let witnesses: Vec<_> = entries
            .filter_map(|(ty, value)| Witness::of(Some(ty), value))
            .collect();
        (!witnesses.is_empty()).then_some(Self(witnesses))
    }

    /// The type and any original expression at a component of the
    /// supplied value. A collection needs an entry to witness a widening.
    fn part(&self, shape: &Type, index: usize) -> Option<Self> {
        let mut parts = Vec::new();
        for witness in &self.0 {
            witness.part(shape, index, &mut parts);
        }
        (!parts.is_empty()).then_some(Self(parts))
    }
}

impl<'a> Witness<'a> {
    fn of(ty: Option<&'a Type>, value: &'a Expr) -> Option<Self> {
        match &value.kind {
            ExprKind::Literal(Value::Null) => return None,
            ExprKind::Sequence(entries) if entries.is_empty() => return None,
            ExprKind::Pairs(entries) if entries.is_empty() => return None,
            _ => {}
        }
        Some(Self {
            ty,
            value: Some(value),
        })
    }

    /// Adds what this value supplies at the component `index` of `shape`.
    fn part(self, shape: &Type, index: usize, parts: &mut Vec<Self>) {
        let ty = self
            .ty
            .and_then(|ty| type_part(supplied_as(ty, shape)?, index))
            .filter(|ty| !matches!(ty, Type::Unknown | Type::Hole));
        let written = self.value.map(|value| (value, &value.kind));
        let entries: Vec<&'a Expr> = match (shape, written) {
            // ERR-2, GEN-41: a written tag supplies a value on just one side.
            // The payload can have a known struct before the result has a type.
            (Type::Result { .. }, Some((_, ExprKind::Tagged { success, payload }))) => {
                if index == usize::from(!*success) {
                    parts.extend(Self::of(Some(&payload.ty), payload));
                }
                return;
            }
            (Type::Tuple(_), Some((_, ExprKind::Tuple(entries)))) => {
                entries.get(index).into_iter().collect()
            }
            (Type::List { .. } | Type::Set(_), Some((_, ExprKind::Sequence(entries)))) => {
                entries.iter().collect()
            }
            // EXPR-9: with no type yet, a dictionary can be a sequence of pairs.
            (Type::Dict { .. }, Some((value, kind)))
                if matches!(kind, ExprKind::Pairs(_))
                    || ty.is_none() && matches!(kind, ExprKind::Sequence(_)) =>
            {
                dictionary_entries(value)
                    .map(|(key, value)| if index == 0 { key } else { value })
                    .collect()
            }
            // TYPE-16: a value written where a nullable's delta is expected
            // is read as what is under the delta.
            (Type::Delta(_), Some((value, _))) if ty.is_none() => vec![value],
            // CTRL-10: a block and an `if` supply the values they come to.
            (_, Some((_, kind)))
                if ty.is_none()
                    && let Some(values) = kind.branch_values() =>
            {
                for branch in values {
                    if let Some(branch) = Self::of(None, branch) {
                        branch.part(shape, index, parts);
                    }
                }
                return;
            }
            _ => {
                parts.extend(ty.map(|ty| Self {
                    ty: Some(ty),
                    value: None,
                }));
                return;
            }
        };
        // GEN-41: mixed entries may have no common type yet, and brackets
        // read alone as a list can be admitted here as a set (EXPR-9).
        if ty.is_none() && matches!(shape, Type::List { .. } | Type::Set(_)) {
            parts.extend(
                entries
                    .into_iter()
                    .filter_map(|entry| Self::of(Some(&entry.ty), entry)),
            );
            return;
        }
        // One entry stands for the type they share. The others tell only what
        // is under a tag, which the type of the whole does not: in
        // `[err(e), ok(leaf)]` the second alone supplies a success.
        let mut entries = entries
            .into_iter()
            .filter_map(|entry| Self::of(None, entry));
        parts.extend(entries.next().map(|first| Self { ty, ..first }));
        parts.extend(entries);
    }
}

/// GEN-41: rank abstract struct types after admission has supplied their
/// generic arguments. Check whether each parent was written out before
/// using the inheritance order.
fn parent_specificity(
    parent_order: &ParentOrder<'_>,
    left: RankingType<'_>,
    right: RankingType<'_>,
    supplied: Option<&Supplied<'_>>,
) -> Option<Specific> {
    let is_struct = |ty: &Type| {
        matches!(
            ty,
            Type::Named {
                kind: NamedKind::Struct,
                ..
            }
        )
    };
    // FN-12: a lifted value candidate can take the payload of the same
    // connection a temporal candidate takes whole. R5 has already
    // compared the readings, including any wiring of constants.
    let (left, right) = match (left.ty, right.ty) {
        (Type::Atomic(held), other) if is_struct(held) && is_struct(other) => {
            (left.child(held, 0), right)
        }
        (other, Type::Atomic(held)) if is_struct(other) && is_struct(held) => {
            (left, right.child(held, 0))
        }
        (left_type, right_type) if is_struct(left_type) && is_struct(right_type) => (left, right),
        _ => return None,
    };
    let (left_taken, right_taken) = (left.taken?, right.taken?);
    let inherited = supplied?.0.iter().find_map(|witness| {
        let supplied = supplied_as(witness.ty?, left_taken)?;
        parent_order(supplied, left_taken, right_taken)
    })?;
    Some(match (mentions_any(left.ty), mentions_any(right.ty)) {
        (false, true) => Specific::More,
        (true, false) => Specific::Less,
        _ => inherited,
    })
}

/// The relation between two distinct abstract parents of the supplied type.
type ParentOrder<'a> = dyn Fn(&Type, &Type, &Type) -> Option<Specific> + 'a;

/// What [`specificity`] meets beside the order it returns. The `Cell`
/// types let each recursive call add to it through a shared borrow.
#[derive(Default)]
struct Occurrences {
    /// The type variables two candidates write in the same place, in the
    /// order they are met; `None` for an element of a pack.
    variables: RefCell<Vec<(Option<Location>, Option<Location>)>>,
    /// Whether they write two different concrete types in one place.
    /// Neither is more specific there, and the candidates differ in more
    /// than a repeated variable (GEN-12b, condition 2).
    other_types: Cell<bool>,
}

/// How specific `left` is beside `right`, each a type of a candidate's
/// signature as it is declared, so that a `Type::Parameter` in it is
/// one of that candidate's generic parameters. Each pair of variables
/// written in the same place is added to `occurrences` (GEN-12b).
///
/// GEN-5: "Concrete types outrank variables; structurally constrained
/// variables outrank unconstrained ones." GEN-12: "Compare structural
/// specificity component by component". So `tuple<i64, T>` is more
/// specific than `tuple<U, V>`, and `list<T>` than `T`.
fn specificity(
    left: RankingType<'_>,
    right: RankingType<'_>,
    occurrences: &Occurrences,
    parent_order: &ParentOrder<'_>,
    supplied: Option<&Supplied<'_>>,
) -> Specific {
    let all = |pairs: &mut dyn Iterator<Item = Specific>| pairs.fold(Specific::Same, Specific::and);
    let supplied_part = |index| {
        // Generic arguments and callback signatures describe their enclosing
        // types. They are not supplied values that can widen to a parent.
        if matches!(left.ty, Type::Named { .. } | Type::Function(_)) {
            return None;
        }
        supplied?.part(left.ty, index)
    };
    let compare = |l, r, index| {
        specificity(
            left.child(l, index),
            right.child(r, index),
            occurrences,
            parent_order,
            supplied_part(index).as_ref(),
        )
    };
    // GEN-12a.4, GEN-12b.2: unequal fixed values tie in specificity,
    // but the candidates then differ in more than variable sharing.
    let compare_values = |l: Option<&Constant>, r: Option<&Constant>| {
        let a = l.map_or(WrittenValue::Unsized, |v| left.written_value(v));
        let b = r.map_or(WrittenValue::Unsized, |v| right.written_value(v));
        if a == WrittenValue::Fixed && b == WrittenValue::Fixed && l != r {
            occurrences.other_types.set(true);
        }
        value_specificity(a, b)
    };
    // GEN-5, TYPE-16: a bare `W` is admitted where a `delta<atomic<W?>>`
    // is expected, as a `T` is where a `T?` is. Beside a pattern that is
    // no delta, variable, or nullable, the delta is compared as its twin
    // `W`, so `tuple<T>` or `list<T>` ranks above it for a tuple or
    // sequence written out in the call.
    let plain = |ty: &Type| {
        !matches!(
            ty,
            Type::Delta(_) | Type::Parameter { .. } | Type::Nullable(_)
        )
    };
    if plain(right.ty)
        && let Some(twin) = left.atomic_twin()
    {
        return specificity(twin, right, occurrences, parent_order, supplied);
    }
    if plain(left.ty)
        && let Some(twin) = right.atomic_twin()
    {
        return specificity(left, twin, occurrences, parent_order, supplied);
    }
    match (left.ty, right.ty) {
        (Type::Parameter { at: l, .. }, Type::Parameter { at: r, .. }) => {
            occurrences
                .variables
                .borrow_mut()
                .push((left.variable(*l), right.variable(*r)));
            Specific::Same
        }
        (Type::Parameter { .. }, _) => Specific::Less,
        (_, Type::Parameter { .. }) => Specific::More,
        // TYPE-14: a `T` is given where a `T?` is expected, so one
        // candidate may take `i64` where another takes `T?`. They are
        // compared as the types under the `?`.
        (Type::Nullable(inner), other) if !matches!(other, Type::Nullable(_)) => specificity(
            left.child(inner, 0),
            right,
            occurrences,
            parent_order,
            supplied,
        ),
        (other, Type::Nullable(inner)) if !matches!(other, Type::Nullable(_)) => specificity(
            left,
            right.child(inner, 0),
            occurrences,
            parent_order,
            supplied,
        ),
        (Type::Nullable(l), Type::Nullable(r)) | (Type::Atomic(l), Type::Atomic(r)) => specificity(
            left.child(l, 0),
            right.child(r, 0),
            occurrences,
            parent_order,
            supplied,
        ),
        (Type::Set(left), Type::Set(right))
        | (Type::Endpoint(left), Type::Endpoint(right))
        | (Type::Delta(left), Type::Delta(right)) => compare(left, right, 0),
        (
            Type::RollingWindow {
                value,
                maximum,
                minimum,
            },
            Type::RollingWindow {
                value: other_value,
                maximum: other_maximum,
                minimum: other_minimum,
            },
        ) => {
            // TYPE-11: a minimum that is not written is the maximum.
            let least = minimum.as_ref().unwrap_or(maximum);
            let other_least = other_minimum.as_ref().unwrap_or(other_maximum);
            compare(value, other_value, 0)
                .and(compare_values(Some(maximum), Some(other_maximum)))
                .and(compare_values(Some(least), Some(other_least)))
        }
        (
            Type::List { element, size },
            Type::List {
                element: other_element,
                size: other_size,
            },
        ) => {
            // GEN-5n, GEN-12a.4, TYPE-10: a size written outranks a generic
            // one, and either an unsized list, which also admits a fixed size.
            let bounded = |size: &&Constant| !matches!(size.value, ConstantValue::Unbounded);
            compare(element, other_element, 0).and(compare_values(
                size.as_ref().filter(bounded),
                other_size.as_ref().filter(bounded),
            ))
        }
        (Type::Tuple(left_elements), Type::Tuple(right_elements))
            if left_elements.len() == right_elements.len() =>
        {
            // GEN-5: a fixed-length tuple pattern outranks a tuple with
            // a pack that admits the same tuple.
            match (left.has_tuple_pack(), right.has_tuple_pack()) {
                (Some(false), Some(true)) => Specific::More,
                (Some(true), Some(false)) => Specific::Less,
                _ => all(&mut left
                    .tuple_children(left_elements)
                    .zip(right.tuple_children(right_elements))
                    .enumerate()
                    .map(|(index, (left, right))| {
                        let supplied = supplied_part(index);
                        specificity(left, right, occurrences, parent_order, supplied.as_ref())
                    })),
            }
        }
        (
            Type::Dict { key, value },
            Type::Dict {
                key: other_key,
                value: other_value,
            },
        ) => compare(key, other_key, 0).and(compare(value, other_value, 1)),
        (
            Type::Result { value, error },
            Type::Result {
                value: other_value,
                error: other_error,
            },
        ) => compare(value, other_value, 0).and(compare(error, other_error, 1)),
        (
            Type::Named {
                module,
                declaration,
                arguments,
                ..
            },
            Type::Named {
                module: other_module,
                declaration: other_declaration,
                arguments: other_arguments,
                ..
            },
        ) if (module, declaration) == (other_module, other_declaration)
            && arguments.len() == other_arguments.len() =>
        {
            all(&mut arguments
                .iter()
                .zip(other_arguments)
                .enumerate()
                .map(|(index, pair)| match pair {
                    (Argument::Type(left), Argument::Type(right)) => compare(left, right, index),
                    // GEN-12a.4: a value is a part as a type is.
                    (Argument::Constant(l), Argument::Constant(r)) => {
                        compare_values(Some(l), Some(r))
                    }
                    _ => Specific::Same,
                }))
        }
        (Type::Function(l), Type::Function(r))
            if l.value == r.value
                && l.parameters.len() == r.parameters.len()
                && (l.result.is_none() && r.result_admits_none
                    || r.result.is_none() && l.result_admits_none) =>
        {
            // GEN-12 prefers a written absence over a result that can
            // bind to none. The inputs still count.
            let result = if l.result.is_none() {
                Specific::More
            } else {
                Specific::Less
            };
            l.parameters
                .iter()
                .zip(&r.parameters)
                .enumerate()
                .fold(result, |order, (index, (l, r))| {
                    order.and(compare(l.ty(), r.ty(), index))
                })
        }
        // GEN-12: two function types that agree in kind, arity and in
        // whether they give a result are compared part by part: each
        // input, then the result. So `fn(i64) -> R` is more specific
        // than `fn(T) -> R`. A `ref` mark is no part of the result's
        // type (FN-16).
        (Type::Function(l), Type::Function(r))
            if l.value == r.value
                && l.named_pack.is_none()
                && r.named_pack.is_none()
                && l.parameters.len() == r.parameters.len()
                && l.result.is_some() == r.result.is_some() =>
        {
            let inputs = l
                .parameters
                .iter()
                .zip(&r.parameters)
                .enumerate()
                .map(|(index, (l, r))| compare(l.ty(), r.ty(), index));
            let result = l
                .result
                .as_ref()
                .zip(r.result.as_ref())
                .map(|(l_result, r_result)| compare(l_result, r_result, l.parameters.len()));
            all(&mut inputs.chain(result))
        }
        // Two types with no variable in them: one type, where both
        // candidates admit the call.
        (left, right) if left == right => Specific::Same,
        _ if let Some(order) = parent_specificity(parent_order, left, right, supplied) => {
            // GEN-12b.2: unrelated parents are still distinct types.
            occurrences.other_types.set(true);
            order
        }
        // Of another shape. GEN-5: "Concrete types outrank variables".
        (left, right) => match (names_parameter(left), names_parameter(right)) {
            (false, true) => Specific::More,
            (true, false) => Specific::Less,
            (true, true) => Specific::Neither,
            // GEN-5e.2, GEN-12a.2: of two concrete types neither is the
            // more specific, so another component may still decide.
            (false, false) => {
                occurrences.other_types.set(true);
                Specific::Same
            }
        },
    }
}

/// What a candidate writes at a part of a type that is a value, the least
/// specific first (GEN-12a.4). `derive(PartialOrd)` orders the variants as
/// they are listed.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum WrittenValue {
    /// A list that writes no size.
    Unsized,
    /// A value that names a generic parameter: `N`, or `N + 1`.
    Generic,
    /// A value: `2`, or a constant's name.
    Fixed,
}

/// GEN-5n.5, GEN-12a.4: how specific one written value is beside another.
/// Two values are as specific as each other, however each is spelled.
fn value_specificity(left: WrittenValue, right: WrittenValue) -> Specific {
    if left > right {
        Specific::More
    } else if left < right {
        Specific::Less
    } else {
        Specific::Same
    }
}

/// Keep the admitted candidates no other candidate outranks.
fn retain_preferred<C>(selected: &mut Vec<C>, outranks: impl Fn(&C, &C) -> bool) {
    if selected.len() < 2 {
        return;
    }
    let outranked: Vec<bool> = selected
        .iter()
        .map(|chosen| selected.iter().any(|other| outranks(other, chosen)))
        .collect();
    let mut position = 0;
    selected.retain(|_| {
        position += 1;
        !outranked[position - 1]
    });
}

/// GEN-41, GEN-5e (hgl_spec#671): if R6 preferences form a circle over
/// several parameters, all candidates entering R6 go on to the later steps
/// unless one beats every other candidate (GEN-5e.4).
fn retain_structurally_preferred<C>(selected: &mut Vec<C>, outranks: impl Fn(&C, &C) -> bool) {
    // A pair can only tie or prefer one candidate, so it needs no graph.
    if selected.len() < 3 {
        retain_preferred(selected, outranks);
        return;
    }

    let mut preferences = DiGraph::<(), ()>::new();
    let nodes: Vec<_> = selected.iter().map(|_| preferences.add_node(())).collect();
    for (left, candidate) in selected.iter().enumerate() {
        for (right, other) in selected.iter().enumerate() {
            if left != right && outranks(candidate, other) {
                preferences.add_edge(nodes[left], nodes[right], ());
            }
        }
    }
    if toposort(&preferences, None).is_err() {
        // GEN-5e.4: a candidate that beats every other one wins even if
        // the defeated candidates prefer each other in a circle.
        if let Some(winner) = nodes.iter().position(|&node| {
            preferences
                .neighbors_directed(node, Incoming)
                .next()
                .is_none()
                && preferences.neighbors_directed(node, Outgoing).count() == nodes.len() - 1
        }) {
            let winner = selected.swap_remove(winner);
            selected.clear();
            selected.push(winner);
        }
        return;
    }

    // Vec::retain visits candidates in order, so the nodes stay aligned.
    let mut nodes = nodes.into_iter();
    selected.retain(|_| {
        let node = nodes.next().expect("one node per candidate");
        preferences
            .neighbors_directed(node, Incoming)
            .next()
            .is_none()
    });
}

/// The length admitted for this pack, where it is known at this call.
fn ranked_pack_length(packs: &[TypePackArgument], index: usize) -> Option<usize> {
    let pack = packs.iter().find(|pack| pack.parameter == index)?;
    pack.forwarded_from.is_none().then_some(pack.types.len())
}

/// GEN-5 and GEN-10: compare tuple components at the admitted arity.
/// Expanding a pack for ranking repeats its variable, not the concrete
/// inferred types: inference must not make an unconstrained candidate specific.
fn ranking_type(
    ty: &Type,
    generics: &[GenericParameter],
    pack_length: &dyn Fn(usize) -> Option<usize>,
    weight: usize,
) -> Type {
    let sequence = |at| {
        let (index, generic) = generics.iter().enumerate().find(|(_, generic)| {
            generic.at == at && matches!(generic.kind, GenericKind::Pack { .. })
        })?;
        Some(vec![
            Type::Parameter {
                at,
                name: generic.name.clone()
            };
            pack_length(index)?
        ])
    };
    substitute_with_packs(ty, &[], &|_, _, _| None, &sequence, weight)
}

/// GEN-3 compares alternatives with GEN-12's structural ordering.
pub(super) fn alternative_specificity(
    (better, better_generics, better_found): (&Type, &[GenericParameter], &[Option<Argument>]),
    (worse, worse_generics, worse_found): (&Type, &[GenericParameter], &[Option<Argument>]),
) -> Specific {
    let length = |found: &[Option<Argument>], index| match found.get(index)? {
        Some(Argument::Type(Type::Tuple(types))) => Some(types.len()),
        _ => None,
    };
    compare_patterns(
        (better, better_generics, |index| length(better_found, index)),
        (worse, worse_generics, |index| length(worse_found, index)),
    )
}

/// GEN-39c.3: a dispatch has already moved tuple captures out of the
/// scalar bindings. Rank the written patterns at those captured widths.
pub(super) fn selector_specificity(
    (better, better_generics, better_packs): (&Type, &[GenericParameter], &[TypePackArgument]),
    (worse, worse_generics, worse_packs): (&Type, &[GenericParameter], &[TypePackArgument]),
) -> Specific {
    compare_patterns(
        (better, better_generics, |index| {
            ranked_pack_length(better_packs, index)
        }),
        (worse, worse_generics, |index| {
            ranked_pack_length(worse_packs, index)
        }),
    )
}

fn compare_patterns(
    (better, better_generics, better_length): (
        &Type,
        &[GenericParameter],
        impl Fn(usize) -> Option<usize>,
    ),
    (worse, worse_generics, worse_length): (
        &Type,
        &[GenericParameter],
        impl Fn(usize) -> Option<usize>,
    ),
) -> Specific {
    let weight = |generics: &[GenericParameter], length: &dyn Fn(usize) -> Option<usize>| {
        generics
            .iter()
            .enumerate()
            .filter_map(|(index, generic)| {
                matches!(generic.kind, GenericKind::Pack { .. })
                    .then(|| length(index).map(|length| length.saturating_add(1)))?
            })
            .max()
            .unwrap_or(1)
    };
    let better_expanded = ranking_type(
        better,
        better_generics,
        &better_length,
        weight(better_generics, &better_length),
    );
    let worse_expanded = ranking_type(
        worse,
        worse_generics,
        &worse_length,
        weight(worse_generics, &worse_length),
    );
    let occurrences = Occurrences::default();
    let order = specificity(
        RankingType {
            ty: &better_expanded,
            pattern: Some(better),
            taken: None,
            generics: better_generics,
            pack_length: &better_length,
        },
        RankingType {
            ty: &worse_expanded,
            pattern: Some(worse),
            taken: None,
            generics: worse_generics,
            pack_length: &worse_length,
        },
        &occurrences,
        &|_, _, _| None,
        None,
    );
    // Alternatives with different concrete types describe different
    // values, not two ways to take one argument: neither is preferred.
    if occurrences.other_types.get() {
        Specific::Neither
    } else if order == Specific::Same {
        // GEN-39c.3, GEN-5n, GEN-12b: only sharing can break a shape tie.
        sharing(&occurrences.variables.borrow())
    } else {
        order
    }
}

/// GEN-12: "a repeated variable counts once" (GEN-12b in hgl_spec#393's
/// wording): how specific one candidate's sharing of variables is beside
/// another's, over the places where both write a variable. A candidate
/// that writes one variable in two places where the other writes
/// independent ones is the more specific there: its first occurrence
/// binds the variable and the later one must fit that binding. Where
/// each shares variables the other does not, neither is.
fn sharing(occurrences: &[(Option<Location>, Option<Location>)]) -> Specific {
    let same = |one: Option<Location>, other: Option<Location>| one.is_some() && one == other;
    let (mut more, mut less) = (false, false);
    for (index, &(left, right)) in occurrences.iter().enumerate() {
        for &(later_left, later_right) in &occurrences[index + 1..] {
            match (same(left, later_left), same(right, later_right)) {
                (true, false) => more = true,
                (false, true) => less = true,
                _ => {}
            }
        }
    }
    match (more, less) {
        (false, false) => Specific::Same,
        (true, false) => Specific::More,
        (false, true) => Specific::Less,
        (true, true) => Specific::Neither,
    }
}

/// True when `better` outranks `worse`, each a candidate a call admits
/// or may admit: as specific in each of the operator's own parameters,
/// compared place for place ([`specificity`]), and more
/// specific in one (GEN-5, GEN-12). Where they are as specific in every
/// place, the one that repeats a variable where the other writes
/// independent ones outranks it ([`sharing`], GEN-12b).
pub(super) fn outranks<'a>(
    (better, better_taken, better_packs): (&Signature, &Signature, &[TypePackArgument]),
    (worse, worse_taken, worse_packs): (&Signature, &Signature, &[TypePackArgument]),
    public: &Signature,
    parent_order: &ParentOrder<'_>,
    supplied: impl Fn(usize, usize) -> Option<Supplied<'a>>,
) -> bool {
    let pack_weight = |packs: &[TypePackArgument]| {
        packs
            .iter()
            .map(|pack| pack.types.len().saturating_add(1))
            .max()
            .unwrap_or(1)
    };
    let better_length = |index| ranked_pack_length(better_packs, index);
    let worse_length = |index| ranked_pack_length(worse_packs, index);
    let occurrences = Occurrences::default();
    let whole = public
        .candidate_parameters(better)
        .zip(public.candidate_parameters(worse))
        .filter_map(|(better_index, worse_index)| {
            let (better_index, worse_index) = (better_index?, worse_index?);
            let better_type = &better.parameters[better_index].ty;
            let worse_type = &worse.parameters[worse_index].ty;
            let better_generics = &better.generics;
            let worse_generics = &worse.generics;
            let better_expanded = ranking_type(
                better_type,
                better_generics,
                &better_length,
                pack_weight(better_packs),
            );
            let worse_expanded = ranking_type(
                worse_type,
                worse_generics,
                &worse_length,
                pack_weight(worse_packs),
            );
            Some(specificity(
                RankingType {
                    ty: &better_expanded,
                    pattern: Some(better_type),
                    taken: better_taken
                        .parameters
                        .get(better_index)
                        .map(|parameter| &parameter.ty),
                    generics: better_generics,
                    pack_length: &better_length,
                },
                RankingType {
                    ty: &worse_expanded,
                    pattern: Some(worse_type),
                    taken: worse_taken
                        .parameters
                        .get(worse_index)
                        .map(|parameter| &parameter.ty),
                    generics: worse_generics,
                    pack_length: &worse_length,
                },
                &occurrences,
                parent_order,
                supplied(better_index, worse_index).as_ref(),
            ))
        })
        .fold(Specific::Same, Specific::and);
    // GEN-12b, condition 2: sharing parts candidates only where no
    // other step does, so a concrete type still outranks a repeated variable,
    // and only where they differ in nothing else.
    match whole {
        Specific::Same => {
            !occurrences.other_types.get()
                && sharing(&occurrences.variables.borrow()) == Specific::More
        }
        whole => whole == Specific::More,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ERR-15 ranks the number of result reads before GEN-5 exactness and specificity.
    #[test]
    fn ranking_prefers_fewer_reads_before_matching_and_specificity() {
        let exact = |left: &u8, right: &u8| match left.cmp(right) {
            std::cmp::Ordering::Greater => Specific::More,
            std::cmp::Ordering::Less => Specific::Less,
            std::cmp::Ordering::Equal => Specific::Same,
        };
        let (selected, pending) = rank(
            vec![(vec![0], 3), (vec![], 1), (vec![], 2)],
            vec![(1, 4)],
            false,
            |_| false,
            exact,
            |left, right| left < right,
        );
        assert_eq!(selected, [2]);
        assert!(pending.is_empty());
    }

    // GEN-7 keeps a structural match in a generic body when exactness depends on the instance.
    #[test]
    fn pending_admission_can_change_the_selected_candidate() {
        for generic_operand in [false, true] {
            let (selected, pending) = rank(
                vec![(vec![], 1)],
                vec![(0, 2)],
                generic_operand,
                |_| false,
                |_, _| Specific::Neither,
                |left, right| left < right,
            );
            assert_eq!(selected, [1]);
            assert_eq!(pending.is_empty(), generic_operand);
        }
    }

    // GEN-5f, GEN-5h, GEN-5i: R1 stands before R3, a candidate that its
    // condition excludes counts at R3 alone, and what R1 discards stays out.
    #[test]
    fn literals_are_settled_among_the_fewest_result_reads() {
        for (kept, fitting, widened, left) in [
            (Some(1), Some(1), None, LiteralReading::Kept),
            (Some(1), Some(1), Some(1), LiteralReading::Kept),
            (Some(1), Some(1), Some(0), LiteralReading::Widened),
            (None, Some(1), Some(0), LiteralReading::Widened),
            (None, Some(1), Some(1), LiteralReading::Neither),
            (Some(1), Some(0), Some(0), LiteralReading::Neither),
            (None, None, Some(1), LiteralReading::Widened),
        ] {
            assert_eq!(literal_reading(kept, fitting, widened), left);
        }
    }

    // GEN-5k (R4) stands after R1 and before R5 and R6, and a pending
    // candidate it prefers is not settled by one that reads a nullable.
    #[test]
    fn ranking_prefers_nullables_taken_whole_after_fewer_result_reads() {
        // Odd candidates read a nullable; the greater is the more exact.
        let ranked = |known, possible| {
            rank(
                known,
                possible,
                false,
                |candidate: &u8| candidate % 2 == 1,
                |left, right| match left.cmp(right) {
                    std::cmp::Ordering::Greater => Specific::More,
                    std::cmp::Ordering::Less => Specific::Less,
                    std::cmp::Ordering::Equal => Specific::Same,
                },
                |_, _| false,
            )
        };
        assert_eq!(
            ranked(vec![(vec![0], 2), (vec![0], 5)], vec![]),
            (vec![2], vec![])
        );
        assert_eq!(
            ranked(vec![(vec![0], 2), (vec![], 5)], vec![]),
            (vec![5], vec![])
        );
        assert_eq!(
            ranked(vec![(vec![], 3), (vec![], 5)], vec![]),
            (vec![5], vec![])
        );
        assert_eq!(ranked(vec![(vec![], 5)], vec![(0, 2)]), (vec![5], vec![2]));
        assert_eq!(ranked(vec![(vec![], 2)], vec![(0, 5)]), (vec![2], vec![]));
    }

    // GEN-12b: sharing is a partial order on the places both candidates
    // write a variable; an expanded pack's entries share nothing.
    #[test]
    fn sharing_prefers_the_finer_binding_and_ignores_pack_entries() {
        let file = hgl_source::SourceMap::new()
            .add("m.hgl", "")
            .expect("an empty file is valid");
        let at = |start| Some(Location::new(file, hgl_source::Span::new(start, start + 1)));
        let (t, a, b) = (at(1), at(2), at(3));
        assert_eq!(sharing(&[(t, a), (t, b)]), Specific::More);
        assert_eq!(sharing(&[(a, t), (b, t)]), Specific::Less);
        assert_eq!(sharing(&[(t, a), (t, a)]), Specific::Same);
        assert_eq!(sharing(&[(a, t), (b, t), (a, t)]), Specific::Less);
        assert_eq!(
            sharing(&[(t, a), (t, b), (a, b)]),
            Specific::Neither,
            "each shares a pair the other does not"
        );
        assert_eq!(sharing(&[(None, a), (None, b)]), Specific::Same);
        assert_eq!(sharing(&[(None, t), (None, t)]), Specific::Less);
    }

    // FN-4 keeps role evidence in a flow-preserving probe and restores it on full rollback.
    #[test]
    fn rollback_restores_only_the_selection_observations_requested() {
        let mut selector: Selector<'_, ()> = Selector::default();
        let mark = selector.mark();
        selector.observe_callback_pair(true);
        selector.probe_saw_temporal = true;
        selector.identities.insert("absent_", None);
        selector.restore_unsettled(mark);
        selector.restore_role(mark, true);
        assert!(!selector.unsettled_callback_pair());
        assert!(selector.probe_saw_temporal);
        selector.restore_role(mark, false);
        assert!(!selector.probe_saw_temporal);
        assert_eq!(selector.identities.get("absent_"), Some(&None));
    }
}
