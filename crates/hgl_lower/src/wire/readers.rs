//! Resolve node input variants for the graph before targets print them
//! (ERR-12, ERR-15). Include reached instances and anonymous bodies.

use super::reads::reader_chain;
use super::{Read, ReadKind, Reading, reader_inner, reader_operand};
use crate::calls::runtime_arguments;
use crate::instances::Instances;
use hgl_analyser::hir::{Callee, Expr, ExprKind, NodeMut, Stmt, Value, walk_statement_nodes_mut};
use hgl_analyser::{Constant, ConstantValue, Detail, Phase, Program, Type};
use hgl_diagnostics::Location;
use std::cell::RefCell;
use std::collections::BTreeMap;

use crate::numbered::Numbered;
use crate::work::Work;

type InstanceKey = (usize, usize, Option<String>);

/// GEN-2, ERR-12: two specializations can read the same types at the same
/// span from different operands. Keep the operand forms until numbering ends.
#[derive(PartialEq)]
pub(super) struct Variant {
    forms: Vec<Form>,
    /// The physical input reads in argument order.
    pub(super) reads: Vec<Reading>,
}

/// The full operand shape, with float literals compared as constants.
#[derive(PartialEq)]
struct Form {
    at: Location,
    shape: Stmt,
    floats: Vec<Constant>,
}

impl Variant {
    /// Where each operand is written. Two that differ there are not equal.
    fn places(&self) -> Vec<Location> {
        self.forms.iter().map(|form| form.at).collect()
    }
}

impl Form {
    fn of(value: &Expr) -> Self {
        let mut shape = Stmt::Expr(value.clone());
        let mut floats = Vec::new();
        // The mutable HIR walk starts at a slice of statements.
        take_floats(std::slice::from_mut(&mut shape), &mut floats);
        let at = value.at;
        Self { at, shape, floats }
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
            ExprKind::StaticCallable(callee) => std::sync::Arc::make_mut(callee),
            _ => return,
        };
        // The HIR walk follows call arguments, with anonymous bodies separate.
        if let Callee::Anonymous(function) = callee {
            take_floats(&mut function.body.statements, floats);
        }
    });
}

/// ERR-12, ERR-15, END-4: collect variants at the calls being wired.
/// CTRL-5 gives each loop pass fresh locals. A lookup by the original
/// operand would miss them and put a separate reader between the node
/// and the input whose loss it must observe.
#[derive(Default)]
pub struct Collector {
    // Wiring sites share the collector. Borrow it only while numbering a
    // call, so its arguments and anonymous graph can register calls too.
    variants: RefCell<BTreeMap<InstanceKey, Numbered<Vec<Location>, Variant>>>,
}

impl Collector {
    /// Assign the same number to repeated uses of the same typed operand.
    pub(super) fn register(&self, key: InstanceKey, wanted: Variant) -> usize {
        let mut table = self.variants.borrow_mut();
        let variants = table.entry(key).or_default();
        variants.number(wanted.places(), wanted, Work::VariantCompared)
    }

    /// Whether no node wired with it has such an input.
    pub(super) fn is_empty(&self) -> bool {
        self.variants.borrow().is_empty()
    }

    /// After wiring, only the numbered reads are needed for node planning.
    pub fn finish(self) -> Readers {
        let variants = self
            .variants
            .into_inner()
            .into_iter()
            .map(|(key, numbered)| {
                let variants = numbered.into_values().into_iter();
                let reads = variants.map(|variant| variant.reads).collect();
                (key, reads)
            })
            .collect();
        Readers { variants }
    }
}

/// Physical input variants used by calls in the program, including
/// those in resolved generic bodies (GEN-2).
#[derive(Default)]
pub struct Readers {
    variants: BTreeMap<InstanceKey, Vec<Vec<Reading>>>,
}

impl Readers {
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
            .map(Vec::as_slice)
    }
}

/// The resolved node and the reads of its concrete inputs (FN-8,
/// ERR-12, ERR-15). A `ref` parameter designates the projected endpoint.
pub(super) fn node_reads(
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
    // GEN-39c, GEN-40: the phase of a mesh or a dispatch is that of its default
    // block. The implementation that answers takes the value already read.
    if unit.phases.get(declaration).copied().flatten() != Some(Phase::Node)
        || unit.is_source(declaration)
        || unit.declarations[declaration].kind.chooses_per_program()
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
    let (forms, reads): (Vec<_>, Vec<_>) = runtime_arguments(arguments)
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
            let reads = reader_chain(&argument.value);
            if is_shared_nullable(&reads) {
                return None;
            }
            Some((Form::of(&argument.value), Reading { parameter, reads }))
        })
        .unzip();
    if reads.is_empty() {
        return None;
    }
    let suffix = instance.map(|instance| instance.suffix.clone());
    Some(((module, declaration, suffix), Variant { forms, reads }))
}

/// FN-3, ERR-15: a held result taken as its nullable. The read cannot fail,
/// so it needs no place at the consumer. A step of its own gives the
/// connection that a call taken as its nullable gives, and the consumers of
/// either are then equal calls.
fn is_shared_nullable(reads: &[Read]) -> bool {
    matches!(reads, [read] if read.kind == ReadKind::OrNull)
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
