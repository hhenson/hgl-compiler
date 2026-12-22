//! The result forms, `ok`, `err`, `is_ok`, `is_err` and `capture`, and the
//! parts of a result and of an error (ERR-2 to ERR-7). The form a result
//! takes from its place is `forms`'s.
//! Part of the typing pass ([`super`]).

use super::Written;
use crate::body::{
    Term, TokenSite,
    terms::{Head, Literal, NameKey},
    walk,
};
use hgl_diagnostics::{Category, Location};
use hgl_lexer::literal::decode_string;

use super::expressions::ExpressionFit;
use super::fit::{not_null, nullable, open, whole};
use super::modes::CapturePlace;
use super::{BOOL, CapturedOutput, Fact, Typer};
use crate::hir::{Callee, ErrorPart, Expr, ExprKind, Local, ValueCategory};
use crate::program::Binding;
use crate::program::{LocalKind, Program};
use crate::types::{Scalar, Type};
use crate::{codes, error};

/// The immutable name a tag or null test can prove. An inferred child
/// binding keeps its identity through an endpoint read (ERR-3, ERR-12, ERR-14).
pub(super) fn proof_binding(value: &Expr) -> Option<crate::hir::LocalId> {
    match &value.kind {
        ExprKind::BoundChild(local) => Some(*local),
        ExprKind::CheckedChild {
            read,
            result: false,
        } => match &read.kind {
            ExprKind::BoundChild(local) => Some(*local),
            _ => None,
        },
        ExprKind::PresentChild(read) => proof_binding(read),
        _ => value.named_local(),
    }
}

/// ERR-7: a `let` initialized by a capture names its boundary.
pub(super) fn captured_binding(kind: LocalKind, value: &Expr) -> Option<&Expr> {
    match &value.kind {
        ExprKind::Capture(call) if kind == LocalKind::Let => Some(call),
        _ => None,
    }
}

/// ERR-7: `.value` keeps the call's normal output, when it has one.
/// `locals` are those of the body that holds the capture: the type of a
/// function parameter it covers says whether the call gives a result (FN-17).
pub(super) fn captured_output(program: &Program, locals: &[Local], call: &Expr) -> CapturedOutput {
    match &call.kind {
        ExprKind::Call {
            callee: Callee::Parameter { parameter, .. },
            ..
        } if locals.get(*parameter).is_some_and(
            |local| matches!(&local.ty, Type::Function(template) if template.result.is_none()),
        ) =>
        {
            CapturedOutput::None
        }
        ExprKind::Call { callee, .. } if callee.has_result(program) == Some(false) => {
            CapturedOutput::None
        }
        _ => CapturedOutput::Of(call.ty.clone()),
    }
}

/// ERR-4: the required message and the optional code of a new error.
pub(super) fn error_fields() -> [(Type, &'static str); 2] {
    [
        (Type::Scalar(Scalar::Str), "the message of an error"),
        (nullable(Type::Scalar(Scalar::Str)), "the code of an error"),
    ]
}

/// ERR-2: `ok` fits its value to the success type and `err` to the failure type.
pub(super) fn tagged_side<'a>(
    success: bool,
    value: &'a Type,
    failure: &'a Type,
) -> (&'a Type, &'static str) {
    if success {
        (value, "the type of a success")
    } else {
        (failure, "the type of a failure")
    }
}

impl<'a> Typer<'a> {
    // ---- Result forms (ERR-2 to ERR-5) ----

    /// The call of `name` as the result form it names, when it names
    /// one (ERR-13): `ok`, `err`, `is_ok`, `is_err` or `capture`.
    pub(super) fn result_form(
        &mut self,
        name: &TokenSite,
        application: Written<'a>,
        expected: Option<&Type>,
        fit: ExpressionFit,
    ) -> Option<(ExprKind, Type)> {
        if crate::RESULT_FORMS.contains(&name.text.as_ref())
            && let Some(unread) = self.unread_pack_call(&application.retain())
        {
            return Some(unread);
        }
        Some(match name.text.as_ref() {
            "ok" => self.tagged(true, name, application, expected, fit),
            "err" => self.tagged(false, name, application, expected, fit),
            "is_ok" => self.tag_test(true, name, application),
            "is_err" => self.tag_test(false, name, application),
            "capture" => {
                self.reject_options(name, application);
                self.capture(application)
            }
            _ => return None,
        })
    }

    /// The one argument a result form takes, "by position" (ERR-2,
    /// ERR-3). One with a name, a second, and none at all are each
    /// reported; any other than the first is read for what it reports
    /// itself.
    pub(super) fn one_argument(
        &mut self,
        form: &TokenSite,
        application: Written<'a>,
        rule: &'static str,
    ) -> Option<Written<'a>> {
        self.reject_options(form, application);
        let mut arguments = application.arguments();
        let Some((label, first)) = arguments.next() else {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::ARGUMENT_MISSING,
                Location::new(self.env.file, form.span),
                format!(
                    "`{}` is given nothing: it takes one value",
                    form.text.as_ref()
                ),
                rule,
            ));
            return None;
        };
        if let Some(label) = label {
            self.results.diagnostics.emit(error(
                Category::Name,
                codes::ARGUMENT_UNKNOWN,
                Location::new(self.env.file, label.span),
                format!(
                    "`{}` takes its value by position, and `{}` names no parameter of it",
                    form.text.as_ref(),
                    label.text.as_ref()
                ),
                rule,
            ));
        }
        for (_, surplus) in arguments {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::ARGUMENT_UNEXPECTED,
                surplus.at(),
                format!(
                    "`{}` takes one value, and this is one more",
                    form.text.as_ref()
                ),
                rule,
            ));
            self.expression_use(surplus, Some(&Type::Unknown));
        }
        Some(first)
    }

    /// `ok(value)` or `err(value)` (ERR-2): "`ok(value)` constructs a
    /// success and `err(value)` a failure. Each takes one argument by
    /// position and no generic argument ... Both type arguments come
    /// from the complete `result<T,E>` its place expects: `value` is
    /// read as that T for `ok` and as that E for `err`. Where the place
    /// expects no complete result type the constructor rejects
    /// (`result.context_type`), and a payload that is not of its side's
    /// type rejects as any value does (EXPR-5)."
    fn tagged(
        &mut self,
        success: bool,
        name: &TokenSite,
        application: Written<'a>,
        expected: Option<&Type>,
        fit: ExpressionFit,
    ) -> (ExprKind, Type) {
        let argument = self.one_argument(name, application, "ERR-2");
        // The result the place expects: of `result<T, E>?`, the result.
        let Some(result @ Type::Result { value, error }) = not_null(expected) else {
            // A place whose type is not known has been reported, or is
            // for a later part: nothing is said of what it expects
            // (ERR-9).
            if !expected.is_some_and(|expected| !whole(expected) || open(expected)) {
                self.results.diagnostics.emit(
                    error(
                        Category::Type,
                        codes::RESULT_CONTEXT_TYPE,
                        Location::new(self.env.file, name.span),
                        format!(
                            "`{}` takes both its types from the `result<T, E>` its place \
                             expects, and this place expects none",
                            name.text.as_ref()
                        ),
                        "ERR-2",
                    )
                    .with_note("write the type: `let outcome: result<i64, error> = ok(1)`"),
                );
            }
            if let Some(argument) = argument {
                self.expression_use(argument, Some(&Type::Unknown));
            }
            return (ExprKind::Unread, Type::Unknown);
        };
        let complete = whole(result);
        let ty = if complete {
            result.clone()
        } else {
            Type::Unknown
        };
        let Some(argument) = argument else {
            return (ExprKind::Unread, ty);
        };
        let (side, what) = tagged_side(success, value, error);
        let payload = if complete {
            let payload = self.read_literal_part(&argument.retain(), side, fit);
            self.fit_literal_part(payload, side, what, fit)
        } else {
            // GEN-2 and ERR-2: keep the payload in the scope that read it
            // when another constructor field can still settle this result.
            self.expression_use(argument, Some(&Type::Unknown))
        };
        let kind = ExprKind::Tagged {
            success,
            payload: Box::new(payload),
        };
        (kind, ty)
    }

    /// `is_ok(value)` or `is_err(value)` (ERR-3): they "take one
    /// `result<T,E>` by position and give a `bool`; any other type
    /// rejects."
    fn tag_test(
        &mut self,
        success: bool,
        name: &TokenSite,
        application: Written<'a>,
    ) -> (ExprKind, Type) {
        let Some(argument) = self.one_argument(name, application, "ERR-3") else {
            return (ExprKind::Unread, BOOL);
        };
        let value = self.expression_use(argument, None);
        self.check_tag_test(success, &value.ty, value.at);
        let kind = ExprKind::TagTest {
            success,
            value: Box::new(value),
        };
        (kind, BOOL)
    }

    /// ERR-3: report whether a tag test rejects before any implicit read.
    pub(super) fn check_tag_test(&mut self, success: bool, ty: &Type, at: Location) -> bool {
        let rejected = !matches!(ty, Type::Result { .. }) && whole(ty) && !open(ty);
        if rejected {
            let name = if success { "is_ok" } else { "is_err" };
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                at,
                format!("`{name}` tests a `result<T, E>`, and this is `{ty}`"),
                "ERR-3",
            ));
        }
        rejected
    }

    /// The lexical fact a direct field projection needs on this binding.
    pub(super) fn payload_proven(&self, base: &Expr, name: &str) -> bool {
        let fact = match (name, proof_binding(base)) {
            ("value", Some(local)) => Fact::Success(local),
            ("error", Some(local)) => Fact::Failure(local),
            _ => return false,
        };
        self.flow.present.contains(&fact)
    }

    /// `binding.value` or `binding.error` (ERR-3): "`binding.value` is
    /// the T and `binding.error` the E; `.value`/`.error` requires the
    /// matching fact, and without it, or on what is no such binding,
    /// rejects (`result.required_variant`)."
    pub(super) fn payload(
        &mut self,
        base: Expr,
        name: &str,
        at: Location,
        (value, failure): (Type, Type),
        variant_proven: bool,
    ) -> (ExprKind, Type) {
        let success = match name {
            "value" => true,
            "error" => false,
            other => {
                self.results.diagnostics.emit(error(
                    Category::Name,
                    codes::MEMBER_UNKNOWN,
                    at,
                    format!(
                        "`{}` has no `{other}`: a result has `.value` and `.error`",
                        base.ty
                    ),
                    "ERR-3",
                ));
                return (ExprKind::Unread, Type::Unknown);
            }
        };
        let binding = proof_binding(&base);
        if !variant_proven {
            let (test, tag) = if success {
                ("is_ok", "a success")
            } else {
                ("is_err", "a failure")
            };
            let message = match binding {
                Some(local) => format!(
                    "`.{}` is read where `{}` is {tag}, and nothing here proves it one",
                    name, self.flow.locals[local].name
                ),
                _ => format!(
                    "`.{}` is read of a binding a guard has proved {tag}, and this is no \
                     binding",
                    name
                ),
            };
            self.results.diagnostics.emit(
                error(
                    Category::Type,
                    codes::RESULT_REQUIRED_VARIANT,
                    at,
                    message,
                    "ERR-3",
                )
                .with_note(format!(
                    "bind the result with `let` and guard the read: `if {test}(outcome) {{ ... }}`"
                )),
            );
        }
        let ty = if success { value } else { failure };
        let kind = ExprKind::Payload {
            success,
            result: Box::new(base),
        };
        (kind, ty)
    }

    /// `.message`, `.code` or `.context` of an error (ERR-4):
    /// "`.message` is the `str` and `.code` the `str?`. `.context` is a
    /// read-only nullable record", an `error context?`.
    pub(super) fn error_part(&mut self, base: Expr, name: &str, at: Location) -> (ExprKind, Type) {
        let (part, ty) = match name {
            "message" => (ErrorPart::Message, Type::Scalar(Scalar::Str)),
            "code" => (ErrorPart::Code, nullable(Type::Scalar(Scalar::Str))),
            "context" => (ErrorPart::Context, nullable(Type::ErrorContext)),
            other => {
                self.results.diagnostics.emit(error(
                    Category::Name,
                    codes::MEMBER_UNKNOWN,
                    at,
                    format!(
                        "an `error` has no `{other}`: it has `.message`, `.code` and `.context`"
                    ),
                    "ERR-4",
                ));
                return (ExprKind::Unread, Type::Unknown);
            }
        };
        let kind = ExprKind::ErrorPart {
            base: Box::new(base),
            part,
        };
        (kind, ty)
    }

    /// `.node`, `.phase` or `.evaluation_time` of an error's context
    /// (ERR-4): "a read-only nullable record of `.node: str`, `.phase:
    /// str`, one of `"evaluate"`, `"start"`, and `"stop"`, and
    /// `.evaluation_time: datetime`". `base` has been proved present.
    pub(super) fn context_part(
        &mut self,
        base: Expr,
        name: &str,
        at: Location,
    ) -> (ExprKind, Type) {
        let (part, ty) = match name {
            "node" => (ErrorPart::Node, Type::Scalar(Scalar::Str)),
            "phase" => (ErrorPart::Phase, Type::Scalar(Scalar::Str)),
            "evaluation_time" => (ErrorPart::EvaluationTime, Type::Scalar(Scalar::Datetime)),
            other => {
                self.results.diagnostics.emit(error(
                    Category::Name,
                    codes::MEMBER_UNKNOWN,
                    at,
                    format!(
                        "an error's context has no `{other}`: it has `.node`, `.phase` and \
                         `.evaluation_time`"
                    ),
                    "ERR-4",
                ));
                return (ExprKind::Unread, Type::Unknown);
            }
        };
        let kind = ExprKind::ErrorPart {
            base: Box::new(base),
            part,
        };
        (kind, ty)
    }

    /// `error(message: text, code: optional_code)` (ERR-4): it "owns a
    /// required string message and optional string code, each given by
    /// its name: `message` is a `str`, and `code` a `str?` that is null
    /// when omitted."
    ///
    /// The other calls of a type's name, `str(value)`, `bytes(value)`
    /// and `any(value)`, are conversions, and are for a later part.
    pub(super) fn type_call(&mut self, node: Written<'a>) -> (ExprKind, Type) {
        let Term::Apply {
            head: Head::Callable(callee),
            ..
        } = node.term()
        else {
            return (ExprKind::Unread, Type::Unknown);
        };
        if !matches!(node.to(*callee).term(), Term::Ref(NameKey::Builtin(word)) if word.as_ref() == "error")
        {
            return self.unread_call(&node.retain());
        }
        let Some(word) = walk::tokens(node.body(), node.used).next() else {
            return (ExprKind::Unread, Type::Unknown);
        };
        let [(text, message_place), (optional, code_place)] = error_fields();
        let mut message: Option<Expr> = None;
        let mut code: Option<Expr> = None;
        for (label, value) in node.arguments() {
            let Some(label) = label else {
                // "Each given by its name".
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::ARGUMENT_UNEXPECTED,
                    value.at(),
                    "`error` takes `message` and `code`, each by its name".to_string(),
                    "ERR-4",
                ));
                self.expression_use(value, Some(&Type::Unknown));
                continue;
            };
            let (slot, ty, what) = match label.text.as_ref() {
                "message" => (&mut message, &text, message_place),
                "code" => (&mut code, &optional, code_place),
                other => {
                    self.results.diagnostics.emit(error(
                        Category::Name,
                        codes::ARGUMENT_UNKNOWN,
                        Location::new(self.env.file, label.span),
                        format!("`error` takes `message` and `code`, and no `{other}`"),
                        "ERR-4",
                    ));
                    self.expression_use(value, Some(&Type::Unknown));
                    continue;
                }
            };
            if slot.is_some() {
                self.results.diagnostics.emit(error(
                    Category::Name,
                    codes::ARGUMENT_DUPLICATE,
                    Location::new(self.env.file, label.span),
                    format!("`{}` is given twice", label.text.as_ref()),
                    "ERR-4",
                ));
                self.expression_use(value, Some(&Type::Unknown));
                continue;
            }
            // A second `&mut self` use: the slot is filled after the
            // value is read.
            let filled = label.text.as_ref() == "message";
            if !filled {
                self.check_written_code(value);
            }
            let value = self.expression_use(value, Some(ty));
            let value = self.fit(value, ty, what);
            if filled {
                message = Some(value);
            } else {
                code = Some(value);
            }
        }
        let Some(message) = message else {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::ARGUMENT_MISSING,
                Location::new(self.env.file, word.span),
                "`error` is given no `message`: an error owns one".to_string(),
                "ERR-4",
            ));
            return (ExprKind::Unread, Type::Error);
        };
        let kind = ExprKind::Error {
            message: Box::new(message),
            code: code.map(Box::new),
        };
        (kind, Type::Error)
    }

    /// ERR-16: "A `code` argument of `error(...)` written as a string
    /// literal is an accepted code of the module it is written in
    /// (`error_code.unknown`)". A code given any other way is not checked.
    fn check_written_code(&mut self, value: Written<'a>) {
        // ERR-16: parentheses or computed strings are not literal codes.
        if !matches!(value.term(), Term::Atom(Literal::String(_))) {
            return;
        }
        let Some(code) = walk::tokens(value.body(), value.used)
            .find(|token| token.is_string())
            .and_then(|token| decode_string(&token.text).ok())
        else {
            return;
        };
        if self.env.module.accepts_code(&code) {
            return;
        }
        self.results.diagnostics.emit(
            error(
                Category::Name,
                codes::ERROR_CODE_UNKNOWN,
                value.at(),
                format!("`{code}` is no accepted code of this module"),
                "ERR-16",
            )
            .with_note(
                "a module accepts the catalogue's execution codes, the codes of its `errors` \
                 block, and those of the modules it imports",
            ),
        );
    }

    /// `capture(callable, args...)` (ERR-7): "In composition,
    /// `capture(callable, args...)` creates a temporal error boundary.
    /// It names a callable and gives it the arguments its own call
    /// takes, positional or named, read, checked, and selected as that
    /// call's are (EXPR-2, FN-4, GEN-5). In a value function or a hook
    /// it rejects (`capture.phase`) ... Capture of wiring-time scalar
    /// work rejects (`capture.phase`)."
    fn capture(&mut self, application: Written<'a>) -> (ExprKind, Type) {
        // The primary location is the call: `capture` to its `)`.
        let at = application.at();
        if !self.modes.graph {
            // TST-3: a test's statements outside an `eval` or a `run`
            // are value code.
            let place = if self.env.testing() {
                "a test, outside an `eval` or a `run`"
            } else if self.modes.value_code {
                "an application's statement"
            } else if self.modes.hook.is_some() {
                "a hook"
            } else if self.modes.generating {
                "a source"
            } else {
                "a value function"
            };
            self.results.diagnostics.emit(
                error(
                    Category::Phase,
                    codes::CAPTURE_PHASE,
                    at,
                    format!("`capture` is a boundary in composition, and this is {place}"),
                    "ERR-7",
                )
                .with_note("a graph captures a temporal call: `let seen = capture(node, input)`"),
            );
            return self.unread_call(&application.retain());
        }
        // "It names a callable": the first argument, by position.
        let first = application.arguments().next();
        let Some((label, callable)) = first else {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::ARGUMENT_MISSING,
                at,
                "`capture` is given nothing: it names the callable it covers".to_string(),
                "ERR-7",
            ));
            return (ExprKind::Unread, Type::Unknown);
        };
        let named = (label.is_none() && matches!(callable.term(), Term::Ref(NameKey::Lexical(_))))
            .then(|| callable.name())
            .flatten();
        let Some(callee) = named else {
            self.results.diagnostics.emit(error(
                Category::Phase,
                codes::CAPTURE_PHASE,
                callable.at(),
                "`capture` names the callable it covers, and this is no name".to_string(),
                "ERR-7",
            ));
            return self.unread_call(&application.retain());
        };
        let local = self.local_use(callable);
        // FN-17: a function parameter is called by its name, as a
        // declared function is, and the boundary covers what it is given.
        let parameter = local.and_then(|index| match &self.flow.locals[index].ty {
            Type::Function(template) => Some((index, template.clone())),
            _ => None,
        });
        let declared = match self.env.program.binding_of(callable.owner, callable.used) {
            Some(Binding::Declarations {
                module,
                declarations,
            }) => Some((*module, declarations.as_slice())),
            _ => None,
        };
        if parameter.is_none() && declared.is_none() {
            // Another local or parameter is no callable. A name nothing
            // binds is left for the prelude, and is not judged.
            if local.is_some() {
                self.results.diagnostics.emit(error(
                    Category::Phase,
                    codes::CAPTURE_PHASE,
                    callable.at(),
                    format!(
                        "`capture` names the callable it covers, and `{}` is none",
                        callee.text.as_ref()
                    ),
                    "ERR-7",
                ));
            }
            return self.with_position(
                |modes| &mut modes.callable,
                Some(callable.site()),
                |typer| typer.unread_call(&application.retain()),
            );
        }
        // The call it names, read as that call is: from the same application,
        // less the name.
        let (kind, ty) = self.with_position(
            |modes| &mut modes.callable,
            Some(callable.site()),
            |typer| {
                let name = super::required(callable.name());
                let list = application.retain();
                match parameter {
                    Some((index, template)) => {
                        typer.call_function_parameter(name, &list, index, &template)
                    }
                    None => typer.call_named(name, &list, super::required(declared), None, None),
                }
            },
        );
        // The call is held to what any call in a graph is: a `const`
        // parameter is given no connection (FN-3).
        self.constants_of(&kind);
        let call = Expr {
            kind,
            ty,
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        };
        // "It names a callable": a struct's name constructs a value,
        // and is no call that a boundary covers.
        if matches!(call.kind, ExprKind::Construct { .. }) {
            self.results.diagnostics.emit(error(
                Category::Phase,
                codes::CAPTURE_PHASE,
                callable.at(),
                format!(
                    "`capture` names the callable it covers, and `{}` is a struct: a \
                     construction is no temporal call",
                    callee.text.as_ref()
                ),
                "ERR-7",
            ));
            return (ExprKind::Unread, Type::Unknown);
        }
        self.check_capture_phase(&call, self.category(&call), Some(callee.text.as_ref()));
        self.retain_read(super::Read::Capture, at, application);
        (ExprKind::Capture(Box::new(call)), Type::Unknown)
    }

    /// ERR-7: capture cannot cover a call that does only wiring-time work.
    /// The call's category may become known only after instance selection.
    pub(super) fn check_capture_phase(
        &mut self,
        call: &Expr,
        category: ValueCategory,
        name: Option<&str>,
    ) {
        if !matches!(call.kind, ExprKind::Call { .. }) || category != ValueCategory::Value {
            return;
        }
        let callable = name
            .map(str::to_owned)
            .or_else(|| self.capture_name(call))
            .map_or_else(
                || "the captured call".to_string(),
                |name| format!("`{name}`"),
            );
        self.results.diagnostics.emit(
            error(
                Category::Phase,
                codes::CAPTURE_PHASE,
                call.at,
                format!(
                    "{callable} is ordinary work here, done while the graph is built: there is \
                     no temporal call for `capture` to cover"
                ),
                "ERR-7",
            )
            .with_note(
                "a value function is lifted, and may be captured, where it is given a connection",
            ),
        );
    }

    /// The callable named by a capture whose phase is checked in an instance.
    fn capture_name(&self, call: &Expr) -> Option<String> {
        let (_, callable) = self
            .retained_operand(super::Read::Capture, call.at)?
            .arguments()
            .next()?;
        Some(callable.name()?.text.to_string())
    }

    /// ERR-7: what `value` gives through `.value`, where it is a whole
    /// capture: the form itself, or a local bound to one.
    pub(super) fn capture_of(&self, value: &Expr) -> Option<CapturedOutput> {
        match &value.kind {
            ExprKind::Local(local)
            | ExprKind::Narrowed(local)
            | ExprKind::DeferredPresent(local) => self.flow.captures.get(local).cloned(),
            ExprKind::Capture(call) => {
                Some(captured_output(self.env.program, &self.flow.locals, call))
            }
            _ => None,
        }
    }

    /// ERR-7: "What it gives is bound with `let` and read through two
    /// connections". A whole capture is a value of no type, so every other
    /// place that uses one rejects it (EXPR-5).
    pub(super) fn check_whole_capture(&mut self, value: &Expr, holding: Option<CapturePlace>) {
        if self.capture_of(value).is_none() {
            return;
        }
        let call = matches!(value.kind, ExprKind::Capture(_));
        let stands = holding.is_some_and(|place| match place {
            CapturePlace::Call(at) => call && at == value.at,
            CapturePlace::Projected(at) => at == value.at,
        });
        if stands {
            return;
        }
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::TYPE_MISMATCH,
                value.at,
                "this is a whole capture, and no place takes one as a value".to_string(),
                "ERR-7",
            )
            .with_note(if call {
                "bind it with `let` and read `.value` or `.error`"
            } else {
                "read its `.value` or `.error`"
            }),
        );
    }

    /// `seen.value` or `seen.error` (ERR-7): "`.value` retains the
    /// normal output type; outputless calls expose only `.error`, a
    /// connection of `error`, and `.value` rejects there
    /// (`capture.output_field`)."
    pub(super) fn captured(
        &mut self,
        base: Expr,
        name: &TokenSite,
        output: CapturedOutput,
    ) -> (ExprKind, Type) {
        let at = Location::new(self.env.file, name.span);
        let (failure, ty) = match (name.text.as_ref(), output) {
            ("error", _) => (true, Type::Error),
            ("value", CapturedOutput::Of(ty)) => (false, ty),
            ("value", CapturedOutput::None) => {
                self.results.diagnostics.emit(
                    error(
                        Category::Type,
                        codes::CAPTURE_OUTPUT_FIELD,
                        at,
                        "the call this capture covers has no output, and so no `.value`"
                            .to_string(),
                        "ERR-7",
                    )
                    .with_note("an outputless capture is read through `.error`"),
                );
                (false, Type::Unknown)
            }
            (other, _) => {
                self.results.diagnostics.emit(error(
                    Category::Name,
                    codes::MEMBER_UNKNOWN,
                    at,
                    format!("a capture has no `{other}`: it is read through `.value` and `.error`"),
                    "ERR-7",
                ));
                return (ExprKind::Unread, Type::Unknown);
            }
        };
        let kind = ExprKind::Captured {
            capture: Box::new(base),
            error: failure,
        };
        (kind, ty)
    }
}
