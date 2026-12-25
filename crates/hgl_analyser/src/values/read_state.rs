//! The data a typing read keeps, below its readers (layer 7, typing: state).
//!
//! [`super::typer::Typer`] and [`super::read_flow::Flow`] hold these as
//! fields. What fills them and decides from them stays with its reader,
//! as an `impl` in its file or a function there: anonymous bodies in
//! [`super::anonymous`], children in [`super::children`], pair phases in
//! [`super::call_reads`], ties in [`super::nullable_ties`], and memoised
//! readings in [`super::readings`].

use std::cell::OnceCell;
use std::collections::HashMap;
use std::rc::Rc;

use hgl_diagnostics::Location;

use super::env::{Env, InstanceArguments};
use super::modes::Modes;
use super::operands::SourceUse;
use super::read_flow::Flow;
use super::read_results::{Event, ResultsMark, Sinks};
use super::requirement_solver::{SolverContext, SolverFootprint, Tested};
use super::selection::SelectionMark;
use super::typer::{CapturedOutput, Fact};
use crate::body::Site;
use crate::hir::{
    self, Callee, Expr, Hook, LabelValue, Local, LocalId, PackKey, Stmt, ValueCategory,
};
use crate::program::{PatternKey, PendingPattern};
use crate::types::{Argument, ConstantValue, FunctionType, Signature, Type};

// ---- How a value is used ----

/// How a flow expression's result is used.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ValueUse {
    /// A statement or the tail of a function with no result (FN-7).
    Discarded,
    Required,
    /// The inferred tail of a callback can give no result (FN-17).
    Inferred,
}

impl ValueUse {
    pub(super) fn is_used(self) -> bool {
        self != Self::Discarded
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ExpressionFit {
    Value,
    InputPattern,
}

// ---- Anonymous bodies (FN-7, FN-14) ----

/// Ordinary fixed values known by an immediate call, by their lexical local.
pub(super) type ImmediateBindings = Vec<(LocalId, Rc<Expr>)>;

/// The fixed signature and lexical boundary of an anonymous body.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Anonymous {
    /// The result the body must give, if any.
    pub(super) result: Option<Type>,
    /// FN-17: infer whether a complete, unwritten result exists.
    pub(super) infer_result: bool,
    /// The first of its own locals. Earlier locals would be captures.
    pub(super) first_local: LocalId,
}

/// The values and calls learned while reading an anonymous body.
pub(super) struct AnonymousFlow {
    /// Known ordinary values of a direct call's inputs and immutable locals.
    pub(super) immediate_values: Option<ImmediateBindings>,
    /// Direct calls whose category can be revisited along a reached path.
    pub(super) immediate_calls: Vec<(Location, Rc<ImmediateCall>)>,
    /// The children of an enclosing hook's inputs a direct call's body
    /// reads, given it as inputs of its own (FN-14, TIME-1). `None`
    /// where the body is not a direct call's in a hook.
    pub(super) lift: Option<ChildLift>,
}

/// A nested direct call's typed body before its lexical locals are discarded.
pub(super) struct ImmediateCall {
    pub(super) first_local: LocalId,
    pub(super) locals: Vec<Local>,
    pub(super) statements: Vec<Stmt>,
    pub(super) nested_calls: Vec<(Location, Rc<Self>)>,
}

/// The reads of an enclosing hook's temporal children by a direct call's
/// body (TIME-1): each is evaluated where the call is, and the body is
/// given its value, not the whole input, which reads every field.
pub(super) struct ChildLift {
    /// What the hook had proved where the call is written. A child is
    /// lifted only where these admit it; one a test in the body admits
    /// is read where that test is.
    pub(super) facts: Vec<Fact>,
    /// Each child lifted, in the order the body is given them.
    pub(super) reads: Vec<LiftedChild>,
}

/// A child of an enclosing hook's input that a direct call's body is given.
#[derive(Clone)]
pub(super) struct LiftedChild {
    /// The child, as the hook names it.
    pub(super) path: ChildPath,
    /// True where it is read whole, a struct, a tuple or a fixed list.
    pub(super) whole: bool,
    /// The local of the body that holds it.
    pub(super) input: LocalId,
    /// Its read where the call is.
    pub(super) read: Expr,
}

// ---- Children of a temporal input (TIME-1) ----

/// Which entry of an input pack a child path or deferred guard starts at.
/// Before fitting, a negative position on a positional pack stays relative
/// to the pack's end (`FromEnd(k)` for `-k`, `k >= 1`) so it is neither lost
/// nor confused with a fixed position (FN-19, TIME-4).
#[derive(Debug, Clone, PartialEq)]
pub(super) enum EntryKey {
    Key(PackKey),
    FromEnd(u64),
}

impl EntryKey {
    /// True where two pack entry selectors can denote the same entry for
    /// some pack length within `bounds = (minimum, maximum)`.
    pub(super) fn may_match(&self, other: &Self, (minimum, maximum): (u64, Option<u64>)) -> bool {
        if self == other {
            return true;
        }
        let (pos, from_end) = match (self, other) {
            (Self::Key(PackKey::Position(pos)), Self::FromEnd(from_end))
            | (Self::FromEnd(from_end), Self::Key(PackKey::Position(pos))) => {
                (u64::try_from(*pos).ok(), *from_end)
            }
            _ => return false,
        };
        let Some(required) = pos.and_then(|pos| pos.checked_add(from_end)) else {
            return false;
        };
        // Required length must fit in `i64` and lie within the pack's bounds.
        i64::try_from(required).is_ok()
            && required >= minimum
            && maximum.is_none_or(|max| required <= max)
    }
}

/// TIME-4, GEN-7a: true where two opposite-sign integer positions can name
/// the same element of a fixed-length list `list<T, N>` or tuple, whose
/// length `N = pos - neg` must fit in a positive `i64`.
pub(super) fn opposite_sign_possible_length(a: i64, b: i64) -> bool {
    match (a >= 0, b >= 0) {
        (true, false) => a.checked_sub(b).is_some(),
        (false, true) => b.checked_sub(a).is_some(),
        _ => false,
    }
}

/// A child of a temporal input that the program names when it is
/// compiled: the input, and each step from it to the child in turn.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ChildPath {
    /// The temporal input.
    pub(super) input: LocalId,
    /// Which physical input of a pack the path starts at.
    pub(super) entry: Option<EntryKey>,
    /// The steps from it, outermost first. None for the input itself.
    pub(super) steps: Vec<Step>,
}

/// One step from a collection to a child of it, named as a constant.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Step {
    /// A struct's field, by its position among the struct's members.
    Field(usize),
    /// A list's or a tuple's position, or a dictionary's integer key.
    Position(i64),
    /// A constant position on a fixed-length collection whose size depends
    /// on generic arguments (`list<T, N>` or a variable-length tuple pack),
    /// where opposite-sign indices can alias in an instance (TIME-4, GEN-7a).
    DependentPosition(i64),
    /// A dictionary's key of another kind, by its value: a string, a
    /// bool, a float or a member of the key's enum.
    Key(LabelValue),
}

impl Step {
    /// True where this guarded step can admit `read`, including opposite-sign
    /// positions on a generic fixed-length collection whose length can match.
    pub(super) fn may_match(&self, read: &Self) -> bool {
        match (self, read) {
            (Self::DependentPosition(a), Self::DependentPosition(b)) => {
                a == b || opposite_sign_possible_length(*a, *b)
            }
            _ => self == read,
        }
    }
}

/// One step of a child's path as it is written, before the shape it is
/// read from is known (GEN-7).
#[derive(Debug, Clone)]
pub(super) enum WrittenStep {
    /// A member, by the name written.
    Member(String),
    /// A member whose name each instance gives (GEN-8c).
    InstanceMember(ConstantValue),
    /// A constant index or key. It can name a generic value parameter.
    Constant(ConstantValue),
    /// An index known only when the program runs (TIME-1).
    Runtime,
}

// A constant has no `==` of its own: two are one where they are known to be.
impl PartialEq for WrittenStep {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Member(left), Self::Member(right)) => left == right,
            (Self::Constant(left), Self::Constant(right))
            | (Self::InstanceMember(left), Self::InstanceMember(right)) => {
                left.same(right) == Some(true)
            }
            (Self::Runtime, Self::Runtime) => true,
            _ => false,
        }
    }
}

impl WrittenStep {
    /// False where a child read by this step is another than the one a
    /// guard names by `guard`, whatever the shape turns out to be. A
    /// constant that names a generic value parameter can still be the same.
    fn may_be(&self, guard: &Self) -> bool {
        match (self, guard) {
            (Self::Member(read), Self::Member(guard)) => read == guard,
            (Self::Constant(read), Self::Constant(guard)) => {
                read.equals(guard) != Some(false)
                    || matches!(
                        (read, guard),
                        (ConstantValue::Int(a), ConstantValue::Int(b))
                            if opposite_sign_possible_length(*a, *b)
                    )
            }
            // GEN-8c: the instance says which member it is.
            (Self::InstanceMember(_), Self::Member(_) | Self::InstanceMember(_))
            | (Self::Member(_), Self::InstanceMember(_)) => true,
            _ => false,
        }
    }
}

/// TIME-1, GEN-7: true where a guard on the child at `guard` can admit the
/// read of the one at `read`, both written from one entry: the read begins
/// with that path. A child known only when the program runs is checked then.
pub(super) fn may_admit(guard: &[WrittenStep], read: &[WrittenStep]) -> bool {
    read.contains(&WrittenStep::Runtime)
        || read.len() >= guard.len()
            && read
                .iter()
                .zip(guard)
                .all(|(read, guard)| read.may_be(guard))
}

/// The input and path captured by an inferred `let` (ERR-14). A path
/// with a runtime index still has a known root.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ChildOrigin {
    pub(super) input: LocalId,
    pub(super) entry: Option<EntryKey>,
    pub(super) steps: Option<Vec<Step>>,
    /// The steps to the collection the last step is into, where each is
    /// named when the program is compiled, whether or not the last one is:
    /// `xs` of `xs[i]`. `None` for the input itself.
    pub(super) parent: Option<Vec<Step>>,
    /// True where the last step is into a dictionary or an unsized list,
    /// which may not hold the child it names.
    pub(super) may_be_absent: bool,
}

// ---- Packs bound to a local ----

/// The compile-time shape of a pack bound by `let` (FN-19).
#[derive(Debug, Clone, PartialEq)]
pub(super) enum BoundPack {
    /// This binding awaits the instance or a condition's constant value.
    Deferred,
    /// This binding refers to the same entries as another pack.
    Alias(LocalId),
    /// Each entry is initialized once, in pass order, in its own local.
    Entries(Vec<(PackKey, LocalId)>),
}

// ---- The phases of a pair call (FN-4) ----

/// Per call site, each lexical scope and expected type has its own result.
pub(super) type PairResults<T> = HashMap<Site, Vec<(PairScope, Option<Type>, T)>>;

/// One pair call, including its tentative and committed readings.
/// Descendant probes can reuse categories in the same lexical scope.
#[derive(Clone)]
pub(super) struct PairPhases {
    pub(super) scope: Location,
    pub(super) call: SourceUse,
    pub(super) categories: HashMap<Site, Vec<(PairScope, ValueCategory, bool)>>,
    pub(super) probe_types: PairResults<Type>,
    /// The value signature's inferred result when checking a callback-dependent
    /// pair. A discarded reading has no flow or bindings to replay.
    pub(super) independent_value_results: PairResults<Option<Type>>,
    /// #1649: each local's reads by preorder, for membership in a call.
    pub(super) local_reads: OnceCell<HashMap<Location, Vec<u32>>>,
}

// Rollback compares the selection context, not the memoized probe answers.
impl PartialEq for PairPhases {
    fn eq(&self, other: &Self) -> bool {
        self.scope == other.scope && self.call == other.call
    }
}

impl std::fmt::Debug for PairPhases {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PairPhases")
            .field("scope", &self.scope)
            .field("call", &self.call.span())
            .finish_non_exhaustive()
    }
}

/// The state a phase read starts with. A repeated read can be in a
/// different block, branch, or candidate trial, with different local
/// types, assignments or proof of presence.
#[derive(Clone)]
pub(super) struct PairScope {
    pub(super) locals: Vec<Local>,
    pub(super) assigned: Vec<bool>,
    pub(super) facts: Vec<Fact>,
    pub(super) aliases: HashMap<LocalId, LocalId>,
    pub(super) children: HashMap<LocalId, ChildOrigin>,
    pub(super) captures: HashMap<LocalId, CapturedOutput>,
    pub(super) anonymous: Option<Anonymous>,
    pub(super) immediate_values: Option<ImmediateBindings>,
    pub(super) hook: Option<Hook>,
    pub(super) callable: Option<Site>,
    pub(super) naming: Option<Location>,
    pub(super) binding_child: Option<Location>,
    pub(super) designating: Option<Location>,
    pub(super) range_bindings: Vec<LocalId>,
    pub(super) generic_bindings: Vec<(Location, Argument)>,
    pub(super) instance: Option<InstanceArguments>,
    pub(super) evaluation: PairEvaluation,
    pub(super) returned: bool,
    pub(super) projected_locals: bool,
}

/// Reading a callback, a pack pass, or an eval can change the context of
/// nested expressions without changing their written location.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct PairEvaluation {
    pub(super) graph: bool,
    pub(super) testing: bool,
    pub(super) value_code: bool,
    pub(super) evaluating: bool,
    pub(super) integration: bool,
    pub(super) generating: bool,
    pub(super) valued: u32,
    pub(super) under_test: usize,
}

// ---- Ties on a nullable operand (GEN-5, GEN-16) ----

/// GEN-10: on a pass of `each E in types(Ps)` or `any E in types(Ps)`,
/// the name `E` stands for one entry of the pack `Ps`. GEN-17: on a pass
/// of `each k in arg_keys(Ps)`, `k` is that entry's key, and `Ps[k]` the
/// entry. A requirement in the body is asked with one of these for each
/// such quantifier it is in.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PackEntry {
    /// Where the quantifier's name is bound.
    pub(super) name: Location,
    /// The generic parameter that declares the pack.
    pub(super) pack: Location,
    /// The entry's position in the pack.
    pub(super) position: usize,
    /// GEN-17: the entry's key, where the name stands for that and not
    /// for its type. The key can name an entry of another pack too:
    /// `Ts[k]` on a pass of `each k in arg_keys(Ps)`.
    pub(super) key: Option<PackKey>,
}

/// One requirement as it is asked: where it is written, and the types it
/// is supplied with and asked to give. A quantifier asks one that is
/// written once with other types on each pass, in its operands or in its
/// result arrow alone (GEN-10).
#[derive(Clone, PartialEq)]
pub(super) struct Ask {
    pub(super) site: Site,
    pub(super) operands: Vec<Type>,
    pub(super) result: Option<Type>,
}

/// What a declaration's generic parameters stand for once the reads under
/// judgement are made.
#[derive(Default)]
pub(super) struct AsRead {
    /// The parameters a read changes, each with what it is bound to then.
    pub(super) changed: Vec<(Location, Argument)>,
    /// The declaration's inferred type packs, read or not: how many types
    /// one takes says which parts of a supplied type are its own (GEN-10).
    /// `Rc` shares them, unchanged, among the copies made for each
    /// requirement and quantifier pass.
    pub(super) packs: Rc<[PackAsRead]>,
    /// GEN-17: the key a quantifier pass binds, by where it is bound.
    pub(super) members: Vec<(Location, PackKey)>,
}

/// One type pack as [`AsRead`] has it.
#[derive(Clone)]
pub(super) struct PackAsRead {
    pub(super) at: Location,
    /// How many types it takes.
    pub(super) length: usize,
    /// The types it takes once the reads are made, where those are other
    /// types.
    pub(super) read: Option<Vec<Type>>,
    /// GEN-17: each type's name or position, in the same order.
    pub(super) keys: Vec<PackKey>,
    /// GEN-17a, condition 5: true when the pack was declared by position.
    pub(super) positional: bool,
}

/// What the requirements of the conditions being judged do about ties.
#[derive(Default)]
pub(super) enum Asking {
    /// The conditions of a candidate for a call. A tie is no more than a
    /// requirement that does not hold.
    #[default]
    Call,
    /// The same, noting each requirement as it is asked.
    Noting,
    /// The conditions of a candidate for a requirement. A tie of one whose
    /// operands change once `as_read` is read is a tie on the outer
    /// requirement's operand. A tie on a `T?` the candidate writes itself,
    /// or infers from the requested result, is not. `at_read` is the trial
    /// as the outer reads make it, where they change it.
    Requirement {
        as_read: AsRead,
        at_read: Option<Rc<AtRead>>,
    },
    /// The same conditions at another reading, asked whether they could
    /// hold. One that ties, and whose operands change once `as_read` is
    /// read, is taken to hold. One that does not hold there is told so,
    /// though the reading under judgement gives it other types: the
    /// conditions then fail for more than the tie, and the read is called
    /// for (#1832). While `searching` for a tie none is told, so that each
    /// one is come to.
    Proof { as_read: AsRead, searching: bool },
}

/// A candidate trial for a requirement as the outer reads make it: its
/// generic arguments, its inferred type packs, and its parameters.
pub(super) struct AtRead {
    pub(super) generics: Vec<Argument>,
    pub(super) type_packs: Vec<hir::TypePackArgument>,
    pub(super) taken: Signature,
    /// The operands it is supplied once read, by argument.
    pub(super) read: Vec<Type>,
    /// What the read call asks of its result, and the types the
    /// operator's own requirement admits for it (GEN-8). `None` where
    /// that call would be rejected before any candidate is tried.
    pub(super) call: ReadCall,
    /// The `result<T, error>` the read call asks for, where the trial is
    /// for its success alone and `call` has that `T`.
    pub(super) success: Option<Type>,
}

/// What one trial of a candidate's conditions knows of nullable ties.
#[derive(Default)]
pub(super) struct TieFrame {
    /// The requirements that do not hold for the trial's reading.
    pub(super) blocked: Vec<Ask>,
    pub(super) asking: Asking,
    /// What `asking` took note of. For a proof, a requirement that tied
    /// stands here with the types it is asked with once read.
    pub(super) noted: Vec<Ask>,
    /// The candidate's generic parameters whose read a requirement in
    /// `blocked` refused.
    pub(super) refused: Vec<usize>,
    /// The types the requirement being tested is asked with once the
    /// outer reads are made, where those are other types.
    pub(super) supplied_read: Option<Vec<Type>>,
    /// The result it is asked to give once they are made, where that is
    /// another type.
    pub(super) result_read: Option<Type>,
    /// What the call it names asks of its result once they are made
    /// (GEN-8), where they are.
    pub(super) read_call: Option<ReadCall>,
}

/// What the call a requirement names asks of its result once the outer
/// reads are made, and the types the operator's own requirement admits
/// for it (GEN-8). `None` where that call would be rejected before any
/// candidate is tried (GEN-13).
pub(super) type ReadCall = Option<(Option<Type>, Option<Vec<Type>>)>;

/// What the typer knows of nullable ties.
#[derive(Default)]
pub(super) struct NullableTies {
    /// How many requirement tests so far have had no answer for a tie.
    /// Not rolled back: a test compares it before and after.
    pub(super) count: u32,
    /// The requirements counted, so that a kept answer is counted again
    /// for the next candidate that asks it. One that tied only below
    /// itself is counted again for the same outer reads, of its operands
    /// and of its result (#1886, #1902).
    pub(super) requirements: Vec<(Tested, Option<OuterReads>)>,
    /// Each requirement tested with outer reads, with those reads: whether
    /// it ties below itself depends on them, so a kept answer tells it only
    /// for the same reads.
    pub(super) tested_reads: Vec<(Tested, OuterReads)>,
    pub(super) frame: TieFrame,
    /// The construct whose search for readings was last reported as too
    /// long.
    pub(super) limited: Option<Location>,
    /// The quantifier passes the requirement about to be tested is asked
    /// on (GEN-10). Its test takes them.
    pub(super) passes: Vec<PackEntry>,
}

/// The types a requirement under test is asked with once the outer reads
/// are made, and the result it is asked to give then, where that is
/// another.
pub(super) type OuterReads = (Vec<Type>, Option<Type>);

// ---- Memoised readings (#1039) ----

/// The readings kept for this construct, by written occurrence.
#[derive(Default)]
pub(super) struct Readings<'a> {
    pub(super) by_node: HashMap<Site, Vec<Reading<'a>>>,
    /// How many readings for trials that will be taken back are under
    /// way ([`Typer::trial_expression`]).
    pub(super) trials: u32,
    /// How many times a reading was used again whose effects were not
    /// applied: an impure one, in a trial. A reading around such a use
    /// is not judged pure: what it would have changed was not seen.
    pub(super) unapplied: u64,
}

impl Readings<'_> {
    /// Forgets every reading: a construct begins or ends.
    pub(super) fn clear(&mut self) {
        self.by_node.clear();
    }
}

/// What was expected of a reading.
#[derive(PartialEq)]
pub(super) enum Expected {
    /// A value of this type (`Typer::expression`).
    Value(Type),
    /// A call of an operator whose result is this closed type, however
    /// its place is typed, read for this use and this fit
    /// ([`Typer::closed_result`]).
    Closed(Type, ValueUse, ExpressionFit),
    /// A function of this template (FN-17).
    Callback(FunctionType),
}

/// What a reading gave.
#[derive(Clone)]
pub(super) enum Read {
    /// The expression read.
    Value(Expr),
    /// The anonymous function read, and the type it was found to have.
    Callback(Option<(Callee, FunctionType)>),
}

/// One kept reading.
pub(super) struct Reading<'a> {
    // GEN-5 observations follow the HIR without making a pure read impure.
    pub(super) reports: Box<[Event]>,
    pub(super) expected: Expected,
    pub(super) context: Context<'a>,
    pub(super) read: Read,
    /// FMT-3: these deferred calls have no effect on typing. Replay them
    /// with their HIR even when the original trial was taken back.
    pub(super) patterns: Box<[(PatternKey, PendingPattern)]>,
    /// True when it reported nothing.
    pub(super) clean: bool,
    /// True when it left typing unchanged apart from its deferred calls.
    pub(super) pure: bool,
}

/// The reader's state where a reading begins: what the reading reads
/// besides its syntax and its expected type (see [`super::readings`]).
pub(super) struct Context<'a> {
    /// The environment, held so that it is compared while it lives.
    pub(super) env: Rc<Env<'a>>,
    /// The modes the reading is in.
    pub(super) modes: Modes,
    /// The locals, facts, and assignment and return state.
    pub(super) flow: Flow,
    /// The values a direct anonymous call knows of its inputs.
    pub(super) immediate_values: Option<ImmediateBindings>,
    /// The pair call whose phases are being learnt (FN-4).
    pub(super) pair_scope: Option<Site>,
    /// The capture categories an open graph declaration is checked with.
    pub(super) callback_captures: Vec<ValueCategory>,
    /// How many pair role probes the reading is inside (FN-4).
    pub(super) probing_pair_role: u32,
    /// Which result sinks are collecting.
    pub(super) sinks: Sinks,
    /// The requirement tests underway (GEN-10, GEN-16).
    pub(super) solver: SolverContext,
    /// Whether the construct's allowance was spent: a reading made then
    /// reads less.
    pub(super) spent: bool,
    /// First selection observation of this reading.
    pub(super) reports: usize,
    /// First deferred format call made by this reading.
    pub(super) patterns: usize,
    /// What the reading may change besides the flow: compared after it.
    pub(super) footprint: Footprint,
}

/// The counts and positions a reading that records something moves.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Footprint {
    pub(super) results: ResultsMark,
    pub(super) type_queries: usize,
    pub(super) immediate_calls: Option<usize>,
    pub(super) graph_immediate_values: Option<usize>,
    pub(super) selection: SelectionMark,
    pub(super) probe_saw_temporal: bool,
    pub(super) solver: SolverFootprint,
    pub(super) spent: bool,
    pub(super) unapplied: u64,
}
