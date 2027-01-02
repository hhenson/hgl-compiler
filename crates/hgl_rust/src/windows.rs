//! The Rust types of rolling windows (TYPE-11). Part of the hgl-rust
//! transpiler: `composites` names the type of a connection by it, and `nodes` the
//! result and the inputs of a written node.
//!
//! The engine has one type for a window of a tick count and one for a window of
//! a duration, each with its resolved bounds (`hgl_engine::window`). A node
//! writes arrivals directly or supplies them to a separate duration node
//! that wakes as each value leaves (END-9).

use crate::composites::{Shape, converts, nullable_scalar};
use hgl_analyser::{ConstantValue, Program, Type};

use crate::graphs::{CMP, scalar_type, single_type};

/// What a window is bounded by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A number of arrivals.
    Count,
    /// An age, in microseconds.
    Time,
}

/// A window of an ordinary value, whose bounds are known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Window {
    /// The Rust type of what it holds.
    pub(crate) element: String,
    kind: Kind,
    maximum: i64,
    minimum: i64,
}

impl Window {
    /// The window that `ty` is. `None` for any other type, and for a window
    /// that is not written: an unsupported element or an unresolved bound.
    pub(crate) fn of(program: &Program, ty: &Type) -> Option<Self> {
        let Type::RollingWindow {
            value,
            maximum,
            minimum,
        } = ty
        else {
            return None;
        };
        // TYPE-11: an omitted minimum equals the maximum.
        let minimum = minimum.as_ref().unwrap_or(maximum);
        let (kind, maximum, minimum) = match (&maximum.value, &minimum.value) {
            (ConstantValue::Int(most), ConstantValue::Int(least)) => (Kind::Count, *most, *least),
            (ConstantValue::Duration(most), ConstantValue::Duration(least)) => {
                (Kind::Time, *most, *least)
            }
            _ => return None,
        };
        Some(Self {
            element: element_type(program, value)?,
            kind,
            maximum,
            minimum,
        })
    }

    /// TYPE-9. The window that `ty` is, where that can be a part of a composite or the entry
    /// of a dictionary: one of scalars, of enums or of the nullables of those.
    pub(crate) fn part(program: &Program, ty: &Type) -> Option<Self> {
        let Type::RollingWindow { value, .. } = ty else {
            return None;
        };
        let held =
            single_scalar(program, value).is_some() || nullable_scalar(program, value).is_some();
        held.then(|| Self::of(program, ty)).flatten()
    }

    /// TST-16. Replay arrivals at their trace times. `cells` is the list of them.
    pub(crate) fn replay(&self, cells: &str) -> String {
        let ty = &self.element;
        if self.timed() {
            let held = self.held("arrivals");
            format!("{{ let arrivals = wiring.replay::<{ty}>({cells}); {held} }}")
        } else {
            format!(
                "wiring.replay_count::<{ty}, {}, {}>({cells})",
                self.maximum, self.minimum
            )
        }
    }

    /// Its Rust type.
    pub(crate) fn text(&self) -> String {
        let name = match self.kind {
            Kind::Count => "CountWindow",
            Kind::Time => "TimeWindow",
        };
        format!(
            "::hgl_engine::window::{name}<{}, {}, {}>",
            self.element, self.maximum, self.minimum
        )
    }

    /// Whether an exit wake is needed.
    pub(crate) fn timed(&self) -> bool {
        self.kind == Kind::Time
    }

    /// The Rust that holds what the connection `arrivals` publishes, for a
    /// window of a duration.
    pub(crate) fn held(&self, arrivals: &str) -> String {
        format!(
            "wiring.time_window::<_, {}, {}>({arrivals})",
            self.maximum, self.minimum
        )
    }
}

/// The Rust type of a scalar or of an enum of a program (TYPE-7), which one value is.
fn single_scalar(program: &Program, ty: &Type) -> Option<&'static str> {
    single_type(program, ty).filter(|&name| name != CMP)
}

/// TYPE-11. A window holds snapshots, including the ordinary representation
/// of a collection and the unstamped fields of a tuple or struct.
fn element_type(program: &Program, ty: &Type) -> Option<String> {
    let scalar = |ty| scalar_type(program, ty).filter(|&name| name != CMP);
    Some(match ty {
        Type::Nullable(_) => nullable_scalar(program, ty)?,
        Type::List { element, .. } => {
            format!("::std::vec::Vec<{}>", scalar(element)?)
        }
        Type::Set(element) if scalar(element).is_some() => {
            crate::nodes::ordinary_type(program, ty)?
        }
        Type::Dict { key, value } if scalar(key).is_some() && scalar(value).is_some() => {
            crate::nodes::ordinary_type(program, ty)?
        }
        Type::Set(_) | Type::Dict { .. } => return None,
        _ if let Some(ty) = single_scalar(program, ty) => ty.to_owned(),
        // What is read of a window is a list of its elements as they lie there.
        _ if converts(program, ty) => return None,
        _ => Shape::whole(program, ty)?.value(),
    })
}
