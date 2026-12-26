// Core's native scalar operators of text (`hgl/native/scalar_operators.hgl`,
// core's scalar contract OPS-1): concatenation and repetition of `str`, and
// concatenation of `bytes`; `contiguous`, which puts a `bytes` into one block; and
// `getitem_`, an element of either (IDX-3).
// Their order and equality are the generic candidates' (scalar.h), and the
// conversions of text and bytes are in conversions.h. Each is named as
// scalar.h says.
#pragma once

#include <hglrt/values.h>

#include <source_location>

namespace hglrt {

/// `add_(lhs: str, rhs: str) -> str`: `lhs` and then `rhs` (OPS-1).
str add__str_str(const str& lhs, const str& rhs);

/// `add_(lhs: bytes, rhs: bytes) -> bytes`: the octets of `lhs` and then those
/// of `rhs`, none checked or changed (OPS-1). It shares their blocks.
bytes add__bytes_bytes(const bytes& lhs, const bytes& rhs);

/// `contiguous(data: bytes) -> bytes` (OPS-16): the octets of `data` in one block, `data` itself where it is one
/// already (TYPE-24).
bytes fn_contiguous(const bytes& data);

/// `mul_(lhs: str, rhs: i64) -> str` (OPS-1): "A `str` and an `i64` give
/// the text repeated that many times, the empty text for a count of zero; a
/// count below zero is an HGL error with code `numeric.out_of_range`." Core's
/// HGL candidate takes the operands the other way round. A count whose text
/// is longer than a string can be is an internal fault of the library, an
/// `std::length_error`, and one whose text no memory holds is an
/// `std::bad_alloc`: neither is an HGL failure (ERR-1).
str mul__str_i64(const str& lhs, i64 rhs, std::source_location where = std::source_location::current());

/// `getitem_(container: str, key: i64) -> str`, `text[key]` (IDX-3, EXPR-7): the
/// character at `key`, a Unicode scalar value, as a `str`. One below zero counts
/// from the end, and one outside the text fails with
/// `value.index_out_of_range`. It walks the text, UTF-8, from the end that `key`
/// counts from.
str getitem__str_i64(const str& container, i64 key,
                     std::source_location where = std::source_location::current());

/// `getitem_(container: bytes, key: i64) -> i64`, `data[key]` (IDX-3, EXPR-7):
/// the octet at `key`, from 0 to 255, wherever a block ends (TYPE-24). `key` is
/// as a `str` has it.
i64 getitem__bytes_i64(const bytes& container, i64 key,
                       std::source_location where = std::source_location::current());

} // namespace hglrt
