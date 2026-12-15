//! Whether a declaration's `requires` holds for generic arguments a later
//! stage already knows (GEN-3, GEN-6). Part of the analyser; the
//! transpilers ask it through [`Program::requirement_holds`].

use super::requirements::declared_requirement;
use crate::body::terms::{Operand, Predicate};
use crate::constant::Scope;
use crate::declared::names_parameter;
use crate::program::Program;
use crate::types::{Argument, Constant, Detail, GenericKind, Type};

use super::SourceUse;

impl Program {
    /// GEN-3, GEN-6: whether the `requires` of the callable at `module`,
    /// `declaration` holds with `generics` for its generic parameters, in
    /// their order. `Some(true)` for one with no condition; `None` where it
    /// cannot be told: a generic argument is not known, or the condition
    /// asks for a fact only a call site has. For a stage after the
    /// analyser that must tell whether a candidate applies to types it
    /// already knows.
    pub fn requirement_holds(
        &self,
        module: usize,
        declaration: usize,
        generics: &[Argument],
    ) -> Option<bool> {
        let declared = self.modules.get(module)?.declarations.get(declaration)?;
        if declared.written_condition(self).is_none() {
            return Some(true);
        }
        let Detail::Callable(signature) = self.modules[module].details.get(declaration)? else {
            return None;
        };
        let constants = crate::constant::Constants::default();
        let file = self.modules[module].files[declared.file].file;
        let mut arguments: Vec<Argument> = (0..signature.generics.len())
            .map(|index| generics.get(index).cloned().unwrap_or(Argument::NoResult))
            .collect();
        // What `node` comes to as a value of `ty`, the arguments so far in
        // place, read where the declaration is written.
        let read = |arguments: &[Argument], node: &SourceUse, ty: &Type| {
            let bindings: Vec<_> = signature
                .generics
                .iter()
                .zip(arguments)
                .map(|(parameter, argument)| (parameter.at, argument))
                .collect();
            let scope = Scope {
                program: self,
                file,
                parameter: &|_| None,
                arguments: &bindings,
                type_packs: &[],
                constants: &constants,
            };
            crate::constant::read(
                (node.owner, node.used),
                (!names_parameter(ty)).then_some(ty),
                &scope,
            )
            .ok()
            .map(|value| Constant {
                text: node.text().trim().to_owned(),
                value,
            })
        };
        // GEN-3c: a positive conjunctive equality of a generic value
        // parameter nothing else resolved with a constant gives it that
        // constant, before any default is taken (GEN-2d). A side that
        // still names a generic parameter of the declaration is no
        // constant yet and binds nothing, so the defaults decide
        // (`a == b`, GEN-2).
        let own: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .collect();
        let names: Vec<&str> = signature
            .generics
            .iter()
            .filter(|generic| matches!(generic.kind, GenericKind::Value(_)))
            .map(|generic| generic.name.as_str())
            .collect();
        let mut equalities = Vec::new();
        if let Some(condition) = declared.written_condition(self) {
            equality_conjuncts(&condition, &names, &mut equalities);
        }
        // Each pass may resolve what the next one reads (`a == 1 and b == a`).
        for _ in 0..signature.generics.len() {
            let mut changed = false;
            for (index, generic) in signature.generics.iter().enumerate() {
                let GenericKind::Value(ty) = &generic.kind else {
                    continue;
                };
                if !matches!(arguments[index], Argument::NoResult) {
                    continue;
                }
                let found = equalities
                    .iter()
                    .filter(|(name, _)| *name == generic.name)
                    .find_map(|(_, other)| {
                        read(&arguments, other, ty).filter(|found| !found.value.names_one_of(&own))
                    });
                if let Some(found) = found {
                    arguments[index] = Argument::Constant(found);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        // GEN-2, GEN-6: a generic value parameter nothing bound has its
        // declared default, read where the declaration is written.
        for (index, generic) in signature.generics.iter().enumerate() {
            if !matches!(arguments[index], Argument::NoResult) {
                continue;
            }
            let GenericKind::Value(ty) = &generic.kind else {
                continue;
            };
            let Some(default) = super::operands::generic_default(self, declared, generic) else {
                continue;
            };
            if let Some(found) = read(&arguments, &default, ty) {
                arguments[index] = Argument::Constant(found);
            }
        }
        let bindings: Vec<_> = signature
            .generics
            .iter()
            .zip(&arguments)
            .map(|(parameter, argument)| (parameter.at, argument))
            .collect();
        let scope = Scope {
            program: self,
            file,
            parameter: &|_| None,
            arguments: &bindings,
            type_packs: &[],
            constants: &constants,
        };
        declared_requirement(&scope, (module, declaration), &arguments)
    }
}

/// The positive conjunctive equalities of `condition` that name one of
/// the generic value parameters `names` on a side, each with the name and
/// the other side; one naming a parameter on each side gives both
/// (GEN-3c).
fn equality_conjuncts(condition: &SourceUse, names: &[&str], found: &mut Vec<(String, SourceUse)>) {
    let node = condition.condition_term();
    match node.predicate() {
        Some(Predicate::And) => {
            for slot in [Operand::Left, Operand::Right] {
                if let Some(side) = node.operand(slot) {
                    equality_conjuncts(&side, names, found);
                }
            }
        }
        Some(Predicate::Equal) => {
            let Some((left, right)) = node.predicate_pair() else {
                return;
            };
            let option = |operand: &SourceUse| {
                operand
                    .named_type()
                    .then(|| operand.bare_name())
                    .flatten()
                    .filter(|name| names.contains(name))
                    .map(str::to_owned)
            };
            if let Some(name) = option(&left) {
                found.push((name, right.clone()));
            }
            if let Some(name) = option(&right) {
                found.push((name, left));
            }
        }
        _ => {}
    }
}
