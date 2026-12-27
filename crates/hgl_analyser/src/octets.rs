//! The octets of a constant `bytes` whose value is worked out
//! ([`crate::types::ConstantValue::Octets`]).
//!
//! No literal writes a `bytes`, and constants that each join the one before
//! to itself double, so what is joined is shared and never copied: a value
//! takes the space its source does, whatever its length, and one octet of it
//! is found without the others.

use std::fmt;
use std::sync::Arc;

/// The octets of a `bytes`.
#[derive(Clone)]
// `Arc` shares them: each clone counts one more owner.
pub struct Octets(Arc<Part>);

/// The UTF-8 of a `str`, or two values joined.
struct Part {
    /// How many octets there are, or `u64::MAX` where that is less: more
    /// than an index, an `i64`, can pass.
    length: u64,
    text: Box<str>,
    joined: Option<(Octets, Octets)>,
}

impl Octets {
    /// The octets of `text` in UTF-8.
    pub(crate) fn of(text: &str) -> Octets {
        Octets(Arc::new(Part {
            length: text.len() as u64,
            text: text.into(),
            joined: None,
        }))
    }

    /// `left + right` (OPS-1).
    pub(crate) fn joined(left: Octets, right: Octets) -> Octets {
        Octets(Arc::new(Part {
            length: left.0.length.saturating_add(right.0.length),
            text: "".into(),
            joined: Some((left, right)),
        }))
    }

    /// Whether this and `other` are stored once. Two stored apart may hold the
    /// same octets.
    pub fn shares(&self, other: &Octets) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// The octet at `index`, one below zero counted from the end (EXPR-7).
    /// `None` where there is none.
    pub(crate) fn at(&self, index: i64) -> Option<u8> {
        let from_end = index < 0;
        // How many octets are passed on the way, from that side.
        let mut passed = match u64::try_from(index) {
            Ok(index) => index,
            Err(_) => index.unsigned_abs() - 1,
        };
        let mut part = &*self.0;
        while let Some((left, right)) = &part.joined {
            let (near, far) = if from_end {
                (right, left)
            } else {
                (left, right)
            };
            part = if passed < near.0.length {
                &near.0
            } else {
                passed -= near.0.length;
                &far.0
            };
        }
        let text = part.text.as_bytes();
        let passed = usize::try_from(passed).ok()?;
        if from_end {
            text.iter().nth_back(passed).copied()
        } else {
            text.get(passed).copied()
        }
    }
}

impl Drop for Octets {
    /// Frees a long chain of joined values in a loop: each in the drop of
    /// the one before would take the stack.
    fn drop(&mut self) {
        // `get_mut` gives the part only to its last owner.
        let owned = |octets: &mut Octets| Arc::get_mut(&mut octets.0)?.joined.take();
        let mut waiting: Vec<Octets> = owned(self).into_iter().flat_map(<[_; 2]>::from).collect();
        while let Some(mut octets) = waiting.pop() {
            waiting.extend(owned(&mut octets).into_iter().flat_map(<[_; 2]>::from));
        }
    }
}

impl fmt::Debug for Octets {
    /// How many there are: written out they could be any number.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Octets({})", self.0.length)
    }
}

#[cfg(test)]
mod tests {
    use super::Octets;

    /// EXPR-7: an octet of joined values, from either end, and none outside.
    #[test]
    fn an_octet_is_found_through_what_is_joined() {
        let empty = Octets::of("");
        let ends = Octets::joined(Octets::of("PI"), empty.clone());
        let octets = Octets::joined(ends, Octets::joined(empty, Octets::of("N\u{e9}")));
        let text = "PIN\u{e9}".as_bytes();
        for index in 0..5_i64 {
            let expected = Some(text[index as usize]);
            assert_eq!(octets.at(index), expected, "{index}");
            assert_eq!(octets.at(index - 5), expected, "{index}");
        }
        for outside in [5, -6, i64::MAX, i64::MIN] {
            assert_eq!(octets.at(outside), None, "{outside}");
        }
    }

    /// OPS-1, EXPR-7: a value joined to itself takes no more space for its
    /// length, and one longer than any index is still read from both ends.
    #[test]
    fn a_value_joined_to_itself_is_shared() {
        let mut octets = Octets::of("ab");
        for _ in 0..80 {
            octets = Octets::joined(octets.clone(), octets);
        }
        assert_eq!(octets.at(i64::MAX), Some(b'b'));
        assert_eq!(octets.at(i64::MIN), Some(b'a'));
        assert_eq!(octets.at(-1), Some(b'b'));
    }

    /// A long chain of joined values is freed without the stack.
    #[test]
    fn a_long_chain_is_freed() {
        let mut octets = Octets::of("a");
        for _ in 0..200_000 {
            octets = Octets::joined(octets, Octets::of("b"));
        }
        assert_eq!(octets.at(200_000), Some(b'b'));
        assert_eq!(octets.at(200_001), None);
    }
}
