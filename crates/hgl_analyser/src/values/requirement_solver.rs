//! Requirement recursion, cached answers and replay decisions.
//! The typing pass supplies resolved requirements and records diagnostics.

use std::{collections::BTreeMap, num::NonZeroUsize, rc::Rc};

use super::SourceUse;
use hgl_diagnostics::{Diagnostic, Location};
use hgl_source::FileId;

use crate::hir;
use crate::program::OperatorRef;
use crate::types::{Argument, Type};

/// GEN-16f: siblings can ask the same question with different exclusions.
pub(super) type ReplayStep = (Tested, Option<(usize, usize)>);
/// Log position before the test and the path that led to it.
pub(super) type ReplayPath = (usize, Vec<ReplayStep>);

/// The end of the chain of a requirement that has no answer (GEN-15b): the
/// step that asks it, with the candidate asking, and the requirement itself.
/// One step alone is the requirement the whole test began at.
pub(super) type UntoldPath = Vec<ReplayStep>;

/// GEN-16f: children are shared across visits to the same remaining
/// candidates. Each incoming edge retains its own candidate chain.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ReplayVerdict {
    chain: Vec<ReplayStep>,
    verdict: Option<bool>,
    children: Rc<[ReplayVerdict]>,
}

#[derive(Clone)]
#[cfg_attr(debug_assertions, derive(Debug))]
struct RepeatAnswer {
    answer: Answered,
    children: Vec<ReplayVerdict>,
}

/// A sibling may need the same independent answer, including the
/// candidate left unjudged when a growing chain reached GEN-13.
#[derive(Clone, Debug, PartialEq)]
enum AdmissionAnswer {
    Told(Answered),
    Limit(Option<Unjudged>),
}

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
        /// GEN-2d, GEN-6g: omitted candidate and operator generic slots.
        defaulted: Vec<usize>,
        operator_defaulted: Box<[usize]>,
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
    /// GEN-16h: contextual constant readings for candidate admission.
    pub(super) readings: Option<std::sync::Arc<crate::program_tables::OptionReadings>>,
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

impl RequiredOption {
    /// GEN-16h: equal values alone cannot justify reusing admission.
    /// A dependent slot will also reread the original expression.
    fn same_readings(&self, other: &Self) -> bool {
        if let (Some(left), Some(right)) = (&self.readings, &other.readings)
            && left.scope.is_some()
            && right.scope.is_some()
        {
            // EXPR-5: the trial in an open slot can overflow as an
            // integer. Its value is unavailable until inference. A
            // repeated expression in the same scope will reread alike.
            return self.node == other.node && left.scope == right.scope;
        }
        self.given == other.given && self.readings == other.readings
    }
}

/// What a requirement asks for beside its types and its result. It is part
/// of what makes two requirements the same one (GEN-16d).
#[derive(Debug, Clone, Default)]
pub(super) struct Asking {
    /// The options named, in the order of their names.
    pub(super) options: Vec<RequiredOption>,
    /// GEN-16b: whether a temporal candidate answers it too.
    pub(super) temporal: bool,
    /// FN-17b–c: a callback requires its exact result, including no result.
    pub(super) callback: bool,
    /// GEN-16g: the modifier stated before each type, empty where there is
    /// none. It asks something of the candidate that the types select and
    /// takes no part in selecting it, so a repeat (GEN-16d) and a kept
    /// answer are the same whatever it is, and comparing two of these does
    /// not look at it: [`Asking::covers`] does.
    pub(super) marks: Vec<Option<Mark>>,
}

/// A modifier before a type of a requirement (GEN-16g).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mark {
    /// `var`: the candidate takes a place there (FN-15).
    Var,
    /// `const`: the candidate takes a constant there (FN-5).
    Const,
}

impl Mark {
    /// Whether `parameter` is marked so.
    pub(super) fn marks(self, parameter: &crate::types::Parameter) -> bool {
        match self {
            Mark::Var => parameter.var,
            Mark::Const => parameter.constant,
        }
    }
}

/// GEN-16d.2: two constants with the same first reading may reach
/// different candidates. Compare every viable context for a repeat.
impl PartialEq for Asking {
    fn eq(&self, other: &Self) -> bool {
        self.temporal == other.temporal && self.same_inputs(other)
    }
}

impl Asking {
    /// GEN-16g: whether what states this states each modifier that `other`
    /// asks for. One it states beside them asks for more.
    pub(super) fn covers(&self, other: &Asking) -> bool {
        other
            .marks
            .iter()
            .enumerate()
            .all(|(at, mark)| mark.is_none() || self.marks.get(at) == Some(mark))
    }

    /// GEN-16g: whether the candidate `signature` of the operator `public`
    /// marks each parameter as this asks. The types are given in the order
    /// of the operator's ordinary parameters (GEN-16, FN-18); what goes
    /// into a pack has no mark to answer with.
    pub(super) fn marked_by(
        &self,
        public: &crate::Signature,
        signature: &crate::Signature,
    ) -> bool {
        let slots: Vec<Option<usize>> = public
            .parameters
            .iter()
            .zip(public.candidate_parameters(signature))
            .filter(|(parameter, _)| !parameter.configuration)
            .map(|(_, slot)| slot)
            .collect();
        self.marks.iter().enumerate().all(|(at, mark)| {
            mark.is_none_or(|mark| {
                slots
                    .get(at)
                    .copied()
                    .flatten()
                    .is_some_and(|slot| mark.marks(&signature.parameters[slot]))
            })
        })
    }

    fn same_inputs(&self, other: &Self) -> bool {
        self.callback == other.callback
            && self.options.len() == other.options.len()
            && self
                .options
                .iter()
                .zip(&other.options)
                .all(|(a, b)| a.name == b.name && a.same_readings(b))
    }
}

/// A requirement under test: its operator, the types it is supplied
/// with, and the output asked of it.
pub(super) type Tested = (OperatorRef, Vec<Type>, Option<Type>, Asking);

/// How many requirement instances of one operator may be active at once.
/// Consecutive exclusions of the same instance share one charge (GEN-16d).
/// Testing `requires add_(T, T)` tries the candidates of `add_`, one of
/// which may state a requirement of its own, and so on. A test that comes
/// back to the same requirement leaves out candidates already under
/// test (GEN-16d), so candidates that require each other end, and
/// a chain through distinct operators ends with the operators the program
/// declares. Types that differ at each step need not: a list's text
/// requires its element's, at any depth (FMT-5, #711), and `text<T>(T)`
/// requiring `text(list<T>)` never ends. GEN-13 bounds the instances of
/// one declaration: past this many a requirement is not told to hold or
/// not, and a call that is left unjudged for it reports the bound
/// (`generic.instance_limit`). The parser reads no deeper than 100
/// nested levels, so every list written out is within it.
pub(super) const REQUIRING: usize = 128;

/// Which value leaves a condition untold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Unvalued {
    /// A `bool` option the call gives no value here: one given at run
    /// time, or a generic parameter of the caller.
    Option,
    /// A constant this compiler does not work out.
    Constant,
    /// ERR-9: a required option failed for the supplied generic arguments.
    FailedOption,
}

/// A candidate whose `requires` this compiler cannot tell at a call that
/// leaves nothing in it open (GEN-3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::values) struct Unjudged {
    /// Its module, and its position in that module's `declarations`.
    pub(in crate::values) candidate: (usize, usize),
    /// The value that prevented judgment, including an evaluated failure.
    pub(in crate::values) unvalued: Option<Unvalued>,
    /// The lookup reached in a public requirement (GEN-17b.5).
    pub(in crate::values) member_report: Option<Rc<Diagnostic>>,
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
    /// Negated repeats, direct ties and replay flips in this reading
    /// (GEN-16e–f). The count keeps independent checks apart.
    cycles: u32,
    /// How many of `cycles` a replay of an order test found (GEN-47),
    /// which no answer of a condition takes back.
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
    held: Option<Location>,
}

/// A repeat met, and the ways to the tests it comes back to ([`FlipRecord`]).
type MetRepeat = (Tested, Rc<Vec<Way>>);

/// The requirement tests a reading stands under (`Solver::reading_context`).
pub(in crate::values) struct SolverContext {
    under_test: Vec<Tested>,
    requirements_testing: Vec<Testing>,
    test_root: Option<Location>,
    /// While a whole test is underway: whether it has kept its root, and
    /// the repeats it has met, each with the tests it comes back to. A
    /// reading reads them only to keep the root once and each of those
    /// once (`remember_root`, `repeat`).
    root: Option<(bool, Vec<MetRepeat>)>,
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
    /// True once it met a repeat that `flip_check` reads, whose record
    /// names the tests below the reading ([`FlipRecord`]).
    repeated: bool,
}

/// GEN-16d: sibling candidates can share answers independent of the
/// parent candidate. For consecutive positive repeats, permutations of
/// the same exclusions leave the same choices. Keep those answers only
/// for the lifetime of the test at the start of that run.
#[derive(Default)]
#[cfg_attr(debug_assertions, derive(Debug))]
struct RepeatReads {
    depends_on_outer: bool,
    replay_start: usize,
    /// GEN-16f: an untold answer caused by a cycle, reusable only
    /// while the same whole test still reports that cycle.
    cycles: BTreeMap<Vec<(usize, usize)>, Option<Unjudged>>,
    #[cfg(test)]
    admissions: usize,
    answers: BTreeMap<Vec<(usize, usize)>, RepeatAnswer>,
}

/// The readings being kept, innermost last, with what each has read,
/// and which answer cache is in use. Rollback leaves them alone: what a
/// reading read stays read. The rollback check compares the solver's
/// tests, not these, so it holds them equal.
#[derive(Default)]
#[cfg_attr(debug_assertions, derive(Debug))]
struct Observers {
    stack: Vec<Observed>,
    repeats: Vec<RepeatReads>,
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
        // A witness trial inherits the active tests but starts with
        // empty caches of its own.
        Self {
            repeats: self
                .repeats
                .iter()
                .map(|_| RepeatReads::default())
                .collect(),
            ..Self::default()
        }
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
    held: Option<Location>,
    test_root: Option<Location>,
    answering: bool,
    speculating: bool,
    flip_verdict_stamp: u64,
    flip_run: Option<(usize, u64)>,
}

/// The answers that [`Solver::set_answers_aside`] keeps.
pub(super) struct AnswersAside {
    cache: Option<Vec<(Tested, AdmissionAnswer)>>,
    #[cfg(debug_assertions)]
    track: Option<StackTrack>,
    stamp: u64,
}

/// The active requirement tests, their cached answers and the records
/// used to recognize or replay a recursive test (GEN-10, GEN-13, GEN-16).
#[derive(Clone, Default)]
#[cfg_attr(debug_assertions, derive(Debug, PartialEq))]
pub(in crate::values) struct Solver {
    progress: SolverProgress,
    /// The requirements being tested, outermost first: each operator
    /// with the types it is supplied and the output asked of it. A test
    /// may revisit one with fewer candidates (GEN-16d).
    under_test: Vec<Tested>,
    /// The answers and GEN-13 limits of requirements one call's candidates
    /// asked while being admitted: two candidates of one call can state
    /// the same requirement (Core's `collection_text_member` `T` and
    /// `T?` both ask `convert(T) -> str`), and the first answer serves
    /// the second, so a nested list's text is read once per depth
    /// (FMT-5, #711) and not once per candidate. `None` while no
    /// requirement test is underway. Only consecutive repeats share
    /// this cache, and only for children independent of the exclusions.
    admission_answered: Option<Vec<(Tested, AdmissionAnswer)>>,
    /// The named operator requirements being tested, the outermost
    /// first (GEN-10).
    requirements_testing: Vec<Testing>,
    /// What the readings being kept have read of the tests that stood
    /// where each began (`super::readings`, #1039).
    observers: Observers,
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
    /// each meeting is forced alike. `None` while speculating is the run
    /// that reads every repeat as an ordinary test does, to find whether
    /// the answer needs a requirement in `withheld`.
    flip_verdict: Option<(Tested, bool)>,
    /// While speculating, the requirements found to have no answer, each
    /// left untold where the run comes to it (GEN-15b).
    withheld: Rc<Vec<UntoldPath>>,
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
            held: self.requirements_testing.last().and_then(|test| test.held),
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
            test.held = mark.held;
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
            unjudged: progress.unjudged.clone(),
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
            held: self.requirements_testing.last().and_then(|test| test.held),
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
            // GEN-16d: a repeat reads the active candidates even
            // when another reading has already recorded the cycle.
            requirements_testing: self.requirements_testing.clone(),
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
            // A repeat it met is to be recorded again where it comes back
            // to its test by another way.
            Some(observed) if !observed.found_below => {
                (!observed.repeated
                    || self
                        .requirements_testing
                        .iter()
                        .map(Testing::key)
                        .eq(context.requirements_testing.iter().map(Testing::key)))
                    && observed.absent.iter().all(|absent| {
                        !self
                            .requirements_testing
                            .iter()
                            .any(|testing| testing.same_inputs(absent))
                    })
                    && observed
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
                                && now.candidate == then.candidate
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
                    .any(|absent| absent.same_inputs(testing)) => {}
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
    fn live_root(&self) -> Option<(bool, Vec<MetRepeat>)> {
        self.test_root.map(|_| {
            (
                self.progress.spec_root.is_some(),
                self.progress
                    .flip_records
                    .iter()
                    .map(|record| (record.key.clone(), Rc::clone(&record.returns)))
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

    /// GEN-13d: substitution can hit the type-size bound before the
    /// chain reaches the maximum number of nested requirements.
    pub(super) fn note_requirement_limit(&mut self) {
        self.progress.past_requiring += 1;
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

    /// GEN-47: where an order test started in the named-requirement stack.
    pub(super) fn order_test_mark(&self) -> usize {
        self.requirements_testing.len()
    }

    /// GEN-47.2: identify a requirement verdict along the order replay path.
    pub(super) fn order_requirement_path(&self, test: &Testing) -> Vec<(Location, Tested)> {
        self.requirements_testing
            .iter()
            .chain(std::iter::once(test))
            .map(|step| (step.site, step.key()))
            .collect()
    }

    /// Named requirements entered after an order test began (GEN-47).
    pub(super) fn requirements_since(&self, mark: usize) -> impl Iterator<Item = &Testing> {
        self.requirements_testing.iter().skip(mark)
    }

    /// GEN-16e and GEN-47: whether the path back to the order test crossed a negation.
    pub(super) fn negated_since_order_test(&self, mark: usize) -> bool {
        self.requirements_testing
            .iter()
            .skip(mark)
            .any(|test| test.negated)
    }

    fn admission_frame(&self) -> Option<AdmissionFrame> {
        NonZeroUsize::new(self.requirements_testing.len()).map(AdmissionFrame)
    }

    /// GEN-16d: the selected call must answer its own requirements
    /// under the same test that admitted it.
    pub(super) fn candidate_test(
        &self,
        frame: Option<AdmissionFrame>,
        candidate: (usize, usize),
    ) -> Option<Box<Testing>> {
        let test = self.requirements_testing.last()?;
        (frame == self.admission_frame() && test.candidate == Some(candidate))
            .then(|| Box::new(test.clone()))
    }

    /// GEN-16f: keep guard inputs only for a candidate whose repeat held.
    pub(super) fn held_by(&self, owner: (usize, usize)) -> bool {
        self.requirements_testing
            .last()
            .is_some_and(|test| test.candidate == Some(owner) && test.held.is_some())
    }

    /// GEN-16f: remember a successful direct repeat until the guard
    /// settles. Only a tie including that reading can reverse it.
    pub(super) fn note_held_repeat(&mut self) {
        if self.answering || self.speculating {
            return;
        }
        if let [.., parent, current] = self.requirements_testing.as_mut_slice()
            && parent.candidate.is_some()
            && parent.same_requirement(current)
        {
            parent.held = Some(current.site);
        }
    }

    /// GEN-16d: a nested argument call or structural equality starts
    /// its own selection. Keep the GEN-13 depth and diagnostic scope.
    pub(super) fn swap_tests(&mut self, other: &mut Self) {
        use std::mem::swap;
        swap(
            &mut self.requirements_testing,
            &mut other.requirements_testing,
        );
        swap(&mut self.observers.repeats, &mut other.observers.repeats);
        swap(&mut self.observers.answers, &mut other.observers.answers);
        swap(&mut self.admission_answered, &mut other.admission_answered);
        #[cfg(debug_assertions)]
        {
            swap(&mut self.testing_track, &mut other.testing_track);
            swap(&mut self.candidate_hash, &mut other.candidate_hash);
            swap(
                &mut self.admission_answered_track,
                &mut other.admission_answered_track,
            );
        }
    }

    /// GEN-16d, GEN-16f: only an active candidate is left out. In
    /// the counted replay it competes without testing its guard again.
    pub(in crate::values) fn repeated_candidate(
        &self,
        frame: Option<AdmissionFrame>,
        candidate: (usize, usize),
        testing_order: impl FnOnce(usize) -> bool,
    ) -> Option<bool> {
        let (current, outer) = self.requirements_testing.split_last()?;
        if frame? != self.admission_frame()? {
            return None;
        }
        let earlier = outer
            .iter()
            .rposition(|test| test.candidate == Some(candidate) && test.same_inputs(current))?;
        // GEN-47: this candidate already passed its guard. Let the
        // repeated order test decide whether the comparison counts.
        if testing_order(earlier + 1) && outer[earlier].same_requirement(current) {
            return Some(true);
        }
        // GEN-10g: a field path can return from a test or graph call
        // through a value-only lookup. These are distinct requirements.
        // Let the narrower lookup check the fields until repeat() sees
        // the same requirement, instead of losing the struct candidate.
        if !outer[earlier].same_requirement(current)
            && self.requirements_testing[earlier + 1..]
                .iter()
                .any(|step| step.through_fields)
        {
            return None;
        }
        Some(
            self.flip_verdict
                .as_ref()
                .is_some_and(|(key, counted)| *counted && *key == current.key()),
        )
    }

    /// Keep the selected candidate active while constructing its nested
    /// GEN-7e evidence. Admission may have tried another candidate last.
    /// Return whether the caller must pop a new GEN-13 instance.
    pub(super) fn push_selected(&mut self, key: Tested, candidate: (usize, usize)) -> bool {
        self.testing_candidate(self.admission_frame(), candidate);
        if self.repeats_instance(&key) {
            return false;
        }
        self.push_key(key);
        true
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
            self.requirements_testing[index].held = None;
            #[cfg(debug_assertions)]
            {
                self.candidate_hash ^=
                    mix_candidate(index, prev) ^ mix_candidate(index, Some(candidate));
            }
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
    pub(super) fn replay_chain(&self, testing: &Testing) -> Option<ReplayPath> {
        let start = self.flip_run.as_ref()?.len();
        let chain = self
            .requirements_testing
            .iter()
            .chain([testing])
            .map(|step| (step.key(), step.candidate))
            .collect();
        Some((start, chain))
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
    /// A direct repeat which held with this candidate left out (GEN-16f).
    pub(super) held: Option<Location>,
}

impl Testing {
    /// GEN-10: "the same requirement of the same types".
    pub(super) fn same_requirement(&self, other: &Testing) -> bool {
        self.asking.temporal == other.asking.temporal && self.same_inputs(other)
    }

    /// GEN-16b, GEN-16d: a graph and a value lookup can both reach
    /// the same value candidate. Once it fits, its guard has the same
    /// inputs even if the two lookups admit different candidate kinds.
    fn same_inputs(&self, other: &Testing) -> bool {
        self.operator == other.operator
            && self.operands == other.operands
            && self.result == other.result
            && self.asking.same_inputs(&other.asking)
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
}

/// What a repeat gives a requirement's test (`requirement_step`):
/// the requirement holds or does not hold where it is written, without a
/// test, or the test goes on (GEN-10, GEN-16).
pub(super) enum Step {
    /// A field repeat has the GEN-10g verdict or its replay value.
    /// A negated repeat has no verdict (GEN-16e).
    Done(Option<bool>),
    /// Test the requirement, leaving active candidates out (GEN-16d).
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
#[derive(Clone)]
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
    /// Each test it comes back to, as the requirements tested from the
    /// whole test's beginning to it, its own included. Only that test and
    /// those below it are on the way to the repeat: the flip of one above
    /// it, or on another branch, is no rejection (GEN-10, GEN-16). One
    /// whole test can meet the repeat on several branches, as in
    /// `q(T) && b(T)` where `q` asks `b(T)` too.
    returns: Rc<Vec<Way>>,
}

/// The requirements that lead from the whole test's beginning to one of
/// them, outermost first. The candidates asking them are left out: two
/// candidates of one test that ask the same requirement can share its
/// answer, and the second then meets no repeat of its own.
type Way = Vec<Tested>;

/// Whether the test at the end of `way` is the one at the end of `start`
/// or stands below it. Every way begins at the whole test, which a call
/// and its replay can key apart, so there the operator tells enough.
fn leads_through(way: &[&Tested], start: &[Tested]) -> bool {
    way.len() >= start.len()
        && way
            .iter()
            .zip(start)
            .enumerate()
            .all(|(at, (step, known))| {
                if at == 0 {
                    step.0 == known.0
                } else {
                    *step == known
                }
            })
}

impl FlipRecord {
    /// A repeat of `key` at `site`, which comes back to the test at the
    /// end of `way`.
    fn new(key: Tested, site: Location, through_fields: bool, way: Way) -> Self {
        Self {
            key,
            site,
            through_fields,
            returns: Rc::new(vec![way]),
        }
    }

    /// Whether a test reached by `way` is on the way to this repeat.
    fn covers(&self, way: &[&Tested]) -> bool {
        self.returns.iter().any(|start| leads_through(way, start))
    }

    /// Adds this repeat to `records`, or gives the one there the ways it
    /// does not cover. The place it was first met at stays the one
    /// reported. False where that changes nothing.
    pub(super) fn record_in(&self, records: &mut Rc<Vec<Rc<Self>>>) -> bool {
        let known = records.iter().position(|known| known.key == self.key);
        let Some(known) = known else {
            Rc::make_mut(records).push(Rc::new(self.clone()));
            return true;
        };
        let missing: Vec<Way> = self
            .returns
            .iter()
            .filter(|way| !records[known].covers(&way.iter().collect::<Vec<_>>()))
            .cloned()
            .collect();
        if missing.is_empty() {
            return false;
        }
        // `make_mut` copies what a checkpoint still shares.
        let record = Rc::make_mut(&mut Rc::make_mut(records)[known]);
        Rc::make_mut(&mut record.returns).extend(missing);
        true
    }

    /// The requirements that hold with the repeat left out and do not
    /// hold with it counted, so have no answer (GEN-10g, GEN-16f).
    /// Verdicts are paired by their exact requirement chain, and only
    /// tests on the way to a meeting of the repeat count. Where the whole
    /// test itself flips, its path alone is given.
    pub(super) fn flipped(
        &self,
        left_out: &[ReplayVerdict],
        counted: &[ReplayVerdict],
    ) -> Vec<UntoldPath> {
        // Compare each pair of shared subtrees once. The matching
        // parent has already established the prefix. Its candidate
        // (the edge leading to the child) still has to match.
        // Each visit to a shared subtree comes by the same requirements,
        // as its visitors differ only in the order of their candidates.
        let mut pending = vec![(left_out, counted, 0, Vec::new())];
        let mut seen = std::collections::BTreeSet::new();
        let mut flipped = Vec::new();
        while let Some((left, right, prefix, above)) = pending.pop() {
            if !seen.insert((left.as_ptr(), right.as_ptr(), prefix)) {
                continue;
            }
            for a in left {
                for b in right {
                    let path = a.chain.get(prefix..);
                    if path != b.chain.get(prefix..) {
                        continue;
                    }
                    let path = path.unwrap_or_default();
                    let way: Vec<&Tested> = above
                        .iter()
                        .copied()
                        .chain(path.iter().map(|(key, _)| key))
                        .collect();
                    if a.verdict == Some(true) && b.verdict == Some(false) && self.covers(&way) {
                        if a.chain.len() == 1 {
                            return vec![path.to_vec()];
                        }
                        flipped.push(path.to_vec());
                    }
                    if !a.children.is_empty() && !b.children.is_empty() {
                        let next = a.chain.len().saturating_sub(1);
                        // The child's path begins with its parent's step.
                        let above = way[..next.min(way.len())].to_vec();
                        pending.push((&a.children, &b.children, next, above));
                    }
                }
            }
        }
        flipped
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
    pushed_key: bool,
    pushed: bool,
    fresh: bool,
    outer_cache: Option<Vec<(Tested, AdmissionAnswer)>>,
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
        #[cfg(debug_assertions)]
        {
            let index = self.requirements_testing.len();
            self.testing_track.push();
            self.candidate_hash ^= mix_candidate(index, test.candidate);
        }
        self.observers.repeats.push(RepeatReads {
            replay_start: self.flip_run.as_ref().map_or(0, Vec::len),
            ..RepeatReads::default()
        });
        self.requirements_testing.push(test);
        self.admission_frame().expect("just pushed a test")
    }

    /// Ends the current named-requirement test.
    pub(super) fn pop_test(&mut self) {
        if let Some(popped) = self.requirements_testing.pop() {
            self.observers.repeats.pop();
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

    /// Records a repeat with no answer. An enclosing condition that does
    /// not need it takes it back (GEN-15b), unless it is `committed`, as
    /// the replay of an order test is (GEN-47).
    pub(super) fn count_cycle(&mut self, committed: bool) {
        self.progress.cycles += 1;
        self.progress.flips += u32::from(committed);
    }

    /// GEN-15b: whether this run leaves the requirement `testing` untold,
    /// which counts as a cycle, as a repeat under a `!` does.
    pub(super) fn withholds(&mut self, testing: &Testing) -> bool {
        let standing = &self.requirements_testing;
        let withheld = self.withheld.iter().any(|path| {
            let Some(((key, _), asking)) = path.split_last() else {
                return false;
            };
            let Some(start) = standing.len().checked_sub(asking.len()) else {
                return false;
            };
            *key == testing.key()
                && standing[start..]
                    .iter()
                    .zip(asking)
                    .all(|(test, (key, candidate))| {
                        test.candidate == *candidate && test.key() == *key
                    })
        });
        if withheld {
            self.count_cycle(false);
        }
        withheld
    }

    /// The cycles found before a `requires` is read.
    pub(in crate::values) fn cycle_mark(&self) -> CycleMark {
        CycleMark {
            cycles: self.progress.cycles,
            flips: self.progress.flips,
        }
    }

    /// Takes back the repeats with no answer found since `mark` by a
    /// `requires` that has an answer without them (GEN-15b). False where
    /// none was found, or where the replay of an order test rejected too.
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
        self.under_test.push(key);
        #[cfg(debug_assertions)]
        self.under_test_track.push();
    }

    /// Ends the current requirement's candidate check.
    pub(super) fn pop_key(&mut self) {
        if self.under_test.pop().is_some() {
            #[cfg(debug_assertions)]
            self.under_test_track.pop();
        }
    }

    /// GEN-13c–d, GEN-16d: excluding another candidate of this very
    /// instance leaves the same budget for independent child questions.
    /// A call can start a repeat without having pushed a requirement key.
    fn repeats_instance(&self, key: &Tested) -> bool {
        self.under_test.last() == Some(key)
            && matches!(
                self.requirements_testing.as_slice(),
                [.., parent, current] if parent.same_requirement(current)
            )
    }

    /// A consecutive repeat can reuse answers to independent questions
    /// about a smaller type (FMT-5). The repeat itself uses only the
    /// answers keyed by exclusions (GEN-16d).
    pub(super) fn begin_admission(
        &mut self,
        key: Option<&Tested>,
        step: Option<Testing>,
    ) -> RequirementAdmission {
        let new_key = key.filter(|key| !self.repeats_instance(key));
        let fresh = new_key.is_some() || (key.is_some() && self.admission_answered.is_none());
        // Count actual admissions, after the cache lookup, on the
        // uninterrupted self-repeat paths of admission and replay (#2422).
        #[cfg(test)]
        if !self.answering
            && let Some((current, outer)) = self.requirements_testing.split_last()
            && let Some(parent) = outer.last()
            && parent.same_requirement(current)
        {
            let first = outer
                .iter()
                .rposition(|step| !step.same_requirement(current))
                .map_or(0, |index| index + 1);
            let root = &mut self.observers.repeats[first];
            root.admissions += 1;
            let work = if self.speculating {
                &tests::REPLAY_WORK
            } else {
                &tests::ADMISSION_WORK
            };
            work.set(work.get().max(root.admissions));
        }
        if let Some(key) = new_key {
            self.push_key(key.clone());
        }
        let pushed = step.map(|step| self.push_test(step)).is_some();
        let outer_cache = fresh
            .then(|| self.admission_answered.replace(Vec::new()))
            .flatten();
        #[cfg(debug_assertions)]
        let outer_cache_track = fresh
            .then(|| self.admission_answered_track.replace(StackTrack::default()))
            .flatten();
        let outer_answers = self.observers.answers;
        if fresh {
            self.observers.answers = next_stamp();
        }
        let frame = self.admission_frame().filter(|_| key.is_some() || pushed);
        RequirementAdmission {
            frame,
            pushed_key: new_key.is_some(),
            pushed,
            fresh,
            outer_cache,
            #[cfg(debug_assertions)]
            outer_cache_track,
            outer_answers,
        }
    }

    /// GEN-7b: keeps the answers given so far from a reading that is made
    /// under other facts, and its answers from those after it.
    pub(super) fn set_answers_aside(&mut self) -> AnswersAside {
        let aside = AnswersAside {
            cache: self.admission_answered.take(),
            #[cfg(debug_assertions)]
            track: self.admission_answered_track.take(),
            stamp: self.observers.answers,
        };
        self.observers.answers = next_stamp();
        aside
    }

    /// Takes up again what [`Self::set_answers_aside`] kept.
    pub(super) fn put_answers_back(&mut self, aside: AnswersAside) {
        self.admission_answered = aside.cache;
        #[cfg(debug_assertions)]
        {
            self.admission_answered_track = aside.track;
        }
        self.observers.answers = aside.stamp;
    }

    /// Whether the requirement under test repeats one that is being tested,
    /// whose answers are kept by the candidates left out (GEN-16d).
    pub(super) fn in_repeat(&self) -> bool {
        self.repeat_set().is_some()
    }

    /// Ends admission and restores the enclosing test and answer cache.
    pub(super) fn end_admission(&mut self, admission: RequirementAdmission) {
        if admission.fresh {
            self.admission_answered = admission.outer_cache;
            #[cfg(debug_assertions)]
            {
                self.admission_answered_track = admission.outer_cache_track;
            }
            self.observers.answers = admission.outer_answers;
        }
        if admission.pushed_key {
            self.pop_key();
        }
        if admission.pushed {
            self.pop_test();
        }
    }

    /// A different intervening requirement can change the cycle and its
    /// replay. Only share permutations within one positive run (GEN-16d).
    fn repeat_set(&self) -> Option<(usize, Vec<(usize, usize)>)> {
        let (current, outer) = self.requirements_testing.split_last()?;
        if current.negated || current.through_fields {
            return None;
        }
        let mut excluded = Vec::new();
        for test in outer.iter().rev() {
            if !test.same_requirement(current) {
                break;
            }
            excluded.push(test.candidate?);
            if test.negated || test.through_fields {
                break;
            }
        }
        if excluded.is_empty() {
            return None;
        }
        excluded.sort_unstable();
        Some((outer.len() - excluded.len(), excluded))
    }

    fn depends_on_outer(&self) -> bool {
        let Some((current, outer)) = self.requirements_testing.split_last() else {
            return false;
        };
        outer.iter().any(|test| test.same_inputs(current))
            || self
                .observers
                .repeats
                .last()
                .is_some_and(|reads| reads.depends_on_outer)
    }

    /// GEN-16f: a tie can leave the next larger set untold as well.
    /// Keep both outcomes when the cycle was the only change. The
    /// diagnostic itself belongs to the root, never to this cache.
    pub(super) fn cache_cycle(&mut self, mut before: SolverFootprint, why: Option<Unjudged>) {
        if self.speculating || self.answering || self.cycles() <= before.cycles {
            return;
        }
        before.cycles = self.cycles();
        if before == self.footprint()
            && let Some((root, excluded)) = self.repeat_set()
        {
            self.observers.repeats[root].cycles.insert(excluded, why);
        }
    }

    /// Reuse a cycle only if its report survived condition rollback.
    pub(super) fn reuse_cycle(&mut self, reported: impl FnOnce(Location) -> bool) -> bool {
        if self.cycles() == 0 || self.answering || self.speculating {
            return false;
        }
        if let Some((root, excluded)) = self.repeat_set()
            && let Some(why) = self.observers.repeats[root].cycles.get(&excluded)
            && self.root().is_some_and(reported)
        {
            if let Some(why) = why.clone() {
                self.note_unjudged(why);
            }
            self.count_cycle(false);
            return true;
        }
        false
    }

    /// GEN-16d: a direct exclusion recorded inside an independent child
    /// remains recorded for the whole admission. Rollback truncates the
    /// sibling cache along with those records. The separate permutation
    /// cache survives rollback, so it still needs an unchanged footprint.
    pub(super) fn cache_independent(
        &mut self,
        before: SolverFootprint,
        key: Tested,
        answer: Option<&Answered>,
        why: Option<Unjudged>,
    ) {
        let after = self.footprint();
        if self.admission_answered.is_none()
            || self.speculating
            || before.root != after.root
            || before.cycles != after.cycles
            || self.depends_on_outer()
        {
            return;
        }
        let kept = match answer {
            Some(answer) if before.past_requiring == after.past_requiring => {
                AdmissionAnswer::Told(answer.clone())
            }
            None if before.past_requiring < after.past_requiring => AdmissionAnswer::Limit(why),
            _ => return,
        };
        self.save_sibling(key, kept);
    }

    /// Saves an answer for the other candidates of this admission.
    pub(super) fn cache_answer(&mut self, key: Option<Tested>, answer: &Answered) {
        let Some(key) = key else {
            return;
        };
        if let Some((root, excluded)) = self.repeat_set() {
            let mut children = Vec::new();
            if let Some(run) = &self.flip_run {
                let start = self.observers.repeats.last().unwrap().replay_start;
                children.extend_from_slice(&run[start..]);
            }
            let kept = RepeatAnswer {
                answer: answer.clone(),
                children,
            };
            self.observers.repeats[root].answers.insert(excluded, kept);
            return;
        }
        if self.admission_answered.is_none() || self.depends_on_outer() {
            return;
        }
        self.save_sibling(key, AdmissionAnswer::Told(answer.clone()));
    }

    fn save_sibling(&mut self, key: Tested, answer: AdmissionAnswer) {
        if let Some(cache) = self.admission_answered.as_mut() {
            cache.push((key, answer));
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

    /// The repeats met since the whole test's were taken: those of a run
    /// that forces none, which can read past a requirement it withholds.
    pub(super) fn met_repeats(&self) -> Rc<Vec<Rc<FlipRecord>>> {
        Rc::clone(&self.progress.flip_records)
    }

    /// Begins one replay with the verdict of its forced repeat, if it
    /// forces one, and the requirements it leaves untold.
    pub(super) fn begin_replay(
        &mut self,
        forced: Option<(Tested, bool)>,
        withheld: Rc<Vec<UntoldPath>>,
    ) -> ReplayScope {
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
        self.flip_verdict = forced;
        self.withheld = withheld;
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
        self.withheld = Rc::default();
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
        let first = self
            .requirements_testing
            .iter()
            .position(|test| test.same_inputs(testing));
        if !self.observers.stack.is_empty() {
            self.note_testing(testing, first);
        }
        if let Some(first) = first {
            for reads in self.observers.repeats.iter_mut().skip(first + 1) {
                reads.depends_on_outer = true;
            }
        }
        let earlier = found?;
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
            && through_fields
        {
            return Some((Step::Done(Some(*forced_holds)), None));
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
            return Some((Step::Done(None), report_at));
        }
        // GEN-10: through `field_types` with no `!` on the way, it holds
        // there. GEN-16d: otherwise test the remaining candidates.
        // Either way, a repeat with a requirement
        // tested on the way may flip that requirement's test, which
        // `flip_check` rejects where it does.
        let step = if through_fields {
            Step::Done(Some(true))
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
        // GEN-15b: a run that forces no repeat can come to one that the
        // whole test never read, and keeps it for `flip_check` too.
        if (!self.speculating || self.flip_verdict.is_none())
            && !self.answering
            && !self.requirements_testing[earlier + 1..].is_empty()
        {
            for observed in &mut self.observers.stack {
                observed.repeated = true;
            }
            let way = self.requirements_testing[..=earlier]
                .iter()
                .map(Testing::key)
                .collect();
            let met = FlipRecord::new(key, testing.site, through_fields, way);
            if met.record_in(&mut self.progress.flip_records) {
                self.progress.root_changed();
            }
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
        // A recursive public contract can recur before admission
        // reaches any candidate's guard. There is no smaller set to try.
        if let Some((current, outer)) = self.requirements_testing.split_last()
            && outer
                .iter()
                .any(|test| test.candidate.is_none() && test.same_requirement(current))
            && self.under_test.contains(key)
        {
            return Some(Some(Answered::Unmet));
        }
        // GEN-16d: solve the smaller candidate set even when this
        // operator and these types are already on the stack.
        if !reread
            && let Some((root, excluded)) = self.repeat_set()
            && let Some(answer) = self.observers.repeats[root].answers.get(&excluded)
        {
            if let Some(run) = &mut self.flip_run {
                run.extend_from_slice(&answer.children);
                #[cfg(debug_assertions)]
                if let Some(track) = self.flip_run_track.as_mut() {
                    for _ in &answer.children {
                        track.push();
                    }
                }
            }
            return Some(Some(answer.answer.clone()));
        }
        // GEN-13: types that differ at each step, a list in a list,
        // are not a return. One operator has at most [`REQUIRING`]
        // active requirement instances at once; a chain through
        // as many distinct operators as the program declares is not
        // bounded here, and ends.
        let instances = self
            .under_test
            .iter()
            .filter(|(tested, ..)| *tested == key.0)
            .count();
        if instances >= REQUIRING && !self.repeats_instance(key) {
            // What the bound gives depends on every test standing.
            for observed in &mut self.observers.stack {
                observed.found_below = true;
            }
            self.note_requirement_limit();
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
            && !self.depends_on_outer()
            && let Some((index, answer)) = self
                .admission_answered
                .as_ref()
                .and_then(|cache| cache.iter().position(|(tested, _)| tested == key))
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
            return Some(match answer {
                AdmissionAnswer::Told(answer) => Some(answer),
                AdmissionAnswer::Limit(why) => {
                    // Each caller compares the charge with its own entry
                    // count. One charge suffices even for a branching chain.
                    self.note_requirement_limit();
                    if let Some(why) = why {
                        self.note_unjudged(why);
                    }
                    None
                }
            });
        }
        None
    }

    /// A speculating run records each requirement test's verdict, with
    /// the chain of requirements it stands under, for
    /// `flip_check` to pair the two ways (GEN-10, GEN-16).
    /// `None` is a test no verdict was told of.
    pub(super) fn record_verdict(&mut self, path: Option<ReplayPath>, verdict: Option<bool>) {
        if let (Some(run), Some((start, chain))) = (&mut self.flip_run, path) {
            let children = run.split_off(start).into();
            run.push(ReplayVerdict {
                chain,
                verdict,
                children,
            });
            #[cfg(debug_assertions)]
            if let Some(track) = self.flip_run_track.as_mut() {
                track.truncate(start);
                track.push();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hgl_source::{SourceMap, Span};

    thread_local! {
        /// Most repeated admissions in one ordinary positive run.
        pub(super) static ADMISSION_WORK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        /// Most repeated admissions in one uninterrupted replay path group.
        pub(super) static REPLAY_WORK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    // GEN-16d–f: q schedules replay. Four direct guards have 15
    // nonempty exclusion sets, but 64 ordered paths without reuse.
    #[test]
    fn replay_admits_each_remaining_set_once() {
        let source = concat!(
            "operator p<A, B, C, D>(a: A, b: B, c: C, d: D) -> i64\n",
            "operator q<T>(x: T) -> i64\n",
            "impl const fn q<T>(x: T) -> i64 requires p(T, T, T, T) -> i64 => 0\n",
            "impl const fn p<B, C, D>(a: i64, b: B, c: C, d: D) -> i64\n",
            "    requires p(i64, B, C, D) -> i64 => 1\n",
            "impl const fn p<A, C, D>(a: A, b: i64, c: C, d: D) -> i64\n",
            "    requires p(A, i64, C, D) -> i64 => 2\n",
            "impl const fn p<A, B, D>(a: A, b: B, c: i64, d: D) -> i64\n",
            "    requires p(A, B, i64, D) -> i64 => 3\n",
            "impl const fn p<A, B, C>(a: A, b: B, c: C, d: i64) -> i64\n",
            "    requires p(A, B, C, i64) -> i64 => 4\n",
            "impl const fn p<A, B, C, D>(a: A, b: B, c: C, d: D) -> i64\n",
            "    requires q(A) -> i64 => 5\n",
            "const fn probe() -> i64 => p(1, 2, 3, 4)\n",
        );
        let reset = || REPLAY_WORK.set(0);
        let measure = || REPLAY_WORK.get();
        let (diagnostics, work) = crate::tests::analyse_with_core(source, reset, measure);
        assert_eq!(work, 15, "{diagnostics:?}");

        // With an unconditional fallback, the last two guards tie.
        // Ordinary admission must share that cycle and the larger
        // sets it leaves untold, just as it shares a definite answer.
        let tied = source.replace("\n    requires q(A) -> i64 => 5", " => 5");
        let reset = || ADMISSION_WORK.set(0);
        let measure = || ADMISSION_WORK.get();
        let (diagnostics, work) = crate::tests::analyse_with_core(&tied, reset, measure);
        assert_eq!(work, 15, "{diagnostics:?}");
        let cycle = hgl_diagnostics::Code::Catalogued(crate::codes::REQUIRES_CYCLE);
        let reports = diagnostics.as_slice().iter().filter(|d| d.code == cycle);
        assert_eq!(reports.count(), 1, "{diagnostics:?}");
    }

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
            held: None,
        }
    }

    // GEN-16d: the two orders reach one subproblem. A different
    // exclusion, a forced reread or a fresh root cannot use its result.
    #[test]
    fn positive_repeats_share_only_the_same_remaining_candidates() {
        let mut solver = Solver::default();
        let root = solver.push_test(testing(0));
        let descend = |solver: &mut Solver, first, second| {
            solver.testing_candidate(Some(root), (0, first));
            let next = solver.push_test(testing(0));
            solver.testing_candidate(Some(next), (0, second));
            solver.push_test(testing(0));
        };
        descend(&mut solver, 1, 2);
        solver.cache_answer(Some(key(0)), &Answered::Unmet);
        solver.pop_test();
        solver.pop_test();
        descend(&mut solver, 2, 1);
        assert_eq!(
            solver.known_answer(&key(0), false),
            Some(Some(Answered::Unmet))
        );
        assert_eq!(solver.known_answer(&key(0), true), None);
        solver.pop_test();
        solver.pop_test();
        descend(&mut solver, 1, 3);
        assert_eq!(solver.known_answer(&key(0), false), None);
        solver.pop_test();
        solver.pop_test();
        solver.pop_test();
        solver.push_test(testing(0));
        descend(&mut solver, 1, 2);
        assert_eq!(solver.known_answer(&key(0), false), None);
    }

    // GEN-7e, GEN-13c–d, GEN-16d: prefill the instance stack so the
    // fallback can spend the last slot on a changed operand. Recording
    // the selected candidates must leave the same room as admission.
    #[test]
    fn only_changing_inputs_spend_the_instance_budget_on_a_direct_path() {
        let mut solver = Solver::default();
        let mut parent = testing(0);
        for _ in 0..REQUIRING - 2 {
            parent.operands.push(Type::Error);
            solver.push_key(parent.key());
        }
        parent.operands.push(Type::Error);
        solver.push_test(parent.clone());
        assert!(solver.push_selected(parent.key(), (0, 1)));
        let fallback = solver.push_test(parent.clone());
        assert_eq!(solver.known_answer(&parent.key(), false), None);
        let repeated = solver.begin_admission(Some(&parent.key()), None);
        assert_eq!(solver.depth(), REQUIRING - 1);
        solver.end_admission(repeated);
        assert!(!solver.push_selected(parent.key(), (0, 2)));
        assert!(solver.candidate_test(Some(fallback), (0, 2)).is_some());

        parent.operands.push(Type::Error);
        solver.push_test(parent.clone());
        assert_eq!(solver.known_answer(&parent.key(), false), None);
        assert!(solver.push_selected(parent.key(), (0, 3)));
        assert_eq!(solver.depth(), REQUIRING);
        solver.push_test(parent.clone());
        assert_eq!(solver.known_answer(&parent.key(), false), None);
        let repeated = solver.begin_admission(Some(&parent.key()), None);
        assert_eq!(solver.depth(), REQUIRING);
        parent.operands.push(Type::Error);
        solver.push_test(parent.clone());
        assert_eq!(solver.known_answer(&parent.key(), false), Some(None));
        solver.pop_test();
        solver.end_admission(repeated);
        assert_eq!(solver.depth(), REQUIRING);
        assert_eq!(solver.past_requiring(), 1);
    }

    // FMT-5, GEN-16d: convert on a smaller list can itself leave out
    // the nullable candidate. Its sibling still gets the answer, even
    // when it asks from the parent's own nullable repeat.
    #[test]
    fn a_direct_exclusion_inside_a_child_does_not_require_another_descent() {
        let mut solver = Solver::default();
        let parent = testing(0);
        let mut child = testing(0);
        child.operands.push(Type::Error);
        let frame = solver.push_test(parent.clone());
        let outer = solver.begin_admission(Some(&parent.key()), None);
        solver.testing_candidate(Some(frame), (0, 1));
        solver.push_test(child.clone());
        let before = solver.footprint();
        let inner = solver.begin_admission(Some(&child.key()), None);
        solver.testing_candidate(inner.frame, (0, 2));
        assert!(solver.repeat(&child).is_some());
        solver.end_admission(inner);
        assert!(solver.first_left_out().is_some());
        solver.cache_independent(before, child.key(), Some(&Answered::Unmet), None);
        solver.pop_test();

        solver.testing_candidate(Some(frame), (0, 2));
        assert!(solver.repeat(&parent).is_some());
        solver.push_test(parent.clone());
        let repeated = solver.begin_admission(Some(&parent.key()), None);
        solver.push_test(child.clone());
        assert_eq!(
            solver.known_answer(&child.key(), false),
            Some(Some(Answered::Unmet))
        );
        solver.pop_test();
        solver.end_admission(repeated);
        solver.pop_test();
        solver.end_admission(outer);
        solver.pop_test();
    }

    // GEN-13: a sibling asking about the next growing type must see
    // both the bound and the unjudged candidate. A discarded trial
    // leaves neither behind.
    #[test]
    fn a_cached_limit_charges_each_reader_and_rolls_back() {
        let mut solver = Solver::default();
        solver.push_test(testing(0));
        let outer = solver.begin_admission(Some(&key(0)), None);
        let mut child = testing(0);
        child.operands.push(Type::Error);
        solver.push_test(child.clone());
        let mark = solver.mark();
        let before = solver.footprint();
        let why = Unjudged {
            candidate: (0, 7),
            unvalued: None,
            member_report: None,
        };
        solver.note_requirement_limit();
        solver.cache_independent(before, child.key(), None, Some(why.clone()));
        assert_eq!(solver.known_answer(&child.key(), true), None);
        assert_eq!(solver.known_answer(&child.key(), false), Some(None));
        assert_eq!(solver.past_requiring(), 2);
        assert_eq!(solver.replace_unjudged(None), Some(why));
        solver.restore(&mark);
        assert_eq!(solver.known_answer(&child.key(), false), None);
        assert_eq!(solver.past_requiring(), 0);
        solver.pop_test();
        solver.end_admission(outer);
        solver.pop_test();
    }

    // GEN-16: a discarded public check cannot supply an answer to the
    // requirement a candidate states afterward. Earlier answers still stand.
    #[test]
    fn rollback_truncates_answers_in_an_active_admission() {
        let original = vec![(key(0), AdmissionAnswer::Told(Answered::Stated(0)))];
        let mut solver = Solver {
            admission_answered: Some(original.clone()),
            ..Solver::default()
        };
        let outer = solver.mark();
        solver
            .admission_answered
            .as_mut()
            .unwrap()
            .push((key(1), AdmissionAnswer::Told(Answered::Unmet)));
        let inner = solver.mark();
        solver
            .admission_answered
            .as_mut()
            .unwrap()
            .push((key(2), AdmissionAnswer::Told(Answered::Unmet)));
        solver.restore(&inner);
        assert_eq!(solver.admission_answered.as_ref().unwrap().len(), 2);
        solver.restore(&outer);
        assert_eq!(solver.admission_answered, Some(original));
    }

    fn leaf(chain: Vec<ReplayStep>, verdict: Option<bool>) -> ReplayVerdict {
        ReplayVerdict {
            chain,
            verdict,
            children: Rc::default(),
        }
    }

    // GEN-16f: a reused subtree can have been built in the opposite
    // order. Match its incoming path and the candidate asking the child.
    #[test]
    fn replay_rebases_cached_children_on_the_visiting_chain() {
        let record = FlipRecord::new(key(0), site(), false, vec![key(0), key(0), key(0), key(1)]);
        let branch = |order: [usize; 2], candidate, verdict| {
            let mut path = order.map(|id| (key(0), Some((0, id)))).to_vec();
            path.push((key(0), Some((0, candidate))));
            path.push((key(1), None));
            let mut parent = leaf(
                vec![
                    (key(0), Some((0, 1))),
                    (key(0), Some((0, 2))),
                    (key(0), None),
                ],
                None,
            );
            parent.children = Rc::from([leaf(path, Some(verdict))]);
            parent
        };
        let left = [branch([1, 2], 3, true)];
        assert!(
            !record
                .flipped(&left, &[branch([2, 1], 3, false)])
                .is_empty()
        );
        assert!(
            record
                .flipped(&left, &[branch([2, 1], 4, false)])
                .is_empty()
        );
    }

    // GEN-16: a speculative false verdict cannot flip the committed true verdict.
    #[test]
    fn rollback_discards_false_verdicts_from_a_replay_probe() {
        let chain = vec![(key(0), None), (key(1), None)];
        let left_out = [leaf(chain.clone(), Some(true))];
        let record = FlipRecord::new(key(1), site(), false, vec![key(0), key(1)]);
        let committed = leaf(vec![(key(0), None)], Some(true));
        let mut solver = Solver {
            flip_run: Some(vec![committed.clone()]),
            ..Solver::default()
        };
        let probe = solver.mark();
        solver.record_verdict(Some((1, chain)), Some(false));
        assert!(
            !record
                .flipped(&left_out, solver.flip_run.as_ref().unwrap())
                .is_empty()
        );
        solver.restore(&probe);
        let verdicts = solver.flip_run.unwrap();
        assert_eq!(verdicts, [committed]);
        assert!(record.flipped(&left_out, &verdicts).is_empty());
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
    fn replay_compares_the_same_chain_below_the_repeats_test() {
        let record = FlipRecord::new(key(1), site(), false, vec![key(0), key(1)]);
        let chain = vec![(key(0), Some((0, 3))), (key(1), None)];
        let left_out = [
            leaf(chain.clone(), Some(true)),
            leaf(vec![(key(0), None)], Some(true)),
        ];
        let unrelated = [
            leaf(vec![(key(0), Some((0, 3))), (key(2), None)], Some(false)),
            leaf(vec![(key(0), Some((0, 4))), (key(1), None)], Some(false)),
            leaf(vec![(key(0), None)], Some(false)),
        ];
        assert!(record.flipped(&left_out, &unrelated).is_empty());
        assert!(
            record
                .flipped(&left_out, &[leaf(chain.clone(), None)])
                .is_empty()
        );
        assert!(
            !record
                .flipped(&left_out, &[leaf(chain, Some(false))])
                .is_empty()
        );
    }

    // GEN-16: a requirement above one meeting of a repeat is not on the
    // way to it, however near the root another branch meets the repeat.
    #[test]
    fn a_repeat_on_two_branches_covers_only_their_tests() {
        let met = |way| FlipRecord::new(key(1), site(), true, way);
        let mut records = Rc::default();
        assert!(met(vec![key(0), key(2), key(1)]).record_in(&mut records));
        assert!(met(vec![key(0), key(1)]).record_in(&mut records));
        assert!(!met(vec![key(0), key(1)]).record_in(&mut records));
        assert_eq!(records.len(), 1);
        let flips = |chain: &[usize]| {
            let chain: Vec<ReplayStep> = chain.iter().map(|&id| (key(id), None)).collect();
            let left_out = [leaf(chain.clone(), Some(true))];
            let counted = [leaf(chain, Some(false))];
            !records[0].flipped(&left_out, &counted).is_empty()
        };
        assert!(flips(&[0, 1]));
        assert!(flips(&[0, 1, 3]));
        assert!(flips(&[0, 2, 1]));
        assert!(!flips(&[0, 2]));
        assert!(!flips(&[0, 2, 3]));
        assert!(!flips(&[0]));
    }

    // GEN-15b: a requirement is left untold only for the candidate that
    // asked it, and only while the run that withholds it lasts.
    #[test]
    fn a_replay_withholds_a_requirement_of_one_candidate() {
        let mut solver = Solver::default();
        let withheld = vec![vec![(key(0), Some((0, 3))), (key(1), None)]];
        let replay = solver.begin_replay(None, Rc::new(withheld));
        assert!(!solver.withholds(&testing(1)));
        let frame = solver.push_test(testing(0));
        solver.testing_candidate(Some(frame), (0, 4));
        assert!(!solver.withholds(&testing(1)));
        assert_eq!(solver.cycles(), 0);
        solver.testing_candidate(Some(frame), (0, 3));
        assert!(!solver.withholds(&testing(2)));
        assert!(solver.withholds(&testing(1)));
        assert_eq!(solver.cycles(), 1);
        solver.end_replay(replay);
        assert!(!solver.withholds(&testing(1)));
        solver.pop_test();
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
        let flip = Rc::new(FlipRecord::new(key(1), site, true, vec![key(0), key(1)]));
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
        let replay = solver.begin_replay(Some((key(2), true)), Rc::default());
        assert_ne!(solver.snapshot(), base2);
        solver.record_verdict(Some((0, vec![(key(2), None)])), Some(true));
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
        solver.count_cycle(true);
        solver.note_unjudged(Unjudged {
            member_report: None,
            candidate: (0, 2),
            unvalued: None,
        });
        assert_ne!(solver.snapshot(), base2);
        solver.restore(&mark);
        assert_eq!(solver.snapshot(), base2);

        solver.end_admission(admission);
        solver.pop_test();
    }
}
