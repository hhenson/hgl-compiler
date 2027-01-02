//! The checked list of core's operations (NATIVE-1, NATIVE-7): each native
//! function of core by its identity.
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

use hgl_analyser::{
    DeclarationKind, Detail, GenericKind, GenericParameter, Parameter, Program, Role, Signature,
    is_private_collection_length,
};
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
    /// The generic parameters that a function's types name, in the declared
    /// order: a call gives them by position, so another core may spell them
    /// otherwise (GEN-8). Candidate rows list binders when they match by
    /// position. Other candidates retain their written type spellings, which
    /// distinguish rows such as core's two generic `compare_` declarations.
    pub generics: &'static [&'static str],
    /// The generic parameters that no parameter or result type names, such as
    /// a policy, as [`Declared::unnamed`] has them. A call gives them to the
    /// provider too, so one that the row lacks is another operation.
    pub unnamed: &'static [&'static str],
    /// The declared parameter types in their canonical spelling, in the order
    /// a provider takes them ([`provider_order`]).
    pub parameters: &'static [&'static str],
    /// The mutable parameter positions, when part of the provider's identity.
    pub var_parameters: Option<&'static [usize]>,
    /// The declared result type, which can itself be a `result`.
    pub result: Option<&'static str>,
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
    /// A row for a declaration in the pinned core.
    const fn new(
        form: Form,
        name: &'static str,
        parameters: &'static [&'static str],
        result: Option<&'static str>,
    ) -> Self {
        Self {
            name,
            form,
            generics: &[],
            unnamed: &[],
            parameters,
            var_parameters: None,
            result,
            ahead: false,
        }
    }

    /// The function's types name these generic parameters.
    const fn of(mut self, generics: &'static [&'static str]) -> Self {
        self.generics = generics;
        self
    }

    /// The provider takes these generic parameters after those that the types name.
    const fn taking(mut self, unnamed: &'static [&'static str]) -> Self {
        self.unnamed = unnamed;
        self
    }

    /// Requires exactly these parameter positions to take mutable places (FN-15).
    const fn with_var(mut self, positions: &'static [usize]) -> Self {
        self.var_parameters = Some(positions);
        self
    }

    /// The pinned core does not declare it yet.
    const fn ahead(mut self) -> Self {
        self.ahead = true;
        self
    }

    /// Whether core declares it with these types, however it spells the
    /// generic parameters that the row lists (GEN-8).
    fn declares(&self, declared: &Declared) -> bool {
        let same = |row: &str, written: &str| {
            by_position(row, self.generics) == by_position(written, &declared.generics)
        };
        self.name == declared.name
            && self.form == declared.form
            && self.generics.len() == declared.generics.len()
            && self.unnamed == declared.unnamed
            && self.parameters.len() == declared.parameters.len()
            && self
                .var_parameters
                .is_none_or(|positions| positions == declared.var_parameters)
            && (self.parameters.iter().zip(&declared.parameters))
                .all(|(row, written)| same(row, written))
            && match (self.result, &declared.result) {
                (Some(row), Some(written)) => same(row, written),
                (row, written) => row.is_none() && written.is_none(),
            }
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
                // COLL-1, CORE-11: registration also checks the full typed
                // contract, including parameter modes.
                if matches!(
                    declared.name.as_str(),
                    "_list_len" | "_set_len" | "_dict_len"
                ) && !is_private_collection_length(program, module, declaration)
                {
                    continue;
                }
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
    /// The generic parameters, as [`Operation::generics`] has them.
    pub generics: Vec<String>,
    /// The generic parameters from the first that no parameter or result type
    /// names: the type of a constant, `type` for a type or a pack, and its own
    /// name for a later one that a type does name, which no row has.
    pub unnamed: Vec<String>,
    /// The parameter types, in the order of [`Operation::parameters`].
    pub parameters: Vec<String>,
    /// Positions of mutable parameters, in provider order (FN-15).
    pub var_parameters: Vec<usize>,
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
        let form = form(declared.kind)?;
        let parameters: Vec<_> = provider_order(signature, form != Form::Function)
            .map(|(_, parameter)| parameter.ty.to_string())
            .collect();
        let var_parameters = provider_order(signature, form != Form::Function)
            .enumerate()
            .filter_map(|(position, (_, parameter))| parameter.var.then_some(position))
            .collect();
        let result = signature.result.as_ref().map(ToString::to_string);
        let match_generics = form == Form::Function
            || OPERATIONS.iter().any(|row| {
                row.form == form && row.name == declared.name && !row.generics.is_empty()
            });
        let named = |generic: &&GenericParameter| {
            parameters
                .iter()
                .chain(&result)
                .any(|ty| words(ty).any(|word| word == generic.name))
        };
        let generics = signature.generics.iter();
        let unnamed = generics.clone().skip_while(named).map(|generic| {
            if named(&generic) {
                return generic.name.clone();
            }
            match &generic.kind {
                GenericKind::Value(ty) => ty.to_string(),
                GenericKind::Plain | GenericKind::Type | GenericKind::Pack { .. } => "type".into(),
            }
        });
        let unnamed = unnamed.collect();
        let generics = generics
            .filter(|generic| match_generics && named(generic))
            .map(|generic| generic.name.clone())
            .collect();
        Some(Self {
            name: declared.name.clone(),
            form,
            generics,
            unnamed,
            parameters,
            var_parameters,
            result,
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

/// A signature's parameters in the order a call gives them to the function
/// that has its body: as declared or, for a native `candidate`, the ordinary
/// ones and then those of the configuration braces (FN-18). Each comes with its
/// slot in the signature, by which a call's values are kept in the written
/// order (EXPR-13).
pub fn provider_order(
    signature: &Signature,
    candidate: bool,
) -> impl Iterator<Item = (usize, &Parameter)> {
    let last = move |parameter: &Parameter| candidate && parameter.configuration;
    let parameters = signature.parameters.iter().enumerate();
    parameters
        .clone()
        .filter(move |(_, parameter)| !last(parameter))
        .chain(parameters.filter(move |(_, parameter)| last(parameter)))
}

/// The names in a type's spelling, and what stands between them.
fn words(ty: &str) -> impl Iterator<Item = &str> {
    ty.split_inclusive(|character: char| !(character.is_alphanumeric() || character == '_'))
        .flat_map(|part| {
            let end = part.trim_end_matches(|character: char| {
                !(character.is_alphanumeric() || character == '_')
            });
            [end, &part[end.len()..]]
        })
}

/// A type's spelling with each generic parameter as its position (GEN-8):
/// `list<V>` of `append<V>` is `list<#0>`, which no type is spelled.
fn by_position(ty: &str, generics: &[impl AsRef<str>]) -> String {
    words(ty)
        .map(|word| {
            let position = generics.iter().position(|name| name.as_ref() == word);
            position.map_or_else(|| word.to_string(), |position| format!("#{position}"))
        })
        .collect()
}

// In the folder of unit tests, which a build that tests another crate does not read (#4992).
#[cfg(test)]
#[path = "tests/operations.rs"]
mod tests;
