//! The walk that finds each struct application a lowering reaches and answers
//! the `type(e)` queries in its fields and parents (TYPE-18), so that targets
//! only look up the resulting identities (`layout_queries`).
//!
//! An output pass: only `monomorphise` starts it. An answer can need typing,
//! so the walk sits above the typing layers, and the table and its readers
//! below them.

use crate::substitution::Specialization;
use crate::values::InstanceQueries;
use easy_ext::ext;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use crate::declared::substitute_within;
use crate::hir::{Body, Callee, DefaultExpr, Expr, ExprKind, Value, walk_statements};
use crate::layout_queries::query_key;
use crate::{Argument, ConstantValue, Detail, NamedKind, Program, Signature, Type};

/// The queries of each struct layout, answered before lowering.
#[ext(LayoutPreparation)]
impl Program {
    /// Prepare checked layouts for declarations before lowering follows calls
    /// in them, including calls made by omitted inherited field defaults.
    pub(crate) fn prepare_layout_queries(&self) -> LayoutApplications<'_> {
        let mut layout = LayoutApplications {
            program: self,
            concrete: HashSet::new(),
            open: HashMap::new(),
        };
        if !self.has_dependent_type_queries {
            return layout;
        }
        for module in &self.modules {
            for written in module.annotations() {
                layout.ty(&written.ty);
            }
            for detail in &module.details {
                match detail {
                    Detail::Struct(read) => {
                        for ty in read
                            .parents
                            .iter()
                            .chain(read.members.iter().map(|member| &member.ty))
                        {
                            layout.ty(ty);
                        }
                    }
                    Detail::Callable(signature) => layout.signature(signature),
                    Detail::Constant(ty) => layout.ty(ty),
                    _ => {}
                }
            }
            for body in module
                .bodies
                .iter()
                .flatten()
                .chain(module.statement_bodies())
            {
                layout.body(body);
            }
            for default in module
                .constants
                .iter()
                .flatten()
                .chain(module.defaults.iter().flatten().flatten())
            {
                layout.default_expr(default);
            }
            if let Some(run) = &module.run_body {
                for local in &run.locals {
                    layout.ty(&local.ty);
                }
                run.call.walk(&mut |expr| layout.expr(expr));
            }
        }
        layout
    }
}

/// The struct applications already checked in this lowering, shared across
/// declarations and each subsequently selected callable instance.
pub struct LayoutApplications<'p> {
    program: &'p Program,
    concrete: HashSet<String>,
    open: HashMap<(usize, usize), Vec<Vec<Argument>>>,
}

impl LayoutApplications<'_> {
    /// An omitted field or configuration value can introduce new concrete
    /// layouts when its default is specialized for this call.
    pub fn default_expr(&mut self, default: &DefaultExpr) {
        if self.program.has_dependent_type_queries {
            for local in &default.locals {
                self.ty(&local.ty);
            }
            default.value.walk(&mut |expr| self.expr(expr));
        }
    }

    /// Check the field and parent types selected by one instantiated body.
    pub fn instance(&mut self, signature: &Signature, body: &Body) {
        if self.program.has_dependent_type_queries {
            self.signature(signature);
            self.body(body);
        }
    }

    fn signature(&mut self, signature: &Signature) {
        for ty in signature
            .parameters
            .iter()
            .map(|p| &p.ty)
            .chain(&signature.result)
        {
            self.ty(ty);
        }
    }

    fn body(&mut self, body: &Body) {
        for local in &body.locals {
            self.ty(&local.ty);
        }
        walk_statements(&body.statements, &mut |expr| self.expr(expr));
    }

    fn expr(&mut self, expr: &Expr) {
        self.ty(&expr.ty);
        let callee = match &expr.kind {
            ExprKind::Call { callee, .. } => callee,
            ExprKind::StaticCallable(callee) => callee.as_ref(),
            ExprKind::Literal(Value::Type(ty)) => return self.ty(ty),
            _ => return,
        };
        // A callable owns its anonymous body outside the ordinary expression
        // walk. Its layout can first become concrete in the enclosing instance.
        if let Callee::Anonymous(function) = callee {
            for ty in function.template.types() {
                self.ty(ty);
            }
            self.body(&function.body);
        }
        for argument in callee.generics() {
            match argument {
                Argument::Type(ty) => self.ty(ty),
                Argument::Constant(c) => {
                    if let ConstantValue::Type(ty) = &c.value {
                        self.ty(ty);
                    }
                }
                Argument::NoResult => {}
            }
        }
        for pack in callee.type_packs() {
            for ty in &pack.types {
                self.ty(ty);
            }
        }
    }

    fn first_application(&mut self, id: (usize, usize), ty: &Type, arguments: &[Argument]) -> bool {
        if let Some(key) = ty.identity() {
            return self.concrete.insert(key);
        }
        let reached = self.open.entry(id).or_default();
        if reached.iter().any(|known| known == arguments) {
            return false;
        }
        reached.push(arguments.to_vec());
        true
    }

    fn ty(&mut self, root: &Type) {
        let mut pending = vec![(root.clone(), Vec::new())];
        while let Some((ty, ancestors)) = pending.pop() {
            let applications = RefCell::new(Vec::new());
            ty.any_part(
                &|part| {
                    if matches!(
                        part,
                        Type::Named {
                            kind: NamedKind::Struct,
                            ..
                        }
                    ) {
                        applications.borrow_mut().push(part.clone());
                    }
                    false
                },
                &|_| false,
            );
            for application in applications.into_inner() {
                let Type::Named {
                    module,
                    declaration,
                    ref arguments,
                    ..
                } = application
                else {
                    unreachable!()
                };
                let id = (module, declaration);
                let recursive = ancestors.contains(&id);
                if !recursive && !self.first_application(id, &application, arguments) {
                    continue;
                }
                let Detail::Struct(read) = &self.program.modules[module].details[declaration]
                else {
                    continue;
                };
                let mut path = ancestors.clone();
                path.push(id);
                let map = read.single_arguments(arguments);
                for field in read
                    .members
                    .iter()
                    .map(|member| &member.ty)
                    .chain(&read.parents)
                {
                    let applied = substitute_within(field, &map);
                    let applied = self.program.resolve_query_types(applied, &|at, args| {
                        let key = query_key(at, args)?;
                        let table = self.program.layout_queries.table();
                        if let Some(known) = table.read().unwrap().get(&key) {
                            return Some(known.clone());
                        }
                        let result = self.program.instance_query_type(at, args)?;
                        table.write().unwrap().insert(key, result.clone());
                        Some(result)
                    });
                    // A recursive layout may name itself with growing arguments.
                    // Resolve its immediate fields but bound further expansion.
                    if !recursive {
                        pending.push((applied, path.clone()));
                    }
                }
            }
        }
    }
}
