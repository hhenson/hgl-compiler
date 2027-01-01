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
    CompareConstants, ConstantSubstitution, Constants, Keyed, NoDefault, Repeated, Unvalued,
    fails_when_given, parts, skipping, unsettled_comparison, worked_out,
};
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

/// The member or key that a set or a dictionary in `value` repeats, with
/// what `given` gives each generic value parameter in it (EXPR-9, GEN-7l).
fn repeated_when_given(
    value: &ConstantValue,
    given: &dyn Fn(Location) -> Option<ConstantValue>,
    known: (&Program, &Constants),
    select: Option<CompareConstants>,
) -> Option<Repeated> {
    let within = |value: &ConstantValue| repeated_when_given(value, given, known, select);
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
        | ConstantValue::Compared(operand)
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
    if let Some(repeated) = parts.iter().find_map(within) {
        return Some(repeated);
    }
    // One that fails has no member or key to repeat.
    let read: Vec<ConstantValue> = parts.iter().map(read).collect();
    if read.iter().any(|part| fails_when_given(part, &|_| None)) {
        return None;
    }
    let placed = read.iter().map(|part| part.substituted(&|_| None));
    // The parts stand in one order however they are written: the first that
    // repeats another is told in the order of the source.
    let mut placed: Vec<_> = places.iter().copied().zip(placed).collect();
    placed.sort_by_key(|(origin, _)| origin.at.span.start);
    let (origins, placed): (Vec<EntryOrigin>, Vec<ConstantValue>) = placed.into_iter().unzip();
    let (first, again) = kind.repeated(&placed, &origins)?;
    let places = (origins.get(first)?.at, origins.get(again)?.at);
    Some(Repeated { kind, places })
}
