//! Parent specificity in the typing pass's candidate ranking.

use super::super::selection::Specific;
use crate::{program::Program, types::Type};

/// GEN-41: compare distinct abstract parents the supplied struct
/// actually inherits from, with all generic arguments in place.
pub(super) fn parent_order(
    program: &Program,
    supplied: &Type,
    left: &Type,
    right: &Type,
) -> Option<Specific> {
    use super::super::fit::{is_or_inherits, same_declaration};

    let takes_parent = |expected| {
        super::super::requirements::abstract_struct(program, expected) == Some(true)
            && !same_declaration(supplied, expected)
            && is_or_inherits(program, supplied, expected) == Some(true)
    };
    if same_declaration(left, right) || !takes_parent(left) || !takes_parent(right) {
        return None;
    }
    Some(if is_or_inherits(program, left, right) == Some(true) {
        Specific::More
    } else if is_or_inherits(program, right, left) == Some(true) {
        Specific::Less
    } else {
        Specific::Same
    })
}
