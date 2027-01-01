//! What an operator's candidates ask of a function that a call gives on beside
//! a pack (GEN-7b, GEN-18b). The call waits for the pack's entries (FN-19): the
//! instance selects the candidate. A law of the body's own function does not
//! wait: the body states it or has it not, in every instance. So a call that
//! each candidate refuses for what is known already rejects where the body is
//! declared, also where that is so for one only of the types that the body lists.
//! One that some candidate may still take is the instance's.
//!
//! [`crate::values::operators`] asks this for each call it leaves to the
//! instances. [`super::pending_requires`] is the same for a function's call.

use super::pending_requires::{Pending, WrittenInput, explicit_slots};
use crate::body::TokenSite;
use crate::hir::TypePackArgument;
use crate::program::OperatorRef;
use crate::substitution::{placed, substitute_within};
use crate::types::{Argument, CallArguments, Detail, GenericKind, Signature, Type};
use crate::values::candidates::written_bindings;
use crate::values::dependent_packs::{WrittenEntries, dependent_slot, given_generic};
use crate::values::fit::is_integer_literal;
use crate::values::inference::mentions;
use crate::values::law_calls::unstated_note;
use crate::values::operands::{DeclarationOperands, SourceOperands, generic_default};
use crate::values::requirements::LawAnswer;
use crate::values::selection::Candidate;
use crate::values::unification::mentions_any;
use crate::values::{SourceUse, Typer};
use crate::{codes, error};
use hgl_diagnostics::{Category, Location};
use std::cell::Cell;

/// The call whose candidates are judged, as each of them reads it.
struct PendingCall<'c> {
    list: &'c SourceUse,
    /// The type its place expects.
    expected: Option<&'c Type>,
}

/// What decides whether a declaration takes the call, as far as it is known
/// before the entries.
enum Guard {
    /// Its `requires`, with what the call says of its generic parameters.
    Condition {
        condition: SourceUse,
        laws: Vec<LawAnswer>,
        generics: Vec<Argument>,
        packs: Vec<TypePackArgument>,
        /// Whether it asks a law of the body's own function which the body does
        /// not state.
        unstated: bool,
    },
    /// The call leaves a parameter to a law that the body does not state
    /// (GEN-18b, condition 5), so it is refused. The note says which, and the
    /// ways out.
    Default(String),
}

/// A declaration, and what decides whether it takes the call. `None` where
/// nothing that is known before the entries does.
type Guarded<'a> = (Candidate<'a>, Option<Guard>);

/// One argument for each of some generic parameters of the body.
type Choice = Vec<(Location, Argument)>;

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
        let itself = (operator.module, operator.declaration, public);
        // GEN-6f: only a `requires` of the operator's own is asked of every call.
        let public_asks = (unit.declarations[operator.declaration].requirement(program)).is_some();
        let candidates = self.value_candidates(operator);
        let law_asked = public_asks && asks_law(&itself) || candidates.iter().any(asks_law);
        if candidates.is_empty() || !law_asked {
            return;
        }
        let entries = self.written_entries(unit, public, list);
        // GEN-7b, condition 2: a requirement of the body may state the call.
        // Whether it does turns on the types of the entries. GEN-16: none is
        // supplied with a function, so none states a call that gives one.
        if self.may_state_call(operator) && !self.gives_function(&entries) {
            return;
        }
        let written = explicit_slots(public, given);
        let call = PendingCall { list, expected };
        let mut guards: Vec<Guarded<'a>> = Vec::new();
        for candidate in candidates {
            let entries = self.candidate_entries(public, candidate.2, &entries, list);
            let written = self.candidate_arguments(public, candidate, &written);
            let guard = self.pending_guard(candidate, written, &entries, &call);
            guards.push((candidate, guard));
        }
        let own: Guarded<'a> = if public_asks {
            (itself, self.pending_guard(itself, written, &entries, &call))
        } else {
            (itself, None)
        };
        // GEN-7b: each choice that the body admits needs a candidate.
        let refused = (self.admitted_choices(&own, &guards).iter())
            .find_map(|choice| self.refusing(&own, &guards, choice));
        let Some(refused) = refused else {
            return;
        };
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
        for ((module, declaration, _), guard) in refused {
            let note = match guard {
                Guard::Default(note) => note.clone(),
                Guard::Condition { unstated, .. } => {
                    let at = program.modules[module].declarations[declaration].at;
                    report = report.with_related(at, "the `requires` of this does not hold");
                    if !*unstated {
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

    /// Whether one of `entries`, for a parameter of its own, is a function.
    fn gives_function(&mut self, entries: &WrittenEntries) -> bool {
        (entries.inputs.iter().flatten()).any(|value| match self.written_input(value) {
            Some(WrittenInput::Own(_)) => true,
            Some(WrittenInput::Value(value)) => matches!(value.ty, Type::Function(_)),
            None => false,
        })
    }

    /// GEN-2b, GEN-8: what `written`, the arguments that the call writes for the
    /// generic parameters of `public`, says of those of a candidate, by position.
    fn candidate_arguments(
        &self,
        public: &Signature,
        (module, declaration, signature): Candidate<'a>,
        written: &[(usize, Argument)],
    ) -> Vec<(usize, Argument)> {
        if written.is_empty() {
            return Vec::new();
        }
        let program = self.env.program;
        let declared = &program.modules[module].declarations[declaration];
        let mut said = vec![None; public.generics.len()];
        for (slot, argument) in written {
            said[*slot] = Some(argument.clone());
        }
        let mut found = written_bindings(program, signature, declared, &said);
        // GEN-6: a constant that no type holds is for the parameter of its name.
        for (slot, argument) in written {
            let name = &public.generics[*slot].name;
            let own = (signature.generics.iter()).position(|generic| {
                matches!(generic.kind, GenericKind::Value(_)) && generic.name == *name
            });
            if let (Argument::Constant(_), Some(own)) = (argument, own) {
                found[own].get_or_insert_with(|| argument.clone());
            }
        }
        (found.into_iter().enumerate())
            .filter_map(|(slot, argument)| {
                let argument = match argument? {
                    Argument::Type(ty) => Argument::Type(ty.without_key_parts()),
                    argument => argument,
                };
                Some((slot, argument))
            })
            .collect()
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

    /// What decides whether a declaration, the operator or a candidate of it,
    /// takes the call. `written` has what the call writes for its generic
    /// parameters, and `entries` for its others.
    fn pending_guard(
        &mut self,
        (module, declaration, signature): Candidate<'a>,
        written: Vec<(usize, Argument)>,
        entries: &WrittenEntries,
        call: &PendingCall<'_>,
    ) -> Option<Guard> {
        let program = self.env.program;
        let unit = &program.modules[module];
        let declared = &unit.declarations[declaration];
        let callee = (module, declaration);
        let mut inputs: Vec<_> = (entries.inputs.iter())
            .map(|value| self.written_input(value.as_ref()?))
            .collect();
        leave_literals_open(signature, call.expected, &mut inputs);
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
            return Some(Guard::Default(unstated_note(&generic.name, &default)));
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
        // GEN-3c: an equality of the body says what its own parameter is.
        let Pending {
            generics,
            type_packs,
            ..
        } = pending;
        let (generics, packs) = with_choice((&generics, &type_packs), &self.bindings());
        Some(Guard::Condition {
            condition,
            laws,
            generics,
            packs,
            unstated: unstated.get(),
        })
    }

    /// GEN-7b, GEN-7c: the combinations to judge the call for, of what the body
    /// lists for each of its own parameters that the operator's guard or one of
    /// `guards` turns on. One empty choice where it lists nothing, or too much.
    fn admitted_choices(&self, own: &Guarded<'a>, guards: &[Guarded<'a>]) -> Vec<Choice> {
        let turns_on = |at: Location| {
            guards.iter().chain([own]).any(|(_, guard)| {
                let Some(Guard::Condition {
                    generics, packs, ..
                }) = guard
                else {
                    return false;
                };
                let mut types = packs.iter().flat_map(|pack| &pack.types);
                (generics.iter()).any(|argument| mentions_any(argument, &[at]))
                    || types.any(|ty| mentions(ty, &[at]))
            })
        };
        let domains = self.finite_domains();
        let mut memberships = domains.memberships();
        memberships.retain(|(at, _)| turns_on(*at));
        if memberships.is_empty() {
            return vec![Choice::new()];
        }
        let choices = self.admitted_trials(&domains, &memberships);
        if choices.len() > crate::INSTANCES {
            return vec![Choice::new()];
        }
        choices
    }

    /// The declarations that refuse the call for `choice`: the operator `own`,
    /// or each of its candidates. `None` where one may take it.
    fn refusing<'g>(
        &mut self,
        own: &'g Guarded<'a>,
        guards: &'g [Guarded<'a>],
        choice: &Choice,
    ) -> Option<Vec<(Candidate<'a>, &'g Guard)>> {
        if let Some(own) = self.refused_by(own, choice) {
            return Some(vec![own]);
        }
        (guards.iter())
            .map(|guarded| self.refused_by(guarded, choice))
            .collect()
    }

    /// The declaration of `guarded` with its guard, where that refuses the call
    /// for `choice`, whatever the entries are. GEN-3: a type of the body that the
    /// condition turns on, and that `choice` does not give, leaves it untold.
    fn refused_by<'g>(
        &mut self,
        (candidate, guard): &'g Guarded<'a>,
        choice: &Choice,
    ) -> Option<(Candidate<'a>, &'g Guard)> {
        let guard = guard.as_ref()?;
        let Guard::Condition {
            condition,
            laws,
            generics,
            packs,
            ..
        } = guard
        else {
            return Some((*candidate, guard));
        };
        let callee = (candidate.0, candidate.1);
        let (generics, packs) = with_choice((generics, packs), choice);
        let verdict = self.consistent_laws(
            callee,
            laws,
            |typer, laws| {
                let known = (&generics[..], &packs[..]);
                let refuses = typer.condition_refuses(callee, known, laws, condition);
                Some(refuses.then_some(false))
            },
            |verdict| *verdict,
        );
        (verdict == Some(Some(false))).then_some((*candidate, guard))
    }
}

/// What a call says of its callee's generic parameters, with `choice` in place
/// of those of the body.
fn with_choice(
    (generics, packs): (&[Argument], &[TypePackArgument]),
    choice: &[(Location, Argument)],
) -> (Vec<Argument>, Vec<TypePackArgument>) {
    let map: Vec<_> = choice.iter().map(|(at, given)| (*at, given)).collect();
    let generics = (generics.iter())
        .map(|argument| placed(argument, &map))
        .collect();
    let mut packs = packs.to_vec();
    for ty in packs.iter_mut().flat_map(|pack| &mut pack.types) {
        *ty = substitute_within(ty, &map);
    }
    (generics, packs)
}

/// EXPR-5: an integer literal is an `f64` where one is expected. So one says
/// nothing of a parameter that another argument, or the type that the call's
/// place expects, may still give.
fn leave_literals_open(
    signature: &Signature,
    expected: Option<&Type>,
    inputs: &mut [Option<WrittenInput>],
) {
    for (slot, input) in inputs.iter_mut().enumerate() {
        let Some(WrittenInput::Value(value)) = input else {
            continue;
        };
        let mut literal = false;
        value.walk(&mut |part| literal |= is_integer_literal(part));
        if !literal || matches!(value.ty, Type::Function(_)) {
            continue;
        }
        let own = &signature.parameters[slot].ty;
        let read: Vec<_> = (signature.generics.iter())
            .map(|generic| generic.at)
            .filter(|at| mentions(own, &[*at]))
            .collect();
        let mut others = (signature.parameters.iter().enumerate())
            .filter(|(other, _)| *other != slot)
            .map(|(_, parameter)| &parameter.ty)
            .chain(signature.result.iter().filter(|_| expected.is_some()));
        if others.any(|ty| mentions(ty, &read)) {
            value.ty = Type::Unknown;
        }
    }
}
