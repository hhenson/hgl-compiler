//! TYPE-18 identities that checked declarations and their concrete instances
//! require in struct fields and inherited types, read from the program's table.
//! `layout_applications` fills the table from the instance set of a lowering,
//! before emission; targets only look up the resulting identities. The shared
//! type-root and struct-application walks also serve TYPE-1 key warnings.

use crate::declared::MemberTypes;
use crate::substitution::Specialization;
use easy_ext::ext;
use hgl_diagnostics::Location;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use crate::Signature;
use crate::hir::{Body, Callee, DefaultExpr, Expr, ExprKind, Value, walk_statements};

use crate::declared::{names_one_of, splits_pack, substitute_within};
use crate::program_tables::QueryKey;
use crate::{Argument, ConstantValue, Detail, GenericKind, NamedKind, Program, StructType, Type};

/// The fields of the struct `ty`, each its member and its type with
/// `ty`'s generic arguments given (TYPE-4: a `Box<i64>`'s `value: T`
/// is an `i64`), a parent's first. `None` where `ty` is no struct of
/// the program.
pub fn fields_of<'p>(program: &'p Program, ty: &Type) -> Option<Vec<(&'p crate::Member, Type)>> {
    let Type::Named {
        module,
        declaration,
        kind: crate::NamedKind::Struct,
        ..
    } = ty
    else {
        return None;
    };
    let Some(Detail::Struct(read)) = program.modules[*module].details.get(*declaration) else {
        return None;
    };
    Some(read.members.iter().zip(program.field_types(ty)?).collect())
}

/// The key of the query at `at` under `arguments`; `None` where an argument has
/// no identity yet.
pub(crate) fn query_key(at: Location, arguments: &[(Location, Argument)]) -> Option<QueryKey> {
    let keys = arguments
        .iter()
        .map(|(parameter, argument)| {
            let key = match argument {
                Argument::Type(ty) => format!("T:{}", ty.identity()?),
                Argument::Constant(c) => format!("V:{}", c.value.key()?),
                Argument::NoResult => "no-result".to_owned(),
            };
            Some((*parameter, key))
        })
        .collect::<Option<Vec<_>>>()?;
    Some((at, keys))
}

/// Each struct application that `ty` names, itself included, at any depth of
/// its written parts, in their order. Not those of a struct's fields.
pub(crate) fn struct_applications(ty: &Type) -> Vec<Type> {
    // `any_part` takes a shared closure: the `RefCell` lets it collect.
    let found = RefCell::new(Vec::new());
    ty.any_part(
        &|part| {
            if matches!(
                part,
                Type::Named {
                    kind: NamedKind::Struct,
                    ..
                }
            ) {
                found.borrow_mut().push(part.clone());
            }
            false
        },
        &|_| false,
    );
    found.into_inner()
}

/// The fields of the struct `ty`, each its member and its type with
/// `ty`'s generic arguments given (TYPE-4: a `Box<i64>`'s `value: T`
/// is an `i64`), a parent's first. `None` where `ty` is no struct of
/// the program.
pub fn fields_of<'p>(program: &'p Program, ty: &Type) -> Option<Vec<(&'p crate::Member, Type)>> {
    let Type::Named {
        module,
        declaration,
        kind: crate::NamedKind::Struct,
        ..
    } = ty
    else {
        return None;
    };
    let Some(Detail::Struct(read)) = program.modules[*module].details.get(*declaration) else {
        return None;
    };
    Some(read.members.iter().zip(program.field_types(ty)?).collect())
}

/// A struct's layout for later stages.
#[ext(LayoutChecks)]
impl Program {
    /// The type of each field the struct `ty` has, in the struct's
    /// order, with the generic arguments `ty` gives in place of the
    /// struct's parameters. TYPE-4: "So has a struct's own field, with
    /// the arguments the struct is given: the `value: T` of a
    /// `Box<i64?>` is optional." `None` where `ty` is no struct. A field
    /// whose type still names a parameter of the struct, one that is
    /// given no argument, is not known, [`Type::Unknown`].
    pub fn field_types(&self, ty: &Type) -> Option<Vec<Type>> {
        let Type::Named {
            module,
            declaration,
            widths,
            arguments,
            kind: NamedKind::Struct,
            ..
        } = ty
        else {
            return None;
        };
        let Some(Detail::Struct(read)) = self.modules.get(*module)?.details.get(*declaration)
        else {
            return None;
        };
        let map: Vec<(Location, &Argument)> = read.single_arguments(arguments);
        if read
            .generics
            .iter()
            .any(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
        {
            return Some(
                self.specialized_members(read, arguments, widths.as_deref())
                    .unwrap_or_else(|| vec![Type::Unknown; read.members.len()]),
            );
        }
        let own: Vec<Location> = read.generics.iter().map(|generic| generic.at).collect();
        Some(
            read.members
                .iter()
                .map(|member| {
                    let ty = self.checked_layout_type(&member.ty, &map);
                    if names_one_of(&ty, &own) {
                        Type::Unknown
                    } else {
                        ty
                    }
                })
                .collect(),
        )
    }

    /// Apply generic arguments to a layout type using only identities already
    /// checked for this application (GEN-2, TYPE-18).
    pub fn checked_layout_type(&self, ty: &Type, arguments: &[(Location, &Argument)]) -> Type {
        self.resolve_query_types(substitute_within(ty, arguments), &|at, args| {
            self.checked_layout_identity(at, args)
        })
    }

    /// `ty`, written in the struct `read` as a member's type or a parent,
    /// with the struct's generic `arguments` in place, a type pack's among
    /// them (GEN-10), as [`Program::checked_layout_type`] has a type's.
    /// `None` where the arguments cannot be put in place.
    pub fn checked_struct_type(
        &self,
        read: &StructType,
        arguments: &[Argument],
        ty: &Type,
    ) -> Option<Type> {
        self.checked_struct_type_in(read, arguments, None, ty)
    }

    /// TYPE-3, GEN-10d: project through the split of the applied struct.
    pub fn checked_struct_type_in(
        &self,
        read: &StructType,
        arguments: &[Argument],
        widths: Option<&[usize]>,
        ty: &Type,
    ) -> Option<Type> {
        let placed = self.placed_in(read, arguments, widths, ty)?;
        Some(self.resolve_query_types(placed, &|at, args| self.checked_layout_identity(at, args)))
    }

    /// True where a type pack passed on among `arguments` can give an
    /// argument to a parameter of `read` that is no pack, so that which
    /// argument that parameter takes is not known (GEN-10).
    pub fn splits_pack(&self, read: &StructType, arguments: &[Argument]) -> bool {
        splits_pack(read, arguments, &|at| self.is_type_pack(at))
    }

    /// The checked Type or boxed value tag in a struct layout. Open applications
    /// retain the query and its bindings for generic target templates.
    pub fn checked_layout_query(
        &self,
        value: &ConstantValue,
        arguments: &[(Location, &Argument)],
    ) -> ConstantValue {
        self.project_constant(value, arguments, &|descriptor| {
            self.project_query(descriptor, arguments, &|at, args| {
                self.checked_layout_identity(at, args)
            })
        })
    }
}

/// The identity of a layout.
#[ext(LayoutIdentity)]
impl Program {
    fn checked_layout_identity(
        &self,
        at: Location,
        arguments: &[(Location, Argument)],
    ) -> Option<Type> {
        let values = self.layout_queries.0.get()?;
        let key = query_key(at, arguments)?;
        values.read().unwrap().get(&key).cloned()
    }
}

/// Enumerates the written and typed roots shared by declaration and layout checks.
pub(crate) fn program_types(program: &Program, visit: &mut dyn FnMut(&Type)) {
    for module in &program.modules {
        for written in module.annotations() {
            visit(&written.ty);
        }
        for detail in &module.details {
            match detail {
                Detail::Struct(read) => {
                    for ty in field_and_parent_types(read) {
                        visit(ty);
                    }
                }
                Detail::Callable(signature) => signature_types(signature, visit),
                Detail::Constant(ty) => visit(ty),
                _ => {}
            }
        }
        for body in module
            .bodies
            .iter()
            .flatten()
            .chain(module.statement_bodies())
        {
            body_types(body, visit);
        }
        for default in module
            .constants
            .iter()
            .flatten()
            .chain(module.defaults.iter().flatten().flatten())
        {
            default_types(default, visit);
        }
        if let Some(run) = &module.run_body {
            for local in &run.locals {
                visit(&local.ty);
            }
            run.call.walk(&mut |expr| expression_types(expr, visit));
        }
    }
}

/// Visits the types of a default and the expressions that produce it.
pub(crate) fn default_types(default: &DefaultExpr, visit: &mut dyn FnMut(&Type)) {
    for local in &default.locals {
        visit(&local.ty);
    }
    default
        .value
        .walk(&mut |expr| expression_types(expr, visit));
}

/// Visits parameter and result types.
pub(crate) fn signature_types(signature: &Signature, visit: &mut dyn FnMut(&Type)) {
    for ty in signature
        .parameters
        .iter()
        .map(|p| &p.ty)
        .chain(&signature.result)
    {
        visit(ty);
    }
}

/// Visits local and expression types in a typed body.
pub(crate) fn body_types(body: &Body, visit: &mut dyn FnMut(&Type)) {
    for local in &body.locals {
        visit(&local.ty);
    }
    walk_statements(&body.statements, &mut |expr| expression_types(expr, visit));
}

fn expression_types(expr: &Expr, visit: &mut dyn FnMut(&Type)) {
    visit(&expr.ty);
    let callee = match &expr.kind {
        ExprKind::Call { callee, .. } => callee,
        ExprKind::StaticCallable(callee) => callee.as_ref(),
        ExprKind::Literal(Value::Type(ty)) => return visit(ty),
        _ => return,
    };
    // A callable owns its anonymous body outside the ordinary expression
    // walk. Its layout can first become concrete in the enclosing instance.
    if let Callee::Anonymous(function) = callee {
        for ty in function.template.types() {
            visit(ty);
        }
        body_types(&function.body, visit);
    }
    for argument in callee.generics() {
        match argument {
            Argument::Type(ty) => visit(ty),
            Argument::Constant(c) => {
                if let ConstantValue::Type(ty) = &c.value {
                    visit(ty);
                }
            }
            Argument::NoResult => {}
        }
    }
    for pack in callee.type_packs() {
        for ty in &pack.types {
            visit(ty);
        }
    }
}

/// Remembers each struct application expanded by a type-root walk.
#[derive(Default)]
pub(crate) struct AppliedStructs {
    concrete: HashSet<String>,
    open: HashMap<(usize, usize), Vec<Type>>,
}

/// The field and parent types of a struct with the arguments of one
/// application in place, without those that cannot be projected. The widths
/// are how many arguments each parameter takes, where inferred (GEN-10d).
type ProjectTypes<'a> = dyn FnMut(&StructType, &[Argument], Option<&[usize]>) -> Vec<Type> + 'a;

/// The types that a struct writes for its fields and its parents.
pub(crate) fn field_and_parent_types(read: &StructType) -> impl Iterator<Item = &Type> {
    let fields = read.members.iter().map(|member| &member.ty);
    fields.chain(&read.parents)
}

impl AppliedStructs {
    fn first_application(&mut self, id: (usize, usize), ty: &Type) -> bool {
        if let Some(key) = ty.identity() {
            return self.concrete.insert(key);
        }
        let reached = self.open.entry(id).or_default();
        if reached.contains(ty) {
            return false;
        }
        reached.push(ty.clone());
        true
    }

    /// Visits reached struct applications and projects fields and parents for the next step.
    pub(crate) fn visit(
        &mut self,
        program: &Program,
        root: &Type,
        application_found: &mut dyn FnMut(&Type),
        project: &mut ProjectTypes<'_>,
    ) {
        let mut pending = vec![(root.clone(), Vec::new())];
        while let Some((ty, ancestors)) = pending.pop() {
            for application in struct_applications(&ty) {
                let Type::Named {
                    module,
                    declaration,
                    ref widths,
                    ref arguments,
                    ..
                } = application
                else {
                    unreachable!()
                };
                let id = (module, declaration);
                let recursive = ancestors.contains(&id);
                if !recursive && !self.first_application(id, &application) {
                    continue;
                }
                application_found(&application);
                let Detail::Struct(read) = &program.modules[module].details[declaration] else {
                    continue;
                };
                let mut path = ancestors.clone();
                path.push(id);
                // A recursive layout may name itself with growing arguments.
                // Resolve its immediate fields but bound further expansion.
                let projected = project(read, arguments, widths.as_deref());
                if !recursive {
                    pending.extend(projected.into_iter().map(|ty| (ty, path.clone())));
                }
            }
        }
    }
}
