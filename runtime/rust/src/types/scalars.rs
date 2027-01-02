//! The engine's one-word providers and shared text. Calendar validation
//! and printed forms come from the same crate as constant evaluation.

use std::cmp::Ordering;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use hgl_value_rules::temporal::{CivilDateTime, Date, DateTime, Duration, Time};
use hgl_value_rules::text;

use super::{Compare, Reader, Value, Writer};
use crate::Tolerance;
use crate::stored::registered;

/// Implement [`Value`] for a copyable scalar with `PartialEq`. Give its
/// display name, version and qualified declaration name, then conversion
/// to a word and checked conversion back, text appender, and optional
/// key hash, comparison and text reader. After a `=>` comes how two are
/// close, for a number ([`Value::close`]). After a `;` comes the appender of
/// the literal, where that is not the text ([`Value::write_literal`]).
///
/// Use the same qualified name across builds and providers of one
/// declaration. Rust module paths omit local scopes (DESIGN §12).
///
/// ```
/// use hgl_engine::{scalar, types::Value};
/// #[derive(Clone, Copy, PartialEq)]
/// struct Price(u64);
/// scalar!(Price, "price", 1, market::Price,
///     |p: Price| p.0, |word| Some(Price(word)),
///     |out: &mut String, p: Price| out.push_str(&p.0.to_string()), None, None, None);
/// assert_eq!(Price::IDENTITY, "market::Price");
/// ```
///
/// A display name and version alone cannot distinguish two local types.
///
/// ```compile_fail
/// use hgl_engine::scalar;
/// #[derive(Clone, Copy, PartialEq)]
/// struct Price(u64);
/// scalar!(Price, "price", 1, |p: Price| p.0, |word| Some(Price(word)),
///     |_: &mut String, _: Price| (), None, None, None);
/// ```
#[macro_export]
macro_rules! scalar {
    ($ty:ty, $name:expr, $version:expr, $root:ident $(:: $part:ident)+, $($args:tt)*) => {
        $crate::scalar!(@define concat!(stringify!($root), $("::", stringify!($part)),+),
            $ty, $name, $version, $($args)*);
    };
    (@define $identity:expr, $ty:ty, $name:expr, $version:expr, $pack:expr, $unpack:expr, $print:expr,
     $hash:expr, $order:expr, $parse:expr $(=> $close:expr)? $(; $literal:expr)? $(,)?) => {
        impl $crate::types::Value for $ty {
            const IDENTITY: &'static str = $identity;
            const NAME: &'static str = $name;
            const VERSION: u32 = $version;
            const FIXED: usize = 8;
            const HASH: Option<fn(&Self) -> u64> = $hash;
            const ORDER: Option<$crate::types::Compare<Self>> = $order;
            const PARSE: Option<fn(&str) -> Option<Self>> = $parse;
            type View<'a> = Self;

            fn equal(&self, other: &Self) -> bool {
                self == other
            }
            $(fn close(&self, expected: &Self, within: &mut $crate::Tolerance) -> bool {
                ($close)(within, *self, *expected)
            })?
            fn write_text(&self, out: &mut String, _: bool) {
                ($print)(out, *self)
            }
            $(fn write_literal(&self, out: &mut String) {
                ($literal)(out, *self)
            })?
            fn write(&self, writer: &mut $crate::types::Writer<'_>) -> Option<()> {
                writer.word(($pack)(*self))
            }
            fn read<'a>(reader: &mut $crate::types::Reader<'a>) -> Option<Self> {
                ($unpack)(reader.word()?)
            }
            fn own(view: Self) -> Self {
                view
            }
        }
    };
}

// Built-in types have canonical HGL identities independent of this module. One
// that is a number has how two are close after a `=>` (TST-4).
macro_rules! builtin {
    ($ty:ty, $name:literal, $($args:tt)*) => {
        scalar!(@define $name, $ty, $name, $($args)*);
    };
}

fn key<T: Hash>(value: &T) -> u64 {
    let mut state = DefaultHasher::new();
    value.hash(&mut state);
    state.finish()
}

// TYPE-1, NUM-5, NUM-6. An f64 is never a key, even when finite. The
// layout preserves its bits, including the sign of zero and NaN payloads.
builtin!(
    i64,
    "i64",
    1,
    i64::cast_unsigned,
    |word: u64| Some(word.cast_signed()),
    text::i64_text,
    Some(key),
    Some(i64::partial_cmp),
    Some(|s| s.parse().ok()) => Tolerance::i64
);
builtin!(
    f64,
    "f64",
    1,
    f64::to_bits,
    |word| Some(f64::from_bits(word)),
    text::f64_text,
    None,
    Some(f64::partial_cmp),
    Some(|s| s.parse().ok()) => Tolerance::f64
);
builtin!(
    bool,
    "bool",
    1,
    u64::from,
    |word| match word {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    },
    |out: &mut String, flag| out.push_str(if flag { "true" } else { "false" }),
    Some(key),
    Some(bool::partial_cmp),
    Some(|s| s.parse().ok())
);

// TYPE-2, OPS-2, FMT-5. Constructors check years and time of day. The
// literals of the first three are not their texts (LEX-11, LEX-12).
builtin!(
    Date,
    "date",
    1,
    |v: Date| i64::from(v.days()).cast_unsigned(),
    |w: u64| Date::from_days(i32::try_from(w.cast_signed()).ok()?),
    text::date_text,
    Some(key),
    Some(Date::partial_cmp),
    None;
    text::date_literal
);
builtin!(
    Time,
    "time",
    1,
    |v: Time| v.micros().cast_unsigned(),
    |w: u64| Time::from_micros(w.cast_signed()),
    text::time_text,
    Some(key),
    Some(Time::partial_cmp),
    None;
    text::time_literal
);
builtin!(
    DateTime,
    "datetime",
    1,
    |v: DateTime| v.micros().cast_unsigned(),
    |w: u64| DateTime::from_micros(w.cast_signed()),
    text::datetime_text,
    Some(key),
    Some(DateTime::partial_cmp),
    None;
    text::datetime_literal
);
builtin!(
    Duration,
    "duration",
    1,
    |v: Duration| v.micros().cast_unsigned(),
    |w: u64| Some(Duration::from_micros(w.cast_signed())),
    text::duration_text,
    Some(key),
    Some(Duration::partial_cmp),
    None
);

// OPS-2 admits comparison. Its direction is proposed. Match hgraph's
// order and use the literal as engine text, outside FMT-5 conversions.
builtin!(
    CivilDateTime,
    "civil_datetime",
    1,
    |v: CivilDateTime| v.micros().cast_unsigned(),
    |w: u64| CivilDateTime::from_micros(w.cast_signed()),
    text::civil_datetime_literal,
    Some(key),
    Some(CivilDateTime::partial_cmp),
    None
);

const INLINE: usize = 22;

// One byte for the discriminant, one for the length. Arc<str> places the
// atomic counts and the text in a single allocation.
#[derive(Clone)]
enum Text {
    Short(u8, [u8; INLINE]),
    Long(Arc<str>),
}

registered! { [] Text { Self::Short(length, bytes), Self::Long(shared) } }

/// HGL `str` (TYPE-1). The private representation makes invalid UTF-8 and
/// an out-of-range short length unconstructible outside this module.
#[derive(Clone)]
pub struct Str(Text);

registered! { [] Str { Self(text) } }

impl std::ops::Deref for Str {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl From<String> for Str {
    fn from(value: String) -> Self {
        Self::from(value.as_str())
    }
}

impl From<&str> for Str {
    fn from(text: &str) -> Self {
        if text.len() > INLINE {
            return Self(Text::Long(Arc::from(text)));
        }
        let mut bytes = [0; INLINE];
        bytes[..text.len()].copy_from_slice(text.as_bytes());
        Self(Text::Short(text.len() as u8, bytes))
    }
}

impl Str {
    /// Borrow the characters without copying either representation.
    pub fn as_str(&self) -> &str {
        match &self.0 {
            Text::Short(n, bytes) => str::from_utf8(&bytes[..usize::from(*n)]).expect("from a str"),
            Text::Long(text) => text,
        }
    }
}

impl PartialEq for Str {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}
impl Eq for Str {}

impl Hash for Str {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl PartialOrd for Str {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Str {
    fn cmp(&self, other: &Self) -> Ordering {
        // OPS-2: UTF-8 byte order is scalar value order.
        self.as_str().cmp(other.as_str())
    }
}

impl Value for Str {
    const NAME: &'static str = "str";
    const FIXED: usize = 8;
    const HASH: Option<fn(&Self) -> u64> = Some(key);
    const ORDER: Option<Compare<Self>> = Some(Self::partial_cmp);
    const PARSE: Option<fn(&str) -> Option<Self>> = Some(|s| Some(Self::from(s)));
    type View<'a> = &'a str;

    fn equal(&self, other: &Self) -> bool {
        self == other
    }
    fn write_text(&self, out: &mut String, nested: bool) {
        if nested {
            text::quoted(out, self.as_str());
        } else {
            out.push_str(self.as_str());
        }
    }
    fn write(&self, writer: &mut Writer<'_>) -> Option<()> {
        writer.string(self.as_str())
    }
    fn read<'a>(reader: &mut Reader<'a>) -> Option<&'a str> {
        reader.string()
    }
    fn own(view: &str) -> Self {
        Self::from(view)
    }
}
