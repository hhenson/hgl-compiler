//! The values a body reads as compile-time constants: the value a module
//! constant is written with, the defaults of parameters and of fields, the
//! identity of an operator, and a constant written where a generic value
//! parameter takes one (UNIT-8, UNIT-13, GEN-8, GEN-9).
//! Part of the typing pass ([`super`]); what a constant
//! comes to is worked out by [`crate::constant`].

use std::cell::RefCell;

use super::Written;
use crate::body::{
    Slot, Term,
    terms::{Head, Match, Role as InputRole},
    walk,
};
use hgl_diagnostics::{Category, Diagnostics, Location};

use super::fit::{fixed_list_for_parameter, not_null, whole};
use super::inference::placed;
use super::operands::{Read, SourceUse, written_default_at, written_generic_default};
use super::{PackInputs, PackTypes, Tables, Typer, tables};
use crate::constant::{Fault, Scope, Typed};
use crate::declared::{names_parameter, substitute_within};
use crate::hir::{
    Body, Callee, DefaultExpr, Expr, ExprKind, TypePackArgument, Value, ValueCategory,
    walk_statements_mut,
};
use crate::pack_types::tuple_element;
use crate::program::{Binding, Declaration, DeclarationKind, Program, Role};
use crate::types::{
    Argument, Constant, ConstantValue, Detail, FieldRef, GenericKind, GenericParameter, Parameter,
    Scalar, Signature, StructType, Type,
};
use crate::{codes, error};

/// EXPR-7: lists and tuples both take an `i64` index.
pub(super) const INTEGER: &Type = &Type::Scalar(Scalar::I64);

impl<'a> Typer<'a> {
    /// GEN-18: a configured call with a law's name is an ordinary call,
    /// so its configuration and positional arguments are checked in the
    /// default's defining scope (UNIT-7, EXPR-5). GEN-2 gives the call its
    /// declared result type.
    pub(super) fn check_configured_law_defaults(&mut self) {
        let defaults: Vec<_> = self
            .env
            .signature
            .generics
            .iter()
            .filter_map(|generic| {
                let GenericKind::Value(expected) = &generic.kind else {
                    return None;
                };
                let default = written_generic_default(self.env.program, self.env.declaration, generic)?;
                Some((default, expected))
            })
            .filter(|(default, _)| {
                let span = default.span();
                let call = default.ungrouped();
                matches!(call.term(), Term::Apply { head: Head::Callable(callee), .. }
                    if walk::written_callee(call.body(), call.used).is_none()
                    && matches!(call.to(*callee).term(), Term::Ref(_))
                    && call.to(*callee).name().is_some_and(|name| matches!(name.text.as_ref(), "associative" | "commutative")))
                    && call.inputs().iter().any(|input| matches!(input.role, InputRole::Configuration(_)))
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
            self.expression_use(default, Some(expected));
            self.results.discard_selections(&mark.results);
            self.restore_read(&mut mark, false);
        }
    }

    /// GEN-9: the identity is read independently against every concrete
    /// domain named by its clause, allowing the usual EXPR-5 widening.
    pub(super) fn property_identities(mut self) {
        let owner = self.env.declaration.typing_owner();
        let body = self.env.tree().owner(owner);
        for clause in &body.declaration.properties {
            for index in clause.members.clone() {
                let property = &body.declaration.members[index as usize];
                if !property
                    .name
                    .as_ref()
                    .is_some_and(|name| name.text.as_ref() == "identity")
                {
                    continue;
                }
                let Some(identity) = property.default else {
                    continue;
                };
                let Some(identity) = self
                    .env
                    .program
                    .operand_use(owner, identity)
                    .child_use(identity)
                else {
                    continue;
                };
                for index in clause.domain.clone() {
                    let Some(domain) = body.root(Slot::PropertyDomain(index)) else {
                        continue;
                    };
                    let Some(expected) = self.env.written_of(owner, domain) else {
                        continue;
                    };
                    if names_parameter(expected) || matches!(expected, Type::Unknown) {
                        continue;
                    }
                    // Keep only the diagnostics from each read.
                    let mut mark = self.mark();
                    let value = self.expression_use(identity, Some(expected));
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
        let owner = self.env.declaration.typing_owner();
        let value = self.env.tree().owner(owner).root(Slot::Value)?;
        // UNIT-13: an unfinished declaration can have only an insertion site.
        let written = self
            .env
            .program
            .operand_use(owner, value)
            .child_use(value)?;
        // A type that is no ordinary value type has been reported
        // (TYPE-12), and the expression is then held to none.
        let expected = if shaped(expected) {
            &Type::Unknown
        } else {
            expected
        };
        let value = self.expression_use(written, Some(expected));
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
        self.modes.default = true;
        let signature = self.env.signature;
        signature
            .parameters
            .iter()
            .map(|parameter| {
                if !parameter.has_default {
                    return None;
                }
                let written =
                    written_default_at(self.env.program, self.env.declaration, parameter)?;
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
                let declared = if borrowed_endpoint {
                    &parameter.ty
                } else if invalid_shape {
                    &Type::Unknown
                } else {
                    parameter_default_type(&parameter.ty, written.null())
                };
                let expected = if !borrowed_endpoint && names_parameter(declared) {
                    &Type::Unknown
                } else {
                    declared
                };
                let value = self.default_expression(written, expected, declared);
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
                // TYPE-10, GEN-5d: a parameter takes a list of any size from
                // its default as from a call. What the call gives it is then
                // its entries (`left_out`).
                let value = if fixed_list_for_parameter(expected, &value.ty) {
                    value
                } else {
                    self.fit_default(value, &parameter.ty, expected, &place)
                };
                // ERR-9: reject a failure this reader can establish.
                // Calls the constant reader cannot evaluate are still
                // checked by the ordinary expression reader.
                if !invalid_shape
                    && self.results.diagnostics.len() == reported
                    && self
                        .typed_value(written, Some(expected))
                        .is_ok_and(|constant| constant.evaluation_failed())
                {
                    self.report_failed_default(value.at, &parameter.name);
                }
                Some(self.take_default(value))
            })
            .collect()
    }

    /// ERR-9: "Required constant failures reject where specified": reports
    /// `node`, a constant its place requires, where evaluating it fails.
    /// `what` names it. A module's constant that fails is reported where
    /// it is declared.
    pub(super) fn report_failed_constant(
        &mut self,
        node: Written<'_>,
        expected: &Type,
        at: Location,
        what: &str,
    ) {
        if self
            .typed_value(node, Some(expected))
            .is_ok_and(|constant| constant.evaluation_failed())
        {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::CONSTANT_FAILURE,
                at,
                format!(
                    "evaluating {what} fails: an operation in it is out of its type's range, \
                     divides by zero, or reads what a list or a dictionary does not hold"
                ),
                "ERR-9",
            ));
        }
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
        let own: Vec<Location> = read.generics.iter().map(|generic| generic.at).collect();
        read.fields
            .iter()
            .map(|field| {
                if !field.has_default {
                    return None;
                }
                let written = field_initializer(self.env.program, self.env.declaration, field)?;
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
                let value = self.default_expression(
                    written,
                    &expected,
                    parameter_default_type(declared.unwrap_or(&Type::Unknown), field.null_default),
                );
                let place = format!("the field `{}`", field.name);
                let value = self.fit_default(value, &ty, &expected, &place);
                // UNIT-8, ERR-9: a field default is required constant,
                // with the same evaluation order as a parameter default.
                if !invalid_shape
                    && !judged
                    && self.results.diagnostics.len() == reported
                    && self
                        .typed_value(written, Some(&expected))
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
    /// being read is held as that parameter, of its declared type, or as
    /// the argument the instance being read gives it (GEN-7).
    pub(super) fn typed_value(
        &self,
        node: Written<'_>,
        expected: Option<&Type>,
    ) -> Result<Typed, Fault> {
        // GEN-7: an instance read gives each generic value parameter its
        // argument, as a field pass gives the field it is given; a
        // lexical read has neither.
        let arguments: Vec<_> = self
            .flow
            .field_passes
            .iter()
            .chain(self.env.instance())
            .map(|(at, value)| (*at, value))
            .collect();
        self.typed_in_scope(node, expected, &|at| self.value_parameter(at), &arguments)
    }

    /// [`Self::typed_value`] as the declaration writes it: a generic
    /// value parameter stays itself, and the caller substitutes what its
    /// instance gives it.
    pub(super) fn typed_written_value(
        &self,
        node: Written<'_>,
        expected: Option<&Type>,
    ) -> Result<Typed, Fault> {
        let arguments: Vec<_> = self
            .flow
            .field_passes
            .iter()
            .map(|(at, value)| (*at, value))
            .collect();
        self.typed_in_scope(node, expected, &|at| self.value_parameter(at), &arguments)
    }

    /// GEN-13b, GEN-7a: the types a generic value parameter written
    /// without one, the `N` of `f<N>`, can be of where the body is read:
    /// that of the constant an instance gives it, or else those the
    /// `requires` states. Empty where nothing says.
    pub(super) fn untyped_parameter_types(&self, at: Location) -> Vec<Type> {
        let mut given = self.env.instance().iter();
        if let Some((_, given)) = given.find(|(declared, _)| *declared == at) {
            return match given {
                Argument::Constant(given) => {
                    crate::constant::given_type(self.env.program, &given.value)
                        .into_iter()
                        .collect()
                }
                Argument::Type(_) | Argument::NoResult => Vec::new(),
            };
        }
        let mut generics = self.env.signature.generics.iter();
        generics
            .find(|generic| generic.at == at)
            .and_then(|generic| generic.stated_types.clone())
            .unwrap_or_default()
    }

    /// GEN-13a, GEN-7a: whether nothing in the signature says what
    /// `generic`, a parameter written without a type, is a value of. That
    /// it is a value may still be known, from a default that reads it.
    pub(super) fn nothing_types(&self, generic: &GenericParameter) -> bool {
        if generic.kind != GenericKind::Value(Type::Unknown) {
            return generic.kind == GenericKind::Plain;
        }
        // As written: a list's size `N + 1` is not worked out in the type.
        let owner = self.env.declaration.typing_owner();
        let body = self.env.tree().owner(owner);
        let written = &body.declaration;
        let types = (written.configuration.iter().chain(&written.parameters))
            .filter_map(|parameter| parameter.annotation)
            .chain(body.root(Slot::Result))
            .chain(body.root(Slot::Requires));
        !types
            .flat_map(|used| walk::references(body, used))
            .any(|used| {
                matches!(
                    self.env.program.binding_of(owner, used),
                    Some(Binding::Local { at, .. }) if *at == generic.at
                )
            })
    }

    /// The declared type of a generic value parameter of the declaration
    /// being read, by where it is declared.
    fn value_parameter(&self, at: Location) -> Option<Type> {
        self.env
            .signature
            .generics
            .iter()
            .find(|generic| generic.at == at)
            .and_then(|generic| match &generic.kind {
                // GEN-13b: one written without a type is of the type its
                // argument, or the `requires`, gives it.
                GenericKind::Value(Type::Unknown) if !generic.inferred_list_size => {
                    match self.untyped_parameter_types(at).as_slice() {
                        [ty] => Some(ty.clone()),
                        _ => Some(Type::Unknown),
                    }
                }
                GenericKind::Value(ty) => Some(ty.clone()),
                _ => None,
            })
    }

    fn typed_in_scope(
        &self,
        node: Written<'_>,
        expected: Option<&Type>,
        parameter: &dyn Fn(Location) -> Option<Type>,
        arguments: &[(Location, &Argument)],
    ) -> Result<Typed, Fault> {
        let scope = Scope {
            program: self.env.program,
            file: node.at().file,
            parameter,
            arguments,
            type_packs: &[],
            constants: &self.constants,
        };
        crate::constant::typed((node.owner, node.used), expected, &scope)
    }

    /// UNIT-8: a generic argument can make an omitted default's evaluation
    /// fail, including an operand that a short-circuiting guard now reaches.
    pub(super) fn check_default_evaluation(
        &mut self,
        source: Option<Written<'_>>,
        at: Location,
        parameter: &Parameter,
        arguments: &[Argument],
    ) {
        let site = source.map(|node| node.ungrouped().site());
        let Some(written) = self
            .carried_site(site)
            .and_then(|site| self.env.program.at_site(site))
        else {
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
        let expected = parameter_default_type(&parameter.ty, written.null());
        if self
            .typed_in_scope(written, Some(expected), &generic_type, &map)
            .is_ok_and(|constant| constant.evaluation_failed())
        {
            self.report_failed_default(at, &parameter.name);
        }
    }

    /// What the compile-time constant `node`, written in `file`, comes
    /// to as a value of `expected`, the type its place expects (EXPR-5).
    pub(super) fn read_value(
        &self,
        node: Written<'_>,
        expected: Option<&Type>,
    ) -> Result<ConstantValue, Fault> {
        let expected = expected.filter(|expected| whole(expected));
        self.typed_value(node, expected)
            .and_then(|read| crate::constant::fit(read, expected, self.env.program))
    }

    /// A constant argument is read in its own file.
    pub(super) fn source_constant(
        &self,
        node: &SourceUse,
        expected: Option<&Type>,
    ) -> Result<ConstantValue, Fault> {
        self.read_value(node.view(), expected)
    }

    /// GEN-7 (I8): a rule that rejects a constant for its value has read
    /// `value` at `node`. Where that names a generic value parameter of
    /// the declaration, the rule is not judged here (GEN-7a, condition 2)
    /// and is left to each instance, which reads the body again with the
    /// argument in place. True where it is left so.
    pub(super) fn defer_value_check(&self, value: &ConstantValue, node: Written<'_>) -> bool {
        let deferred = self.left_to_instances(value);
        if deferred {
            self.env.program.defer_to_instances(
                self.env.declaration.typing_owner(),
                (node.owner, node.used),
                crate::obligations::Entry::ValueCheck,
                node.at(),
            );
        }
        deferred
    }

    /// True where `value` names a generic value parameter of the
    /// declaration that no instance has given a value yet.
    pub(super) fn left_to_instances(&self, value: &ConstantValue) -> bool {
        let given = self.env.instance();
        let own: Vec<Location> = self
            .env
            .generic_locations()
            .into_iter()
            .filter(|at| !given.iter().any(|(declared, _)| declared == at))
            .collect();
        value.names_one_of(&own)
    }

    /// Read a public operator default in its definition scope, with the
    /// types and values the reference gives its generic parameters (GEN-8).
    /// Each parameter keeps its own type while the candidate provides the
    /// expected type of the default expression (EXPR-5).
    pub(super) fn instance_default_value(
        &self,
        node: Written<'_>,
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
        let read = self.typed_in_scope(node, expected, &parameter, &[])?;
        let value = crate::constant::fit(read, expected, self.env.program)?;
        Ok(value.substituted(
            &|at| match map.iter().find(|(declared, _)| *declared == at)?.1 {
                Argument::Constant(given) => Some(given.value.clone()),
                Argument::Type(_) | Argument::NoResult => None,
            },
        ))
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
                self.resolve_deferred_constant(*expr_at, None, expected, place)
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
        written: Option<Written<'_>>,
        expected: Option<&Type>,
        place: Option<&str>,
    ) -> ConstantValue {
        let Some(node) = self.constant_queries(expr_at, written) else {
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
        let report = match self.read_value(node, expected) {
            Ok(value)
                if crate::constant::worked_out(&value)
                    && !crate::constant::has_deferred_type_query(&value) =>
            {
                return value;
            }
            Ok(_) => not_constant(crate::constant::unknown_reason(
                self.env.program,
                (node.owner, node.used),
            )),
            Err(Fault::NotConstant) => not_constant("it is known only when the program runs"),
            Err(fault) => place
                .zip(expected)
                .and_then(|(place, ty)| fault.report(expr_at, place, ty)),
        };
        // A field-name argument can fail at the same source in several passes.
        if let Some(report) = report
            && (!self
                .env
                .program
                .is_field_name_argument(node.owner, node.used)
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
                let read = match self.env.program.modules[*module].details.get(*declaration) {
                    Some(Detail::Struct(read)) => Some(read),
                    _ => None,
                };
                let mut resolved_args: Vec<Argument> = Vec::with_capacity(arguments.len());
                for (index, argument) in arguments.iter().enumerate() {
                    let next = match argument {
                        Argument::Type(inner) => {
                            Argument::Type(self.resolve_deferred_in_type_inner(at, inner))
                        }
                        Argument::NoResult => Argument::NoResult,
                        Argument::Constant(constant)
                            if crate::constant::has_deferred_type_query(&constant.value) =>
                        {
                            let count = arguments.len();
                            let map = read.map_or(Vec::new(), |read| {
                                read.first_arguments(&resolved_args, count)
                            });
                            let (expected, place) =
                                match read.and_then(|read| read.taker(index, count)) {
                                    Some(generic) => {
                                        let expected = match &generic.kind {
                                            GenericKind::Value(pattern) => {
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
                                    &map,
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
        let default = written_generic_default(self.env.program, declaration, generic)?;

        let expected = match &generic.kind {
            GenericKind::Value(ty) if !names_parameter(ty) => Some(ty),
            _ => None,
        };
        let value = self
            .read_value(default, expected)
            .unwrap_or(ConstantValue::Unknown);
        Some(Constant {
            text: default.text().trim().to_owned(),
            value,
        })
    }

    /// Why the constant read as `read` at `node` is no compile-time constant this
    /// pass has the value of, for a report: GEN-8, "The value a call
    /// gives a generic value parameter is a compile-time constant ... Any
    /// other rejects." `None` where it is one, or where what is wrong has
    /// been reported.
    pub(super) fn not_constant(
        &self,
        read: &Result<ConstantValue, Fault>,
        node: Written<'_>,
    ) -> Option<&'static str> {
        match read {
            Err(Fault::NotConstant) => Some("the compiler does not know its value here"),
            Ok(value) if !crate::constant::worked_out(value) => Some(
                crate::constant::unknown_reason(self.env.program, (node.owner, node.used)),
            ),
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
                let initialized = written_default_at(program, declared, parameter)?;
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
    let packs = PackTypes::new(&signature.generics, type_packs);
    let branches = if type_packs.is_empty() {
        Vec::new()
    } else {
        super::pack_key_branches(&program.body_tree, initialized.owner)
    };
    let projected = tables::project_instance(
        program,
        module,
        tables::Projection::Default(initialized),
        &map,
        &packs,
        &branches,
        project,
    );
    let (written, calls) = projected.tables();
    let selecting = RefCell::new(Vec::new());
    let found = Tables {
        annotations: &written,
        applications: &calls,
        selecting: &selecting,
    };
    let env = super::Env {
        inputs: super::InstanceInputs {
            arguments: Some(map.iter().map(|(at, arg)| (*at, (*arg).clone())).collect()),
            guarded_pack_faults: Some(&projected.guarded_pack_faults),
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
        self.read_field_default(field, arguments, expected, &mut Diagnostics::new())
    }

    /// [`Program::specialize_field_default`], with what the arguments
    /// make wrong of the default reported into `reports`: the check of a
    /// construction that leaves the field out (TYPE-5, UNIT-8).
    pub(crate) fn read_field_default(
        &self,
        field: FieldRef,
        arguments: &[Argument],
        expected: &Type,
        reports: &mut Diagnostics,
    ) -> Option<DefaultExpr> {
        let owner = self.modules.get(field.module)?;
        let declared = owner.declarations.get(field.declaration)?;
        let Detail::Struct(read) = owner.details.get(field.declaration)? else {
            return None;
        };
        let member = read.fields.get(field.field)?;
        let initialized = field_initializer(self, declared, member)?;
        let map = read.single_arguments(arguments);
        let signature = super::candidates::in_instance(&Signature::of_struct(read), &map);
        tables::field_default(owner, initialized, &map, |defaults| {
            let mut diagnostics = Diagnostics::new();
            let env = super::Env {
                inputs: super::InstanceInputs {
                    arguments: Some(map.iter().map(|(at, arg)| (*at, (*arg).clone())).collect()),
                    ..Default::default()
                },
                ..super::Env::new(self, owner, declared, &signature, defaults)
            };
            let mut typer = Typer::from_env(env, defaults.selecting, &mut diagnostics);
            // UNIT-8: read as the declaration reads it, as a value of
            // what the field's type publishes (TYPE-9, TYPE-11).
            let published = parameter_default_type(expected, member.null_default);
            let value = typer.expression_use(initialized, Some(published));
            let place = format!("the field `{}`", member.name);
            let value = typer.fit_default(value, expected, published, &place);
            let parameter = |at| {
                let generic = signature.generics.iter().find(|generic| generic.at == at)?;
                match &generic.kind {
                    GenericKind::Value(ty) => Some(ty.clone()),
                    _ => None,
                }
            };
            // UNIT-8 and ERR-9: an argument can make evaluation of the cold
            // default fail when the generic declaration alone could not tell.
            if !typer.results.diagnostics.has_errors()
                && typer
                    .typed_in_scope(initialized, Some(published), &parameter, &map)
                    .is_ok_and(|constant| constant.evaluation_failed())
            {
                typer.report_failed_default(value.at, &member.name);
            }
            let mut body = typer.take_default(value).into_body();
            for report in diagnostics.as_slice() {
                reports.emit(report.clone());
            }
            if diagnostics.has_errors() {
                return None;
            }
            record_field_default_lambda_arguments(&mut body, arguments);
            super::record(self, &mut body, false);
            Some(DefaultExpr::from_body(body))
        })
    }
}

impl Program {
    /// TYPE-5: true where the arguments a struct is applied to can decide
    /// something of the default of `field`: its type, or its value.
    pub(super) fn field_default_depends(&self, field: FieldRef) -> bool {
        let Some(Detail::Struct(read)) = self
            .modules
            .get(field.module)
            .and_then(|owner| owner.details.get(field.declaration))
        else {
            return false;
        };
        let own: Vec<Location> = read.generics.iter().map(|generic| generic.at).collect();
        let Some(member) = read.fields.get(field.field).filter(|_| !own.is_empty()) else {
            return false;
        };
        // Only a field whose type takes `null` may write it (TYPE-4), and
        // a field that overrides a parent's default writes no type.
        self.declared_field_default(field).is_some_and(|default| {
            !matches!(default.value.kind, ExprKind::Literal(Value::Null))
                && member
                    .ty
                    .as_ref()
                    .is_none_or(|ty| default.depends_on_generics(ty, &own))
        })
    }

    /// TYPE-5: true where the default of `field` is written out again for
    /// each application of the struct that writes it. One of a struct with
    /// no generic parameter, a `null` and an empty collection are taken as
    /// the declaration read them.
    pub(crate) fn reads_field_default_per_application(&self, field: FieldRef) -> bool {
        let generic = self.modules.get(field.module).is_some_and(|owner| {
            matches!(
                owner.details.get(field.declaration),
                Some(Detail::Struct(read)) if !read.generics.is_empty()
            )
        });
        generic
            && self
                .declared_field_default(field)
                .is_some_and(|default| match &default.value.kind {
                    ExprKind::Literal(Value::Null) => false,
                    ExprKind::Sequence(entries) => !entries.is_empty(),
                    ExprKind::Pairs(entries) => !entries.is_empty(),
                    _ => true,
                })
    }

    /// The default of `field` as its declaration reads it.
    pub(crate) fn declared_field_default(&self, field: FieldRef) -> Option<&DefaultExpr> {
        self.modules
            .get(field.module)?
            .defaults
            .get(field.declaration)?
            .get(field.field)?
            .as_ref()
    }

    /// The arguments of the struct that writes this default, following only
    /// parents that supply it. UNIT-9: the last parent read gives the
    /// default, so they are the arguments on that parent's path.
    pub(crate) fn field_arguments(
        &self,
        field: FieldRef,
        structure: &Type,
    ) -> Option<Vec<Argument>> {
        let mut current = structure.clone();
        let mut budget = crate::INSTANCES;
        // A cycle of inheritance, which has been reported, ends here.
        let mut seen = std::collections::HashSet::new();
        loop {
            let Type::Named {
                module,
                declaration,
                arguments,
                ..
            } = current
            else {
                return None;
            };
            if (module, declaration) == (field.module, field.declaration) {
                return Some(arguments);
            }
            if !seen.insert((module, declaration)) {
                return None;
            }
            let Some(Detail::Struct(read)) = self.modules[module].details.get(declaration) else {
                return None;
            };
            budget = budget.checked_sub(1)?;
            let bindings = read.single_arguments(&arguments);
            // The last parent whose members take this default gives it. A
            // parent that gives another default, or none, does not.
            let supplier = read.parents.iter().rev().find(|parent| {
                let Type::Named {
                    module, declaration, ..
                } = self.checked_layout_type(parent, &bindings)
                else {
                    return false;
                };
                self.modules[module]
                    .details
                    .get(declaration)
                    .is_some_and(|detail| {
                        matches!(detail, Detail::Struct(read) if read.members.iter().any(|member| member.default == Some(field)))
                    })
            })?;
            current = self.checked_layout_type(supplier, &bindings);
        }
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
                        Some((
                            written_default_at(program, declaration, parameter)?,
                            Some(&parameter.ty),
                        ))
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
                        Some((field_initializer(program, declaration, field)?, ty))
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
        Some((
            written_generic_default(program, declaration, generic)?,
            Some(ty),
        ))
    }));
    for (default, expected) in defaults {
        let mut pending = module.paired_default_names_in(&program.body_tree, default.site());
        if pending.is_empty() {
            continue;
        }
        let mut typer = Typer::bare(program, module, declaration, signature, found, diagnostics);
        typer.modes.lexical_default_dependencies = true;
        typer.results.default_name_visits = Some(Vec::new());
        let mark = typer.mark();
        let before = typer.results.diagnostics.len();
        typer.expression_use(default, expected);
        // Open pack expansion and cold branches need not elaborate all
        // expressions. Visit still-unread call sites in source-tree order:
        // a containing call first supplies a reference's FN-17 template.
        // Keep only the namespace diagnostics from these speculative reads.
        let mut visited = 0;
        for site in walk::written(default.body(), [default.used])
            .into_iter()
            // FN-17: skip the default itself. A group has no term
            // of its own, so its inner call remains a descendant.
            .filter(|part| part.site != default.site().origin)
            .filter_map(|part| default.body().use_at(part.site))
            .map(|used| default.to(used))
            .filter(|node| match node.term() {
                Term::Lambda { .. } => true,
                Term::Select { arms, .. } => arms
                    .first()
                    .is_some_and(|arm| matches!(arm.test, Match::Static(_))),
                Term::Apply {
                    head: Head::Callable(_),
                    ..
                } => {
                    // FN-17: only ordinary calls and typed constructors give a callback template.
                    matches!(
                        walk::form(node.body(), node.used),
                        crate::body::WrittenForm::Call | crate::body::WrittenForm::TypedConstructor
                    )
                }
                _ => false,
            })
        {
            if let Some(visits) = &typer.results.default_name_visits {
                for key in &visits[visited..] {
                    pending.retain(|other| other != key);
                }
                visited = visits.len();
            }
            if pending.is_empty() {
                break;
            }
            if pending
                .iter()
                .any(|&key| program.body_tree.contains_term(site.site(), key))
            {
                typer.expression_use(site, None);
            }
        }
        // The normal default reader owns all other diagnostics.
        let selected: Vec<_> = typer.results.diagnostics.as_slice()[before..]
            .iter()
            .filter(|report| module.is_paired_default_report(report))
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

/// TYPE-5: a field's initializer belongs to its defining struct.
fn field_initializer<'p>(
    program: &'p Program,
    declaration: &Declaration,
    field: &crate::types::Field,
) -> Option<Written<'p>> {
    let owner = declaration.typing_owner();
    let body = program.body_tree.owner(owner);
    let member = body.declaration.members.iter().find(|member| {
        member
            .name
            .as_ref()
            .is_some_and(|name| name.span == field.at.span)
    })?;
    let default = program.operand_use(owner, member.default?);
    default.child_use(default.used)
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

impl<'a> Typer<'a> {
    /// EXPR-7: a tuple index is a constant within its length. Read it
    /// as UNIT-13 reads other constants and retain the folded position.
    /// Type settlement can recover the type without reporting until
    /// the instance checks its destinations.
    pub(super) fn tuple_index(
        &mut self,
        base: &Type,
        index: &mut Expr,
        written: Option<Written<'_>>,
        report: bool,
    ) -> Type {
        let Type::Tuple(elements) = base else {
            return Type::Unknown;
        };
        match self.constant_index(index, written) {
            Ok(ConstantValue::Int(position)) => {
                if let Some(ty) = tuple_element(self.env.program, elements, position) {
                    index.kind = ExprKind::Literal(Value::Int(position));
                    index.ty = INTEGER.clone();
                    return ty;
                }
            }
            Err(Fault::NotConstant) => {}
            // GEN-7l: an index a generic argument decides selects its
            // element in the instance, where the place that takes it is
            // checked. ERR-9: one whose evaluation fails, `t[XS[9]]`, has
            // no value to be within the length or not.
            Ok(value) => {
                if let Some(node) = self.index_source(index, written)
                    && !self.defer_value_check(&value, node)
                    && report
                {
                    self.report_failed_constant(node, INTEGER, index.at, "the index of a tuple");
                }
                return Type::Unknown;
            }
            // A module's failed constant is reported where it is
            // declared, and like any reported fault does not establish
            // the type of the element.
            Err(_) => return Type::Unknown,
        }
        // FN-3: a connection where a constant is required rejects as
        // `connection.as_constant`; the `tuple.index` row (EXPR-7)
        // leaves that case to it. An index whose category awaits the
        // instance's selection is checked there (GEN-7).
        let category = if self.modes.graph {
            self.category(index)
        } else {
            ValueCategory::Value
        };
        if category == ValueCategory::Unsettled {
            return Type::Unknown;
        }
        if report && category == ValueCategory::Connection {
            self.results.diagnostics.emit(error(
                Category::Phase,
                codes::CONNECTION_AS_CONSTANT,
                index.at,
                "a tuple's index is a constant that selects the element's type, and this is a \
                 connection"
                    .to_string(),
                "FN-3",
            ));
        } else if report {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TUPLE_INDEX,
                index.at,
                if elements.iter().any(|ty| matches!(ty, Type::Parameter { at, .. }
                    if crate::pack_types::type_pack_bounds(self.env.program, *at).is_some())) {
                    "the index must select an element for every admitted tuple-pack length; its element is not determined here".to_string()
                } else if elements.is_empty() {
                    // EXPR-8: no index selects an element of the empty
                    // tuple; the range `0 to 0` would misdescribe it.
                    "the empty tuple has no elements; no index selects one".to_string()
                } else {
                    format!(
                        "a tuple's index is a constant, here one of 0 to {}: it selects the element's type",
                        elements.len() - 1
                    )
                },
                "EXPR-7",
            ));
        }
        Type::Unknown
    }

    /// EXPR-7, UNIT-13: use the same integer constants for lists and tuples.
    pub(super) fn constant_index(
        &self,
        index: &Expr,
        written: Option<Written<'_>>,
    ) -> Result<ConstantValue, Fault> {
        // A wrong index type is reported by the normal fit.
        if !self.admits(INTEGER, &index.ty) {
            return Err(Fault::Reported);
        }
        match index.kind {
            ExprKind::Literal(Value::Int(position)) => Ok(ConstantValue::Int(position)),
            _ => self
                .index_source(index, written)
                .map_or(Err(Fault::Reported), |node| {
                    self.read_value(node, Some(INTEGER))
                }),
        }
    }

    /// The written index: given with a lexical read, kept for a later one.
    pub(super) fn index_source<'w>(
        &self,
        index: &Expr,
        written: Option<Written<'w>>,
    ) -> Option<Written<'w>>
    where
        'a: 'w,
    {
        written.or_else(|| self.retained_operand(Read::Key, index.at))
    }
}
