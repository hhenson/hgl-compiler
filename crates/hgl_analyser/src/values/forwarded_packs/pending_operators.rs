//! What an operator's candidates ask of a function that a call gives on beside
//! a pack (GEN-7b, GEN-18b). The call waits for the pack's entries (FN-19): the
//! instance selects the candidate. A law of the body's own function does not
//! wait: the body states it or has it not, in every instance. So a call that
//! each candidate refuses for what is known already rejects where the body is
//! declared. One that some candidate may still take is the instance's.
//!
//! [`crate::values::operators`] asks this for each call it leaves to the
//! instances. [`super::pending_requires`] is the same for a function's call.

use super::pending_requires::{WrittenInput, explicit_slots};
use crate::body::TokenSite;
use crate::program::OperatorRef;
use crate::types::{Argument, CallArguments, Detail, GenericKind, Signature, Type};
use crate::values::dependent_packs::{WrittenEntries, dependent_slot, given_generic};
use crate::values::law_calls::unstated_note;
use crate::values::operands::{DeclarationOperands, SourceOperands, generic_default};
use crate::values::requirements::named_operator;
use crate::values::selection::Candidate;
use crate::values::{SourceUse, Typer};
use crate::{codes, error};
use hgl_diagnostics::{Category, Location};
use std::cell::Cell;

/// The call whose candidates are judged, as each of them reads it.
struct PendingCall<'c> {
    list: &'c SourceUse,
    /// The types and constants it writes after the operator's name, each with
    /// the operator's generic parameter that it is for.
    written: Vec<(usize, Argument)>,
    /// The type its place expects.
    expected: Option<&'c Type>,
}

/// Why a declaration does not take the call, whatever the pack holds.
enum Refusal {
    /// Its `requires` is false. `unstated` where that asks a law of the body's
    /// own function which the body does not state.
    Condition { unstated: bool },
    /// The call leaves a parameter to a law that the body does not state
    /// (GEN-18b, condition 5). The note says which, and the ways out.
    Default(String),
}

impl<'a> Typer<'a> {
    /// GEN-7b, GEN-18b: rejects the call of `operator`, named `name`, whose
    /// arguments `list` give a pack of the body on, where no candidate can take
    /// it for what it asks of the functions that the call gives.
    pub(in crate::values) fn pending_operator_laws(
        &mut self,
        name: &TokenSite,
        operator: OperatorRef,
        list: &SourceUse,
        (given, expected): (Option<&CallArguments>, Option<&Type>),
    ) {
        let program = self.env.program;
        let unit = &program.modules[operator.module];
        let Some(Detail::Callable(public)) = unit.details.get(operator.declaration) else {
            return;
        };
        let asks_law = |&(module, declaration, _): &Candidate<'_>| {
            let declared = &program.modules[module].declarations[declaration];
            crate::laws::writes_predicate(program, declared)
        };
        let operator_itself = (operator.module, operator.declaration, public);
        // GEN-6f: only a `requires` of the operator's own is asked of every call.
        let public_asks = asks_law(&operator_itself)
            && (unit.declarations[operator.declaration].requirement(program)).is_some();
        let candidates = self.value_candidates(operator);
        // A candidate that names no law is refused for none.
        if candidates.is_empty() || !public_asks && !candidates.iter().all(asks_law) {
            return;
        }
        // GEN-7b, condition 2: a requirement of the body may state the call.
        // Whether it does turns on the types of the entries.
        if self.requires_operator(operator) {
            return;
        }
        let written = explicit_slots(public, given);
        // A constant in a type that the call writes may settle a law by an
        // equality (GEN-3c), which only the selected candidate reads.
        if (written.iter()).any(
            |(_, said)| matches!(said, Argument::Type(ty) if ty.any_part(&|_| false, &|_| true)),
        ) {
            return;
        }
        let entries = self.written_entries(unit, public, list);
        let call = PendingCall {
            list,
            written,
            expected,
        };
        let public_refusal = if public_asks {
            self.pending_refusal(operator_itself, public, &entries, &call)
        } else {
            None
        };
        let mut refusals = Vec::new();
        if let Some(refusal) = public_refusal {
            refusals.push((operator_itself, refusal));
        } else {
            for candidate in candidates {
                let entries = self.candidate_entries(public, candidate.2, &entries, list);
                let Some(refusal) = self.pending_refusal(candidate, public, &entries, &call) else {
                    return;
                };
                refusals.push((candidate, refusal));
            }
        }
        let mut report = error(
            Category::Operator,
            codes::OPERATOR_NO_CANDIDATE,
            Location::new(self.env.file, name.span),
            format!(
                "no candidate of operator `{}` takes the function this call gives, whatever \
                 the pack beside it holds",
                name.text
            ),
            "GEN-7, GEN-18b",
        );
        let mut notes: Vec<String> = Vec::new();
        for ((module, declaration, _), refusal) in refusals {
            let note = match refusal {
                Refusal::Default(note) => note,
                Refusal::Condition { unstated } => {
                    let at = program.modules[module].declarations[declaration].at;
                    report = report.with_related(at, "the `requires` of this does not hold");
                    if !unstated {
                        continue;
                    }
                    "a body knows of its own function parameter only the laws that its \
                     `requires` states, `requires associative(f)` (GEN-18b)"
                        .to_string()
                }
            };
            if !notes.contains(&note) {
                notes.push(note);
            }
        }
        for note in notes {
            report = report.with_note(note);
        }
        self.report_branch_admission(report);
    }

    /// Whether the body's own `requires` names `operator` (GEN-16).
    fn requires_operator(&self, operator: OperatorRef) -> bool {
        let program = self.env.program;
        (self.env.declaration.requirement(program)).is_some_and(|condition| {
            condition
                .operations()
                .filter(|node| node.constraint_call())
                .any(|node| named_operator(program, &node) == Some(operator))
        })
    }

    /// What the call writes for each parameter of a candidate of the signature
    /// `signature`, from `entries`, what it writes for those of the operator.
    /// GEN-6: ordinary parameters match in order, and an option by its name.
    fn candidate_entries(
        &self,
        public: &Signature,
        signature: &Signature,
        entries: &WrittenEntries,
        list: &SourceUse,
    ) -> WrittenEntries {
        let mut inputs = vec![None; signature.parameters.len()];
        for (value, slot) in (entries.inputs.iter()).zip(public.candidate_parameters(signature)) {
            if let Some(slot) = slot {
                inputs[slot] = value.clone();
            }
        }
        let mut named_left = entries.named_left.clone();
        for (brace, name, value) in self.call_entries(list) {
            let Some(name) = name.filter(|_| brace) else {
                continue;
            };
            let name: &str = name.text.as_ref();
            let option = (signature.parameters.iter())
                .position(|parameter| parameter.configuration && parameter.name == name);
            if let Some(slot) = option {
                inputs[slot] = Some(value);
                named_left.retain(|(left, _)| left != name);
            }
        }
        WrittenEntries {
            duplicates: Vec::new(),
            inputs,
            named_left,
            positional_left: entries.positional_left.clone(),
            functions_own: entries.functions_own,
        }
    }

    /// Why a declaration, the operator of the signature `public` or a candidate
    /// of it, takes the call in no instance, if that is known. `entries` has
    /// what the call writes for each of its parameters.
    fn pending_refusal(
        &mut self,
        (module, declaration, signature): Candidate<'a>,
        public: &Signature,
        entries: &WrittenEntries,
        call: &PendingCall<'_>,
    ) -> Option<Refusal> {
        let program = self.env.program;
        let unit = &program.modules[module];
        let declared = &unit.declarations[declaration];
        let callee = (module, declaration);
        // GEN-6, GEN-8: a written constant is for the parameter of that name.
        let written: Vec<_> = (call.written.iter())
            .filter(|(_, argument)| matches!(argument, Argument::Constant(_)))
            .filter_map(|(slot, argument)| {
                let name = &public.generics[*slot].name;
                let slot = (signature.generics.iter()).position(|generic| {
                    matches!(generic.kind, GenericKind::Value(_)) && generic.name == *name
                })?;
                Some((slot, argument.clone()))
            })
            .collect();
        let inputs: Vec<_> = (entries.inputs.iter())
            .map(|value| self.written_input(value.as_ref()?))
            .collect();
        let pending = self.pending_arguments(
            (callee, signature),
            call.list,
            (entries, &inputs),
            (written, call.expected),
        );
        // GEN-18b, condition 5: no entry gives such a law a value. One that the
        // call gives by name is not left to its default.
        let braces_only = dependent_slot(unit, signature).is_some();
        let named: Vec<usize> = (self.call_entries(call.list).into_iter())
            .filter_map(|(brace, name, _)| {
                let name = name?;
                given_generic(signature, (brace, name.text.as_ref()), braces_only)
            })
            .collect();
        let unstated = (pending.unstated.iter().copied()).find(|slot| !named.contains(slot));
        if let Some(slot) = unstated {
            let generic = &signature.generics[slot];
            let default = generic_default(program, declared, generic)?;
            return Some(Refusal::Default(unstated_note(&generic.name, &default)));
        }
        let condition = declared.requirement(program)?;
        let unstated = Cell::new(false);
        let mut laws = self.adverse_laws(callee, signature, &condition, &|typer, slot, law| {
            let input = inputs[slot].as_ref();
            let answer = typer.pending_law(law, input);
            let missing = answer.is_none() && matches!(input, Some(WrittenInput::Own(_)));
            unstated.set(unstated.get() || missing);
            (answer, missing)
        });
        // GEN-16: an operator that the candidate asks for is the instance's.
        for node in condition.operations().filter(|node| node.constraint_call()) {
            let site = node.site();
            if !laws.iter().any(|(law, _)| *law == site) {
                laws.push((site, None));
            }
        }
        // GEN-3: a type of the body that the condition turns on leaves it
        // untold, and so the call to the instance.
        let known = (&pending.generics[..], &pending.type_packs[..]);
        let verdict = self.consistent_laws(
            callee,
            &laws,
            |typer, laws| {
                let refuses = typer.condition_refuses(callee, known, laws, &condition);
                Some(refuses.then_some(false))
            },
            |verdict| *verdict,
        );
        (verdict == Some(Some(false))).then(|| Refusal::Condition {
            unstated: unstated.get(),
        })
    }
}
