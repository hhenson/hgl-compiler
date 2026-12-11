//! The values a body reads as compile-time constants: the value a module
//! constant is written with, the defaults of parameters and of fields, the
//! identity of an operator, and a constant written where a generic value
//! parameter takes one (UNIT-8, UNIT-13, GEN-8, GEN-9).
//! Part of the typing pass ([`super`]); what a constant
//! comes to is worked out by [`crate::constant`].

use std::cell::RefCell;
use std::collections::HashMap;

use hgl_diagnostics::{Category, Diagnostics, Location};
use hgl_parser::{HasSpan, SyntaxKind, SyntaxNode};
use hgl_source::FileId;

use super::expressions::written_null;
use super::fit::{not_null, whole};
use super::inference::placed;
use super::{InstanceSites, PackInputs, PackTypes, Tables, Typer, sites_in, tables};
use crate::constant::{Fault, Scope, Typed};
use crate::declared::{names_parameter, substitute_within};
use crate::hir::{
    Body, Callee, DefaultExpr, Expr, ExprKind, TypePackArgument, Value, walk_statements_mut,
};
use crate::program::{Declaration, DeclarationKind, Program, Role};
use crate::syntax::{child, name_token, pack_key_branches, tokens, ungrouped};
use crate::syntax::{default_of, field_initializer, parameters};
use crate::types::{
    Argument, CallArguments, Constant, ConstantValue, Detail, FieldRef, GenericKind,
    GenericParameter, Parameter, Signature, StructType, Type,
};
use crate::{codes, error};

impl<'a> Typer<'a> {
    /// GEN-18: a configured call with a law's name is an ordinary call,
    /// so its configuration and positional arguments are checked in the
    /// default's defining scope (UNIT-7, EXPR-5). GEN-2 gives the call its
    /// declared result type.
    pub(super) fn check_configured_law_defaults(&mut self) {
        let syntax = self.env.declaration.syntax.syntax_node().clone();
        let defaults: Vec<_> = self
            .env
            .signature
            .generics
            .iter()
            .filter_map(|generic| {
                let GenericKind::Value(expected) = &generic.kind else {
                    return None;
                };
                let default = generic_default(&syntax, generic)?;
                Some((default, expected))
            })
            .filter(|(default, _)| {
                let span = default.span();
                let call = ungrouped(default.clone());
                call.kind() == SyntaxKind::CallExpr
                    && child(&call, SyntaxKind::OperatorConfig).is_some_and(|config| {
                        config
                            .children()
                            .any(|entry| entry.kind() == SyntaxKind::ConfigArg)
                    })
                    && child(&call, SyntaxKind::NameExpr)
                        .and_then(|callee| name_token(&callee))
                        .is_some_and(|name| matches!(name.text(), "associative" | "commutative"))
                    && !self
                        .results
                        .diagnostics
                        .as_slice()
                        .iter()
                        .any(|diagnostic| {
                            diagnostic.primary.file == self.env.file
                                && diagnostic.primary.span.start >= span.start
                                && diagnostic.primary.span.end <= span.end
                        })
            })
            .collect();
        for (default, expected) in defaults {
            let mut mark = self.mark();
            self.expression(&default, Some(expected));
            self.results.discard_selections(&mark.results);
            self.restore_read(&mut mark, false);
        }
    }

    /// GEN-9: the identity is read independently against every concrete
    /// domain named by its clause, allowing the usual EXPR-5 widening.
    pub(super) fn property_identities(mut self) {
        for clause in property_clauses(self.env.declaration.syntax.syntax_node()) {
            for property in clause
                .children()
                .filter(|part| part.kind() == SyntaxKind::OperatorProperty)
            {
                if !name_token(&property).is_some_and(|name| name.text() == "identity") {
                    continue;
                }
                let Some(identity) = property.children().next() else {
                    continue;
                };
                for domain in property_domains(&clause) {
                    let Some(&expected) =
                        self.env.written.get(&(self.env.file, domain.span().start))
                    else {
                        continue;
                    };
                    if names_parameter(expected) || matches!(expected, Type::Unknown) {
                        continue;
                    }
                    // Keep only the diagnostics from each read.
                    let mut mark = self.mark();
                    let value = self.expression(&identity, Some(expected));
                    self.fit(value, expected, "the identity's domain");
                    self.results.discard_selections(&mark.results);
                    self.restore_read(&mut mark, false);
                }
            }
        }
    }

    /// The value a constant is written with, read as a value of
    /// `expected`, the type it is written with (UNIT-13): "Its
    /// expression is a const expression (EXPR-5) checked against T ...
    /// It reads no parameter, local, temporal value, or capability."
    /// The typer is made with no parameter, so none is in scope.
    pub(super) fn constant(mut self, expected: &Type) -> Option<DefaultExpr> {
        let syntax = self.env.declaration.syntax.syntax_node().clone();
        // The expression is what follows the type: the one child that
        // is no type.
        let ty = crate::syntax::type_child(&syntax);
        let written = syntax.children().find(|child| Some(child) != ty.as_ref())?;
        // A type that is no ordinary value type has been reported
        // (TYPE-12), and the expression is then held to none.
        let expected = if shaped(expected) {
            &Type::Unknown
        } else {
            expected
        };
        let value = self.expression(&written, Some(expected));
        let place = format!("the constant `{}`", self.env.declaration.name);
        let value = self.fit(value, expected, &place);
        Some(self.take_default(value))
    }

    /// The default of each parameter of the declaration (UNIT-8), read
    /// as a value of the parameter's type; `None` for a parameter with
    /// none.
    ///
    /// A default is cold and reads no formal argument (UNIT-7), so it
    /// is read apart from the body. A generic parameter's default is
    /// checked again when an omitted argument gives it a concrete type.
    pub(super) fn defaults(mut self) -> Vec<Option<DefaultExpr>> {
        self.flow.locals.clear();
        self.flow.declared.clear();
        self.flow.assigned.clear();
        let signature = self.env.signature;
        let syntax = self.env.declaration.syntax.syntax_node().clone();
        signature
            .parameters
            .iter()
            .map(|parameter| {
                if !parameter.has_default {
                    return None;
                }
                let written = default_at(&syntax, parameter)?;
                let reported = self.results.diagnostics.len();
                // FN-1 has already rejected a temporal shape in a
                // value declaration or a `const` parameter.
                let invalid_shape = shaped(&parameter.ty)
                    && (parameter.constant
                        || self.env.declaration.kind.role() == Some(Role::Value));
                // TYPE-12 permits a native value parameter to borrow an
                // endpoint. UNIT-7/8 still hold its cold default to that
                // place: keep the endpoint expectation so the existing
                // TIME-9 reader checks the binding, even for an unknown T.
                let borrowed_endpoint = matches!(parameter.ty, Type::Endpoint(_))
                    && matches!(
                        self.env.declaration.kind,
                        DeclarationKind::NativeFunction(Role::Value)
                            | DeclarationKind::NativeImplementation(Role::Value)
                            | DeclarationKind::NativeCandidate(Role::Value, _)
                            | DeclarationKind::NativeCandidateImplementation(Role::Value)
                    );
                let expected = if borrowed_endpoint {
                    &parameter.ty
                } else if invalid_shape {
                    &Type::Unknown
                } else {
                    parameter_default_type(&parameter.ty, written_null(&written))
                };
                let expected = if !borrowed_endpoint && names_parameter(expected) {
                    &Type::Unknown
                } else {
                    expected
                };
                let value = self.expression(&written, Some(expected));
                let place = format!("the parameter `{}`", parameter.name);
                // TYPE-12: "A `signal` input takes no default but
                // `null`": it has no payload a constant could supply.
                let signal = matches!(parameter.ty.omission_removed(), Type::Signal);
                if signal && !matches!(value.kind, ExprKind::Literal(Value::Null)) {
                    self.results.diagnostics.emit(error(
                        Category::Type,
                        codes::TYPE_MISMATCH,
                        value.at,
                        format!("{place} is a `signal`, which takes no default but `null`"),
                        "TYPE-12",
                    ));
                    return Some(self.take_default(value));
                }
                let value = self.fit_default(value, &parameter.ty, expected, &place);
                // ERR-9: reject a failure this reader can establish.
                // Calls the constant reader cannot evaluate are still
                // checked by the ordinary expression reader.
                if !invalid_shape
                    && self.results.diagnostics.len() == reported
                    && self
                        .typed_in(self.env.file, &written, Some(expected))
                        .is_ok_and(|constant| constant.evaluation_failed())
                {
                    self.report_failed_default(value.at, &parameter.name);
                }
                Some(self.take_default(value))
            })
            .collect()
    }

    // UNIT-8, ERR-9: the catalogue's proposed constant.failure row
    // covers parameter and field defaults as well as module constants.
    fn report_failed_default(&mut self, at: Location, name: &str) {
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::CONSTANT_FAILURE,
            at,
            format!("evaluating the default of `{name}` fails"),
            "UNIT-8",
        ));
    }

    /// A window of nullable values also accepts the delta of an arrival,
    /// including a published null (TIME-7, TYPE-11). A field's default
    /// is read as a parameter's is, so both are fitted here.
    pub(super) fn fit_default(
        &mut self,
        value: Expr,
        declared: &Type,
        expected: &Type,
        place: &str,
    ) -> Expr {
        let ty = declared.omission_removed();
        if let Type::RollingWindow { value: arrival, .. } = ty {
            let delta = Type::delta(ty.clone());
            if delta != **arrival
                && !self.admits(expected, &value.ty)
                && self.admits(&delta, &value.ty)
            {
                return value;
            }
        }
        self.fit(value, expected, place)
    }

    /// The default of each field the struct writes, read as a value of
    /// the field's type; `None` for a field with none. `read` is the
    /// struct the typer was made for.
    ///
    /// TYPE-4: "A typed field introduction fixes its type and
    /// optionality ... An untyped inherited override changes only the
    /// construction default of a field a parent has." So `name = value`
    /// is read against the type the struct has that field with, the
    /// parent's arguments in place. UNIT-8: "Defaults remain
    /// required-constant/cold expressions checked against the expected
    /// type."
    ///
    /// A default is cold, as a parameter's is: it reads no field of the
    /// struct (UNIT-7, which the resolver holds it to). A field whose
    /// type names a generic parameter of the struct has a type only a
    /// construction gives, and its default is not held to one. One of a
    /// temporal shape publishes an ordinary value, as a parameter's
    /// does: a window's arrival (TYPE-11) and an atomic's whole payload
    /// (TYPE-9).
    pub(super) fn field_defaults(mut self, read: &StructType) -> Vec<Option<DefaultExpr>> {
        let syntax = self.env.declaration.syntax.syntax_node().clone();
        let own: Vec<Location> = read.generics.iter().map(|generic| generic.at).collect();
        read.fields
            .iter()
            .map(|field| {
                if !field.has_default {
                    return None;
                }
                let written = field_initializer(&syntax, field)?;
                // The type the struct has the field with: the one
                // written, or for `name = value` the parent's.
                let declared = match &field.ty {
                    Some(ty) => Some(ty),
                    None => read
                        .members
                        .iter()
                        .find(|member| member.name == field.name)
                        .map(|member| &member.ty),
                };
                let ty = declared.map_or(Type::Unknown, |ty| placed(ty.clone(), &own));
                // "Only an optional field's default may be null": a
                // `null` on any other field is reported as that
                // (`field.null_default`), and not again as no value of
                // the field's type.
                let judged = field.null_default && !matches!(ty, Type::Nullable(_));
                // UNIT-8: the default is read as a value of what the
                // field's type publishes: a window's arrival (TYPE-11)
                // and an `atomic<...>` of a composite's whole payload
                // (TYPE-9).
                let expected = if judged {
                    Type::Unknown
                } else {
                    parameter_default_type(&ty, field.null_default).clone()
                };
                let invalid_shape = shaped(&ty);
                let reported = self.results.diagnostics.len();
                let value = self.expression(&written, Some(&expected));
                let place = format!("the field `{}`", field.name);
                let value = self.fit_default(value, &ty, &expected, &place);
                // UNIT-8, ERR-9: a field default is required constant,
                // with the same evaluation order as a parameter default.
                if !invalid_shape
                    && !judged
                    && self.results.diagnostics.len() == reported
                    && self
                        .typed_in(self.env.file, &written, Some(&expected))
                        .is_ok_and(|constant| constant.evaluation_failed())
                {
                    self.report_failed_default(value.at, &field.name);
                }
                Some(self.take_default(value))
            })
            .collect()
    }

    /// Keep local IDs relative to this default alone (UNIT-7).
    fn take_default(&mut self, value: Expr) -> DefaultExpr {
        self.flow.declared.clear();
        self.flow.assigned.clear();
        self.flow.returned = false;
        DefaultExpr {
            value,
            locals: std::mem::take(&mut self.flow.locals),
        }
    }

    /// What the compile-time constant `node`, written in `file`, reads
    /// as, with nothing yet held to its place's type
    /// (`crate::constant`). A generic value parameter of the declaration
    /// being read is held as that parameter, of its declared type.
    pub(super) fn typed_in(
        &self,
        file: FileId,
        node: &SyntaxNode,
        expected: Option<&Type>,
    ) -> Result<Typed, Fault> {
        let parameter = |at: Location| {
            self.env
                .signature
                .generics
                .iter()
                .find(|generic| generic.at == at)
                .and_then(|generic| match &generic.kind {
                    GenericKind::Value(ty) => Some(ty.clone()),
                    _ => None,
                })
        };
        let instance = if self.flow.field_passes.is_empty() {
            &[][..]
        } else {
            self.env.instance()
        };
        let arguments: Vec<_> = self
            .flow
            .field_passes
            .iter()
            .chain(instance)
            .map(|(at, value)| (*at, value))
            .collect();
        self.typed_in_scope(file, node, expected, &parameter, &arguments)
    }

    fn typed_in_scope(
        &self,
        file: FileId,
        node: &SyntaxNode,
        expected: Option<&Type>,
        parameter: &dyn Fn(Location) -> Option<Type>,
        arguments: &[(Location, &Argument)],
    ) -> Result<Typed, Fault> {
        let binding = |file: FileId, offset: u32| self.binding_at(file, offset);
        let scope = Scope {
            program: self.env.program,
            file,
            binding: &binding,
            parameter,
            arguments,
            type_packs: &[],
            constants: &self.constants,
        };
        crate::syntax::constant_typed(node, expected, &scope)
    }

    /// UNIT-8: a generic argument can make an omitted default's evaluation
    /// fail, including an operand that a short-circuiting guard now reaches.
    pub(super) fn check_default_evaluation(
        &mut self,
        at: Location,
        parameter: &Parameter,
        arguments: &[Argument],
    ) {
        let Some(written) = self.node_at(at) else {
            return;
        };
        let generics = &self.env.signature.generics;
        let map: Vec<_> = generics
            .iter()
            .map(|generic| generic.at)
            .zip(arguments)
            .collect();
        let generic_type = |at: Location| {
            let generic = generics.iter().find(|generic| generic.at == at)?;
            match &generic.kind {
                GenericKind::Value(ty) => Some(substitute_within(ty, &map)),
                _ => None,
            }
        };
        let expected = parameter_default_type(&parameter.ty, written_null(&written));
        if self
            .typed_in_scope(at.file, &written, Some(expected), &generic_type, &map)
            .is_ok_and(|constant| constant.evaluation_failed())
        {
            self.report_failed_default(at, &parameter.name);
        }
    }

    /// What the compile-time constant `node`, written in `file`, comes
    /// to as a value of `expected`, the type its place expects (EXPR-5).
    pub(super) fn read_in(
        &self,
        file: FileId,
        node: &SyntaxNode,
        expected: Option<&Type>,
    ) -> Result<ConstantValue, Fault> {
        let expected = expected.filter(|expected| whole(expected));
        self.typed_in(file, node, expected)
            .and_then(|read| crate::constant::fit(read, expected, self.env.program))
    }

    /// Read a public operator default in its definition scope, with the
    /// types and values the reference gives its generic parameters (GEN-8).
    /// Each parameter keeps its own type while the candidate provides the
    /// expected type of the default expression (EXPR-5).
    pub(super) fn read_instance_default(
        &self,
        file: FileId,
        node: &SyntaxNode,
        expected: &Type,
        (generics, arguments): (&[GenericParameter], &[Argument]),
    ) -> Result<ConstantValue, Fault> {
        let map: Vec<_> = generics
            .iter()
            .map(|generic| generic.at)
            .zip(arguments)
            .collect();
        let parameter = |at: Location| {
            let generic = generics.iter().find(|generic| generic.at == at)?;
            match &generic.kind {
                GenericKind::Value(ty) => Some(substitute_within(ty, &map)),
                _ => None,
            }
        };
        let expected = whole(expected).then_some(expected);
        let read = self.typed_in_scope(file, node, expected, &parameter, &[])?;
        let value = crate::constant::fit(read, expected, self.env.program)?;
        Ok(value.substituted(
            &|at| match map.iter().find(|(declared, _)| *declared == at)?.1 {
                Argument::Constant(given) => Some(given.value.clone()),
                Argument::Type(_) | Argument::NoResult => None,
            },
        ))
    }

    /// [`Typer::read_in`], for a constant written in the file being read.
    pub(super) fn read_constant(
        &self,
        node: &SyntaxNode,
        expected: Option<&Type>,
    ) -> Result<ConstantValue, Fault> {
        self.read_in(self.env.file, node, expected)
    }

    /// Resolves a deferred `type(...)` generic argument value in the current
    /// body scope, preserving operand diagnostics (TYPE-18, GEN-8).
    pub(super) fn resolve_deferred_value(
        &mut self,
        at: Location,
        value: &ConstantValue,
        expected: Option<&Type>,
        place: Option<&str>,
    ) -> ConstantValue {
        match value {
            ConstantValue::DeferredTypeQuery(expr_at) => {
                self.resolve_deferred_constant(*expr_at, expected, place)
            }
            ConstantValue::Type(inner) if crate::constant::type_has_deferred_query(inner) => {
                ConstantValue::Type(Box::new(self.resolve_deferred_in_type(at, inner)))
            }
            other => other.clone(),
        }
    }

    /// Evaluates the deferred constant expression at `expr_at` in the current
    /// body scope (or in its owning file if it came from a declaration default),
    /// emitting operand diagnostics rather than swallowing them (TYPE-18, GEN-8).
    pub(super) fn resolve_deferred_constant(
        &mut self,
        expr_at: Location,
        expected: Option<&Type>,
        place: Option<&str>,
    ) -> ConstantValue {
        let node = if let Some(node) = self.node_at(expr_at) {
            self.remember_type_queries_in(&node);
            node
        } else if let Some((_, _, node)) = super::type_queries::find_node(self.env.program, expr_at)
        {
            let mut queries = Vec::new();
            super::type_queries::outermost_type_queries(&node, &mut queries);
            for query in &queries {
                let query_at = Location::new(expr_at.file, query.span());
                if self.constants.remembered_type(query_at).is_none() {
                    let result = super::type_queries::query_type_into(
                        self.env.program,
                        expr_at.file,
                        query,
                        Some(self.results.diagnostics),
                    );
                    let previous = self.constants.remember_type(query_at, result);
                    self.type_query_locations.push((query_at, previous));
                }
            }
            node
        } else {
            return ConstantValue::Unknown;
        };
        let not_constant = |why: &str| {
            place.map(|place| {
                error(
                    Category::Type,
                    codes::GENERIC_ARGUMENT_CONSTANT,
                    expr_at,
                    format!(
                        "{place} is a generic value parameter, and this is no compile-time \
                         constant: {why}"
                    ),
                    "GEN-8",
                )
            })
        };
        let report = match self.read_in(expr_at.file, &node, expected) {
            Ok(value)
                if crate::constant::worked_out(&value)
                    && !crate::constant::has_deferred_type_query(&value) =>
            {
                return value;
            }
            Ok(_) => not_constant("this compiler does not work out its value"),
            Err(Fault::NotConstant) => not_constant("it is known only when the program runs"),
            Err(fault) => place
                .zip(expected)
                .and_then(|(place, ty)| fault.report(expr_at, place, ty)),
        };
        // A field-name argument can fail at the same source in several passes.
        if let Some(report) = report
            && (!self.env.module.field_name_arguments.contains(&expr_at)
                || !self.results.diagnostics.as_slice().contains(&report))
        {
            self.results.diagnostics.emit(report);
        }
        ConstantValue::Unknown
    }

    /// Resolves any deferred `type(...)` generic arguments inside `ty` in the
    /// current body scope and checks `requires` on newly resolved struct
    /// applications (TYPE-18, GEN-3, GEN-13).
    pub(super) fn resolve_deferred_in_type(&mut self, at: Location, ty: &Type) -> Type {
        if !crate::constant::type_has_deferred_query(ty) {
            return ty.clone();
        }
        let resolved = self.resolve_deferred_in_type_inner(at, ty);
        self.check_resolved_struct_applications(at, &resolved);
        resolved
    }

    fn resolve_deferred_in_type_inner(&mut self, at: Location, ty: &Type) -> Type {
        if !crate::constant::type_has_deferred_query(ty) {
            return ty.clone();
        }
        match ty {
            Type::Named {
                name,
                module,
                declaration,
                arguments,
                kind,
            } => {
                let generics = match self.env.program.modules[*module].details.get(*declaration) {
                    Some(Detail::Struct(read)) => read.generics.as_slice(),
                    _ => &[],
                };
                let mut resolved_args: Vec<Argument> = Vec::with_capacity(arguments.len());
                for (slot, argument) in arguments.iter().enumerate() {
                    let next = match argument {
                        Argument::Type(inner) => {
                            Argument::Type(self.resolve_deferred_in_type_inner(at, inner))
                        }
                        Argument::NoResult => Argument::NoResult,
                        Argument::Constant(constant)
                            if crate::constant::has_deferred_type_query(&constant.value) =>
                        {
                            let (expected, place) = match generics.get(slot) {
                                Some(generic) => {
                                    let expected = match &generic.kind {
                                        GenericKind::Value(pattern) => {
                                            let map: Vec<_> = generics
                                                .iter()
                                                .map(|g| g.at)
                                                .zip(&resolved_args)
                                                .collect();
                                            let substituted = substitute_within(pattern, &map);
                                            whole(&substituted).then_some(substituted)
                                        }
                                        _ => None,
                                    };
                                    (expected, Some(format!("`{}` of `{name}`", generic.name)))
                                }
                                None => (None, None),
                            };
                            let value = if let ConstantValue::DeferredDefaultQuery(default) =
                                constant.value
                            {
                                super::type_queries::applied_default(
                                    self.env.program,
                                    default,
                                    (generics, &resolved_args),
                                    expected.as_ref(),
                                    place.as_deref(),
                                    self.results.diagnostics,
                                )
                            } else {
                                self.resolve_deferred_value(
                                    at,
                                    &constant.value,
                                    expected.as_ref(),
                                    place.as_deref(),
                                )
                            };
                            Argument::Constant(Constant {
                                text: constant.text.clone(),
                                value,
                            })
                        }
                        Argument::Constant(_) => argument.clone(),
                    };
                    resolved_args.push(next);
                }
                Type::Named {
                    name: name.clone(),
                    module: *module,
                    declaration: *declaration,
                    arguments: resolved_args,
                    kind: *kind,
                }
            }
            Type::List { element, size } => Type::List {
                element: Box::new(self.resolve_deferred_in_type_inner(at, element)),
                size: size.as_ref().map(|size| {
                    if crate::constant::has_deferred_type_query(&size.value) {
                        let integer = Type::Scalar(crate::types::Scalar::I64);
                        Constant {
                            text: size.text.clone(),
                            value: self.resolve_deferred_value(
                                at,
                                &size.value,
                                Some(&integer),
                                Some("a list's size"),
                            ),
                        }
                    } else {
                        size.clone()
                    }
                }),
            },
            Type::RollingWindow {
                value,
                maximum,
                minimum,
            } => Type::RollingWindow {
                value: Box::new(self.resolve_deferred_in_type_inner(at, value)),
                maximum: if crate::constant::has_deferred_type_query(&maximum.value) {
                    Constant {
                        text: maximum.text.clone(),
                        value: self.resolve_deferred_value(
                            at,
                            &maximum.value,
                            None,
                            Some("a window's size"),
                        ),
                    }
                } else {
                    maximum.clone()
                },
                minimum: minimum.as_ref().map(|minimum| {
                    if crate::constant::has_deferred_type_query(&minimum.value) {
                        Constant {
                            text: minimum.text.clone(),
                            value: self.resolve_deferred_value(
                                at,
                                &minimum.value,
                                None,
                                Some("a window's minimum size"),
                            ),
                        }
                    } else {
                        minimum.clone()
                    }
                }),
            },
            Type::PackMember { pack, name, key } => Type::PackMember {
                pack: *pack,
                name: name.clone(),
                key: if crate::constant::has_deferred_type_query(&key.value) {
                    Constant {
                        text: key.text.clone(),
                        value: self.resolve_deferred_value(at, &key.value, None, None),
                    }
                } else {
                    key.clone()
                },
            },
            Type::Tuple(elements) => Type::Tuple(
                elements
                    .iter()
                    .map(|element| self.resolve_deferred_in_type_inner(at, element))
                    .collect(),
            ),
            Type::Set(inner) => Type::Set(Box::new(self.resolve_deferred_in_type_inner(at, inner))),
            Type::Dict { key, value } => Type::Dict {
                key: Box::new(self.resolve_deferred_in_type_inner(at, key)),
                value: Box::new(self.resolve_deferred_in_type_inner(at, value)),
            },
            Type::Endpoint(inner) => {
                Type::Endpoint(Box::new(self.resolve_deferred_in_type_inner(at, inner)))
            }
            Type::Atomic(inner) => Type::atomic(self.resolve_deferred_in_type_inner(at, inner)),
            Type::Delta(inner) => Type::delta(self.resolve_deferred_in_type_inner(at, inner)),
            Type::Result { value, error } => Type::Result {
                value: Box::new(self.resolve_deferred_in_type_inner(at, value)),
                error: Box::new(self.resolve_deferred_in_type_inner(at, error)),
            },
            Type::Nullable(inner) => {
                Type::Nullable(Box::new(self.resolve_deferred_in_type_inner(at, inner)))
            }
            Type::Trace { cell, style } => Type::Trace {
                cell: Box::new(self.resolve_deferred_in_type_inner(at, cell)),
                style: *style,
            },
            Type::Function(function) => {
                let mut function = function.as_ref().clone();
                for parameter in &mut function.parameters {
                    let inner = parameter.ty_mut();
                    *inner = self.resolve_deferred_in_type_inner(at, inner);
                }
                function.result = function
                    .result
                    .as_ref()
                    .map(|result| self.resolve_deferred_in_type_inner(at, result));
                Type::Function(Box::new(function))
            }
            _ => ty.clone(),
        }
    }

    /// The constant the default of `generic`, a generic value parameter
    /// of `declaration`, comes to (GEN-2), read as a value of the
    /// parameter's type where that is known, in the file the default is
    /// written in. A default that is not of that type is reported where
    /// it is declared (`signatures`).
    pub(super) fn default_constant(
        &self,
        declaration: &Declaration,
        generic: &GenericParameter,
    ) -> Option<Constant> {
        let default = generic_default(declaration.syntax.syntax_node(), generic)?;
        let file = declaration.at.file;
        let expected = match &generic.kind {
            GenericKind::Value(ty) if !names_parameter(ty) => Some(ty),
            _ => None,
        };
        let value = self
            .read_in(file, &default, expected)
            .unwrap_or(ConstantValue::Unknown);
        Some(Constant {
            text: constant_text(&default),
            value,
        })
    }

    /// Why the constant read as `read` is no compile-time constant this
    /// pass has the value of, for a report: GEN-8, "The value a call
    /// gives a generic value parameter is a compile-time constant ... Any
    /// other rejects." `None` where it is one, or where what is wrong has
    /// been reported.
    pub(super) fn not_constant(read: &Result<ConstantValue, Fault>) -> Option<&'static str> {
        match read {
            Err(Fault::NotConstant) => Some("the compiler does not know its value here"),
            Ok(value) if !crate::constant::worked_out(value) => {
                Some("this compiler does not work out its value")
            }
            _ => None,
        }
    }
}

/// Read a default in its definition, for an omission or for cycle detection.
pub(crate) enum ParameterDefaultRead<'a> {
    /// An omission supplies the concrete generics and the selected place.
    Specialization {
        arguments: &'a [Argument],
        type_packs: &'a [TypePackArgument],
        project: &'a dyn Fn(&Type) -> Type,
    },
    /// An untaken arm still contributes the dependencies it writes (UNIT-8).
    LexicalDependencies,
}

/// UNIT-7: reuse the default's defining scope without any formal arguments.
/// CTRL-16 selects an arm for a concrete omission. UNIT-8 reads both arms
/// to find lexical dependencies independently of that selection.
pub(crate) fn reread_parameter_default(
    program: &Program,
    (module, declaration): (usize, usize),
    default: &DefaultExpr,
    reading: ParameterDefaultRead<'_>,
    diagnostics: &mut Diagnostics,
) -> Option<DefaultExpr> {
    let owner = &program.modules[module];
    let declared = &owner.declarations[declaration];
    let Detail::Callable(read) = &owner.details[declaration] else {
        return None;
    };
    let (index, initialized) =
        read.parameters
            .iter()
            .enumerate()
            .find_map(|(index, parameter)| {
                let initialized = default_at(declared.syntax.syntax_node(), parameter)?;
                let span = initialized.span();
                (parameter.at.file == default.value.at.file
                    && span.start <= default.value.at.span.start
                    && default.value.at.span.start < span.end)
                    .then_some((index, initialized))
            })?;
    let identity: &dyn Fn(&Type) -> Type = &Type::clone;
    let no_arguments: &[Argument] = &[];
    let no_packs: &[TypePackArgument] = &[];
    let lexical = matches!(reading, ParameterDefaultRead::LexicalDependencies);
    let (arguments, type_packs, project) = match reading {
        ParameterDefaultRead::Specialization {
            arguments,
            type_packs,
            project,
        } => (arguments, type_packs, project),
        ParameterDefaultRead::LexicalDependencies => (no_arguments, no_packs, identity),
    };
    let map: Vec<_> = read
        .generics
        .iter()
        .map(|generic| generic.at)
        .zip(arguments)
        .collect();
    let mut signature = super::candidates::in_instance(read, &map);
    // Keep the source location used by default_at, but read only this
    // omitted parameter. Other defaults are independent (UNIT-7).
    signature.parameters = vec![Parameter {
        ty: project(&read.parameters[index].ty),
        ..read.parameters[index].clone()
    }];
    let span = initialized.span();
    let within =
        |(file, start)| file == default.value.at.file && (span.start..span.end).contains(&start);
    let fallback;
    let sites = if let Some(sites) = program.instance_sites.get(module) {
        sites
    } else {
        fallback = InstanceSites::new(owner);
        &fallback
    };
    let body = program.body_tree.as_ref()?.store.owner(declared.owner?);
    let at = Location::new(declared.at.file, body.origin(body.at).span);
    let bindings = sites_in(&sites.bindings, at)
        .iter()
        .map(|&(at, index)| (at, &owner.uses[index].binding))
        .collect();
    let packs = PackTypes::new(&signature.generics, type_packs);
    let guarded: Vec<_> = if type_packs.is_empty() {
        Vec::new()
    } else {
        pack_key_branches(&initialized)
            .map(|arm| arm.span())
            .collect()
    };
    let mut guarded_pack_faults = HashMap::new();
    let mut project_written = |key: (FileId, u32), at: Location, ty: &Type| {
        if guarded
            .iter()
            .any(|arm| arm.start <= at.span.start && at.span.end <= arm.end)
            && let Err(fault) = packs.project(ty, &map)
        {
            guarded_pack_faults.entry(key).or_insert((at, fault));
            return Type::Unknown;
        }
        project(ty)
    };
    let types: Vec<_> = sites_in(&sites.written, at)
        .iter()
        .filter(|&&(at, _)| within(at))
        .map(|&(key, index)| {
            let written = &owner.written[index];
            (key, project_written(key, written.at, &written.ty))
        })
        .collect();
    let written = types.iter().map(|(at, ty)| (*at, ty)).collect();
    let applied_calls: Vec<_> = sites_in(&sites.calls, at)
        .iter()
        .filter(|&&(at, _)| within(at))
        .map(|&(at, index)| {
            let call = &owner.call_arguments[index];
            (
                at,
                CallArguments {
                    at: call.at,
                    arguments: call
                        .arguments
                        .iter()
                        .map(|(location, argument)| {
                            (
                                *location,
                                match argument {
                                    Argument::Type(ty) => {
                                        Argument::Type(project_written(at, *location, ty))
                                    }
                                    _ => crate::instance::placed(argument, &map),
                                },
                            )
                        })
                        .collect(),
                },
            )
        })
        .collect();
    let calls = applied_calls.iter().map(|(at, call)| (*at, call)).collect();
    let selecting = RefCell::new(Vec::new());
    let found = Tables {
        bindings: &bindings,
        written: &written,
        calls: &calls,
        selecting: &selecting,
    };
    let env = super::Env {
        inputs: super::InstanceInputs {
            arguments: Some(map.iter().map(|(at, arg)| (*at, (*arg).clone())).collect()),
            guarded_pack_faults: Some(&guarded_pack_faults),
            // UNIT-7: the types and keys are visible before the values.
            pack_inputs: (!type_packs.is_empty()).then_some(PackInputs {
                values: &[],
                types: &packs,
            }),
            ..Default::default()
        },
        ..super::Env::new(program, owner, declared, &signature, found)
    };
    let mut typer = Typer::from_env(env, found.selecting, diagnostics);
    typer.modes.lexical_default_dependencies = lexical;
    typer.defaults().pop().flatten()
}

impl Program {
    /// TYPE-5 and UNIT-7: read the default in the defining struct's
    /// lexical scope, with its generic arguments and the applied field type.
    /// Returns none when the applied default cannot be read as that type.
    pub fn specialize_field_default(
        &self,
        field: FieldRef,
        arguments: &[Argument],
        expected: &Type,
    ) -> Option<DefaultExpr> {
        let owner = self.modules.get(field.module)?;
        let declared = owner.declarations.get(field.declaration)?;
        let Detail::Struct(read) = owner.details.get(field.declaration)? else {
            return None;
        };
        let member = read.fields.get(field.field)?;
        let initialized = field_initializer(declared.syntax.syntax_node(), member)?;
        let map: Vec<_> = read
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(arguments)
            .collect();
        let signature = super::candidates::in_instance(&Signature::of_struct(read), &map);
        let (bindings, mut written, mut calls) = tables(owner);
        let span = initialized.span();
        let within =
            |(file, start)| file == member.at.file && (span.start..span.end).contains(&start);
        // A written type or call argument in the expression can refer to
        // the struct's generic parameters, just as its local values can.
        let types: Vec<_> = written
            .iter()
            .filter(|&(&at, _)| within(at))
            .map(|(&at, ty)| (at, substitute_within(ty, &map)))
            .collect();
        written.extend(types.iter().map(|(at, ty)| (*at, ty)));
        let applied_calls: Vec<_> = calls
            .iter()
            .filter(|&(&at, _)| within(at))
            .map(|(&at, call)| {
                (
                    at,
                    CallArguments {
                        at: call.at,
                        arguments: call
                            .arguments
                            .iter()
                            .map(|(at, argument)| (*at, crate::instance::placed(argument, &map)))
                            .collect(),
                    },
                )
            })
            .collect();
        calls.extend(applied_calls.iter().map(|(at, call)| (*at, call)));
        let selecting = RefCell::new(Vec::new());
        let mut diagnostics = Diagnostics::new();
        let defaults = Tables {
            bindings: &bindings,
            written: &written,
            calls: &calls,
            selecting: &selecting,
        };
        let env = super::Env {
            inputs: super::InstanceInputs {
                arguments: Some(map.iter().map(|(at, arg)| (*at, (*arg).clone())).collect()),
                ..Default::default()
            },
            ..super::Env::new(self, owner, declared, &signature, defaults)
        };
        let mut typer = Typer::from_env(env, defaults.selecting, &mut diagnostics);
        let value = typer.expression(&initialized, Some(expected));
        let value = typer.fit(value, expected, &format!("the field `{}`", member.name));
        let parameter = |at| {
            let generic = signature.generics.iter().find(|generic| generic.at == at)?;
            match &generic.kind {
                GenericKind::Value(ty) => Some(ty.clone()),
                _ => None,
            }
        };
        // UNIT-8 and ERR-9: an argument can make evaluation of the cold
        // default fail when the generic declaration alone could not tell.
        let failed = typer
            .typed_in_scope(
                member.at.file,
                &initialized,
                Some(expected),
                &parameter,
                &map,
            )
            .is_ok_and(|constant| constant.evaluation_failed());
        let mut body = typer.take_default(value).into_body();
        if failed || diagnostics.has_errors() {
            return None;
        }
        record_field_default_lambda_arguments(&mut body, arguments);
        super::record(self, &mut body, false);
        Some(DefaultExpr::from_body(body))
    }
}

/// GEN-13 and FN-17: the same lambda in a reread field default can hold
/// different values and types for different applications of its struct.
fn record_field_default_lambda_arguments(body: &mut Body, arguments: &[Argument]) {
    walk_statements_mut(&mut body.statements, &mut |expression| {
        let callee = match &mut expression.kind {
            ExprKind::Call { callee, .. } => callee,
            ExprKind::StaticCallable(callee) => callee.as_mut(),
            _ => return,
        };
        if let Callee::Anonymous(function) = callee {
            function
                .specialization
                .generics
                .extend_from_slice(arguments);
            record_field_default_lambda_arguments(&mut function.body, arguments);
        }
    });
}

/// UNIT-7 and FN-4/17: resolve an excluded name against the paired
/// callable role, in every branch of each written default. The generic,
/// parameter and field default evaluators continue to execute their own arms.
pub(super) fn check_default_names(
    program: &Program,
    module: &crate::program::Module,
    index: usize,
    found: Tables<'_>,
    diagnostics: &mut Diagnostics,
) {
    let declaration = &module.declarations[index];
    let written = declaration.syntax.syntax_node();
    let struct_signature;
    let mut defaults = Vec::new();
    let signature = match &module.details[index] {
        Detail::Callable(signature) => {
            defaults.extend(
                signature
                    .parameters
                    .iter()
                    .filter(|parameter| parameter.has_default)
                    .filter_map(|parameter| {
                        Some((default_at(written, parameter)?, Some(&parameter.ty)))
                    }),
            );
            signature
        }
        Detail::Struct(read) => {
            defaults.extend(
                read.fields
                    .iter()
                    .filter(|field| field.has_default)
                    .filter_map(|field| {
                        let ty = field.ty.as_ref().or_else(|| {
                            read.members
                                .iter()
                                .find(|member| member.name == field.name)
                                .map(|member| &member.ty)
                        });
                        Some((field_initializer(written, field)?, ty))
                    }),
            );
            struct_signature = Signature::of_struct(read);
            &struct_signature
        }
        _ => return,
    };
    defaults.extend(signature.generics.iter().filter_map(|generic| {
        let GenericKind::Value(ty) = &generic.kind else {
            return None;
        };
        Some((generic_default(written, generic)?, Some(ty)))
    }));
    for (default, expected) in defaults {
        let span = default.span();
        let mut pending: Vec<_> = module
            .paired_default_names
            .keys()
            .copied()
            .filter(|at| {
                at.file == declaration.at.file
                    && span.start <= at.span.start
                    && at.span.end <= span.end
            })
            .collect();
        if pending.is_empty() {
            continue;
        }
        let mut typer = Typer::bare(program, module, declaration, signature, found, diagnostics);
        typer.modes.lexical_default_dependencies = true;
        typer.results.default_name_visits = Some(Vec::new());
        let mark = typer.mark();
        let before = typer.results.diagnostics.len();
        typer.expression(&default, expected);
        // Open pack expansion and cold branches need not elaborate all
        // expressions. Visit still-unread call sites in source-tree order:
        // a containing call first supplies a reference's FN-17 template.
        // Keep only the namespace diagnostics from these speculative reads.
        let mut visited = 0;
        for site in default.descendants().skip(1).filter(|node| {
            matches!(
                node.kind(),
                SyntaxKind::CallExpr
                    | SyntaxKind::TypedConstructor
                    | SyntaxKind::UndecidedConstructor
                    | SyntaxKind::FnExpr
            )
        }) {
            if let Some(visits) = &typer.results.default_name_visits {
                for at in &visits[visited..] {
                    pending.retain(|other| other != at);
                }
                visited = visits.len();
            }
            if pending.is_empty() {
                break;
            }
            let range = site.span();
            if pending
                .iter()
                .any(|at| range.start <= at.span.start && at.span.end <= range.end)
            {
                typer.expression(&site, None);
            }
        }
        // The normal default reader owns all other diagnostics.
        let selected: Vec<_> = typer.results.diagnostics.as_slice()[before..]
            .iter()
            .filter(|report| {
                module.paired_default_names.values().any(|readings| {
                    readings.type_errors.contains(report) || readings.value_error == **report
                })
            })
            .cloned()
            .collect();
        typer.take_back(mark, false);
        for report in selected {
            if !typer.results.diagnostics.as_slice().contains(&report) {
                typer.results.diagnostics.emit(report);
            }
        }
    }
}

/// The default a declaration writes for its generic value parameter
/// `generic` (GEN-2).
pub(crate) fn generic_default(
    declaration: &SyntaxNode,
    generic: &GenericParameter,
) -> Option<SyntaxNode> {
    let written = child(declaration, SyntaxKind::GenericParams)?
        .children()
        .filter(|parameter| parameter.kind() == SyntaxKind::GenericParam)
        .find(|parameter| {
            tokens(parameter)
                .take_while(|token| token.kind() != SyntaxKind::Colon)
                .any(|token| token.span().start == generic.at.span.start)
        })?;
    default_of(&written)
}

/// A constant as it is written, for messages: `Constant::text`.
pub(super) fn constant_text(node: &SyntaxNode) -> String {
    node.text().to_string().trim().to_string()
}

/// The default a declaration writes for `parameter`, one of its own.
pub(super) fn default_at(
    declaration: &SyntaxNode,
    parameter: &crate::types::Parameter,
) -> Option<SyntaxNode> {
    let written = parameters(declaration).into_iter().find(|written| {
        tokens(written)
            .take_while(|token| token.kind() != SyntaxKind::Colon)
            .any(|token| token.span().start == parameter.at.span.start)
    })?;
    default_of(&written)
}

/// UNIT-8: a temporal input's default is the ordinary value its
/// constant can publish. A window takes one arrival (TYPE-11); an
/// atomic takes its whole payload (TYPE-9). Written null marks omission.
pub(super) fn parameter_default_type(ty: &Type, null: bool) -> &Type {
    match ty.omission_removed() {
        Type::RollingWindow { value, .. } | Type::Atomic(value) if !null => value,
        Type::RollingWindow { .. } | Type::Atomic(_) | Type::Signal | Type::Endpoint(_) => {
            &Type::Unknown
        }
        _ => ty,
    }
}

/// True for a type that is a temporal shape and no ordinary value
/// type, under a `?` or not: a window, an atomic, a signal, an
/// endpoint. What a default of one is held to is not settled.
fn shaped(ty: &Type) -> bool {
    matches!(
        not_null(Some(ty)),
        Some(Type::RollingWindow { .. } | Type::Atomic(_) | Type::Signal | Type::Endpoint(_))
    )
}

/// The GEN-9 property clauses written on an operator.
fn property_clauses(declaration: &SyntaxNode) -> impl Iterator<Item = SyntaxNode> {
    declaration
        .children()
        .filter(|node| node.kind() == SyntaxKind::OperatorProperties)
}

/// Each domain a GEN-9 property clause names, in source order.
fn property_domains(clause: &SyntaxNode) -> impl Iterator<Item = SyntaxNode> {
    clause
        .children()
        .filter(|node| crate::syntax::is_type(node.kind()))
}
