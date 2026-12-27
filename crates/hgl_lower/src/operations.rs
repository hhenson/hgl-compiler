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

use hgl_analyser::{DeclarationKind, Detail, Program, Role, Signature};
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

    /// Whether a call changes something outside its result: a place given to
    /// a `var` parameter (FN-15), the store, a stream, a timer or an input's
    /// activity. A value operation that gives nothing is called for that alone.
    pub fn changes(&self) -> bool {
        self.result.is_none() && self.form != Form::Wired
    }

    /// Whether core declares it with these types.
    fn declares(&self, name: &str, form: Form, parameters: &[String], result: &str) -> bool {
        self.name == name
            && self.form == form
            && self.parameters == parameters
            && self.result.unwrap_or_default() == result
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
    /// One with no row is left out, and a target reports a call of it.
    pub fn of(program: &Program) -> Self {
        let mut operations = Self::default();
        let mut taken = vec![false; OPERATIONS.len()];
        for (module, declaration, form, signature) in natives(program) {
            let name = &program.modules[module].declarations[declaration].name;
            let parameters = parameters(signature);
            let result = result(signature);
            let row = OPERATIONS.iter().enumerate().position(|(index, row)| {
                !taken[index] && row.declares(name, form, &parameters, &result)
            });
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

/// The native functions of core, in the order declared, and the form of each.
fn natives(program: &Program) -> impl Iterator<Item = (usize, usize, Form, &Signature)> {
    program.core().into_iter().flat_map(|module| {
        let core = &program.modules[module];
        let declared = core.declarations.iter().zip(&core.details).enumerate();
        declared.filter_map(move |(index, (declaration, detail))| {
            let form = match declaration.kind {
                DeclarationKind::NativeFunction(Role::Value) => Form::Function,
                DeclarationKind::NativeCandidate(Role::Value, _) => Form::Candidate,
                DeclarationKind::NativeCandidate(Role::Temporal, _) => Form::Wired,
                _ => return None,
            };
            let Detail::Callable(signature) = detail else {
                return None;
            };
            Some((module, index, form, signature))
        })
    })
}

/// The types of a signature's parameters as a row has them.
fn parameters(signature: &Signature) -> Vec<String> {
    let given = |configuration| {
        let parameters = signature.parameters.iter();
        parameters.filter(move |parameter| parameter.configuration == configuration)
    };
    given(false)
        .chain(given(true))
        .map(|parameter| parameter.ty.to_string())
        .collect()
}

/// The type a signature gives as a row has it, empty for none.
fn result(signature: &Signature) -> String {
    let result = signature.result.as_ref();
    result.map(ToString::to_string).unwrap_or_default()
}

#[cfg(test)]
#[path = "operations_tests.rs"]
mod tests;
