//! A written type that asks for another by `type(e)`, resolved in the body
//! that is being read, an instance's or not (TYPE-18, GEN-7). Part of
//! [`super`].

use super::*;

impl<'a> Typer<'a> {
    /// Resolves any deferred `type(...)` generic arguments inside `ty` in the
    /// current body scope and checks `requires` on newly resolved struct
    /// applications (TYPE-18, GEN-3, GEN-13).
    pub(in crate::values) fn resolve_deferred_in_type(&mut self, at: Location, ty: &Type) -> Type {
        if !crate::constant::type_has_deferred_query(ty) {
            return ty.clone();
        }
        let resolved = self.resolve_deferred_in_type_inner(at, ty);
        self.check_struct_applications(at, &resolved);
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
                                crate::values::type_queries::applied_default(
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
            Type::PackMember {
                pack,
                name,
                key,
                by_position,
                sequence,
            } => {
                let mut resolved = Type::PackMember {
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
                    by_position: *by_position,
                    sequence: sequence.as_ref().map(|types| {
                        types
                            .iter()
                            .map(|ty| self.resolve_deferred_in_type_inner(at, ty))
                            .collect()
                    }),
                };
                crate::values::pack_lengths::normalize_pack_members(
                    self.env.program,
                    &mut resolved,
                );
                resolved
            }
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

    /// Resolves a deferred `type(...)` generic argument value in the current
    /// body scope, preserving operand diagnostics (TYPE-18, GEN-8).
    pub(in crate::values) fn resolve_deferred_value(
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

    /// A type annotation or an explicitly typed constructor in a body.
    pub(in crate::values) fn written_type_at(
        &mut self,
        owner: OwnerId,
        used: Use,
    ) -> Option<Cow<'a, Type>> {
        let written = self.env.written_of(owner, used)?;
        self.check_written_type(owner, used);
        if self.env.instance().is_empty() && !self.modes.lexical_default_dependencies() {
            self.check_written_size_expressions_at(owner, used);
        }
        if !crate::constant::type_has_deferred_query(written) {
            return Some(Cow::Borrowed(written));
        }
        let at = self.env.program.written_of(owner, used)?.at;
        let resolved = self.resolve_deferred_in_type(at, written);
        let in_pass = !self.flow.field_passes().is_empty();
        // CTRL-16, TYPE-10: the structs a pass applies are held here to the
        // sizes they give, and followed as those of any written type are.
        if in_pass {
            let program = self.env.program;
            let written = crate::types::WrittenType {
                at,
                ty: resolved.clone(),
            };
            for report in crate::values::sizes::applied_faults(program, &written) {
                self.results.diagnostics.emit(report);
            }
            self.follow_branch_type(at, &resolved);
        }
        // CTRL-16: what names a range whose passes are an instance's stays
        // open for it.
        let pending: Vec<_> = self.pending_pass_names().collect();
        if !resolved.any_part(&|_| false, &|constant| {
            constant.value.names_one_of(&pending)
        }) {
            self.results.record_written(
                self.env.tree().annotation_key(owner, used),
                &resolved,
                in_pass,
            );
        }
        Some(Cow::Owned(resolved))
    }
}
