//! Core's native functions for text and bytes in the Rust transpiler.

use super::{Native, Policy::Invalid};

/// The declarations with Rust bodies. Text and byte storage, enum and
/// result emission are needed before the transpiler can use these bodies.
#[rustfmt::skip]
pub(super) const WRITTEN: &[Native] = &[
    // COLL-1, TYPE-1: code points for text, octets for bytes.
    Native::new("len", &["str"], "i64", "hgl_value_rules::text::len(&values)"),
    Native::new("len", &["bytes"], "i64", "hgl_value_rules::bytes::len(&values)"),
    // OPS-1: concatenation and repetition.
    Native::new("add_", &["str", "str"], "str", "hgl_value_rules::text::concat(&lhs, &rhs)"),
    Native::new("add_", &["bytes", "bytes"], "bytes", "hgl_value_rules::bytes::concat(&lhs, &rhs)"),
    Native::new("mul_", &["str", "i64"], "str", "hgl_value_rules::text::repeat(&lhs, rhs)").raises(),
    // OPS-2, OPS-3, OPS-12: core derives equality from the comparison outcome.
    Native::new("compare_", &["bytes", "bytes"], "CmpResult", "hgl_value_rules::bytes::compare(&lhs, &rhs)"),
    // OPS-6: scalar text and UTF-8.
    Native::new("convert", &["i64"], "str", "hgl_value_rules::text::str_of_i64(value)"),
    Native::new("convert", &["f64"], "str", "hgl_value_rules::text::str_of_f64(value)"),
    Native::new("convert", &["bool"], "str", "hgl_value_rules::text::str_of_bool(value)"),
    Native::new("convert", &["str"], "bytes", "hgl_value_rules::bytes::encode_utf8(&value)"),
    // OPS-7, OPS-8: .error returns result data, .fail escapes at the call.
    Native::new("convert", &["bytes"], "result<str, error>", "hgl_value_rules::bytes::decode_utf8(&value)")
        .with_policy(Invalid(Some("error"))),
    Native::new("convert", &["bytes"], "str", "hgl_value_rules::bytes::decode_utf8(&value)")
        .with_policy(Invalid(Some("fail"))).raises(),
    // OPS-16, TYPE-24: an owned vector already lies in one block.
    Native::new("contiguous", &["bytes"], "bytes", "hgl_value_rules::bytes::contiguous(data)"),
    // OPS-6 to OPS-8: the two native helpers of core's integer conversions.
    Native::new("int_in_bytes", &["bytes", "ByteOrder", "bool"], "result<i64, error>",
        "hgl_value_rules::bytes::int_in_bytes(&data, order, signed)"),
    Native::new("bytes_of_int", &["i64", "i64", "ByteOrder", "bool"], "result<bytes, error>",
        "hgl_value_rules::bytes::bytes_of_int(value, size, order, signed)"),
];

/// All declarations owned by this family have Rust bodies. Text uses the
/// shared generic `compare_` declaration in the numbers inventory.
#[cfg(test)]
pub(super) const DEFERRED: &[super::Deferred] = &[];

#[cfg(test)]
mod tests {
    use super::{Invalid, WRITTEN};

    /// OPS-7, OPS-8: only `.fail` lets a UTF-8 decoding error escape.
    #[test]
    fn bytes_to_text_keeps_the_two_error_policies_distinct() {
        let outcomes = ["error", "fail"].map(|member| {
            let body = WRITTEN
                .iter()
                .find(|body| {
                    body.name == "convert"
                        && body.parameters == ["bytes"]
                        && body.policy == Invalid(Some(member))
                })
                .unwrap_or_else(|| panic!("missing bytes to text body for .{member}"));
            (body.result, body.fails)
        });
        assert_eq!(outcomes, [("result<str, error>", false), ("str", true)]);
    }
}
