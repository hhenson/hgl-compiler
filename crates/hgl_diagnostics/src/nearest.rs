//! The name that was probably meant, for a report of an unknown one.
//!
//! [`nearest`] is the one place that judges how alike two names are. Every
//! stage that reports an unknown name can use it: it takes the candidates as
//! they come, and knows nothing of what they name.

use std::cell::Cell;

/// What looking at one candidate costs, however short it is: finding it in
/// its table costs more than comparing its length.
pub const CANDIDATE: usize = 16;

/// How many bytes of a candidate are counted for the cost of one cell: its
/// length in characters is known only once they are all read.
const COUNTED: usize = 16;

/// How much all the searches of one analysis may cost together, in cells of
/// edit-distance tables: about a tenth of a second.
const LIMIT: usize = 1 << 25;

/// What the searches of one analysis may still cost. A program with many
/// unknown names gets suggestions for the first of them, and the rest are
/// reported without.
#[derive(Debug)]
pub struct Allowance(Cell<usize>);

impl Default for Allowance {
    fn default() -> Allowance {
        Allowance(Cell::new(LIMIT))
    }
}

impl Allowance {
    /// True when no more is looked for, so no candidates need be gathered.
    pub fn spent(&self) -> bool {
        self.0.get() == 0
    }

    /// Takes `cost`, or what is left. False where that was too little.
    pub fn take(&self, cost: usize) -> bool {
        let left = self.0.get();
        self.0.set(left.saturating_sub(cost));
        cost <= left
    }
}

/// The one of `candidates` that is nearest to `written`, if one is near.
///
/// The distance is the number of characters to insert, drop or replace, and
/// a swap of two neighbours counts once. A name is near when the distance is
/// at least 1 and at most a third of the longer name's length, so a name of
/// one or two characters has none. Two names at the same distance give none.
///
/// `admits` is asked of a near name only: it can be dearer than a look at the
/// name. A candidate may come twice. `None` once `allowance` is spent.
pub fn nearest<'a>(
    written: &str,
    candidates: impl IntoIterator<Item = &'a str>,
    allowance: &Allowance,
    admits: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    if allowance.spent() {
        return None;
    }
    let length = written.chars().count();
    // The nearest so far, its distance, and whether another is as near.
    let mut best: Option<(&str, usize, bool)> = None;
    for candidate in candidates {
        // Charged before the count, which reads the whole name.
        if !allowance.take(CANDIDATE + candidate.len() / COUNTED) {
            return None;
        }
        let other = candidate.chars().count();
        let limit = length.max(other) / 3;
        if length.abs_diff(other) > limit {
            continue;
        }
        if !allowance.take(length * other) {
            return None;
        }
        let distance = strsim::damerau_levenshtein(written, candidate);
        if distance == 0 || distance > limit {
            continue;
        }
        let tied = match best {
            Some((_, least, _)) if distance > least => continue,
            Some((name, least, _)) if distance == least => {
                if name == candidate {
                    continue;
                }
                true
            }
            _ => false,
        };
        if admits(candidate) {
            best = Some((candidate, distance, tied));
        }
    }
    best.and_then(|(name, _, tied)| (!tied).then_some(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(written: &str, candidates: &[&'static str]) -> Option<&'static str> {
        let candidates = candidates.iter().copied();
        nearest(written, candidates, &Allowance::default(), |_| true)
    }

    #[test]
    fn a_swap_of_two_neighbours_counts_once() {
        assert_eq!(near("bdi", &["bid", "quantity"]), Some("bid"));
        assert_eq!(near("totl", &["total"]), Some("total"));
        assert_eq!(near("quantiyt", &["quantity"]), Some("quantity"));
        // Also where another character then goes between the two.
        assert_eq!(near("abcdca", &["abcdabc"]), Some("abcdabc"));
    }

    #[test]
    fn a_name_is_near_to_a_third_of_the_longer_one() {
        // Two of six characters, then three of six.
        assert_eq!(near("abcdef", &["abcdxy"]), Some("abcdxy"));
        assert_eq!(near("abcdef", &["abcxyz"]), None);
        // One of two is more than a third, and the same name is no other.
        assert_eq!(near("ab", &["ac"]), None);
        assert_eq!(near("total", &["total"]), None);
        // Characters are counted, not bytes.
        assert_eq!(near("\u{e9}t\u{e9}", &["\u{e9}ta"]), Some("\u{e9}ta"));
    }

    #[test]
    fn two_names_as_near_give_none() {
        assert_eq!(near("rate", &["rare", "race"]), None);
        assert_eq!(near("prices", &["pricey", "priced", "price"]), None);
        // A nearer one settles it, before or after the two.
        assert_eq!(
            near("abcdef", &["abcdxy", "abcdzw", "abcdeg"]),
            Some("abcdeg")
        );
        assert_eq!(
            near("abcdef", &["abcdeg", "abcdxy", "abcdzw"]),
            Some("abcdeg")
        );
        // One name twice, as a pair of functions has, is one name.
        assert_eq!(near("totl", &["total", "total"]), Some("total"));
    }

    #[test]
    fn a_name_that_is_not_admitted_is_no_candidate() {
        let allowance = Allowance::default();
        let names = ["rare", "race"];
        let found = nearest("rate", names, &allowance, |name| name != "rare");
        assert_eq!(found, Some("race"));
    }

    #[test]
    fn nothing_is_looked_at_once_the_allowance_is_spent() {
        let allowance = Allowance(Cell::new(CANDIDATE + 20));
        assert_eq!(
            nearest("totl", ["total"], &allowance, |_| true),
            Some("total")
        );
        assert!(allowance.spent());
        let looked = Cell::new(0);
        let names = ["total"]
            .into_iter()
            .inspect(|_| looked.set(looked.get() + 1));
        assert_eq!(nearest("totl", names, &allowance, |_| true), None);
        assert_eq!(looked.get(), 0);
        // One too dear for what is left ends the search.
        let allowance = Allowance(Cell::new(CANDIDATE));
        assert_eq!(nearest("totl", ["total"], &allowance, |_| true), None);
        assert!(allowance.spent());
    }

    #[test]
    fn the_count_of_a_long_name_is_charged() {
        let allowance = Allowance::default();
        let long = "x".repeat(1 << 20);
        let searches = (0..10_000).take_while(|_| {
            nearest("totl", [long.as_str()], &allowance, |_| true);
            !allowance.spent()
        });
        let searches = searches.count();
        assert!((100..1_000).contains(&searches), "{searches}");
    }
}
