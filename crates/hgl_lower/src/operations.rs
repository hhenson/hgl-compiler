//! The checked list of core's operations (NATIVE-1, NATIVE-7): each native
//! function of core by its identity, and what a call of it can do that the
//! order of evaluation shows (EXPR-2).
//!
//! ```text
//! core's `native` declarations --[Operations::of]--> OperationId --> each target's name for it
//! ```
//!
//! A call of one names its entry ([`crate::code::Target::Operation`]). A target
//! says from the list which operations its runtime has, so what it lacks is
//! reported by name and not found by reading the runtime's sources. A test
//! compares the list with the pinned core, and each target tests its own
//! runtime against it. The list names nothing of a target.

mod list;

use hgl_analyser::{DeclarationKind, Detail, Parameter, Program, Role, Signature};
use std::collections::HashMap;

pub use list::OPERATIONS;

/// One native function of core. Its identity is its name, what it is and its
/// declared types: core overloads a name by what it takes and, for `convert`,
/// by what it gives (OPS-4). Those of `map` that differ only in what they
/// require stand in core's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Operation {
    /// The name core declares.
    pub name: &'static str,
    /// How a program reaches it.
    pub form: Form,
    /// The declared parameter types in their canonical spelling, the ordinary
    /// ones first and then those of the configuration braces (FN-18).
    pub parameters: &'static [&'static str],
    /// The declared result type, which can itself be a `result`.
    pub result: Option<&'static str>,
    /// False only where no policy lets an evaluation end in a failure that
    /// leaves the call (ERR-5). A new row starts as true.
    pub fails: bool,
    /// True while the pinned core does not declare it yet.
    pub ahead: bool,
}

/// How a program reaches an operation (GEN-4, NATIVE-5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// A value function called by its own name.
    Function,
    /// A value candidate of an operator.
    Candidate,
    /// A temporal candidate, which a graph wires (NATIVE-1).
    Wired,
}

impl Operation {
    /// A row with every fact at its most careful.
    const fn new(
        form: Form,
        name: &'static str,
        parameters: &'static [&'static str],
        result: Option<&'static str>,
    ) -> Self {
        Self {
            name,
            form,
            parameters,
            result,
            fails: true,
            ahead: false,
        }
    }

    /// No evaluation of it fails.
    const fn total(mut self) -> Self {
        self.fails = false;
        self
    }

    /// The pinned core does not declare it yet.
    const fn ahead(mut self) -> Self {
        self.ahead = true;
        self
    }

    /// Whether a call may change something outside its result: a place given
    /// to a `var` parameter (FN-15), the store, a stream, a timer or an input's
    /// activity. A value operation that gives nothing is called for that alone.
    /// A wired one runs the functions it is given, which can do any of these,
    /// whether or not it gives a result (MAP-10).
    pub fn changes(&self) -> bool {
        self.form == Form::Wired || self.result.is_none()
    }

    /// Whether core declares it with these types.
    fn declares(&self, declared: &Declared) -> bool {
        self.name == declared.name
            && self.form == declared.form
            && self.parameters == declared.parameters
            && self.result == declared.result.as_deref()
    }
}

/// The position of an operation in [`OPERATIONS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OperationId(usize);

impl OperationId {
    /// The row it names.
    pub fn get(self) -> &'static Operation {
        &OPERATIONS[self.0]
    }

    /// Every operation, in the order of the list.
    pub fn all() -> impl Iterator<Item = OperationId> {
        (0..OPERATIONS.len()).map(OperationId)
    }
}

/// The operation each native function of a program's core is.
#[derive(Debug, Default)]
pub struct Operations {
    /// By the module and the position of the declaration in it.
    declared: HashMap<(usize, usize), OperationId>,
}

impl Operations {
    /// Finds the row of each native function that `program`'s core declares.
    /// One with no row is left out ([`Declared::of`]): the pinned core has none.
    pub fn of(program: &Program) -> Self {
        let mut operations = Self::default();
        let mut taken = vec![false; OPERATIONS.len()];
        let Some(module) = program.core() else {
            return operations;
        };
        for declaration in 0..program.modules[module].declarations.len() {
            let Some(declared) = Declared::of(program, module, declaration) else {
                continue;
            };
            let row = OPERATIONS
                .iter()
                .enumerate()
                .position(|(index, row)| !taken[index] && row.declares(&declared));
            if let Some(row) = row {
                taken[row] = true;
                let id = OperationId(row);
                operations.declared.insert((module, declaration), id);
            }
        }
        operations
    }

    /// The operation `declaration` of `module` is, where it is one of core's.
    pub fn get(&self, module: usize, declaration: usize) -> Option<OperationId> {
        self.declared.get(&(module, declaration)).copied()
    }
}

/// A native function that core declares, as a row would have it. A target
/// names one with no row by it: another core than the pinned one can declare
/// a native that the list does not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declared {
    /// The name core declares.
    pub name: String,
    /// How a program reaches it.
    pub form: Form,
    /// The parameter types, in the order of [`Operation::parameters`].
    pub parameters: Vec<String>,
    /// The result type.
    pub result: Option<String>,
}

impl Declared {
    /// `declaration` of `module`, where it is a native function of core that
    /// value code calls or a graph wires.
    pub fn of(program: &Program, module: usize, declaration: usize) -> Option<Self> {
        if program.core() != Some(module) {
            return None;
        }
        let unit = &program.modules[module];
        let declared = &unit.declarations[declaration];
        let Detail::Callable(signature) = unit.details.get(declaration)? else {
            return None;
        };
        Some(Self {
            name: declared.name.clone(),
            form: form(declared.kind)?,
            parameters: parameters(signature),
            result: signature.result.as_ref().map(ToString::to_string),
        })
    }
}

/// The form of a native function's declaration. `None` for any other
/// declaration, and for one that no operation is: a temporal native that is
/// no candidate, and an implementation part (NATIVE-2).
fn form(kind: DeclarationKind) -> Option<Form> {
    match kind {
        DeclarationKind::NativeFunction(Role::Value) => Some(Form::Function),
        DeclarationKind::NativeCandidate(Role::Value, _) => Some(Form::Candidate),
        DeclarationKind::NativeCandidate(Role::Temporal, _) => Some(Form::Wired),
        _ => None,
    }
}

/// The parameters of a native candidate in the order a provider takes them:
/// the ordinary ones, then those of the configuration braces (FN-18). Each
/// comes with its slot in the signature, by which a call's values are kept in
/// the written order (EXPR-13).
pub fn provider_order(signature: &Signature) -> impl Iterator<Item = (usize, &Parameter)> {
    let parameters = signature.parameters.iter().enumerate();
    parameters
        .clone()
        .filter(|(_, parameter)| !parameter.configuration)
        .chain(parameters.filter(|(_, parameter)| parameter.configuration))
}

/// The types of a signature's parameters as a row has them.
fn parameters(signature: &Signature) -> Vec<String> {
    provider_order(signature)
        .map(|(_, parameter)| parameter.ty.to_string())
        .collect()
}

#[cfg(test)]
#[path = "operations_tests.rs"]
mod tests;
