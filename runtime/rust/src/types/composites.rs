//! Ordinary aggregate values. Abilities and operations follow the children,
//! including a nested inability to be a key (TYPE-1).

use std::cmp::Ordering;
use std::hash::{DefaultHasher, Hasher};

use super::{Compare, ListView, Part, Reader, Value, Writer, write_nested};
use crate::Tolerance;

// TYPE-14: a null is a value. OPS-2 gives nullable equality but no
// compare_ candidate. TYPE-1 allows hashing a nullable part of a key.
impl<T: Value> Value for Option<T> {
    const NAME: &'static str = "nullable";
    const KEY: bool = false;
    const PARTS: &'static [Part] = &[Part::of::<T>("")];
    const FIXED: usize = 8 + T::FIXED;
    const HASH: Option<fn(&Self) -> u64> = if T::HASH.is_some() {
        Some(|value| {
            value
                .as_ref()
                .map_or(0, |v| T::HASH.unwrap()(v).wrapping_add(1))
        })
    } else {
        None
    };
    const ORDER: Option<Compare<Self>> = None;
    type View<'a> = Option<T::View<'a>>;

    fn equal(&self, other: &Self) -> bool {
        match (self, other) {
            (None, None) => true,
            (Some(a), Some(b)) => a.equal(b),
            _ => false,
        }
    }
    fn close(&self, expected: &Self, within: &mut Tolerance) -> bool {
        match (self, expected) {
            (None, None) => true,
            (Some(a), Some(b)) => a.close(b, within),
            _ => false,
        }
    }
    fn write_text(&self, out: &mut String, nested: bool) {
        if let Some(value) = self {
            value.write_text(out, nested);
        } else {
            out.push_str("null");
        }
    }
    fn write_literal(&self, out: &mut String) {
        if let Some(value) = self {
            value.write_literal(out);
        } else {
            out.push_str("null");
        }
    }
    fn write(&self, writer: &mut Writer<'_>) -> Option<()> {
        writer.word(u64::from(self.is_some()))?;
        match self {
            None => writer.absent::<T>(),
            Some(value) => value.write(writer),
        }
    }
    fn read<'a>(reader: &mut Reader<'a>) -> Option<Self::View<'a>> {
        match reader.word()? {
            0 => {
                reader.absent::<T>()?;
                Some(None)
            }
            1 => Some(Some(T::read(reader)?)),
            _ => None,
        }
    }
    fn own(view: Self::View<'_>) -> Self {
        view.map(T::own)
    }
}

/// `[1, 2]`, each item by `write`.
fn write_list<T>(items: &[T], out: &mut String, write: fn(&T, &mut String)) {
    out.push('[');
    for (index, item) in items.iter().enumerate() {
        if index != 0 {
            out.push_str(", ");
        }
        write(item, out);
    }
    out.push(']');
}

impl<T: Value> Value for Vec<T> {
    const NAME: &'static str = "list";
    const PARTS: &'static [Part] = &[Part::of::<T>("")];
    const FIXED: usize = 8;
    const HASH: Option<fn(&Self) -> u64> = if T::HASH.is_some() {
        Some(|items| {
            let mut state = DefaultHasher::new();
            for item in items {
                state.write_u64(T::HASH.unwrap()(item));
            }
            state.finish()
        })
    } else {
        None
    };
    // OPS-14: length first, then the first non-equivalent position.
    const ORDER: Option<Compare<Self>> = if T::ORDER.is_some() {
        Some(|a, b| {
            if a.len() != b.len() {
                return Some(a.len().cmp(&b.len()));
            }
            for (x, y) in a.iter().zip(b) {
                let order = T::ORDER?(x, y)?;
                if order != Ordering::Equal {
                    return Some(order);
                }
            }
            Some(Ordering::Equal)
        })
    } else {
        None
    };
    type View<'a> = ListView<'a, T>;

    fn equal(&self, other: &Self) -> bool {
        // OPS-12, OPS-14. Only fall back to OPS-2 when comparison is absent.
        if let Some(order) = Self::ORDER {
            return order(self, other) == Some(Ordering::Equal);
        }
        self.len() == other.len() && self.iter().zip(other).all(|(x, y)| x.equal(y))
    }
    fn close(&self, expected: &Self, within: &mut Tolerance) -> bool {
        let mut pairs = self.iter().zip(expected);
        self.len() == expected.len() && pairs.all(|(x, y)| x.close(y, within))
    }
    fn write_text(&self, out: &mut String, _: bool) {
        write_list(self, out, write_nested);
    }
    fn write_literal(&self, out: &mut String) {
        write_list(self, out, T::write_literal);
    }
    fn write(&self, writer: &mut Writer<'_>) -> Option<()> {
        writer.list(self)
    }
    fn read<'a>(reader: &mut Reader<'a>) -> Option<Self::View<'a>> {
        reader.list()
    }
    fn own(view: Self::View<'_>) -> Self {
        view.iter().map(T::own).collect()
    }
}

/// One definition of a concrete struct. The generated view is a tuple of
/// the fields' views in declaration order. The type itself owns its fields.
/// For TYPE-3 identity, supply the declaration's stable qualified name
/// after the version, even when the provider is local to a function.
///
/// ```
/// use hgl_engine::{value_struct, types::Value};
/// value_struct! { struct Point, 1, geometry::Point { x: i64, y: i64 } }
/// assert_eq!(Point { x: 2, y: 3 }.text(), "Point(x: 2, y: 3)");
/// ```
///
/// ```compile_fail
/// use hgl_engine::value_struct;
/// value_struct! { struct Point, 1 { x: i64, y: i64 } }
/// ```
///
/// `impl` before the name gives a struct that is there already the same
/// operations. One that [`stored!`](crate::stored) defines, so that it may lie
/// in a graph, becomes a [`Key`](crate::Key) by it, with the traits that a key
/// has from Rust.
///
/// ```
/// use hgl_engine::{Key, stored, types::Value, value_struct};
/// stored! {
///     #[derive(Clone, Default, PartialEq, Eq, Hash)]
///     struct Point { x: i64, y: i64 }
/// }
/// value_struct! { impl Point, 1, geometry::Point { x: i64, y: i64 } }
/// fn key<K: Key>(key: K) -> String { key.text() }
/// assert_eq!(key(Point { x: 2, y: 3 }), "Point(x: 2, y: 3)");
/// ```
#[macro_export]
macro_rules! value_struct {
    ($(#[$attr:meta])* $vis:vis struct $name:ident, $version:literal, $root:ident $(:: $part:ident)+ {
        $($(#[$fa:meta])* $fv:vis $field:ident: $ty:ty),* $(,)?
    }) => {
        $(#[$attr])*
        #[derive(Clone)]
        $vis struct $name { $($(#[$fa])* $fv $field: $ty,)* }
        $crate::value_struct! { impl $name, $version, $root $(:: $part)+ { $($field: $ty),* } }
    };
    (impl $name:ident, $version:literal, $root:ident $(:: $part:ident)+ {
        $($field:ident: $ty:ty),* $(,)?
    }) => {
        impl $crate::types::Value for $name {
            const IDENTITY: &'static str = concat!(stringify!($root), $("::", stringify!($part)),+);
            $crate::value_struct!(@product stringify!($name), $version, false,
                $($field: $ty => stringify!($field)),*);

            fn own(view: Self::View<'_>) -> Self {
                let ($($field,)*) = view;
                Self { $($field: <$ty as $crate::types::Value>::own($field),)* }
            }
        }
    };
    (@product $name:expr, $version:expr, $tuple:expr,
        $($field:tt: $ty:ty => $label:expr),*) => {
        const NAME: &'static str = $name;
        const VERSION: u32 = $version;
        const PARTS: &'static [$crate::types::Part] = &[
            $($crate::types::Part::of::<$ty>($label),)*
        ];
        const FIXED: usize = if Self::PARTS.is_empty() { 8 } else {
            0 $(+ <$ty as $crate::types::Value>::FIXED)*
        };
        const HASH: Option<fn(&Self) -> u64> =
            if true $(&& <$ty as $crate::types::Value>::HASH.is_some())* {
                Some(|value| {
                    use ::std::hash::Hasher;
                    let mut state = ::std::hash::DefaultHasher::new();
                    state.write_usize(Self::PARTS.len());
                    let _ = value;
                    $(state.write_u64(<$ty as $crate::types::Value>::HASH.unwrap()(&value.$field));)*
                    state.finish()
                })
            } else { None };
        const ORDER: Option<$crate::types::Compare<Self>> =
            if true $(&& <$ty as $crate::types::Value>::ORDER.is_some())* {
                Some(|a, b| {
                    let _ = (a, b);
                    $(
                        let order = <$ty as $crate::types::Value>::ORDER?(&a.$field, &b.$field)?;
                        if order != ::std::cmp::Ordering::Equal { return Some(order); }
                    )*
                    Some(::std::cmp::Ordering::Equal)
                })
            } else { None };
        type View<'a> = ($(<$ty as $crate::types::Value>::View<'a>,)*);

        fn equal(&self, other: &Self) -> bool {
            // OPS-12, OPS-14. An unordered pair is not equivalent.
            if let Some(order) = Self::ORDER {
                return order(self, other) == Some(::std::cmp::Ordering::Equal);
            }
            true $(&& <$ty as $crate::types::Value>::equal(&self.$field, &other.$field))*
        }
        fn close(&self, expected: &Self, within: &mut $crate::Tolerance) -> bool {
            let _ = (expected, &within);
            true $(&& <$ty as $crate::types::Value>::close(&self.$field, &expected.$field, within))*
        }
        fn write_text(&self, out: &mut String, _: bool) {
            $crate::value_struct!(@parts self, out, $tuple, $crate::types::write_nested,
                $($field => $label),*);
        }
        fn write_literal(&self, out: &mut String) {
            $crate::value_struct!(@parts self, out, $tuple, $crate::types::Value::write_literal,
                $($field => $label),*);
        }
        fn write(&self, writer: &mut $crate::types::Writer<'_>) -> Option<()> {
            if Self::PARTS.is_empty() { writer.word(0)?; }
            $(<$ty as $crate::types::Value>::write(&self.$field, writer)?;)*
            Some(())
        }
        fn read<'a>(reader: &mut $crate::types::Reader<'a>) -> Option<Self::View<'a>> {
            if Self::PARTS.is_empty() && reader.word()? != 0 { return None; }
            Some(($(<$ty as $crate::types::Value>::read(reader)?,)*))
        }
    };
    // The body of both texts. `$write` adds each part.
    (@parts $this:expr, $out:expr, $tuple:expr, $write:path, $($field:tt => $label:expr),*) => {
        if !$tuple { $out.push_str(Self::NAME); }
        $out.push('(');
        // FMT-5. Shadow the separator after each position, even when
        // the previous conversion appended no characters.
        let _separator = "";
        $(
            $out.push_str(_separator);
            let _separator = ", ";
            if !$tuple {
                $out.push_str($label);
                $out.push_str(": ");
            }
            $write(&$this.$field, $out);
        )*
        if $tuple && Self::PARTS.len() == 1 { $out.push(','); }
        $out.push(')');
    };
}

// OPS-2, OPS-14, FMT-5. Add one position to each preceding tuple.
macro_rules! tuples {
    ([$($t:ident $n:tt,)*] $next:ident $index:tt, $($rest:tt)*) => {
        impl<$($t: Value,)* $next: Value> Value for ($($t,)* $next,) {
            value_struct!(@product "tuple", 1, true, $($n: $t => "",)* $index: $next => "");

            fn own(view: Self::View<'_>) -> Self {
                ($($t::own(view.$n),)* $next::own(view.$index),)
            }
        }
        tuples!([$($t $n,)* $next $index,] $($rest)*);
    };
    ([$($done:tt)*]) => {};
}

tuples!([] A 0, B 1, C 2, D 3, E 4, F 5, G 6, H 7, I 8, J 9, K 10, L 11,);

impl Value for () {
    value_struct!(@product "tuple", 1, true,);

    fn own(_: ()) {}
}
