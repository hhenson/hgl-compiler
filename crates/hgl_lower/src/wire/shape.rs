//! EXPR-34 and TIME-9a: the struct carried by one connection while a
//! graph is built. A target keeps one per part, alongside its own port.

use crate::types::{fixed_list_size, inherits, unwidened};
use hgl_analyser::written::WrittenView;
use hgl_analyser::{DeclarationKind, EndpointShapes, NamedKind, Phase, Program, Type};

use super::{Admits, Call, Position, Selector, StructOp, Wired};
use crate::selection::Selection;

/// What the graph knows about one plain struct endpoint. A graph call,
/// a capture and a binding forward this unchanged. A node starts afresh
/// with its declared type. A temporal choice joins the possible sources.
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
            && (abstract_type(program, ty) || ty.has_window_field(program))
        {
            return Err(UnknownStruct);
        }
        Ok(self)
    }
}

/// TYPE-3: whether `ty` is an `abstract struct`.
pub fn abstract_type(program: &Program, ty: &Type) -> bool {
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

/// The source set for an indexed read or write (TIME-9a, GEN-21g).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexSource {
    /// An ordinary key or a position independent of growth.
    Fixed,
    /// A live key or index, or a negative offset into a growing list.
    Moving,
    /// An ordinary offset whose sign is known only at graph build.
    AtBuild,
}

impl IndexSource {
    /// Resolve the source set once the ordinary index has been evaluated.
    /// The caller supplies its signed value before normalizing from the end.
    pub fn moves(self, offset: i64) -> bool {
        self == Self::Moving || self == Self::AtBuild && offset < 0
    }
}

impl Selector {
    /// TIME-9a.1: `selected` is the resolved child for an ordinary key
    /// or index. A moving selection considers all positions instead.
    pub fn shape<'a>(
        &self,
        declared: &'a Type,
        offset: i64,
        selected: Shape<'a>,
        parts: impl IntoIterator<Item = Shape<'a>>,
    ) -> Shape<'a> {
        if matches!(self, Self::Followed { source, .. } if source.moves(offset)) {
            Shape::selected(declared, parts)
        } else {
            selected
        }
    }
}

impl Position {
    /// TIME-9a.1: a fixed write replaces a part. A moving write can reach
    /// every part, leaving the old source possible at each. Apply this to
    /// each existing part and to the new entry with a null previous source.
    pub fn written_shape<'a>(
        &self,
        declared: &'a Type,
        offset: i64,
        selected: bool,
        previous: Shape<'a>,
        value: Shape<'a>,
    ) -> Shape<'a> {
        if matches!(self, Self::Indexed { source, .. } if source.moves(offset)) {
            Shape::selected(declared, [previous, value])
        } else if selected {
            value
        } else {
            previous
        }
    }
}

impl Selection {
    /// TIME-9a.1: each output of a temporal if or switch keeps the common
    /// struct of its non-null sources. A missing branch supplies no source.
    pub fn output_shape<'a>(
        &'a self,
        output: usize,
        locals: &'a [hgl_analyser::hir::Local],
        sources: impl IntoIterator<Item = Shape<'a>>,
    ) -> Shape<'a> {
        Shape::selected(self.gives[output].ty(locals), sources)
    }
}

/// TIME-9a.2–3: what a lifted call reads from a connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admission {
    /// Read the concrete value, subject to the usual validity guards.
    Whole,
    /// Observe list length or valid dictionary entries only.
    Structure,
}

impl Admits {
    /// Check the carried struct of the argument and each of its parts.
    /// The graph builder supplies them in any order, including nested parts.
    pub fn admission<'a>(
        &self,
        program: &Program,
        parts: impl IntoIterator<Item = Shape<'a>>,
    ) -> Result<Admission, UnknownStruct> {
        if parts
            .into_iter()
            .all(|shape| shape.concrete(program).is_ok())
        {
            Ok(Admission::Whole)
        } else if self.structure_only {
            Ok(Admission::Structure)
        } else {
            Err(UnknownStruct)
        }
    }
}

impl Call {
    /// TIME-9a.1: a graph forwards the connection its body gives, even
    /// across capture. A node, service or dispatch exposes its declaration.
    pub fn forwards_shape(&self, program: &Program) -> bool {
        self.graph.is_some()
            || self
                .callee
                .declaration()
                .is_some_and(|(module, declaration)| {
                    let unit = &program.modules[module];
                    matches!(
                        unit.declarations[declaration].kind,
                        DeclarationKind::Function(_) | DeclarationKind::Implementation(_, _)
                    ) && unit.phases.get(declaration) == Some(&Some(Phase::Graph))
                })
    }
}

impl Wired {
    /// Compute one plain struct output at graph build. `source` is the
    /// shape of the supplied operand, evaluated ordinary value, graph
    /// result or selected part. A write to a child retains its parent's
    /// original shape. Lifted and node results start at their declaration.
    pub fn output_shape<'a>(
        &self,
        program: &Program,
        declared: &'a Type,
        source: Shape<'a>,
    ) -> Result<Shape<'a>, UnknownStruct> {
        match self {
            Self::Struct {
                operation: StructOp::Cast,
                ty,
                ..
            } => source.cast(program, ty),
            Self::Alias { .. }
            | Self::Child { .. }
            | Self::Made { .. }
            | Self::View { .. }
            | Self::Constant { .. }
            | Self::Capture { .. }
            | Self::Captured { error: false, .. }
            | Self::Struct {
                operation: StructOp::Proved,
                ..
            } => Ok(source),
            Self::Call { call } if call.forwards_shape(program) => Ok(source),
            Self::Silent { .. } => Ok(Shape::Null),
            _ => Ok(Shape::Struct(unwidened(declared))),
        }
    }
}
