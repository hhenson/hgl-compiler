//! A call of core's `format` as value code (FMT-1 to FMT-9): what it
//! evaluates, and what it writes of that.
//!
//! The analyser has read and checked the pattern (FMT-3), so a program reads
//! none as it runs. Both writers read [`Value::format`].

use super::{Pending, Value, Values, locals};
use crate::Lowered;
use crate::calls::{LeftOut, left_out, runtime_arguments};
use crate::copies::Copies;
use crate::nodes::Local;
use crate::wire::Lifted;
use hgl_analyser::Type;
use hgl_analyser::formatting::{self, Piece};
use hgl_analyser::hir::{Body, Expr, ExprKind, LocalId, Stmt};
use hgl_diagnostics::Location;

/// What remains of a renderer whose arguments could not be bound.
#[derive(Debug, Clone, Copy)]
pub struct FormatFailure {
    /// The diagnostic to report during emission.
    pub reason: FormatError,
    /// CTRL-10. A dropped argument contains a return from the enclosing body.
    pub exits: bool,
}

/// Why a renderer has no checked plan, for diagnostics during emission.
#[derive(Debug, Clone, Copy)]
pub enum FormatError {
    /// FMT-2. No pattern argument.
    Missing,
    /// FMT-3. The pattern is still unknown.
    Unknown(Location),
    /// FMT-2. Unchecked braces.
    Pattern(Location),
    /// FMT-4. A place has no input.
    Place(Location),
    /// FMT-8. No supplied or default absence text.
    NotValid,
    /// FMT-8. No supplied or default prefix.
    Ticked,
}

/// FMT-7, FMT-9. Where the renderer gets an option's text.
#[derive(Debug, Clone)]
pub enum FormatOption {
    /// Index in [`Format::arguments`].
    Given(usize),
    /// UNIT-7. The default in its declaration's scope.
    Default(Box<(Body, Value)>),
}

/// FMT-7, FMT-9. Where validity and tick information come from.
#[derive(Debug, Clone)]
pub enum FormatInput {
    /// Format the entire argument.
    Whole,
    /// Borrow an endpoint and read its payload when valid.
    Endpoint(Type),
    /// Read the fields of a core `Marked<T>`.
    Marked(Type),
}

/// FMT-5. Apply the chosen conversion to an already evaluated payload.
#[derive(Debug, Clone)]
pub struct FormatConversion {
    /// The synthetic operand to bind to the payload.
    pub input: Expr,
    /// The lowered call with that operand held.
    pub call: Value,
}

/// A checked call of `format`.
#[derive(Debug, Clone)]
pub struct Format {
    /// The pattern, as the compiler read it.
    pub pattern: String,
    /// The pattern's source for diagnostics.
    pub at: Location,
    /// FMT-9. The injected clock in [`Self::arguments`], if supplied.
    pub clock: Option<usize>,
    /// FMT-7. Text for an absent payload.
    pub not_valid: FormatOption,
    /// FMT-9. Prefix for a marked place that ticked.
    pub ticked: FormatOption,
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
    /// The declared type of a non-pack parameter (TYPE-8).
    pub expected: Option<Type>,
    /// How to read this argument.
    pub input: FormatInput,
    /// FMT-5. The selected conversion for a non-scalar payload.
    pub conversion: Option<Box<FormatConversion>>,
    /// What is evaluated, once, however many places name it.
    pub value: Value,
}

impl FormatArgument {
    /// FMT-7, TIME-9. The endpoint that the argument names whole, if it does: a place
    /// then reads it, and nothing is evaluated before.
    pub fn endpoint(&self) -> Option<LocalId> {
        match self.value.expression()?.kind {
            ExprKind::EndpointOf(local) => Some(local),
            _ => None,
        }
    }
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
        /// FMT-9. Whether this place requests the tick prefix.
        marked: bool,
        /// What stands after the `:`, or nothing (FMT-4).
        specifier: String,
    },
    /// `{wall_time}` or `{engine_time}`, which no argument fills (FMT-9).
    Clock {
        /// The clock name.
        name: String,
        /// FMT-4. The datetime specifier.
        specifier: String,
    },
}

impl Values<'_> {
    /// FMT-1 to FMT-9. Bind the checked pattern to evaluated arguments.
    pub(super) fn format(
        &self,
        whole: &Expr,
        renderer: formatting::Renderer<'_>,
    ) -> Result<Box<Format>, FormatError> {
        let ExprKind::Call {
            callee,
            arguments,
            text,
            ..
        } = &whole.kind
        else {
            unreachable!()
        };
        // The renderer takes any selection for the outer call. Its arguments
        // and conversions resolve their own instances.
        let pending = self.calls.pending;
        pending.selected.take();
        pending.updating.take();
        let signature = renderer.signature;
        let pattern =
            formatting::argument(signature, arguments, "fmt_str").ok_or(FormatError::Missing)?;
        let at = pattern.value.at;
        let text = text.as_ref().ok_or(FormatError::Unknown(at))?;
        let places = formatting::places(&text.pattern).map_err(|_| FormatError::Pattern(at))?;
        let mut evaluated = Vec::new();
        let mut indices = vec![None; arguments.len()];
        for (written, argument) in runtime_arguments(arguments) {
            if std::ptr::eq(argument, pattern) {
                continue;
            }
            indices[written] = Some(evaluated.len());
            let expected = argument
                .parameter
                .filter(|_| argument.pack.is_none())
                .and_then(|slot| signature.parameters.get(slot))
                .map(|p| p.ty.clone());
            let value = self.value(&argument.value);
            let input = match &value.ty {
                Type::Endpoint(payload) => FormatInput::Endpoint((**payload).clone()),
                ty => formatting::marked_payload(self.program, ty)
                    .map_or(FormatInput::Whole, |payload| {
                        FormatInput::Marked(payload.clone())
                    }),
            };
            let conversion = text
                .conversions
                .get(written)
                .and_then(Option::as_ref)
                .map(|call| {
                    let ExprKind::Call { arguments, .. } = &call.kind else {
                        unreachable!("text conversion is a call")
                    };
                    let input = &arguments[0].value;
                    let values = Values {
                        calls: super::Calls {
                            written: Some(input),
                            ..self.calls
                        },
                        ..*self
                    };
                    Box::new(FormatConversion {
                        input: input.clone(),
                        call: values.value(call),
                    })
                });
            evaluated.push(FormatArgument {
                written,
                expected,
                value,
                input,
                conversion,
            });
        }
        let option = |name: &str| {
            let slot = signature.parameters.iter().position(|p| p.name == name)?;
            if let Some(index) = arguments
                .iter()
                .position(|a| a.parameter == Some(slot) && a.pack.is_none())
            {
                return indices[index].map(FormatOption::Given);
            }
            let LeftOut::Default(default) =
                left_out(self.program, callee, slot, &signature.parameters[slot])?
            else {
                return None;
            };
            Some(FormatOption::Default(Box::new(pending.lower_default(
                self.program,
                self.calls.instances,
                self.calls.operations,
                &default,
                false,
            ))))
        };
        let mut next = 0;
        let mut parts = Vec::with_capacity(places.len());
        for piece in places {
            parts.push(match piece {
                Piece::Text(text) => FormatPart::Text(text.to_owned()),
                Piece::Place(place) if matches!(place.name, "wall_time" | "engine_time") => {
                    FormatPart::Clock {
                        name: place.name.to_owned(),
                        specifier: place.specifier.to_owned(),
                    }
                }
                Piece::Place(place) => {
                    let position = next;
                    next += usize::from(place.name.is_empty());
                    let argument = formatting::argument_index(arguments, place.name, position)
                        .and_then(|index| indices[index])
                        .ok_or(FormatError::Place(at))?;
                    FormatPart::Field {
                        argument,
                        marked: place.marked,
                        specifier: place.specifier.to_owned(),
                    }
                }
            });
        }
        Ok(Box::new(Format {
            at,
            clock: renderer
                .clock_argument(arguments)
                .and_then(|index| indices[index]),
            not_valid: option("not_valid").ok_or(FormatError::NotValid)?,
            ticked: option("ticked").ok_or(FormatError::Ticked)?,
            pattern: text.pattern.clone(),
            arguments: evaluated,
            parts,
        }))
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
        value
            .format()
            .is_some()
            .then(|| (locals(&self.body), value))
    }
}
