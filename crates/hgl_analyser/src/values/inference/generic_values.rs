//! Which constant a generic value parameter of a call gets, from a named
//! argument, a written value or the type of an argument, and whether it
//! fits the parameter's type (GEN-8, GEN-13). Part of [`super`].

use super::*;
use crate::constant::{Refused, Typed};
use crate::hir::UnaryOperator;
use crate::services::placed_value_patterns;
use crate::values::dependent_packs::given_generic;
use crate::values::shared_packs::{named_packs, packed_value_pattern};
use crate::values::unification::{binding_pattern, result_match};

/// The type of `generic`, a parameter that nothing in its signature gives
/// one: a hole where a call's argument says it (GEN-13b), and unknown where
/// its declaration was reported (ERR-9).
fn unplaced_type(program: &Program, generic: &GenericParameter) -> Type {
    if program.argument_typed.contains(&generic.at) {
        Type::Hole
    } else {
        Type::Unknown
    }
}

/// GEN-13a: the types that the signature gives value parameter `slot`, or
/// its [`unplaced_type`]. None for a parameter that is no value.
fn written_value_patterns(program: &Program, signature: &Signature, slot: usize) -> Vec<Type> {
    let generic = &signature.generics[slot];
    let mut types = placed_value_patterns(program, signature, slot);
    if types.is_empty() && matches!(generic.kind, GenericKind::Value(_)) {
        types.push(unplaced_type(program, generic));
    }
    types
}

/// Whether a part of `ty` is unknown: reported, and not still to be inferred
/// (ERR-9).
fn has_unknown(ty: &Type) -> bool {
    ty.any_part(&|part| matches!(part, Type::Unknown), &|_| false)
}

/// ERR-9: whether a part of the place `declared` was reported: a part that is
/// declared, or one that the call gives it by a generic argument or an entry
/// of a pack. `expanded` is what [`packed_value_pattern`] gives for it: no
/// type is expanded here. A pack still undecided has reported nothing, and the
/// unknown type that `found` holds for a pack is a marker alone
/// ([`tuple_pack_bindings`](crate::values::unification::tuple_pack_bindings)).
fn place_reported(
    (declared, expanded): (&Type, &Type),
    generics: &[GenericParameter],
    packs: &[hir::TypePackArgument],
    found: &[Option<Argument>],
) -> bool {
    let named = || named_packs(declared, generics, packs);
    let in_packs = if named().all(|(_, pack)| pack.is_some()) {
        has_unknown(expanded)
    } else {
        // Nothing is expanded beside an undecided pack, so the entries of the
        // others say it.
        has_unknown(declared)
            || named().any(|(at, pack)| {
                pack.is_some_and(|pack| pack.types.iter().any(has_unknown)) && spreads(declared, at)
            })
    };
    in_packs
        || generics.iter().zip(found).any(|(generic, given)| {
            !matches!(generic.kind, GenericKind::Pack { .. })
                && matches!(given, Some(Argument::Type(given)) if has_unknown(given))
                && mentions(declared, &[generic.at])
        })
}

/// GEN-10, GEN-30: whether `ty` spreads the pack declared at `pack`, and does
/// not only name a member of it.
pub(in crate::values) fn spreads(ty: &Type, pack: Location) -> bool {
    ty.any_part(
        &|part| {
            matches!(part, Type::Parameter { at, .. } | Type::Expansion { pack: at, .. }
                if *at == pack)
        },
        &|_| false,
    )
}

impl<'a> Typer<'a> {
    /// The named arguments of a call that give a generic value
    /// parameter of the callee, each recorded in `found` as the
    /// constant it is. Returns each with the position of its parameter
    /// among `generics`, in the order written.
    ///
    /// GEN-8: "A call may give a generic value parameter of its callee
    /// by name, among its named arguments ... The value a call gives a
    /// generic value parameter is a compile-time constant ... Any other
    /// rejects."
    pub(in crate::values) fn named_generics(
        &mut self,
        list: &SourceUse,
        signature: &crate::types::Signature,
        found: &mut [Option<Argument>],
        braces_only: bool,
    ) -> Vec<(usize, SourceUse)> {
        let mut named = Vec::new();
        for (brace, name, value) in self.call_entries(list) {
            let Some(name) = name else {
                continue;
            };
            let Some(index) = given_generic(signature, (brace, name.text.as_ref()), braces_only)
            else {
                continue;
            };
            // Given among the call's generic arguments too, `f<2>(N:
            // 3)`, or twice by name.
            if found[index].is_some() {
                self.results.diagnostics.emit(error(
                    Category::Name,
                    codes::ARGUMENT_DUPLICATE,
                    Location::new(self.env.file, name.span),
                    format!("`{}` is given twice", name.text.as_ref()),
                    "EXPR-2",
                ));
                // Read for what it reports itself.
                self.read_source(&value, Some(&Type::Unknown));
                continue;
            }
            // Read as a value of the parameter's type where that names
            // no other parameter: one that does is held to it once that
            // is known (`generic_values`), and its type reported there.
            let pattern = written_value_patterns(self.env.program, signature, index)
                .into_iter()
                .next();
            let expected = pattern.as_ref().filter(|ty| !names_parameter(ty));
            self.remember_type_queries_in(&value);
            let dictionary = pattern
                .as_ref()
                .filter(|_| expected.is_none())
                .and_then(|ty| self.dependent_dictionary(&value, ty));
            // GEN-8, ERR-9: without the dictionary context a bare key
            // looks like a field and a second read misses failed entries.
            let failed = dictionary
                .as_ref()
                .is_some_and(|read| read.as_ref().is_ok_and(Typed::evaluation_failed));
            let mut read = match dictionary {
                Some(read) => read.map(|typed| typed.value),
                None => self.computed_constant(&value, expected),
            };
            if expected.is_none()
                && pattern
                    .as_ref()
                    .is_some_and(|ty| inferred_value_place(signature, index, ty))
                && (failed
                    || self
                        .computed_value(value.view(), None)
                        .is_ok_and(|read| read.evaluation_failed()))
            {
                read = Ok(ConstantValue::Unevaluated);
            } else if let Some(why) = failed
                .then_some(Refused::Fails)
                .or_else(|| self.not_constant(&read, value.view(), expected))
            {
                self.report_named_failure(&value, expected, why, &format!("`{}`", name.text));
            }
            self.warn_constant_brackets(value.view(), expected);
            found[index] = Some(Argument::Constant(Constant {
                text: constant_text(&value),
                value: read.unwrap_or(ConstantValue::Unknown),
            }));
            named.push((index, value));
        }
        named
    }

    /// CTRL-10, EXPR-2: whether `node`, which value functions or an `if`
    /// compute (UNIT-13) and a call writes for the generic value parameter
    /// `slot` of `signature`, is a value of its type as an ordinary
    /// expression is: the constant reader reads only what is evaluated.
    /// What is wrong is reported. One whose place names another parameter, or
    /// is a struct's, is read when that is known ([`Self::generic_values`]).
    /// Where nothing gives the parameter a type, the expression has its own.
    pub(super) fn computed_argument_fits(
        &mut self,
        node: Written<'_>,
        constant: &Constant,
        (signature, slot): (&Signature, usize),
    ) -> bool {
        // GEN-7l, EXPR-9: substitution reduces a repeated collection to
        // Unevaluated. Read the original braces to recover the pair, even
        // inside a call whose result does not use the collection (EXPR-2).
        if matches!(constant.value, ConstantValue::Unknown)
            || matches!(constant.value, ConstantValue::Unevaluated)
                && (self.env.instance().is_empty()
                    || !crate::constant::contains_braces(node.body(), node.used))
        {
            return true;
        }
        // GEN-13: a parameter written without a type, which nothing in the
        // signature places, says none.
        let program = self.env.program;
        let ty = written_value_patterns(program, signature, slot)
            .into_iter()
            .next()
            .unwrap_or_else(|| unplaced_type(program, &signature.generics[slot]));
        if names_parameter(&ty) || inferred_value_place(signature, slot, &ty) {
            return true;
        }
        // A type with a reported part is not known as a whole (ERR-9).
        let ty = match ty {
            Type::Hole => Type::Hole,
            ty if whole(&ty) => ty,
            _ => Type::Unknown,
        };
        #[cfg(test)]
        WRITTEN_VALUE_PLACES.with_borrow_mut(|places| {
            places.push((signature.generics[slot].name.clone(), ty.clone()));
        });
        let node = node.retain();
        if !matches!(
            self.source_constant(&node, Some(&ty)),
            Err(Fault::NotConstant)
        ) {
            return true;
        }
        let reported = self.results.diagnostics.len();
        let value = self.read_generic_argument(&node, &ty);
        if !ty.is_untold() {
            let name = &signature.generics[slot].name;
            self.fit(value, &ty, &format!("the generic value parameter `{name}`"));
        }
        self.results.diagnostics.len() == reported
    }

    /// FN-7, GEN-8c: reports why `node`, a generic argument at `at` that waited
    /// for the declarations and holds no `type(e)`, has no value. An error in the
    /// expression itself is told in place of the general one (ERR-9). True where
    /// the argument has an error, now or from an earlier reading.
    pub(super) fn refuse_awaited(
        &mut self,
        node: Written<'_>,
        at: Location,
        expected: Option<&Type>,
        place: &str,
    ) -> bool {
        let told = |typer: &Self| {
            typer.results.diagnostics.as_slice().iter().any(|report| {
                let (inner, outer) = (report.primary.span, at.span);
                report.severity == hgl_diagnostics::Severity::Error
                    && report.primary.file == at.file
                    && outer.start <= inner.start
                    && inner.end <= outer.end
            })
        };
        let retained = node.retain();
        if matches!(
            self.source_constant(&retained, expected),
            Err(Fault::NotConstant)
        ) {
            let value = self.read_generic_argument(&retained, expected.unwrap_or(&Type::Hole));
            if let Some(expected) = expected {
                self.fit(value, expected, place);
            }
        }
        if !told(self) {
            self.resolve_deferred_constant(at, Some(node), expected, Some(place));
        }
        told(self)
    }

    /// GEN-8, GEN-13a: retain sources whose expected types need call checking.
    pub(in crate::values) fn dependent_written_values(
        &self,
        written: Option<&CallArguments>,
        signature: &Signature,
        sources: &[Option<Written<'_>>],
    ) -> Vec<(usize, SourceUse)> {
        let Some(written) = written else {
            return Vec::new();
        };
        // GEN-8b: a named pack takes no written argument, and another pack
        // takes every one from its place on.
        signature
            .written_generics()
            .into_iter()
            .take_while(|&slot| !matches!(signature.generics[slot].kind, GenericKind::Pack { .. }))
            .zip(&written.arguments)
            .enumerate()
            .filter_map(|(index, (slot, (_, argument)))| {
                let Argument::Constant(value) = argument else {
                    return None;
                };
                let ty = callable_value_pattern(self.env.program, signature, slot)?;
                if (!inferred_value_place(signature, slot, &ty) && !names_parameter(&ty))
                    || matches!(value.value, ConstantValue::Unknown)
                {
                    return None;
                }
                sources[index].map(|node| (slot, node.retain()))
            })
            .collect()
    }

    /// GEN-7, GEN-8: a field constant must fit throughout the caller's domain.
    fn field_constant_in_place(
        &mut self,
        node: &SourceUse,
        expected: &Type,
        place: &str,
    ) -> ConstantValue {
        let at = node.at();
        let value =
            self.resolve_deferred_constant(at, Some(node.view()), Some(expected), Some(place));
        if !names_parameter(expected) || matches!(value, ConstantValue::Unknown) {
            return value;
        }
        let Some(actual) = self
            .typed_value(node.view(), None)
            .ok()
            .and_then(|read| read.ty().cloned())
        else {
            return value;
        };
        if self.admits(expected, &actual) {
            return value;
        }
        let domains = self.finite_domains();
        let choices: Vec<_> = domains
            .memberships()
            .into_iter()
            .filter(|(parameter, _)| mentions(expected, &[*parameter]))
            .collect();
        let trials = domains.ordinary_trials(&choices);
        if !trials.is_empty()
            && trials.len() <= crate::INSTANCES
            && trials.iter().all(|trial| {
                let map: Vec<_> = trial.iter().map(|(at, argument)| (*at, argument)).collect();
                let ty = substitute_within(expected, &map);
                if names_parameter(&ty) {
                    return self.admits(&ty, &actual);
                }
                self.source_constant(node, Some(&ty))
                    .is_ok_and(|read| crate::constant::worked_out(&read))
            })
        {
            return value;
        }
        if let Some(report) = Fault::Mismatch(Some(Box::new(actual))).report(at, place, expected) {
            self.results.diagnostics.emit(report);
        }
        ConstantValue::Unknown
    }

    /// GEN-13a: the report where `node`, a value that the body's own generic
    /// parameter gives, does not fit one of the types `fixed` of its `place`.
    fn forwarded_value_mismatch(
        &mut self,
        node: &SourceUse,
        fixed: &[Type],
        place: &str,
    ) -> Option<hgl_diagnostics::Diagnostic> {
        fixed.iter().find_map(
            |expected| match self.typed_value(node.view(), Some(expected)) {
                Ok(actual) => self.conformance_fault(actual.ty()?, expected, node.at(), place),
                Err(fault @ Fault::Mismatch(_)) => fault.report(node.at(), place, expected),
                Err(_) => None,
            },
        )
    }

    /// GEN-13a, EXPR-5: fit written generic values after their places settle.
    pub(in crate::values) fn generic_values(
        &mut self,
        callee: &str,
        signature: &Signature,
        named: &[(usize, SourceUse)],
        packs: &[hir::TypePackArgument],
        found: &mut [Option<Argument>],
    ) {
        let generics = &signature.generics;
        let own: Vec<Location> = generics.iter().map(|generic| generic.at).collect();
        // GEN-12: in the order they are declared, whatever order the
        // call writes them in.
        let mut ordered: Vec<&(usize, SourceUse)> = named.iter().collect();
        ordered.sort_by_key(|(index, _)| *index);
        for (index, node) in ordered {
            let declared = written_value_patterns(self.env.program, signature, *index);
            let patterns: Vec<_> = declared
                .iter()
                .map(|ty| packed_value_pattern(ty, generics, packs))
                .collect();
            let Some(first) = patterns.first() else {
                continue;
            };
            if self.results.diagnostics.as_slice().iter().any(|report| {
                report.primary == node.at() && report.code.as_str() == codes::TYPE_MISMATCH
            }) {
                continue;
            }
            let slot_type = |pattern: &Type, found: &[_]| generic_value_place(pattern, &own, found);
            let chosen = patterns.iter().position(|ty| whole(&slot_type(ty, found)));
            let pattern = chosen.map_or(first, |chosen| &patterns[chosen]);
            let expected = slot_type(pattern, found);
            if self
                .env
                .program
                .is_field_name_argument(node.owner, node.used)
            {
                let place = format!("`{}` of `{callee}`", generics[*index].name);
                for ty in &patterns {
                    let expected = slot_type(ty, found);
                    if whole(&expected)
                        && let Some(Argument::Constant(constant)) = &mut found[*index]
                        && !matches!(constant.value, ConstantValue::Unknown)
                    {
                        constant.value = self.field_constant_in_place(node, &expected, &place);
                    }
                }
                continue;
            }
            let place = format!("the generic value parameter `{}`", generics[*index].name);
            let mut symbolic = None;
            let mut fixed = Vec::new();
            for ty in &patterns {
                let expected = slot_type(ty, found);
                if let Some(value) =
                    self.symbolic_pack_value(node, &expected, &generics[*index].name)
                {
                    symbolic = Some(value);
                } else if whole(&expected) {
                    fixed.push(expected);
                }
            }
            if let Some(value) = symbolic {
                let mismatch = self.forwarded_value_mismatch(node, &fixed, &place);
                if let Some(report) = mismatch {
                    self.report_branch_admission(report);
                }
                found[*index] = Some(Argument::Constant(value));
                continue;
            }
            let reported = self.results.diagnostics.len();
            let context = if whole(&expected) {
                &expected
            } else if place_reported(
                (&declared[chosen.unwrap_or(0)], pattern),
                generics,
                packs,
                found,
            ) {
                &Type::Unknown
            } else {
                &Type::Hole
            };
            #[cfg(test)]
            WRITTEN_VALUE_PLACES.with_borrow_mut(|places| {
                places.push((generics[*index].name.clone(), context.clone()));
            });
            let value = self.read_generic_argument(node, context);
            for ty in &patterns {
                infer(ty, &value.ty, generics, found);
            }
            let expected = slot_type(pattern, found);
            let value = self.fit(value, &expected, &place);
            for ty in patterns.iter().filter(|&ty| ty != pattern) {
                let expected = slot_type(ty, found);
                if self.results.diagnostics.len() == reported
                    && whole(&expected)
                    && let Some(report) =
                        self.conformance_fault(&value.ty, &expected, value.at, &place)
                {
                    self.results.diagnostics.emit(report);
                }
            }
            // Store the constant in its fitted type (EXPR-5).
            if whole(&expected) {
                found[*index] = Some(self.fit_generic_value_constant(
                    node,
                    (signature, *index, pattern),
                    (&expected, &place),
                    reported,
                    found[*index].as_ref(),
                ));
            }
        }
        // GEN-13a, EXPR-5: check all alternatives of a forwarded value.
        if !named.is_empty() {
            self.misforwarded_in(
                callee,
                generics,
                &known_arguments(generics, found, None),
                named.iter().filter_map(|(slot, node)| {
                    Some((*slot, found[*slot].as_ref()?, move || node.at()))
                }),
            );
        }
    }

    /// EXPR-5, GEN-8, TYPE-8: computes and fits a written generic value
    /// argument once its expected type is whole.
    fn fit_generic_value_constant(
        &mut self,
        node: &SourceUse,
        (signature, index, pattern): (&Signature, usize, &Type),
        (expected, place): (&Type, &str),
        reported: usize,
        prior: Option<&Argument>,
    ) -> Argument {
        let read = self.computed_constant(node, Some(expected));
        let known = matches!(&read, Ok(value)
        if crate::constant::worked_out(value)
            && !crate::constant::unsettled_comparison(
                value,
                self.env.program,
                self.constants_at(node.view()),
            ));
        let quiet = self.results.diagnostics.len() == reported;
        let value = if !known && quiet && inferred_value_place(signature, index, pattern) {
            self.resolve_deferred_constant(
                node.at(),
                Some(node.view()),
                Some(expected),
                Some(place),
            )
        } else {
            // GEN-8, TYPE-8: braces that were a constant before their
            // place had a type can be none in it: those of a `set<T>`
            // hold boxes once the call gives `any` for `T`.
            if quiet
                && let (Some(Argument::Constant(untyped)), Ok(typed)) = (prior, &read)
                && crate::constant::worked_out(&untyped.value)
                && crate::constant::braces_lost(&untyped.value, typed)
                && let Some(why) = self.not_constant(&read, node.view(), Some(expected))
            {
                let name = format!("`{}`", signature.generics[index].name);
                self.results.diagnostics.emit(why.report(node.at(), &name));
            }
            read.unwrap_or(ConstantValue::Unknown)
        };
        self.fitted_named_value(node, value, expected)
    }

    /// UNIT-13: the argument that `node`, written by the parameter's name,
    /// gives as `value` of the type `expected`: the one that the same constant
    /// written after the callee's name gives.
    fn fitted_named_value(
        &mut self,
        node: &SourceUse,
        value: ConstantValue,
        expected: &Type,
    ) -> Argument {
        Argument::Constant(Constant {
            text: constant_text(node),
            value: self.normalize_struct_argument(node.view(), value, Some(expected)),
        })
    }

    /// TYPE-11: use declared parameter types for both written and inferred arguments.
    pub(in crate::values) fn value_type_from_signature(
        &self,
        value: &ConstantValue,
    ) -> Option<Type> {
        self.inferred_value_type(value, &|at| self.declared_parameter_type(at))
    }

    /// The type of `value`, a constant an argument's type gives: of one
    /// that forwards a value parameter of the declaration being read, or
    /// names a module's constant, the type declared for it (TYPE-11), and
    /// of an expression over one, `d * 2`, what its symbol gives (OPS-1).
    pub(in crate::values) fn inferred_value_type(
        &self,
        value: &ConstantValue,
        parameter: &dyn Fn(Location) -> Option<Type>,
    ) -> Option<Type> {
        let infer = |value: &ConstantValue| self.inferred_value_type(value, parameter);
        match value {
            ConstantValue::Parameter { at, .. } => parameter(*at),
            ConstantValue::Unary(UnaryOperator::Negate, operand) => infer(operand),
            ConstantValue::Unary(UnaryOperator::Not, _) => Some(Type::Scalar(Scalar::Bool)),
            ConstantValue::Binary(operator, left, right) => {
                crate::constant::binary_type(*operator, infer(left).as_ref(), infer(right).as_ref())
            }
            ConstantValue::RangeLength(..) => Some(Type::Scalar(Scalar::I64)),
            ConstantValue::Choice(parts) => infer(&parts[1]),
            ConstantValue::Constructed { of, .. } => {
                Some(crate::constant::enum_type(self.env.program, of.declared))
            }
            ConstantValue::List(values) => {
                let mut element = Type::Hole;
                let mut null = false;
                for value in values {
                    match infer(value) {
                        _ if matches!(value, ConstantValue::Null) => null = true,
                        Some(ty) => element = ty,
                        None => {}
                    }
                }
                if null {
                    element = Type::Nullable(Box::new(element));
                }
                Some(Type::List {
                    element: Box::new(element),
                    size: None,
                })
            }
            ConstantValue::Tuple(values) => Some(Type::Tuple(
                values
                    .iter()
                    .map(|value| infer(value).unwrap_or(Type::Hole))
                    .collect(),
            )),
            value => crate::constant::given_type(self.env.program, value),
        }
    }

    /// GEN-10: expand the packs alone. Substituting the inferred value
    /// as well would erase the slot whose declared type we need.
    pub(in crate::values) fn inferred_slot_type(
        &self,
        at: Location,
        pattern: &Type,
        actual: &Type,
        packs: &PackTypes<'_>,
    ) -> Option<Type> {
        if packs.bindings().is_empty() {
            return self.slot_type(at, pattern, actual);
        }
        self.slot_type(at, &packs.project(pattern, &[]).ok()?, actual)
    }

    /// GEN-13: the type a struct declares for the value parameter that
    /// takes, in `actual`, what `pattern` names the parameter at `at` for:
    /// the `list<str>` of `Fixed<list<str>, []>` for the `K` of
    /// `Fixed<T, K>`. `None` where no struct says it.
    fn slot_type(&self, at: Location, pattern: &Type, actual: &Type) -> Option<Type> {
        let part = |pattern: &Type, actual: &Type| self.slot_type(at, pattern, actual);
        match (pattern, actual) {
            (Type::Nullable(pattern), Type::Nullable(actual))
            | (Type::Set(pattern), Type::Set(actual))
            | (Type::Endpoint(pattern), Type::Endpoint(actual))
            | (Type::Atomic(pattern), Type::Atomic(actual))
            | (Type::Delta(pattern), Type::Delta(actual))
            | (
                Type::List {
                    element: pattern, ..
                },
                Type::List {
                    element: actual, ..
                },
            )
            | (
                Type::RollingWindow { value: pattern, .. },
                Type::RollingWindow { value: actual, .. },
            ) => part(pattern, actual),
            (Type::Nullable(pattern) | Type::Atomic(pattern), actual) => part(pattern, actual),
            (
                Type::Dict { key, value },
                Type::Dict {
                    key: actual_key,
                    value: actual_value,
                },
            )
            | (
                Type::Result {
                    value: key,
                    error: value,
                },
                Type::Result {
                    value: actual_key,
                    error: actual_value,
                },
            ) => part(key, actual_key).or_else(|| part(value, actual_value)),
            (Type::Tuple(patterns), Type::Tuple(actuals)) if patterns.len() == actuals.len() => {
                patterns
                    .iter()
                    .zip(actuals)
                    .find_map(|(pattern, actual)| part(pattern, actual))
            }
            (
                Type::Named {
                    module,
                    declaration,
                    arguments,
                    ..
                },
                Type::Named {
                    module: actual_module,
                    declaration: actual_declaration,
                    arguments: actual_arguments,
                    ..
                },
            ) if (module, declaration) == (actual_module, actual_declaration)
                && arguments.len() == actual_arguments.len() =>
            {
                let Detail::Struct(read) = &self.env.program.modules[*module].details[*declaration]
                else {
                    return None;
                };
                let map = read.single_arguments(actual_arguments);
                arguments
                    .iter()
                    .zip(actual_arguments)
                    .find_map(|(pattern, actual)| match (pattern, actual) {
                        (Argument::Type(pattern), Argument::Type(actual)) => part(pattern, actual),
                        (Argument::Constant(named), Argument::Constant(_))
                            if matches!(binding_pattern(&named.value), ConstantValue::Parameter { at: named, .. } if *named == at) =>
                        {
                            read.generics.iter().find_map(|generic| match &generic.kind {
                                GenericKind::Value(ty)
                                    if map.iter().any(|(slot, given)| {
                                        *slot == generic.at && std::ptr::eq(*given, actual)
                                    }) =>
                                {
                                    Some(substitute_within(ty, &map))
                                }
                                _ => None,
                            })
                        }
                        _ => None,
                    })
            }
            _ => None,
        }
    }

    /// GEN-2b, TYPE-11: whether `value`, which a type says a generic value
    /// parameter is, is of the type `expected` declared for the parameter;
    /// what it is instead, for a message, where it is not. `slot` is the
    /// type declared where the value stands, where a struct says one
    /// ([`Typer::slot_type`]). One whose type is not known here fits.
    pub(in crate::values) fn unfit_inferred(
        &self,
        value: &ConstantValue,
        slot: Option<Type>,
        expected: &Type,
    ) -> Option<String> {
        let read = Typed::of(
            value.clone(),
            // GEN-13b: an unmarked struct parameter has the type of
            // its argument. Its placeholder must not hide that type.
            slot.filter(|ty| !ty.is_untold())
                .or_else(|| self.value_type_from_signature(value)),
        );
        let described = crate::constant::described(&read);
        crate::constant::fit(read, Some(expected), self.env.program)
            .is_err()
            .then_some(described)
    }

    /// GEN-2b: reports the first generic value parameter that the call's
    /// place or an argument's type gives a value of another type than it
    /// declares, where that is given: at `at` for the place, at the
    /// argument otherwise. `place` is the result and the type expected of
    /// it, and `inputs` are each parameter's pattern with what it is given.
    pub(in crate::values) fn check_inferred_values(
        &mut self,
        at: Location,
        generics: &[GenericParameter],
        place: Option<(&Type, &Type)>,
        inputs: &[(usize, &Type, Type, Location)],
        found: &[Option<Argument>],
    ) {
        if !generics
            .iter()
            .any(|g| matches!(g.kind, GenericKind::Value(_)))
        {
            return;
        }
        let own: Vec<_> = generics.iter().map(|generic| generic.at).collect();
        let mut inputs: Vec<_> = inputs.iter().collect();
        inputs.sort_by_key(|(slot, ..)| *slot);
        // GEN-2b, GEN-10: matching reads pack widths, never the other
        // value bindings. Clear the values together and record the first
        // source of each in declared order. Only a new pack width can
        // make an earlier tuple match on the next pass.
        let mut said: Vec<_> = found
            .iter()
            .map(|given| match given {
                Some(Argument::Constant(_) | Argument::Type(Type::Unknown | Type::Hole)) => None,
                other => other.clone(),
            })
            .collect();
        let mut sources = vec![None; generics.len()];
        let mut remaining: Vec<_> = generics
            .iter()
            .enumerate()
            .filter_map(|(index, generic)| {
                (matches!(generic.kind, GenericKind::Value(_))
                    && matches!(found[index], Some(Argument::Constant(_))))
                .then_some(index)
            })
            .collect();
        let widths = |said: &[Option<Argument>]| {
            generics
                .iter()
                .zip(said)
                .filter(|(generic, binding)| {
                    matches!(generic.kind, GenericKind::Pack { .. }) && binding.is_some()
                })
                .count()
        };
        while !remaining.is_empty() {
            let before = widths(&said);
            let mut record = |pattern, actual, source, said: &[Option<Argument>]| {
                remaining.retain(|&index| {
                    if said[index].is_none() {
                        return true;
                    }
                    sources[index] = Some((pattern, actual, source));
                    false
                });
                remaining.is_empty()
            };
            if let Some((result, expected)) = place {
                infer_from_place(result, expected, false, generics, &mut said);
                // ERR-12: locate the supplying slot inside the same
                // payload that inference matched under a ? or result.
                let (result, expected, _) = result_match(result, expected, false);
                if record(result, expected, at, &said) {
                    break;
                }
            }
            for &&(_, pattern, ref actual, source) in &inputs {
                #[cfg(test)]
                INPUT_REPLAYS.set(INPUT_REPLAYS.get() + 1);
                infer(pattern, actual, generics, &mut said);
                if record(pattern, actual, source, &said) {
                    break;
                }
            }
            if widths(&said) == before {
                break;
            }
        }
        let packs = tuple_pack_bindings(generics, &mut said, &self.env.signature.generics);
        let packs = PackTypes::new(generics, &packs);
        for (index, generic) in generics.iter().enumerate() {
            let (GenericKind::Value(declared), Some(Argument::Constant(value))) =
                (&generic.kind, &found[index])
            else {
                continue;
            };
            // What the call writes is held to its type as it is read.
            let Some((pattern, actual, source)) = sources[index] else {
                continue;
            };
            let expected = generic_value_place(declared, &own, found);
            let slot = self.inferred_slot_type(generic.at, pattern, actual, &packs);
            let Some(described) = self.unfit_inferred(&value.value, slot, &expected) else {
                continue;
            };
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                source,
                format!(
                    "this gives `{}` a value that is {described}, and `{}` is `{expected}`",
                    generic.name, generic.name
                ),
                "GEN-2",
            ));
            return;
        }
    }
}

#[cfg(test)]
thread_local! {
    /// The type each written generic value was read at, by its parameter.
    static WRITTEN_VALUE_PLACES: std::cell::RefCell<Vec<(String, Type)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// GEN-8, GEN-13, GEN-13b, ERR-9: a call reads a value, written by position
/// or by name, at a hole where its parameter has no type and nothing was
/// reported of it. It reads one at an unknown type where the declared type, a
/// part of it, or the parameter's kind was reported.
#[test]
fn a_written_value_is_read_at_a_hole_unless_its_parameter_was_reported() {
    let (reports, places) = crate::tests::analyse_with_core(
        "const fn open<Open>() -> i64 => 1
const fn stated<Stated>() -> i64 requires Stated == 1 => 1
const fn typed<const Typed: i64>() -> i64 => 1
const fn missing<const Missed: Missing>() -> i64 => 1
const fn clash<Clash>(x: Clash) -> list<i64, Clash> => [1]
const fn given<Given>() -> i64 requires Given == 1 => 1
const fn kept<const Kept: i64>() -> i64 => 1
const fn partly<const Partly: list<Missing>>() -> i64 => 1
const fn a() -> i64 => open<1>()
const fn b() -> i64 => stated<1>()
const fn c() -> i64 => typed<1>()
const fn d() -> i64 => missing<1>()
const fn e() -> list<i64, 1> => clash<1>(1)
const fn f() -> i64 => given(Given: 1)
const fn g() -> i64 => kept(Kept: 1)
const fn h() -> i64 => partly(Partly: [1])
",
        || WRITTEN_VALUE_PLACES.with_borrow_mut(Vec::clear),
        || WRITTEN_VALUE_PLACES.take(),
    );
    let conflicts = (reports.as_slice().iter())
        .filter(|report| report.code.as_str() == codes::GENERIC_KIND_CONFLICT);
    assert_eq!(conflicts.count(), 1, "{:?}", reports.as_slice());
    for (name, expected) in [
        ("Open", Type::Hole),
        ("Stated", Type::Hole),
        ("Typed", Type::Scalar(Scalar::I64)),
        ("Missed", Type::Unknown),
        ("Clash", Type::Unknown),
        ("Given", Type::Hole),
        ("Kept", Type::Scalar(Scalar::I64)),
        ("Partly", Type::Unknown),
    ] {
        let read: Vec<_> = (places.iter())
            .filter(|(parameter, _)| parameter == name)
            .map(|(_, ty)| ty)
            .collect();
        assert!(!read.is_empty(), "`{name}` is read: {places:?}");
        assert!(read.iter().all(|ty| **ty == expected), "{name}: {read:?}");
    }
}

/// Two packs `Ts` and `Us`, and the places `tuple<...Ts>` and
/// `tuple<...Ts, ...Us>`.
#[cfg(test)]
fn places_of_packs() -> ([GenericParameter; 2], [Type; 2]) {
    use hgl_source::{SourceMap, Span};
    let file = SourceMap::new().add("m.hgl", "Ts Us").unwrap();
    let generics = [("Ts", 0), ("Us", 3)].map(|(name, start)| GenericParameter {
        name: name.into(),
        at: Location::new(file, Span::new(start, start + 2)),
        kind: GenericKind::Pack {
            minimum: 0,
            maximum: None,
        },
        inferred_list_size: false,
        stated_types: None,
        result_only: false,
        keyed_by_name: false,
    });
    let spread = |generic: &GenericParameter| Type::Parameter {
        name: generic.name.as_str().into(),
        at: generic.at,
    };
    let first = Type::Tuple(vec![spread(&generics[0])]);
    let both = Type::Tuple(generics.iter().map(spread).collect());
    (generics, [first, both])
}

/// GEN-10, ERR-9: an unknown entry of a pack that the place spreads was
/// reported. A pack still undecided, one the place does not name, and the
/// marker kept for a pack captured from a tuple say nothing of it.
#[test]
fn a_place_is_reported_by_the_entries_of_the_packs_it_spreads() {
    let (generics, [first, both]) = places_of_packs();
    let whole_entry = Type::Scalar(Scalar::I64);
    let reported = hir::TypePackArgument::positional(0, vec![whole_entry.clone(), Type::Unknown]);
    let known = hir::TypePackArgument::positional(0, vec![whole_entry]);
    let other = hir::TypePackArgument::positional(1, vec![Type::Unknown]);
    let pending = hir::TypePackArgument {
        infer_from_arguments: true,
        ..reported.clone()
    };
    let marker = Some(Argument::Type(Type::Unknown));
    for (place, packs, expected) in [
        (&first, vec![reported.clone()], true),
        (&both, vec![reported], true),
        (&first, vec![known.clone()], false),
        (&both, vec![known.clone()], false),
        (&first, vec![known, other], false),
        (&first, vec![pending], false),
        (&first, Vec::new(), false),
    ] {
        for found in [[None, None], [marker.clone(), marker.clone()]] {
            let expanded = packed_value_pattern(place, &generics, &packs);
            let read = place_reported((place, &expanded), &generics, &packs, &found);
            assert_eq!(read, expected, "{place:?} of {packs:?}, {found:?}");
        }
    }
}

/// GEN-10, GEN-13d: nothing is expanded in a place that names an undecided
/// pack, so a decided pack past the size limit registers no refusal there.
#[test]
fn a_place_with_an_undecided_pack_is_not_expanded() {
    use crate::substitution::{WEIGHT, size_failures};
    let (generics, [_, both]) = places_of_packs();
    let entry = Type::Scalar(Scalar::I64);
    let heavy = hir::TypePackArgument::positional(0, vec![entry.clone(); WEIGHT]);
    let light = hir::TypePackArgument::positional(1, vec![entry]);
    let refusals = |packs: &[hir::TypePackArgument]| {
        let before = size_failures();
        let expanded = packed_value_pattern(&both, &generics, packs);
        assert_eq!(expanded, Type::Unknown);
        let reported = place_reported((&both, &expanded), &generics, packs, &[None, None]);
        (size_failures() - before, reported)
    };
    assert_eq!(refusals(std::slice::from_ref(&heavy)), (0, false));
    assert_eq!(refusals(&[heavy, light]), (1, true));
}
