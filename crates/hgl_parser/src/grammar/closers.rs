//! GEN-14c: which `>` closes a list of generic arguments, where the names
//! in the list may be generic or not.
//!
//! The parser does not know what a name is. The tokens still tell most of
//! it: an attached `<` in the list can open a list of its own only where a
//! `>` is left for it before the one that closes the list around it. So for
//! each `>` that could close the list, the names that compare are given,
//! and one reading says whether the list is whole. No reading is nested in
//! another for it, so the number of names that compare has no limit.
//!
//! [`Parser::argument_list`] asks here first for a list that a call directly
//! follows, and last for one that needs no call. What finds no answer here,
//! such as a call's `(` that stands apart, it reads by trial.

use std::collections::HashMap;

use crate::input::Input;
use crate::kind::SyntaxKind::*;
use crate::parser::{Context, Parser, is_closer, is_opener};

/// No token.
const NONE: usize = usize::MAX;

/// The most tokens read by probes, for one `>`, in lists that hold more
/// than [`NEAR_LISTS`] `<`, after the first such list. In
/// `[a<b, c<d, ..., y<z<3>(w)]` every name could open a list up to the last
/// `>`. To read each such list whole would take time that grows with the
/// square of the length, and each would be one more overlapping choice for
/// the analyser, which has a bound of its own on them (GEN-14). A name past
/// this is read as the comparison it looks like.
const FAR_TOKENS: usize = 1 << 12;

/// See [`FAR_TOKENS`]: a list with no more than this many `<` in it is
/// always read.
const NEAR_LISTS: usize = 32;

/// What the tokens alone say of angle brackets. Each entry belongs to one
/// token, and speaks of tokens inside the same `(`, `[` or `{` only.
pub(crate) struct Angles {
    /// For an attached `<`, the `>` it has where each attached `<` after it
    /// takes the first one it can; for a `>`, that `<`.
    pair: Vec<usize>,
    /// The next `>` after the token.
    next_closer: Vec<usize>,
    /// The next comma after the token.
    next_comma: Vec<usize>,
    /// The next `<` after the token, attached or not.
    next_less: Vec<usize>,
    /// How many `<` stand before the token, in the whole input.
    rank: Vec<usize>,
}

impl Angles {
    /// Reads the tokens of `input` once in each direction.
    pub(crate) fn new(input: &Input<'_>) -> Angles {
        let count = input.len();
        let mut angles = Angles {
            pair: vec![NONE; count],
            next_closer: vec![NONE; count],
            next_comma: vec![NONE; count],
            next_less: vec![NONE; count],
            rank: vec![0; count],
        };
        // The `<` still open inside the brackets being read, and those
        // inside the brackets around them.
        let mut open: Vec<usize> = Vec::new();
        let mut outer: Vec<Vec<usize>> = Vec::new();
        let mut rank = 0;
        for at in 0..count {
            angles.rank[at] = rank;
            let kind = input.kind(at);
            rank += usize::from(kind == Lt);
            if is_opener(kind) {
                outer.push(std::mem::take(&mut open));
            } else if is_closer(kind) {
                open = outer.pop().unwrap_or_default();
            } else if kind == Lt && input.adjacent(at) {
                open.push(at);
            } else if kind == Gt
                && let Some(less) = open.pop()
            {
                angles.pair[less] = at;
                angles.pair[at] = less;
            }
        }
        // The next `>`, comma and `<` inside the brackets being read, and
        // those inside the brackets around them.
        let mut next = [NONE; 3];
        let mut outer: Vec<[usize; 3]> = Vec::new();
        for at in (0..count).rev() {
            let kind = input.kind(at);
            if is_closer(kind) {
                outer.push(next);
                next = [NONE; 3];
            } else if is_opener(kind) {
                next = outer.pop().unwrap_or([NONE; 3]);
            }
            angles.next_closer[at] = next[0];
            angles.next_comma[at] = next[1];
            angles.next_less[at] = next[2];
            match kind {
                Gt => next[0] = at,
                Comma => next[1] = at,
                Lt => next[2] = at,
                _ => {}
            }
        }
        angles
    }

    /// The entry of `list` for the token `at`.
    fn get(list: &[usize], at: usize) -> usize {
        list.get(at).copied().unwrap_or(NONE)
    }

    /// True when the `<` at `less` has a `>` of its own.
    pub(crate) fn is_paired(&self, less: usize) -> bool {
        Self::get(&self.pair, less) != NONE
    }

    /// True when the `<` at `less`, in a list that closes at `closer`, has
    /// no `>` left before that.
    fn compares(&self, less: usize, closer: usize) -> bool {
        // `NONE` is past every token.
        Self::get(&self.pair, less) >= closer
    }
}

/// What has been found so far of the `>` that could close a list.
#[derive(Default)]
pub(crate) struct Closers {
    /// The one that closes a list. The key is the list's `<`, whether a
    /// call has to follow the list, whether a comma may follow that call,
    /// and the `>` of the list around it.
    found: HashMap<(usize, bool, bool, Option<usize>), Option<usize>>,
    /// For a `>`, the last `<` before a fault that a list closing there has.
    /// The fault is in each such list that begins before that `<`.
    faults: HashMap<usize, usize>,
    /// Whether the name whose `<` would take a `>` can compare instead.
    /// `count<i64>` cannot: `i64` is no expression.
    comparable: HashMap<usize, bool>,
    /// For a `>`, the tokens read so far that count for [`FAR_TOKENS`].
    far: HashMap<usize, usize>,
}

/// What one reading of a list says of the `>` it was read to.
enum Reading {
    /// The list is whole.
    Whole,
    /// It is not, and is not up to any `>` before or at this one.
    FaultUpTo(usize),
    /// It is not, up to any other `>` either.
    Fault,
}

impl Parser<'_> {
    /// The `>` that closes the list at the cursor's `<`. With `called`, a
    /// call directly follows it (LEX-27), and `separates` says that a comma
    /// can follow that call.
    ///
    /// The `>` that is the list's own where every attached `<` opens a list
    /// goes first. After it the first one that leaves the list whole does.
    /// Where no comma can follow the call, one with none after it goes
    /// before the others.
    pub(super) fn list_closer(
        &mut self,
        called: bool,
        separates: bool,
        entry: fn(&mut Self),
    ) -> Option<usize> {
        let open = self.position;
        let around = self.context.closes;
        let key = (open, called, separates, around);
        // A probe may have found none for its bound alone ([`FAR_TOKENS`]).
        if let Some(&found) = self.closers.found.get(&key)
            && (found.is_some() || self.probing > 0)
        {
            return found;
        }
        let own = Angles::get(&self.angles.pair, open);
        let mut found = None;
        if own != NONE
            && (!called || self.call_directly_follows(own))
            && let Reading::Whole = self.read_up_to(open, own, entry)
        {
            found = Some(own);
        }
        let passes: &[bool] = if called && !separates {
            &[true, false]
        } else {
            &[false]
        };
        for &last_only in passes {
            if found.is_some() {
                break;
            }
            found = self.first_closer(own, called, last_only, entry);
        }
        self.closers.found.insert(key, found);
        found
    }

    /// The first `>` but `own` that leaves the list at the cursor whole, with
    /// a call directly after it where one is wanted. With `last_only`,
    /// of those that no comma follows before the next `>`.
    fn first_closer(
        &mut self,
        own: usize,
        called: bool,
        last_only: bool,
        entry: fn(&mut Self),
    ) -> Option<usize> {
        let open = self.position;
        // A list ends before the one around it.
        let limit = self.context.closes.unwrap_or(NONE);
        let mut from = open;
        let mut closer = Angles::get(&self.angles.next_closer, open);
        while closer < limit {
            let next = Angles::get(&self.angles.next_closer, closer);
            let comma = Angles::get(&self.angles.next_comma, closer);
            let skipped = closer <= from
                || closer == own
                || last_only && comma < next
                || called && !self.call_directly_follows(closer);
            if !skipped {
                match self.read_up_to(open, closer, entry) {
                    Reading::Whole => return Some(closer),
                    Reading::FaultUpTo(last) => from = last,
                    Reading::Fault => return None,
                }
            }
            closer = next;
        }
        None
    }

    /// GEN-14, GEN-14c: in `f<x<3>() >(y)`, the call ending just before
    /// the outer closer can instead belong to `f` if `x` compares. Return
    /// the name deciding that reading and the earlier closer.
    pub(super) fn shorter_call(&self, open: usize, outer: usize) -> Option<(usize, usize)> {
        if self.context.no_gt || self.input.kind(outer - 1) != RParen {
            return None;
        }
        let mut inner = Angles::get(&self.angles.next_closer, open);
        while inner < outer {
            let next = Angles::get(&self.angles.next_closer, inner);
            if next == outer {
                let less = Angles::get(&self.angles.pair, inner);
                if less > open
                    && less < inner
                    && self.input.kind(less - 1) == Ident
                    && self.input.kind(inner + 1) == LParen
                    && self.input.adjacent(inner + 1)
                {
                    return Some((self.name_start(less), inner));
                }
                break;
            }
            inner = next;
        }
        None
    }

    /// True when a call directly follows the `>` at `closer`: its `(`, or
    /// its configuration (EXPR-10).
    fn call_directly_follows(&self, closer: usize) -> bool {
        let after = closer + 1 - self.position;
        self.adjacent_at(after) && (self.nth(after) == LParen || self.call_configuration_at(after))
    }

    /// Reads the list at `open` as one that the `>` at `closer` closes, and
    /// takes the reading back.
    fn read_up_to(&mut self, open: usize, closer: usize, entry: fn(&mut Self)) -> Reading {
        // A list that began earlier and read the same tokens found a fault.
        if let Some(&less) = self.closers.faults.get(&closer)
            && open < less
        {
            return self.after_fault(open, less, closer);
        }
        let taken = Angles::get(&self.angles.pair, closer);
        if taken != NONE && taken > open && !self.can_compare(taken, closer) {
            return Reading::FaultUpTo(closer);
        }
        let lists = Angles::get(&self.angles.rank, closer) - self.angles.rank[open];
        if lists > NEAR_LISTS && self.probing > 0 {
            let far = self.closers.far.entry(closer).or_default();
            if *far > 0 && *far + (closer - open) > FAR_TOKENS {
                return Reading::FaultUpTo(closer);
            }
            *far += closer - open;
        }
        // GEN-14: the name before the list is a generic one, if this is a
        // list at all. The same name in it is one too, and does not compare.
        let own = self.name_at(self.name_start(open));
        let mut less = Angles::get(&self.angles.next_less, open);
        while less < closer {
            if self.input.adjacent(less)
                && self.angles.compares(less, closer)
                && self.name_at(self.name_start(less)) == own
            {
                return match Angles::get(&self.angles.pair, less) {
                    NONE => Reading::Fault,
                    pair => Reading::FaultUpTo(pair),
                };
            }
            less = Angles::get(&self.angles.next_less, less);
        }
        let before = self.snapshot();
        let applications = self.applications.len();
        let first_report = self.report_count();
        let errors = self.errors;
        // This reading is whole in itself, whatever lists are in progress.
        let pending = std::mem::take(&mut self.pending_lists);
        self.probing += 1;
        self.last_error_at = None;
        self.position = open;
        let shape = self.arguments_up_to(closer, entry);
        let clean = self.errors == errors;
        let end = self.position;
        let fault = self.report_position(first_report).unwrap_or(end);
        self.probing -= 1;
        self.pending_lists = pending;
        self.rollback(&before);
        self.applications.truncate(applications);
        if clean && shape.closed {
            // A `>` before `closer` ends the list, and would for any later.
            return if end == closer + 1 {
                Reading::Whole
            } else {
                Reading::Fault
            };
        }
        // The last `<` before the fault: the lists that begin at it or
        // after it may read what follows as something else.
        let mut last = open;
        let mut less = Angles::get(&self.angles.next_less, open);
        while less <= fault && less != NONE {
            last = less;
            less = Angles::get(&self.angles.next_less, less);
        }
        let kept = self.closers.faults.entry(closer).or_insert(last);
        *kept = last.max(*kept);
        self.after_fault(open, last, closer)
    }

    /// What a fault after the `<` at `less` says of the list at `open`, read
    /// up to `closer`. Where that `<` compares there and can open a list
    /// further on, the fault may be gone once it does.
    fn after_fault(&self, open: usize, less: usize, closer: usize) -> Reading {
        let pair = Angles::get(&self.angles.pair, less);
        if less != open && pair != NONE && pair >= closer {
            Reading::FaultUpTo(pair)
        } else {
            Reading::Fault
        }
    }

    /// True when what stands before the `<` at `less`, which would take the
    /// `>` at `closer`, can be compared with what follows. This reads one
    /// argument only, so that a long list of applications is not read once
    /// for each.
    fn can_compare(&mut self, less: usize, closer: usize) -> bool {
        if let Some(&known) = self.closers.comparable.get(&closer) {
            return known;
        }
        let known = match self.input.kind(less - 1) {
            Ident => {
                let before = self.snapshot();
                let applications = self.applications.len();
                let errors = self.errors;
                let pending = std::mem::take(&mut self.pending_lists);
                self.probing += 1;
                self.last_error_at = None;
                self.position = self.name_start(less);
                let context = Context {
                    closes: Some(closer),
                    ..Context::ANGLE
                };
                self.nested(context, Self::expression);
                let ends = self.errors == errors && (self.at(Comma) || self.at(Gt));
                self.probing -= 1;
                self.pending_lists = pending;
                self.rollback(&before);
                self.applications.truncate(applications);
                ends
            }
            Int | Float | Str => true,
            kind => is_closer(kind),
        };
        self.closers.comparable.insert(closer, known);
        known
    }

    /// GEN-14c: true when the `<` after the name that starts at `name`
    /// compares because the list around it closes at [`Context::closes`].
    pub(super) fn compares_before_closer(&self, name: usize) -> bool {
        self.context
            .closes
            .is_some_and(|closer| self.angles.compares(self.name_end(name), closer))
    }
}
