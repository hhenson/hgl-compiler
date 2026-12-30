//! A call of core's `format` as value code (FMT-1 to FMT-5): what it
//! evaluates, and what it writes of that.
//!
//! The analyser has read and checked the pattern (FMT-3), so a program reads
//! none as it runs. The call stays a typed leaf ([`super::ValueKind::Typed`]).
//! The plan stands beside it in [`Value::format`], for a target that reads no
//! typed expression.

use super::{Pending, Value, Values, locals};
use crate::Lowered;
use crate::calls::runtime_arguments;
use crate::copies::Copies;
use crate::nodes::Local;
use crate::wire::Lifted;
use hgl_analyser::formatting::{self, Piece};
use hgl_analyser::hir::{Expr, ExprKind, Stmt};

/// A checked call of `format`.
#[derive(Debug, Clone)]
pub struct Format {
    /// The pattern, as the compiler read it.
    pub pattern: String,
    /// What the call evaluates, in the order written (EXPR-2). The pattern is
    /// none of them. An option that is left out only says what an endpoint or a
    /// `Marked<T>` writes (FMT-7, FMT-9), and is not here.
    pub arguments: Vec<FormatArgument>,
    /// What the text is made of, in order.
    pub parts: Vec<FormatPart>,
}

/// One evaluated argument of a `format` call.
#[derive(Debug, Clone)]
pub struct FormatArgument {
    /// Its position among the arguments that the call writes.
    pub written: usize,
    /// What is evaluated, once, however many places name it.
    pub value: Value,
}

/// One piece of a pattern (FMT-2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatPart {
    /// Literal text, a doubled brace already made one.
    Text(String),
    /// A place that an argument fills.
    Field {
        /// The position in [`Format::arguments`].
        argument: usize,
        /// What stands after the `:`, or nothing (FMT-4).
        specifier: String,
    },
    /// `{wall_time}` or `{engine_time}`, which no argument fills (FMT-9).
    Clock(String),
}

impl Values<'_> {
    /// The plan of `whole`. `None` where it is no call of `format`, and where
    /// the compiler has not read its pattern.
    pub(super) fn format(&self, whole: &Expr) -> Option<Format> {
        let ExprKind::Call {
            callee,
            arguments,
            text: Some(text),
            ..
        } = &whole.kind
        else {
            return None;
        };
        let renderer = formatting::renderer(self.program, callee)?;
        let pattern = formatting::argument(renderer.signature, arguments, "fmt_str")?;
        let places = formatting::places(&text.pattern).ok()?;
        // Those are for the first call that the target itself lowers, and
        // no call inside this one is that.
        let pending = self.calls.pending;
        let (selected, updating) = (pending.selected.take(), pending.updating.take());
        let evaluated: Vec<_> = runtime_arguments(arguments)
            .filter(|(_, argument)| !std::ptr::eq(*argument, pattern))
            .map(|(written, argument)| FormatArgument {
                written,
                value: self.value(&argument.value),
            })
            .collect();
        pending.selected.set(selected);
        pending.updating.set(updating);

        let mut next = 0;
        let mut parts = Vec::with_capacity(places.len());
        for piece in places {
            parts.push(match piece {
                Piece::Text(text) => FormatPart::Text(text.to_owned()),
                Piece::Place(place) if matches!(place.name, "wall_time" | "engine_time") => {
                    FormatPart::Clock(place.name.to_owned())
                }
                Piece::Place(place) => {
                    let position = next;
                    next += usize::from(place.name.is_empty());
                    let written = formatting::argument_index(arguments, place.name, position)?;
                    FormatPart::Field {
                        argument: evaluated
                            .iter()
                            .position(|argument| argument.written == written)?,
                        specifier: place.specifier.to_owned(),
                    }
                }
            });
        }
        Some(Format {
            pattern: text.pattern.clone(),
            arguments: evaluated,
            parts,
        })
    }
}

impl Lifted {
    /// FMT-6, FN-6: the call of `format` that this node evaluates, with the
    /// locals it reads. They are in the order of
    /// [`Call::evaluation_order`](crate::wire::Call::evaluation_order). `None`
    /// for any other call.
    pub fn formatted(&self, lowered: &Lowered) -> Option<(Vec<Local>, Value)> {
        let [
            Stmt::Return {
                value: Some(call), ..
            },
        ] = self.body.statements.as_slice()
        else {
            return None;
        };
        if !matches!(call.kind, ExprKind::Call { text: Some(_), .. }) {
            return None;
        }
        let copies = Copies::of(lowered.program, &self.body);
        let pending = Pending::default();
        let values = Values::settled(
            lowered.program,
            &self.body,
            &lowered.instances,
            &lowered.operations,
            &copies,
            &pending,
        );
        let value = values.value(call);
        value.format.is_some().then(|| (locals(&self.body), value))
    }
}
