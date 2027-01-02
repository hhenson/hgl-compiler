//! The settings of a node and of a lifted call (FN-1): the Rust type of each, and its part
//! in the key by which equal calls share one node (FN-3). Part of the hgl-rust transpiler.
//!
//! ```text
//! i64, f64, bool, a time, an enum    its bits                    Wiring::setting_bits(n)
//! str                                the text itself             name.clone()
//! list<T> of one of these            a key of each element       n.iter().map(..).collect()
//! ```
//!
//! An `f64` is no key of Rust's: its bits have one NaN, and a sign of zero.

use hgl_analyser::{Program, Type};

use crate::graphs::{STR, single_type};

/// How a setting stands in the key of a shared call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keyed {
    /// By its bits.
    Bits,
    /// By the value: a text, or a list of texts.
    Value,
    /// By the bits of each element.
    Elements,
}

/// A setting that a node can have.
#[derive(Debug, Clone)]
pub(crate) struct Setting {
    /// Its Rust type.
    pub(crate) ty: String,
    keyed: Keyed,
}

/// The form of a setting of the type `ty`: a scalar, an enum or a list of some. `None` for
/// any other type.
pub(crate) fn setting(program: &Program, ty: &Type) -> Option<Setting> {
    if let Some(single) = single_type(program, ty) {
        let keyed = if single == STR {
            Keyed::Value
        } else {
            Keyed::Bits
        };
        return Some(Setting {
            ty: single.to_owned(),
            keyed,
        });
    }
    let Type::List { element, .. } = ty else {
        return None;
    };
    let element = single_type(program, element)?;
    let keyed = if element == STR {
        Keyed::Value
    } else {
        Keyed::Elements
    };
    Some(Setting {
        ty: format!("::std::vec::Vec<{element}>"),
        keyed,
    })
}

impl Setting {
    /// What stands for a setting that is declined.
    pub(super) const NONE: Self = Self {
        ty: String::new(),
        keyed: Keyed::Bits,
    };

    /// Whether its bits say all of it. Such a value is a `Copy`.
    pub(crate) fn is_bits(&self) -> bool {
        self.keyed == Keyed::Bits
    }

    /// The Rust of its part in the key, where `name` is the setting.
    pub(crate) fn key(&self, name: &str) -> String {
        const BITS: &str = "::hgl_engine::Wiring::setting_bits";
        match self.keyed {
            Keyed::Bits => format!("{BITS}({name})"),
            Keyed::Value => format!("{name}.clone()"),
            Keyed::Elements => {
                format!("{name}.iter().copied().map({BITS}).collect::<::std::vec::Vec<u64>>()")
            }
        }
    }
}
