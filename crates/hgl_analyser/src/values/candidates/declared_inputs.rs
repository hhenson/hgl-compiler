//! Whether a candidate of an ordinary operator takes each parameter as the
//! type its operator gives it (GEN-6b). Part of [`super`]; the signature pass
//! asks before bodies are typed. `success` binds the operator's generic
//! parameters, and this compares the inputs with what they make of them.

use super::success::Input;
use super::*;
use crate::declared::{result_types_differ, same_type};

/// The generic parameters of a candidate, as its comparison with its operator
/// reads them.
pub(in crate::values) struct InputScope<'a> {
    /// Those that are a type or a value of their own, and no other.
    pub(in crate::values) fixed: &'a [Location],
    /// Those that a `requires` makes equal to something, with what that is.
    pub(in crate::values) replacements: &'a [(Location, Argument)],
}

/// GEN-6b.1: the first input that a candidate takes as another type than its
/// operator gives it, with the type that the operator gives.
pub(in crate::values) fn input_mismatch<'a>(
    public: &Signature,
    candidate: &Signature,
    inputs: &[Input<'a>],
    parameters: &ParameterTypes<'_>,
    scope: &InputScope<'_>,
) -> Option<(Input<'a>, Type)> {
    // A pack that no input captures whole: `tuple<...Us, ...Vs>` can be split
    // in more than one place.
    let packs: Vec<_> = public
        .generics
        .iter()
        .enumerate()
        .filter(|(index, generic)| {
            matches!(generic.kind, GenericKind::Pack { .. }) && !parameters.captures(*index)
        })
        .map(|(_, generic)| generic.at)
        .collect();
    let comparison = Comparison {
        fixed: scope.fixed,
        packs: &packs,
    };
    let equal: Vec<_> = scope
        .replacements
        .iter()
        .map(|(at, argument)| (*at, argument))
        .collect();
    inputs.iter().find_map(|input| {
        // A type pack is a sequence, of which the candidate's own pack can be
        // any part (GEN-10).
        if type_pack(input.parameter, &public.generics).is_some() {
            return None;
        }
        let expected = parameters.operator_input(public, candidate, inputs, &input.parameter.ty);
        let fits = comparison.takes(
            &substitute_within(&expected, &equal),
            &substitute_within(&input.given.ty, &equal),
        );
        (!fits).then_some((*input, expected))
    })
}

/// Compares the type an operator gives with the one a candidate writes.
struct Comparison<'a> {
    /// See [`InputScope::fixed`].
    fixed: &'a [Location],
    /// The operator's type packs whose sequence is not known.
    packs: &'a [Location],
}

impl Comparison<'_> {
    /// GEN-6b.4: a parameter declared nullable may be taken as required, and
    /// one of another type as `any`. No other type is the operator's: an
    /// `any?` is not, unless the operator gives one.
    fn takes(&self, expected: &Type, given: &Type) -> bool {
        match (expected, given) {
            (_, Type::Scalar(Scalar::Any)) => true,
            (Type::Nullable(inner), given) if !matches!(given, Type::Nullable(_)) => {
                self.same(inner, given) || self.same(expected, given)
            }
            _ => self.same(expected, given),
        }
    }

    /// Whether two types are one, as far as both are known.
    fn same(&self, expected: &Type, given: &Type) -> bool {
        match (expected, given) {
            (Type::Function(expected), Type::Function(given)) => {
                return self.same_function(expected, given);
            }
            // GEN-17: one member of one pack, however its key is written.
            (
                Type::PackMember { pack, key, .. },
                Type::PackMember {
                    pack: other,
                    key: other_key,
                    ..
                },
            ) => return pack == other && key.value.same(&other_key.value) != Some(false),
            _ if !mentions(expected, self.packs) => return self.known_same(expected, given),
            _ => {}
        }
        // Only the sequence of an unresolved pack is open. Whatever holds it
        // is compared as any other type is.
        match (expected, given) {
            (Type::Tuple(expected), Type::Tuple(given)) => same_sequence(
                expected,
                given,
                |ty| self.unresolved(ty),
                |a, b| self.same(a, b),
            ),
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
                    arguments: others,
                    ..
                },
            ) => {
                (module, declaration) == (other_module, other_declaration)
                    && same_sequence(
                        arguments,
                        others,
                        |argument| matches!(argument, Argument::Type(ty) if self.unresolved(ty)),
                        |a, b| match (a, b) {
                            (Argument::Type(a), Argument::Type(b)) => self.same(a, b),
                            (Argument::Constant(a), Argument::Constant(b)) => {
                                a.value.same(&b.value) != Some(false)
                            }
                            _ => a == b,
                        },
                    )
            }
            (
                Type::List { element, size },
                Type::List {
                    element: other,
                    size: other_size,
                },
            ) => self.same(element, other) && self.same_extent(size.as_ref(), other_size.as_ref()),
            (Type::Nullable(a), Type::Nullable(b))
            | (Type::Set(a), Type::Set(b))
            | (Type::Atomic(a), Type::Atomic(b))
            | (Type::Delta(a), Type::Delta(b))
            | (Type::Endpoint(a), Type::Endpoint(b)) => self.same(a, b),
            (
                Type::Dict { key, value },
                Type::Dict {
                    key: other_key,
                    value: other,
                },
            ) => self.same(key, other_key) && self.same(value, other),
            (
                Type::Result { value, error },
                Type::Result {
                    value: other,
                    error: other_error,
                },
            ) => self.same(value, other) && self.same(error, other_error),
            _ => self.known_same(expected, given),
        }
    }

    /// `same_type` compares list extents (TYPE-10), and the other tells a
    /// parameter in `fixed` from every other type.
    fn known_same(&self, expected: &Type, given: &Type) -> bool {
        same_type(expected, given) != Some(false)
            && !result_types_differ(expected, given, self.fixed)
    }

    /// TYPE-10: the extents of two lists, whose elements are compared apart.
    fn same_extent(&self, expected: Option<&Constant>, given: Option<&Constant>) -> bool {
        self.known_same(
            &Type::list(Type::Unknown, expected.cloned()),
            &Type::list(Type::Unknown, given.cloned()),
        )
    }

    /// Whether `ty` stands for the sequence of an unresolved pack.
    fn unresolved(&self, ty: &Type) -> bool {
        matches!(ty, Type::Parameter { at, .. } | Type::Expansion { pack: at, .. }
            if self.packs.contains(at))
    }

    /// FN-17: the inputs and the result of a function type. Its `const` is a
    /// modifier, which GEN-6c compares.
    fn same_function(&self, expected: &FunctionType, given: &FunctionType) -> bool {
        let (wanted, written) = (
            expected.ordinary_parameters().count(),
            given.ordinary_parameters().count(),
        );
        // GEN-17: a reflected pack stands for the inputs after the fixed ones.
        let inputs = if expected.named_pack.is_some() {
            wanted <= written
        } else {
            wanted == written && given.named_pack.is_none()
        };
        inputs
            && expected
                .ordinary_parameters()
                .zip(given.ordinary_parameters())
                .all(|(expected, given)| self.same(expected.ty(), given.ty()))
            && match (&expected.result, &given.result) {
                (Some(expected), Some(given)) => self.same(expected, given),
                // GEN-6d.2: a result parameter that admits none.
                (Some(_), None) => expected.result_admits_none,
                (None, None) => true,
                (None, Some(_)) => false,
            }
    }
}

/// Compares two sequences place by place. From the first `open` place of
/// `expected` to the last, any number of places can stand.
fn same_sequence<T>(
    expected: &[T],
    given: &[T],
    open: impl Fn(&T) -> bool,
    same: impl Fn(&T, &T) -> bool,
) -> bool {
    let all = |expected: &[T], given: &[T]| expected.iter().zip(given).all(|(a, b)| same(a, b));
    let (Some(first), Some(last)) = (
        expected.iter().position(&open),
        expected.iter().rposition(&open),
    ) else {
        return expected.len() == given.len() && all(expected, given);
    };
    let after = &expected[last + 1..];
    given.len() >= first + after.len()
        && all(&expected[..first], given)
        && all(after, &given[given.len() - after.len()..])
}
