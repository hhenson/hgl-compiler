//! One pass of `each E in types(Ps)` or `any E in types(Ps)`, and of the
//! same over `field_types(T)`: the quantifier's body with its name bound
//! to one type (GEN-10). Part of the `requires` evaluator ([`super`]).

use super::*;
use crate::values::operands::SourceOperands;

/// GEN-10: the body of a quantifier with its name bound to `ty`, which
/// is `entry` of a type pack where the quantifier visits one.
pub(super) fn type_pass(
    body: &SourceUse,
    of: &Condition,
    scope: &PackScope<'_>,
    keys: &[ConstraintKey<'_>],
    (bound, ty): (&TokenSite, &Type),
    entry: Option<(Location, usize)>,
) -> Option<bool> {
    let bound_at = Location::new(scope.file, bound.span);
    let mut nested = keys.to_vec();
    nested.push(ConstraintKey {
        name: bound.text.as_ref(),
        at: bound_at,
        argument: Argument::Type(ty.clone()),
        entry: entry.map(|(pack, position)| PackEntry {
            name: bound_at,
            pack,
            position,
            key: None,
        }),
        exact: true,
        named: false,
    });
    let type_of = |name: &str| {
        if name == bound.text.as_ref() {
            (whole(ty) && !names_parameter(ty)).then(|| ty.clone())
        } else {
            (of.type_of)(name)
        }
    };
    let written = |operand: &SourceUse| {
        if operand.named_type()
            && matches!(
                of.program.binding_of(operand.owner, operand.used),
                Some(Binding::Local { at, .. }) if *at == bound_at
            )
        {
            type_of(bound.text.as_ref())
        } else {
            (scope.annotation)(operand, &nested).or_else(|| (of.annotation)(operand))
        }
    };
    let here = Condition {
        type_of: &type_of,
        annotation: &written,
        ..*of
    };
    holds_with_packs(body, &here, Some(scope), &nested)
}
