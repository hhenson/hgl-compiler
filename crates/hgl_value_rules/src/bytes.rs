//! Operations on byte sequences, shared by the analyser and Rust target.

use std::cmp::Ordering;

use crate::Fault;

/// The order of the octets of an integer (OPS-8).
#[derive(Debug, Clone, Copy)]
pub enum ByteOrder {
    /// Most significant octet first.
    Big,
    /// Least significant octet first.
    Little,
}

/// Details of a failed integer conversion (OPS-7). The error carries a
/// message naming the offending size, count or number.
#[derive(Debug, PartialEq, Eq)]
pub struct IntegerConversionError(String);

impl IntegerConversionError {
    /// The code carried by an invalid conversion (OPS-8).
    pub const fn code(&self) -> &'static str {
        Fault::InvalidConversion.code()
    }

    /// The cause of the failure and the value that caused it (OPS-7).
    pub fn message(&self) -> &str {
        &self.0
    }
}

/// Counts octets (COLL-1, TYPE-1).
pub fn len(value: &[u8]) -> i64 {
    // A Rust slice of octets fits in isize::MAX bytes.
    value.len() as i64
}

/// Joins the octets in order (OPS-1).
pub fn concat(left: &[u8], right: &[u8]) -> Vec<u8> {
    [left, right].concat()
}

/// Orders by unsigned octets (TYPE-1, OPS-2, OPS-3).
/// Core's default equality is the equal outcome (OPS-12).
pub fn compare(left: &[u8], right: &[u8]) -> Ordering {
    left.cmp(right)
}

/// Gives the UTF-8 octets of text (OPS-6).
pub fn encode_utf8(value: &str) -> Vec<u8> {
    value.as_bytes().to_vec()
}

/// Reads well-formed UTF-8 or gives `convert.invalid` (OPS-6 to OPS-8).
/// The caller decides whether the error is result data or escapes.
pub fn decode_utf8(value: &[u8]) -> Result<String, Fault> {
    std::str::from_utf8(value)
        .map(str::to_owned)
        .map_err(|_| Fault::InvalidConversion)
}

/// Gives the octets in one block (OPS-16). An owned vector is already one
/// block, so it is returned with its allocation.
pub fn contiguous(data: Vec<u8>) -> Vec<u8> {
    data
}

/// Reads an integer from one through eight octets (OPS-6 to OPS-8).
pub fn int_in_bytes(
    data: &[u8],
    order: ByteOrder,
    signed: bool,
) -> Result<i64, IntegerConversionError> {
    let size = data.len();
    if !(1..=8).contains(&size) {
        return Err(IntegerConversionError(format!(
            "an `i64` is read from 1 to 8 octets, and these bytes hold {size}"
        )));
    }

    // Pad on the most significant side with the sign bit, or with zero
    // when the octets represent an unsigned number.
    let top = match order {
        ByteOrder::Big => data[0],
        ByteOrder::Little => data[size - 1],
    };
    let pad = if signed && top & 0x80 != 0 { 0xff } else { 0 };
    let mut octets = [pad; 8];
    let value = match order {
        ByteOrder::Big => {
            octets[8 - size..].copy_from_slice(data);
            i64::from_be_bytes(octets)
        }
        ByteOrder::Little => {
            octets[..size].copy_from_slice(data);
            i64::from_le_bytes(octets)
        }
    };
    if !signed && value < 0 {
        // Interpreting the same bits as u64 gives the offending number.
        return Err(IntegerConversionError(format!(
            "the unsigned number {} is outside `i64`",
            value.cast_unsigned()
        )));
    }
    Ok(value)
}

/// Writes an integer in exactly `size` octets, in the requested order
/// (OPS-6 to OPS-8).
pub fn bytes_of_int(
    value: i64,
    size: i64,
    order: ByteOrder,
    signed: bool,
) -> Result<Vec<u8>, IntegerConversionError> {
    if !(1..=8).contains(&size) {
        return Err(IntegerConversionError(format!(
            "`size` is {size}, and a number is written in 1 to 8 octets"
        )));
    }
    if !signed && value < 0 {
        return Err(IntegerConversionError(format!(
            "{value} is below zero, which takes `signed: true`"
        )));
    }
    // A wider integer also holds the exclusive upper bound for size eight.
    let limit = 1_i128 << (size * 8 - i64::from(signed));
    if !(-limit..limit).contains(&i128::from(value)) {
        let sign = if signed { ", signed" } else { "" };
        return Err(IntegerConversionError(format!(
            "{value} does not fit in a `size` of {size}{sign}"
        )));
    }

    let size = size as usize;
    Ok(match order {
        ByteOrder::Big => value.to_be_bytes()[8 - size..].to_vec(),
        ByteOrder::Little => value.to_le_bytes()[..size].to_vec(),
    })
}
