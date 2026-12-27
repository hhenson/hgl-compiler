//! `is_contiguous`, the one member that a `bytes` has (TYPE-24, core's
//! IDX-9; GEN-19, condition 6): where it is read, and what rejects.
//!
//! A source with `#!` comments says what is reported of each line, and
//! nothing else is (`common::marked`).

use crate::common;

use common::marked;

/// TYPE-24, condition 2: a `bool`, read of a value, a part, a `T?` and a
/// result, by `getattr_` too, in value code, a hook and a graph, where it
/// lifts (FN-6). FN-1: what it gives of a `const` parameter is fixed.
#[test]
fn is_contiguous_is_a_bool_wherever_it_is_read() {
    marked(&[(
        "m.hgl",
        r#"module m
struct Part {
    data: bytes
    note: bytes?
}
const EMPTY: bool = convert<bytes>("").is_contiguous
const fn of_a_value(x: bytes, z: result<bytes, error>, y: bytes?) -> bool =>
    x.is_contiguous && y.is_contiguous && z.is_contiguous
const fn of_a_part(x: Part) -> bool => x.data.is_contiguous || x.note.is_contiguous
const fn by_name(x: bytes) -> bool => getattr_(x, "is_contiguous")
fn lifted(x: bytes) -> bool => x.is_contiguous
fn lifted_of_a_field(x: Part) -> bool => x.data.is_contiguous
fn in_a_hook(x: bytes) -> bool {
    when modified(x) { return x.is_contiguous }
}
fn takes(x: i64, const one: bool) -> bool {
    when { return one }
}
fn fixed(x: i64, const data: bytes) -> bool => takes(x, data.is_contiguous)
"#,
    )]);
}

/// TYPE-24: it is read and never assigned, and there is no other.
#[test]
fn a_bytes_has_no_other_member_and_none_is_assigned() {
    marked(&[(
        "m.hgl",
        r#"module m
struct Part { data: bytes }
const fn put_in(var x: bool) { x = true }
const fn assigned(x: bytes, z: Part) -> bool {
    var y = x
    var part_ = z
    y.is_contiguous = true #! name/binding.immutable TYPE-24
    part_.data.is_contiguous = true #! name/binding.immutable TYPE-24
    put_in(y.is_contiguous) #! name/binding.immutable TYPE-24
    return true
}
const fn length(x: bytes) -> bool => x.length #! name/member.unknown TYPE-24
const fn named(x: bytes) -> bool => getattr_(x, "length") #! name/member.unknown TYPE-24
fn lifted(x: bytes) -> i64 => x.length #! name/member.unknown TYPE-24
"#,
    )]);
}

/// GEN-37 (proposed): a program's candidate for a member of a `bytes`, or of
/// a `T?` or a result of one, rejects where it is declared. A type that its
/// configuration has is none it reads.
#[test]
fn a_member_candidate_for_bytes_rejects_where_it_is_declared() {
    marked(&[(
        "m.hgl",
        r#"module m
impl const fn getattr_(value: bytes, const name: str) -> i64 => 0 #! operator/impl.member GEN-37
impl const fn getattr_(value: result<bytes, error>, const name: str) -> i64 => 0 #! operator/impl.member GEN-37
impl const fn getattr_{by: i64 = 0}(value: bytes, const name: str) -> bool => true #! operator/impl.member GEN-37
impl const fn getattr_{by: bytes = convert<bytes>("")}(value: bool, const name: str) -> i64 => 0
"#,
    )]);
}

/// GEN-7, GEN-19, conditions 3 and 6: of a parameter whose requirement lists
/// `bytes`, alone or beside structs that have the field, each instance reads
/// the member, by `getattr_` as by a dot. A type listed that has no such
/// member leaves the call to the operator's candidates.
#[test]
fn a_generic_that_lists_bytes_reads_its_member_by_name() {
    marked(&[(
        "m.hgl",
        r#"module m
struct Boxed { is_contiguous: bool }
struct Plain { size: i64 }
const fn only_bytes<T>(x: T) -> bool
    requires T in {bytes}
=> getattr_(x, "is_contiguous")
const fn bytes_or_struct<T>(x: T) -> bool
    requires T in {bytes, Boxed}
=> getattr_(x, "is_contiguous")
const fn used(x: bytes, y: Boxed) -> bool =>
    only_bytes(x) && bytes_or_struct(x) && bytes_or_struct(y)
const fn other_type<T>(x: T) -> bool
    requires T in {bytes, Plain}
=> getattr_(x, "is_contiguous") #! operator/operator.no_candidate GEN-5
"#,
    )]);
}
