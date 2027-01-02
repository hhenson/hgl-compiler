//! What a call of a value function, or an `if`, comes to in a constant
//! expression (part of the constant reader, layer 5).
//!
//! UNIT-13 lets a constant be computed by a value function, and the owner's
//! ruling on hgl-compiler#2233 (answer O1) lets the same expression stand
//! where a call needs a constant, `sized<f64, double(K)>(1.0)`, "so long as
//! it can be computed using a const function". [`computed`] reads such an
//! argument, and [`of_constant`] the expression a constant is declared with,
//! so a constant and what it is computed by are one value. GEN-8c also
//! allows the computation in a struct's generic value argument.
//!
//! It follows functions without `requires` or `expect`, binding
//! configuration and ordinary arguments before reading the body. A generic
//! one is followed where the call says what each generic parameter is,
//! `count<i64>(3)`, and not where the arguments have to give a type. The
//! constant that such a call is declared as is still held by its name.
//! In an argument it also follows a direct call of an anonymous function,
//! `(fn(x: i64) => x + 1)(3)` (FN-7), and a guard that compares two struct
//! constants, once the declarations are read ([`argument_calls`]).
//! What it does not follow, a loop or a native function among them, is a
//! constant whose value this compiler does not work out. An `if` whose guard
//! waits for a generic value parameter is held with both its values
//! ([`ConstantValue::Choice`]) until an instance gives that (GEN-7).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use hgl_diagnostics::Location;

use super::operator_calls::named;
use super::{
    At, Constants, Fault, Scope, Typed, Worked, body_of, bound, fails_to_evaluate, fit,
    names_constant_of, parts, value, worked_out, written_type,
};
use crate::body::terms::{
    Arm, Binder, CoreName, Head, Input, Match, Operand, Passing, Policy, Role,
};
use crate::body::{OwnerBody, OwnerId, Slot, Term, Use, walk};
use crate::constant_terms::{Form, default_of, generic_forms};
use crate::hir::{BinaryOperator, UnaryOperator};
use crate::program::{Binding, DeclarationKind, LocalKind, Program, Role as FunctionRole};
use crate::substitution::{stored_type_weight, substitute_within};
use crate::type_facts::symbolic;
use crate::types::{Argument, Constant, ConstantValue, Detail, Scalar, Type};
use crate::written_use::Written;
use hgl_source::FileId;

/// How many calls, and choices an instance makes, one expression is
/// followed through.
pub(super) const STEPS: usize = 4096;

/// How many written nodes the functions being followed inside one another
/// have together. The reader calls itself for what is nested, and the
/// analyser's stack allows a tree of this depth beside the argument's own.
const NODES: usize = 400;

/// How many nodes a call counts for beside those of the function's body:
/// one that is little more than a call of itself nests deeper than it reads.
const CALL: usize = 10;

/// How many values, and octets of text, reading names may copy in all. What
/// waits for a generic value parameter is held as an expression, which each
/// read of a name copies: `x + x` of one of n parts has 2n.
const COPIED: usize = 1 << 16;

/// How much of the limits above is used. A clone counts in the same cells.
#[derive(Clone, Default)]
struct Spent {
    steps: Rc<Cell<usize>>,
    nodes: Rc<Cell<usize>>,
    copied: Rc<Cell<usize>>,
    /// Whether the type a signature writes is being read ([`Calls::signature`]).
    signature: Rc<Cell<bool>>,
}

/// That the operands of a read are being judged ([`or_failed`]).
#[derive(Clone)]
pub(super) struct Judging {
    /// What judging them uses, with all that it follows: a function that
    /// calls itself in such a read ends at the limits too.
    spent: Spent,
    /// The nodes used where the read stands. A call adds to them while its
    /// body is read.
    level: usize,
}

impl Judging {
    /// Whether what is read now is part of the judged expression itself, and
    /// not of a function's body that it calls.
    fn in_place(&self) -> bool {
        self.spent.nodes.get() == self.level
    }
}

/// What following calls for one expression has used.
#[derive(Default)]
pub(super) struct Calls {
    /// GEN-13, GEN-8c: the owner whose operators the typer checks separately.
    pub(super) checked_owner: Option<OwnerId>,
    /// CTRL-10, EXPR-6: expressions skipped while checking a generic argument.
    skipped: Option<Rc<RefCell<Vec<Location>>>>,
    /// Whether a call of a generic function is followed: one that an argument
    /// writes, and none that a module's constant is declared with ([`by_name`]).
    generic: Cell<bool>,
    /// Set where the reading stops at what is followed only once the
    /// declarations are read ([`waits_for_declarations`]).
    waits: Option<Rc<Cell<bool>>>,
    spent: Spent,
    /// The defaults being evaluated, so that one that leads back to itself,
    /// which is reported as that (UNIT-8), ends here.
    defaults: RefCell<Vec<(OwnerId, Use)>>,
}

impl Calls {
    /// Record a skipped subtree in the argument, excluding called bodies.
    pub(super) fn skip(&self, at: At, file: FileId) {
        if self.checked_owner == Some(at.owner)
            && let Some(skipped) = &self.skipped
        {
            skipped.borrow_mut().push(at.location(file));
        }
    }

    /// Runs `read`, which reads a type of `nodes` written nodes in the
    /// signature of a function that is followed. A list's size there may call
    /// a function, whose own signature is read before the call is counted
    /// (`invoke`), and may lead back here. So one read inside another is
    /// counted as a call is, and `None` past the limits.
    fn signature<R>(&self, nodes: usize, read: impl FnOnce() -> Option<R>) -> Option<R> {
        let inside = self.spent.signature.replace(true);
        let outer = self.spent.nodes.get();
        let counted = if inside {
            Self::spend(&self.spent.steps, 1, STEPS)
                .and_then(|()| Self::spend(&self.spent.nodes, nodes.saturating_add(CALL), NODES))
        } else {
            Ok(())
        };
        let given = counted.ok().and_then(|()| read());
        self.spent.nodes.set(outer);
        self.spent.signature.set(inside);
        given
    }

    /// Adds `count` to `used`, or ends the reading past `limit`.
    fn spend(used: &Cell<usize>, count: usize, limit: usize) -> Result<(), Fault> {
        let total = used.get().saturating_add(count);
        if total > limit {
            return Err(Fault::NotConstant);
        }
        used.set(total);
        Ok(())
    }
}

/// What following calls has used, where `scope` reads what an argument writes
/// and the declarations are read. A direct call of an anonymous function and a
/// comparison of two struct constants are followed there alone. The constant of
/// a module that holds one goes by its name, so that it is the same constant
/// wherever it is read ([`by_name`]), and the typing pass has still to check
/// the body of such a function in a written type.
fn argument_calls<'s>(scope: &Scope<'s>) -> Option<&'s Calls> {
    let calls = (scope.constants.followed.as_ref()).filter(|calls| calls.generic.get())?;
    if !scope.constants.defer_type_queries {
        return Some(calls);
    }
    if let Some(waits) = &calls.waits {
        waits.set(true);
    }
    None
}

/// GEN-8c: whether the argument `used` of a call, which has no value while the
/// declarations are read, stops at a part that is followed once they are
/// ([`argument_calls`]). The typing pass then reads it again.
pub(crate) fn waits_for_declarations(
    used: (OwnerId, Use),
    expected: Option<&Type>,
    scope: &Scope,
) -> bool {
    let waits = Rc::new(Cell::new(false));
    let calls = Calls {
        generic: Cell::new(true),
        waits: Some(waits.clone()),
        ..Calls::default()
    };
    let _ = follow_calls(used, expected, scope, calls, false);
    waits.get()
}

/// Counts a copy of `value`, which a name stands for, where `scope` follows
/// calls. It is asked before the copy is made.
pub(super) fn copies(value: &ConstantValue, scope: &Scope) -> Result<(), Fault> {
    let Some(calls) = &scope.constants.followed else {
        return Ok(());
    };
    for value in copied_parts(value) {
        let own = match value {
            ConstantValue::Str(text) => 1 + text.len(),
            _ => 1,
        };
        Calls::spend(&calls.spent.copied, own, COPIED)?;
    }
    Ok(())
}

/// Runs `read`, which reads the declaration of a module's constant. One that
/// calls a generic function is held by its name, in a reading that follows
/// calls too, so that it is the same constant wherever it is read.
pub(super) fn by_name<R>(scope: &Scope, read: impl FnOnce() -> R) -> R {
    let Some(calls) = &scope.constants.followed else {
        return read();
    };
    let outer = calls.generic.replace(false);
    let given = read();
    calls.generic.set(outer);
    given
}

/// `ty` with what `given` gives the generic parameters it names. Where
/// `scope` follows calls the copies are counted: a function that calls itself
/// with `tuple<T, T>` doubles the type each time. `None` past the limit.
pub(super) fn with_given(ty: Type, given: &[(Location, &Argument)], scope: &Scope) -> Option<Type> {
    if given.is_empty() {
        return Some(ty);
    }
    // Most types name no parameter, and are not weighed.
    let copied = || parts::names_parameter(&ty) || super::type_has_instance_query(&ty);
    if let Some(calls) = &scope.constants.followed
        && copied()
    {
        Calls::spend(&calls.spent.copied, stored_type_weight(&ty, given), COPIED).ok()?;
    }
    Some(substitute_within(&ty, given))
}

/// The payloads copied with a constant, including the outer value.
/// The iterator keeps the pending children between calls to `next`.
pub(super) fn copied_parts(value: &ConstantValue) -> impl Iterator<Item = &ConstantValue> {
    parts_of(value, false)
}

/// The [`copied_parts`] that every instance evaluates: not the right side of
/// an `&&` or `||`, nor a value of an `if`, that a generic parameter which has
/// no value yet may still skip (EXPR-6, CTRL-10, GEN-7l).
pub(super) fn sure_parts(value: &ConstantValue) -> impl Iterator<Item = &ConstantValue> {
    parts_of(value, true)
}

fn parts_of(value: &ConstantValue, sure: bool) -> impl Iterator<Item = &ConstantValue> {
    let mut waiting = vec![value];
    std::iter::from_fn(move || {
        let value = waiting.pop()?;
        match value {
            ConstantValue::Unary(_, of)
            | ConstantValue::Boxed(_, of, _)
            | ConstantValue::BoxRead(_, of)
            | ConstantValue::Compared(of, _)
            | ConstantValue::Field(of, _, _)
            | ConstantValue::Octets { read: of, .. }
            | ConstantValue::Constructed { from: of, .. } => waiting.push(of),
            ConstantValue::Binary(operator, left, _)
                if sure && super::skipping(*operator).is_some() && symbolic(left) =>
            {
                waiting.push(left)
            }
            ConstantValue::Choice(parts) if sure && symbolic(&parts[0]) => waiting.push(&parts[0]),
            ConstantValue::Binary(_, left, right)
            | ConstantValue::Entry(left, right, _)
            | ConstantValue::RangeLength(left, right) => waiting.extend([&**left, &**right]),
            ConstantValue::Choice(parts) => waiting.extend(parts.iter()),
            ConstantValue::Struct(_, fields) => {
                waiting.extend(fields.iter().map(|(_, value)| value))
            }
            ConstantValue::List(values)
            | ConstantValue::Tuple(values)
            | ConstantValue::Set(values, _)
            | ConstantValue::Dict(values, _) => waiting.extend(values),
            _ => {}
        }
        Some(value)
    })
}

/// What the constant expression `used` comes to, as [`super::typed`] reads
/// it, with the value functions it calls evaluated. [`Fault::NotConstant`]
/// where it names what is known only when the program runs, in a part that is
/// not evaluated too (GEN-8c).
pub(crate) fn computed(
    used: (OwnerId, Use),
    expected: Option<&Type>,
    scope: &Scope,
) -> Result<Typed, Fault> {
    compute(used, expected, scope, None, false)
}

/// GEN-8c.3, UNIT-13: what `used` comes to as a value of `expected`. An ordinary
/// reading is tried first, and the value functions that it calls are evaluated
/// only where that gives none. Comparisons use the candidates of `scope`, so the
/// declarations are read by now (GEN-5).
pub(crate) fn checked(
    used: (OwnerId, Use),
    expected: Option<&Type>,
    scope: &Scope,
) -> Result<ConstantValue, Fault> {
    let ordinary = super::typed(used, expected, scope)
        .map(|read| super::compared_in(read, scope))
        .and_then(|read| fit(read, expected, scope.program));
    match ordinary {
        Err(Fault::NotConstant) => {}
        read => return read,
    }
    let read = super::compared_in(computed(used, expected, scope)?, scope);
    // LEX-12: even an argument discarded by the function may contain
    // a zone lookup. Its evaluation must survive until runtime.
    if scope.constants.reads_left_out(scope.program, used) {
        return Err(Fault::NotConstant);
    }
    // ERR-9: required positions report a failed computation. Optional
    // checks leave it for runtime, as for ordinary failed expressions.
    if read.evaluation_failed() {
        return Ok(ConstantValue::Unevaluated);
    }
    if matches!(read.value, ConstantValue::Unevaluated) {
        return Err(Fault::NotConstant);
    }
    fit(read, expected, scope.program)
}

/// EXPR-9: whether `sole`, the expression alone in a block
/// ([`crate::brackets::one_member`]), is a constant of the type `member`.
/// A comparison with no value here is none (GEN-8c), in a set too.
pub(crate) fn constant_member(sole: Written<'_>, member: Option<&Type>, scope: &Scope) -> bool {
    // A block's last expression is written as a statement: the constant
    // reader goes by the expression's own place.
    let used = Use {
        at: sole.body().term_site(sole.used.term),
        ..sole.used
    };
    checked((sole.owner, used), member, scope).is_ok_and(|value| {
        worked_out(&value) && !super::unsettled_comparison(&value, scope.program, scope.constants)
    })
}

/// EXPR-9, GEN-10: the generic slot identifies dictionary braces, but
/// its pack has yet to supply the types of the entries.
pub(crate) fn computed_dictionary(used: (OwnerId, Use), scope: &Scope) -> Result<Typed, Fault> {
    compute(used, None, scope, None, true)
}

/// GEN-2d, EXPR-6: compute only the value of a generic default or its guard.
/// The typer checks operators in skipped operands on the original source.
pub(crate) fn computed_default(
    used: (OwnerId, Use),
    expected: Option<&Type>,
    scope: &Scope,
) -> Result<Typed, Fault> {
    compute(used, expected, scope, Some(used.0), false)
}

fn compute(
    used: (OwnerId, Use),
    expected: Option<&Type>,
    scope: &Scope,
    default_owner: Option<OwnerId>,
    dictionary: bool,
) -> Result<Typed, Fault> {
    let read = follow_calls(
        used,
        expected,
        scope,
        Calls {
            checked_owner: default_owner,
            generic: Cell::new(true),
            ..Calls::default()
        },
        dictionary,
    )?
    .unwrap_or_else(|| Typed::unevaluated(expected.cloned()));
    Ok(super::selected_in(read, scope))
}

/// EXPR-9: look inside calls too, even if the callee discards the argument.
pub(crate) fn contains_braces(body: &OwnerBody, root: Use) -> bool {
    super::contains_aggregate(body, root, super::Aggregate::Braces)
}

/// GEN-8c, CTRL-10, EXPR-6: follow the whole argument so guards see
/// preceding lets. Only explicit decisions exclude a subtree, even if
/// evaluation stops later at an error or an unknown value.
pub(crate) fn skipped_in_argument(
    used: (OwnerId, Use),
    expected: Option<&Type>,
    scope: &Scope,
) -> Vec<Location> {
    // Only braces need this second reading alongside the type check.
    let body = scope.program.body_tree.owner(used.0);
    if !contains_braces(body, used.1) {
        return Vec::new();
    }
    let skipped = Rc::new(RefCell::new(Vec::new()));
    let calls = Calls {
        checked_owner: Some(used.0),
        skipped: Some(skipped.clone()),
        generic: Cell::new(true),
        ..Calls::default()
    };
    let _ = follow_calls(used, expected, scope, calls, false);
    skipped.take()
}

/// What a reading of its own keeps that reads on in `scope`.
fn apart(scope: &Scope) -> Constants {
    // UNIT-13: made by the reader that may share its own values with it.
    scope.constants.modules();
    let worked = Worked {
        settled: scope.constants.worked().settled.clone(),
        ..Worked::default()
    };
    Constants {
        defer_type_queries: scope.constants.defer_type_queries,
        folded_structs: scope.constants.folded_structs.clone(),
        defer_comparisons: scope.constants.defer_comparisons,
        left_out: RefCell::new(super::Followed::in_view(
            scope.constants.left_out.borrow().view(),
        )),
        worked: RefCell::new(Rc::new(worked)),
        released: scope.constants.released.clone(),
        ..Constants::default()
    }
}

/// [`apart`], for a reading that follows `calls`. One that judges operands
/// counts all that it follows together.
fn following(scope: &Scope, mut calls: Calls) -> Constants {
    let judging = scope.constants.judging.clone();
    if let Some(judging) = &judging {
        calls.spent = judging.spent.clone();
    }
    Constants {
        followed: Some(calls),
        judging,
        ..apart(scope)
    }
}

/// CTRL-10, LEX-12: distinguish a reading that reached the selected
/// expression but could not fold it from one we could not follow at all.
/// Only the latter needs a conservative search for zone dependencies.
fn follow_calls(
    used: (OwnerId, Use),
    expected: Option<&Type>,
    scope: &Scope,
    calls: Calls,
    dictionary: bool,
) -> Result<Option<Typed>, Fault> {
    let at = super::at(scope.program, used)?;
    let root = at.location(scope.file);
    // What a part comes to with calls followed is not what an ordinary
    // reading holds it as, so this reading keeps its own.
    let constants = following(scope, calls);
    let calling = Scope {
        constants: &constants,
        ..*scope
    };
    if names(at, |name| runtime_name(name, &calling, root)) {
        return Err(Fault::NotConstant);
    }
    let read = if dictionary {
        super::braced(at.own(), super::Keyed::Key, None, &calling)
    } else {
        super::typed(used, expected, &calling)
    };
    match read {
        Err(Fault::NotConstant) => Ok(None),
        // A constant that fails is reported where it is declared, and says
        // nothing more here (ERR-9).
        Err(Fault::Failed) if !names_a_failure(at, scope) => Ok(Some(failure(expected))),
        read => read.map(Some),
    }
}

/// The value of the constant `key` of a module, where value functions compute
/// the expression `at` it is declared with, as a value of its type `ty`
/// (UNIT-13). If evaluation finishes without a concrete value, `hold`
/// retains its offset dependency. Pass `None` if we could not follow it.
pub(super) fn of_constant(
    key: (usize, usize),
    at: At,
    ty: Option<&Type>,
    scope: &Scope,
    hold: impl FnOnce(Option<bool>) -> Typed,
) -> Result<Typed, Fault> {
    let Some(ty) = ty.filter(|_| scope.constants.followed.is_none()) else {
        return Ok(hold(None));
    };
    let Ok(Some(read)) = follow_calls(
        (at.owner, at.used),
        Some(ty),
        scope,
        Calls::default(),
        false,
    ) else {
        return Ok(hold(None));
    };
    let read = super::settle_in_scope(read, scope);
    if read.failed {
        return Err(Fault::Failed);
    }
    let needs_offset = read.needs_offset;
    let Some(read) = settled(read, ty, scope) else {
        return Ok(hold(Some(needs_offset)));
    };
    let worked = scope.constants.worked();
    worked.settled.borrow_mut().insert(key, read.clone());
    Ok(read)
}

/// `read` as a value of `ty` that nothing is left to say of, a constant held
/// by its name included. `None` for any other.
pub(super) fn settled(read: Typed, ty: &Type, scope: &Scope) -> Option<Typed> {
    let read = placed(read, ty, scope).ok()?;
    (worked_out(&read.value) && !crate::type_facts::contains_unresolved_leaf(&read.value))
        .then_some(read)
}

/// `read` as a value of `ty`, with the type its box holds (TYPE-8).
pub(super) fn placed(read: Typed, ty: &Type, scope: &Scope) -> Result<Typed, Fault> {
    let needs_offset = read.needs_offset;
    let value = fit(read, Some(ty), scope.program)?;
    Ok(Typed {
        needs_offset,
        ..Typed::of(value, Some(ty.clone()))
    })
}

/// Whether evaluating `used`, given to a place of the type `expected`, fails
/// whatever the names in it that a run gives come to (ERR-9). It looks into
/// what a call or a constructor evaluates, `Settings(width: 4 // 0)`, though
/// the whole is no value this reader holds. What it evaluates that names a
/// generic value parameter is added to `waiting`: an instance decides
/// whether that fails (GEN-7l).
pub(crate) fn fails_in_part(
    used: (OwnerId, Use),
    expected: Option<&Type>,
    scope: &Scope,
    waiting: &mut Vec<ConstantValue>,
) -> bool {
    let Ok(at) = super::at(scope.program, used) else {
        return false;
    };
    fails_within(at, expected, false, scope, waiting)
}

/// What the operand `at` comes to by itself, for [`fails_within`].
enum Judged {
    /// Its evaluation fails.
    Fails,
    /// It has a value, or waits for an instance.
    Told,
    /// It is not worked out as a whole.
    Open,
}

/// Evaluates `at` as a value of `expected`. What waits for a generic value
/// parameter is added to `waiting`.
fn judged(
    at: At,
    expected: Option<&Type>,
    scope: &Scope,
    waiting: &mut Vec<ConstantValue>,
) -> Judged {
    match computed((at.owner, at.used), expected, scope) {
        Ok(read) if read.failed => Judged::Fails,
        Ok(read) => match read.value {
            ConstantValue::Unevaluated => Judged::Open,
            value => {
                if symbolic(&value) {
                    waiting.push(value);
                }
                Judged::Told
            }
        },
        Err(_) => Judged::Open,
    }
}

/// [`fails_in_part`] of `at`. `alone` says that the place gives `at` no type,
/// as the operand of a read has none: what is written there then has the type
/// it has by itself. Otherwise a missing `expected` is a type not known here.
fn fails_within(
    at: At,
    expected: Option<&Type>,
    alone: bool,
    scope: &Scope,
    waiting: &mut Vec<ConstantValue>,
) -> bool {
    // EXPR-1, ERR-9: grouping preserves the context of a constructor.
    let at = at.to(walk::ungrouped(at.body, at.used));
    // ERR-2, ERR-9: constructing either tag evaluates its payload, even
    // where only an instance will supply the value of a generic parameter.
    if let Some(Type::Result { value, error }) = expected.map(super::non_null)
        && let Some(success) = crate::constant_terms::result_tag(at.body, at.used)
        && let Term::Apply { inputs, .. } = at.term()
        && let [input] = inputs.as_slice()
        && input.role == Role::Positional
    {
        let side = if success { value } else { error };
        return fails_within(at.to(input.value), Some(side), false, scope, waiting);
    }
    match judged(at, expected, scope, waiting) {
        Judged::Fails => return true,
        Judged::Told => return false,
        Judged::Open => {}
    }
    // EXPR-6: unary operands are mandatory. LEX-7 keeps the magnitude
    // of the least i64 with its minus, as in the whole-expression reader.
    if let Term::Apply {
        head: Head::Identity(CoreName::Unary(operator)),
        ..
    } = at.term()
        && let Some(input) = super::operand(at, Operand::Sole)
    {
        if *operator == UnaryOperator::Negate
            && !walk::configured(at.body, at.used)
            && walk::is_least_magnitude(at.body, input.value)
        {
            return false;
        }
        let hint = super::numeric_hint(expected);
        return fails_within(at.to(input.value), hint, alone, scope, waiting);
    }
    if super::operands(at).is_ok() {
        return chain_fails(at, expected, alone, scope, waiting);
    }
    if let Some(inside) = read_operands(at, scope) {
        return inside
            .into_iter()
            .any(|(part, ty)| fails_within(part, ty.as_ref(), ty.is_none(), scope, waiting));
    }
    let at = parts::constructor(at);
    if let Some(chosen) = chosen(at, scope, waiting) {
        return match chosen {
            Chosen::Fails => true,
            Chosen::Arm(given) => fails_within(given, expected, alone, scope, waiting),
            Chosen::Open => false,
        };
    }
    if let Some(fields) = parts::constructed_fields(at, expected, scope) {
        return fields_fail(fields, alone, scope, waiting);
    }
    let typed = parts::elements(at, expected).or_else(|| given_to_a_call(at, scope));
    if let Some(inside) = typed {
        // One whose type is not known here is not judged: a literal's value
        // follows from it (EXPR-5).
        return inside.into_iter().any(|(part, ty)| {
            ty.is_some_and(|ty| fails_within(part, Some(&ty), false, scope, waiting))
        });
    }
    alone
        && (parts::entries(at).into_iter().flatten())
            .any(|(entry, _)| fails_within(entry, None, true, scope, waiting))
}

/// What the guards of an `if` select.
pub(super) enum Chosen<'b> {
    /// A guard that is evaluated fails.
    Fails,
    /// This expression, the whole of the arm that is taken.
    Arm(At<'b>),
    /// It is not known here, or the arm has statements before its value.
    Open,
}

/// What the `if` at `at` comes down to (CTRL-10), or `None` where `at` is
/// none. A guard that waits for a generic value parameter is added to
/// `waiting`.
pub(super) fn chosen<'b>(
    at: At<'b>,
    scope: &Scope,
    waiting: &mut Vec<ConstantValue>,
) -> Option<Chosen<'b>> {
    let Term::Select {
        subject: None,
        arms,
    } = at.term()
    else {
        return None;
    };
    let boolean = Type::Scalar(Scalar::Bool);
    for arm in arms {
        let guard = match &arm.test {
            Match::Boolean(guard) => match computed((at.owner, *guard), Some(&boolean), scope) {
                Ok(read) if read.failed => return Some(Chosen::Fails),
                Ok(read) => read.value,
                Err(_) => return Some(Chosen::Open),
            },
            _ => ConstantValue::Bool(true),
        };
        match guard {
            ConstantValue::Bool(true) => {
                let taken = at.to(arm.body).own();
                let given = match taken.term() {
                    // CTRL-1: an `else if` is the arm itself, in no block.
                    Term::Select { subject: None, .. } => taken.used,
                    Term::Region {
                        steps,
                        tail: Some(tail),
                    } if steps.is_empty() => tail_expression(at, *tail),
                    _ => return Some(Chosen::Open),
                };
                return Some(Chosen::Arm(at.to(given)));
            }
            ConstantValue::Bool(false) => {}
            guard => {
                if symbolic(&guard) {
                    waiting.push(guard);
                }
                return Some(Chosen::Open);
            }
        }
    }
    Some(Chosen::Open)
}

/// Whether an operand that the operation `at` of two must evaluate fails.
/// EXPR-6: a connective may skip its right one; EXPR-20: one that is given
/// configuration is a call, and skips none. A chain, `a + b + c`, is read
/// once, from its innermost left operand out, as `super::binary` reads one,
/// until a link is not worked out. Each operand after that is judged alone.
fn chain_fails(
    at: At,
    expected: Option<&Type>,
    alone: bool,
    scope: &Scope,
    waiting: &mut Vec<ConstantValue>,
) -> bool {
    // GEN-5h, NUM-2: each link has the types that constant folding gives it. A
    // group is followed too: `(a + b) + c` evaluates as `a + b + c` does.
    let links = super::links(at, expected, scope, |left| {
        let left = left.to(walk::ungrouped(left.body, left.used)).own();
        super::operands(left).is_ok().then_some(left)
    });
    let Ok(links) = links else {
        return false;
    };
    let Some(first) = links.last() else {
        return false;
    };
    let (innermost, hint) = (first.left, first.hints[0].expected());
    let calls = Calls {
        generic: Cell::new(true),
        ..Calls::default()
    };
    let constants = following(scope, calls);
    let calling = Scope {
        constants: &constants,
        ..*scope
    };
    let readable = |at: At| {
        let root = at.location(scope.file);
        !names(at, |name| runtime_name(name, scope, root))
    };
    let read = if readable(innermost) {
        super::value(innermost, hint.as_ref(), &calling)
    } else {
        Err(Fault::NotConstant)
    };
    // What the left operand of the next link comes to, where that is known.
    let Ok(mut known) = reached(read, innermost, scope) else {
        return true;
    };
    if known.is_none() && fails_within(innermost, hint.as_ref(), alone, scope, waiting) {
        return true;
    }
    for link in links.into_iter().rev() {
        let (at, right, hints) = (link.at, link.right, link.hints);
        let skip = super::skipping(link.operator).filter(|_| !walk::configured(at.body, at.used));
        let guard = match &known {
            Some(Typed {
                value: ConstantValue::Bool(value),
                ..
            }) => Some(*value),
            _ => None,
        };
        if let Some(skip) = skip
            && guard == Some(skip)
        {
            known = Some(Typed::scalar(ConstantValue::Bool(skip), Scalar::Bool));
            continue;
        }
        if let Some(read) = known.take() {
            if readable(right) {
                let Ok(next) = reached(super::joined(at, read, hints, &calling), right, scope)
                else {
                    return true;
                };
                known = next;
                if known.is_some() {
                    continue;
                }
            }
            // The reading ends here, once. An instance decides what it came to.
            judged(link.left, hints[0].expected().as_ref(), scope, waiting);
        }
        // An operand that is not known may skip the right one.
        if skip.is_some() && guard.is_none() {
            continue;
        }
        if fails_within(right, hints[1].expected().as_ref(), alone, scope, waiting) {
            return true;
        }
    }
    false
}

/// What `read`, a reading that took in the operand `at` last, comes to.
/// `None` where it is not worked out, and an error where it fails. A named
/// constant that fails is reported where it is declared (ERR-9).
fn reached(read: Result<Typed, Fault>, at: At, scope: &Scope) -> Result<Option<Typed>, Fault> {
    match read {
        Ok(read) if read.failed => Err(Fault::Failed),
        Ok(read) => Ok(Some(read).filter(|read| !matches!(read.value, ConstantValue::Unevaluated))),
        Err(Fault::Failed) if !names_a_failure(at, scope) => Err(Fault::Failed),
        Err(_) => Ok(None),
    }
}

/// Whether the expression `at` names a module's constant that fails.
fn names_a_failure(at: At, scope: &Scope) -> bool {
    names(at, |at| {
        names_constant_of(at, scope).is_some_and(|key| fails_to_evaluate(scope, key))
    })
}

/// Whether a field that a constructor writes fails. Where it stands `alone`,
/// one whose type is open in a generic parameter that the constructor leaves
/// out takes that from what the fields give (GEN-2). Each part of a field is
/// judged as its own type: in `tuple<T, f64>` the first alone is open.
fn fields_fail(
    written: parts::Constructed<'_>,
    alone: bool,
    scope: &Scope,
    waiting: &mut Vec<ConstantValue>,
) -> bool {
    let mut places = Vec::new();
    let mut guard_fails = false;
    for (field, ty) in written.fields {
        // One whose type is not known here is not judged.
        if let Some(ty) = ty {
            guard_fails |= parts::typed_parts(field, ty, scope, &mut places);
        }
    }
    if alone && guard_fails {
        return true;
    }
    (0..places.len()).any(|index| {
        let (at, ty) = &places[index];
        if !parts::names_a_type(ty) {
            return fails_within(*at, Some(ty), false, scope, waiting);
        }
        alone && open_fails(index, &places, scope, waiting)
    })
}

/// Whether the one at `index` of `places`, the parts of a constructor's
/// fields, fails, where its type is open. Beside another place of the same
/// parameter an integer literal may be an `f64` (EXPR-5), and it has to fail
/// as that too.
fn open_fails(
    index: usize,
    places: &[(At, Type)],
    scope: &Scope,
    waiting: &mut Vec<ConstantValue>,
) -> bool {
    let float = Type::Scalar(Scalar::F64);
    let (at, ty) = &places[index];
    if takes_no_type(*at, scope) {
        return fails_within(*at, None, true, scope, waiting);
    }
    // `tuple<T, f64>` says what a part is. One that is not written here, as
    // where an `if` is not decided, is not judged. `typed_parts` has told of a
    // guard that fails; one that waits for an instance is added here.
    if ty.any_part(&|part| *part == float, &|_| false) {
        chosen(*at, scope, waiting);
        return false;
    }
    let may_be_float = places.iter().enumerate().any(|(other, (at, given))| {
        other != index
            && parts::share_a_type(given, ty)
            && !computed((at.owner, at.used), None, scope)
                .is_ok_and(|read| matches!(&read.ty, Some(Type::Scalar(ty)) if *ty != Scalar::F64))
    });
    fails_within(*at, None, true, scope, waiting)
        && (!may_be_float
            || super::unknown(super::non_null(ty))
                && fails_within(*at, Some(&float), false, scope, waiting))
}

/// Whether nothing in the expression `at` takes a type from its place: a read
/// of a part, a call, and a constructor that writes its generic arguments.
fn takes_no_type(at: At, scope: &Scope) -> bool {
    if read_operands(at, scope).is_some() {
        return true;
    }
    let Term::Apply {
        head: Head::Callable(_),
        inputs,
    } = at.term()
    else {
        return false;
    };
    inputs.iter().any(|input| input.role == Role::Generic)
        || parts::constructed_fields(at, None, scope).is_none()
}

/// What a read of a part, a slice or a call of core's `len` evaluates before
/// it takes anything (EXPR-2), each with the type it is given there. `None`
/// for any other expression.
fn read_operands<'s>(at: At<'s>, scope: &Scope<'s>) -> Option<parts::Inside<'s>> {
    if let Term::Apply {
        head: Head::Identity(read @ (CoreName::GetItem | CoreName::GetAttr | CoreName::Slice)),
        inputs,
    } = at.term()
    {
        // The name of a member is no expression.
        let member = *read == CoreName::GetAttr;
        return Some(
            inputs
                .iter()
                .filter(|input| match input.role {
                    Role::Operand(Operand::Key) => !member,
                    Role::Operand(_) => true,
                    _ => false,
                })
                .map(|input| (at.to(input.value), None))
                .collect(),
        );
    }
    // COLL-1: `len` is native, and is not followed; nor is `slice`, by the
    // name of its operator (EXPR-35). The first parameter of each is of the
    // type `C` or `S` alone, which the call may write, `len<list<i64>>(xs)`
    // (GEN-8), and which gives the argument no type where it does not.
    let call = named_call(at, scope)?;
    let (module, declaration) = call.id;
    let program = scope.program;
    let declared = &program.modules[module].declarations[declaration];
    if program.core() != Some(module) || declared.kind != DeclarationKind::Operator {
        return None;
    }
    let first = match declared.name.as_str() {
        "len" => "values",
        "slice" => "sequence",
        _ => return None,
    };
    let written = (call.inputs.iter())
        .find(|input| input.role == Role::Generic)
        .and_then(|input| {
            written_type(
                (at.owner, at.body, input.value),
                program,
                scope.file,
                scope.constants,
            )
        });
    let mut positions = 0;
    let mut inside = Vec::new();
    for input in call.inputs {
        let is_first = match &input.role {
            Role::Positional => {
                positions += 1;
                positions == 1
            }
            Role::Labelled(label) => &*label.text == first,
            _ => continue,
        };
        inside.push((at.to(input.value), written.clone().filter(|_| is_first)));
    }
    Some(inside)
}

/// `read`, what the read of a part, the slice or the call at `at` comes to, or
/// a failure where it is not worked out and an operand of it fails: UNIT-13
/// has each evaluated, though what is taken may be another part (ERR-9).
///
/// It is kept out of the reader's own recursion, whose frames nest as deep as
/// the source does.
#[inline(never)]
pub(super) fn or_failed(at: At, scope: &Scope, read: Result<Typed, Fault>) -> Result<Typed, Fault> {
    let root = at.location(scope.file);
    let outer = scope.constants;
    if !matches!(read, Err(Fault::NotConstant))
        || outer.judging.as_ref().is_some_and(Judging::in_place)
        || names(at, |name| runtime_name(name, scope, root))
    {
        return read;
    }
    let Some(inside) = read_operands(at, scope) else {
        return read;
    };
    let spent = (outer.followed.as_ref()).map_or_else(Spent::default, |calls| calls.spent.clone());
    let level = spent.nodes.get();
    let constants = Constants {
        judging: Some(Judging { spent, level }),
        ..apart(scope)
    };
    let judging = Scope {
        constants: &constants,
        ..*scope
    };
    // An instance decides what waits for its arguments.
    let mut waiting = Vec::new();
    let fails = inside
        .into_iter()
        .any(|(part, ty)| fails_within(part, ty.as_ref(), ty.is_none(), &judging, &mut waiting));
    if fails { Ok(failure(None)) } else { read }
}

/// What the call `at` of a function that is followed gives its parameters,
/// each with the parameter's type.
fn given_to_a_call<'s>(at: At<'s>, scope: &Scope<'s>) -> Option<parts::Inside<'s>> {
    let (function, inputs) = Function::called(at, scope)?;
    let given = function.given(inputs).ok()?;
    Some(
        given
            .filter_map(|(parameter, given)| {
                let ty = function.type_of(parameter.annotation, scope);
                Some((at.to(given?), ty.filter(|ty| !parts::names_parameter(ty))))
            })
            .collect(),
    )
}

/// Whether `test` holds of a name written in the expression `at`.
fn names(at: At, test: impl Fn(At) -> bool) -> bool {
    walk::references(at.body, at.used).any(|used| test(at.to(used)))
}

/// Whether `at` names a parameter or a local whose value is known only when
/// the program runs. A generic parameter's is an instance's, and `scope`
/// knows that of a pass over fields or pack keys (CTRL-12, CTRL-16).
fn runtime_name(at: At, scope: &Scope, root: Location) -> bool {
    match bound(at, scope) {
        Some((_, Binding::Local { at: declared, kind })) => {
            // CTRL-10: the evaluator binds each let inside this expression
            // as it reaches it. An enclosing let remains a runtime read.
            // FN-7: so it does each parameter of a function called in place.
            // While the declarations are read only a reading that asks what
            // waits for them goes as far as that call.
            let constants = scope.constants;
            let calls_in_place = || {
                !constants.defer_type_queries
                    || (constants.followed.as_ref()).is_some_and(|calls| calls.waits.is_some())
            };
            let inside = root.file == declared.file
                && root.span.start <= declared.span.start
                && declared.span.end <= root.span.end;
            if inside
                && (*kind == LocalKind::Let
                    || *kind == LocalKind::Parameter
                        && calls_in_place()
                        && called_in_place(at, *declared))
            {
                return false;
            }
            *kind != LocalKind::GenericParameter
                && !scope.arguments.iter().any(|(given, _)| given == declared)
                && (scope.parameter)(*declared).is_none()
        }
        _ => false,
    }
}

/// The anonymous function that `at` calls directly, `(fn(x) => x + 1)(3)`,
/// with what the call gives it (FN-7). `None` for any other expression.
fn direct_callee<'b>(at: At<'b>) -> Option<(At<'b>, &'b [Input])> {
    let Term::Apply {
        head: Head::Callable(callee),
        inputs,
    } = at.term()
    else {
        return None;
    };
    let callee = at.to(*callee).own();
    matches!(callee.term(), Term::Lambda { .. }).then_some((callee, inputs.as_slice()))
}

/// Whether the parameter declared at `declared` is one of an anonymous
/// function that the body of `at` calls directly.
fn called_in_place(at: At, declared: Location) -> bool {
    at.body.terms.iter().any(|term| {
        let Term::Apply {
            head: Head::Callable(callee),
            ..
        } = term
        else {
            return false;
        };
        matches!(at.to(*callee).own().term(), Term::Lambda { params, .. }
        if params.iter().any(|parameter| {
            (parameter.name.as_ref()).is_some_and(|name| name.span == declared.span)
        }))
    })
}

/// A constant of the type `expected` whose evaluation fails (ERR-9).
pub(super) fn failure(expected: Option<&Type>) -> Typed {
    Typed {
        failed: true,
        ..Typed::unevaluated(expected.cloned())
    }
}

/// Where the statements of a region end.
enum End {
    /// With a `return`, and the value it gives.
    Return(Typed),
    /// After the last, with the value of the region.
    Tail(Typed),
    /// After the last of a region with no value. It holds `true`, as an
    /// expression that fails where what was evaluated does ([`owing`]).
    Done(ConstantValue),
    /// With an evaluation that fails.
    Fails,
}

/// Whether evaluating `value`, which waits for a generic value parameter, may
/// fail. To compare what cannot fail cannot either, but by a `compare_` that
/// the program declares (OPS-12). The arm of a choice that
/// does fail is held as [`failing`], which waits for nothing.
fn may_fail(value: &ConstantValue) -> bool {
    match value {
        _ if is_failure(value) => true,
        ConstantValue::Compared(..) => true,
        ConstantValue::Binary(operator, left, right) => {
            !gives_a_bool(*operator) || may_fail(left) || may_fail(right)
        }
        // TYPE-8: the mark of a comparison of two `any` checks nothing.
        ConstantValue::BoxRead(true, _) => value.marked_box().is_none_or(may_fail),
        ConstantValue::Unary(UnaryOperator::Not, of)
        | ConstantValue::Boxed(_, of, _)
        | ConstantValue::BoxRead(false, of)
        | ConstantValue::Field(of, _, _) => may_fail(of),
        ConstantValue::Unary(..)
        | ConstantValue::Entry(..)
        | ConstantValue::Constructed { .. }
        | ConstantValue::Octets { .. }
        | ConstantValue::RangeLength(..) => symbolic(value),
        ConstantValue::Choice(parts) => parts.iter().any(may_fail),
        ConstantValue::Struct(_, fields) => fields.iter().any(|(_, value)| may_fail(value)),
        ConstantValue::List(values) | ConstantValue::Tuple(values) => values.iter().any(may_fail),
        // EXPR-9: an instance may make two members or two keys the same.
        ConstantValue::Set(..) | ConstantValue::Dict(..) => symbolic(value),
        _ => false,
    }
}

/// Whether `operator` compares or connects, and gives a `bool`.
fn gives_a_bool(operator: BinaryOperator) -> bool {
    use BinaryOperator as Op;
    matches!(
        operator,
        Op::Equal
            | Op::NotEqual
            | Op::Less
            | Op::LessEqual
            | Op::Greater
            | Op::GreaterEqual
            | Op::And
            | Op::Or
    )
}

/// Whether evaluating `value` always evaluates `part`: what an `&&`, an `||`
/// or a choice may skip does not count (EXPR-6, CTRL-10).
fn evaluates(value: &ConstantValue, part: &ConstantValue) -> bool {
    if value.same(part) == Some(true) {
        return true;
    }
    match value {
        ConstantValue::Unary(_, of)
        | ConstantValue::Boxed(_, of, _)
        | ConstantValue::BoxRead(_, of)
        | ConstantValue::Compared(of, _)
        | ConstantValue::Field(of, _, _)
        | ConstantValue::Octets { read: of, .. }
        | ConstantValue::Constructed { from: of, .. } => evaluates(of, part),
        ConstantValue::Binary(BinaryOperator::And | BinaryOperator::Or, left, _) => {
            evaluates(left, part)
        }
        ConstantValue::Binary(_, left, right)
        | ConstantValue::Entry(left, right, _)
        | ConstantValue::RangeLength(left, right) => {
            evaluates(left, part) || evaluates(right, part)
        }
        ConstantValue::Choice(parts) => {
            let [guard, then, otherwise] = &**parts;
            evaluates(guard, part) || evaluates(then, part) && evaluates(otherwise, part)
        }
        ConstantValue::List(values)
        | ConstantValue::Tuple(values)
        | ConstantValue::Set(values, _)
        | ConstantValue::Dict(values, _) => values.iter().any(|value| evaluates(value, part)),
        _ => false,
    }
}

/// `value`, which is given after `owed` was evaluated. EXPR-2 evaluates each
/// argument and a `let` its initializer, read or not, so where an instance
/// makes `owed` fail this fails too (ERR-9, GEN-7l). A choice says so whose
/// guard evaluates `owed` and whose two values are both `value`.
fn owing(
    owed: &ConstantValue,
    value: ConstantValue,
    scope: &Scope,
) -> Result<ConstantValue, Fault> {
    if let ConstantValue::List(values) | ConstantValue::Tuple(values) = owed {
        return values
            .iter()
            .try_fold(value, |value, owed| owing(owed, value, scope));
    }
    if !may_fail(owed) || matches!(value, ConstantValue::Unevaluated) || evaluates(&value, owed) {
        return Ok(value);
    }
    copies(&value, scope)?;
    copies(owed, scope)?;
    let guard = match owed {
        ConstantValue::Binary(operator, ..) if gives_a_bool(*operator) => owed.clone(),
        _ => {
            copies(owed, scope)?;
            let owed = Box::new(owed.clone());
            ConstantValue::Binary(BinaryOperator::Equal, owed.clone(), owed)
        }
    };
    Ok(ConstantValue::Choice(Box::new([
        guard,
        value.clone(),
        value,
    ])))
}

/// `end`, which is come to after `owed` was evaluated ([`owing`]). The types
/// are those of the region's own value and of what the function gives.
fn after(
    owed: &ConstantValue,
    end: End,
    (expected, result): (Option<&Type>, Option<&Type>),
    scope: &Scope,
) -> Result<End, Fault> {
    let held = |read: Typed, ty: Option<&Type>| {
        let uncomputed = matches!(owed, ConstantValue::Unevaluated);
        if read.failed || (!uncomputed && !may_fail(owed)) {
            return Ok(read);
        }
        // CTRL-10, ERR-12: check the selected return place before losing
        // the value so a required read of a null box still fails.
        let mut read = fitted(read, ty, scope)?;
        if uncomputed || read.failed {
            read.value = ConstantValue::Unevaluated;
            return Ok(read);
        }
        Ok(Typed {
            needs_offset: read.needs_offset,
            ..Typed::of(owing(owed, read.value, scope)?, read.ty)
        })
    };
    Ok(match end {
        End::Return(read) => End::Return(held(read, result)?),
        End::Tail(read) => End::Tail(held(read, expected)?),
        End::Done(value) => End::Done(owing(owed, value, scope)?),
        End::Fails => End::Fails,
    })
}

/// What fails where it is evaluated, as an entry of an empty list does, and
/// only there (`parts::read_out`).
pub(super) fn failing() -> ConstantValue {
    ConstantValue::Entry(
        Box::new(ConstantValue::List(Vec::new())),
        Box::new(ConstantValue::Int(0)),
        Default::default(),
    )
}

/// The failure kept by [`failing`] has no value for any instance.
pub(super) fn is_failure(value: &ConstantValue) -> bool {
    matches!(value, ConstantValue::Entry(of, _, _)
        if matches!(&**of, ConstantValue::List(items) if items.is_empty()))
}

/// What a statement that ends so owes, its own value dropped: `true`, or an
/// expression that fails where the statement does ([`End::Done`]).
fn dropped(end: End, scope: &Scope) -> Result<ConstantValue, Fault> {
    match end {
        End::Done(owed) => Ok(owed),
        End::Tail(read) if read.failed => Ok(failing()),
        End::Tail(read) if !matches!(read.value, ConstantValue::Unevaluated) => {
            owing(&read.value, ConstantValue::Bool(true), scope)
        }
        End::Fails => Ok(failing()),
        End::Tail(_) | End::Return(_) => Err(Fault::NotConstant),
    }
}

/// A call bound to one declaration, before deciding whether to read its body.
struct NamedCall<'b> {
    id: (usize, usize),
    callee: At<'b>,
    inputs: &'b [Input],
}

/// Resolve a named call for both evaluation and signature inspection.
fn named_call<'b>(at: At<'b>, scope: &Scope) -> Option<NamedCall<'b>> {
    let Term::Apply {
        head: Head::Callable(callee),
        inputs,
    } = at.term()
    else {
        return None;
    };
    let callee = at.to(*callee).own();
    let (
        _,
        Binding::Declarations {
            module,
            declarations,
        },
    ) = bound(callee, scope)?
    else {
        return None;
    };
    let [declaration] = declarations.as_slice() else {
        return None;
    };
    Some(NamedCall {
        id: (*module, *declaration),
        callee,
        inputs,
    })
}

/// What a call gives one generic parameter of its function (GEN-8).
struct Generic {
    /// Where the parameter is declared.
    at: Location,
    given: Argument,
    /// The type of a generic value parameter.
    ty: Option<Type>,
}

/// GEN-8c: the generic value parameter of `body`, by its position, that an
/// input of the role `role` gives by name, among the arguments or in braces.
/// It comes before an ordinary parameter of that name. EXPR-10: a name in
/// braces is a configuration parameter's first.
fn named_generic(body: &OwnerBody, role: &Role) -> Option<usize> {
    let declaration = &body.declaration;
    let label = match role {
        Role::Labelled(label) => label,
        Role::Configuration(label) if named(&declaration.configuration, &label.text).is_none() => {
            label
        }
        _ => return None,
    };
    named(&declaration.generics, &label.text)
        .filter(|(_, generic)| generic.policy == Policy::GenericValue)
        .map(|(index, _)| index)
}

/// What a call writes for each generic parameter of `body`, in their order:
/// after the function's name, or by name ([`named_generic`]). `None` where it
/// leaves one out, gives one twice or writes one too many.
fn generic_inputs(inputs: &[Input], body: &OwnerBody) -> Option<Vec<Use>> {
    let mut given = vec![None; body.declaration.generics.len()];
    let mut next = 0..given.len();
    for input in inputs {
        let slot = match &input.role {
            Role::Generic => next.next()?,
            role => match named_generic(body, role) {
                Some(slot) => slot,
                None => continue,
            },
        };
        if given[slot].replace(input.value).is_some() {
            return None;
        }
    }
    given.into_iter().collect()
}

/// A function or operator whose signature the constant reader can inspect.
struct Function<'b> {
    /// What the call gives the generic parameters: the types as soon as it is
    /// bound, and the values once they are read ([`Function::bind_values`]).
    generics: Vec<Generic>,
    interface: (OwnerId, &'b OwnerBody),
    owner: OwnerId,
    body: &'b OwnerBody,
    file: FileId,
}

impl<'b> Function<'b> {
    /// The signature and source file of one declaration.
    fn of(scope: &Scope<'b>, (module, index): (usize, usize)) -> Option<Self> {
        let unit = &scope.program.modules[module];
        let declared = &unit.declarations[index];
        let owner = declared.owner?;
        let body = body_of(scope.program, owner)?;
        Some(Self {
            owner,
            generics: Vec::new(),
            interface: (owner, body),
            body,
            file: unit.files[declared.file].file,
        })
    }

    /// The value function whose body the constant reader can follow.
    fn called(at: At<'b>, scope: &Scope<'b>) -> Option<(Self, &'b [Input])> {
        let call = named_call(at, scope)?;
        let (module, index) = call.id;
        let declared = &scope.program.modules[module].declarations[index];
        let target = match declared.kind {
            DeclarationKind::Function(FunctionRole::Value) => call.id,
            // GEN-5, UNIT-13: before signatures are complete a size can
            // already need an operator's implementation.
            // Follow only an unambiguous value body. The typing pass still
            // checks admission and the operator's public contract.
            DeclarationKind::Operator => {
                let candidates = scope.constants.left_out.borrow();
                let choices = super::operator_calls::selectable(
                    scope.program,
                    (at.owner, at.used),
                    call.id,
                    candidates.candidates(),
                );
                let [only] = choices.as_slice() else {
                    return None;
                };
                if !matches!(
                    scope.program.modules[only.0].declarations[only.1].kind,
                    DeclarationKind::Implementation(FunctionRole::Value, _)
                ) {
                    return None;
                }
                *only
            }
            _ => return None,
        };
        let mut function = Self::of(scope, target)?;
        if target != call.id {
            // GEN-4: callers use the operator's labels, even when the
            // implementation gives its parameters different names.
            function.interface = Self::of(scope, call.id)?.interface;
        }
        let body = function.body;
        let conditional =
            |(slot, _): &(Slot, Use)| matches!(slot, Slot::Requires | Slot::Expect(_));
        let followed = body.declaration.recovered_configuration.is_empty()
            && !body.roots.iter().any(conditional);
        if !followed {
            return None;
        }
        if !body.declaration.generics.is_empty() {
            let calls = scope.constants.followed.as_ref()?;
            if target != call.id || !calls.generic.get() {
                return None;
            }
            function.bind_types(at, call.inputs, scope)?;
        }
        Some((function, call.inputs))
    }

    /// GEN-8: binds each generic type parameter to the type the call `at`
    /// writes for it. `None` where one is left out, or is a parameter of a
    /// function around the call, which only an instance gives a type.
    fn bind_types(&mut self, at: At, inputs: &[Input], scope: &Scope) -> Option<()> {
        let body = self.body;
        let forms = generic_forms(body);
        if forms.len() != body.declaration.generics.len() {
            return None;
        }
        let given = generic_inputs(inputs, body)?;
        for ((_, name, form), used) in forms.into_iter().zip(given) {
            match form {
                Form::Value => {}
                Form::Pack(..) => return None,
                Form::Plain => {
                    let written = (at.owner, at.body, used);
                    let ty = written_type(written, scope.program, scope.file, scope.constants)?;
                    let ty = with_given(ty, scope.arguments, scope)?;
                    if parts::names_parameter(&ty) {
                        return None;
                    }
                    self.generics.push(Generic {
                        at: Location::new(self.file, name.span),
                        given: Argument::Type(ty),
                        ty: None,
                    });
                }
            }
        }
        Some(())
    }

    /// GEN-8, GEN-13: binds each generic value parameter to what the call `at`
    /// gives it, read as a value of the parameter's type. That may name a
    /// parameter declared after it, `<const xs: list<i64, N>, const N: i64>`,
    /// so each waits until its type is known. Gives the reading that ends the
    /// call, where one fails or needs a zone's offset.
    fn bind_values(
        &mut self,
        at: At,
        inputs: &[Input],
        scope: &Scope,
    ) -> Result<Option<Typed>, Fault> {
        let body = self.body;
        if body.declaration.generics.is_empty() {
            return Ok(None);
        }
        let given = generic_inputs(inputs, body).ok_or(Fault::NotConstant)?;
        let mut waiting: Vec<_> = (generic_forms(body).into_iter().zip(given))
            .filter(|((_, _, form), _)| matches!(form, Form::Value))
            .collect();
        while !waiting.is_empty() {
            let mut left = Vec::new();
            let before = waiting.len();
            for ((binder, name, form), used) in waiting {
                let written = crate::constant_terms::written_type(body, binder.annotation);
                let ty = self.type_of(written, scope).ok_or(Fault::NotConstant)?;
                if parts::names_parameter(&ty) {
                    left.push(((binder, name, form), used));
                    continue;
                }
                let read = held(at.to(used), Some(&ty), scope)?;
                if read.failed || read.needs_offset {
                    return Ok(Some(read));
                }
                if !worked_out(&read.value) {
                    return Err(Fault::NotConstant);
                }
                self.generics.push(Generic {
                    at: Location::new(self.file, name.span),
                    given: constant(read.value),
                    ty: Some(ty),
                });
            }
            // Those left name one another, or what only an instance gives.
            if left.len() == before {
                return Err(Fault::NotConstant);
            }
            waiting = left;
        }
        Ok(None)
    }

    /// What the call gives the generic parameters, by where each is declared.
    fn generic_arguments(&self) -> Vec<(Location, &Argument)> {
        (self.generics.iter())
            .map(|generic| (generic.at, &generic.given))
            .collect()
    }

    /// The type written at `written` of the declaration, with what the call
    /// gives the generic parameters in it.
    fn type_of(&self, written: Option<Use>, scope: &Scope) -> Option<Type> {
        let written = written?;
        let read = || {
            let ty = written_type(
                (self.owner, self.body, written),
                scope.program,
                self.file,
                scope.constants,
            )?;
            with_given(ty, &self.generic_arguments(), scope)
        };
        match &scope.constants.followed {
            Some(calls) => {
                let nodes = self.body.origin(written.at).written_node_count as usize;
                calls.signature(nodes, read)
            }
            None => read(),
        }
    }

    /// GEN-6g: prefer the candidate's default, retaining the owner of
    /// an inherited expression. GEN-6a matches options by name even if
    /// the candidate adds options or declares them in another order.
    fn default_at(&self, slot: usize, parameter: &Binder) -> Option<At<'b>> {
        let (owner, body) = self.interface;
        if let Some(used) = default_of(self.body, parameter) {
            return Some(At {
                owner: self.owner,
                body: self.body,
                used,
            });
        }
        if owner == self.owner {
            return None;
        }
        let public = &body.declaration;
        let inherited = if parameter.policy == Policy::Configuration {
            named(&public.configuration, &parameter.parameter_name()?.text)?.1
        } else {
            public
                .parameters
                .get(slot - self.body.declaration.configuration.len())?
        };
        let used = default_of(body, inherited)?;
        Some(At { owner, body, used })
    }

    /// EXPR-2, FN-18: configuration entries bind by name in braces.
    /// GEN-4: ordinary labels belong to the public signature, but the
    /// values initialize the selected body's own parameters.
    fn given(
        &self,
        inputs: &[Input],
    ) -> Result<impl Iterator<Item = (&'b Binder, Option<Use>)>, Fault> {
        let configuration = &self.body.declaration.configuration;
        let parameters = &self.interface.1.declaration.parameters;
        let own = &self.body.declaration.parameters;
        if parameters.len() != own.len() {
            return Err(Fault::NotConstant);
        }
        let mut given = vec![None; configuration.len() + parameters.len()];
        let mut positional = configuration.len()..given.len();
        for input in inputs {
            // GEN-8: these are bound apart from the ordinary arguments.
            let generic = match &input.role {
                Role::Generic => !self.body.declaration.generics.is_empty(),
                role => named_generic(self.body, role).is_some(),
            };
            if generic {
                continue;
            }
            let slot = match &input.role {
                Role::Configuration(label) => {
                    named(configuration, &label.text).map(|(index, _)| index)
                }
                Role::Labelled(label) => {
                    named(parameters, &label.text).map(|(index, _)| configuration.len() + index)
                }
                Role::Positional => positional.next(),
                _ => None,
            };
            let place = slot.and_then(|index| given.get_mut(index));
            let Some(place) = place.filter(|place| place.is_none()) else {
                return Err(Fault::NotConstant);
            };
            *place = Some(input.value);
        }
        Ok(configuration.iter().chain(own).zip(given))
    }
}

/// EXPR-6, LEX-12: prove the type of a call that a guard may skip even
/// where we cannot compute its argument or follow its body. For an operator
/// require a single visible implementation with a matching signature.
pub(super) fn boolean_call(at: At, scope: &Scope) -> bool {
    // EXPR-6: each plain `!` takes and returns bool. Only the type
    // matters here, so no negation needs the value of the skipped call.
    let mut at = at.to(walk::ungrouped(at.body, at.used));
    while let Term::Apply {
        head: Head::Identity(super::CoreName::Unary(UnaryOperator::Not)),
        inputs,
    } = at.term()
    {
        let [input] = inputs.as_slice() else {
            return false;
        };
        if input.role != Role::Operand(super::Operand::Sole) || walk::configured(at.body, at.used) {
            return false;
        }
        at = at.to(walk::ungrouped(at.body, input.value));
    }
    let Some(NamedCall {
        id,
        callee,
        inputs: [input],
    }) = named_call(at, scope)
    else {
        return false;
    };
    if input.role != Role::Positional || !matches!(callee.term(), Term::Ref(_)) {
        return false;
    }
    let Some(argument) = temporal_argument(at.to(input.value)) else {
        return false;
    };
    let program = scope.program;
    let accepts = |id| {
        let Some(function) = Function::of(scope, id) else {
            return false;
        };
        let body = function.body;
        let [parameter] = body.declaration.parameters.as_slice() else {
            return false;
        };
        if parameter.policy != Policy::Parameter
            || !matches!(parameter.passing, Passing::Ordinary | Passing::Const)
            || !body.declaration.configuration.is_empty()
            || body.root(Slot::Requires).is_some()
            || function.type_of(body.root(Slot::Result), scope) != Some(Type::Scalar(Scalar::Bool))
        {
            return false;
        }
        // GEN-8: a lone type parameter is fixed by this argument.
        match (
            body.declaration.generics.as_slice(),
            function.type_of(parameter.annotation, scope),
        ) {
            ([], Some(Type::Scalar(ty))) => ty == argument,
            ([generic], Some(Type::Parameter { .. })) => generic.policy == Policy::GenericType,
            _ => false,
        }
    };
    match program.modules[id.0].declarations[id.1].kind {
        DeclarationKind::Function(FunctionRole::Value) => accepts(id),
        DeclarationKind::Operator if accepts(id) => {
            let candidates = scope.constants.left_out.borrow();
            let choices = super::operator_calls::selectable(
                program,
                (at.owner, at.used),
                id,
                candidates.candidates(),
            );
            matches!(choices.as_slice(), [only] if accepts(*only))
        }
        _ => false,
    }
}

/// TYPE-2: a date or clock property has type i64 even where the literal
/// has no compile-time value. Check the property on its actual scalar.
pub(super) fn temporal_argument(at: At) -> Option<Scalar> {
    let at = at.to(walk::ungrouped(at.body, at.used));
    let (base, member) = match at.term() {
        Term::Apply {
            head: Head::Identity(super::CoreName::GetAttr),
            ..
        } => {
            let base = super::operand(at, super::Operand::Base)?;
            let key = super::operand(at, super::Operand::Key)?;
            let Term::Atom(super::Literal::Member(name)) = at.to(key.value).term() else {
                return None;
            };
            (at.to(base.value), Some(name))
        }
        _ => (at, None),
    };
    let Term::Atom(super::Literal::Temporal(text)) = base.term() else {
        return None;
    };
    let (parts, scalar) = super::temporal(text)?;
    if !parts.leaves_out_offset() {
        return None;
    }
    if let Some(name) = member {
        scalar.property(name)?;
        return Some(Scalar::I64);
    }
    Some(scalar)
}

/// CTRL-10, EXPR-3: inspect a block in its lexical scope, extending
/// the parameter types with the types of its lets. Do not evaluate an
/// initializer just to determine the type of an unselected arm.
pub(super) fn arm_type(at: At, scope: &Scope) -> super::OperandType {
    let Term::Region { steps, tail } = at.term() else {
        return super::arm_expression(at, scope);
    };
    let Some(tail) = tail else {
        return super::OperandType::settled(None);
    };
    let mut locals = std::collections::HashMap::new();
    for step in steps {
        let Term::Bind { binder } = at.to(*step).own().term() else {
            continue;
        };
        let Some(name) = binder.parameter_name() else {
            continue;
        };
        let ty = match binder.annotation {
            Some(written) => written_type(
                (at.owner, at.body, written),
                scope.program,
                scope.file,
                scope.constants,
            )
            .and_then(|ty| with_given(ty, scope.arguments, scope)),
            None => default_of(at.body, binder).and_then(|initial| {
                let inner = Scope {
                    parameter: &|key| locals.get(&key).cloned().or_else(|| (scope.parameter)(key)),
                    ..*scope
                };
                super::arm_expression(at.to(initial), &inner).ty
            }),
        };
        if let Some(ty) = ty {
            locals.insert(Location::new(scope.file, name.span), ty);
        }
    }
    let inner = Scope {
        parameter: &|key| locals.get(&key).cloned().or_else(|| (scope.parameter)(key)),
        ..*scope
    };
    super::arm_expression(at.to(tail_expression(at, *tail)), &inner)
}

/// CTRL-10, GEN-5h: the type of a name, a part or a call without its value.
/// The scope keeps the declared types of parameters and preceding lets.
pub(super) fn declared_operand_type(at: At, scope: &Scope) -> Option<Type> {
    if let Term::Ref(_) = at.term() {
        if let Binding::Local { at, .. } = bound(at, scope)?.1 {
            return (scope.parameter)(*at);
        }
        let key = names_constant_of(at, scope)?;
        let declaration = Function::of(scope, key)?;
        return declaration.type_of(
            crate::constant_terms::constant_type(declaration.body),
            scope,
        );
    }
    // NUM-1: an arm can be a field or an entry, `PC.y` or `XS[0]`.
    if let Some(ty) = super::parts::type_of_part(at, scope) {
        return Some(ty);
    }
    let (function, _) = Function::called(at, scope)?;
    function
        .type_of(function.body.root(Slot::Result), scope)
        .filter(|ty| !parts::names_parameter(ty))
}

/// A parameter's value, by where it is declared.
type Local = (Location, Typed);

/// A parameter whose default is still to be evaluated in its declaring body.
type Omitted<'a> = (Location, Type, At<'a>);

/// What the call `at` of a value function comes to, where `scope` follows
/// calls. [`Fault::NotConstant`] for any other. `expected` is the type of its
/// place, which an anonymous function may take its result from (FN-7).
pub(super) fn call(at: At, expected: Option<&Type>, scope: &Scope) -> Result<Typed, Fault> {
    // The signature is not read for a call that is not followed: a size in it
    // may call the function again, with nothing to count that.
    if scope.constants.followed.is_none() {
        return Err(Fault::NotConstant);
    }
    if let Some((function, inputs)) = direct_callee(at) {
        return direct_call(at, (function, inputs), expected, scope);
    }
    if let Some(read) = core_comparison(at, scope) {
        return Ok(read);
    }
    let (mut function, inputs) = Function::called(at, scope).ok_or(Fault::NotConstant)?;
    let ended = function.bind_values(at, inputs, scope)?;
    let result = function
        .type_of(function.body.root(Slot::Result), scope)
        .ok_or(Fault::NotConstant)?;
    if let Some(read) = ended {
        return Ok(passed_on(&read, &result));
    }
    let mut given = function.given(inputs)?;
    invoke(&function, &result, scope, |_, parameter| {
        let ty = function
            .type_of(parameter.annotation, scope)
            .ok_or(Fault::NotConstant)?;
        let read = given
            .next()
            .ok_or(Fault::NotConstant)?
            .1
            .map(|used| held(at.to(used), Some(&ty), scope))
            .transpose()?;
        Ok((ty, read))
    })
}

/// FN-7, UNIT-13: what the direct call `at` of the anonymous function
/// `function` comes to. In an expression that must be a constant that function
/// is a `const fn`. Each argument gives the type that its parameter leaves
/// unwritten, and the call's place the result's. Where neither says one, a
/// `return` in the body has no type here and is not followed. The body sees
/// what its surroundings do (FN-14), and counts in the limits as a declared
/// function's does.
#[inline(never)]
fn direct_call(
    at: At,
    (function, inputs): (At, &[Input]),
    expected: Option<&Type>,
    scope: &Scope,
) -> Result<Typed, Fault> {
    let calls = argument_calls(scope).ok_or(Fault::NotConstant)?;
    let Term::Lambda {
        params,
        result,
        body,
    } = function.term()
    else {
        return Err(Fault::NotConstant);
    };
    Calls::spend(&calls.spent.steps, 1, STEPS)?;
    let result = match result {
        Some(written) => Some(annotated(function, *written, scope)?),
        None => expected
            .filter(|ty| !super::partly_unknown(ty) && !parts::names_parameter(ty))
            .cloned(),
    };
    let mut given = vec![None; params.len()];
    let mut positional = 0..params.len();
    for input in inputs {
        let slot = match &input.role {
            Role::Positional => positional.next(),
            Role::Labelled(label) => named(params, &label.text).map(|(index, _)| index),
            _ => None,
        };
        let place = slot.and_then(|index| given.get_mut(index));
        let Some(place) = place.filter(|place| place.is_none()) else {
            return Err(Fault::NotConstant);
        };
        *place = Some(input.value);
    }
    let mut locals: Vec<Local> = Vec::new();
    for (parameter, used) in params.iter().zip(given) {
        if parameter.policy != Policy::Lambda
            || !matches!(parameter.passing, Passing::Ordinary | Passing::Const)
        {
            return Err(Fault::NotConstant);
        }
        let name = parameter.parameter_name().ok_or(Fault::NotConstant)?;
        let ty = (parameter.annotation)
            .map(|written| annotated(function, written, scope))
            .transpose()?;
        let declared = Location::new(scope.file, name.span);
        let Some(used) = used else {
            // UNIT-8: a parameter written `T?` that is left out is null.
            let Some(ty @ Type::Nullable(_)) = ty else {
                return Err(Fault::NotConstant);
            };
            locals.push((declared, Typed::of(ConstantValue::Null, Some(ty))));
            continue;
        };
        let read = held(at.to(used), ty.as_ref(), scope)?;
        // EXPR-2, LEX-12: each argument is evaluated, read or not.
        if read.failed || read.needs_offset {
            return Ok(Typed {
                needs_offset: read.needs_offset,
                failed: read.failed,
                ..Typed::unevaluated(result)
            });
        }
        if read.ty.is_none() {
            return Err(Fault::NotConstant);
        }
        locals.push((declared, read));
    }
    let root = function.to(*body);
    let nodes = root.body.origin(root.used.at).written_node_count as usize + CALL;
    let outer = calls.spent.nodes.get();
    Calls::spend(&calls.spent.nodes, nodes, NODES)?;
    let read = body_value(root, &locals, result.as_ref(), scope);
    calls.spent.nodes.set(outer);
    read
}

/// The type written at `written`, in the body of `at`, with what `scope` gives
/// the generic parameters in it.
fn annotated(at: At, written: Use, scope: &Scope) -> Result<Type, Fault> {
    let written = (at.owner, at.body, written);
    written_type(written, scope.program, scope.file, scope.constants)
        .and_then(|ty| with_given(ty, scope.arguments, scope))
        .ok_or(Fault::NotConstant)
}

/// OPS-3, OPS-12: `compare_(a, b)` of two known scalars, as `a <=> b` is.
/// Core's candidates for them are native, and have no body to follow.
fn core_comparison(at: At, scope: &Scope) -> Option<Typed> {
    scope.constants.followed.as_ref()?;
    let call = named_call(at, scope)?;
    let declared = &scope.program.modules[call.id.0].declarations[call.id.1];
    if Some(call.id.0) != scope.program.core()
        || declared.kind != DeclarationKind::Operator
        || declared.name != "compare_"
    {
        return None;
    }
    let [left, right] = call.inputs else {
        return None;
    };
    if [left, right]
        .iter()
        .any(|input| input.role != Role::Positional)
    {
        return None;
    }
    let read = |input: &Input| value(at.to(input.value), None, scope).ok();
    super::scalar_outcome(&read(left)?.value, &read(right)?.value, scope)
}

/// Bind the explicit and omitted parameters and charge the same budget
/// whether the call receives written expressions or preselected operands.
fn invoke(
    function: &Function<'_>,
    result: &Type,
    scope: &Scope<'_>,
    mut argument: impl FnMut(usize, &Binder) -> Result<(Type, Option<Typed>), Fault>,
) -> Result<Typed, Fault> {
    let calls = scope
        .constants
        .followed
        .as_ref()
        .ok_or(Fault::NotConstant)?;
    Calls::spend(&calls.spent.steps, 1, STEPS)?;
    let body = function.body;
    let root = At {
        owner: function.owner,
        body,
        used: body.root(Slot::Body).ok_or(Fault::NotConstant)?,
    };
    // EXPR-2, LEX-12: even unused arguments and lets evaluate every
    // element, including a zone whose offset only the run can supply.
    let mut locals: Vec<Local> = Vec::new();
    let mut left_out = Vec::new();
    for (slot, parameter) in body
        .declaration
        .configuration
        .iter()
        .chain(&body.declaration.parameters)
        .enumerate()
    {
        if !matches!(parameter.policy, Policy::Parameter | Policy::Configuration)
            || !matches!(parameter.passing, Passing::Ordinary | Passing::Const)
        {
            return Err(Fault::NotConstant);
        }
        let name = parameter.parameter_name().ok_or(Fault::NotConstant)?;
        let declared = Location::new(function.file, name.span);
        let (ty, given) = argument(slot, parameter)?;
        match given {
            Some(read) => {
                if read.failed || read.needs_offset {
                    return Ok(passed_on(&read, result));
                }
                locals.push((declared, read));
            }
            None => match function.default_at(slot, parameter) {
                Some(default) => left_out.push((declared, ty, default)),
                // UNIT-8: a nullable parameter that is left out is null.
                None if matches!(ty, Type::Nullable(_)) => {
                    locals.push((declared, Typed::of(ConstantValue::Null, Some(ty))));
                }
                None => return Err(Fault::NotConstant),
            },
        }
    }

    // What is read of the function itself, its defaults among it, is read
    // inside the call, and is counted before it is.
    let nodes = left_out
        .iter()
        .map(|(_, _, default)| *default)
        .chain([root])
        .map(|at| at.body.origin(at.used.at).written_node_count as usize)
        .sum::<usize>()
        + CALL;
    let outer = calls.spent.nodes.get();
    Calls::spend(&calls.spent.nodes, nodes, NODES)?;
    let read = evaluated(root, function, (locals, left_out), result, scope);
    calls.spent.nodes.set(outer);
    read
}

/// OPS-12: follow an already selected concrete comparison before typed
/// bodies and defaults have been published. Use the ordinary call budget.
pub(crate) fn selected_comparison(
    program: &Program,
    view: Option<crate::TestCandidateScope>,
    candidate: (usize, usize),
    operator: (usize, usize),
    ty: &Type,
    operands: [&ConstantValue; 2],
) -> Result<ConstantValue, Fault> {
    let constants = Constants {
        followed: Some(Calls::default()),
        ..Constants::default()
    };
    constants.see(view);
    let mut scope = Scope {
        program,
        file: program.modules[candidate.0].files
            [program.modules[candidate.0].declarations[candidate.1].file]
            .file,
        parameter: &|_| None,
        arguments: &[],
        type_packs: &[],
        present: &[],
        constants: &constants,
    };
    let mut function = Function::of(&scope, candidate).ok_or(Fault::NotConstant)?;
    function.interface = Function::of(&scope, operator)
        .ok_or(Fault::NotConstant)?
        .interface;
    scope.file = function.file;
    let Detail::Callable(signature) = &program.modules[candidate.0].details[candidate.1] else {
        return Err(Fault::NotConstant);
    };
    let result = signature.result.as_ref().ok_or(Fault::NotConstant)?;
    // FN-20: the typed evaluator checks expectations. The early reader
    // cannot run this body before those expectations are available.
    if function
        .body
        .roots
        .iter()
        .any(|(slot, _)| matches!(slot, Slot::Expect(_)))
    {
        return Err(Fault::NotConstant);
    }
    let mut operands = operands.into_iter();
    let read = invoke(&function, result, &scope, |slot, _| {
        let parameter = signature.parameters.get(slot).ok_or(Fault::NotConstant)?;
        let value = if !parameter.configuration && !parameter.has_default {
            let value = operands.next().ok_or(Fault::NotConstant)?;
            Some(Typed::of(value.clone(), Some(ty.clone())))
        } else {
            None
        };
        Ok((parameter.ty.clone(), value))
    })?;
    if read.failed {
        return Err(Fault::Failed);
    }
    Ok(read.value)
}

/// EXPR-2, LEX-12: a call can propagate a failure or an offset lookup
/// immediately. An uncomputed argument alone tells us neither, so read
/// the remaining arguments, defaults and selected body before using this.
fn passed_on(read: &Typed, result: &Type) -> Typed {
    Typed {
        needs_offset: read.needs_offset,
        failed: read.failed,
        ..Typed::unevaluated(Some(result.clone()))
    }
}

/// Evaluates the body at `root` of `function`, which gives `result`, with the
/// parameters the call gives and the defaults of those it leaves out.
fn evaluated(
    root: At,
    function: &Function<'_>,
    (mut locals, left_out): (Vec<Local>, Vec<Omitted<'_>>),
    result: &Type,
    scope: &Scope,
) -> Result<Typed, Fault> {
    let generics = function.generic_arguments();
    let generic_type = |at: Location| {
        let generic = function.generics.iter().find(|generic| generic.at == at)?;
        generic.ty.clone()
    };
    let inside = Scope {
        file: function.file,
        parameter: &generic_type,
        arguments: &generics,
        type_packs: &[],
        ..*scope
    };
    // UNIT-8: a default is read where the function is declared.
    for (declared, ty, default) in left_out {
        let declaring = Scope {
            file: scope.program.body_tree.files[default.body.key.file as usize].file,
            ..inside
        };
        let read = match defaulted(default, &ty, &declaring) {
            // GEN-6g: only a type mismatch leaves a nullable parameter
            // its implicit null. An evaluation failure still propagates.
            Err(Fault::Mismatch(_))
                if default.owner != root.owner && matches!(ty, Type::Nullable(_)) =>
            {
                Typed::of(ConstantValue::Null, Some(ty))
            }
            read => read.map_err(unfit)?,
        };
        if read.failed || read.needs_offset {
            return Ok(passed_on(&read, result));
        }
        locals.push((declared, read));
    }
    body_value(root, &locals, Some(result), &inside)
}

/// Follows the body at `root` of a function whose parameters have the values
/// `locals`. `scope` is what the body sees beside them, and `result` the type
/// of what the function gives, where that is known.
fn body_value(
    root: At,
    locals: &[Local],
    result: Option<&Type>,
    scope: &Scope,
) -> Result<Typed, Fault> {
    let given: Vec<(Location, Argument)> = (locals.iter())
        .map(|(at, read)| (*at, constant(read.value.clone())))
        .collect();
    let arguments: Vec<(Location, &Argument)> = (scope.arguments.iter().copied())
        .chain(given.iter().map(|(at, value)| (*at, value)))
        .collect();
    let parameter = |at: Location| {
        locals
            .iter()
            .find(|(declared, _)| *declared == at)
            .map_or_else(|| (scope.parameter)(at), |(_, read)| read.ty.clone())
    };
    let scope = Scope {
        parameter: &parameter,
        arguments: &arguments,
        ..*scope
    };
    let types = (result, result);
    let mut end = region(root, types.0, types.1, &scope)?;
    for (_, given) in locals {
        end = after(&given.value, end, types, &scope)?;
    }
    match end {
        End::Return(read) | End::Tail(read) => fitted(read, result, &scope),
        End::Done(_) => Err(Fault::NotConstant),
        End::Fails => Ok(failure(result)),
    }
}

/// The default `at` of a parameter of the type `ty`.
fn defaulted(at: At, ty: &Type, scope: &Scope) -> Result<Typed, Fault> {
    let Some(calls) = &scope.constants.followed else {
        return Err(Fault::NotConstant);
    };
    let key = (at.owner, at.used);
    if calls.defaults.borrow().contains(&key) {
        return Err(Fault::Reported);
    }
    calls.defaults.borrow_mut().push(key);
    let read = held_with_fault(at, Some(ty), scope);
    calls.defaults.borrow_mut().pop();
    read
}

/// What an `if` read for its value, whose `arms` are at `at`, comes to where
/// `scope` follows calls: the one its guards select. The others are not read
/// here: the typing pass holds each to the type of the place (CTRL-10).
pub(super) fn conditional(
    at: At,
    arms: &[Arm],
    expected: Option<&Type>,
    scope: &Scope,
) -> Result<Typed, Fault> {
    if scope.constants.followed.is_none() {
        return Err(Fault::NotConstant);
    }
    // CTRL-10, NUM-1: even without an outer hint (notably for /),
    // a floating arm gives an integer literal in its sibling that type.
    let float = Type::Scalar(Scalar::F64);
    let expected = expected
        .or_else(|| (super::operand_type(at, scope).ty.as_ref() == Some(&float)).then_some(&float));
    let end = decided(at, arms, (expected, None), scope, &mut |arm| {
        let body = arm.ok_or(Fault::NotConstant)?;
        let end = region(at.to(body), expected, None, scope)?;
        if let End::Tail(read) = &end {
            admitted(read, expected, scope)?;
        }
        Ok(end)
    })?;
    match end {
        End::Tail(read) => Ok(read),
        End::Fails => Ok(failure(expected)),
        End::Done(_) | End::Return(_) => Err(Fault::NotConstant),
    }
}

/// Whether `read` is a value of `expected`, or the fault that it is none.
fn admitted(read: &Typed, expected: Option<&Type>, scope: &Scope) -> Result<(), Fault> {
    if read.invalid_operands {
        return Err(Fault::NotConstant);
    }
    copies(&read.value, scope)?;
    fit(read.clone(), expected, scope.program).map(|_| ())
}

/// Follows an `if` whose `arms` are at `at`: `follow` is given the arm its
/// guards select, or `None` where they select none. Where a guard waits for
/// a generic value parameter it is asked for each way that may go, and what
/// they come to is held as a choice between them.
fn decided(
    at: At,
    arms: &[Arm],
    types: (Option<&Type>, Option<&Type>),
    scope: &Scope,
    follow: &mut dyn FnMut(Option<Use>) -> Result<End, Fault>,
) -> Result<End, Fault> {
    let boolean = Type::Scalar(Scalar::Bool);
    let mut arms = arms.iter();
    while let Some(arm) = arms.next() {
        let guard = match &arm.test {
            // GEN-5, OPS-12: what two known scalars come to, by the candidate
            // selected, decides the way to go on.
            Match::Boolean(guard) => {
                let read = held(at.to(*guard), Some(&boolean), scope)?;
                let read = super::selected_in(read, scope);
                // OPS-2, UNIT-13: two struct constants are compared by their
                // fields, or by the program's `compare_`.
                if super::holds_comparison(&read.value) && argument_calls(scope).is_some() {
                    super::told_in(read, scope)
                } else {
                    read
                }
            }
            Match::Default => return follow(Some(arm.body)),
            _ => return Err(Fault::NotConstant),
        };
        if guard.failed {
            return Ok(End::Fails);
        }
        match guard.value {
            ConstantValue::Bool(true) => {
                if let Some(calls) = &scope.constants.followed {
                    for other in arms {
                        if let Match::Boolean(test) = &other.test {
                            calls.skip(at.to(*test), scope.file);
                        }
                        calls.skip(at.to(other.body), scope.file);
                    }
                }
                return follow(Some(arm.body));
            }
            ConstantValue::Bool(false) => {
                if let Some(calls) = &scope.constants.followed {
                    calls.skip(at.to(arm.body), scope.file);
                }
            }
            // Nothing is selected while the declarations are read. What the
            // function gives waits with its guard, and is read again then.
            guard if super::has_deferred_type_query(&guard) => {
                let waiting = |ty: &Type| Typed::of(guard.clone(), Some(ty.clone()));
                return match types {
                    (_, Some(result)) => Ok(End::Return(waiting(result))),
                    (Some(expected), None) => Ok(End::Tail(waiting(expected))),
                    _ => {
                        // Noted for `waits_for_declarations`.
                        let _ = argument_calls(scope);
                        Err(Fault::NotConstant)
                    }
                };
            }
            guard if symbolic(&guard) && worked_out(&guard) => {
                if let Some(calls) = &scope.constants.followed {
                    Calls::spend(&calls.spent.steps, 1, STEPS)?;
                }
                let then = follow(Some(arm.body))?;
                let otherwise = decided(at, arms.as_slice(), types, scope, follow)?;
                return joined(guard, (then, otherwise), types, scope);
            }
            _ => return Err(Fault::NotConstant),
        }
    }
    follow(None)
}

/// The two ways an `if` whose `guard` waits for an instance may end, as one.
/// `expected` is the type of the region's own value, and `result` what the
/// function gives, both known where a value the region ends with is the
/// function's.
fn joined(
    guard: ConstantValue,
    ends: (End, End),
    (expected, result): (Option<&Type>, Option<&Type>),
    scope: &Scope,
) -> Result<End, Fault> {
    let falls = |end: &End| matches!(end, End::Tail(_) | End::Done(_));
    let returned = expected.is_some() && result.is_some() || !falls(&ends.0) && !falls(&ends.1);
    if matches!(ends, (End::Fails, End::Fails)) {
        // The guard may fail too, and nothing else it says is read.
        return Ok(End::Fails);
    }
    if !returned && matches!(ends, (End::Return(_), _) | (_, End::Return(_))) {
        return Err(Fault::NotConstant);
    }
    if expected.is_none() && result.is_some() && !returned {
        // A statement's own value is dropped, and what it evaluates is not.
        let (then, otherwise) = (dropped(ends.0, scope)?, dropped(ends.1, scope)?);
        let nothing = |owed: &ConstantValue| matches!(owed, ConstantValue::Bool(true));
        return Ok(End::Done(if nothing(&then) && nothing(&otherwise) {
            owing(&guard, then, scope)?
        } else {
            ConstantValue::Choice(Box::new([guard, then, otherwise]))
        }));
    }
    let ty = if returned { result } else { expected };
    let read = |end: End| match end {
        End::Return(read) | End::Tail(read) => fitted(read, ty, scope).map(Some),
        End::Done(_) => Err(Fault::NotConstant),
        End::Fails => Ok(None),
    };
    let (then, otherwise) = (read(ends.0)?, read(ends.1)?);
    let own = |read: &Option<Typed>| read.as_ref().and_then(|read| read.ty.clone());
    let (left, right) = (own(&then), own(&otherwise));
    let ty = match (left, right) {
        (Some(left), Some(right)) if left == right => left,
        (Some(ty), None) if otherwise.is_none() => ty,
        (None, Some(ty)) if then.is_none() => ty,
        _ => return Err(Fault::NotConstant),
    };
    let needs_offset = then.iter().chain(&otherwise).any(|read| read.needs_offset);
    let kept = |read: Option<Typed>| match read {
        Some(read) if !read.failed => match read.value {
            ConstantValue::Unevaluated => Err(Fault::NotConstant),
            value => copies(&value, scope).map(|()| value),
        },
        _ => Ok(failing()),
    };
    let choice = ConstantValue::Choice(Box::new([guard, kept(then)?, kept(otherwise)?]));
    let read = Typed {
        needs_offset,
        ..Typed::of(choice, Some(ty))
    };
    Ok(if returned {
        End::Return(read)
    } else {
        End::Tail(read)
    })
}

/// Follows the region at `at`, whose own value has the type `expected`.
/// `result` is the type the enclosing function gives, and `None` where a
/// `return` leaves no function that is followed.
fn region(
    at: At,
    expected: Option<&Type>,
    result: Option<&Type>,
    scope: &Scope,
) -> Result<End, Fault> {
    let at = at.own();
    match at.term() {
        Term::Region { steps, tail } => statements(at, steps, *tail, (expected, result), scope),
        _ => last(at, expected, result, scope),
    }
}

/// Follows `steps` of the region `at` in order, and then its `tail`.
fn statements(
    at: At,
    steps: &[Use],
    tail: Option<Use>,
    (expected, result): (Option<&Type>, Option<&Type>),
    scope: &Scope,
) -> Result<End, Fault> {
    if let [step, rest @ ..] = steps {
        let step = at.to(*step).own();
        match step.term() {
            Term::Bind { binder } if binder.policy == Policy::Let => {
                let name = binder.parameter_name().ok_or(Fault::NotConstant)?;
                let initial = default_of(at.body, binder).ok_or(Fault::NotConstant)?;
                let written = (binder.annotation)
                    .map(|written| annotated(at, written, scope))
                    .transpose()?;
                let read = held(at.to(initial), written.as_ref(), scope)?;
                if read.failed {
                    return Ok(End::Fails);
                }
                if read.needs_offset {
                    return Err(Fault::NotConstant);
                }
                let declared = Location::new(scope.file, name.span);
                let ty = read.ty;
                let owed = read.value.clone();
                let local = constant(read.value);
                let mut arguments = scope.arguments.to_vec();
                arguments.push((declared, &local));
                let parameter = |at: Location| {
                    if at == declared {
                        ty.clone()
                    } else {
                        (scope.parameter)(at)
                    }
                };
                let inner = Scope {
                    parameter: &parameter,
                    arguments: &arguments,
                    ..*scope
                };
                let end = statements(at, rest, tail, (expected, result), &inner)?;
                return after(&owed, end, (expected, result), scope);
            }
            Term::Leave { .. } => return last(step, None, result, scope),
            Term::Select {
                subject: None,
                arms,
            } => {
                return decided(step, arms, (expected, result), scope, &mut |arm| {
                    let mut owed = ConstantValue::Bool(true);
                    if let Some(body) = arm {
                        match region(at.to(body), None, result, scope)? {
                            End::Tail(read) if read.failed => return Ok(End::Fails),
                            end @ (End::Tail(_) | End::Done(_)) => owed = dropped(end, scope)?,
                            end => return Ok(end),
                        }
                    }
                    let end = statements(at, rest, tail, (expected, result), scope)?;
                    after(&owed, end, (expected, result), scope)
                });
            }
            _ => return Err(Fault::NotConstant),
        }
    }
    match tail {
        Some(tail) => last(at.to(tail_expression(at, tail)), expected, result, scope),
        None => Ok(End::Done(ConstantValue::Bool(true))),
    }
}

/// The expression of the `tail` of a region at `at`: a block's last one is
/// written as a statement.
pub(super) fn tail_expression(at: At, tail: Use) -> Use {
    Use {
        at: at.body.term_site(tail.term),
        ..tail
    }
}

/// Follows the last part of a region: a `return`, an `if` that may hold one,
/// or the region's value.
fn last(
    at: At,
    expected: Option<&Type>,
    result: Option<&Type>,
    scope: &Scope,
) -> Result<End, Fault> {
    // GEN-14: `count<T>(n)` is written as two comparisons are.
    match parts::constructor(at.own()).own().term() {
        // FN-7: it leaves the function that is followed, a declared one or an
        // anonymous one called in place: no body inside another is entered here.
        Term::Leave {
            value: Some(given), ..
        } if result.is_some() => Ok(End::Return(given_by(at.to(*given), result, scope)?)),
        Term::Leave { .. } => Err(Fault::NotConstant),
        Term::Select {
            subject: None,
            arms,
        } if result.is_some() => {
            decided(at, arms, (expected, result), scope, &mut |arm| match arm {
                Some(body) => region(at.to(body), expected, result, scope),
                None => Ok(End::Done(ConstantValue::Bool(true))),
            })
        }
        _ => Ok(End::Tail(given_by(at, expected, scope)?)),
    }
}

/// The value at `at` that a region ends with. EXPR-9: in a function that is
/// followed, braces that repeat a member or a key with what this call gives
/// fail (ERR-9). The function itself is right, and is not reported.
fn given_by(at: At, expected: Option<&Type>, scope: &Scope) -> Result<Typed, Fault> {
    let calls = scope.constants.followed.as_ref();
    match value(at, expected, scope) {
        Err(Fault::Duplicate { .. }) if calls.is_some_and(|calls| calls.spent.nodes.get() > 0) => {
            Ok(failure(expected))
        }
        read => read,
    }
}

/// The expression `at` as a value of `expected`, its place's type. Braces
/// that repeat a member or a key fail ([`given_by`]).
fn held(at: At, expected: Option<&Type>, scope: &Scope) -> Result<Typed, Fault> {
    held_with_fault(at, expected, scope).map_err(unfit)
}

/// GEN-6g: keep a mismatch distinct until a caller has decided whether
/// the operator's default applies.
fn held_with_fault(at: At, expected: Option<&Type>, scope: &Scope) -> Result<Typed, Fault> {
    let read = match value(at, expected, scope) {
        Err(Fault::Duplicate { .. }) => failure(expected),
        read => read?,
    };
    fit_with_fault(read, expected, scope)
}

/// `read` as a value of `expected`, which it keeps as its type (EXPR-5).
fn fitted(read: Typed, expected: Option<&Type>, scope: &Scope) -> Result<Typed, Fault> {
    fit_with_fault(read, expected, scope).map_err(unfit)
}

fn fit_with_fault(read: Typed, expected: Option<&Type>, scope: &Scope) -> Result<Typed, Fault> {
    let read = read.read_at(expected);
    if read.failed {
        return Ok(failure(expected));
    }
    match expected {
        Some(expected) => placed(read, expected, scope),
        None => Ok(read),
    }
}

/// A value of another type than its place's makes this no constant that is
/// followed. What the program reports itself stays that.
fn unfit(fault: Fault) -> Fault {
    match fault {
        Fault::Reported | Fault::Failed => fault,
        _ => Fault::NotConstant,
    }
}

/// `value` as the generic argument a scope gives a name.
fn constant(value: ConstantValue) -> Argument {
    Argument::Constant(Constant {
        text: String::new(),
        value,
    })
}
