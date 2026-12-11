//! FMT-1 to FMT-5, FMT-7 and FMT-9 at a selected native value call.

use std::cell::RefCell;

use hgl_diagnostics::{Category, Diagnostics, Location, Severity};
use hgl_lexer::literal::string_source_range;
use hgl_parser::{HasSpan, SyntaxKind, SyntaxNode};
use hgl_source::Span;

use super::requirements::Unconverted;
use super::{Tables, Typer, calls::call_callee, fit::not_null, tables};
use crate::declared::names_parameter;
use crate::formatting::{
    self, PATTERN_DECLARATIONS, PatternFault, PatternMemo, PatternText, Piece,
};
use crate::hir::{
    self, Argument, Body, Callee, Expr, ExprKind, Form, TextCall, Value, ValueCategory,
};
use crate::syntax::{child, name_token, ungrouped};
use crate::{ConstantValue, DeclarationKind, Detail, Role, Scalar, Signature, Type, codes, error};

/// FMT-3 and UNIT-13: retry only native module-constant patterns left
/// unread while their ordinary helpers' typed bodies were unavailable.
/// Do this before the usual const-demand and instance checks, so any
/// newly selected text conversion still receives those checks.
pub(super) fn retry_module_patterns(program: &mut crate::Program, diagnostics: &mut Diagnostics) {
    let pending = std::mem::take(&mut *program.unplanned_module_patterns.borrow_mut());
    if pending.is_empty() {
        return;
    }
    let empty = Signature {
        generics: Vec::new(),
        parameters: Vec::new(),
        result: None,
        reference: false,
    };
    for index in 0..program.modules.len() {
        let module = &program.modules[index];
        let (bindings, written, calls) = tables(module);
        let selecting = RefCell::new(Vec::new());
        let found = Tables {
            bindings: &bindings,
            written: &written,
            calls: &calls,
            selecting: &selecting,
        };
        // `owners` holds the stand-in a body is read under, or, for an
        // application's store, one for each statement (#1469).
        let mut retry = |body: &Body, owners: &[crate::Declaration], signature: &Signature| {
            let mut ready = std::collections::HashSet::new();
            super::walk_body_calls(body, &mut |call| {
                let ExprKind::Call {
                    callee,
                    arguments,
                    text: None,
                    ..
                } = &call.kind
                else {
                    return;
                };
                let Some(renderer) = formatting::renderer(program, callee) else {
                    return;
                };
                if let Some(pattern) =
                    formatting::argument(renderer.signature, arguments, "fmt_str")
                    && pending.contains_key(&pattern.value.at)
                    && formatting::constant_pattern_in(program, &pattern.value, &[]).is_ok()
                {
                    ready.insert(pattern.value.at);
                }
            });
            if ready.is_empty() {
                return None;
            }
            let mut body = body.clone();
            let mut typer = Typer::new(program, module, &owners[0], signature, found, diagnostics);
            fn visit<'a>(
                value: &mut Expr,
                typer: &mut Typer<'a>,
                owners: &'a [crate::Declaration],
                ready: &std::collections::HashSet<Location>,
                pending: &std::collections::HashMap<Location, (bool, bool)>,
            ) {
                if let ExprKind::Call {
                    callee,
                    arguments,
                    text: None,
                    ..
                } = &value.kind
                    && let Some(renderer) = formatting::renderer(typer.env.program, callee)
                    && let Some(pattern) =
                        formatting::argument(renderer.signature, arguments, "fmt_str")
                    && ready.contains(&pattern.value.at)
                    && let Some(&(graph, value_code)) = pending.get(&pattern.value.at)
                {
                    // Eval targets and nested value operands may have different
                    // phases from their enclosing declaration (FMT-9, TST-3).
                    typer.modes.graph = graph;
                    typer.modes.value_code = value_code;
                    // The owner whose syntax holds the call.
                    let owner = owners
                        .iter()
                        .find(|owner| {
                            let span = owner.syntax.syntax_node().span();
                            owner.at.file == value.at.file
                                && span.start <= value.at.span.start
                                && value.at.span.end <= span.end
                        })
                        .unwrap_or(&owners[0]);
                    let env = super::env::Env {
                        declaration: owner,
                        ..super::env::Env::clone(&typer.env)
                    };
                    typer.with_env(env, |typer| typer.format_arguments(&mut value.kind));
                }
                let callee = match &mut value.kind {
                    ExprKind::Call { callee, .. } => callee,
                    ExprKind::StaticCallable(callee) => callee.as_mut(),
                    _ => return,
                };
                if let Callee::Anonymous(function) = callee {
                    hir::walk_statements_mut(&mut function.body.statements, &mut |value| {
                        visit(value, typer, owners, ready, pending)
                    });
                }
            }
            hir::walk_statements_mut(&mut body.statements, &mut |value| {
                visit(value, &mut typer, owners, &ready, &pending)
            });
            Some(body)
        };
        let mut bodies = Vec::new();
        let mut constants = Vec::new();
        let mut defaults = Vec::new();
        for (position, owner) in module.declarations.iter().enumerate() {
            let signature = match &module.details[position] {
                Detail::Callable(signature) => signature.clone(),
                Detail::Struct(read) => Signature::of_struct(read),
                _ => empty.clone(),
            };
            if let Some(body) = &module.bodies[position]
                && let Some(body) = retry(body, std::slice::from_ref(owner), &signature)
            {
                bodies.push((position, body));
            }
            if let Some(value) = &module.constants[position]
                && let Some(body) = retry(
                    &value.clone().into_body(),
                    std::slice::from_ref(owner),
                    &empty,
                )
            {
                constants.push((position, hir::DefaultExpr::from_body(body)));
            }
            for (slot, value) in module.defaults[position].iter().enumerate() {
                if let Some(value) = value
                    && let Some(body) = retry(
                        &value.clone().into_body(),
                        std::slice::from_ref(owner),
                        &signature,
                    )
                {
                    defaults.push((position, slot, hir::DefaultExpr::from_body(body)));
                }
            }
        }
        let mut tests = Vec::new();
        for (position, test) in module.tests.iter().enumerate() {
            let mut owner = crate::Declaration::stand_in(
                &test.name,
                test.at,
                test.file,
                &test.syntax,
                Some(test.owner),
                true,
            );
            owner.test_owner = Some(position);
            if let Some(body) = &module.test_bodies[position]
                && let Some(body) = retry(body, std::slice::from_ref(&owner), &empty)
            {
                tests.push((position, body));
            }
        }
        let store_owners = super::store_stand_ins(
            program.body_tree.as_ref().expect("typing has a body store"),
            module,
        );
        let store = match (&module.store_body, store_owners.is_empty()) {
            (Some(body), false) => retry(body, &store_owners, &empty),
            _ => None,
        };
        let run = module.run.as_ref().and_then(|source| {
            let owner = crate::Declaration::stand_in(
                "run",
                source.at,
                source.file,
                &source.syntax,
                Some(source.owner),
                false,
            );
            let run = module.run_body.as_ref()?;
            let body = Body {
                locals: run.locals.clone(),
                statements: vec![hir::Stmt::Expr(run.call.clone())],
            };
            let mut body = retry(&body, std::slice::from_ref(&owner), &empty)?;
            let hir::Stmt::Expr(call) = body.statements.remove(0) else {
                unreachable!()
            };
            Some(call)
        });
        let module = &mut program.modules[index];
        for (position, body) in bodies {
            module.bodies[position] = Some(body);
        }
        for (position, value) in constants {
            module.constants[position] = Some(value);
        }
        for (position, slot, value) in defaults {
            module.defaults[position][slot] = Some(value);
        }
        for (position, body) in tests {
            module.test_bodies[position] = Some(body);
        }
        if let Some(body) = store {
            module.store_body = Some(body);
        }
        if let Some(call) = run {
            module.run_body.as_mut().expect("existing run").call = call;
        }
    }
}

impl Typer<'_> {
    /// Check the argument slots and each type's specifier (FMT-3).
    pub(super) fn format_arguments(&mut self, kind: &mut ExprKind) {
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
        let Some(pattern) = formatting::argument(renderer.signature, arguments, "fmt_str") else {
            return;
        };
        if pattern.value.ty == Type::Unknown || matches!(pattern.value.kind, ExprKind::Unread) {
            return;
        }
        let text = match formatting::structural_pattern_in(
            self.env.program,
            &pattern.value,
            self.env.instance(),
        ) {
            Err(PatternFault::Unread) => self
                .node_at(pattern.value.at)
                .ok_or(PatternFault::Unread)
                .and_then(|source| {
                    self.fold_source_pattern(
                        &source,
                        PATTERN_DECLARATIONS,
                        &mut PatternMemo::default(),
                    )
                }),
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
                if module_constant && self.is_fixed(&pattern.value, &[]) {
                    self.env
                        .program
                        .unplanned_module_patterns
                        .borrow_mut()
                        .entry(pattern.value.at)
                        .or_insert((self.modes.graph, self.modes.value_code));
                }
                if (self.modes.graph || self.modes.value_code)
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
        let Some(parts) = self.checked_places(&pattern.value, &text) else {
            return;
        };
        let clock = renderer.clock_argument(arguments);
        let mut used = vec![false; arguments.len()];
        let mut conversions = vec![None; arguments.len()];
        let mut next_position = 0;
        let mut missing = false;
        for part in parts {
            let Piece::Place(place) = part else {
                continue;
            };
            // TST-3 temporarily reads an eval's target as composition,
            // but its trace cells and const operands remain value code.
            if place.name == "engine_time"
                && clock.is_none()
                && (!self.modes.graph || self.modes.value_code)
            {
                missing = true;
                self.format_fault(
                    &pattern.value,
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
                        &pattern.value,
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
                    &pattern.value,
                    at..at + 1,
                    codes::FORMAT_SPECIFIER,
                    "a mark in value code takes a Marked argument".to_string(),
                    "FMT-9",
                );
                continue;
            }
            if !admits_specifier(effective, place.specifier) {
                self.format_fault(
                    &pattern.value,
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
                let conversion =
                    self.with_requirement_root(at, |typer| typer.text_conversion(text_type, at));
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
            conversions: conversions.into_boxed_slice(),
        }));
    }

    /// A string pattern may name a module constant whose initializer
    /// calls a value function (FMT-1, UNIT-13). Read a pure return
    /// expression in that declaration's scope with a bounded call chain.
    fn fold_source_pattern(
        &self,
        source: &SyntaxNode,
        remaining: usize,
        memo: &mut PatternMemo,
    ) -> PatternText {
        use PatternFault::Unread;

        let mut text = String::new();
        let mut pending = vec![source.clone()];
        while let Some(source) = pending.pop() {
            let source = if source.kind() == SyntaxKind::Arg {
                source.children().last().ok_or(Unread)?
            } else {
                source
            };
            let source = ungrouped(source);
            match source.kind() {
                SyntaxKind::Literal => {
                    let Ok(ConstantValue::Str(value)) =
                        self.read_constant(&source, Some(&Type::Scalar(Scalar::Str)))
                    else {
                        return Err(Unread);
                    };
                    formatting::append_pattern(&mut text, &value)?;
                }
                SyntaxKind::BinaryExpr
                    if source.children_with_tokens().any(|child| {
                        child
                            .into_token()
                            .is_some_and(|token| token.kind() == SyntaxKind::Plus)
                    }) && child(&source, SyntaxKind::OperatorConfig).is_none() =>
                {
                    let mut operands = source.children();
                    let left = operands.next().ok_or(Unread)?;
                    let right = operands.next().ok_or(Unread)?;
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
        source: &SyntaxNode,
        remaining: usize,
        memo: &mut PatternMemo,
    ) -> PatternText {
        use PatternFault::Unread;

        let (name, kind) = if source.kind() == SyntaxKind::NameExpr {
            (name_token(source).ok_or(Unread)?, DeclarationKind::Constant)
        } else {
            let callee = call_callee(source).ok_or(Unread)?;
            if callee.kind() != SyntaxKind::NameExpr
                || child(source, SyntaxKind::ArgList)
                    .ok_or(Unread)?
                    .children()
                    .next()
                    .is_some()
            {
                return Err(Unread);
            }
            (
                name_token(&callee).ok_or(Unread)?,
                DeclarationKind::Function(Role::Value),
            )
        };
        let (module, declarations) = self.declarations(&name).ok_or(Unread)?;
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
                let expression =
                    if let Some(arrow) = child(owner.syntax.syntax_node(), SyntaxKind::ArrowBody) {
                        arrow.children().next().ok_or(Unread)?
                    } else {
                        let block =
                            child(owner.syntax.syntax_node(), SyntaxKind::Block).ok_or(Unread)?;
                        let mut statements = block.children();
                        let only = statements.next().ok_or(Unread)?;
                        if statements.next().is_some()
                            || !matches!(only.kind(), SyntaxKind::ReturnStmt | SyntaxKind::ExprStmt)
                        {
                            return Err(Unread);
                        }
                        only.children().next().ok_or(Unread)?
                    };
                (expression, signature)
            }
            Detail::Constant(ty) if ty == &text => {
                let written = crate::syntax::type_child(owner.syntax.syntax_node());
                let expression = owner
                    .syntax
                    .syntax_node()
                    .children()
                    .find(|node| Some(node) != written.as_ref())
                    .ok_or(Unread)?;
                (expression, &empty)
            }
            _ => return Err(Unread),
        };
        let (bindings, written, calls) = tables(unit);
        let selecting = RefCell::new(Vec::new());
        let mut diagnostics = Diagnostics::new();
        let typer = Typer::bare(
            self.env.program,
            unit,
            owner,
            signature,
            Tables {
                bindings: &bindings,
                written: &written,
                calls: &calls,
                selecting: &selecting,
            },
            &mut diagnostics,
        );
        typer.fold_source_pattern(&expression, remaining, memo)
    }

    /// Record the selected ordinary call, with an input supplied by
    /// the formatter when it uses the call.
    fn text_conversion(&mut self, ty: &Type, at: Location) -> Result<Expr, Unconverted> {
        let written = self.node_at(at).ok_or(Unconverted::NoCandidate)?;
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
        })
    }

    fn checked_places<'s>(&mut self, pattern: &Expr, text: &'s str) -> Option<Vec<Piece<'s>>> {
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
        pattern: &Expr,
        decoded: std::ops::Range<usize>,
        code: &'static str,
        message: String,
        rule: &'static str,
    ) {
        let at = self
            .node_at(pattern.at)
            .filter(|_| matches!(pattern.kind, ExprKind::Literal(Value::Str(_))))
            .and_then(|node| node.first_token())
            .and_then(|token| {
                let source = string_source_range(token.text(), decoded)?;
                let start = token.span().start;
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
