//! The driver's reads of what a declaration writes beside its body: a
//! module's constant (UNIT-13), the default of each parameter and field
//! (UNIT-7, UNIT-8), a configured law's default (GEN-18) and an operator's
//! identity (GEN-9). Part of the typing pass ([`super`]).
//!
//! A default is cold: it is read in its defining scope, apart from any
//! body. A default a selected operator leaves out is read in
//! `omitted_defaults`.

use crate::values::operator_defaults::FieldDefaultReads;
use crate::values::written::OperandUses;
use easy_ext::ext;
use std::cell::RefCell;

use hgl_diagnostics::{Category, Diagnostics, Location};

use super::Written;
use super::candidates::{declared_arguments, settled_operator_error};
use super::constants::{field_initializer, parameter_default_type, shaped};
use super::fit::{fixed_list_for_parameter, placed};
use super::operands::{written_default_at, written_generic_default};
use super::{PackInputs, PackTypes, Reports, Tables, Typer, tables};
use crate::body::{
    Slot, Term, TermKey,
    terms::{Head, Match, Role as InputRole},
    walk,
};
use crate::declared::names_parameter;
use crate::hir::{DefaultExpr, ExprKind, TypePackArgument, Value};
use crate::program::{Binding, Declaration, DeclarationKind, Module, Program, Role};
use crate::selections::Part;
use crate::types::{
    Argument, Detail, FieldRef, GenericKind, Parameter, Scalar, Signature, StructType, Type,
};
use crate::{codes, error};

/// UNIT-8, TYPE-7: keep the selected calls in generic defaults and enum
/// numbers for UNIT-13. CORE-11 can also observe these and law identities.
/// GEN-8: publish operator failures in concrete generic defaults even
/// when the constant reader folded the enclosing expression. ERR-9: one
/// that is refused as a whole, for it is no constant, is reported already.
pub(super) fn header_constants<'a>(
    (program, module, declaration): (&'a Program, &'a Module, &'a Declaration),
    signature: &'a Signature,
    found: Tables<'a>,
    reports: Option<&'a Reports>,
    sink: &mut Diagnostics,
    mut keep: impl FnMut(usize, crate::hir::Expr),
) {
    let Some(owner) = declaration.owner else {
        return;
    };
    let integer = Type::Scalar(Scalar::I64);
    let members = program
        .body_tree
        .owner(owner)
        .declaration
        .members
        .iter()
        .filter(|member| declaration.kind == DeclarationKind::Enum && member.name.is_some());
    let numbers = members.enumerate().filter_map(|(index, member)| {
        let used = member.default?;
        let written = program.operand_use(owner, used).child_use(used)?;
        Some((index, written, &integer))
    });
    let generics = signature
        .generics
        .iter()
        .enumerate()
        .filter_map(|(index, generic)| {
            let GenericKind::Value(ty) = &generic.kind else {
                return None;
            };
            Some((
                index,
                written_generic_default(program, declaration, generic)?,
                ty,
            ))
        });
    let read = |written: Written<'a>, ty: Option<&Type>| {
        let selecting = RefCell::default();
        let tables = Tables {
            selecting: &selecting,
            ..found
        };
        let mut diagnostics = Diagnostics::new();
        let typer = Typer::bare(
            program,
            module,
            declaration,
            signature,
            tables,
            &mut diagnostics,
        );
        let mut typer = typer.report_calls(reports, Part::Default);
        let value = typer.expression_use(written, ty);
        if declaration.kind == DeclarationKind::Enum {
            // TYPE-7, ERR-9: selection can now resolve calls and configuration
            // that were unknown when the members were numbered.
            typer.report_failed_constant(written, &integer, written.at(), "an enum number");
        }
        (value, diagnostics)
    };
    for (index, written, ty) in numbers.chain(generics) {
        // EXPR-8, EXPR-9: keep fixed entry places for overload selection
        // even when another entry still needs a type from the call.
        let partial;
        let place = if !names_parameter(ty) {
            Some(ty)
        } else if matches!(
            super::fit::not_null(Some(ty)),
            Some(Type::Tuple(_) | Type::List { .. } | Type::Set(_) | Type::Dict { .. })
        ) {
            let own: Vec<_> = signature
                .generics
                .iter()
                .map(|generic| generic.at)
                .collect();
            partial = super::inference::generic_value_place(ty, &own, &vec![None; own.len()]);
            Some(&partial)
        } else {
            None
        };
        let (value, mut diagnostics) = read(written, place);
        // EXPR-9: the constant reader does not enter each call and `if` of a
        // computed default, and this reading does.
        for warning in diagnostics.take_warnings() {
            sink.defer_warning(warning);
        }
        let refused = (sink.as_slice().iter()).any(|previous| previous.primary == written.at());
        if declaration.kind == DeclarationKind::Enum {
            // ERR-9: keep the original report when numbering already failed.
            if !sink.rejected_within(written.at()) {
                if diagnostics.has_errors() {
                    for report in diagnostics.as_slice() {
                        sink.emit(report.clone());
                    }
                } else if value.ty != integer && !value.ty.is_untold() {
                    crate::declared::not_an_integer(written.at(), &format!("`{}`", value.ty), sink);
                }
            }
        } else if diagnostics.has_errors() && !refused {
            let default = written.retain();
            for report in diagnostics.as_slice() {
                // FN-17d.3–4: a bare callback needs a binding even when
                // the enclosing default is never used (GEN-2d).
                let unresolved = report.rule == Some("FN-17")
                    && report.code.as_str() == codes::GENERIC_UNRESOLVED;
                if (unresolved
                    || settled_operator_error(
                        program,
                        &signature.generics,
                        &default,
                        ty,
                        report,
                        &|call| declared_arguments(program, call),
                    ))
                    && !sink.as_slice().iter().any(|previous| {
                        previous.code == report.code && previous.primary == report.primary
                    })
                {
                    sink.emit(report.clone());
                }
            }
        }
        keep(index, value);
    }
    let Some(reports) = reports else { return };
    if declaration.kind != DeclarationKind::Operator {
        return;
    }
    let annotation = |key| found.written_at(key);
    let identities = property_identities(program, declaration, annotation);
    for (written, ty) in identities {
        // Each domain has its own reading, and so its own calls.
        let start = reports.len();
        read(written, Some(ty));
        reports.list_cases(start);
    }
}

impl<'a> Typer<'a> {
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
        self.leave_formals_out();
        self.modes.enter_defaults();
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
                // UNIT-8: "`null` is the default only of a parameter whose
                // type is written `T?` ... a generic parameter among them,
                // whatever a call binds that parameter to". Its value is
                // then not known, so no call that leaves it out reports it
                // again (ERR-9).
                // A window and an atomic written with no `?` are judged here
                // too: their default is read as what they publish, which
                // says nothing of a `null`.
                let unfit_null = !borrowed_endpoint
                    && !invalid_shape
                    && written.null()
                    && (names_parameter(&parameter.ty) || shaped(&parameter.ty))
                    && !matches!(parameter.ty, Type::Nullable(_) | Type::Signal);
                if unfit_null {
                    self.results.diagnostics.emit(error(
                        Category::Type,
                        codes::TYPE_MISMATCH,
                        // EXPR-1: the `null` itself, where a call that
                        // leaves it out finds the same fault.
                        written.ungrouped().at(),
                        format!(
                            "`null` is no default of `{}`, whose type is written with no `?`: \
                             write `{}?`",
                            parameter.name, parameter.ty
                        ),
                        "UNIT-8",
                    ));
                }
                let expected = if !borrowed_endpoint && names_parameter(declared) {
                    &Type::Unknown
                } else {
                    declared
                };
                let value = self.default_expression(written, expected, declared);
                let expected = default_place(expected, declared, &value.ty, written);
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
    /// struct (UNIT-7, which the resolver holds it to). A construction
    /// supplies open slots after the known shape is checked. One of a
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
                let published =
                    parameter_default_type(declared.unwrap_or(&Type::Unknown), field.null_default);
                let value = self.default_expression(written, &expected, published);
                let place = format!("the field `{}`", field.name);
                let place_type = default_place(&expected, published, &value.ty, written);
                let value = self.fit_default(value, &ty, place_type, &place);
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
        let env = &self.env;
        let annotation = |key| env.written_at(key);
        let identities = property_identities(env.program, env.declaration, annotation);
        self.leave_formals_out();
        for (identity, expected) in identities {
            // Keep only the diagnostics from each read.
            let mut mark = self.mark();
            let before = self.results.diagnostics.len();
            let value = self.expression_use(identity, Some(expected));
            self.fit(value, expected, "the identity's domain");
            if self.results.diagnostics.len() == before {
                // A cold call can be constant even when the evaluator
                // cannot fold it. GEN-1, GEN-8: generic constants are
                // in scope here, but an operator input has no value.
                let body = self.env.tree().owner(identity.owner);
                if walk::references(body, identity.used).any(|used| {
                    matches!(
                        self.env.program.binding_of(identity.owner, used),
                        Some(Binding::Local { at, .. })
                            if self.env.signature.parameters.iter().any(|p| p.at == *at)
                    )
                }) {
                    self.results.diagnostics.emit(error(
                        Category::Type,
                        codes::TYPE_MISMATCH,
                        identity.at(),
                        format!("the identity must give a constant value of `{expected}`"),
                        "GEN-9a",
                    ));
                } else {
                    self.report_failed_constant(identity, expected, identity.at(), "the identity");
                }
            }
            self.results.discard_selections(&mark.results);
            self.restore_read(&mut mark, false);
        }
    }
}

/// UNIT-8, GEN-7: substitution can fill an element or length, but cannot
/// turn a struct into a list. Keep the ordinary fit for a known mismatch.
/// EXPR-9, TYPE-5: brackets and keyed braces can take their kind from
/// their place, including through a block or conditional.
fn default_place<'a>(
    expected: &'a Type,
    declared: &'a Type,
    actual: &Type,
    written: Written<'_>,
) -> &'a Type {
    if !matches!(expected, Type::Unknown | Type::Hole) {
        return expected;
    }
    let payload = match declared {
        Type::Nullable(inner) => inner.as_ref(),
        other => other,
    };
    let aggregate = |ty: &Type| {
        matches!(
            ty,
            Type::List { .. }
                | Type::Set(_)
                | Type::Dict { .. }
                | Type::Tuple(_)
                | Type::Named { .. }
        )
    };
    if !aggregate(payload)
        || !(aggregate(actual) || matches!(actual, Type::Scalar(_) | Type::TypeValue))
        || std::mem::discriminant(payload) == std::mem::discriminant(actual)
    {
        return expected;
    }
    let contextual = matches!(
        (payload, actual),
        (Type::Set(_) | Type::Dict { .. }, Type::List { .. })
            | (Type::Named { .. }, Type::Dict { .. })
    );
    if contextual {
        let node = written.retain();
        if super::candidates::typed_by_place(&node)
            && !super::operands::branch_has_tail(&node, |tail| {
                !super::candidates::form_admits(tail, payload)
            })
        {
            return expected;
        }
    }
    declared
}

/// Each `identity` the operator writes, once for each concrete domain of
/// its clause (GEN-9).
fn property_identities<'a>(
    program: &'a Program,
    declaration: &Declaration,
    annotation: impl Fn(TermKey) -> Option<&'a Type>,
) -> Vec<(Written<'a>, &'a Type)> {
    let owner = declaration.typing_owner();
    let body = program.body_tree.owner(owner);
    let mut found = Vec::new();
    for clause in &body.declaration.properties {
        for index in clause.members.clone() {
            let property = &body.declaration.members[index as usize];
            let named = property.name.as_ref();
            if named.is_none_or(|name| name.text.as_ref() != "identity") {
                continue;
            }
            let Some(identity) = property
                .default
                .and_then(|used| program.operand_use(owner, used).child_use(used))
            else {
                continue;
            };
            found.extend(
                clause
                    .domain
                    .clone()
                    .filter_map(|index| body.root(Slot::PropertyDomain(index)))
                    .filter_map(|domain| {
                        annotation(program.body_tree.annotation_key(owner, domain))
                    })
                    .filter(|ty| {
                        !crate::type_facts::mentions_any(ty)
                            && !matches!(ty, Type::Unknown | Type::Hole)
                    })
                    .map(|expected| (identity, expected)),
            );
        }
    }
    found
}

/// Read a default in its definition, for an omission or for cycle detection.
pub(crate) enum ParameterDefaultRead<'a> {
    /// An omission supplies the concrete generics and the selected place.
    Specialization {
        arguments: &'a [Argument],
        type_packs: &'a [TypePackArgument],
        /// The view of the tests, where one of them writes the default (TST-1).
        test_candidates: Option<crate::TestCandidateScope>,
        expected: &'a Type,
        project: &'a dyn Fn(&Type) -> Type,
    },
    /// An untaken arm still contributes the dependencies it writes (UNIT-8).
    LexicalDependencies,
}

/// TST-1, GEN-2d: the default of the generic value parameter at `slot` of a
/// function, with the generic arguments and the type packs that a call gives
/// the function in place, and each call in it selected among the candidates of
/// `view`, where a test writes it, or else among the module's (TST-26). `None`
/// where it has none, or does not read there.
pub(crate) fn reread_generic_default(
    program: &Program,
    owner: (usize, usize),
    slot: usize,
    (arguments, type_packs): (&[Argument], &[TypePackArgument]),
    view: Option<crate::TestCandidateScope>,
) -> Option<DefaultExpr> {
    let unit = &program.modules[owner.0];
    let Some(Detail::Callable(read)) = unit.details.get(owner.1) else {
        return None;
    };
    let declared = &unit.declarations[owner.1];
    let view = crate::TestCandidateScope::of_writer(program, view, unit, declared);
    let written = written_generic_default(program, declared, read.generics.get(slot)?)?;
    let map: Vec<_> = (read.generics.iter().map(|generic| generic.at))
        .zip(arguments)
        .collect();
    let signature = super::candidates::in_instance(read, &map);
    let GenericKind::Value(ty) = &signature.generics[slot].kind else {
        return None;
    };
    let expected = (!names_parameter(ty)).then_some(ty);
    let packs = PackTypes::new(&read.generics, type_packs);
    let given = Application {
        arguments,
        type_packs,
        view,
        project: &|ty| packs.project_in_instance(program, ty, &map),
    };
    let _apart = program.read_apart();
    let mut diagnostics = Diagnostics::new();
    let place = (owner, &signature, written);
    let default = read_in_application(program, place, given, &mut diagnostics, |mut typer| {
        let value = typer.expression_use(written, expected);
        typer.take_default(value)
    });
    (!diagnostics.has_errors()).then_some(default)
}

/// What the call that takes a default gives the declaration that writes it.
struct Application<'a> {
    arguments: &'a [Argument],
    type_packs: &'a [TypePackArgument],
    /// The candidates that the reading sees (TST-1).
    view: Option<crate::TestCandidateScope>,
    /// A written type with the arguments and the packs in place.
    project: &'a dyn Fn(&Type) -> Type,
}

/// Runs `read` with a reader of the default `initialized` of `owner`, whose
/// `signature` has the arguments of `given` in place: the types the default
/// writes, the generic values it names and the packs it reads are the call's.
fn read_in_application<R>(
    program: &Program,
    (owner, signature, initialized): ((usize, usize), &Signature, Written<'_>),
    given: Application<'_>,
    diagnostics: &mut Diagnostics,
    read: impl FnOnce(Typer<'_>) -> R,
) -> R {
    let Application {
        arguments,
        type_packs,
        view,
        project,
    } = given;
    let unit = &program.modules[owner.0];
    let map: Vec<_> = (signature.generics.iter().map(|generic| generic.at))
        .zip(arguments)
        .collect();
    let packs = PackTypes::new(&signature.generics, type_packs);
    let branches = if type_packs.is_empty() {
        Vec::new()
    } else {
        super::selected_branches(program, initialized.owner)
    };
    let mut projected = tables::project_instance(
        program,
        owner.0,
        tables::Projection::Default(initialized),
        &map,
        &packs,
        &branches,
        project,
    );
    // The name is for the message alone, which the arm's reader writes.
    projected.forget_faulty_sizes(program, initialized.owner, |written| {
        super::sizes::branch_size(program, written, &map, "").is_some()
    });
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
            faulty_sizes: Some(&projected.faulty_sizes),
            branch_size_candidates: Some(&projected.branch_size_candidates),
            // UNIT-7: the types and keys are visible before the values.
            pack_inputs: (!type_packs.is_empty()).then_some(PackInputs {
                values: &[],
                types: &packs,
            }),
            ..Default::default()
        },
        ..super::Env::new(program, unit, &unit.declarations[owner.1], signature, found)
            .with_test_candidates(view)
    };
    read(Typer::from_env(env, found.selecting, diagnostics))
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
    let (arguments, type_packs, view, expected, project) = match reading {
        ParameterDefaultRead::Specialization {
            arguments,
            type_packs,
            test_candidates,
            expected,
            project,
        } => (
            arguments,
            type_packs,
            test_candidates,
            Some(expected),
            project,
        ),
        ParameterDefaultRead::LexicalDependencies => (no_arguments, no_packs, None, None, identity),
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
    // GEN-6g, UNIT-8, EXPR-5: reread against the selected candidate's concrete
    // parameter type when available, rather than the operator's projected type
    // (which remains `Unknown` for an unbound parameter or `any` on a
    // non-generic operator).
    // TYPE-8: keep the operator's concrete context when the candidate only
    // boxes the value, so rereading does not erase an empty aggregate's element
    // type or re-infer `[1]` as `list<i64>`. A candidate can take any type as
    // `any` (GEN-6b.4), and as an `any?` only what the operator gives as one.
    let projected = project(&read.parameters[index].ty);
    let ty = expected
        .filter(|ty| {
            let base = parameter_default_type(ty, false);
            let boxes_any = matches!(base, Type::Scalar(Scalar::Any))
                || matches!(base, Type::Nullable(inner) if matches!(**inner, Type::Scalar(Scalar::Any)));
            !names_parameter(ty)
                && super::fit::whole(ty)
                && !(boxes_any && !names_parameter(&projected) && super::fit::whole(&projected))
        })
        .cloned()
        .unwrap_or(projected);
    signature.parameters = vec![Parameter {
        ty,
        ..read.parameters[index].clone()
    }];
    let given = Application {
        arguments,
        type_packs,
        view,
        project,
    };
    let place = ((module, declaration), &signature, initialized);
    read_in_application(program, place, given, diagnostics, |mut typer| {
        if lexical {
            typer.modes.enter_lexical_defaults();
        }
        typer.defaults().pop().flatten()
    })
}

/// A field's default for its struct's arguments.
#[ext(FieldDefaultInstances)]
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
        self.specialize_field_default_in(field, arguments, None, expected)
    }

    /// UNIT-7, GEN-10d: specialize a default in its inferred application.
    pub fn specialize_field_default_in(
        &self,
        field: FieldRef,
        arguments: &[Argument],
        widths: Option<&[usize]>,
        expected: &Type,
    ) -> Option<DefaultExpr> {
        self.read_field_default(field, arguments, widths, expected, &mut Diagnostics::new())
    }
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
        typer.modes.enter_lexical_defaults();
        typer.results.audit_default_names();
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
            if let Some(visits) = typer.results.default_name_visits() {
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
            typer.results.diagnostics.emit(report);
        }
    }
}
