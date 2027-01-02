//! A written type that asks for another by `type(e)`, resolved in the body
//! that is being read, an instance's or not (TYPE-18, GEN-7). Part of
//! [`super`].

use super::*;
use crate::constant::{Fault, Refused};
use crate::values::sizes::{GivenSizes, PassSize, pass_fault, written_sizes};
use crate::values::type_queries::{InstanceQueries, QueryPass, outermost_type_queries};

/// Whether a size is still open: a `type(e)`, or a range's name (CTRL-16).
fn deferred_size(size: &Constant) -> bool {
    crate::constant::has_deferred_type_query(&size.value)
}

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

    /// TYPE-18: resolve arguments in order so earlier bindings can give
    /// a later query its expected type.
    fn resolve_deferred_arguments(
        &mut self,
        at: Location,
        (module, declaration): (usize, usize),
        name: &str,
        arguments: &[Argument],
        widths: Option<&[usize]>,
    ) -> Vec<Argument> {
        let read = match self.env.program.modules[module].details.get(declaration) {
            Some(Detail::Struct(read)) => Some(read),
            _ => None,
        };
        // GEN-2d: a struct named bare in a body reads its defaults in their
        // owner's scope, just as a field or a signature does.
        let mut reports = Diagnostics::new();
        let arguments = crate::values::type_queries::applied_defaults(
            self.env.program,
            (read, name),
            arguments,
            Some(&mut reports),
            &mut QueryPass::default(),
        );
        self.results.absorb_diagnostics(reports);
        let mut resolved_args: Vec<Argument> = Vec::with_capacity(arguments.len());
        for argument in arguments.iter() {
            let next = match argument {
                Argument::Type(inner) => {
                    Argument::Type(self.resolve_deferred_in_type_inner(at, inner))
                }
                Argument::NoResult => Argument::NoResult,
                Argument::Constant(constant)
                    if crate::constant::has_deferred_type_query(&constant.value) =>
                {
                    let (generic, map) = read
                        .map(|read| read.query_slot(&resolved_args, arguments.len(), widths))
                        .unwrap_or_default();
                    let (expected, place) = match generic {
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
                    let value = self.resolve_deferred_value(
                        at,
                        &constant.value,
                        expected.as_ref(),
                        place.as_deref(),
                    );
                    Argument::Constant(Constant {
                        text: constant.text.clone(),
                        value,
                    })
                }
                Argument::Constant(_) => argument.clone(),
            };
            resolved_args.push(next);
        }
        resolved_args
    }

    /// TYPE-10, TYPE-11, TYPE-18: a list's size, which is a count, and both
    /// window bounds can contain a deferred query, or a range's name.
    fn resolve_size(
        &mut self,
        at: Location,
        size: &Constant,
        expected: Option<&Type>,
        place: &str,
    ) -> Constant {
        if !deferred_size(size) {
            return size.clone();
        }
        let value = match self.open_size(&size.value, expected, place) {
            PassSize::Constant => {
                self.resolve_deferred_value(at, &size.value, expected, Some(place))
            }
            PassSize::Live => ConstantValue::Unevaluated,
            PassSize::Refused(report) => {
                // ERR-9: `emit` drops the equal fault of another pass.
                self.results.diagnostics.emit(*report);
                ConstantValue::Unknown
            }
        };
        let text = size.text.clone();
        Constant { text, value }
    }

    /// CTRL-16, TYPE-10, TYPE-11: what `size`, which reads a range's name, is
    /// here. It is refused where it is of a wrong kind, where the loop has no
    /// constant passes, and where evaluating it fails in this one. A `type(e)`
    /// is left to its own reader.
    fn open_size(
        &mut self,
        size: &ConstantValue,
        expected: Option<&Type>,
        place: &str,
    ) -> PassSize {
        let ConstantValue::DeferredTypeQuery(at) = *size else {
            return PassSize::Constant;
        };
        // TYPE-10: a test has such sizes too, and is no declaration.
        let Some(node) = self.env.program.deferred_source(at) else {
            return PassSize::Constant;
        };
        let mut queries = Vec::new();
        outermost_type_queries(&node, &mut queries);
        if !queries.is_empty() {
            return PassSize::Constant;
        }
        match self.pass_size(node.view(), expected.is_some()) {
            PassSize::Constant => self
                .no_constant_size(at, &node, expected, place)
                .map_or(PassSize::Constant, |report| {
                    PassSize::Refused(Box::new(report))
                }),
            other => other,
        }
    }

    /// Why the size `node`, written at `at`, is no constant here, or none that
    /// evaluates. `None` where it is one.
    fn no_constant_size(
        &self,
        at: Location,
        node: &SourceUse,
        expected: Option<&Type>,
        place: &str,
    ) -> Option<Diagnostic> {
        let (code, kind, rule) = if expected.is_some() {
            (codes::LIST_SIZE, "count", "TYPE-10")
        } else {
            let kind = "tick count or duration";
            (codes::ROLLING_WINDOW_SIZE_KIND, kind, "TYPE-11")
        };
        let read = self.source_constant(node, expected);
        let (code, message) = match self.not_constant(&read, node.view(), expected)? {
            Refused::NoConstant(_) if matches!(read, Err(Fault::NotConstant)) => {
                let why = "this is known only when the program runs";
                (code, format!("{place} is a compile-time {kind}, and {why}"))
            }
            Refused::NoConstant(_) => return None,
            Refused::Fails => (codes::CONSTANT_FAILURE, format!("evaluating {place} fails")),
        };
        Some(error(Category::Type, code, at, message, rule))
    }

    /// CTRL-16, TYPE-10, TYPE-11: holds `resolved`, a list or a window written
    /// at `at`, to the rules of the sizes that this pass gives it: those of
    /// `sizes`, as they were before it, that are open. Live window sizes are
    /// already held to one kind by [`Self::check_written_size_expressions_at`]
    /// (ERR-9).
    fn check_pass_sizes(&mut self, at: Location, resolved: &Type, sizes: [Option<&Constant>; 2]) {
        if self.flow.field_passes().is_empty() {
            return;
        }
        let given = sizes.map(|size| size.is_some_and(deferred_size));
        let program = self.env.program;
        let operands = (sizes.into_iter().flatten())
            .find_map(|size| match size.value {
                ConstantValue::DeferredTypeQuery(open) => {
                    written_sizes(program, &program.deferred_source(open)?)
                }
                _ => None,
            })
            .unwrap_or_default();
        // TYPE-11: a size that no pass gives has the kind of its type, also
        // where this compiler does not work its value out.
        let kinds = [0usize, 1].map(|slot| {
            let size = operands[slot].filter(|_| !given[slot])?;
            self.constant_size_kind(size)
        });
        let sizes = GivenSizes {
            given,
            kinds,
            places: operands.map(|size| size.map_or(at, |size| size.at())),
        };
        if let Some(report) = pass_fault(resolved, &sizes) {
            self.results.diagnostics.emit(report);
        }
    }

    fn resolve_deferred_in_type_inner(&mut self, at: Location, ty: &Type) -> Type {
        if !crate::constant::type_has_deferred_query(ty) {
            return ty.clone();
        }
        match ty {
            Type::Named {
                widths,
                name,
                module,
                declaration,
                arguments,
                kind,
            } => Type::Named {
                widths: widths.clone(),
                name: name.clone(),
                module: *module,
                declaration: *declaration,
                arguments: self.resolve_deferred_arguments(
                    at,
                    (*module, *declaration),
                    name,
                    arguments,
                    widths.as_deref(),
                ),
                kind: *kind,
            },
            Type::List { element, size } => {
                let integer = Type::Scalar(crate::types::Scalar::I64);
                let element = Box::new(self.resolve_deferred_in_type_inner(at, element));
                let open = [size.as_ref(), None];
                let size = size
                    .as_ref()
                    .map(|size| self.resolve_size(at, size, Some(&integer), "a list's size"));
                let resolved = Type::List { element, size };
                self.check_pass_sizes(at, &resolved, open);
                resolved
            }
            Type::RollingWindow {
                value,
                maximum,
                minimum,
            } => {
                let value = Box::new(self.resolve_deferred_in_type_inner(at, value));
                let open = [Some(maximum), minimum.as_ref()];
                let maximum = self.resolve_size(at, maximum, None, "a window's size");
                // TYPE-11: a minimum equal to the maximum is an omitted one.
                let minimum = minimum
                    .as_ref()
                    .map(|minimum| self.resolve_size(at, minimum, None, "a window's minimum size"))
                    .filter(|minimum| *minimum != maximum);
                let resolved = Type::RollingWindow {
                    value,
                    maximum,
                    minimum,
                };
                self.check_pass_sizes(at, &resolved, open);
                resolved
            }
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

    /// ERR-9, GEN-7j: in a default read with a call's arguments, a written
    /// type in a selected arm whose size is at fault in the current loop pass
    /// is read as unknown so no follow-on `type.mismatch` is told beside the
    /// size fault (#5925). Eligible keys were retained once during
    /// `Projected::forget_faulty_sizes` so pass reads only check membership
    /// and evaluate the pass-dependent size.
    fn pass_size_at_fault(&self, owner: OwnerId, used: Use) -> bool {
        if self.flow.bound().is_empty() && self.flow.field_passes().is_empty() {
            return false;
        }
        let Some(candidates) = self.env.inputs.branch_size_candidates else {
            return false;
        };
        let key = self.env.tree().annotation_key(owner, used);
        if !candidates.contains(&key) {
            return false;
        }
        let program = self.env.program;
        let Some(raw) = program.written_of(owner, used) else {
            return false;
        };
        let given: Vec<_> = self
            .env
            .instance()
            .iter()
            .chain(self.flow.bound())
            .chain(self.flow.field_passes())
            .map(|(at, arg)| (*at, arg))
            .collect();
        crate::values::sizes::branch_size(program, raw, &given, "").is_some()
    }

    /// A type annotation or an explicitly typed constructor in a body.
    pub(in crate::values) fn written_type_at(
        &mut self,
        owner: OwnerId,
        used: Use,
    ) -> Option<Cow<'a, Type>> {
        let written = self.env.written_of(owner, used)?;
        self.check_written_type(owner, used);
        // TYPE-10, TYPE-11: check written size expressions in instances too so
        // a live window size in a branch selected only by an instance is judged
        // there (GEN-7, #5719).
        if !self.modes.lexical_default_dependencies() {
            self.check_written_size_expressions_at(owner, used);
        }
        if !matches!(written, Type::Unknown) && self.pass_size_at_fault(owner, used) {
            return Some(Cow::Owned(Type::Unknown));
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
