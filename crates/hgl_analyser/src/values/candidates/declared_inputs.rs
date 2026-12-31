//! Whether a candidate of an ordinary operator takes each parameter as the
//! type its operator gives it (GEN-6b). Part of [`super`]; the signature pass
//! asks before bodies are typed. `success` binds the operator's generic
//! parameters, and this compares the inputs with what they make of them.

use super::success::Input;
use super::*;
use crate::declared::{result_types_differ, same_type};
use crate::values::unification::{TupleSplit, tuple_split};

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
        let expected = parameters.operator_input(public, candidate, input);
        // GEN-17b.5: a member that the operator's pack has not is no type, so
        // not even an `any` takes it.
        let missing = expected.any_part(
            &|part| {
                matches!(part, Type::PackMember { pack, sequence: None, .. }
                    if public.generics.iter().any(|generic| generic.at == *pack))
            },
            &|_| false,
        );
        let fits = !missing
            && comparison.takes(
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
            (Type::Tuple(expected), Type::Tuple(given)) => self.same_sequence(
                expected,
                given,
                &|ty| self.unresolved(ty),
                &|place, one| self.same_entry(place, one),
                &|place, one, other| {
                    matches!(place, Type::Parameter { .. }).then(|| self.known_same(one, other))
                },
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
                let constants = |a: &Constant, b: &Constant| a.value.same(&b.value) != Some(false);
                (module, declaration) == (other_module, other_declaration)
                    && self.same_sequence(
                        arguments,
                        others,
                        &|argument| match argument {
                            Argument::Type(ty) => self.unresolved(ty),
                            _ => None,
                        },
                        &|place, one| match (place, one) {
                            (Argument::Type(place), Argument::Type(one)) => {
                                self.same_entry(place, one)
                            }
                            (Argument::Constant(a), Argument::Constant(b)) => constants(a, b),
                            _ => place == one,
                        },
                        &|place, one, other| {
                            matches!(place, Argument::Type(Type::Parameter { .. })).then(|| match (
                                one, other,
                            ) {
                                (Argument::Type(a), Argument::Type(b)) => self.known_same(a, b),
                                (Argument::Constant(a), Argument::Constant(b)) => constants(a, b),
                                _ => one == other,
                            })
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

    /// The unresolved pack whose sequence `ty` stands for.
    fn unresolved(&self, ty: &Type) -> Option<usize> {
        let (Type::Parameter { at, .. } | Type::Expansion { pack: at, .. }) = ty else {
            return None;
        };
        self.packs.iter().position(|pack| pack == at)
    }

    /// Whether `given` is the type at `place`, or can be one that the pack
    /// there gives. An expansion of the candidate's own pack is compared by
    /// its pattern (GEN-31).
    fn same_entry(&self, place: &Type, given: &Type) -> bool {
        if self.unresolved(place).is_none() {
            return self.same(place, given);
        }
        match (place, given) {
            (Type::Expansion { pattern, .. }, Type::Expansion { pattern: one, .. }) => {
                self.same(pattern, one)
            }
            (Type::Expansion { pattern, .. }, one) => self.same(pattern, one),
            _ => true,
        }
    }

    /// See [`Places::reaches`] and [`Places::split`].
    fn same_sequence<T>(
        &self,
        expected: &[T],
        given: &[T],
        pack: &dyn Fn(&T) -> Option<usize>,
        fits: &dyn Fn(&T, &T) -> bool,
        repeats: &dyn Fn(&T, &T, &T) -> Option<bool>,
    ) -> bool {
        let places = Places {
            pack,
            fits,
            repeats,
            left: std::cell::Cell::new(COMPARISONS),
        };
        let split = places.split(expected, given, &mut vec![None; self.packs.len()]);
        // A search that ended early has not compared the repeated packs. The
        // rest of the split is still decided.
        split.unwrap_or_else(|| places.reaches(expected, given))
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

/// The most entries that a search for the sequence of a repeated pack compares
/// (GEN-13).
const COMPARISONS: usize = 1 << 18;

/// How the places of a sequence that holds unresolved packs are compared.
struct Places<'f, T> {
    /// The unresolved pack that a place of the operator's stands for.
    pack: &'f dyn Fn(&T) -> Option<usize>,
    /// Whether a place of the operator's, or one entry of its pack, is the
    /// candidate's type.
    fits: &'f dyn Fn(&T, &T) -> bool,
    /// Whether two entries that the candidate gives one pack are the same.
    /// `None` for a place that writes a pattern for its pack.
    repeats: &'f dyn Fn(&T, &T, &T) -> Option<bool>,
    /// The comparisons left to make.
    left: std::cell::Cell<usize>,
}

impl<T> Places<'_, T> {
    /// GEN-10: whether `given` can be split over the places of `expected`,
    /// each fixed place taking one entry that fits it and each pack any number.
    /// It does not ask that a repeated pack has one sequence.
    fn reaches(&self, expected: &[T], given: &[T]) -> bool {
        // Whether the places so far can take the first entries, by their number.
        let mut taken = vec![false; given.len() + 1];
        taken[0] = true;
        for place in expected {
            let pack = (self.pack)(place).is_some();
            let mut next = if pack {
                taken.clone()
            } else {
                vec![false; taken.len()]
            };
            for (index, one) in given.iter().enumerate() {
                let before = if pack { next[index] } else { taken[index] };
                if before && !next[index + 1] {
                    next[index + 1] = (self.fits)(place, one);
                }
            }
            taken = next;
        }
        taken[given.len()]
    }

    /// GEN-10: whether `expected` can be `given` with one sequence for each
    /// unresolved pack, wherever it stands. `found` has what each pack takes so
    /// far. `None` where the comparisons ran out first.
    fn split<'t>(
        &self,
        expected: &[T],
        given: &'t [T],
        found: &mut [Option<&'t [T]>],
    ) -> Option<bool> {
        let cost = expected.len().saturating_mul(given.len()).max(1);
        self.left.set(self.left.get().checked_sub(cost)?);
        let repeated = expected.iter().enumerate().any(|(at, place)| {
            (self.pack)(place).is_some_and(|index| {
                let same = |earlier: &T| (self.pack)(earlier) == Some(index);
                found[index].is_some() || expected[..at].iter().any(same)
            })
        });
        if !repeated {
            return Some(self.reaches(expected, given));
        }
        let width = |index: usize| found[index].map(<[T]>::len);
        let widths = tuple_split(expected, given.len(), self.pack, width);
        if matches!(widths, TupleSplit::Impossible) {
            return Some(false);
        }
        let Some((place, rest)) = expected.split_first() else {
            return Some(given.is_empty());
        };
        let Some(index) = (self.pack)(place) else {
            return match given.split_first() {
                Some((one, after)) if (self.fits)(place, one) => self.split(rest, after, found),
                _ => Some(false),
            };
        };
        if let Some(earlier) = found[index] {
            let (taken, after) = given.split_at(earlier.len());
            let same = taken.iter().zip(earlier).all(|(one, other)| {
                (self.fits)(place, one) && (self.repeats)(place, one, other) != Some(false)
            });
            return if same {
                self.split(rest, after, found)
            } else {
                Some(false)
            };
        }
        let tried = match widths {
            TupleSplit::Inferred { width, .. } => width..=width,
            _ => 0..=given.len(),
        };
        for width in tried {
            let (taken, after) = given.split_at(width);
            if !taken.iter().all(|one| (self.fits)(place, one)) {
                // A longer one holds the same entry.
                break;
            }
            found[index] = Some(taken);
            let fits = self.split(rest, after, found);
            found[index] = None;
            if fits != Some(false) {
                return fits;
            }
        }
        Some(false)
    }
}
