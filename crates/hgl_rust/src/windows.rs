//! The Rust types of rolling windows (TYPE-11). Part of the hgl-rust
//! transpiler: `graphs` names the type of a connection by it, and `nodes` the
//! result and the inputs of a written node.
//!
//! The engine has one type for a window of a tick count and one for a window of
//! a duration, each with its resolved bounds (`hgl_engine::window`). A node
//! gives an arrival to the first itself. The second is a node of the engine's
//! own beside it, which wakes as a value leaves (END-9).

use hgl_analyser::{ConstantValue, Type};

use crate::graphs::{CMP, scalar_type};

/// What a window is bounded by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A number of arrivals.
    Count,
    /// An age, in microseconds.
    Time,
}

/// A window of a scalar, whose bounds are known.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Window {
    /// The Rust type of what it holds.
    pub(crate) element: &'static str,
    kind: Kind,
    maximum: i64,
    minimum: i64,
}

impl Window {
    /// The window that `ty` is. `None` for any other type, and for a window
    /// that is not written: one of no scalar, of a `CmpResult`, which the
    /// engine keeps in no window, or with a bound that is no known constant.
    pub(crate) fn of(ty: &Type) -> Option<Self> {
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
            element: scalar_type(value).filter(|&element| element != CMP)?,
            kind,
            maximum,
            minimum,
        })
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

    /// Whether the node that gives it publishes each arrival as a scalar, for
    /// the engine's own node to hold.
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

/// The Rust type of what a connection of `ty` carries: a scalar, or a window
/// of one. `None` for a type that is not written.
pub(crate) fn port_type(ty: &Type) -> Option<String> {
    match scalar_type(ty) {
        Some(scalar) => Some(scalar.to_string()),
        None => Window::of(ty).map(|window| window.text()),
    }
}
