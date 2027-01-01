//! FMT-1 to FMT-5, FMT-7 and FMT-9 at a selected native value call.

use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::{SourceUse, operands::ungrouped};
use std::cell::RefCell;

use hgl_diagnostics::{Category, Diagnostics, Location, Severity};
use hgl_lexer::literal::string_source_range;
use hgl_source::Span;

use super::requirements::Unconverted;
use super::{Tables, Typer, fit::not_null, tables};
use crate::body::{
    Site, Slot, Term, TermKey,
    terms::{CoreName, Head, Operand},
};
use crate::declared::names_parameter;
use crate::formatting::{
    self, PATTERN_DECLARATIONS, PatternFault, PatternMemo, PatternText, Piece,
};
use crate::hir::{self, Argument, Expr, ExprKind, Form, TextCall, Value, ValueCategory};
use crate::program::{PatternKey, PendingPattern};
use crate::{ConstantValue, DeclarationKind, Detail, Role, Scalar, Signature, Type, codes, error};

/// CTRL-15, CTRL-16: use the arguments that reached this call in this
/// pass, in binding order. A different pass may select another branch.
pub(super) fn pattern_key(term: TermKey, arguments: &[Argument]) -> PatternKey {
    (
        term,
        arguments.iter().map(|argument| argument.value.at).collect(),
    )
}

impl Typer<'_> {
    /// FMT-9: `{engine_time}` and `{wall_time}` are places of their own, and
    /// each "is no name a call gives an argument under". A call of core's
    /// `format` that gives one rejects at the name, `format.unused` ("An
    /// argument no place takes"), and is read no further (ERR-9): core's
    /// graph candidate would give the clock and the argument to one name.
    pub(super) fn reserved_format_keys(
        &mut self,
        kind: &mut ExprKind,
        sites: &[Option<Site>],
    ) -> bool {
        let ExprKind::Call {
            callee, arguments, ..
        } = kind
        else {
            return false;
        };
        let program = self.env.program;
        let public = callee.declaration().is_some_and(|(module, declaration)| {
            Some(module) == program.core()
                && program.modules[module].declarations[declaration].name == "format"
        });
        if !public {
            return false;
        }
        let mut reserved = false;
        for (index, argument) in arguments.iter().enumerate() {
            let Some(hir::PackKey::Name(name)) = &argument.pack else {
                continue;
            };
            if !matches!(name.as_str(), "engine_time" | "wall_time") {
                continue;
            }
            // A pack given on, `...kwargs`, writes no name here.
            let at = self
                .checked_operand(sites, index)
                .and_then(|operand| operand.label())
                .map_or(argument.value.at, |label| {
                    Location::new(argument.value.at.file, label.span)
                });
            reserved = true;
            self.results.diagnostics.emit(
                error(
                    Category::Type,
                    codes::FORMAT_UNUSED,
                    at,
                    format!(
                        "`{name}` is reserved in a format string, and no argument is given \
                         under it"
                    ),
                    "FMT-9",
                )
                .with_note(format!(
                    "`{{{name}}}` asks for {}; give the argument another name",
                    if name == "engine_time" {
                        "the evaluation time of the cycle"
                    } else {
                        "the time of day of the machine"
                    }
                )),
            );
        }
        if reserved {
            *kind = super::calls::unread_call_kind(std::mem::take(arguments));
        }
        reserved
    }

    /// Check the argument slots and each type's specifier (FMT-3).
    pub(super) fn format_arguments(&mut self, kind: &mut ExprKind, sites: &[Option<Site>]) {
        let ExprKind::Call {
            callee,
            arguments,
            text: planned,
            ..
        } = kind
        else {
            return;
        };
        *planned = None;
        let Some(renderer) = formatting::renderer(self.env.program, callee) else {
            return;
        };
        let Some((index, pattern)) =
            formatting::indexed_argument(renderer.signature, arguments, "fmt_str")
        else {
            return;
        };
        if pattern.value.ty == Type::Unknown || matches!(pattern.value.kind, ExprKind::Unread) {
            return;
        }
        let source = self.checked_operand(sites, index);
        let written_pattern = (&pattern.value, source.as_ref());
        let text = match formatting::structural_pattern_in(
            self.env.program,
            &pattern.value,
            self.env.instance(),
        ) {
            Err(PatternFault::Unread) => {
                source
                    .as_ref()
                    .ok_or(PatternFault::Unread)
                    .and_then(|source| {
                        self.fold_source_pattern(
                            source,
                            PATTERN_DECLARATIONS,
                            &mut PatternMemo::default(),
                        )
                    })
            }
            known => known,
        };
        // Preserve every established source fold and its limits before
        // extending an unread module pattern through typed helpers.
        let text = match text {
            Err(PatternFault::Unread) => formatting::module_helper_pattern_in(
                self.env.program,
                &pattern.value,
                self.env.instance(),
            ),
            known => known,
        };
        let text = match text {
            Ok(text) => text,
            Err(PatternFault::Limit) => return,
            Err(PatternFault::Unread) => {
                let mut module_constant = false;
                pattern.value.walk(&mut |value| {
                    module_constant |= matches!(value.kind, ExprKind::Constant { .. });
                });
                if module_constant
                    && self.is_fixed(&pattern.value, &[])
                    && let Some(key) = self
                        .env
                        .program
                        .term_key_at(self.env.read_root().owner, pattern.value.at)
                {
                    let read = PendingPattern {
                        graph: self.modes.graph(),
                        value_code: self.modes.value_code(),
                        sites: sites.into(),
                    };
                    self.env
                        .program
                        .record_patterns([(pattern_key(key, arguments), read)]);
                }
                if (self.modes.graph() || self.modes.value_code())
                    && !self.is_fixed(&pattern.value, &[])
                {
                    self.results.diagnostics.emit(error(
                        Category::Type,
                        codes::ARGUMENT_CONSTANT,
                        pattern.value.at,
                        "a format pattern takes a compile-time string".to_string(),
                        "FMT-1",
                    ));
                }
                return;
            }
        };
        let before = self.results.diagnostics.len();
        let Some(parts) = self.checked_places(written_pattern, &text) else {
            return;
        };
        let clock = renderer.clock_argument(arguments);
        let mut needs_cycle = false;
        let mut used = vec![false; arguments.len()];
        let mut conversions = vec![None; arguments.len()];
        let mut next_position = 0;
        let mut missing = false;
        for part in parts {
            let Piece::Place(place) = part else {
                continue;
            };
            // FMT-9: only a parsed place can introduce the implicit clock.
            needs_cycle |= place.name == "engine_time" && clock.is_none();
            // TST-3 temporarily reads an eval's target as composition,
            // but its trace cells and const operands remain value code.
            if place.name == "engine_time"
                && clock.is_none()
                && (!self.modes.graph() || self.modes.value_code())
            {
                missing = true;
                self.format_fault(
                    written_pattern,
                    place.range,
                    codes::FORMAT_ARGUMENT,
                    "an evaluation time is unavailable in value code".to_string(),
                    "FMT-9",
                );
                continue;
            }
            // FMT-9: a native call made from a graph may ask for its
            // cycle's evaluation time. Neither clock place consumes an
            // argument, and both use datetime's ordinary specifiers.
            let (ty, operand) = if matches!(place.name, "wall_time" | "engine_time") {
                (&Type::Scalar(Scalar::Datetime), None)
            } else {
                let position = next_position;
                next_position += usize::from(place.name.is_empty());
                let Some(index) = formatting::argument_index(arguments, place.name, position)
                else {
                    missing = true;
                    let message = if place.name.is_empty() {
                        "this place has no positional argument left".to_string()
                    } else {
                        format!("this place has no argument named `{}`", place.name)
                    };
                    self.format_fault(
                        written_pattern,
                        place.range,
                        codes::FORMAT_ARGUMENT,
                        message,
                        "FMT-3",
                    );
                    continue;
                };
                used[index] = true;
                (&arguments[index].value.ty, Some(index))
            };
            let payload = match ty {
                Type::Endpoint(payload) => Some(payload.as_ref()),
                ordinary => formatting::marked_payload(self.env.program, ordinary),
            };
            let effective = payload.unwrap_or(ty);
            let text_type = not_null(Some(effective)).unwrap_or(effective);
            if names_parameter(effective) || effective == &Type::Unknown {
                continue;
            }
            if place.marked && payload.is_none() {
                let at = place.range.start + 1;
                self.format_fault(
                    written_pattern,
                    at..at + 1,
                    codes::FORMAT_SPECIFIER,
                    "a mark in value code takes a Marked argument".to_string(),
                    "FMT-9",
                );
                continue;
            }
            if !admits_specifier(effective, place.specifier) {
                self.format_fault(
                    written_pattern,
                    place.specifier_start..place.range.end - 1,
                    codes::FORMAT_SPECIFIER,
                    format!(
                        "a value of type `{effective}` does not admit the specifier `{}`",
                        place.specifier
                    ),
                    "FMT-4",
                );
            } else if formatting::needs_text_conversion(text_type)
                && let Some(index) = operand
                && conversions[index].is_none()
            {
                let at = arguments[index].value.at;
                let past_requiring = self.solver.past_requiring();
                let cycles_before = self.solver.cycles();
                let conversion = self.with_requirement_root(at, |typer| {
                    typer.text_conversion(text_type, at, typer.checked_operand(sites, index))
                });
                // GEN-13: where which conversion applies is not told for a
                // requirement tested past the bound, the bound is reported,
                // and not that no candidate exists (#711). One no candidate
                // takes is that, whatever else was tried.
                let past_bound = matches!(conversion, Err(Unconverted::Untold))
                    && self.report_past_requiring(past_requiring, at);
                conversions[index] = conversion.ok();
                // GEN-16: a cycle found under the conversion's test is
                // its rejection, already reported here (`requires.cycle`):
                // no candidate is said to be missing.
                if conversions[index].is_none()
                    && !past_bound
                    && self.solver.cycles() == cycles_before
                {
                    let mut report = error(
                        Category::Operator,
                        codes::OPERATOR_NO_CANDIDATE,
                        at,
                        format!("no value candidate of `convert<str>` takes `{text_type}`"),
                        "FMT-5",
                    );
                    // GEN-16: the test that began at this conversion left
                    // a candidate out as a repeat: the report names the
                    // candidate and the requirement that came back to it.
                    if let Some(note) = self.cycle_note() {
                        report = report.with_rule("FMT-5, GEN-16").with_note(note);
                    }
                    self.results.diagnostics.emit(report);
                }
            }
        }
        if !missing {
            for (argument, used) in arguments.iter().zip(used) {
                if !used && argument.pack.is_some() {
                    self.results.diagnostics.emit(error(
                        Category::Type,
                        codes::FORMAT_UNUSED,
                        argument.value.at,
                        "no format place uses this argument".to_string(),
                        "FMT-3",
                    ));
                }
            }
        }
        if self.results.diagnostics.as_slice()[before..]
            .iter()
            .any(|diagnostic| diagnostic.severity == Severity::Error)
        {
            return;
        }
        *planned = Some(Box::new(TextCall {
            pattern: text.to_string(),
            needs_cycle,
            conversions: conversions.into_boxed_slice(),
        }));
    }

    /// A string pattern may name a module constant whose initializer
    /// calls a value function (FMT-1, UNIT-13). Read a pure return
    /// expression in that declaration's scope with a bounded call chain.
    fn fold_source_pattern(
        &self,
        source: &SourceUse,
        remaining: usize,
        memo: &mut PatternMemo,
    ) -> PatternText {
        use PatternFault::Unread;

        let mut text = String::new();
        let mut pending = vec![source.clone()];
        while let Some(source) = pending.pop() {
            let source = ungrouped(source);
            match source.term() {
                Term::Atom(_) => {
                    let Ok(ConstantValue::Str(value)) =
                        self.source_constant(&source, Some(&Type::Scalar(Scalar::Str)))
                    else {
                        return Err(Unread);
                    };
                    formatting::append_pattern(&mut text, &value)?;
                }
                Term::Apply {
                    head: Head::Identity(CoreName::Binary(hir::BinaryOperator::Add)),
                    ..
                } if !source.configured() => {
                    let left = source.operand(Operand::Left).ok_or(Unread)?;
                    let right = source.operand(Operand::Right).ok_or(Unread)?;
                    pending.extend([right, left]);
                }
                _ => {
                    let value = self.fold_pattern_reference(&source, remaining, memo)?;
                    formatting::append_pattern(&mut text, &value)?;
                }
            }
        }
        Ok(text.into())
    }

    fn fold_pattern_reference(
        &self,
        source: &SourceUse,
        remaining: usize,
        memo: &mut PatternMemo,
    ) -> PatternText {
        use PatternFault::Unread;

        let (node, kind) = if source.is_name() {
            (source.clone(), DeclarationKind::Constant)
        } else {
            let callee = source.callee().ok_or(Unread)?;
            if !callee.is_name()
                || source.list_site().is_none()
                || source.view().arguments().next().is_some()
                || source.spreads().next().is_some()
            {
                return Err(Unread);
            }
            (callee, DeclarationKind::Function(Role::Value))
        };
        let (module, declarations) = self.named_declarations(&node).ok_or(Unread)?;
        let [declaration] = declarations else {
            return Err(Unread);
        };
        if self.env.program.modules[module].declarations[*declaration].kind != kind {
            return Err(Unread);
        }
        memo.declaration((module, *declaration), remaining, |memo, next| {
            self.fold_pattern_declaration(module, *declaration, next, memo)
        })
    }

    fn fold_pattern_declaration(
        &self,
        module: usize,
        declaration: usize,
        remaining: usize,
        memo: &mut PatternMemo,
    ) -> PatternText {
        use PatternFault::Unread;

        let unit = &self.env.program.modules[module];
        let owner = &unit.declarations[declaration];
        let text = Type::Scalar(Scalar::Str);
        let empty = Signature {
            generics: Vec::new(),
            parameters: Vec::new(),
            result: None,
            reference: false,
        };
        let (expression, signature) = match &unit.details[declaration] {
            Detail::Callable(signature)
                if signature.generics.is_empty()
                    && signature.parameters.is_empty()
                    && signature.result.as_ref() == Some(&text) =>
            {
                let body = owner
                    .source_root(self.env.program, Slot::Body)
                    .ok_or(Unread)?;
                let expression = match body.term() {
                    Term::Region {
                        steps,
                        tail: Some(_),
                    } if steps.is_empty() => body.tail().ok_or(Unread)?,
                    Term::Region { steps, tail: None } if steps.len() == 1 => {
                        let Term::Leave {
                            value: Some(value), ..
                        } = body.to(steps[0]).term().clone()
                        else {
                            return Err(Unread);
                        };
                        body.to(value)
                    }
                    _ => return Err(Unread),
                };
                (expression, signature)
            }
            Detail::Constant(ty) if ty == &text => {
                let expression = owner
                    .source_root(self.env.program, Slot::Value)
                    .ok_or(Unread)?;
                (expression, &empty)
            }
            _ => return Err(Unread),
        };
        let (written, calls) = tables(unit);
        let selecting = RefCell::new(Vec::new());
        let mut diagnostics = Diagnostics::new();
        let typer = Typer::bare(
            self.env.program,
            unit,
            owner,
            signature,
            Tables {
                annotations: &written,
                applications: &calls,
                selecting: &selecting,
            },
            &mut diagnostics,
        );
        typer.fold_source_pattern(&expression, remaining, memo)
    }

    /// Record the selected ordinary call, with an input supplied by
    /// the formatter when it uses the call.
    fn text_conversion(
        &mut self,
        ty: &Type,
        at: Location,
        written: Option<SourceUse>,
    ) -> Result<Expr, Unconverted> {
        let written = written.ok_or(Unconverted::NoCandidate)?;
        let callee = self.text_converter(written, ty)?;
        let (module, declaration) = callee.declaration().ok_or(Unconverted::NoCandidate)?;
        let Detail::Callable(signature) = &self.env.program.modules[module].details[declaration]
        else {
            return Err(Unconverted::NoCandidate);
        };
        let parameter = signature
            .parameters
            .iter()
            .position(|parameter| !parameter.configuration)
            .ok_or(Unconverted::NoCandidate)?;
        Ok(Expr {
            kind: ExprKind::Call {
                callee,
                arguments: vec![Argument {
                    parameter: Some(parameter),
                    pack: None,
                    value: Expr {
                        kind: ExprKind::Unread,
                        ty: ty.clone(),
                        at,
                        category: ValueCategory::Value,
                        widened: false,
                    },
                }],
                form: Form::Named,
                text: None,
                braced: Vec::new(),
                lifted: false,
            },
            ty: Type::Scalar(Scalar::Str),
            at,
            category: ValueCategory::Value,
            widened: false,
        })
    }

    fn checked_places<'s>(
        &mut self,
        pattern: (&Expr, Option<&SourceUse>),
        text: &'s str,
    ) -> Option<Vec<Piece<'s>>> {
        match formatting::places(text) {
            Ok(parts) => Some(parts),
            Err(brace) => {
                self.format_fault(
                    pattern,
                    brace,
                    codes::FORMAT_SYNTAX,
                    "this brace opens or closes no format place".to_string(),
                    "FMT-3",
                );
                None
            }
        }
    }

    fn format_fault(
        &mut self,
        (pattern, source): (&Expr, Option<&SourceUse>),
        decoded: std::ops::Range<usize>,
        code: &'static str,
        message: String,
        rule: &'static str,
    ) {
        let at = source
            .filter(|_| matches!(pattern.kind, ExprKind::Literal(Value::Str(_))))
            .and_then(|node| node.ungrouped().tokens().next().cloned())
            .and_then(|token| {
                let source = string_source_range(token.text.as_ref(), decoded)?;
                let start = token.span.start;
                Some(Location::new(
                    pattern.at.file,
                    Span::new(start + source.start as u32, start + source.end as u32),
                ))
            })
            .unwrap_or(pattern.at);
        self.results
            .diagnostics
            .emit(error(Category::Type, code, at, message, rule));
    }
}

fn admits_specifier(ty: &Type, specifier: &str) -> bool {
    match ty {
        Type::Scalar(scalar @ (Scalar::I64 | Scalar::F64 | Scalar::Str | Scalar::Bool)) => {
            formatting::scalar_specifier(*scalar, specifier)
        }
        Type::Scalar(
            scalar @ (Scalar::Date | Scalar::Time | Scalar::Datetime | Scalar::Duration),
        ) => formatting::chrono_specifier(*scalar, specifier).is_some(),
        _ => specifier.is_empty(),
    }
}

/// FMT-3, GEN-5: a trial leaves no deferred call behind. Committing a
/// cached reading must still publish that call for the late helper pass.
#[test]
fn pending_pattern_follows_a_rolled_back_and_reused_read() {
    let mut program = crate::tests::analyse_callback(
        r#"module core
operator format<...As, ...Ks>(const fmt_str: str, args: ...As, kwargs: ...{Ks}) -> str
native impl const fn format<...As, ...Ks>(const fmt_str: str, args: ...As, kwargs: ...{Ks}) -> str
const fn pattern(text: str) -> str => text
const P: str = pattern("{}")
const fn show() -> str => format(P, 1)
"#,
    );
    // Recreate the first pass, before the helper's typed body is available.
    let module = &mut program.modules[0];
    let index = |name: &str| {
        module
            .declarations
            .iter()
            .position(|d| d.name == name)
            .unwrap()
    };
    module.bodies[index("pattern")] = None;
    let show = index("show");
    let module = &program.modules[0];
    let declaration = &module.declarations[show];
    let Detail::Callable(signature) = &module.details[show] else {
        unreachable!()
    };
    let call = declaration
        .source_root(&program, Slot::Body)
        .unwrap()
        .tail()
        .unwrap();
    let (written, calls) = tables(module);
    let selecting = RefCell::new(Vec::new());
    let mut diagnostics = Diagnostics::new();
    let mut typer = Typer::new(
        &program,
        module,
        declaration,
        signature,
        Tables {
            annotations: &written,
            applications: &calls,
            selecting: &selecting,
        },
        &mut diagnostics,
    );
    let reports = super::Reports::default();
    typer
        .results
        .observe(Some(&reports), crate::selections::Part::Body);
    let expected = Type::Scalar(Scalar::Str);
    let mark = typer.mark();
    let (_, clean) = typer
        .trial_reading(&call, &expected, super::read_state::ExpressionFit::Value)
        .unwrap();
    assert!(clean);
    assert_eq!(program.pattern_mark(), 1);
    // GEN-5: verify the journal itself, before any grouping by source.
    let trial = reports.len();
    assert!(trial > 0);
    assert!(typer.take_back(mark, false));
    assert_eq!(reports.len(), 0);
    assert_eq!(program.pattern_mark(), 0);
    typer.committed_expression(&call, &expected);
    assert_eq!(reports.len(), trial);
    assert_eq!(reports.finish(None).len(), 1);
    assert_eq!(program.pattern_mark(), 1);
}
