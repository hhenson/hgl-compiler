//! Place a contextual read at the producer, consumer or a separate step
//! in the graph (ERR-4, ERR-12, ERR-15).

use super::{Builder, Held, Operand, Unwritten, Wired, reader_inner};
use crate::selection::{Output, Step, bind_expression};
use hgl_analyser::hir::{BinaryOperator, ErrorPart, Expr, ExprKind, Raise, Value};
use hgl_analyser::{Detail, NamedKind, Phase, Scalar, TestCandidateScope, Type};
use hgl_diagnostics::Location;

/// The operation on a payload, without the connection it comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadKind {
    /// ERR-15: fail on the error outcome.
    Raised(Raise),
    /// ERR-15: give null for the error outcome.
    OrNull,
    /// ERR-12: require a present value.
    NullRead(Raise),
    /// GEN-6: publish a success.
    Tagged,
    /// ERR-4: project an error or context member.
    Part(ErrorPart),
    /// NATIVE-6: read the property of a native value at this position, or
    /// the one of a `bytes` (TYPE-24).
    Property(usize),
    /// ERR-12: a guard proved this local present.
    Present,
    /// OPS-2: equality (true) or inequality, with null or a second input.
    Compare(bool),
    /// ERR-3: `is_ok` (true) or `is_err` of a whole result. It grants no
    /// payload fact.
    TagTest(bool),
}

/// One operation, including both endpoint types and source positions.
#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    /// The operation the analyser selected.
    pub kind: ReadKind,
    /// The physical type before the operation.
    pub input: Type,
    /// The source of the input.
    pub input_at: Location,
    /// The payload after this read.
    pub ty: Type,
    /// Where a failure is reported.
    pub at: Location,
    /// For [`ReadKind::Compare`], the test candidates in view where the
    /// comparison is written (TST-1): what `==` of the payload selects is
    /// recorded for them (OPS-2).
    pub test_candidates: Option<TestCandidateScope>,
}

impl Read {
    pub(super) fn new(value: &Expr, input: &Expr, kind: ReadKind) -> Self {
        Self {
            kind,
            input: input.ty.clone(),
            input_at: input.at,
            ty: value.ty.clone(),
            at: value.at,
            test_candidates: match value.kind {
                ExprKind::Binary {
                    test_candidates, ..
                } => test_candidates,
                _ => None,
            },
        }
    }
}

/// ERR-12, ERR-15: watch up to the outermost required read even if a
/// handler does not otherwise use the input.
pub fn watches_failure(reads: &[Read]) -> Option<&[Read]> {
    let end = reads.iter().rposition(|r| {
        matches!(
            r.kind,
            ReadKind::Raised(Raise::Reader) | ReadKind::NullRead(Raise::Reader)
        )
    })?;
    Some(&reads[..=end])
}

pub(super) fn reader_chain(mut value: &Expr) -> Vec<Read> {
    let mut chain = Vec::new();
    while let Some(inner) = reader_inner(value) {
        let kind = match value.kind {
            ExprKind::Raised { raise, .. } => ReadKind::Raised(raise),
            ExprKind::NullRead { raise, .. } => ReadKind::NullRead(raise),
            ExprKind::OrNull { .. } => ReadKind::OrNull,
            _ => unreachable!("reader_inner identifies a contextual read"),
        };
        chain.push(Read::new(value, inner, kind));
        value = inner;
    }
    chain.reverse();
    chain
}

impl Builder<'_, '_> {
    pub(super) fn refined(&mut self, value: &Expr, local: usize, ty: &Type) -> Operand {
        let of = Operand::Local { local };
        let read = Read {
            kind: ReadKind::Present,
            input: ty.clone(),
            input_at: value.at,
            ty: value.ty.clone(),
            at: value.at,
            test_candidates: None,
        };
        self.push(
            value.at,
            Wired::Read {
                of: Ok(of),
                reads: vec![read],
                other: None,
            },
            &value.ty,
            false,
        )
    }

    pub(super) fn read(&mut self, value: &Expr) -> Option<Result<Operand, Unwritten>> {
        let (input, kind) = match &value.kind {
            ExprKind::Raised { result, raise } => (&**result, ReadKind::Raised(*raise)),
            ExprKind::OrNull { result, .. } => (&**result, ReadKind::OrNull),
            ExprKind::Tagged {
                success: true,
                payload,
            } => (&**payload, ReadKind::Tagged),
            ExprKind::NullRead { value, raise, .. } => (&**value, ReadKind::NullRead(*raise)),
            // ERR-3, FN-6: a tag test of a connection reads its tag.
            ExprKind::TagTest { success, value } if value.is_connection() => {
                (&**value, ReadKind::TagTest(*success))
            }
            // NATIVE-6, FN-6: a property is no child endpoint of a native
            // value, so a node reads it as an ordinary value.
            ExprKind::Field { member, .. } if value.is_connection() => {
                (property(value)?, ReadKind::Property(*member))
            }
            ExprKind::ErrorPart { .. } if value.is_connection() => {
                let mut reads = Vec::new();
                let mut inner = value;
                loop {
                    let (operand, kind) = match &inner.kind {
                        ExprKind::ErrorPart { base, part } => (base, ReadKind::Part(*part)),
                        ExprKind::NullRead { value, raise, .. } => {
                            (value, ReadKind::NullRead(*raise))
                        }
                        _ => break,
                    };
                    reads.push(Read::new(inner, operand, kind));
                    inner = operand;
                }
                reads.reverse();
                return Some(Ok(self.read_step(value, inner, reads, None)));
            }
            ExprKind::Binary {
                operator: op @ (BinaryOperator::Equal | BinaryOperator::NotEqual),
                left,
                right,
                ..
            } => {
                let (input, other) = if let Some((tested, _)) = null_test(value) {
                    (tested, None)
                } else if left.ty == right.ty && right.is_connection() {
                    (&**left, Some(&**right))
                } else {
                    return None;
                };
                // TYPE-14, TYPE-15: a nullable is held whole, so any is
                // compared with null, and one of a scalar or a tuple with
                // another; the target says whether it writes the payload.
                if !input.is_connection() || !compared(&input.ty, other.is_some()) {
                    return None;
                }
                return Some(Ok(self.read_step(
                    value,
                    input,
                    vec![Read::new(
                        value,
                        input,
                        ReadKind::Compare(*op == BinaryOperator::Equal),
                    )],
                    other,
                )));
            }
            _ => return None,
        };
        let read = Read::new(value, input, kind);
        // ERR-15: a producer with an evaluation of its own publishes the
        // requested form. A graph or a reference needs a separate node.
        if matches!(
            value.kind,
            ExprKind::Raised {
                raise: Raise::CallNode,
                ..
            } | ExprKind::OrNull { reader: false, .. }
        ) {
            if input.is_lifted() {
                return Some(self.lift(input, &[], &[], Some(&value.ty), Some(value)));
            }
            if let ExprKind::Call { callee, .. } = &input.kind
                && let Some((module, index)) = callee.declaration()
            {
                let unit = &self.site.program.modules[module];
                if unit.phases.get(index).copied().flatten() == Some(Phase::Node)
                    && matches!(unit.details.get(index),Some(Detail::Callable(signature)) if !signature.reference)
                {
                    return Some(self.call(input, Held::default()).map(|operand| {
                        if let Operand::Temp { name } = operand
                            && let Step::Wire(wire) = &mut self.steps[name.0 as usize]
                            && let Wired::Call { call } = &mut wire.what
                        {
                            call.publishes.push(read);
                            wire.gives = Some(Output::Value {
                                name,
                                ty: value.ty.clone(),
                            });
                        }
                        operand
                    }));
                }
            }
        }
        Some(Ok(self.read_step(value, input, vec![read], None)))
    }

    fn read_step(
        &mut self,
        value: &Expr,
        input: &Expr,
        reads: Vec<Read>,
        other: Option<&Expr>,
    ) -> Operand {
        // ERR-12, OPS-2: a refused operand still has a reader. Preserve
        // each input so its diagnostic precedes the reader's own checks.
        let of = self.port(input);
        let other = other.map(|right| {
            // EXPR-2: the left operand is evaluated first.
            if of.is_ok() {
                bind_expression(&mut self.bound, input);
            }
            self.port(right)
        });
        self.push(value.at, Wired::Read { of, reads, other }, &value.ty, false)
    }
}

/// The value that `value` reads a part of which is no child of it, where it
/// does: a property of a native value (NATIVE-6) or of a `bytes` (TYPE-24), and
/// an element of a `str` or a `bytes` (EXPR-7).
pub fn property(value: &Expr) -> Option<&Expr> {
    match &value.kind {
        ExprKind::Index { base, .. }
            if matches!(base.ty, Type::Scalar(Scalar::Str | Scalar::Bytes)) =>
        {
            Some(base)
        }
        ExprKind::Field { base, .. }
            if matches!(
                base.ty,
                Type::Named {
                    kind: NamedKind::Native,
                    ..
                } | Type::Scalar(Scalar::Bytes)
            ) =>
        {
            Some(base)
        }
        _ => None,
    }
}

/// True where a connection of `ty` is compared by one reader: a nullable with
/// null, and, where it has `another` connection beside it, one of a scalar or
/// a tuple (OPS-2).
fn compared(ty: &Type, another: bool) -> bool {
    let Type::Nullable(payload) = ty else {
        return false;
    };
    match **payload {
        Type::Scalar(_) | Type::Tuple(_) => true,
        Type::Error | Type::Result { .. } | Type::Named { .. } => !another,
        _ => false,
    }
}

/// The operand compared with null and whether the test is for equality.
pub fn null_test(value: &Expr) -> Option<(&Expr, bool)> {
    let ExprKind::Binary {
        operator: operator @ (BinaryOperator::Equal | BinaryOperator::NotEqual),
        left,
        right,
        ..
    } = &value.kind
    else {
        return None;
    };
    let null = |side: &Expr| matches!(side.kind, ExprKind::Literal(Value::Null));
    let tested = match (null(left), null(right)) {
        (true, false) => right,
        (false, true) => left,
        _ => return None,
    };
    Some((tested, *operator == BinaryOperator::Equal))
}
