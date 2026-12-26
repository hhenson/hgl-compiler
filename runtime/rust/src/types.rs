//! The hand-wired engine's ordinary values. A type implements [`Value`]
//! once. Typed code calls it directly and cold paths use [`TypeDef`], which
//! checks Rust types with `Any` and layout definitions with a fingerprint.
//! No graph, stamp or target emitter is involved.

mod composites;
mod layout;
mod scalars;

use std::any::{Any, TypeId};
use std::cmp::Ordering;

pub use layout::{ListView, Reader, Writer, put, view};
pub use scalars::Str;

/// A component of a definition. The function keeps even a generic type's
/// description static, without a registry or a heap allocation.
#[derive(Clone, Copy)]
pub struct Part {
    /// Field name, or the empty string for a positional component.
    pub name: &'static str,
    /// Definition of the component.
    pub definition: fn() -> TypeDef,
}

impl Part {
    /// One field, position or payload of type `T`.
    pub const fn of<T: Value>(name: &'static str) -> Self {
        Self {
            name,
            definition: TypeDef::of::<T>,
        }
    }
}

/// A comparison may be unordered even when the type has a comparison
/// candidate (OPS-3, NUM-6).
pub type Compare<T> = fn(&T, &T) -> Option<Ordering>;

/// What generated and native code supply for one value type. [`crate::scalar!`]
/// and [`crate::value_struct!`] write the common cases. Abilities are the
/// functions themselves, so no flag can claim an absent implementation.
pub trait Value: Clone + 'static {
    /// The scalar or constructor name. Parts distinguish instantiations.
    const NAME: &'static str;
    /// Raise this when the interpretation changes.
    const VERSION: u32 = 1;
    /// Children in declaration order.
    const PARTS: &'static [Part] = &[];
    /// Bytes before the variable tail. A positive multiple of eight.
    const FIXED: usize;
    /// TYPE-1. A hash is available exactly for keys.
    const HASH: Option<fn(&Self) -> u64>;
    /// OPS-2, OPS-14. Absent if any required comparison is missing.
    const ORDER: Option<Compare<Self>>;
    /// Read back this type's own text where supported. This is an engine
    /// round trip, separate from HGL's conversion candidates.
    const PARSE: Option<fn(&str) -> Option<Self>> = None;

    /// Scalars by value and variable-sized data borrowed from the layout.
    type View<'a>;

    /// OPS-2. This also applies when the type has no order.
    fn equal(&self, other: &Self) -> bool;
    /// FMT-5. A string inside a compound value needs quotes.
    fn write_text(&self, out: &mut String, nested: bool);
    /// Standalone engine text, using FMT-5 where defined.
    fn text(&self) -> String {
        let mut out = String::new();
        self.write_text(&mut out, false);
        out
    }
    /// Fill the fixed part and append blocks to the tail.
    fn write(&self, writer: &mut Writer<'_>) -> Option<()>;
    /// Check the next value and lend its parts.
    fn read<'a>(reader: &mut Reader<'a>) -> Option<Self::View<'a>>;
    /// Take an independent copy when it must outlive the bytes.
    fn own(view: Self::View<'_>) -> Self;
}

/// A borrowed layout checked by the erased table. Downcasting checks the
/// actual Rust type too, even for two providers of one layout.
pub struct Checked<'a> {
    bytes: &'a [u8],
    ty: TypeId,
}

impl<'a> Checked<'a> {
    /// Access the typed view without allocating.
    pub fn get<T: Value>(&self) -> Option<T::View<'a>> {
        (self.ty == TypeId::of::<T>()).then(|| view::<T>(self.bytes))?
    }
}

/// A comparison from the table. Outer `None` rejects a wrong type, inner
/// `None` is the OPS-3 unordered outcome.
pub type ErasedCompare = fn(&dyn Any, &dyn Any) -> Option<Option<Ordering>>;

/// The cold path owns the parsed value and can downcast it with `Any`.
pub type ErasedParse = fn(&str) -> Option<Box<dyn Any>>;

/// The row used when the type is learned at run time. An operand of a
/// different Rust type always gives `None`.
#[derive(Clone, Copy)]
pub struct TypeDef {
    /// Scalar or constructor.
    pub name: &'static str,
    /// Provider version.
    pub version: u32,
    /// Fields or parameters.
    pub parts: &'static [Part],
    /// Bytes of the fixed part.
    pub fixed: usize,
    /// Write into a reusable buffer.
    pub put: fn(&dyn Any, &mut Vec<u8>) -> Option<()>,
    /// Validate a layout and borrow it.
    pub view: fn(&[u8]) -> Option<Checked<'_>>,
    /// Compare for equality.
    pub equal: fn(&dyn Any, &dyn Any) -> Option<bool>,
    /// Format as a standalone value.
    pub text: fn(&dyn Any) -> Option<String>,
    /// TYPE-1 key hash, if available.
    pub hash: Option<fn(&dyn Any) -> Option<u64>>,
    /// OPS-2 comparison, if available.
    pub order: Option<ErasedCompare>,
    /// Text reader, if available.
    pub parse: Option<ErasedParse>,
}

impl TypeDef {
    /// Build the row directly from the typed implementation.
    pub const fn of<T: Value>() -> Self {
        Self {
            name: T::NAME,
            version: T::VERSION,
            parts: T::PARTS,
            fixed: T::FIXED,
            put: |v, out| put(v.downcast_ref::<T>()?, out),
            view: |bytes| {
                view::<T>(bytes)?;
                Some(Checked {
                    bytes,
                    ty: TypeId::of::<T>(),
                })
            },
            equal: |a, b| Some(a.downcast_ref::<T>()?.equal(b.downcast_ref()?)),
            text: |v| Some(v.downcast_ref::<T>()?.text()),
            hash: if T::HASH.is_some() {
                Some(|v| Some(T::HASH?(v.downcast_ref()?)))
            } else {
                None
            },
            order: if T::ORDER.is_some() {
                Some(|a, b| Some(T::ORDER?(a.downcast_ref()?, b.downcast_ref()?)))
            } else {
                None
            },
            parse: if T::PARSE.is_some() {
                Some(|text| Some(Box::new(T::PARSE?(text)?)))
            } else {
                None
            },
        }
    }

    /// Stable FNV-1a over length-delimited names, version, size, abilities
    /// and the ordered parts. Rust's TypeId and default hasher may change
    /// between builds. This identifies a layout, it does not authenticate it.
    pub fn fingerprint(&self) -> u64 {
        let mut state = 0xcbf29ce484222325u64;
        let mut add = |bytes: &[u8]| {
            for byte in bytes {
                state ^= u64::from(*byte);
                state = state.wrapping_mul(0x100000001b3);
            }
        };
        add(&(self.name.len() as u64).to_le_bytes());
        add(self.name.as_bytes());
        add(&self.version.to_le_bytes());
        add(&(self.fixed as u64).to_le_bytes());
        add(&[
            self.hash.is_some() as u8,
            self.order.is_some() as u8,
            self.parse.is_some() as u8,
        ]);
        add(&(self.parts.len() as u64).to_le_bytes());
        for part in self.parts {
            add(&(part.name.len() as u64).to_le_bytes());
            add(part.name.as_bytes());
            add(&(part.definition)().fingerprint().to_le_bytes());
        }
        state
    }
}
