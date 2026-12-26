//! Resolve node input variants for the graph before targets print them
//! (ERR-12, ERR-15). Include reached instances and anonymous bodies.

use super::reads::reader_chain;
use super::{Reading, reader_inner, reader_operand};
use crate::calls::runtime_arguments;
use crate::instances::Instances;
use hgl_analyser::hir::{
    Body, Callee, Expr, ExprKind, NodeMut, Stmt, Value, walk_statement_nodes_mut, walk_statements,
};
use hgl_analyser::{Constant, ConstantValue, Detail, Phase, Program, Type};
use std::collections::BTreeMap;

type InstanceKey = (usize, usize, Option<String>);

// GEN-2, ERR-12: two specializations can read the same types at the same
// span from different operands. Keep the original forms for identity in
// lowering. The printer receives only the selected reads.
#[derive(PartialEq)]
struct Variant {
    forms: Vec<Form>,
    reads: Vec<Reading>,
}

/// The full operand shape, with float literals compared as constants.
#[derive(PartialEq)]
struct Form {
    shape: Stmt,
    floats: Vec<Constant>,
}

impl Form {
    fn of(value: &Expr) -> Self {
        let mut shape = Stmt::Expr(value.clone());
        let mut floats = Vec::new();
        // The mutable HIR walk starts at a slice of statements.
        take_floats(std::slice::from_mut(&mut shape), &mut floats);
        Self { shape, floats }
    }
}

/// Move float literals from a copy of the HIR into its constant identity
/// in traversal order, leaving their positions in the shape (GEN-13, UNIT-13).
pub(crate) fn take_floats(statements: &mut [Stmt], floats: &mut Vec<Constant>) {
    walk_statement_nodes_mut(statements, &mut |node| {
        let NodeMut::Expression(expression) = node else {
            return;
        };
        let callee = match &mut expression.kind {
            ExprKind::Literal(Value::Float(value)) => {
                // GEN-13, UNIT-13: Constant equality matches NaNs and
                // distinguishes the two signed zeros. The shape retains
                // each literal's position while the value is compared here.
                floats.push(Constant {
                    text: String::new(),
                    value: ConstantValue::Float(*value),
                });
                *value = 0.0;
                return;
            }
            ExprKind::Call { callee, .. } => callee,
            ExprKind::StaticCallable(callee) => callee.as_mut(),
            _ => return,
        };
        // The HIR walk follows call arguments, with anonymous bodies separate.
        if let Callee::Anonymous(function) = callee {
            take_floats(&mut function.body.statements, floats);
        }
    });
}

/// Physical input variants used by calls in the program, including
/// those in resolved generic bodies (GEN-2).
#[derive(Default)]
pub struct Readers {
    variants: BTreeMap<InstanceKey, Vec<Variant>>,
}

impl Readers {
    /// Collect the input variants a node needs across all modules.
    pub fn of(program: &Program, instances: &Instances) -> Self {
        let mut readers = Self::default();
        let mut collect = |body: &Body| readers.collect(program, instances, body);
        for (module, unit) in program.modules.iter().enumerate() {
            for (declaration, body) in unit.bodies.iter().enumerate() {
                if let Some(body) = body
                    && !instances.instanced(program, module, declaration)
                {
                    collect(body);
                }
                for instance in instances.declared(module, declaration) {
                    collect(&instance.body);
                }
            }
            for body in unit.test_bodies.iter().flatten() {
                collect(body);
            }
        }
        readers
    }

    /// Walk the body and any anonymous function it invokes.
    fn collect(&mut self, program: &Program, instances: &Instances, body: &Body) {
        walk_statements(&body.statements, &mut |value| {
            if let ExprKind::Call {
                callee: Callee::Anonymous(function),
                ..
            } = &value.kind
            {
                self.collect(program, instances, &function.body);
            }
            let Some((key, variant)) = node_reads(program, instances, value) else {
                return;
            };
            if variant.reads.is_empty() {
                return;
            }
            let variants = self.variants.entry(key).or_default();
            if !variants.contains(&variant) {
                variants.push(variant);
            }
        });
    }

    /// The wiring variants this declaration or instance writes.
    pub fn declared(
        &self,
        module: usize,
        declaration: usize,
        instance: Option<&str>,
    ) -> impl Iterator<Item = &[Reading]> {
        self.variants
            .get(&(module, declaration, instance.map(str::to_string)))
            .into_iter()
            .flatten()
            .map(|variant| variant.reads.as_slice())
    }

    /// The wiring variant and its physical reads for this HIR call.
    pub(super) fn at_call(
        &self,
        program: &Program,
        instances: &Instances,
        value: &Expr,
    ) -> Option<(usize, &[Reading])> {
        let (key, wanted) = node_reads(program, instances, value)?;
        let variants = self.variants.get(&key)?;
        let number = variants.iter().position(|variant| *variant == wanted)?;
        Some((number, &variants[number].reads))
    }
}

/// The resolved node and the reads of its concrete inputs (FN-8,
/// ERR-12, ERR-15). A `ref` parameter designates the projected endpoint.
fn node_reads(
    program: &Program,
    instances: &Instances,
    value: &Expr,
) -> Option<(InstanceKey, Variant)> {
    let ExprKind::Call {
        callee, arguments, ..
    } = &value.kind
    else {
        return None;
    };
    let (module, declaration) = callee.declaration()?;
    let unit = &program.modules[module];
    if unit.phases.get(declaration).copied().flatten() != Some(Phase::Node)
        || unit.is_source(declaration)
    {
        return None;
    }
    let Detail::Callable(signature) = unit.details.get(declaration)? else {
        return None;
    };
    // FN-16: a designation must point at the projected endpoint itself.
    if signature.reference {
        return None;
    }
    let instance = if instances.instanced_call(program, callee) {
        Some(instances.find_call(program, callee, arguments)?)
    } else {
        None
    };
    let signature = instance.map_or(signature, |instance| &instance.signature);
    let (forms, reads) = runtime_arguments(arguments)
        .filter_map(|(_, argument)| {
            let parameter = instance.map_or_else(
                || argument.parameter.filter(|_| argument.pack.is_none()),
                |instance| instance.parameter(argument),
            )?;
            let declared = signature.parameters.get(parameter)?;
            if declared.constant
                || declared.reference
                || !direct_read(&argument.value.ty)
                || reader_inner(&argument.value).is_none()
                || !reader_operand(&argument.value).is_connection()
            {
                return None;
            }
            let reading = Reading {
                parameter,
                reads: reader_chain(&argument.value),
            };
            Some((Form::of(&argument.value), reading))
        })
        .unzip();
    let suffix = instance.map(|instance| instance.suffix.clone());
    Some(((module, declaration, suffix), Variant { forms, reads }))
}

/// Whole publications and their deltas can be read directly for
/// scalar endpoints. A composite needs an endpoint of its own to
/// track projected children and their deltas (TYPE-9, TYPE-16).
fn direct_read(ty: &Type) -> bool {
    match ty {
        Type::Nullable(inner) => Type::delta((**inner).clone()) == **inner,
        _ => Type::delta(ty.clone()) == *ty,
    }
}
