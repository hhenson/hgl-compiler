//! EXPR-34 and TIME-9a: the struct carried by one connection while a
//! graph is built. A target keeps one per part, alongside its own port.

use crate::types::{fixed_list_size, inherits, unwidened};
use hgl_analyser::written::WrittenView;
use hgl_analyser::{NamedKind, Program, Type};

/// What the graph knows about one plain struct endpoint. A graph call,
/// a capture and a binding forward this unchanged. A node starts afresh
/// with its declared type, as does a temporal switch result.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape<'a> {
    /// No struct, including the result of an unsuccessful cast.
    Null,
    /// The type carried by this connection, possibly still abstract.
    Struct(&'a Type),
}

/// Graph construction fails where a concrete struct is required but the
/// declared fields leave the answer open (TIME-9a.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownStruct;

impl UnknownStruct {
    /// The error caught by a test of graph construction.
    pub const CODE: &'static str = "struct.unknown";
}

impl<'a> Shape<'a> {
    /// TIME-9a.1: an omitted arm or null contributes no competing struct.
    /// Different sources fall back to the declared type of the selection.
    pub fn selected(declared: &'a Type, sources: impl IntoIterator<Item = Self>) -> Self {
        let mut result = Self::Null;
        for source in sources {
            if source == Self::Null {
                continue;
            }
            if result != Self::Null && result != source {
                return Self::Struct(unwidened(declared));
            }
            result = source;
        }
        result
    }

    /// EXPR-34.8: an abstract endpoint can still prove its own parents.
    pub fn is(self, program: &Program, target: &Type) -> Result<bool, UnknownStruct> {
        let Self::Struct(held) = self else {
            return Ok(false);
        };
        if held == target || inherits(program, held, target) {
            return Ok(true);
        }
        if abstract_type(program, held)
            && (abstract_type(program, target) || inherits(program, target, held))
        {
            return Err(UnknownStruct);
        }
        Ok(false)
    }

    /// EXPR-34.9: success keeps the very same connection and its children.
    pub fn cast(self, program: &Program, target: &Type) -> Result<Self, UnknownStruct> {
        Ok(if self.is(program, target)? {
            self
        } else {
            Self::Null
        })
    }

    /// TIME-9a.2: a lifted argument needs a concrete leaf at each part.
    pub fn concrete(self, program: &Program) -> Result<Self, UnknownStruct> {
        if let Self::Struct(ty) = self
            && abstract_type(program, ty)
        {
            return Err(UnknownStruct);
        }
        Ok(self)
    }
}

fn abstract_type(program: &Program, ty: &Type) -> bool {
    matches!(ty, Type::Named { module, declaration, kind: NamedKind::Struct, .. }
        if program.modules[*module].declarations[*declaration].written(program).abstract_struct)
}

/// TIME-9a.1, GEN-21a: the type in the current function decides whether
/// counting from the end moves. The supplied list's current length cannot
/// settle this. An ordinary offset may only become known at graph build.
pub fn moving_offset(list: &Type, index: Option<i64>) -> bool {
    index.is_none_or(|index| index < 0)
        && matches!(list, Type::List { size, .. } if fixed_list_size(size.as_ref()).is_none())
}

/// TIME-9a.1: a fixed write replaces one part. A moving write can reach
/// every part, leaving the old source possible at each of them.
pub fn write_shapes<'a>(
    declared: &'a Type,
    parts: &mut [Shape<'a>],
    fixed: Option<usize>,
    value: Shape<'a>,
) {
    if let Some(index) = fixed {
        parts[index] = value;
    } else {
        for part in parts {
            *part = Shape::selected(declared, [*part, value]);
        }
    }
}
