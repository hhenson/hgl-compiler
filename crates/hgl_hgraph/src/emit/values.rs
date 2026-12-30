//! Writes value functions, their instances and module constants as C++.
//! Part of the transpiler, the last stage.
//!
//! A `const fn` (FN-1) is a C++ function of its module's namespace, with
//! its HGL name and where it is declared in a comment above it; an HGL
//! candidate of an operator is one too, an overload of the operator's
//! name in `c_` (GEN-4). A generic one is written once for each set of
//! generic arguments it is called with (GEN-2), as `hgl_lower`'s
//! instances say, each named by its suffix (`names::placed`). Its
//! `expect` lines are guards at the top of its body (FN-20,
//! `expectations`).
//!
//! The copy rule is `hgl_lower::copies`: a `var` is a place, changed
//! where it is; a `let` and a parameter are references to a value
//! something else may hold, and a copy is made where one is kept or
//! where what it reads could change while it is in scope. So a parameter
//! is a `const` reference, a `var` parameter a reference to the place the
//! call gives (FN-15), and a value that is small and holds nothing on
//! the heap is passed and bound as it is (`types::by_value`): a copy of
//! it is the value itself.
//!
//! A module constant (UNIT-13: "The constant has that one value wherever
//! it is read") is a function that gives a reference to one value, made
//! the first time it is read. That may be in one of several copies of what
//! follows a selection (CTRL-5), so `hglrt::module_constant` keeps the calls
//! that make it apart from the copy's own.

use hgl_analyser::hir::{Body, Expectations};
use hgl_analyser::{Detail, Signature, Type};
use hgl_diagnostics::Location;
use hgl_lower::code::{Block, Constant, Function, Reads};
use hgl_lower::optimise::constant_with_bytes;

use super::Emitter;
use super::expectations::Guard;
use super::names;
use super::reasons;
use super::statements::Scope;
use super::types::by_value;
use crate::runtime;

/// One level of indentation in the generated code.
pub(super) const INDENT: &str = "    ";

/// FN-12: keep parameter spellings separate so calls can borrow any
/// combination of lists without generating every possible overload.
pub(super) struct Head {
    result_and_name: String,
    parameters: Vec<String>,
    borrowed: Vec<Option<String>>,
}

impl Head {
    /// The prototype and the corresponding definition's first line.
    pub(super) fn render(&self, slots: &[usize]) -> (String, String) {
        let mut parameters = self.parameters.clone();
        for &slot in slots {
            parameters[slot] = self.borrowed[slot].clone().expect("a list parameter");
        }
        self.with_parameters(&parameters)
    }

    /// FN-14: the same private callback serves both representations of
    /// a list slot that its caller can borrow.
    pub(super) fn render_callback(&self, slots: &[usize]) -> String {
        let mut parameters = self.parameters.clone();
        for &slot in slots {
            let (_, name) = parameters[slot]
                .rsplit_once(' ')
                .expect("a named parameter");
            parameters[slot] = format!("const auto& {name}");
        }
        self.with_parameters(&parameters).1
    }

    fn with_parameters(&self, parameters: &[String]) -> (String, String) {
        let defined: Vec<_> = parameters
            .iter()
            .map(|parameter| format!("[[maybe_unused]] {parameter}"))
            .collect();
        let name = &self.result_and_name;
        (
            format!("{name}({})", parameters.join(", ")),
            format!("{name}({})", defined.join(", ")),
        )
    }
}

/// The same function body with a call-specific choice of list parameters.
pub(super) struct WindowOverload {
    namespace: Option<String>,
    head: Head,
    directive: Option<String>,
    body: String,
}

impl WindowOverload {
    /// Declare and define one requested combination of borrowed arguments.
    pub(super) fn render(&self, slots: &[usize]) -> (String, String) {
        let (prototype, head) = self.head.render(slots);
        let mut definition = format!("{head}\n");
        if let Some(directive) = &self.directive {
            definition = super::stamped(directive, &definition);
        }
        definition.push_str(&self.body);
        (
            within(self.namespace.as_deref(), &format!("{prototype};\n")),
            within(self.namespace.as_deref(), &definition),
        )
    }
}

impl Emitter<'_> {
    /// Writes value function or value candidate `index` of the module
    /// (FN-1, GEN-4): its prototype for the header and its definition,
    /// or, for one with generic parameters, a piece for each of its
    /// instances (GEN-2).
    pub(super) fn value_function(&mut self, index: usize) {
        let program = self.program;
        let declared = &program.modules[self.module];
        let declaration = &declared.declarations[index];
        let at = declaration.at;
        let (Some(Detail::Callable(signature)), Some(Some(body))) =
            (declared.details.get(index), declared.bodies.get(index))
        else {
            self.refuse(at, &reasons::VALUE_FUNCTION_BODY);
            return;
        };
        let instances = self.instances;
        for instance in instances.declared(self.module, index) {
            if self.declines_instance_expectations(index, instance) {
                let piece = self.close();
                self.instanced.push((index, instance.suffix.clone(), piece));
                continue;
            }
            let described = format!(
                "{}{} ({}), the instance `{}`",
                declaration.name,
                signature,
                kind_of(declaration.kind),
                instance.suffix
            );
            if let Some(at) = instance.pack_use {
                self.refuse(at, &reasons::WHOLE_PACK_READ);
            } else {
                let scope = std::mem::replace(&mut self.candidate_scope, instance.key().scope);
                self.function(
                    index,
                    Some(&instance.suffix),
                    &instance.signature,
                    &instance.body,
                    &described,
                );
                self.candidate_scope = scope;
            }
            let piece = self.close();
            self.instanced.push((index, instance.suffix.clone(), piece));
        }
        if instances.instanced(program, self.module, index) {
            return;
        }
        let described = format!(
            "{}{} ({})",
            declaration.name,
            signature,
            kind_of(declaration.kind)
        );
        self.function(index, None, signature, body, &described);
    }

    /// Writes into the piece the function `index` of the module, or its
    /// instance `instance`, of `signature` and `body`. `described` is
    /// what its comment calls it.
    fn function(
        &mut self,
        index: usize,
        instance: Option<&str>,
        signature: &Signature,
        body: &Body,
        described: &str,
    ) {
        let program = self.program;
        let declaration = &program.modules[self.module].declarations[index];
        let (namespace, name) = names::placed(program, self.module, index, instance);
        let local_names = names::LocalNames::of(&body.locals);
        let Some(lowered) = self.functions.get((self.module, index), instance) else {
            self.refuse(declaration.at, &reasons::VALUE_FUNCTION_BODY);
            return;
        };
        let at = declaration.at;
        let Some(parts) = self.head(&name, signature, body, &local_names, at) else {
            return;
        };
        let (prototype, head) = parts.render(&[]);
        // Depending on how the native parameters are passed, a debugger
        // may enter on the signature or on the opening brace.
        let mut text = self.debug_stamp(declaration.at, format!("{head}\n"));
        let body_start = text.len();
        text.push_str(&self.debug_stamp(declaration.at, "{\n".to_string()));
        // FN-20: "A value function's lines are checked at each call,
        // before its body". An instance's have its arguments in place.
        let expectations = self.expectations_of(index, instance);
        let guarded = expectations.map(|expectations| {
            let names = names::LocalNames::with_parameters(
                &local_names,
                signature.parameters.len(),
                &expectations.locals,
            );
            (expectations, names)
        });
        let scope = Scope::with_names(program, body, local_names).for_function(lowered);
        if self
            .guarded_value_body(
                scope,
                signature.result.as_ref(),
                declaration.at,
                &lowered.body,
                guarded
                    .as_ref()
                    .map(|(expectations, names)| (*expectations, names, lowered)),
                &mut text,
            )
            .is_none()
        {
            return;
        }
        let end = declaration.span().end;
        text.push_str(&self.debug_end(declaration.at, end, "}\n".to_string()));
        let place = self.place_of(index);
        let comment = format!("// {described}, {place}\n");
        self.piece.declaration = within(namespace.as_deref(), &format!("{comment}{prototype};\n"));
        self.piece.text = within(namespace.as_deref(), &format!("{comment}{text}"));

        if lowered.list_calls.iter().any(Option::is_some) {
            self.piece.window_overload = Some(Box::new(WindowOverload {
                namespace,
                head: parts,
                directive: self.debug_position(at),
                body: text[body_start..].to_string(),
            }));
        }
    }

    /// Writes the statements of the body of a function written in place,
    /// which its call holds as it is typed, including its own ERR-5 failure
    /// propagation. The caller has already written the head.
    pub(super) fn value_body(
        &mut self,
        scope: Scope<'_>,
        result: Option<&Type>,
        at: Location,
        text: &mut String,
    ) -> Option<()> {
        let typed = self.value_block(&scope.body.statements, &scope.body.locals);
        self.guarded_value_body(scope, result, at, &typed, None, text)
    }

    /// Writes `block`, the statements of the body, with the guards of the
    /// function's `expect` lines, `guarded`, with the names of their locals,
    /// before them (FN-20). A condition that raises a contextual failure, a
    /// `result<T, error>` given where its T is expected, returns it as the
    /// function's own (ERR-5), as the body's do: the guards are inside the
    /// same catch, which the scope's propagation plan asks for.
    fn guarded_value_body(
        &mut self,
        mut scope: Scope,
        result: Option<&Type>,
        at: Location,
        block: &Block,
        guarded: Option<(&Expectations, &names::LocalNames, &Function)>,
        text: &mut String,
    ) -> Option<()> {
        let propagates = scope.propagation();
        text.push_str(&self.enter_body());
        scope.result = result.cloned();
        let guard = |emitter: &mut Self, depth: usize, text: &mut String| {
            if let Some((expectations, names, function)) = guarded {
                let guards: Vec<Guard> = expectations
                    .lines
                    .iter()
                    .zip(&function.checks)
                    .map(|(line, check)| Guard {
                        holds: Some(&check.holds),
                        ..Guard::always(line)
                    })
                    .collect();
                emitter.guards(expectations, &guards, names, Some(function), depth, text);
            }
        };
        if (propagates.result || propagates.nullable)
            && let Some(Type::Result { error, .. }) = result
        {
            let error = self.written_type(error, at)?;
            let library = runtime::NAMESPACE;
            // ERR-5: only a contextual return becomes the function's
            // error. Execution failures still leave it by their own route.
            text.push_str(&format!("{INDENT}try\n{INDENT}{{\n"));
            guard(self, 2, text);
            self.code_block(&mut scope, block, 2, text);
            text.push_str(&format!(
                "{INDENT}}}\n{INDENT}catch (const ::{library}::return_error<{error}>& failure_)\n{INDENT}{{\n{INDENT}{INDENT}return ::std::unexpected(failure_.value);\n{INDENT}}}\n"
            ));
        } else {
            guard(self, 1, text);
            self.code_block(&mut scope, block, 1, text);
        }
        Some(())
    }

    /// Where declaration `index` of the module is written, for a
    /// comment above what it is written as: the module, the file's part
    /// name where it has one, and the line, counted from 1.
    pub(super) fn place_of(&self, index: usize) -> String {
        let declared = &self.program.modules[self.module];
        let declaration = &declared.declarations[index];
        let part = declared
            .files
            .get(declaration.file)
            .and_then(|file| file.part.as_deref());
        let line = self.line_of(declaration.at);
        match part {
            Some(part) => format!("module {} part {part}, line {line}", declared.path),
            None => format!("module {}, line {line}", declared.path),
        }
    }

    /// A function's head: its result type, `name` and its parameters,
    /// as its prototype has it, and as its definition does, with each
    /// parameter `[[maybe_unused]]`, since a body need not read every
    /// one. A parameter is taken as `types::by_value` says, or as a
    /// `const` reference; a `var` one as a reference to its place
    /// (FN-15). `None` where one of the types is not written yet, which
    /// is reported at `at`.
    pub(super) fn head(
        &mut self,
        name: &str,
        signature: &Signature,
        body: &Body,
        local_names: &names::LocalNames,
        at: Location,
    ) -> Option<Head> {
        let result = match &signature.result {
            Some(ty) => self.written_type(ty, at)?,
            None => "void".to_string(),
        };
        let mut parameters = Vec::new();
        let mut borrowed = Vec::new();
        for (local, parameter) in signature.parameters.iter().enumerate() {
            let taken = match &parameter.ty {
                // FN-14, ERR-14: hidden captures hold the endpoint;
                // the callable decides when to read it.
                Type::Endpoint(payload) => self.bound_child_type(payload, parameter.at)?,
                ty => {
                    let written = self.written_type(ty, parameter.at)?;
                    parameter_type(self.program, ty, parameter.var, &written)
                }
            };
            // FN-14, FN-17: an anonymous helper imports caller captures as
            // leading locals, which may share a spelling with a branch-local
            // declaration inside the body. Name each parameter from the body's
            // local table so declarations and reads agree.
            let param_name = if local < body.locals.len() {
                local_names.local(&body.locals, local)
            } else {
                names::identifier(&parameter.name)
            };
            let samples = match &parameter.ty {
                Type::List {
                    element,
                    size: None,
                } if !parameter.var => {
                    let element = self.named_type(element)?;
                    let library = runtime::NAMESPACE;
                    let view = format!("::{library}::window_samples<{element}>");
                    Some(format!("const {view}& {param_name}"))
                }
                _ => None,
            };
            borrowed.push(samples);
            parameters.push(format!("{taken} {param_name}"));
        }
        Some(Head {
            result_and_name: format!("{result} {name}"),
            parameters,
            borrowed,
        })
    }

    /// Writes constant `index` of the module (UNIT-13): a function that
    /// makes its value the first time it is read, and gives a reference
    /// to that one value each time.
    pub(super) fn constant(&mut self, index: usize) {
        let program = self.program;
        let declared = &program.modules[self.module];
        let declaration = &declared.declarations[index];
        let at = declaration.at;
        let (Some(Detail::Constant(ty)), Some(Some(value))) =
            (declared.details.get(index), declared.constants.get(index))
        else {
            self.refuse(at, &reasons::CONSTANT_VALUE);
            return;
        };
        let Some(written) = self.written_type(ty, at) else {
            return;
        };
        let (namespace, name) = names::placed(program, self.module, index, None);
        let source = &value.value;
        let body = value.clone().into_body();
        // UNIT-13, EXPR-5: the checked initializer has its own cold
        // locals. The ordinary block writer encloses their statements
        // in an expression, inside this constant's one static value.
        if !self.check_any_conversion(ty, &value.value) {
            return;
        }
        let mut scope = Scope::cold(program, &body);
        let value = self.expression(&mut scope, &value.value);
        if !scope.before.is_empty() {
            self.refuse(at, &reasons::CONSTANT_FAILURE);
            return;
        }
        let place = self.place_of(index);
        let comment = format!("// const {}: {ty} (UNIT-13), {place}\n", declaration.name);
        // TIME-13, condition 3: "A constant that is a pool is one pool in each
        // run", and a program may have several runs, so no `static` holds it.
        let pool = super::endpoints::pool(program, ty);
        let value = if !pool && constant_with_bytes(program, source) {
            in_one_block(&written, &value)
        } else {
            value
        };
        // `run_pools::constant` does so itself.
        let value = if pool || Constant::simple_initializer(program, self.module, index) {
            value
        } else {
            format!(
                "::{}::module_constant([&]() -> {written} {{ return {value}; }})",
                runtime::NAMESPACE
            )
        };
        // The HGL file and line of the value, which a failure of it names.
        let init = if pool {
            format!(
                "{INDENT}static const char which_{{}};\n\
                 {INDENT}return ::{}::run_pools::constant(&which_, [&]() -> {written} {{ return {value}; }});\n",
                runtime::NAMESPACE
            )
        } else {
            format!("{INDENT}static const {written} value_ = {value};\n")
        };
        let init = match self.line_directive(at) {
            Some(directive) => super::stamped(&directive, &init),
            None => init,
        };
        let returned = if pool {
            String::new()
        } else {
            format!("{INDENT}return value_;\n")
        };
        self.piece.declaration = within(
            namespace.as_deref(),
            &format!("{comment}const {written}& {name}();\n"),
        );
        self.piece.text = within(
            namespace.as_deref(),
            &format!("{comment}const {written}& {name}()\n{{\n{init}{returned}}}\n"),
        );
    }
}

/// The constant expression `value`, of the C++ type `ty`, evaluated with each
/// `bytes` in one block, and those it gives put into one (TYPE-24, conditions
/// 3 and 5).
pub(super) fn in_one_block(ty: &str, value: &str) -> String {
    format!(
        "::{}::constant_value<{ty}>([&]() -> {ty} {{ return {value}; }})",
        runtime::NAMESPACE
    )
}

/// How a parameter of type `ty`, written `written`, is taken: as it is
/// where it is small, by a `const` reference otherwise, and a `var` one
/// by a reference to its place (FN-15).
pub(super) fn parameter_type(
    program: &hgl_analyser::Program,
    ty: &Type,
    var: bool,
    written: &str,
) -> String {
    if var {
        format!("{written}&")
    } else if by_value(program, ty) {
        written.to_string()
    } else {
        format!("const {written}&")
    }
}

/// `text`, inside the namespace `namespace` where there is one, under
/// the module's own.
fn within(namespace: Option<&str>, text: &str) -> String {
    match namespace {
        Some(namespace) => {
            format!("namespace {namespace}\n{{\n{text}}}  // namespace {namespace}\n")
        }
        None => text.to_string(),
    }
}

/// What a declaration of `kind` is called in a comment.
fn kind_of(kind: hgl_analyser::DeclarationKind) -> &'static str {
    match kind {
        hgl_analyser::DeclarationKind::Implementation(..) => "candidate `impl const fn`",
        _ => "`const fn`",
    }
}
