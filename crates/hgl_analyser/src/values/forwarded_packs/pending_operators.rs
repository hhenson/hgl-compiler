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
use crate::body::terms::Predicate;
use crate::declared::names_parameter;
use crate::hir::TypePackArgument;
use crate::program::OperatorRef;
use crate::substitution::{incomplete, placed, substitute_within};
use crate::types::{Argument, CallArguments, Detail, GenericKind, Signature, Type};
use crate::values::candidates::written_bindings;
use crate::values::dependent_packs::{WrittenEntries, dependent_slot, given_generic};
use crate::values::fit::placed as known_type;
use crate::values::inference::{mentions, unsaid};
use crate::values::law_calls::unstated_note;
use crate::values::operands::{DeclarationOperands, SourceOperands, generic_default};
use crate::values::operators::non_literal_type;
use crate::values::requests::from_place;
use crate::values::requirements::{LawAnswer, declared_value_type, queried_option};
use crate::values::selection::Candidate;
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

/// What the call says of a declaration before the entries are known.
struct Reading {
    inputs: Vec<Option<WrittenInput>>,
    pending: Pending,
}

/// The guards that the call meets where it takes one candidate: the operator's
/// own and that candidate's, each with its declaration. One that nothing known
/// before the entries decides is left out.
type Guards<'a> = Vec<(Candidate<'a>, Guard)>;

/// Why no candidate is known to take the call in each instance.
enum Unproved<'a, 'g> {
    /// What refuses it for each candidate, for one choice that the body admits.
    Refused(Vec<(Candidate<'a>, &'g Guard)>),
    /// The body admits more choices than can be tried.
    PastLimit,
}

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
        let mut guards: Vec<Guards<'a>> = Vec::new();
        for candidate in candidates {
            let own = self.candidate_entries(public, candidate.2, &entries, list);
            let arguments = self.candidate_arguments(public, candidate, &written);
            let reading = self.pending_reading(candidate, (arguments, &[]), &own, &call);
            let mut asked = Vec::new();
            // GEN-5j: the operator's guard reads the types that the candidate
            // takes the arguments as.
            if public_asks {
                let (arguments, open) =
                    self.arguments_as_taken(public, &written, (candidate.2, &reading), &call);
                let taken = self.pending_reading(itself, (arguments, &open), &entries, &call);
                let guard = self.pending_guard(itself, &taken, &call);
                asked.extend(guard.map(|guard| (itself, guard)));
            }
            let guard = self.pending_guard(candidate, &reading, &call);
            asked.extend(guard.map(|guard| (candidate, guard)));
            guards.push(asked);
        }
        // GEN-7b: each choice that the body admits needs a candidate.
        let Some(unproved) = self.unproved_call(&guards) else {
            return;
        };
        let mut report = error(
            Category::Operator,
            codes::OPERATOR_NO_CANDIDATE,
            Location::new(self.env.file, name.span),
            format!(
                "no candidate of operator `{}` {} the function this call gives, whatever \
                 the pack beside it holds",
                name.text,
                match unproved {
                    Unproved::Refused(_) => "takes",
                    Unproved::PastLimit => "is known to take",
                }
            ),
            "GEN-7, GEN-18b",
        );
        let mut notes: Vec<String> = Vec::new();
        let refused = match unproved {
            Unproved::Refused(refused) => refused,
            Unproved::PastLimit => {
                notes.push(format!(
                    "the analyser's limit of {} combinations of stated requirements was \
                     reached while proving this call (GEN-7)",
                    crate::INSTANCES
                ));
                Vec::new()
            }
        };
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
        let said = by_slot(public, written);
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

    /// GEN-2, GEN-5j: what the call says of the generic parameters of `public`
    /// where it takes a candidate of the signature `taken`, read as `reading`:
    /// what it writes, its place, then the types that the candidate takes its
    /// ordinary arguments as. Also the parameters that an argument says more of
    /// once the candidate's own are known.
    fn arguments_as_taken(
        &self,
        public: &Signature,
        written: &[(usize, Argument)],
        (taken, reading): (&Signature, &Reading),
        call: &PendingCall<'_>,
    ) -> (Vec<(usize, Argument)>, Vec<Location>) {
        let own: Vec<_> = taken.generics.iter().map(|generic| generic.at).collect();
        let map: Vec<_> = (own.iter().copied())
            .zip(&reading.pending.generics)
            .collect();
        let mut open = Vec::new();
        let mut types = Vec::new();
        for (parameter, slot) in (public.parameters.iter()).zip(public.candidate_parameters(taken))
        {
            let ty = slot
                .map(|slot| (slot, &taken.parameters[slot]))
                .filter(|(slot, one)| {
                    // A function says its own types (FN-17).
                    one.pack.is_none()
                        && parameter.pack.is_none()
                        && !matches!(one.ty, Type::Function(_))
                        && !matches!(reading.inputs[*slot], Some(WrittenInput::Own(_)))
                })
                .map(|(_, one)| known_type(substitute_within(&one.ty, &map), &own));
            if matches!(&ty, Some(ty) if incomplete(ty)) {
                open.extend(read_by(public, &parameter.ty));
            }
            types.push(ty);
        }
        let supplied: Vec<_> = types.iter().map(Option::as_ref).collect();
        let mut found = by_slot(public, written);
        from_place(public, call.expected, &supplied, &mut found);
        self.infer_operator_inputs(public, &mut found, &supplied);
        (ordinary_bindings(public, found), open)
    }

    /// GEN-2b, EXPR-5: reads the call as one of a declaration, the operator or a
    /// candidate of it. `written` has what is known of its generic parameters
    /// beforehand, and `entries` what the call writes for its others. An integer
    /// literal is an `f64` where one is expected, so it decides a parameter only
    /// where nothing else can: no other argument, no entry of the pack, not the
    /// place of the call, and none of `open`.
    fn pending_reading(
        &mut self,
        (module, declaration, signature): Candidate<'a>,
        (written, open): (Vec<(usize, Argument)>, &[Location]),
        entries: &WrittenEntries,
        call: &PendingCall<'_>,
    ) -> Reading {
        let mut inputs: Vec<_> = (entries.inputs.iter())
            .map(|value| self.written_input(value.as_ref()?))
            .collect();
        let mut open = open.to_vec();
        if call.expected.is_some() {
            open.extend(
                signature
                    .result
                    .iter()
                    .flat_map(|ty| read_by(signature, ty)),
            );
        }
        // The type of each input as it is read, and with its literals left open.
        let mut read = Vec::new();
        let mut fixed = Vec::new();
        for (parameter, input) in signature.parameters.iter().zip(&mut inputs) {
            let (ty, known) = match input {
                Some(WrittenInput::Own(local)) => {
                    let ty = self.flow.locals()[*local].ty.clone();
                    (Some(ty.clone()), Some(ty))
                }
                Some(WrittenInput::Value(value)) => {
                    let known = non_literal_type(value);
                    (
                        Some(std::mem::replace(&mut value.ty, known.clone())),
                        Some(known),
                    )
                }
                None => (None, None),
            };
            let waits = match &ty {
                Some(ty) => incomplete(ty),
                None => !parameter.configuration,
            };
            if waits || parameter.pack.is_some() {
                open.extend(read_by(signature, &parameter.ty));
            }
            read.push(ty);
            fixed.push(known);
        }
        let supplied: Vec<_> = fixed.iter().map(Option::as_ref).collect();
        let mut found = by_slot(signature, &written);
        from_place(signature, call.expected, &supplied, &mut found);
        self.infer_operator_inputs(signature, &mut found, &supplied);
        let supplied: Vec<_> = read.iter().map(Option::as_ref).collect();
        let mut literal = found.clone();
        self.infer_operator_inputs(signature, &mut literal, &supplied);
        for ((generic, found), literal) in signature.generics.iter().zip(&mut found).zip(literal) {
            if found.is_none() && !open.contains(&generic.at) {
                *found = literal;
            }
        }
        let pending = self.pending_arguments(
            ((module, declaration), signature),
            call.list,
            (entries, &inputs),
            (ordinary_bindings(signature, found), call.expected),
        );
        Reading { inputs, pending }
    }

    /// What decides whether a declaration, the operator or a candidate of it,
    /// takes the call, read as `reading`.
    fn pending_guard(
        &mut self,
        (module, declaration, signature): Candidate<'a>,
        Reading { inputs, pending }: &Reading,
        call: &PendingCall<'_>,
    ) -> Option<Guard> {
        let program = self.env.program;
        let unit = &program.modules[module];
        let declared = &unit.declarations[declaration];
        let callee = (module, declaration);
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
        let known = (&pending.generics[..], &pending.type_packs[..]);
        let (generics, packs) = with_choice(known, &self.bindings());
        Some(Guard::Condition {
            condition,
            laws,
            generics,
            packs,
            unstated: unstated.get(),
        })
    }

    /// GEN-3b.5, GEN-7b: why the call is not proved by `guards`, those of each
    /// candidate. `None` where a candidate may take it in each choice.
    fn unproved_call<'g>(&mut self, guards: &'g [Guards<'a>]) -> Option<Unproved<'a, 'g>> {
        // What is refused whatever the body lists needs no choice.
        if let Some(refused) = self.refusing(guards, &Choice::new()) {
            return Some(Unproved::Refused(refused));
        }
        let (choices, past_limit) = self.admitted_choices(guards);
        if choices.len() > crate::INSTANCES {
            let taken = guards.iter().any(|asked| {
                asked.iter().all(|(candidate, guard)| {
                    self.guard_verdict(*candidate, guard, &Choice::new()) == Some(true)
                })
            });
            return (!taken).then_some(Unproved::PastLimit);
        }
        let refused = (choices.iter()).find_map(|choice| self.refusing(guards, choice))?;
        // A choice that fails may be one that the connected parameters exclude.
        Some(if past_limit {
            Unproved::PastLimit
        } else {
            Unproved::Refused(refused)
        })
    }

    /// GEN-3b.5, GEN-7b: the combinations to judge the call for, of what the body
    /// lists for each of its own parameters, and for the type of each field it
    /// loops over (GEN-10h), that the condition of one of `guards` turns on, and
    /// for those that its `requires` connects to them. True beside them where
    /// the connected ones are left out, having too many combinations.
    fn admitted_choices(&self, guards: &[Guards<'a>]) -> (Vec<Choice>, bool) {
        let program = self.env.program;
        let mut arguments = Vec::new();
        let mut types = Vec::new();
        for ((_, _, signature), guard) in guards.iter().flatten() {
            if let Guard::Condition {
                condition,
                generics,
                packs,
                ..
            } = guard
            {
                // GEN-13b: `type(n)` of a `const n: T` turns on T too.
                let read = self.related_parameters(
                    condition,
                    &signature.generics,
                    condition.generic_reads(program),
                );
                let reads = |slot: usize| read.contains(&signature.generics[slot].at);
                arguments.extend(
                    (generics.iter().enumerate())
                        .filter(|(slot, _)| reads(*slot))
                        .map(|(_, argument)| argument),
                );
                types.extend(
                    (packs.iter())
                        .filter(|pack| reads(pack.parameter))
                        .flat_map(|pack| &pack.types),
                );
            }
        }
        types.extend(arguments.iter().filter_map(|argument| match argument {
            Argument::Type(ty) => Some(ty),
            Argument::Constant(_) | Argument::NoResult => None,
        }));
        let own = self.stated_for();
        let values: Vec<_> = (own.iter().copied())
            .filter(|at| {
                (arguments.iter()).any(|argument| {
                    matches!(argument, Argument::Constant(value)
                        if value.value.names_one_of(&[*at]))
                })
            })
            .collect();
        let relevant: Vec<_> = (own.iter().copied())
            .filter(|at| values.contains(at) || types.iter().any(|ty| mentions(ty, &[*at])))
            .collect();
        let dependencies = self.stated_member_dependencies(&types, &values);
        let domains = self.finite_domains();
        let choices = self.call_trials(&domains, &relevant, &dependencies, &[]);
        (choices.trials, choices.past_limit)
    }

    /// The declarations that refuse the call for `choice`, one for each candidate:
    /// it, or the operator as that candidate takes the call. `None` where a
    /// candidate may take it.
    fn refusing<'g>(
        &mut self,
        guards: &'g [Guards<'a>],
        choice: &Choice,
    ) -> Option<Vec<(Candidate<'a>, &'g Guard)>> {
        let mut refused: Vec<(Candidate<'a>, &'g Guard)> = Vec::new();
        for asked in guards {
            let (candidate, guard) = (asked.iter()).find(|(candidate, guard)| {
                self.guard_verdict(*candidate, guard, choice) == Some(false)
            })?;
            let at = (candidate.0, candidate.1);
            if !refused.iter().any(|(one, _)| (one.0, one.1) == at) {
                refused.push((*candidate, guard));
            }
        }
        Some(refused)
    }

    /// GEN-13b, EXPR-5: the type of a value given for `const n: T` is T, which a
    /// literal does not say. So where `condition` asks for `type(n)` while T is
    /// not known, that type is unknown: the result has it by the position of n.
    /// The value stays for what compares it (GEN-3). Only where the query is
    /// inside another type, `list<type(n)>`, is the value in `generics` left open.
    fn open_value_types(
        &self,
        signature: &Signature,
        condition: &SourceUse,
        generics: &mut [Argument],
    ) -> Vec<(usize, Type)> {
        let queries: Vec<_> = (condition.operations())
            .filter_map(|node| Some((queried_option(&node)?, compared_query(&node))))
            .collect();
        let map: Vec<_> = (signature.generics.iter().zip(&*generics))
            .map(|(generic, argument)| (generic.at, argument))
            .collect();
        let open: Vec<_> = (signature.generics.iter().enumerate())
            .filter(|(_, generic)| {
                matches!(&generic.kind, GenericKind::Value(ty) if names_parameter(ty))
                    && queries.iter().any(|(name, _)| *name == generic.name)
                    && declared_value_type(self.env.program, generic, &map).is_none()
            })
            .collect();
        for (slot, generic) in &open {
            if (queries.iter()).any(|(name, compared)| *name == generic.name && !compared) {
                generics[*slot] = Argument::Constant(unsaid());
            }
        }
        (open.into_iter())
            .map(|(slot, _)| (slot, Type::Unknown))
            .collect()
    }

    /// Whether `guard`, of a declaration, takes the call for `choice`, whatever
    /// the entries are. GEN-3: a type of the body that the condition turns on, and
    /// that `choice` does not give, leaves it untold.
    fn guard_verdict(
        &mut self,
        (module, declaration, signature): Candidate<'a>,
        guard: &Guard,
        choice: &Choice,
    ) -> Option<bool> {
        let Guard::Condition {
            condition,
            laws,
            generics,
            packs,
            ..
        } = guard
        else {
            return Some(false);
        };
        let callee = (module, declaration);
        let (mut generics, packs) = with_choice((generics, packs), choice);
        let types = self.open_value_types(signature, condition, &mut generics);
        self.consistent_laws(
            callee,
            laws,
            |typer, laws| {
                let known = (&generics[..], &packs[..]);
                if typer.condition_refuses(callee, known, (laws, &types), condition) {
                    return Some(Some(false));
                }
                // An entry may still give a quantifier what it lacks here.
                let facts = (laws, &[][..]);
                let types = (None, &types[..]);
                let holds = typer.condition_part_with_reads(callee, known, facts, condition, types);
                Some(holds.filter(|holds| *holds))
            },
            |verdict| *verdict,
        )
        .flatten()
    }
}

/// GEN-3: whether the query `type(n)` is itself an operand of an equality, or
/// what a membership looks for.
fn compared_query(query: &SourceUse) -> bool {
    let Some(relation) = query.parent() else {
        return false;
    };
    let is_query = |operand: &SourceUse| operand.ungrouped().used.term == query.used.term;
    match (relation.predicate(), relation.predicate_pair()) {
        (Some(Predicate::Equal | Predicate::NotEqual), Some((left, right))) => {
            is_query(&left) || is_query(&right)
        }
        (Some(Predicate::Membership), Some((sought, _))) => is_query(&sought),
        _ => false,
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

/// The generic parameters of `signature` that `ty` names.
fn read_by(signature: &Signature, ty: &Type) -> Vec<Location> {
    (signature.generics.iter())
        .map(|generic| generic.at)
        .filter(|at| mentions(ty, &[*at]))
        .collect()
}

/// `written`, by the position of the generic parameter each is for.
fn by_slot(signature: &Signature, written: &[(usize, Argument)]) -> Vec<Option<Argument>> {
    let mut found = vec![None; signature.generics.len()];
    for (slot, argument) in written {
        found[*slot] = Some(argument.clone());
    }
    found
}

/// What is `found` of each generic parameter that is no pack, with its position.
/// What a pack holds is for the entries to say.
fn ordinary_bindings(
    signature: &Signature,
    found: Vec<Option<Argument>>,
) -> Vec<(usize, Argument)> {
    (signature.generics.iter().zip(found).enumerate())
        .filter(|(_, (generic, _))| !matches!(generic.kind, GenericKind::Pack { .. }))
        .filter_map(|(slot, (_, found))| Some((slot, found?)))
        .collect()
}
