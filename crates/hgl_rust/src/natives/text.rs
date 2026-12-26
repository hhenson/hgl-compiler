//! Core's native functions for text and bytes in the Rust transpiler.

use super::Native;

/// The declarations with Rust bodies.
pub(super) const WRITTEN: &[Native] = &[];

#[cfg(test)]
const PORT: &str = "Text and byte natives (#3279)";

/// The declarations waiting for Rust bodies.
#[cfg(test)]
#[rustfmt::skip]
pub(super) const DEFERRED: &[super::Deferred] = &[
    ("native impl const fn len(values: str) -> i64", PORT),
    ("native impl const fn len(values: bytes) -> i64", PORT),
    ("native impl const fn add_(lhs: str, rhs: str) -> str", PORT),
    ("native impl const fn add_(lhs: bytes, rhs: bytes) -> bytes", PORT),
    ("native impl const fn mul_(lhs: str, rhs: i64) -> str", PORT),
    ("native impl const fn compare_(lhs: bytes, rhs: bytes) -> CmpResult", PORT),
    ("native impl const fn convert(value: i64) -> str", PORT),
    ("native impl const fn convert(value: f64) -> str", PORT),
    ("native impl const fn convert(value: bool) -> str", PORT),
    ("native impl const fn convert(value: str) -> bytes", PORT),
    (r#"native impl const fn convert<const invalid: InvalidPolicy = .error>(value: bytes) -> result<str, error>
    requires invalid == .error"#, PORT),
    (r#"native impl const fn convert<const invalid: InvalidPolicy>(value: bytes) -> str
    requires invalid == .fail"#, PORT),
    ("export native const fn contiguous(data: bytes) -> bytes", PORT),
    ("native const fn int_in_bytes(data: bytes, order: ByteOrder, signed: bool) -> result<i64, error>", PORT),
    ("native const fn bytes_of_int(value: i64, size: i64, order: ByteOrder, signed: bool) -> result<bytes, error>", PORT),
];
