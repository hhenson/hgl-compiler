//! Reads written dense and timed traces (TST-5, TST-7) during the
//! expression typing pass ([`super::expressions`]).

use super::fit::{open, whole};
use super::held::signal_cell;
use super::operands::{SourceOperands, written_null};
use super::{SourceUse, Typer};
use crate::body::terms::Operand;
use crate::hir::{self, Expr, ExprKind, Publication, Value, ValueCategory};
use crate::types::{ConstantValue, NamedKind, Scalar, TraceStyle, Type};
use crate::{codes, error};
use easy_ext::ext;
use hgl_diagnostics::Category;

impl Typer<'_> {
    /// A trace written out where one is expected: `[7, _, 9]`, dense,
    /// or `[0s: 7, 2s: 9]`, timed. `cell` is what a cell is to be.
    ///
    /// TST-5: "Each cell is one cycle's publication". TST-7: "Timed
    /// entries use duration offsets from run start or absolute datetime
    /// keys. Keys strictly increase; no `_` occurs in timed traces."
    pub(super) fn trace(&mut self, items: &[SourceUse], cell: &Type) -> (ExprKind, Type) {
        let timed = items.iter().any(|item| item.direct() && item.view().pair());
        let mut cells = Vec::new();
        // The kind of key a timed trace has, and its last constant key.
        let mut key: Option<Scalar> = None;
        let mut last: Option<i128> = None;
        for item in items {
            let (time, value) = if timed {
                // A value among pairs has been reported by the parser.
                let (Some(time), Some(value)) =
                    (item.operand(Operand::Key), item.operand(Operand::Value))
                else {
                    continue;
                };
                if !item.direct() || !item.view().pair() {
                    continue;
                }
                (Some(time), value)
            } else {
                (None, item.clone())
            };
            let time = time.and_then(|time| self.trace_time(&time, &mut key, &mut last));
            let reported = self.results.diagnostics.len();
            let value = if value.hole() {
                if timed {
                    self.placeholder(
                        &value,
                        "a timed trace has no `_`: it lists each publication with its time",
                        "TST-7",
                    );
                }
                None
            } else if signal_cell(cell) {
                Some((self.tick(&value), Publication::Whole))
            } else {
                // TST-5: "For a nullable scalar it is the optional that
                // holds what was published: a cell written as a value
                // is that value, and one written `null` a published
                // null". A cell written `null`, in parentheses or not,
                // is that delta. Read another nullable cell as a
                // publication so its whole type constrains inference
                // before considering the delta form (TIME-7, GEN-2).
                let optional = matches!(
                    cell,
                    Type::Delta(of)
                        if matches!(**of, Type::Nullable(_))
                            || matches!(
                                &**of,
                                Type::Atomic(inner) if matches!(**inner, Type::Nullable(_))
                            )
                );
                if optional && written_null(&value) {
                    Some((
                        Expr {
                            kind: ExprKind::Literal(Value::Null),
                            ty: cell.clone(),
                            at: value.at(),
                            category: ValueCategory::Unsettled,
                            widened: false,
                        },
                        Publication::Whole,
                    ))
                } else if let Type::Delta(of) = cell
                    && matches!(
                        **of,
                        Type::Nullable(_)
                            | Type::Atomic(_)
                            | Type::List { .. }
                            | Type::Set(_)
                            | Type::Dict { .. }
                            | Type::Tuple(_)
                            | Type::Named {
                                kind: NamedKind::Struct,
                                ..
                            }
                    )
                {
                    // TST-5: "Each cell is one cycle's publication,
                    // written as a `return` is (TIME-7) ... a T,
                    // published whole, or a `delta<T>` (TYPE-16),
                    // published as that change. A list, a tuple, a
                    // struct and a dictionary are each written either
                    // way". As a `return` is: "a value that is a T is
                    // published whole", and one that is no T and is a
                    // `delta<T>` as that change. So a tuple written
                    // `(2, null)` of a `tuple<i64, i64?>` is the whole
                    // tuple, its null a published null, and `(null, 3)`
                    // of a `tuple<i64, i64>` its delta.
                    Some(self.published(&value, of, "a cell of the trace"))
                } else {
                    let read = self.expression(&value, Some(cell));
                    Some((
                        self.fit(read, cell, "a cell of the trace"),
                        Publication::Whole,
                    ))
                }
            };
            let (value, publication) = match value {
                Some((value, publication)) => (Some(value), publication),
                None => (None, Publication::Whole),
            };
            if let Some(value) = &value
                && self.results.diagnostics.len() == reported
            {
                self.check_trace_data(value, "a trace cell", "TST-5");
            }
            cells.push(hir::Cell {
                time,
                value,
                publication,
            });
        }
        let cell = trace_cell_type(cell, &cells);
        let style = if timed {
            Some(TraceStyle::Timed(key.unwrap_or(Scalar::Duration)))
        } else if items.is_empty() {
            None
        } else {
            Some(TraceStyle::Dense)
        };
        let ty = Type::Trace {
            cell: Box::new(cell),
            style,
        };
        (ExprKind::Trace(cells), ty)
    }

    /// The key of a timed trace's entry: "duration offsets from run
    /// start or absolute datetime keys. Keys strictly increase" (TST-7).
    /// `key` is the kind the trace's keys have so far, and `last` its
    /// last constant key.
    fn trace_time(
        &mut self,
        node: &SourceUse,
        key: &mut Option<Scalar>,
        last: &mut Option<i128>,
    ) -> Option<Expr> {
        if node.hole() {
            self.placeholder(
                node,
                "a timed trace has no `_`: each entry has the time it is published at",
                "TST-7",
            );
            return None;
        }
        let reported = self.results.diagnostics.len();
        let time = self.expression(node, None);
        if self.results.diagnostics.len() == reported
            && !self.check_trace_data(&time, "a trace key", "TST-7")
        {
            return None;
        }
        match &time.ty {
            Type::Scalar(scalar @ (Scalar::Duration | Scalar::Datetime)) => match key {
                Some(first) if first != scalar => {
                    self.results.diagnostics.emit(error(
                        Category::Type,
                        codes::TYPE_MISMATCH,
                        time.at,
                        format!(
                            "this key is a `{}`, and the trace's keys before it are `{}`: a \
                             timed trace's keys are all durations or all datetimes",
                            time.ty,
                            Type::Scalar(*first)
                        ),
                        "TST-7",
                    ));
                }
                Some(_) => {}
                None => *key = Some(*scalar),
            },
            ty if !open(ty) => {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::TYPE_MISMATCH,
                    time.at,
                    format!(
                        "this is `{ty}`, and a timed trace's key is a `duration` from the \
                         run's start or a `datetime`"
                    ),
                    "TST-7",
                ));
            }
            _ => {}
        }
        // TST-7: "Keys strictly increase". Compare absolute keys by their
        // UTC instant (TYPE-2), using the same normalization as constants.
        // A mixed key type is already reported above and has no order here.
        let now = match self.computed_constant(node, None) {
            Ok(ConstantValue::Duration(now)) if *key == Some(Scalar::Duration) => {
                Some(i128::from(now))
            }
            Ok(ConstantValue::Temporal(parts))
                if *key == Some(Scalar::Datetime) && time.ty == Type::Scalar(Scalar::Datetime) =>
            {
                crate::constant::instant(&parts)
            }
            _ => None,
        };
        if let Some(now) = now {
            if last.is_some_and(|before| now <= before) {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::TRACE_KEY_ORDER,
                    time.at,
                    "this key is not after the one before it: a timed trace's keys \
                         strictly increase"
                        .to_string(),
                    "TST-7",
                ));
            }
            *last = Some(now);
        }
        Some(time)
    }

    /// Trace data must be available before replay starts (TST-5, TST-7).
    fn check_trace_data(&mut self, value: &Expr, place: &str, rule: &'static str) -> bool {
        if self.category(value) != ValueCategory::Connection {
            return true;
        }
        self.results.diagnostics.emit(error(
            Category::Phase,
            codes::CONNECTION_AS_CONSTANT,
            value.at,
            format!("{place} must be known before replay, and this is a connection"),
            rule,
        ));
        false
    }

    /// Reports a `_` where none stands (EXPR-8, TST-7).
    pub(super) fn placeholder(&mut self, hole: &SourceUse, message: &str, rule: &'static str) {
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TRACE_PLACEHOLDER,
            hole.at(),
            message.to_string(),
            rule,
        ));
    }
}

/// TST-5: infer a trace's cell type only when its place leaves it open.
fn trace_cell_type(cell: &Type, cells: &[hir::Cell]) -> Type {
    // Where the place does not say what a cell is, the cells do:
    // the one type they have, `f64` when some are `i64` and some
    // `f64` (NUM-1). A cell whose own type keeps a part open says
    // nothing of the one type, so an empty dictionary cell first is
    // no evidence for a later one's member type. A dictionary whose
    // place keeps a part of its type open is such a place: a generic
    // target's dictionary supplies the parameter's member type from
    // its entries (#838).
    // An `any` cell already has a type: each publication is boxed on its own.
    let infer_cell = matches!(cell, Type::Unknown | Type::Dict { .. }) && !whole(cell);
    if infer_cell {
        let known: Vec<&Type> = cells
            .iter()
            .filter_map(|cell| cell.value.as_ref())
            .map(|value| &value.ty)
            .filter(|ty| whole(ty))
            .collect();
        let numbers = |ty: &Type| matches!(ty, Type::Scalar(Scalar::I64 | Scalar::F64));
        match known.first() {
            Some(_)
                if known.iter().all(|ty| numbers(ty))
                    && known.iter().any(|ty| **ty == Type::Scalar(Scalar::F64)) =>
            {
                Type::Scalar(Scalar::F64)
            }
            Some(&first) => first.clone(),
            None => cell.clone(),
        }
    } else {
        cell.clone()
    }
}

/// The parts of a written trace.
#[ext(TraceSource)]
impl SourceUse {
    /// TST-7: an absent publication.
    pub(super) fn hole(&self) -> bool {
        self.view().is_placeholder()
    }
}
