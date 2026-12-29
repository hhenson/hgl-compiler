//! GEN-3, GEN-7: intersect listed operator results in the caller’s binding.

use crate::program::Program;
use crate::type_values::TypeStorageLimit;
use crate::types::Type;
use crate::values::held::listed_output;

/// GEN-3, GEN-5c.5: keep the order of the first complete listing. With
/// no complete listing the result is unrestricted. An empty intersection
/// admits no result.
pub(in crate::values) fn intersect_results(
    sets: impl Iterator<Item = Vec<Type>>,
) -> Option<Vec<Type>> {
    sets.reduce(|mut common, set| {
        common.retain(|ty| set.contains(ty));
        common
    })
}

/// GEN-3, GEN-7: substitution can make symbolic alternatives equal.
/// An exhausted walk cannot establish an intersection (GEN-13).
pub(in crate::values) fn projected_results(
    program: &Program,
    sets: &[Vec<Type>],
    project: &impl Fn(&Type) -> Type,
) -> Result<Option<Vec<Type>>, TypeStorageLimit> {
    let mut projected = Vec::new();
    for set in sets {
        let mut types = Vec::new();
        for written in set {
            if let Some(ty) = listed_output(program, written, project)? {
                types.push(ty);
            }
        }
        projected.push(types);
    }
    Ok(intersect_results(projected.into_iter()))
}
