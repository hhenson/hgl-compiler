//! The hash of the engine's own maps, whose keys are numbers (a time, a node), and
//! of the keys of every dictionary, which may be texts and structs too.
//!
//! A cycle looks up a handful of them for each key that changes. The standard
//! hash takes over a hundred instructions for one number, and more where the
//! compiler does not write it out at its place, which changes with every other
//! use of it in the crate. This one takes about ten. Without a seed the standard
//! one keeps nobody from choosing keys that meet, so nothing is lost, and a seed
//! would make two runs of a program differ.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// A map by a number. No order of it may be seen.
pub(crate) type ByNumber<K, V> = HashMap<K, V, BuildHasherDefault<NumberHasher>>;

/// Hashes one number, or a text eight bytes at a time, with the last step of SplitMix64: two multiplications, each
/// after a shift that brings the high bits down. No two numbers have one hash.
/// The map takes the low bits for the place and the high ones to compare.
#[derive(Default)]
pub(crate) struct NumberHasher(u64);

impl Hasher for NumberHasher {
    // The text of a `str` key comes this way: eight bytes a step. The last step
    // has seven at most, and the length of all in the byte that is left, as a
    // hash of 0 stays 0 through a step of NULs.
    fn write(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks::<8>();
        for word in words {
            self.write_u64(u64::from_le_bytes(*word));
        }
        let mut last = [0; 8];
        last[..rest.len()].copy_from_slice(rest);
        last[7] = bytes.len() as u8;
        self.write_u64(u64::from_le_bytes(last));
    }

    // An `i64` comes this way too.
    #[inline]
    fn write_u64(&mut self, number: u64) {
        let mut hash = self.0 ^ number;
        hash = (hash ^ hash >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        hash = (hash ^ hash >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        self.0 = hash ^ hash >> 31;
    }

    #[inline]
    fn write_u32(&mut self, number: u32) {
        self.write_u64(u64::from(number));
    }

    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::hash::BuildHasher;

    use super::*;

    /// Keys as programs have them lie as far apart as random ones, which fill 63
    /// of 100 places, by the bits for the place and by those to compare.
    #[test]
    fn keys_in_a_row_or_in_steps_do_not_meet() {
        const PLACES: i64 = if cfg!(miri) { 1 << 8 } else { 1 << 16 };
        let hasher = BuildHasherDefault::<NumberHasher>::default();
        // Miri takes some of them: it has nothing to find here.
        let powers = (0..46).map(|bits| 1 << bits);
        let steps = powers.chain([10, 1000, 7919, 1_000_000, 86_400_000_000]);
        for step in steps.step_by(if cfg!(miri) { 25 } else { 1 }) {
            for from in [0, -PLACES / 2, 1_700_000_000_000_000] {
                let keys = (0..PLACES).map(|nth| from + nth * step);
                let hashes = keys.map(|key: i64| hasher.hash_one(key));
                let hashes: Vec<u64> = hashes.collect();
                let low: HashSet<u64> = hashes.iter().map(|hash| hash % PLACES as u64).collect();
                let high: HashSet<u64> = hashes.iter().map(|hash| hash >> 57).collect();
                assert!(low.len() as i64 * 100 > PLACES * 55, "{step} from {from}");
                assert!(high.len() > 64, "{step} from {from}");
            }
        }
    }

    /// Texts that differ in their end, in their length alone or in a NUL do not
    /// meet, nor do numbered ones by the bits for the place (TYPE-1).
    #[test]
    fn texts_do_not_meet() {
        let hasher = BuildHasherDefault::<NumberHasher>::default();
        let long = "a text of more than one step";
        let near = (0..=long.len()).map(|end| long[..end].to_owned());
        let nul = (1..10).map(|n| "\0".repeat(n));
        let texts: Vec<String> = near.chain(nul).collect();
        let hashes: HashSet<u64> = texts.iter().map(|text| hasher.hash_one(text)).collect();
        assert_eq!(hashes.len(), texts.len());

        const PLACES: u64 = if cfg!(miri) { 1 << 8 } else { 1 << 16 };
        let named = (0..PLACES).map(|nth| hasher.hash_one(format!("instrument {nth}")));
        let low: HashSet<u64> = named.map(|hash| hash % PLACES).collect();
        assert!(low.len() as u64 * 100 > PLACES * 55, "{}", low.len());
    }
}
