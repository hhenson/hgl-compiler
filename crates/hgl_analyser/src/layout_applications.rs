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

use crate::declared::substitute_within;
use crate::hir::{Body, DefaultExpr};
use crate::layout_queries::{
    AppliedStructs, body_types, default_types, field_and_parent_types, program_types, query_key,
    signature_types,
};
use crate::{Program, Signature, Type};

/// The queries of each struct layout, answered before lowering.
#[ext(LayoutPreparation)]
impl Program {
    /// Prepare checked layouts for declarations before lowering follows calls
    /// in them, including calls made by omitted inherited field defaults.
    pub(crate) fn prepare_layout_queries(&self) -> LayoutApplications<'_> {
        let mut layout = LayoutApplications {
            program: self,
            reached: AppliedStructs::default(),
        };
        if !self.has_dependent_type_queries {
            return layout;
        }
        program_types(self, &mut |ty| layout.ty(ty));
        layout
    }
}

/// The struct applications already checked in this lowering, shared across
/// declarations and each subsequently selected callable instance.
pub struct LayoutApplications<'p> {
    program: &'p Program,
    reached: AppliedStructs,
}

impl LayoutApplications<'_> {
    /// An omitted field or configuration value can introduce new concrete
    /// layouts when its default is specialized for this call.
    pub fn default_expr(&mut self, default: &DefaultExpr) {
        if self.program.has_dependent_type_queries {
            default_types(default, &mut |ty| self.ty(ty));
        }
    }

    /// Check the field and parent types selected by one instantiated body.
    pub fn instance(&mut self, signature: &Signature, body: &Body) {
        if self.program.has_dependent_type_queries {
            signature_types(signature, &mut |ty| self.ty(ty));
            body_types(body, &mut |ty| self.ty(ty));
        }
    }

    fn ty(&mut self, root: &Type) {
        let program = self.program;
        let answer = |at, args: &[_]| {
            let key = query_key(at, args)?;
            let table = program.layout_queries.table();
            if let Some(known) = table.read().unwrap().get(&key) {
                return Some(known.clone());
            }
            let result = program.instance_query_type(at, args)?;
            table.write().unwrap().insert(key, result.clone());
            Some(result)
        };
        self.reached.visit(
            program,
            root,
            &mut |_| {},
            &mut |read, arguments, widths| {
                let map = read.single_arguments_in(arguments, widths);
                field_and_parent_types(read)
                    .map(|ty| program.resolve_query_types(substitute_within(ty, &map), &answer))
                    .collect()
            },
        );
    }
}
