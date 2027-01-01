//! The hand-wired engine's ordinary values. A type implements [`Value`]
//! once. Typed code calls it directly and cold paths use [`TypeDef`], which
//! checks Rust types with `Any` and layout definitions with a fingerprint.
//! No graph, stamp or target emitter is involved.

mod composites;
mod layout;
mod member;
mod scalars;
#[cfg(test)]
mod tests;

use std::any::{Any, TypeId};
use std::cmp::Ordering;

pub use layout::{ListView, Reader, Writer, put, view};
pub use member::Member;
pub use scalars::Str;

use crate::Tolerance;

/// A component of a definition. The function keeps even a generic type's
/// description static, without a registry or a heap allocation.
///
/// The child definition and its cached layout fingerprint must agree.
/// Replacing the callback alone would let a bool reader accept the i64
/// word 1 from an older layout (TYPE-1, DESIGN §12).
///
/// ```compile_fail,E0616
/// use hgl_engine::types::{Part, TypeDef};
/// let mut part = Part::of::<i64>("n");
/// part.definition = TypeDef::of::<bool>;
/// ```
#[derive(Clone, Copy)]
pub struct Part {
    /// Field name, or the empty string for a positional component.
    pub name: &'static str,
    definition: fn() -> TypeDef,
    // A parent needs just this word to include the child's whole definition.
    fingerprint: u64,
}

impl Part {
    /// One field, position or payload of type `T`.
    pub const fn of<T: Value>(name: &'static str) -> Self {
        Self {
            name,
            definition: || {
                #[cfg(test)]
                tests::record_visit();
                TypeDef::of::<T>()
            },
            fingerprint: fingerprint_of::<T>(),
        }
    }

    /// Inspect the child whose fingerprint was stored by [`Part::of`].
    pub fn definition(&self) -> TypeDef {
        (self.definition)()
    }
}

/// A comparison may be unordered even when the type has a comparison
/// candidate (OPS-3, NUM-6).
pub type Compare<T> = fn(&T, &T) -> Option<Ordering>;

/// What generated and native code supply for one value type. [`crate::scalar!`]
/// and [`crate::value_struct!`] write the common cases. Optional functions
/// describe the operations a type supplies. [`Value::KEY`] records whether
/// the type can be used directly as a key.
pub trait Value: Clone + 'static {
    /// The scalar or constructor name. Parts distinguish instantiations.
    const NAME: &'static str;
    /// TYPE-3. A nominal type qualifies its name with its origin.
    const IDENTITY: &'static str = Self::NAME;
    /// Raise this when the interpretation changes.
    const VERSION: u32 = 1;
    /// Children in declaration order.
    const PARTS: &'static [Part] = &[];
    /// Bytes before the variable tail. A positive multiple of eight.
    const FIXED: usize;
    /// TYPE-1. Can this value participate in the hash of a composite?
    /// Equal values must hash alike. So must values that compare as
    /// equivalent, since ordered composites use that test (OPS-12, OPS-14).
    const HASH: Option<fn(&Self) -> u64>;
    /// TYPE-14. A nullable part can be hashed inside a key, but a nullable
    /// cannot itself be a dictionary key or set element.
    const KEY: bool = Self::HASH.is_some();
    /// OPS-2, OPS-14. Absent if any required comparison is missing.
    const ORDER: Option<Compare<Self>>;
    /// Read back this type's own text where supported. This is an engine
    /// round trip, separate from HGL's conversion candidates.
    const PARSE: Option<fn(&str) -> Option<Self>> = None;

    /// Scalars by value and variable-sized data borrowed from the layout.
    type View<'a>;

    /// OPS-2. This also applies when the type has no order.
    fn equal(&self, other: &Self) -> bool;
    /// TST-4. Equality in which each number may differ from the `expected` one
    /// `within` a tolerance. A type that holds no number has this default.
    fn close(&self, expected: &Self, within: &mut Tolerance) -> bool {
        let _ = within;
        self.equal(expected)
    }
    /// FMT-5. A string inside a compound value needs quotes.
    fn write_text(&self, out: &mut String, nested: bool);
    /// Standalone engine text, using FMT-5 where defined.
    fn text(&self) -> String {
        let mut out = String::new();
        self.write_text(&mut out, false);
        out
    }
    /// The value as the language writes it, at any depth: what a record and a failed
    /// trace comparison print (`docs/architecture/runner.md`). By default that is its
    /// nested text. A type overrides it where its literal is another, as that of a
    /// `date` is (`@2026-11-22`, and `2026-11-22` in FMT-5), or where it has parts.
    fn write_literal(&self, out: &mut String) {
        self.write_text(out, true);
    }
    /// [`Value::write_literal`] in a text of its own.
    fn literal(&self) -> String {
        let mut out = String::new();
        self.write_literal(&mut out);
        out
    }
    /// Fill the fixed part and append blocks to the tail.
    fn write(&self, writer: &mut Writer<'_>) -> Option<()>;
    /// Check the next value and lend its parts.
    fn read<'a>(reader: &mut Reader<'a>) -> Option<Self::View<'a>>;
    /// Take an independent copy when it must outlive the bytes.
    fn own(view: Self::View<'_>) -> Self;
}

/// [`Value::write_text`] of a part. Its signature is that of [`Value::write_literal`],
/// so what writes a composite takes either.
#[doc(hidden)]
pub fn write_nested<T: Value>(value: &T, out: &mut String) {
    value.write_text(out, true);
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
    /// TYPE-3 identity, independent of the short name used in text.
    pub identity: &'static str,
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
    /// TYPE-1, TYPE-14. Eligible as a dictionary key or set element.
    pub key: bool,
    /// Hash for use in a composite, including a nullable part.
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
            identity: T::IDENTITY,
            key: T::KEY,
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

    /// Stable FNV-1a over the name, identity, version, size, abilities
    /// and ordered parts. Rust's TypeId and default hasher may change
    /// between builds. This identifies a layout, it does not authenticate it.
    pub const fn fingerprint(&self) -> u64 {
        let mut state = Fingerprint(0xcbf29ce484222325);
        state.name(self.name);
        state.name(self.identity);
        state.add(&self.version.to_le_bytes());
        state.add(&(self.fixed as u64).to_le_bytes());
        state.add(&[
            self.key as u8,
            self.hash.is_some() as u8,
            self.order.is_some() as u8,
            self.parse.is_some() as u8,
        ]);
        state.add(&(self.parts.len() as u64).to_le_bytes());
        let mut i = 0;
        while i < self.parts.len() {
            let part = &self.parts[i];
            state.name(part.name);
            state.add(&part.fingerprint.to_le_bytes());
            i += 1;
        }
        state.0
    }
}

// An inline const is evaluated at compile time for each T. Part::of
// stores that result in the parent's static list. A repeated child never
// requires another walk through its own parts, even on the first read.
const fn fingerprint_of<T: Value>() -> u64 {
    const { TypeDef::of::<T>().fingerprint() }
}

struct Fingerprint(u64);

impl Fingerprint {
    const fn name(&mut self, name: &str) {
        self.add(&(name.len() as u64).to_le_bytes());
        self.add(name.as_bytes());
    }

    const fn add(&mut self, bytes: &[u8]) {
        // A while loop works during const evaluation, unlike an iterator.
        let mut i = 0;
        while i < bytes.len() {
            self.0 ^= bytes[i] as u64;
            self.0 = self.0.wrapping_mul(0x100000001b3);
            i += 1;
        }
    }
}
