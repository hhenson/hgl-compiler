//! Requirement recursion, cached answers and replay decisions.
//! The typing pass supplies resolved requirements and records diagnostics.

use std::{num::NonZeroUsize, rc::Rc};

use super::SourceUse;
use hgl_diagnostics::Location;
use hgl_source::FileId;

use crate::hir;
use crate::program::OperatorRef;
use crate::types::{Argument, Type};

pub(super) type ReplayVerdict = (Vec<Tested>, Option<bool>);

/// What answers a requirement: by candidate admission.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Answered {
    /// Nothing: no one candidate takes the types supplied, or
    /// gives what the arrow states.
    Unmet,
    /// A requirement the enclosing declaration states (GEN-7): its
    /// position among that declaration's requirements.
    Stated(usize),
    /// One that it states of every member of a type pack (GEN-10), of which
    /// the types supplied name one. Each instance gives the answer (GEN-7e).
    StatedOfMember,
    /// The one most-specific candidate that takes the types
    /// supplied (GEN-5).
    Selected {
        /// The position of its module in `Program::modules`.
        module: usize,
        /// Its position in that module's `declarations`.
        declaration: usize,
        /// What each of its generic parameters stands for.
        generics: Vec<Argument>,
        /// The selected types of each heterogeneous pack (GEN-10).
        type_packs: Vec<hir::TypePackArgument>,
        /// The requirement it answers, as it was under test, while its
        /// own are answered; `None` for FMT-5's conversion, which is a
        /// call and not a requirement.
        tested: Option<Box<Tested>>,
        /// OPS-12 comparison evidence follows a cached answer.
        comparison: Option<Rc<crate::selections::Selected>>,
    },
}

/// One option a requirement names, `invalid: .identity` or `abs: f64`.
#[derive(Debug, Clone)]
pub(super) struct RequiredOption {
    /// The option's name.
    pub(super) name: String,
    /// What it is given, where it is written.
    pub(super) node: SourceUse,
    /// The type, or the constant with the declaration's generic arguments
    /// in place.
    pub(super) given: Argument,
    /// The constant's type, as a candidate declares it, or the type itself.
    pub(super) ty: Type,
}

/// GEN-16h: two options are one where their names are, and what they are
/// given is. Where each is written does not matter.
impl PartialEq for RequiredOption {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.given == other.given
    }
}

/// What a requirement asks for beside its types and its result. It is part
/// of what makes two requirements the same one (GEN-16d).
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Asking {
    /// The options named, in the order of their names.
    pub(super) options: Vec<RequiredOption>,
    /// GEN-16b: whether a temporal candidate answers it too.
    pub(super) temporal: bool,
}

/// A requirement under test: its operator, the types it is supplied
/// with, and the output asked of it.
pub(super) type Tested = (OperatorRef, Vec<Type>, Option<Type>, Asking);

/// How many times one operator's requirement may be under test at once.
/// Testing `requires add_(T, T)` tries the candidates of `add_`, one of
/// which may state a requirement of its own, and so on. A test that comes
/// back to a requirement still being tested does not hold
/// (`Solver::under_test`), so candidates that require each other end, and
/// a chain through distinct operators ends with the operators the program
/// declares. Types that differ at each step need not: a list's text
/// requires its element's, at any depth (FMT-5, #711), and `text<T>(T)`
/// requiring `text(list<T>)` never ends. GEN-13 bounds the instances of
/// one declaration: past this many a requirement is not told to hold or
/// not, and a call that is left unjudged for it reports the bound
/// (`generic.instance_limit`). The parser reads no deeper than 100
/// nested levels, so every list written out is within it.
pub(super) const REQUIRING: usize = 128;

/// A candidate whose `requires` this compiler cannot tell at a call that
/// leaves nothing in it open (GEN-3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::values) struct Unjudged {
    /// Its module, and its position in that module's `declarations`.
    pub(in crate::values) candidate: (usize, usize),
    /// Whether that is for a constant this compiler does not work out.
    pub(in crate::values) constant: bool,
}

/// Observations a speculative read can leave behind. Replay roots and repeat
/// records are immutable and shared. Appending a record copies only handles
/// when a checkpoint still shares the list.
#[derive(Clone, Default)]
#[cfg_attr(debug_assertions, derive(Debug, PartialEq))]
struct SolverProgress {
    /// How many times a requirement's test has gone past [`REQUIRING`]
    /// in this reading. A call whose candidates cannot be told for it
    /// reports the bound (GEN-13) and is not left unjudged.
    past_requiring: u32,
    /// How many times a requirement of a type that names a generic
    /// parameter of the body was not told only because no one candidate
    /// takes every type the parameter stands for (GEN-7b).
    open_types: u32,
    /// How many times a requirement was held on the one candidate known to
    /// take every type the body admits, where a narrower one is not told
    /// (GEN-7b).
    provisional: u32,
    /// How many requirements were not told because a declaration of the
    /// operator they name is rejected where it is written (ERR-9).
    misdeclared: u32,
    /// How many times a test of a requirement has come, with a
    /// negation on the way, back to a requirement still being tested
    /// in this reading (GEN-16). Each check that found one is not told,
    /// and its call or requirement reports `requires.cycle`; the count
    /// lets one reading hold several independent checks apart.
    cycles: u32,
    /// How many of `cycles` a replay found (`flip_check`, GEN-10,
    /// GEN-16), which no answer of a condition takes back.
    flips: u32,
    /// The candidate for which the admission underway is not told, where
    /// that is for this compiler and not for what the call leaves open
    /// (GEN-3). Each call and each requirement's test takes it for its
    /// own ([`Solver::replace_unjudged`]), so no later reading reads it.
    unjudged: Option<Unjudged>,
    /// The requirement the whole test of requirements underway began
    /// at, with the nodes each operand is written as, kept to run the
    /// test again both ways where it meets a repeat (GEN-10, GEN-16).
    /// `None` where no test began at a call or a requirement, or where
    /// the repeat came before any requirement was tested, which flips
    /// nothing on the way.
    spec_root: Option<Rc<SpecRoot>>,
    /// Each repeat a whole test has met, with a requirement tested on
    /// the way, kept for `flip_check` (GEN-10, GEN-16).
    flip_records: Rc<Vec<Rc<FlipRecord>>>,
    /// Each repeat a whole test has met and left out, with the
    /// candidate and the requirements that came back to it, kept for
    /// `cycle_note` to name the cycle in the
    /// rejection the test reports (GEN-16).
    left_out: Rc<Vec<Rc<LeftOut>>>,
    /// Which root and repeats, and which left-out records, these are:
    /// a memoised reading compares them, never where they are stored.
    stamps: Stamps,
}

/// A number for each state of the root and repeats and of the left-out
/// records, new at each change and never given again, so two equal
/// numbers are one state, however memory is reused (`super::readings`,
/// #1039). The rollback check compares the records, not these, so it
/// holds them equal.
#[derive(Clone, Copy, Default)]
#[cfg_attr(debug_assertions, derive(Debug))]
struct Stamps {
    root: u64,
    left_out: u64,
}

impl PartialEq for Stamps {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// The next unused stamp (`Stamps`). A thread-local counter
/// (`thread_local!` gives each thread its own) never gives a number twice.
fn next_stamp() -> u64 {
    thread_local! {
        static NEXT: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
    }
    NEXT.with(|next| {
        let stamp = next.get();
        next.set(stamp + 1);
        stamp
    })
}

impl SolverProgress {
    /// Notes a change to the root or the repeats.
    fn root_changed(&mut self) {
        self.stamps.root = next_stamp();
    }

    /// Notes a change to the left-out records.
    fn left_out_changed(&mut self) {
        self.stamps.left_out = next_stamp();
    }
}

/// The cycles found before a `requires` is read ([`Solver::cycle_mark`]).
#[derive(Clone, Copy)]
pub(in crate::values) struct CycleMark {
    cycles: u32,
    flips: u32,
}

/// The saved progress and append positions of a speculative solver read.
pub(in crate::values) struct SolverMark {
    progress: SolverProgress,
    answered_len: Option<usize>,
    replay_len: Option<usize>,
    candidate: Option<(usize, usize)>,
}

/// The requirement tests a reading stands under (`Solver::reading_context`).
pub(in crate::values) struct SolverContext {
    under_test: Vec<Tested>,
    requirements_testing: Vec<Testing>,
    test_root: Option<Location>,
    /// While a whole test is underway: whether it has kept its root, and
    /// the repeats it has met. A reading reads them only to keep the
    /// root once and each repeat once (`remember_root`, `repeat`).
    root: Option<(bool, Vec<Tested>)>,
    /// The repeats left out so far, which a reading reads only to record
    /// each once (`repeat`).
    left_out: Vec<Tested>,
    /// What the reading read of the tests below it, once it has ended.
    observed: Option<Observed>,
}

/// What a reading being kept reads of the requirement tests that stood
/// where it began (#1039). A test it begins and ends itself it reads as
/// any reading of the same syntax would; one that stood before it is
/// read only by key, to look for a repeat (`repeat`, GEN-16), for a
/// requirement under test (`known_answer`) and for how many tests of
/// one operator stand (GEN-13). Where the reading found none of those
/// below it, another reading of it stands under any tests in which
/// those keys are not found either, and in which no operator stands
/// more often. One that found a test below it is read again unless the
/// tests are the same ([`SolverContext`]).
#[derive(Clone, Default)]
#[cfg_attr(debug_assertions, derive(Debug))]
pub(in crate::values) struct Observed {
    /// How many named requirements were being tested where it began.
    testing: usize,
    /// How many requirements were under test where it began.
    under_test: usize,
    /// The answer cache in use where it began, and its length.
    answers: (u64, usize),
    /// The named requirements looked for below it and not found there.
    absent: Vec<Testing>,
    /// The requirements looked for under test below it and not found.
    absent_under_test: Vec<Tested>,
    /// For each operator whose tests were counted, how many stood below it.
    counts: Vec<(OperatorRef, usize)>,
    /// True once it found a test, a requirement or an answer below it.
    found_below: bool,
}

/// The readings being kept, innermost last, with what each has read,
/// and which answer cache is in use. Rollback leaves them alone: what a
/// reading read stays read. The rollback check compares the solver's
/// tests, not these, so it holds them equal.
#[derive(Default)]
#[cfg_attr(debug_assertions, derive(Debug))]
struct Observers {
    stack: Vec<Observed>,
    /// A stamp for the answer cache in use, new where a test installs one.
    answers: u64,
}

impl PartialEq for Observers {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

// The rollback check's copy of the solver (`Solver` is `Clone` there)
// compares no observers, and copying them at every mark would cost as
// much as the readings they observe: the copy has none.
impl Clone for Observers {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// The solver's progress as a reading leaves it: counts, and the
/// stamps of the root, repeats and left-out records (`Solver::footprint`). Two equal
/// footprints taken around one reading say it recorded nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::values) struct SolverFootprint {
    past_requiring: u32,
    cycles: u32,
    root: Option<u64>,
    left_out: u64,
}

/// The current test an admission may attribute a candidate to (GEN-16).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::values) struct AdmissionFrame(NonZeroUsize);

/// O(1) rollback fingerprint for a stack whose entries are pushed, popped,
/// or truncated in LIFO order. Each pushed entry receives a fresh unique
/// stamp, so popping and pushing another entry changes the fingerprint even
/// when the length matches.
#[cfg(debug_assertions)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct StackTrack {
    hash: u64,
    stamps: Vec<u64>,
}

#[cfg(debug_assertions)]
impl StackTrack {
    fn mix(index: usize, stamp: u64) -> u64 {
        let mut x = stamp.wrapping_add(0x517c_c1b7_2722_0a95)
            ^ ((index as u64)
                .wrapping_add(1)
                .wrapping_mul(0x9e37_79b9_7f4a_7c15));
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (x ^ (x >> 31)) | 1
    }

    fn push(&mut self) {
        let index = self.stamps.len();
        let stamp = next_stamp();
        self.stamps.push(stamp);
        self.hash ^= Self::mix(index, stamp);
    }

    fn pop(&mut self) {
        if let Some(stamp) = self.stamps.pop() {
            let index = self.stamps.len();
            self.hash ^= Self::mix(index, stamp);
        }
    }

    fn truncate(&mut self, len: usize) {
        while self.stamps.len() > len {
            self.pop();
        }
    }
}

#[cfg(debug_assertions)]
fn mix_candidate(index: usize, candidate: Option<(usize, usize)>) -> u64 {
    let Some((module, declaration)) = candidate else {
        return 0;
    };
    // Add 1 to each component and force a non-zero bit so `Some((0, 0))` at
    // frame 0 can never hash to 0 and collide with `None`.
    let mut x = ((module as u64).wrapping_add(1).rotate_left(17))
        ^ ((declaration as u64)
            .wrapping_add(1)
            .wrapping_mul(0x9e37_79b9_7f4a_7c15))
        ^ ((index as u64)
            .wrapping_add(1)
            .wrapping_mul(0xbf58_476d_1ce4_e5b9))
        ^ 0x517c_c1b7_2722_0a95;
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (x ^ (x >> 31)) | 1
}

/// O(1) snapshot of [`Solver`] state checked on debug rollback, avoiding
/// deep clones and comparisons of nested types in `under_test` and
/// `requirements_testing`.
#[cfg(debug_assertions)]
#[derive(Debug, PartialEq, Eq)]
pub(in crate::values) struct SolverSnapshot {
    past_requiring: u32,
    open_types: u32,
    provisional: u32,
    misdeclared: u32,
    cycles: u32,
    flips: u32,
    unjudged: Option<Unjudged>,
    spec_root: Option<usize>,
    flip_records: (usize, usize),
    left_out: (usize, usize),
    root_stamp: u64,
    left_out_stamp: u64,
    under_test: (usize, u64),
    admission_answered: Option<(usize, u64)>,
    requirements_testing: (usize, u64, u64),
    test_root: Option<Location>,
    answering: bool,
    speculating: bool,
    flip_verdict_stamp: u64,
    flip_run: Option<(usize, u64)>,
}

/// Tracks the shallowest active frame matched by `repeat` or `known_answer`,
/// the maximum structural type depth of inner requirements, and per-operator
/// additional recursion depths within the current requirement proof (FMT-5,
/// GEN-10, GEN-13, GEN-16).
#[derive(Clone)]
#[cfg_attr(debug_assertions, derive(Debug))]
struct ProofMetrics {
    under_test_hit: usize,
    testing_hit: usize,
    max_inner_depth: Option<usize>,
    /// Extra `under_test` depth used by this proof per operator.
    sub_ops: Vec<((usize, usize), usize)>,
}

impl Default for ProofMetrics {
    fn default() -> Self {
        Self {
            under_test_hit: usize::MAX,
            testing_hit: usize::MAX,
            max_inner_depth: None,
            sub_ops: Vec::new(),
        }
    }
}

impl PartialEq for ProofMetrics {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// Saved proof-metrics scope for one requirement check.
pub(super) struct ProofScope {
    prev: ProofMetrics,
    entry_under_test: usize,
    entry_testing: usize,
    entry_depth: usize,
    operator: OperatorRef,
}

/// Summary of one completed requirement proof for caching.
pub(super) struct ProofSummary {
    pub(super) depended_on_outer: bool,
    pub(super) max_inner_depth: Option<usize>,
    pub(super) sub_ops: Vec<((usize, usize), usize)>,
}

/// Structural nesting depth of `ty`, used as a sound lower bound to rule out
/// equality with shallower sub-requirements (GEN-10, GEN-16). Single-child
/// wrappers peel iteratively so deeply nested lists use O(1) stack space.
pub(super) fn type_depth(mut ty: &Type) -> usize {
    let mut depth = 0usize;
    loop {
        match ty {
            Type::List { element, .. }
            | Type::Set(element)
            | Type::Nullable(element)
            | Type::Endpoint(element)
            | Type::Atomic(element)
            | Type::Delta(element)
            | Type::StripNull(element)
            | Type::RollingWindow { value: element, .. } => {
                depth += 1;
                ty = element;
            }
            Type::Dict { key, value } => {
                return depth + 1 + type_depth(key).max(type_depth(value));
            }
            Type::Result { value, error } => {
                return depth + 1 + type_depth(value).max(type_depth(error));
            }
            Type::Tuple(elements) => {
                return depth + 1 + elements.iter().map(type_depth).max().unwrap_or(0);
            }
            Type::Named { arguments, .. } => {
                return depth
                    + 1
                    + arguments
                        .iter()
                        .filter_map(|arg| match arg {
                            Argument::Type(ty) => Some(type_depth(ty)),
                            Argument::Constant(_) | Argument::NoResult => None,
                        })
                        .max()
                        .unwrap_or(0);
            }
            _ => return depth + 1,
        }
    }
}

/// Maximum structural type depth across a requirement's operands and result.
pub(super) fn requirement_type_depth(operands: &[Type], result: Option<&Type>) -> usize {
    operands
        .iter()
        .chain(result)
        .map(type_depth)
        .max()
        .unwrap_or(0)
}

fn record_op_depth(ops: &mut Vec<((usize, usize), usize)>, op: (usize, usize), depth: usize) {
    match ops.iter_mut().find(|(existing, _)| *existing == op) {
        Some((_, current)) => *current = (*current).max(depth),
        None => ops.push((op, depth)),
    }
}

/// The active requirement tests, their cached answers and the records
/// used to recognize or replay a recursive test (GEN-10, GEN-13, GEN-16).
#[derive(Default)]
#[cfg_attr(debug_assertions, derive(Clone, Debug, PartialEq))]
pub(in crate::values) struct Solver {
    progress: SolverProgress,
    /// The requirements being tested, outermost first: each operator
    /// with the types it is supplied and the output asked of it. A test
    /// that comes back to one of them does not hold: see [`REQUIRING`].
    under_test: Vec<Tested>,
    /// The answers already told of requirements one call's candidates
    /// asked while being admitted: two candidates of one call can state
    /// the same requirement (Core's `collection_text_member` `T` and
    /// `T?` both ask `convert(T) -> str`), and the first answer serves
    /// the second, so a nested list's text is read once per depth
    /// (FMT-5, #711) and not once per candidate. `None` while no
    /// requirement test is underway; each test installs a fresh cache,
    /// so an answer recorded under one chain of tests is never read
    /// under another.
    admission_answered: Option<Vec<(Tested, Answered)>>,
    /// The named operator requirements being tested, the outermost
    /// first (GEN-10).
    requirements_testing: Vec<Testing>,
    /// What the readings being kept have read of the tests that stood
    /// where each began (`super::readings`, #1039).
    observers: Observers,
    /// Structural type depth of each entry in `under_test`.
    under_test_depths: Vec<usize>,
    /// Structural type depth of each entry in `requirements_testing`.
    testing_depths: Vec<usize>,
    /// Active proof metrics for cross-call concrete requirement caching.
    proof_metrics: ProofMetrics,
    /// O(1) rollback fingerprints maintained in debug builds.
    #[cfg(debug_assertions)]
    under_test_track: StackTrack,
    #[cfg(debug_assertions)]
    admission_answered_track: Option<StackTrack>,
    #[cfg(debug_assertions)]
    testing_track: StackTrack,
    #[cfg(debug_assertions)]
    candidate_hash: u64,
    #[cfg(debug_assertions)]
    flip_verdict_stamp: u64,
    #[cfg(debug_assertions)]
    flip_run_track: Option<StackTrack>,
    /// Where the whole test of requirements now underway began: the
    /// call or the requirement that began it (GEN-16). `None` while no
    /// test is underway. A test that comes, with a negation on the way,
    /// back to a requirement still being tested reports `requires.cycle`
    /// there.
    test_root: Option<Location>,
    /// True while a call's requirements are being answered for the
    /// record (`answers`). A cycle met again
    /// there was reported by the test that began the whole test, or
    /// was never met because the condition never came to it, so
    /// answering reports nothing of its own (GEN-16).
    answering: bool,
    /// True while `flip_check` runs the whole test again each
    /// way: the runs record verdicts, force the repeat, and report
    /// nothing of their own.
    speculating: bool,
    /// While speculating, the repeat to force the other way, with the
    /// verdict to force: true for the counted way, false for the
    /// left-out way (GEN-10, GEN-16). The repeat can be met again on
    /// another way of the same test; the whole run reads one way, so
    /// each meeting is forced alike.
    flip_verdict: Option<(Tested, bool)>,
    /// While speculating, each requirement's test's verdict, with the
    /// chain of requirements it stands under, for `flip_check`
    /// to pair the two ways (GEN-10, GEN-16). The chain tells a
    /// requirement met twice in one run from the other: the two ways
    /// can test different requirements, and a test's worth is compared
    /// with its own other way, not with whatever ran at the same
    /// depth.
    flip_run: Option<Vec<ReplayVerdict>>,
}

impl Solver {
    /// Save the requirement observations a tentative read can change.
    pub(in crate::values) fn mark(&self) -> SolverMark {
        SolverMark {
            progress: self.progress.clone(),
            answered_len: self.admission_answered.as_ref().map(Vec::len),
            replay_len: self.flip_run.as_ref().map(Vec::len),
            candidate: self
                .requirements_testing
                .last()
                .and_then(|test| test.candidate),
        }
    }

    /// Restore the requirement observations before the tentative read.
    pub(in crate::values) fn restore(&mut self, mark: &SolverMark) {
        self.progress.clone_from(&mark.progress);
        // The scoped tests restore their outer frames before rollback.
        // Answers and replay verdicts append within those frames.
        if let Some((cache, len)) = self.admission_answered.as_mut().zip(mark.answered_len) {
            cache.truncate(len);
            #[cfg(debug_assertions)]
            if let Some(track) = self.admission_answered_track.as_mut() {
                track.truncate(len);
            }
        }
        if let Some((verdicts, len)) = self.flip_run.as_mut().zip(mark.replay_len) {
            verdicts.truncate(len);
            #[cfg(debug_assertions)]
            if let Some(track) = self.flip_run_track.as_mut() {
                track.truncate(len);
            }
        }
        if let Some(test) = self.requirements_testing.last_mut() {
            #[cfg(debug_assertions)]
            let prev = test.candidate;
            test.candidate = mark.candidate;
            #[cfg(debug_assertions)]
            {
                let index = self.requirements_testing.len() - 1;
                self.candidate_hash ^=
                    mix_candidate(index, prev) ^ mix_candidate(index, mark.candidate);
            }
        }
    }

    /// O(1) snapshot of all non-cache solver fields for debug rollback checks.
    #[cfg(debug_assertions)]
    pub(in crate::values) fn snapshot(&self) -> SolverSnapshot {
        fn rc_slice<T>(records: &Rc<Vec<Rc<T>>>) -> (usize, usize) {
            if records.is_empty() {
                (0, 0)
            } else {
                (Rc::as_ptr(records) as usize, records.len())
            }
        }
        let progress = &self.progress;
        SolverSnapshot {
            past_requiring: progress.past_requiring,
            open_types: progress.open_types,
            provisional: progress.provisional,
            misdeclared: progress.misdeclared,
            cycles: progress.cycles,
            flips: progress.flips,
            unjudged: progress.unjudged,
            spec_root: progress
                .spec_root
                .as_ref()
                .map(|root| Rc::as_ptr(root) as usize),
            flip_records: rc_slice(&progress.flip_records),
            left_out: rc_slice(&progress.left_out),
            root_stamp: progress.stamps.root,
            left_out_stamp: progress.stamps.left_out,
            under_test: (self.under_test.len(), self.under_test_track.hash),
            admission_answered: self.admission_answered.as_ref().map(|cache| {
                (
                    cache.len(),
                    self.admission_answered_track
                        .as_ref()
                        .map_or(0, |track| track.hash),
                )
            }),
            requirements_testing: (
                self.requirements_testing.len(),
                self.testing_track.hash,
                self.candidate_hash,
            ),
            test_root: self.test_root,
            answering: self.answering,
            speculating: self.speculating,
            flip_verdict_stamp: self.flip_verdict_stamp,
            flip_run: self.flip_run.as_ref().map(|run| {
                (
                    run.len(),
                    self.flip_run_track.as_ref().map_or(0, |track| track.hash),
                )
            }),
        }
    }

    /// The requirement tests a reading made now stands under, or `None`
    /// where no reading may be kept: while a test is run again each way
    /// or answered for the record, whose readings record verdicts
    /// (`super::readings`, #1039).
    pub(in crate::values) fn reading_context(&self) -> Option<SolverContext> {
        self.keeps_readings().then(|| SolverContext {
            under_test: self.under_test.clone(),
            // The candidate a frame tests is read only to record where a
            // repeat leaves it out (`LeftOut`): a pure reading records
            // none, and a trial's record is taken back with it.
            requirements_testing: self
                .requirements_testing
                .iter()
                .map(|testing| Testing {
                    candidate: None,
                    ..testing.clone()
                })
                .collect(),
            test_root: self.test_root,
            root: self.live_root(),
            left_out: self.left_out_keys().cloned().collect(),
            observed: None,
        })
    }

    /// Begins observing a reading being kept: see [`Observed`].
    pub(in crate::values) fn observe(&mut self) {
        let answers = (
            self.observers.answers,
            self.admission_answered.as_ref().map_or(0, Vec::len),
        );
        self.observers.stack.push(Observed {
            testing: self.requirements_testing.len(),
            under_test: self.under_test.len(),
            answers,
            ..Observed::default()
        });
    }

    /// Ends the innermost observation, keeping what it read in `context`.
    pub(in crate::values) fn observed(&mut self, context: &mut SolverContext) {
        context.observed = self.observers.stack.pop();
    }

    /// Ends the innermost observation, for a reading that is not kept.
    pub(in crate::values) fn forget_observation(&mut self) {
        self.observers.stack.pop();
    }

    /// True when a reading made in `context` stands under the same
    /// requirement tests as one made now, with the same repeats recorded.
    pub(in crate::values) fn in_context(&self, context: &SolverContext) -> bool {
        if !self.keeps_readings()
            || self.test_root.is_some() != context.test_root.is_some()
            || self.live_root() != context.root
            || !self.left_out_keys().eq(&context.left_out)
            || self.requirements_testing.is_empty() != context.requirements_testing.is_empty()
            || self.under_test.is_empty() != context.under_test.is_empty()
        {
            return false;
        }
        match &context.observed {
            // It read nothing of the tests below it but by key: those
            // keys are not found here either, and no operator stands
            // more often.
            Some(observed) if !observed.found_below => {
                observed.absent.iter().all(|absent| {
                    !self
                        .requirements_testing
                        .iter()
                        .any(|testing| testing.same_requirement(absent))
                }) && observed
                    .absent_under_test
                    .iter()
                    .all(|key| !self.under_test.contains(key))
                    && observed.counts.iter().all(|(operator, count)| {
                        self.under_test
                            .iter()
                            .filter(|(tested, ..)| tested == operator)
                            .count()
                            <= *count
                    })
            }
            _ => {
                self.test_root == context.test_root
                    && self.under_test == context.under_test
                    && self.requirements_testing.len() == context.requirements_testing.len()
                    && self
                        .requirements_testing
                        .iter()
                        .zip(&context.requirements_testing)
                        .all(|(now, then)| {
                            now.same_requirement(then)
                                && now.site == then.site
                                && now.through_fields == then.through_fields
                                && now.negated == then.negated
                        })
            }
        }
    }

    /// Notes, for each reading being kept, a named requirement looked for
    /// among the tests standing: where it was found below the reading,
    /// or not found at all.
    fn note_testing(&mut self, testing: &Testing, found: Option<usize>) {
        for observed in &mut self.observers.stack {
            match found {
                Some(at) if at >= observed.testing => {}
                Some(_) => observed.found_below = true,
                None if observed
                    .absent
                    .iter()
                    .any(|absent| absent.same_requirement(testing)) => {}
                None => observed.absent.push(Testing {
                    candidate: None,
                    ..testing.clone()
                }),
            }
        }
    }

    /// Notes, for each reading being kept, a requirement looked for under
    /// test, and how many tests of its operator stand.
    fn note_under_test(&mut self, key: &Tested) {
        for observed in &mut self.observers.stack {
            let below = &self.under_test[..observed.under_test.min(self.under_test.len())];
            if below.contains(key) {
                observed.found_below = true;
            } else if !observed.absent_under_test.contains(key) {
                observed.absent_under_test.push(key.clone());
            }
            let count = below.iter().filter(|(tested, ..)| *tested == key.0).count();
            match observed
                .counts
                .iter_mut()
                .find(|(operator, _)| *operator == key.0)
            {
                Some((_, known)) => *known = (*known).max(count),
                None => observed.counts.push((key.0, count)),
            }
        }
    }

    /// Notes, for each reading being kept, an answer read from the cache
    /// at `index`: one kept before the reading began is found below it.
    fn note_answer(&mut self, index: usize) {
        let stamp = self.observers.answers;
        for observed in &mut self.observers.stack {
            if observed.answers.0 == stamp && index < observed.answers.1 {
                observed.found_below = true;
            }
        }
    }

    /// What a reading may read of the root and repeats of the whole test
    /// underway: see [`SolverContext`]. Where none is underway they are
    /// read by none: the next test clears them where it begins
    /// (`enter_root`).
    fn live_root(&self) -> Option<(bool, Vec<Tested>)> {
        self.test_root.map(|_| {
            (
                self.progress.spec_root.is_some(),
                self.progress
                    .flip_records
                    .iter()
                    .map(|record| record.key.clone())
                    .collect(),
            )
        })
    }

    fn left_out_keys(&self) -> impl Iterator<Item = &Tested> {
        self.progress.left_out.iter().map(|record| &record.key)
    }

    fn keeps_readings(&self) -> bool {
        !self.answering
            && !self.speculating
            && self.flip_verdict.is_none()
            && self.flip_run.is_none()
    }

    /// What a reading may leave in the solver's progress, compared
    /// before and after it to tell whether it changed any (#1039).
    /// Where no whole test is underway, the root a past test kept and
    /// its repeats are read by none: the next test clears them where it
    /// begins (`enter_root`), so they are left out.
    pub(in crate::values) fn footprint(&self) -> SolverFootprint {
        let progress = &self.progress;
        let live = self.test_root.is_some();
        SolverFootprint {
            past_requiring: progress.past_requiring,
            cycles: progress.cycles,
            root: live.then_some(progress.stamps.root),
            left_out: progress.stamps.left_out,
        }
    }

    /// Number of recursion cycles found so far (GEN-16).
    pub(in crate::values) fn cycles(&self) -> u32 {
        self.progress.cycles
    }

    /// Notes a candidate that keeps the admission underway from being told.
    pub(in crate::values) fn note_unjudged(&mut self, unjudged: Unjudged) {
        self.progress.unjudged = Some(unjudged);
    }

    /// The candidate noted since the last call of this, with `next` in
    /// its place: `None` where an admission begins, and what stood there
    /// where it ends.
    pub(in crate::values) fn replace_unjudged(
        &mut self,
        next: Option<Unjudged>,
    ) -> Option<Unjudged> {
        std::mem::replace(&mut self.progress.unjudged, next)
    }

    /// Number of tests whose recursion passed the configured bound (GEN-13).
    pub(in crate::values) fn past_requiring(&self) -> u32 {
        self.progress.past_requiring
    }

    /// Notes a requirement that no one candidate answers for every type a
    /// parameter of the body stands for (GEN-7b).
    pub(in crate::values) fn note_open_type(&mut self) {
        self.progress.open_types += 1;
    }

    /// Number of requirements [`Solver::note_open_type`] has noted.
    pub(in crate::values) fn open_types(&self) -> u32 {
        self.progress.open_types
    }

    /// Notes a requirement held on the one candidate known to take every
    /// type the body admits (GEN-7b).
    pub(in crate::values) fn note_provisional(&mut self) {
        self.progress.provisional += 1;
    }

    /// Number of requirements [`Solver::note_provisional`] has noted.
    pub(in crate::values) fn provisional(&self) -> u32 {
        self.progress.provisional
    }

    /// Notes a requirement of an operator with a rejected declaration.
    pub(in crate::values) fn note_misdeclared(&mut self) {
        self.progress.misdeclared += 1;
    }

    /// Number of requirements [`Solver::note_misdeclared`] has noted.
    pub(in crate::values) fn misdeclared(&self) -> u32 {
        self.progress.misdeclared
    }

    /// The number of candidate requirements currently under test (GEN-13).
    pub(in crate::values) fn depth(&self) -> usize {
        self.under_test.len()
    }

    /// Whether the solver is replaying a recursive test in its other form.
    pub(in crate::values) fn is_speculating(&self) -> bool {
        self.speculating
    }

    fn admission_frame(&self) -> Option<AdmissionFrame> {
        NonZeroUsize::new(self.requirements_testing.len()).map(AdmissionFrame)
    }

    /// Associates the candidate with the active test owned by its admission (GEN-16).
    pub(in crate::values) fn testing_candidate(
        &mut self,
        frame: Option<AdmissionFrame>,
        candidate: (usize, usize),
    ) {
        if let Some(frame) = frame
            && frame.0.get() == self.requirements_testing.len()
        {
            let index = frame.0.get() - 1;
            #[cfg(debug_assertions)]
            let prev = self.requirements_testing[index].candidate;
            self.requirements_testing[index].candidate = Some(candidate);
            #[cfg(debug_assertions)]
            {
                self.candidate_hash ^=
                    mix_candidate(index, prev) ^ mix_candidate(index, Some(candidate));
            }
        }
    }

    /// Notes a program-level cached requirement hit for any active
    /// memoised-reading observers and propagates its depth metrics to the
    /// enclosing requirement proof.
    pub(super) fn note_cached_hit(
        &mut self,
        hit_depth: usize,
        max_inner_depth: Option<usize>,
        sub_ops: &[((usize, usize), usize)],
    ) {
        for observed in &mut self.observers.stack {
            observed.found_below = true;
        }
        let propagated_depth = max_inner_depth.map_or(hit_depth, |inner| inner.max(hit_depth));
        self.proof_metrics.max_inner_depth = Some(
            self.proof_metrics
                .max_inner_depth
                .map_or(propagated_depth, |cur| cur.max(propagated_depth)),
        );
        for &(op, extra) in sub_ops {
            record_op_depth(&mut self.proof_metrics.sub_ops, op, extra);
        }
    }

    /// Number of recorded flip repeats on the current root.
    pub(super) fn flip_records_len(&self) -> usize {
        self.progress.flip_records.len()
    }

    /// Number of recorded left-out repeats on the current root.
    pub(super) fn left_out_len(&self) -> usize {
        self.progress.left_out.len()
    }

    /// True when a cached concrete proof with `max_inner_depth` and `sub_ops`
    /// can be reused soundly under the current active requirement stacks:
    /// every operator stays within [`REQUIRING`] (GEN-13) and no enclosing
    /// active frame can match any sub-requirement tested inside the proof
    /// (GEN-10, GEN-16).
    pub(super) fn can_reuse_cached(
        &self,
        key: Option<&Tested>,
        max_inner_depth: Option<usize>,
        sub_ops: &[((usize, usize), usize)],
    ) -> bool {
        for &((module, declaration), extra) in sub_ops {
            let op = OperatorRef {
                module,
                declaration,
            };
            let active = self
                .under_test
                .iter()
                .filter(|(tested, ..)| *tested == op)
                .count();
            if active + extra > REQUIRING {
                return false;
            }
        }
        let Some(max_inner) = max_inner_depth else {
            return true;
        };
        let safe_frame = |op: OperatorRef, depth: usize| {
            let id = (op.module, op.declaration);
            depth > max_inner || !sub_ops.iter().any(|(sub, _)| *sub == id)
        };
        if !self
            .under_test
            .iter()
            .zip(&self.under_test_depths)
            .all(|((op, ..), &depth)| safe_frame(*op, depth))
        {
            return false;
        }
        let skip_last = self
            .requirements_testing
            .last()
            .zip(key)
            .is_some_and(|(last, key)| last.matches_key(key));
        let check_len = self
            .requirements_testing
            .len()
            .saturating_sub(usize::from(skip_last));
        self.requirements_testing[..check_len]
            .iter()
            .zip(&self.testing_depths[..check_len])
            .all(|(frame, &depth)| safe_frame(frame.operator, depth))
    }

    /// Starts tracking outer-frame hits and inner recursion depths for one
    /// requirement check.
    pub(super) fn begin_proof_scope(
        &mut self,
        operator: OperatorRef,
        entry_depth: usize,
    ) -> ProofScope {
        let prev = std::mem::take(&mut self.proof_metrics);
        ProofScope {
            prev,
            entry_under_test: self.under_test.len(),
            entry_testing: self.requirements_testing.len(),
            entry_depth,
            operator,
        }
    }

    /// Ends the scope started by [`Solver::begin_proof_scope`], propagating
    /// its hits and depths into the enclosing proof scope.
    pub(super) fn end_proof_scope(&mut self, scope: ProofScope) -> ProofSummary {
        let mut inner = std::mem::replace(&mut self.proof_metrics, scope.prev);
        let op_id = (scope.operator.module, scope.operator.declaration);
        // Include this requirement's own level for `scope.operator`: children
        // already counted themselves, so adding 1 yields the exact per-operator
        // recursion depth of this proof (GEN-13).
        let own_depth = inner
            .sub_ops
            .iter()
            .find(|(op, _)| *op == op_id)
            .map_or(0, |&(_, depth)| depth)
            + 1;
        record_op_depth(&mut inner.sub_ops, op_id, own_depth);

        let depended_on_outer = inner.under_test_hit < scope.entry_under_test
            || inner.testing_hit < scope.entry_testing;

        self.proof_metrics.under_test_hit =
            self.proof_metrics.under_test_hit.min(inner.under_test_hit);
        self.proof_metrics.testing_hit = self.proof_metrics.testing_hit.min(inner.testing_hit);
        let propagated_depth = inner
            .max_inner_depth
            .map_or(scope.entry_depth, |d| d.max(scope.entry_depth));
        self.proof_metrics.max_inner_depth = Some(
            self.proof_metrics
                .max_inner_depth
                .map_or(propagated_depth, |cur| cur.max(propagated_depth)),
        );
        for &(op, depth) in &inner.sub_ops {
            record_op_depth(&mut self.proof_metrics.sub_ops, op, depth);
        }
        ProofSummary {
            depended_on_outer,
            max_inner_depth: inner.max_inner_depth,
            sub_ops: inner.sub_ops,
        }
    }

    /// A standalone check starts with no earlier candidate rejections (GEN-16).
    pub(super) fn clear_idle_rejections(&mut self) {
        if self.requirements_testing.is_empty() && !self.progress.left_out.is_empty() {
            Rc::make_mut(&mut self.progress.left_out).clear();
            self.progress.left_out_changed();
        }
    }

    fn clear_repeats(&mut self) {
        if self.progress.spec_root.is_some() || !self.progress.flip_records.is_empty() {
            self.progress.spec_root = None;
            Rc::make_mut(&mut self.progress.flip_records).clear();
            self.progress.root_changed();
        }
        if !self.progress.left_out.is_empty() {
            Rc::make_mut(&mut self.progress.left_out).clear();
            self.progress.left_out_changed();
        }
    }

    // Replay pairs verdicts by the chain containing this test. The
    // ordinary check has no verdict log (GEN-10, GEN-16).
    pub(super) fn replay_chain(&self, testing: &Testing) -> Option<Vec<Tested>> {
        self.flip_run.is_some().then(|| {
            self.requirements_testing
                .iter()
                .map(Testing::key)
                .chain([testing.key()])
                .collect()
        })
    }
}

/// A named operator requirement being tested (GEN-16), one step of the requirements a test has come through.
#[derive(Clone)]
#[cfg_attr(debug_assertions, derive(Debug, PartialEq))]
pub(super) struct Testing {
    /// The operator it names.
    pub(super) operator: OperatorRef,
    /// The types it is supplied with.
    pub(super) operands: Vec<Type>,
    /// The type its arrow states.
    pub(super) result: Option<Type>,
    /// The options it names, and the candidates that answer it (GEN-16b,
    /// GEN-16h).
    pub(super) asking: Asking,
    /// Where the requirement is written (GEN-16): a cycle reports at
    /// the requirement that began the whole test, not at one tested on
    /// the way.
    pub(super) site: Location,
    /// Whether it is stated in the body of an `each` or an `any` over
    /// `field_types(S)` (GEN-10).
    pub(super) through_fields: bool,
    /// Whether it is stated under a `!`.
    pub(super) negated: bool,
    /// The candidate selected for it, whose `requires` is being tested
    /// (GEN-16): a repeat that comes back to it names this candidate as
    /// the one left out there. `None` until the candidate's condition
    /// is read, and where no candidate is tested for it.
    pub(super) candidate: Option<(usize, usize)>,
}

impl Testing {
    /// GEN-10: "the same requirement of the same types".
    fn same_requirement(&self, other: &Testing) -> bool {
        self.operator == other.operator
            && self.operands == other.operands
            && self.result == other.result
            && self.asking == other.asking
    }

    /// The requirement this step stands for, keyed as
    /// `answered` keys a requirement by (GEN-16).
    pub(super) fn key(&self) -> Tested {
        (
            self.operator,
            self.operands.clone(),
            self.result.clone(),
            self.asking.clone(),
        )
    }

    /// True when this step stands for the same requirement as `key`, without
    /// cloning.
    pub(super) fn matches_key(&self, (operator, operands, result, asking): &Tested) -> bool {
        self.operator == *operator
            && self.operands == *operands
            && self.result == *result
            && self.asking == *asking
    }
}

/// What a repeat gives a requirement's test (`requirement_step`):
/// the requirement holds or does not hold where it is written, without a
/// test, or the test goes on (GEN-10, GEN-16).
pub(super) enum Step {
    /// The repeat holds there: the test came to it through a
    /// `field_types` view with no `!` on the way (GEN-10), or a
    /// speculating run forces the counted way.
    Hold,
    /// The repeat does not hold there: the candidate is left out, so a
    /// candidate does not answer its own requirement (GEN-16), or a
    /// speculating run forces the left-out way.
    Fail,
    /// No repeat: the requirement is tested.
    Test,
}

/// The requirement the whole test began at, kept with the nodes its
/// operands are written as, so `flip_check` can run the test
/// again each way (GEN-10, GEN-16).
#[cfg_attr(debug_assertions, derive(Debug, PartialEq))]
pub(super) struct SpecRoot {
    /// The operator it names.
    pub(super) operator: OperatorRef,
    /// The file the call or the requirement is written in.
    pub(super) file: FileId,
    /// The types it is supplied with, each with the node it is written
    /// as.
    pub(super) operands: Vec<(SourceUse, Type)>,
    /// The type its arrow states.
    pub(super) result: Option<Type>,
    /// The options it names, and the candidates that answer it.
    pub(super) asking: Asking,
    /// Where the call or the requirement is written.
    pub(super) site: Location,
}

/// A repeat a whole test met, kept for `flip_check` (GEN-10,
/// GEN-16): a test that comes back to a candidate whose `requires` it
/// is already testing with the same types, with a requirement tested on
/// the way.
#[cfg_attr(debug_assertions, derive(Debug, PartialEq))]
pub(super) struct FlipRecord {
    /// The repeated requirement.
    pub(super) key: Tested,
    /// Where the repeat is written.
    pub(super) site: Location,
    /// Whether the way to the repeat goes through a `field_types`
    /// view, where the repeat counts (GEN-10); through no view it is
    /// left out (GEN-16).
    pub(super) through_fields: bool,
    /// How deep the test it comes back to stands: the count of
    /// requirements tested from the whole test's beginning to it, its
    /// own included. A requirement tested above it is not on the way
    /// to the repeat, and its flip is no rejection (GEN-10, GEN-16).
    depth: usize,
}

impl FlipRecord {
    /// GEN-10 and GEN-16 pair verdicts by their exact requirement chain.
    /// Only tests at or below the repeat's depth can flip the whole test.
    pub(super) fn flips(&self, left_out: &[ReplayVerdict], counted: &[ReplayVerdict]) -> bool {
        left_out.iter().any(|(chain, verdict)| {
            chain.len() >= self.depth
                && *verdict == Some(true)
                && counted
                    .iter()
                    .any(|(other, verdict)| other == chain && *verdict == Some(false))
        })
    }
}

/// A repeat a whole test met and left out (GEN-16): the candidate being
/// tested for the repeated requirement does not answer its own
/// requirement, so it is left out there. Kept to name the candidate and
/// the requirements that came back to it in the rejection the test
/// reports (`cycle_note`); nothing is reported of its own.
#[cfg_attr(debug_assertions, derive(Debug, PartialEq))]
pub(super) struct LeftOut {
    /// The repeated requirement.
    key: Tested,
    /// The candidate being tested for it, which the repeat leaves out.
    /// `None` where no candidate was tested for it.
    pub(super) candidate: Option<(usize, usize)>,
    /// The requirements from that candidate's own `requires` down to
    /// the repeat, in order, the repeat last.
    pub(super) steps: Vec<Tested>,
}

/// The state an admission put in place while its candidates are read.
pub(super) struct RequirementAdmission {
    /// The active test this admission may associate with a candidate.
    pub(super) frame: Option<AdmissionFrame>,
    tested: bool,
    pushed: bool,
    outer_cache: Option<Vec<(Tested, Answered)>>,
    #[cfg(debug_assertions)]
    outer_cache_track: Option<StackTrack>,
    /// The stamp of the answer cache it replaced (`Observers`).
    outer_answers: u64,
}

/// The scoped modes of the reads replaying a whole test.
pub(super) struct ReplayScope {
    speculating: bool,
    answering: bool,
    #[cfg(debug_assertions)]
    prev_verdict_stamp: u64,
    #[cfg(debug_assertions)]
    prev_flip_run_track: Option<StackTrack>,
}

/// Shared input for the two replays of the repeats of a whole test.
pub(super) struct ReplayPlan {
    /// The call or requirement that started the original test.
    pub(super) root: Rc<SpecRoot>,
    /// The repeats to test in both directions.
    pub(super) records: Rc<Vec<Rc<FlipRecord>>>,
}

impl Solver {
    /// Adds the named requirement a call or another requirement is testing (GEN-16).
    pub(super) fn push_test(&mut self, test: Testing) -> AdmissionFrame {
        let depth = requirement_type_depth(&test.operands, test.result.as_ref());
        #[cfg(debug_assertions)]
        {
            let index = self.requirements_testing.len();
            self.testing_track.push();
            self.candidate_hash ^= mix_candidate(index, test.candidate);
        }
        self.requirements_testing.push(test);
        self.testing_depths.push(depth);
        self.admission_frame().expect("just pushed a test")
    }

    /// Ends the current named-requirement test.
    pub(super) fn pop_test(&mut self) {
        if let Some(popped) = self.requirements_testing.pop() {
            self.testing_depths.pop();
            #[cfg(debug_assertions)]
            {
                let index = self.requirements_testing.len();
                self.candidate_hash ^= mix_candidate(index, popped.candidate);
                self.testing_track.pop();
            }
            let _ = popped;
        }
    }

    /// Whether there is no named-requirement test in progress.
    pub(super) fn no_active_tests(&self) -> bool {
        self.requirements_testing.is_empty()
    }

    /// Starts a call's diagnostic scope and returns the previous root.
    pub(super) fn enter_root(&mut self, at: Location) -> Option<Location> {
        let outer = self.test_root.replace(at);
        if outer.is_none() && !self.speculating {
            self.clear_repeats();
        }
        outer
    }

    /// Starts a standalone requirement test if the caller has no active root.
    pub(super) fn root_if_idle(&mut self, at: Location) -> bool {
        if self.no_active_tests() && self.test_root.is_none() {
            self.enter_root(at);
            true
        } else {
            false
        }
    }

    /// Restores the diagnostic location belonging to the enclosing test.
    pub(super) fn leave_root(&mut self, outer: Option<Location>) {
        self.test_root = outer;
    }

    /// The location where a recursion diagnostic belongs (GEN-16).
    pub(super) fn root(&self) -> Option<Location> {
        self.test_root
    }

    /// Keeps the first complete request in case the whole test needs to replay.
    pub(super) fn remember_root(&mut self, root: impl FnOnce() -> SpecRoot) {
        if self.progress.spec_root.is_none() {
            self.progress.spec_root = Some(Rc::new(root()));
            self.progress.root_changed();
        }
    }

    /// Records a recursive requirement whose verdict changes under replay (GEN-16).
    pub(super) fn count_cycle(&mut self) {
        self.progress.cycles += 1;
        self.progress.flips += 1;
    }

    /// The cycles found before a `requires` is read.
    pub(in crate::values) fn cycle_mark(&self) -> CycleMark {
        CycleMark {
            cycles: self.progress.cycles,
            flips: self.progress.flips,
        }
    }

    /// Takes back the repeats under a negation found since `mark`, by a
    /// `requires` that has an answer without them (GEN-16e). False where
    /// none was found, or where a replay rejected a requirement too.
    pub(super) fn take_back_cycles(&mut self, mark: CycleMark) -> bool {
        let found = self.progress.cycles > mark.cycles && self.progress.flips == mark.flips;
        if found {
            self.progress.cycles = mark.cycles;
        }
        found
    }

    /// Whether the solver is collecting answers for recorded calls.
    pub(super) fn answering(&self) -> bool {
        self.answering
    }

    /// Controls diagnostic suppression while collecting recorded answers.
    pub(super) fn set_answering(&mut self, answering: bool) {
        self.answering = answering;
    }

    /// Remembers a requirement whose candidate's own requirements are being read.
    pub(super) fn push_key(&mut self, key: Tested) {
        let depth = requirement_type_depth(&key.1, key.2.as_ref());
        self.under_test.push(key);
        self.under_test_depths.push(depth);
        #[cfg(debug_assertions)]
        self.under_test_track.push();
    }

    /// Ends the current requirement's candidate check.
    pub(super) fn pop_key(&mut self) {
        if self.under_test.pop().is_some() {
            self.under_test_depths.pop();
            #[cfg(debug_assertions)]
            self.under_test_track.pop();
        }
    }

    /// A named requirement has a fresh answer cache. Only it and a call
    /// that pushed a test can attach a candidate to the active test.
    pub(super) fn begin_admission(
        &mut self,
        key: Option<&Tested>,
        step: Option<Testing>,
    ) -> RequirementAdmission {
        if let Some(key) = key {
            self.push_key(key.clone());
        }
        let tested = key.is_some();
        let pushed = step.map(|step| self.push_test(step)).is_some();
        let outer_cache = tested
            .then(|| self.admission_answered.replace(Vec::new()))
            .flatten();
        #[cfg(debug_assertions)]
        let outer_cache_track = tested
            .then(|| self.admission_answered_track.replace(StackTrack::default()))
            .flatten();
        let outer_answers = self.observers.answers;
        if tested {
            self.observers.answers = next_stamp();
        }
        let frame = self.admission_frame().filter(|_| tested || pushed);
        RequirementAdmission {
            frame,
            tested,
            pushed,
            outer_cache,
            #[cfg(debug_assertions)]
            outer_cache_track,
            outer_answers,
        }
    }

    /// Ends admission and restores the enclosing test and answer cache.
    pub(super) fn end_admission(&mut self, admission: RequirementAdmission) {
        if admission.tested {
            self.admission_answered = admission.outer_cache;
            #[cfg(debug_assertions)]
            {
                self.admission_answered_track = admission.outer_cache_track;
            }
            self.observers.answers = admission.outer_answers;
            self.pop_key();
        }
        if admission.pushed {
            self.pop_test();
        }
    }

    /// Saves an answer for the other candidates of this admission.
    pub(super) fn cache_answer(&mut self, key: Option<Tested>, answer: &Answered) {
        if let (Some(key), Some(cache)) = (key, self.admission_answered.as_mut()) {
            cache.push((key, answer.clone()));
            #[cfg(debug_assertions)]
            if let Some(track) = self.admission_answered_track.as_mut() {
                track.push();
            }
        }
    }

    /// The first rejected repeat, which explains the whole test's rejection.
    pub(super) fn first_left_out(&self) -> Option<&LeftOut> {
        self.progress.left_out.first().map(Rc::as_ref)
    }

    /// Takes the whole test's outstanding repeats for replay outside a replay.
    pub(super) fn take_repeats(&mut self) -> Option<ReplayPlan> {
        if self.speculating {
            return None;
        }
        let root = self.progress.spec_root.clone()?;
        let records = if self.progress.flip_records.is_empty() {
            Rc::clone(&self.progress.flip_records)
        } else {
            self.progress.root_changed();
            std::mem::take(&mut self.progress.flip_records)
        };
        Some(ReplayPlan { root, records })
    }

    /// Begins one replay and supplies the verdict of its forced repeat.
    pub(super) fn begin_replay(&mut self, repeat: Tested, forced: bool) -> ReplayScope {
        let scope = ReplayScope {
            speculating: self.speculating,
            answering: self.answering,
            #[cfg(debug_assertions)]
            prev_verdict_stamp: self.flip_verdict_stamp,
            #[cfg(debug_assertions)]
            prev_flip_run_track: self.flip_run_track.replace(StackTrack::default()),
        };
        self.speculating = true;
        self.answering = false;
        self.flip_verdict = Some((repeat, forced));
        #[cfg(debug_assertions)]
        {
            self.flip_verdict_stamp = next_stamp();
        }
        self.flip_run = Some(Vec::new());
        scope
    }

    /// Returns the replay's verdicts and restores the enclosing modes.
    pub(super) fn end_replay(&mut self, scope: ReplayScope) -> Vec<ReplayVerdict> {
        let verdicts = self.flip_run.take().unwrap_or_default();
        self.flip_verdict = None;
        self.speculating = scope.speculating;
        self.answering = scope.answering;
        #[cfg(debug_assertions)]
        {
            self.flip_verdict_stamp = scope.prev_verdict_stamp;
            self.flip_run_track = scope.prev_flip_run_track;
        }
        verdicts
    }

    /// Decide a return to an active requirement (GEN-10, GEN-16).
    /// A cycle location is evidence for the caller's diagnostic.
    pub(super) fn repeat(&mut self, testing: &Testing) -> Option<(Step, Option<Location>)> {
        let found = self
            .requirements_testing
            .iter()
            .rposition(|earlier| earlier.same_requirement(testing));
        if !self.observers.stack.is_empty() {
            self.note_testing(testing, found);
        }
        let earlier = found?;
        self.proof_metrics.testing_hit = self.proof_metrics.testing_hit.min(earlier);
        // The steps of the cycle: those tested after the test it comes
        // back to, and the repeat itself. GEN-16 reads a `!` that any
        // of them stands under: from the repeated candidate's `requires`
        // to the repeat. A `!` over the test it comes back to itself is
        // not on that way: what that test is worth is settled before
        // the cycle begins.
        let (negated, through_fields) = {
            let cycle_steps = self.requirements_testing[earlier + 1..]
                .iter()
                .chain([testing]);
            (
                cycle_steps.clone().any(|step| step.negated),
                cycle_steps.clone().any(|step| step.through_fields),
            )
        };
        // A speculating run forces each repeat under check the other
        // way: the left-out repeat counts, the counted one is left out
        // (GEN-10, GEN-16). The repeat can be met again on another way
        // of the same test; the whole run reads one way, so each
        // meeting is forced alike.
        let key = testing.key();
        if let Some((forced_key, forced_holds)) = self.flip_verdict.as_ref()
            && *forced_key == key
        {
            let step = if *forced_holds {
                Step::Hold
            } else {
                Step::Fail
            };
            return Some((step, None));
        }
        // GEN-16: with a `!` on the way, the program rejects where the
        // whole test began. The test that began it is not told, so it
        // reports the cycle and no verdict of its own.
        if negated {
            self.progress.cycles += 1;
            // GEN-16: answering re-tests requirements the condition's
            // reading never came to, and reports nothing of its own.
            let report_at = (!self.answering)
                .then(|| self.test_root.unwrap_or(self.requirements_testing[0].site));
            return Some((Step::Test, report_at));
        }
        // GEN-10: through `field_types` with no `!` on the way, it holds
        // there. GEN-16: any other repeat does not hold there: the
        // candidate is left out, and `answered` tells the
        // requirement unmet, or a requirement the declaration states
        // (GEN-7) answers it. Either way, a repeat with a requirement
        // tested on the way may flip that requirement's test, which
        // `flip_check` rejects where it does.
        let step = if through_fields {
            Step::Hold
        } else {
            Step::Test
        };
        // GEN-16: the candidate is left out here, whether or not a
        // requirement was tested on the way. A rejection the test
        // reports names the candidate and the requirements from its
        // `requires` back to it (`cycle_note`); the record is
        // kept like a flip's, and nothing is reported of its own.
        if !self.speculating
            && !self.answering
            && !through_fields
            && !self
                .progress
                .left_out
                .iter()
                .any(|record| record.key == key)
        {
            Rc::make_mut(&mut self.progress.left_out).push(Rc::new(LeftOut {
                key: key.clone(),
                candidate: self.requirements_testing[earlier].candidate,
                steps: self.requirements_testing[earlier + 1..]
                    .iter()
                    .map(Testing::key)
                    .chain([testing.key()])
                    .collect(),
            }));
            self.progress.left_out_changed();
        }
        if !self.speculating
            && !self.answering
            && !self.requirements_testing[earlier + 1..].is_empty()
            && !self
                .progress
                .flip_records
                .iter()
                .any(|record| record.key == key)
        {
            Rc::make_mut(&mut self.progress.flip_records).push(Rc::new(FlipRecord {
                key,
                site: testing.site,
                through_fields,
                depth: earlier + 1,
            }));
            self.progress.root_changed();
        }
        Some((step, None))
    }

    /// The cached verdict, repeated candidate rejection, or recursion limit
    /// for a named requirement. No outcome means to read its candidates.
    /// `reread`: the answer another candidate's test kept is not read.
    pub(super) fn known_answer(&mut self, key: &Tested, reread: bool) -> Option<Option<Answered>> {
        if !self.observers.stack.is_empty() {
            self.note_under_test(key);
        }
        if let Some(earlier) = self.under_test.iter().position(|tested| tested == key) {
            self.proof_metrics.under_test_hit = self.proof_metrics.under_test_hit.min(earlier);
            return Some(Some(Answered::Unmet));
        }
        // GEN-13: types that differ at each step, a list in a list,
        // are not a return. One operator's requirement is under test
        // no more than [`REQUIRING`] times at once; a chain through
        // as many distinct operators as the program declares is not
        // bounded here, and ends.
        let instances = self
            .under_test
            .iter()
            .filter(|(tested, ..)| *tested == key.0)
            .count();
        if instances >= REQUIRING {
            // What the bound gives depends on every test standing.
            for observed in &mut self.observers.stack {
                observed.found_below = true;
            }
            self.progress.past_requiring += 1;
            return Some(None);
        }
        // Two candidates of one call can state the same requirement:
        // the first test answers it, the second reads that answer
        // (see `admission_answered`). One the second states under a
        // negation is not read: its test must descend again, so a
        // repeat it meets on the way is seen with the negation on
        // the way (GEN-16), which the first test, unnegated, could
        // not see. `negated` is the requirement site's, as
        // `requirement_step` reads it: the operands alone
        // cannot say, a zero-operand requirement has none. The caller
        // says so in `reread`, with other reasons to descend again.
        if !reread
            && let Some((index, answer)) = self
                .admission_answered
                .as_ref()
                .and_then(|cache| cache.iter().position(|(tested, _)| *tested == *key))
                .map(|index| {
                    (
                        index,
                        self.admission_answered.as_ref().unwrap()[index].1.clone(),
                    )
                })
        {
            if !self.observers.stack.is_empty() {
                self.note_answer(index);
            }
            return Some(Some(answer));
        }
        None
    }

    /// A speculating run records each requirement test's verdict, with
    /// the chain of requirements it stands under, for
    /// `flip_check` to pair the two ways (GEN-10, GEN-16).
    /// `None` is a test no verdict was told of.
    pub(super) fn record_verdict(&mut self, chain: Option<Vec<Tested>>, verdict: Option<bool>) {
        if let (Some(run), Some(chain)) = (&mut self.flip_run, chain) {
            run.push((chain, verdict));
            #[cfg(debug_assertions)]
            if let Some(track) = self.flip_run_track.as_mut() {
                track.push();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hgl_source::{SourceMap, Span};

    fn site() -> Location {
        let mut sources = SourceMap::new();
        Location::new(sources.add("m.hgl", "a").unwrap(), Span::new(0, 1))
    }

    fn key(declaration: usize) -> Tested {
        (
            OperatorRef {
                module: 0,
                declaration,
            },
            Vec::new(),
            None,
            Asking::default(),
        )
    }

    fn testing(declaration: usize) -> Testing {
        Testing {
            operator: key(declaration).0,
            operands: Vec::new(),
            result: None,
            asking: Asking::default(),
            site: site(),
            through_fields: false,
            negated: false,
            candidate: None,
        }
    }

    // GEN-16: a discarded public check cannot supply an answer to the
    // requirement a candidate states afterward. Earlier answers still stand.
    #[test]
    fn rollback_truncates_answers_in_an_active_admission() {
        let original = vec![(key(0), Answered::Stated(0))];
        let mut solver = Solver {
            admission_answered: Some(original.clone()),
            ..Solver::default()
        };
        let outer = solver.mark();
        solver
            .admission_answered
            .as_mut()
            .unwrap()
            .push((key(1), Answered::Unmet));
        let inner = solver.mark();
        solver
            .admission_answered
            .as_mut()
            .unwrap()
            .push((key(2), Answered::Unmet));
        solver.restore(&inner);
        assert_eq!(solver.admission_answered.as_ref().unwrap().len(), 2);
        solver.restore(&outer);
        assert_eq!(solver.admission_answered, Some(original));
    }

    // GEN-16: a speculative false verdict cannot flip the committed true verdict.
    #[test]
    fn rollback_discards_false_verdicts_from_a_replay_probe() {
        let chain = vec![key(0), key(1)];
        let left_out = [(chain.clone(), Some(true))];
        let record = FlipRecord {
            key: key(1),
            site: site(),
            through_fields: false,
            depth: 2,
        };
        let committed = (vec![key(0)], Some(true));
        let mut solver = Solver {
            flip_run: Some(vec![committed.clone()]),
            ..Solver::default()
        };
        let probe = solver.mark();
        solver.flip_run.as_mut().unwrap().push((chain, Some(false)));
        assert!(record.flips(&left_out, solver.flip_run.as_ref().unwrap()));
        solver.restore(&probe);
        let verdicts = solver.flip_run.unwrap();
        assert_eq!(verdicts, [committed]);
        assert!(!record.flips(&left_out, &verdicts));
    }

    // GEN-16: only an admission's own test may name its candidate in a cycle note.
    #[test]
    fn candidate_attribution_requires_its_own_frame_and_rolls_back() {
        let mut solver = Solver {
            requirements_testing: vec![testing(0)],
            ..Solver::default()
        };
        let outer = solver.admission_frame();
        let first = solver.mark();
        solver.testing_candidate(outer, (0, 1));
        let overwrite = solver.mark();
        solver.testing_candidate(outer, (0, 2));
        solver.testing_candidate(None, (0, 3));
        assert_eq!(solver.requirements_testing[0].candidate, Some((0, 2)));

        solver.requirements_testing.push(testing(4));
        let inner = solver.admission_frame();
        solver.testing_candidate(outer, (0, 5));
        solver.testing_candidate(inner, (0, 6));
        assert_eq!(
            solver.requirements_testing.pop().unwrap().candidate,
            Some((0, 6))
        );
        assert_eq!(solver.requirements_testing[0].candidate, Some((0, 2)));
        solver.restore(&overwrite);
        assert_eq!(solver.requirements_testing[0].candidate, Some((0, 1)));
        solver.restore(&first);
        assert_eq!(solver.requirements_testing[0].candidate, None);
    }

    // GEN-16: only the same chain can reverse the verdict of a test on the way to a repeat.
    #[test]
    fn replay_compares_the_same_chain_from_the_repeats_depth() {
        let record = FlipRecord {
            key: key(1),
            site: site(),
            through_fields: false,
            depth: 2,
        };
        let chain = vec![key(0), key(1)];
        let left_out = [(chain.clone(), Some(true)), (vec![key(0)], Some(true))];
        let unrelated = [
            (vec![key(0), key(2)], Some(false)),
            (vec![key(0)], Some(false)),
        ];
        assert!(!record.flips(&left_out, &unrelated));
        assert!(!record.flips(&left_out, &[(chain.clone(), None)]));
        assert!(record.flips(&left_out, &[(chain, Some(false))]));
    }

    // GEN-13 and GEN-16: a discarded read restores the counters and repeat records
    // without replacing the root and records that the surrounding test owns.
    #[test]
    fn rollback_restores_shared_replay_observations() {
        let site = site();
        let (operator, ..) = key(0);
        let root = Rc::new(SpecRoot {
            operator,
            file: site.file,
            operands: Vec::new(),
            result: None,
            asking: Asking::default(),
            site,
        });
        let flip = Rc::new(FlipRecord {
            key: key(1),
            site,
            through_fields: true,
            depth: 2,
        });
        let rejected = Rc::new(LeftOut {
            key: key(2),
            candidate: Some((0, 2)),
            steps: vec![key(2)],
        });
        let mut solver = Solver {
            progress: SolverProgress {
                past_requiring: 1,
                open_types: 0,
                provisional: 0,
                misdeclared: 0,
                cycles: 2,
                flips: 1,
                unjudged: None,
                spec_root: Some(root.clone()),
                flip_records: Rc::new(vec![flip.clone()]),
                left_out: Rc::new(vec![rejected.clone()]),
                stamps: Stamps::default(),
            },
            ..Solver::default()
        };
        let mark = solver.mark();
        Rc::make_mut(&mut solver.progress.flip_records).push(flip.clone());
        solver.clear_repeats();
        solver.progress.past_requiring += 1;
        solver.progress.cycles += 1;
        solver.restore(&mark);

        assert_eq!(solver.past_requiring(), 1);
        assert_eq!(solver.cycles(), 2);
        assert!(Rc::ptr_eq(
            solver.progress.spec_root.as_ref().unwrap(),
            &root
        ));
        assert!(Rc::ptr_eq(
            &solver.progress.flip_records,
            &mark.progress.flip_records
        ));
        assert!(Rc::ptr_eq(
            &solver.progress.left_out,
            &mark.progress.left_out
        ));
        assert_eq!(solver.progress.flip_records.len(), 1);
        assert_eq!(solver.progress.left_out.len(), 1);
    }

    // GEN-13, GEN-16: the O(1) debug snapshot detects unrestored mutations
    // across stack frames, candidate attributions, cached answers, and progress,
    // and returns to equality once rolled back.
    #[cfg(debug_assertions)]
    #[test]
    fn snapshot_detects_unrestored_mutations() {
        let mut solver = Solver::default();
        let frame = solver.push_test(testing(0));
        let admission = solver.begin_admission(Some(&key(1)), None);
        let before = solver.snapshot();

        // Replacing a frame with a different one changes the fingerprint even
        // when the stack length is restored.
        solver.push_key(key(2));
        assert_ne!(solver.snapshot(), before);
        solver.pop_key();
        assert_eq!(solver.snapshot(), before);

        // Candidate attribution and admission cache roll back cleanly.
        let mark = solver.mark();
        solver.testing_candidate(Some(frame), (0, 7));
        solver.cache_answer(Some(key(3)), &Answered::Unmet);
        assert_ne!(solver.snapshot(), before);
        solver.restore(&mark);
        assert_eq!(solver.snapshot(), before);

        solver.end_admission(admission);
        solver.pop_test();
    }

    // FMT-5, GEN-13, GEN-16: cached concrete proofs are reused only when active
    // operator counts stay within `REQUIRING` and no active enclosing frame can
    // match a shallower sub-requirement tested inside the proof.
    #[test]
    fn cached_reuse_respects_depth_and_requiring_bounds() {
        let mut solver = Solver::default();
        let list_type = |depth: usize| {
            let mut ty = Type::Scalar(crate::Scalar::I64);
            for _ in 0..depth {
                ty = Type::List {
                    element: Box::new(ty),
                    size: None,
                };
            }
            ty
        };
        let mut outer = testing(1);
        outer.operands = vec![list_type(5)];
        solver.push_test(outer);

        let sub_ops = vec![((0, 0), 5), ((0, 1), 4)];
        // Every inner requirement had depth <= 4, strictly below the outer
        // frame's depth (6), so no cycle can reach the outer frame.
        assert!(solver.can_reuse_cached(None, Some(4), &sub_ops));
        // An inner requirement reaching depth 6 could match the outer frame.
        assert!(!solver.can_reuse_cached(None, Some(6), &sub_ops));
        // GEN-13: deny reuse once active + extra exceeds `REQUIRING`.
        for _ in 0..(REQUIRING - 5) {
            solver.push_key(key(0));
        }
        assert!(solver.can_reuse_cached(None, None, &sub_ops));
        solver.push_key(key(0));
        assert!(!solver.can_reuse_cached(None, None, &sub_ops));
    }

    // GEN-13, GEN-16: verify the stamp-based rollback snapshot catches every
    // mutation that deep `Solver::clone() / PartialEq` catches, including
    // attributing candidate `(0, 0)` on frame 0 (which must not collide with
    // `None`), frame swaps of equal length, replay state, and progress records.
    #[cfg(debug_assertions)]
    #[test]
    fn snapshot_matches_deep_equality_across_all_solver_mutations() {
        let mut solver = Solver::default();
        let frame = solver.push_test(testing(0));
        let admission = solver.begin_admission(Some(&key(1)), None);
        let baseline_clone = solver.clone();
        let baseline_snap = solver.snapshot();

        // 1. Attributing candidate (0, 0) on frame 0 must change the snapshot
        // (regression against zero-hash collision with `None`).
        let mark = solver.mark();
        solver.testing_candidate(Some(frame), (0, 0));
        assert_ne!(solver, baseline_clone);
        assert_ne!(solver.snapshot(), baseline_snap);
        solver.testing_candidate(Some(frame), (0, 1));
        assert_ne!(solver.snapshot(), baseline_snap);
        solver.restore(&mark);
        assert_eq!(solver, baseline_clone);
        assert_eq!(solver.snapshot(), baseline_snap);

        // 2. Popping and pushing a different frame of the same length changes
        // the stack stamp even when length is unchanged.
        solver.pop_key();
        solver.push_key(key(9));
        assert_ne!(solver, baseline_clone);
        assert_ne!(solver.snapshot(), baseline_snap);
        solver.pop_key();
        solver.push_key(key(1));
        // Fresh stamp differs from the original push, still strictly catching
        // any non-LIFO replacement of an active frame.
        assert_ne!(solver.snapshot(), baseline_snap);

        // 3. Rebase snapshot, then verify replay verdict, flip_run, root,
        // answering flag, progress counters, and empty `take_repeats`.
        let base2 = solver.snapshot();
        let replay = solver.begin_replay(key(2), true);
        assert_ne!(solver.snapshot(), base2);
        solver.record_verdict(Some(vec![key(2)]), Some(true));
        assert_ne!(solver.snapshot(), base2);
        solver.end_replay(replay);
        assert_eq!(solver.snapshot(), base2);

        let outer_root = solver.enter_root(site());
        assert_ne!(solver.snapshot(), base2);
        solver.leave_root(outer_root);
        assert_eq!(solver.snapshot(), base2);

        solver.set_answering(true);
        assert_ne!(solver.snapshot(), base2);
        solver.set_answering(false);
        assert_eq!(solver.snapshot(), base2);

        let mark = solver.mark();
        solver.remember_root(|| SpecRoot {
            operator: key(0).0,
            file: site().file,
            operands: Vec::new(),
            result: None,
            asking: Asking::default(),
            site: site(),
        });
        assert_ne!(solver.snapshot(), base2);
        // Taking empty repeats does not alter equality when flip_records is empty.
        let before_empty_take = solver.snapshot();
        let _ = solver.take_repeats();
        assert_eq!(solver.snapshot(), before_empty_take);
        solver.note_open_type();
        solver.note_provisional();
        solver.note_misdeclared();
        solver.count_cycle();
        solver.note_unjudged(Unjudged {
            candidate: (0, 2),
            constant: false,
        });
        assert_ne!(solver.snapshot(), base2);
        solver.restore(&mark);
        assert_eq!(solver.snapshot(), base2);

        solver.end_admission(admission);
        solver.pop_test();
    }
}
