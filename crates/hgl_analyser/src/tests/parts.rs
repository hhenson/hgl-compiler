//! Parts of types for unit tests that need no source: parameters told apart by
//! a number, and what most types are made of.

use hgl_diagnostics::Location;
use hgl_source::{SourceMap, Span};

use crate::types::{Constant, ConstantValue, Parameter, Scalar, Type};

/// Where the parameter numbered `index`, 0 to 7, is declared.
pub(crate) fn at(index: u32) -> Location {
    let file = SourceMap::new().add("m.hgl", "ABCDEFGH").unwrap();
    Location::new(file, Span::new(index, index + 1))
}

/// The type parameter, or the pack, numbered `index`.
pub(crate) fn parameter(index: u32) -> Type {
    Type::Parameter {
        name: format!("T{index}"),
        at: at(index),
    }
}

/// The value parameter numbered `index`.
pub(crate) fn value(index: u32) -> ConstantValue {
    ConstantValue::Parameter {
        name: format!("N{index}"),
        at: at(index),
    }
}

/// `value` as a type holds it, with a text that says it was given.
pub(crate) fn constant(value: ConstantValue) -> Constant {
    Constant {
        text: "given".to_string(),
        value,
    }
}

/// The type `i64`.
pub(crate) fn int() -> Type {
    Type::Scalar(Scalar::I64)
}

/// An ordinary parameter of a callable, `value: ty`.
pub(crate) fn input(ty: Type) -> Parameter {
    Parameter {
        name: "value".to_string(),
        at: at(7),
        configuration: false,
        constant: false,
        var: false,
        reference: false,
        ty,
        pack: None,
        pack_bounds: (0, None),
        has_default: false,
    }
}
