//! The values a body reads as compile-time constants: the value a module
//! constant is written with, the defaults of parameters and of fields, the
//! identity of an operator, a constant written where a generic value
//! parameter takes one, and the member an enum's constructor names (UNIT-8,
//! UNIT-13, GEN-8, GEN-9, TYPE-7).
//! Part of the typing pass ([`super`]); what a constant
//! comes to is worked out by [`crate::constant`].

use super::Written;
use crate::body::{Slot, walk};
use hgl_diagnostics::{Category, Location};

use super::Typer;
use super::fit::{not_null, open, whole};
use super::operands::{Read, SourceUse, written_generic_default};
use crate::constant::{Constants, Fault, Scope, Typed};
use crate::declared::{names_parameter, substitute_within};
use crate::hir::{DefaultExpr, Expr, ExprKind, Value, ValueCategory};
use crate::pack_types::tuple_element;
use crate::program::{Binding, Declaration, Program};
use crate::types::{
    Argument, Constant, ConstantValue, Detail, FieldRef, GenericKind, GenericParameter, NamedKind,
    Parameter, Scalar, Type,
};
use crate::{codes, error};

/// EXPR-7: lists and tuples both take an `i64` index.
pub(super) const INTEGER: &Type = &Type::Scalar(Scalar::I64);

/// The type of the generic value parameter declared at `at`, one of
/// `generics`, with the arguments `given` in place (GEN-13).
fn given_value_type(
    generics: &[GenericParameter],
    given: &[(Location, &Argument)],
    at: Location,
) -> Option<Type> {
    match &generics.iter().find(|generic| generic.at == at)?.kind {
        GenericKind::Value(ty) => Some(substitute_within(ty, given)),
        _ => None,
    }
}

/// GEN-3: whether two operands of the `requires` of a declaration with
/// these generic parameters are equal constants, `given` in their place
/// ([`crate::constant::equal`]).
pub(super) fn equal_operands(
    (left, right): (&SourceUse, &SourceUse),
    generics: &[GenericParameter],
    given: &[(Location, &Argument)],
    (program, constants): (&Program, &Constants),
) -> Option<bool> {
    let scope = Scope {
        program,
        file: left.at().file,
        parameter: &|at| given_value_type(generics, given, at),
        arguments: given,
        type_packs: &[],
        constants,
    };
    crate::constant::equal((left.owner, left.used), (right.owner, right.used), &scope)
}

impl<'a> Typer<'a> {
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
    pub(super) fn report_failed_default(&mut self, at: Location, name: &str) {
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

    /// A default reads no formal argument (UNIT-7): none is in scope.
    pub(super) fn leave_formals_out(&mut self) {
        self.flow.locals.clear();
        self.flow.declared.clear();
        self.flow.assigned.clear();
    }

    /// Keep local IDs relative to this default alone (UNIT-7).
    pub(super) fn take_default(&mut self, value: Expr) -> DefaultExpr {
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

    pub(super) fn typed_in_scope(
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
        let generic_type = |at| given_value_type(generics, &map, at);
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
        let parameter = |at| given_value_type(generics, &map, at);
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

/// TYPE-5: a field's initializer belongs to its defining struct.
pub(super) fn field_initializer<'p>(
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
pub(super) fn shaped(ty: &Type) -> bool {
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
        let category = if self.modes.graph() {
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

    /// TYPE-7: a deferred constructor already names its enum. Complete
    /// the ordinary constructor check once its operand has a type.
    pub(super) fn settle_enum_from(&mut self, ty: &Type, value: &Expr) -> Option<ExprKind> {
        if !whole(&value.ty) {
            return None;
        }
        let argument = self
            .retained_operand(Read::EnumInput, value.at)
            .map(Written::retain);
        Some(self.enum_from_value(ty, value.clone(), argument.as_ref()))
    }

    /// TYPE-7: the enum `ty` constructed from `value`, written as
    /// `argument`: the member a constant names, or a construction the
    /// program makes when it runs.
    pub(super) fn enum_from_value(
        &mut self,
        ty: &Type,
        value: Expr,
        argument: Option<&SourceUse>,
    ) -> ExprKind {
        let Type::Named {
            name,
            module,
            declaration,
            kind: NamedKind::Enum,
            ..
        } = ty
        else {
            return ExprKind::Unread;
        };
        let (module, declaration) = (*module, *declaration);
        if !matches!(value.ty, Type::Scalar(Scalar::I64 | Scalar::Str)) {
            // What is not known has been reported (ERR-9).
            if !open(&value.ty) {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::TYPE_MISMATCH,
                    value.at,
                    format!(
                        "`{}` is constructed from a member's number, an `i64`, or its name, \
                         a `str`, and this is `{}`",
                        name, value.ty
                    ),
                    "TYPE-7",
                ));
            }
            return ExprKind::Unread;
        }
        match argument.and_then(|argument| self.member_constructed(module, declaration, argument)) {
            // A constant that names a member is that member: `Side(0)`
            // is `Side.buy`, wherever a member is looked for, a `switch`
            // label and a `const` argument among them.
            Some(Ok(member)) => ExprKind::EnumMember {
                module,
                declaration,
                member,
            },
            Some(Err(missing)) => {
                self.results.diagnostics.emit(
                    error(
                        Category::Name,
                        codes::MEMBER_UNKNOWN,
                        value.at,
                        format!("`{name}` has {missing}"),
                        "TYPE-7",
                    )
                    .with_note("a member's name is matched exactly"),
                );
                ExprKind::Unread
            }
            None => ExprKind::EnumFrom {
                module,
                declaration,
                value: Box::new(value),
            },
        }
    }

    /// The member an enum's construction from `argument` names, where
    /// that is a constant: its place among the members, `Ok`, or what
    /// the enum has none of, `Err`. `None` for a value that is no
    /// constant read here. TYPE-7: "`Side(1)` is the member whose
    /// number is 1, and `Side("buy")` the member of that exact name."
    ///
    /// A member whose number is not known says nothing sure of which
    /// numbers the enum has, and a number is then not looked for.
    fn member_constructed(
        &self,
        module: usize,
        declaration: usize,
        argument: &SourceUse,
    ) -> Option<Result<usize, String>> {
        let Some(Detail::Enum(read)) = self.env.program.modules[module].details.get(declaration)
        else {
            return None;
        };
        let members = &read.members;
        match self.source_constant(argument, None).ok()? {
            ConstantValue::Int(given) if members.iter().all(|member| member.value.is_some()) => {
                Some(
                    members
                        .iter()
                        .position(|member| member.value == Some(given))
                        .ok_or_else(|| format!("no member numbered {given}")),
                )
            }
            ConstantValue::Str(given) => Some(
                members
                    .iter()
                    .position(|member| member.name == given)
                    .ok_or_else(|| format!("no member named `{given}`")),
            ),
            // GEN-7l: the instance knows which member it is, or that it
            // is none.
            value => {
                self.defer_value_check(&value, argument.view());
                None
            }
        }
    }
}
