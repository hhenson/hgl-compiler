//! What a constant comes to once its generic value parameters are given
//! values, and why it then has none (part of the constant reader, layer 5).
//!
//! A constant that names a generic value parameter is held as it is written
//! until a call or an instance gives that parameter (GEN-7, GEN-8). Only then
//! can an operation in it fail (ERR-9), or a set or a dictionary in it repeat a
//! member or a key (EXPR-9). The functions here ask that of a constant and of
//! what it is given; [`Unvalued`] and [`NoDefault`] hold the answer for the
//! place that reports it.

use hgl_diagnostics::Location;

use super::{
    CompareConstants, ConstantParts, ConstantSubstitution, Constants, Keyed, NoDefault, Repeated,
    Unvalued, combined, constructed, fails, negated_or_not, parts, skipping, unsettled_comparison,
    worked_out,
};
use crate::hir::UnaryOperator;
use crate::program::Program;
use crate::types::{Argument, ConstantValue, EntryOrigin};

/// Why `value`, with what `given` gives each generic value parameter in it,
/// has no value, where it has none. A part it reads of a constant is looked
/// for in what declares that ([`parts::read_out`]). GEN-7l, ERR-9: use
/// the same equality selection as specialization when revisiting a guard
/// whose selected arm failed. Early reads have no solver yet.
pub(crate) fn unvalued_when_given(
    value: &ConstantValue,
    given: &dyn Fn(Location) -> Option<ConstantValue>,
    known: (&Program, &Constants),
    select: Option<CompareConstants>,
) -> Option<Unvalued> {
    let placed = value.substituted(given);
    let repeated = || repeated_when_given(value, given, known, select).map(Unvalued::Repeats);
    if !worked_out(&placed) {
        return Some(repeated().unwrap_or_else(|| {
            if fails_when_given(value, given) {
                Unvalued::Fails
            } else {
                Unvalued::Unworked
            }
        }));
    }
    let read = parts::read_out(&placed, known.0, known.1, select);
    if fails_when_given(&read, &|_| None) {
        return Some(repeated().unwrap_or(Unvalued::Fails));
    }
    // GEN-8c: what waited for a parameter, `b && A == B`, can still hold a
    // comparison that has no value once the parameter is given.
    repeated().or_else(|| {
        (select.is_some() && unsettled_comparison(&read.substituted(&|_| None), known.0, known.1))
            .then_some(Unvalued::Unworked)
    })
}

/// ERR-9, EXPR-9: whether `value` still fails when it is evaluated, apart
/// from each set or dictionary in it that repeats a member or a key and for
/// which `reported` is true. Another operation that fails, or a repeat with no
/// report of its own, is a fault that is still to be reported.
pub(crate) fn fails_beside_repeats(
    value: &ConstantValue,
    known: (&Program, &Constants),
    select: Option<CompareConstants>,
    reported: &dyn Fn(&Repeated) -> bool,
) -> bool {
    let mut rest = value.clone();
    forget_repeats(&mut rest, known, select, reported);
    let read = parts::read_out(&rest, known.0, known.1, select);
    fails_when_given(&read, &|_| None)
}

/// ERR-9, EXPR-9: each repeated member or key that evaluating `value` comes
/// to, in its order, but for those for which `reported` is true.
pub(crate) fn unreported_repeats(
    value: &ConstantValue,
    known: (&Program, &Constants),
    select: Option<CompareConstants>,
    reported: &dyn Fn(&Repeated) -> bool,
) -> Vec<Repeated> {
    let mut rest = value.clone();
    let mut found: Vec<Repeated> = Vec::new();
    loop {
        forget_repeats(&mut rest, known, select, &|repeated| {
            found.contains(repeated) || reported(repeated)
        });
        let mut more = repeats_when_given(&rest, &|_| None, known, select);
        more.retain(|repeated| !found.contains(repeated) && !reported(repeated));
        if more.is_empty() {
            return found;
        }
        found.extend(more);
    }
}

/// Makes each set or dictionary in `value` whose repeats are all `reported` an
/// unknown value, which fails nothing that reads it. The innermost go first:
/// a collection that holds one can then repeat a member of its own.
fn forget_repeats(
    value: &mut ConstantValue,
    known: (&Program, &Constants),
    select: Option<CompareConstants>,
    reported: &dyn Fn(&Repeated) -> bool,
) {
    let within = |value: &mut ConstantValue| forget_repeats(value, known, select, reported);
    match value {
        ConstantValue::Set(parts, _) | ConstantValue::Dict(parts, _) => {
            parts.iter_mut().for_each(within);
            let repeats = repeats_when_given(value, &|_| None, known, select);
            if !repeats.is_empty() && repeats.iter().all(reported) {
                *value = ConstantValue::Unknown;
            }
        }
        ConstantValue::Struct(_, fields) => {
            fields.iter_mut().for_each(|(_, value)| within(value));
        }
        ConstantValue::List(parts) | ConstantValue::Tuple(parts) => {
            parts.iter_mut().for_each(within);
        }
        ConstantValue::Choice(parts) => parts.iter_mut().for_each(within),
        ConstantValue::Unary(_, operand)
        | ConstantValue::Field(operand, _, _)
        | ConstantValue::Boxed(_, operand, _)
        | ConstantValue::BoxRead(_, operand)
        | ConstantValue::Compared(operand, _)
        | ConstantValue::Constructed { from: operand, .. } => within(operand),
        ConstantValue::Binary(_, left, right)
        | ConstantValue::Entry(left, right, _)
        | ConstantValue::RangeLength(left, right) => {
            within(left);
            within(right);
        }
        _ => {}
    }
}

/// What a call has `found` for the generic value parameter declared at a
/// place, of those at `own`.
pub(crate) fn given_to(
    own: &[Location],
    found: &[Option<Argument>],
) -> impl Fn(Location) -> Option<ConstantValue> {
    move |at| {
        let index = own.iter().position(|own| *own == at)?;
        match found.get(index)?.as_ref()? {
            Argument::Constant(constant) => Some(constant.value.clone()),
            Argument::Type(_) | Argument::NoResult => None,
        }
    }
}

/// GEN-2d, GEN-8c: why `default`, a generic value parameter's, has no value
/// with what `given` gives the parameters it names: `100 // parts` with
/// `parts` 0 fails (NUM-2, NUM-12), and `{N, 2}` with `N` 2 repeats a member
/// (EXPR-9). `None` where it has one, or is not worked out. One that fails
/// whatever the call gives, `10 // 0`, is reported where it is declared
/// (`signatures`).
pub(crate) fn default_failure(
    default: &ConstantValue,
    given: &dyn Fn(Location) -> Option<ConstantValue>,
    known: (&Program, &Constants),
    select: Option<CompareConstants>,
) -> Option<NoDefault> {
    // GEN-2d, CTRL-10: a default can contain the same guarded failure
    // as an explicit argument. An undecided choice alone is no failure.
    if select.is_some() {
        return match unvalued_when_given(default, given, known, select)? {
            Unvalued::Repeats(repeated) => Some(NoDefault::Repeats(repeated)),
            Unvalued::Fails => Some(NoDefault::Fails),
            Unvalued::Unworked => None,
        };
    }
    repeated_when_given(default, given, known, select)
        .map(NoDefault::Repeats)
        .or_else(|| fails_when_given(default, given).then_some(NoDefault::Fails))
}

/// The first member or key that a set or a dictionary in `value` repeats, with
/// what `given` gives each generic value parameter in it (EXPR-9, GEN-7l).
fn repeated_when_given(
    value: &ConstantValue,
    given: &dyn Fn(Location) -> Option<ConstantValue>,
    known: (&Program, &Constants),
    select: Option<CompareConstants>,
) -> Option<Repeated> {
    repeats_when_given(value, given, known, select)
        .first()
        .copied()
}

/// Each member or key that the first set or dictionary in `value` to repeat
/// one repeats, in the order of the source ([`repeated_when_given`]).
fn repeats_when_given(
    value: &ConstantValue,
    given: &dyn Fn(Location) -> Option<ConstantValue>,
    known: (&Program, &Constants),
    select: Option<CompareConstants>,
) -> Vec<Repeated> {
    first_repeats(value, given, known, select).unwrap_or_default()
}

/// [`repeats_when_given`], and `None` where nothing is repeated.
fn first_repeats(
    value: &ConstantValue,
    given: &dyn Fn(Location) -> Option<ConstantValue>,
    known: (&Program, &Constants),
    select: Option<CompareConstants>,
) -> Option<Vec<Repeated>> {
    let within = |value: &ConstantValue| first_repeats(value, given, known, select);
    let read = |value: &ConstantValue| {
        parts::read_out(&value.substituted(given), known.0, known.1, select)
    };
    let (kind, parts, places) = match value {
        ConstantValue::Set(parts, places) => (Keyed::Member, parts, places),
        ConstantValue::Dict(parts, places) => (Keyed::Key, parts, places),
        ConstantValue::Struct(_, fields) => {
            return fields.iter().find_map(|(_, value)| within(value));
        }
        ConstantValue::List(parts) | ConstantValue::Tuple(parts) => {
            return parts.iter().find_map(within);
        }
        ConstantValue::Unary(_, operand)
        | ConstantValue::Field(operand, _, _)
        | ConstantValue::Boxed(_, operand, _)
        | ConstantValue::BoxRead(_, operand)
        | ConstantValue::Compared(operand, _)
        | ConstantValue::Constructed { from: operand, .. } => return within(operand),
        // EXPR-6: what `&&` or `||` skips is not evaluated.
        ConstantValue::Binary(operator, left, right) => {
            let skips = skipping(*operator).is_some_and(|skips| {
                !matches!(read(left).substituted(&|_| None), ConstantValue::Bool(value) if value != skips)
            });
            return within(left).or_else(|| within(right).filter(|_| !skips));
        }
        ConstantValue::Entry(left, right, _) => return within(left).or_else(|| within(right)),
        // CTRL-10: nor is the value that the guard does not take.
        ConstantValue::Choice(parts) => {
            let [guard, then, otherwise] = &**parts;
            return within(guard).or_else(|| match read(guard).substituted(&|_| None) {
                ConstantValue::Bool(true) => within(then),
                ConstantValue::Bool(false) => within(otherwise),
                _ => None,
            });
        }
        _ => return None,
    };
    if let Some(repeats) = parts.iter().find_map(within) {
        return Some(repeats);
    }
    // One that fails has no member or key to repeat.
    let read: Vec<ConstantValue> = parts.iter().map(read).collect();
    if read.iter().any(|part| fails_when_given(part, &|_| None)) {
        return None;
    }
    let placed: Vec<ConstantValue> = read
        .iter()
        .map(|part| part.substituted(&|_| None))
        .collect();
    let repeats = repeats_in(kind, &placed, places);
    (!repeats.is_empty()).then_some(repeats)
}

/// EXPR-9: each member or key in `parts` that repeats an earlier written entry,
/// ordered by where the entries appear in the source.
pub(super) fn repeats_in(
    kind: Keyed,
    parts: &[ConstantValue],
    places: &[EntryOrigin],
) -> Vec<Repeated> {
    // The parts stand in one order however they are written: those that
    // repeat another are told in the order of the source.
    let mut placed: Vec<_> = places.iter().copied().zip(parts).collect();
    placed.sort_by_key(|(origin, _)| origin.at.span.start);
    let (origins, placed): (Vec<EntryOrigin>, Vec<ConstantValue>) = placed
        .into_iter()
        .map(|(origin, part)| (origin, part.clone()))
        .unzip();
    (kind.repeats(&placed, &origins))
        .filter_map(|(first, again)| {
            let places = (origins.get(first)?.at, origins.get(again)?.at);
            Some(Repeated { kind, places })
        })
        .collect()
}

/// True where working `value` out with what `given` gives each generic
/// value parameter in it fails when it is evaluated ([`fails`]), and not
/// because this reader does not work it out: `M * 4611686018427387904`
/// with `M` 4 is an `i64` out of range (NUM-2: "An unrepresentable i64
/// result produces an HGL error"), and `10 // M` with `M` 0 a division
/// of two `i64` by zero under the default `.fail` (NUM-12).
pub(crate) fn fails_when_given(
    value: &ConstantValue,
    given: &dyn Fn(Location) -> Option<ConstantValue>,
) -> bool {
    match value {
        ConstantValue::Binary(operator, left, right) => {
            if fails_when_given(left, given) {
                return true;
            }
            // EXPR-6: an operand `&&` or `||` skips is not evaluated, and
            // whether it is, is not known before the left one is.
            if let Some(skips) = skipping(*operator)
                && !matches!(left.substituted(given), ConstantValue::Bool(value) if value != skips)
            {
                return false;
            }
            if fails_when_given(right, given) {
                return true;
            }
            let (left, right) = (left.substituted(given), right.substituted(given));
            matches!(
                combined(*operator, &left, &right),
                ConstantValue::Unevaluated
            ) && fails(*operator, &left, &right)
        }
        ConstantValue::Unary(operator, operand) => {
            if fails_when_given(operand, given) {
                return true;
            }
            // OPS-10, TEN-2: the negation of the least `i64`, and of
            // the least duration or tenor count, is none.
            let operand = operand.substituted(given);
            *operator == UnaryOperator::Negate
                && matches!(
                    negated_or_not(*operator, &operand),
                    ConstantValue::Unevaluated
                )
                && matches!(
                    operand,
                    ConstantValue::Int(_) | ConstantValue::Duration(_) | ConstantValue::Tenor(_)
                )
        }
        // CTRL-10: the value the guard does not take is not evaluated, and
        // which that is, is not known before the guard is.
        ConstantValue::Choice(parts) => {
            let [guard, then, otherwise] = &**parts;
            fails_when_given(guard, given)
                || match guard.substituted(given) {
                    ConstantValue::Bool(true) => fails_when_given(then, given),
                    ConstantValue::Bool(false) => fails_when_given(otherwise, given),
                    _ => false,
                }
        }
        ConstantValue::BoxRead(required, from) => {
            fails_when_given(from, given)
                || *required && matches!(from.substituted(given), ConstantValue::Null)
        }
        ConstantValue::Boxed(_, from, _)
        | ConstantValue::Field(from, _, _)
        | ConstantValue::Compared(from, _) => fails_when_given(from, given),
        // EXPR-7: an index outside a list "fails where it is evaluated".
        ConstantValue::Entry(of, key, _) => {
            fails_when_given(of, given)
                || fails_when_given(key, given)
                || matches!(
                    of.substituted(given).entry(&key.substituted(given)),
                    parts::Selected::Outside
                )
        }
        // TYPE-7, ERR-12: the constructor fails on a missing member or null.
        ConstantValue::Constructed { from, members, .. } => {
            fails_when_given(from, given)
                || matches!(constructed(members, &from.substituted(given)), Some(None))
        }
        ConstantValue::Struct(_, fields) => fields
            .iter()
            .any(|(_, value)| fails_when_given(value, given)),
        ConstantValue::List(values) | ConstantValue::Tuple(values) => {
            values.iter().any(|value| fails_when_given(value, given))
        }
        // EXPR-9: so do braces in which two members or keys are then the same.
        ConstantValue::Set(values, origins) | ConstantValue::Dict(values, origins) => {
            let kind = match value {
                ConstantValue::Set(..) => Keyed::Member,
                _ => Keyed::Key,
            };
            let placed = || values.iter().map(|value| value.substituted(given));
            values.iter().any(|value| fails_when_given(value, given))
                || kind
                    .repeated(&placed().collect::<Vec<_>>(), origins)
                    .is_some()
        }
        _ => false,
    }
}
