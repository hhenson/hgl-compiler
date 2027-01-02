//! What a callee requires of a call that gives a pack on (GEN-7c). The call
//! waits for the pack's entries (FN-19): which parameter each is bound to,
//! and whether it fits. What the callee's `requires` asks does not wait: the
//! body states enough where it is declared, or the call rejects there.
//!
//! [`crate::values::calls`] asks this for each call it leaves to the instances.

use crate::Module;
use crate::body::terms::Predicate;
use crate::body::{Site, TokenSite};
use crate::declared::{expand_pattern, names_parameter, substitute_with_members};
use crate::hir::{Expr, PackKey, TypePackArgument};
use crate::laws::Law;
use crate::program::{KeyReadings, LocalKind, Role};
use crate::types::{
    Argument, CallArguments, Constant, ConstantValue, Detail, GenericKind, Pack, Signature, Type,
};
use crate::values::dependent_packs::{
    WrittenEntries, dependent_slot, given_generic, names_pack, pack_and_callback, reflect,
    reflected_argument,
};
use crate::values::fit::whole;
use crate::values::inference::{mentions, unsaid};
use crate::values::law_calls::{unstated_note, verdicts};
use crate::values::modes::Modes;
use crate::values::operands::{DeclarationOperands, SourceOperands, generic_default};
use crate::values::pack_entries::{pack_operand, spread_operands};
use crate::values::pack_lengths::{indexed_member, keyed_by_name};
use crate::values::quantifiers::positive_anys;
use crate::values::read_state::BoundPack;
use crate::values::requirements::{
    LawAnswer, conjoined_terms, declared_at, only_names, without_empty,
};
use crate::values::shared_packs::waiting_for_part;
use crate::values::slots::Takes;
use crate::values::unification::{infer, infer_from_place, type_pack};
use crate::values::{SourceUse, Typer};
use hgl_diagnostics::Location;
use std::collections::HashSet;

/// What the call says of the callee before the pack's entries are known.
pub(super) struct Pending {
    pub(super) generics: Vec<Argument>,
    pub(super) type_packs: Vec<TypePackArgument>,
    /// The generic parameters of the callee it leaves unsaid.
    pub(super) open: Vec<Location>,
    /// A positional pack guaranteed an entry after filling fixed inputs.
    pub(super) nonempty_tail: Option<usize>,
    /// Which it leaves to a default that asks a law of the body's own function,
    /// which the body does not state, by position.
    pub(super) unstated: Vec<usize>,
    /// What is found of each generic parameter, and what is left for it.
    pub(super) found: Vec<Option<Argument>>,
    pub(super) unwritten: Unwritten,
}

/// What a call leaves out of the callee's generic parameters (GEN-2d).
pub(super) struct Unwritten {
    /// The default of each that nothing else can say.
    pub(super) defaults: Vec<Option<Constant>>,
    /// Those that an entry, an argument or the place may still say.
    pub(super) awaited: HashSet<Location>,
    /// Those that only a witness among the entries can bind (GEN-10b).
    pub(super) witnessed: Vec<usize>,
}

/// The call whose `requires` is judged, and what is known of the laws it asks.
pub(super) struct Asked<'q> {
    pub(super) at: Location,
    pub(super) callee: (usize, usize),
    pub(super) signature: &'q Signature,
    pub(super) condition: &'q SourceUse,
    pub(super) laws: Vec<LawAnswer>,
    /// Those of a function that the call does not settle, the instance's.
    pub(super) unread: Vec<Site>,
}

/// The arguments that `found` gives, with an unknown one for each generic
/// parameter it has none for, and those parameters. A pack is said by `packs`.
pub(super) fn said(
    signature: &Signature,
    found: &[Option<Argument>],
    packs: &[TypePackArgument],
) -> (Vec<Argument>, Vec<Location>) {
    let mut open = Vec::new();
    let arguments = (signature.generics.iter().zip(found).enumerate())
        .map(|(slot, (generic, found))| {
            let said = match found {
                _ if matches!(generic.kind, GenericKind::Pack { .. }) => {
                    packs.iter().any(|pack| pack.parameter == slot)
                }
                Some(Argument::Type(ty)) => whole(ty),
                Some(Argument::Constant(constant)) => {
                    !crate::constant::contains_unknown(&constant.value)
                }
                Some(Argument::NoResult) => true,
                None => false,
            };
            if !said {
                open.push(generic.at);
            }
            found.clone().unwrap_or_else(|| match generic.kind {
                GenericKind::Value(_) => Argument::Constant(unsaid()),
                _ => Argument::Type(Type::Unknown),
            })
        })
        .collect();
    (arguments, open)
}

/// GEN-8b: each argument in `given`, those the call writes after the name, with
/// the generic parameter of `signature` that it is for. A named pack takes no
/// written argument, and another pack takes every one from its place on.
pub(super) fn explicit_slots(
    signature: &Signature,
    given: Option<&CallArguments>,
) -> Vec<(usize, Argument)> {
    let explicit = given.into_iter().flat_map(|given| &given.arguments);
    (signature.written_generics().into_iter())
        .take_while(|&slot| !matches!(signature.generics[slot].kind, GenericKind::Pack { .. }))
        .zip(explicit)
        .map(|(slot, (_, argument))| (slot, argument.clone()))
        .collect()
}

/// One pack of the body, given on whole.
struct GivenOn {
    kind: Pack,
    /// The source pack and the type repeated for its entries (GEN-10).
    types: Option<(Location, Type)>,
}

/// How many entries of the packs a call gives on are told apart, as many as the
/// other readers of a pack do. A body may state any width (GEN-10), and each
/// entry is a type here.
const ENTRIES: usize = crate::INSTANCES;

/// What a call writes for one parameter of its callee.
pub(super) enum WrittenInput {
    /// The body's own function parameter, whose laws the body states or not.
    Own(usize),
    /// Another value, as the call reads it.
    Value(Box<Expr>),
}

/// FN-19b, GEN-17a: append the body's packs after the fixed entries.
/// Keep the reflection that distinguishes fixed callback inputs from
/// written arguments whose positions still await binding.
fn given_pack(
    mut pack: TypePackArgument,
    sources: Vec<(Location, Type)>,
    named: bool,
) -> TypePackArgument {
    for (at, marker) in sources {
        pack.tuple_sources.push(at);
        pack.keys.push(PackKey::Position(pack.types.len()));
        pack.types.push(marker);
    }
    pack.forwarded_from = pack.tuple_sources.first().copied();
    pack.key_source = pack
        .forwarded_from
        .filter(|_| named && pack.tuple_sources.len() == 1);
    pack
}

impl Typer<'_> {
    /// GEN-7c, GEN-18b, FN-19b: the `requires` of `callee`, named `name`, at a
    /// call whose arguments `list` give a pack of the body on, and the laws its
    /// defaults ask.
    pub(in crate::values) fn pending_call_requires(
        &mut self,
        name: &TokenSite,
        callee: (usize, usize),
        list: &SourceUse,
        (given, expected): (Option<&CallArguments>, Option<&Type>),
    ) {
        let program = self.env.program;
        let unit = &program.modules[callee.0];
        let Detail::Callable(signature) = &unit.details[callee.1] else {
            return;
        };
        let declared = &unit.declarations[callee.1];
        let condition = declared.requirement(program);
        let default = |index: usize| {
            let generic = &signature.generics[index];
            Some((generic, generic_default(program, declared, generic)?))
        };
        if condition.is_none() && (0..signature.generics.len()).all(|one| default(one).is_none()) {
            return;
        }
        let at = list.at();
        let entries = self.written_entries(unit, signature, list);
        let inputs: Vec<_> = (entries.inputs.iter())
            .map(|value| self.written_input(value.as_ref()?))
            .collect();
        let call = self.pending_arguments(
            (callee, signature),
            list,
            (&entries, &inputs),
            (explicit_slots(signature, given), expected),
        );
        // GEN-18b, condition 5: no entry gives such a law a value.
        if !call.unstated.is_empty() {
            let left: Vec<_> = call
                .unstated
                .iter()
                .filter_map(|&one| default(one))
                .collect();
            let names: Vec<_> = left
                .iter()
                .map(|(generic, _)| generic.name.as_str())
                .collect();
            let notes = left
                .iter()
                .map(|(generic, law)| unstated_note(&generic.name, law));
            self.report_unresolved(name, &names, notes.collect());
            return;
        }
        let Some(condition) = condition else {
            return;
        };
        let laws = verdicts(&condition, &|node| {
            self.law_answer(callee, signature, node, &|typer, slot, law| {
                typer.pending_law(law, inputs[slot].as_ref())
            })
        });
        // A law of a function that the call does not settle here is the
        // instance's to read.
        let unread: Vec<_> = verdicts(&condition, &|node| {
            self.law_answer(callee, signature, node, &|_, slot, _| {
                Some(matches!(inputs[slot], Some(WrittenInput::Own(_))))
            })
        })
        .into_iter()
        .zip(&laws)
        .filter(|((_, own), (_, answer))| *own == Some(false) && answer.is_none())
        .map(|((site, _), _)| site)
        .collect();
        let asked = Asked {
            at,
            callee,
            signature,
            condition: &condition,
            laws,
            unread,
        };
        if call.unwritten.witnessed.is_empty() {
            self.judge_pending(&asked, (&call.generics, &call.type_packs, &call.open), &[]);
        } else {
            self.judge_witnessed(&asked, &call);
        }
    }

    /// TYPE-25.7, FN-19: records what a call whose arguments `list` give a pack
    /// of the body on says of each type parameter of `callee`, whose body can have
    /// it in a key where its signature does not. An instance reads the call with
    /// its own types, where a `list<K>` has the parts of the key `K` no longer
    /// ([`crate::Program::defer_keys`]).
    /// Nothing it reports is kept. What the calls among its arguments say of
    /// their own callees is, unless the call has `read` those for good.
    pub(in crate::values) fn record_deferred_keys(
        &mut self,
        callee: (usize, usize),
        list: &SourceUse,
        place: (Option<&CallArguments>, Option<&Type>),
        read: bool,
    ) {
        let program = self.env.program;
        let unit = &program.modules[callee.0];
        let Detail::Callable(signature) = &unit.details[callee.1] else {
            return;
        };
        let Some(owner) = self.env.declaration.owner else {
            return;
        };
        if !self.declares_keys() {
            return;
        }
        let slots: Vec<_> = (0..signature.generics.len())
            .filter(|&slot| {
                let kind = &signature.generics[slot].kind;
                matches!(kind, GenericKind::Plain | GenericKind::Type)
            })
            .collect();
        if slots.is_empty() {
            if !read {
                self.record_argument_keys(list);
            }
            return;
        }
        let mark = self.mark();
        let entries = self.written_entries(unit, signature, list);
        let mut nested = KeyReadings::new();
        let mut inputs = Vec::new();
        for value in &entries.inputs {
            inputs.push(value.as_ref().and_then(|value| {
                let (input, keys) = self.read_input(value)?;
                nested.extend(keys);
                Some(input)
            }));
        }
        // An entry left for a pack says nothing of `slots`, but holds calls too.
        let named = entries.named_left.iter().map(|(_, value)| value);
        for value in named.chain(&entries.positional_left).filter(|_| !read) {
            nested.extend(
                self.read_input(value)
                    .into_iter()
                    .flat_map(|(_, keys)| keys),
            );
        }
        let place = (explicit_slots(signature, place.0), place.1);
        let call = self.pending_arguments((callee, signature), list, (&entries, &inputs), place);
        self.take_back(mark, false);
        let found: Vec<_> = slots
            .into_iter()
            .filter_map(|slot| match &call.found[slot] {
                Some(Argument::Type(ty)) if names_parameter(ty) => {
                    Some((signature.generics[slot].at, ty.clone()))
                }
                _ => None,
            })
            .collect();
        if !read {
            self.keep_keys(nested);
        }
        // A reading that finds none is recorded too: a pass over another field
        // can give the callee a type that has no parameter.
        program.defer_keys(owner, list.at(), found);
    }

    /// TYPE-25.7, FN-19: records what the deferred calls among the arguments
    /// `list` say of their callees, for a call that waits for a pack and is not
    /// itself recorded. It reads its arguments only for a trial.
    pub(in crate::values) fn record_argument_keys(&mut self, list: &SourceUse) {
        if !self.declares_keys() {
            return;
        }
        for (_, _, value) in self.call_entries(list) {
            if let Some((_, keys)) = self.read_input(&value) {
                self.keep_keys(keys);
            }
        }
    }

    /// Whether what a deferred call says of a key is the declaration's to record.
    /// An instance reads its own types, and says nothing of the declaration.
    fn declares_keys(&self) -> bool {
        !self.env.signature.generics.is_empty() && self.env.instance().is_empty()
    }

    /// Records `keys` again, which a reading that was taken back made.
    fn keep_keys(&self, keys: KeyReadings) {
        if let Some(owner) = self.env.declaration.owner {
            for (at, keys) in keys {
                self.env.program.defer_keys(owner, at, keys);
            }
        }
    }

    /// GEN-7c: judges each conjunct by what it names. One of a parameter in
    /// `open`, which only an entry can say, is the instance's. One of a parameter
    /// in `searched`, some of `open`, is not judged yet.
    pub(super) fn judge_pending(
        &mut self,
        asked: &Asked<'_>,
        (generics, packs, open): (&[Argument], &[TypePackArgument], &[Location]),
        searched: &[Location],
    ) {
        let program = self.env.program;
        let (at, callee) = (asked.at, asked.callee);
        let mut left = Vec::new();
        conjoined_terms(
            asked.condition,
            &|term| term.predicate() != Some(Predicate::And),
            &mut left,
        );
        left.retain(|part| {
            (part.generic_reads(program)).any(|at| open.contains(&at))
                || part
                    .operations()
                    .any(|node| asked.unread.contains(&node.site()))
        });
        // GEN-10a: an `any` has no witness in an empty pack, whatever it binds.
        let empty = |at| self.given_pack(at).fewest == 0;
        let emptied: Vec<_> = (packs.iter())
            .map(|pack| without_empty(pack, &empty).unwrap_or_else(|| pack.clone()))
            .collect();
        for part in &left {
            if (part.generic_reads(program)).any(|at| searched.contains(&at)) {
                continue;
            }
            // GEN-3: what is false whatever the entries are.
            if self.condition_refuses(callee, (generics, packs), (&asked.laws, &[]), part) {
                self.reject_unmet(at, callee, (generics, packs), asked.condition);
                return;
            }
            let laws = (&asked.laws[..], &[][..]);
            if self.condition_part_holds(callee, (generics, &emptied), laws, part) == Some(false) {
                let why = "a pack that this call gives on may have no entry";
                self.reject_untold(at, callee, (generics, packs), (asked.condition, why));
                return;
            }
        }
        let laws: Vec<_> = (asked.laws.iter().copied())
            .filter(|(site, _)| !asked.unread.contains(site))
            .collect();
        self.leaving_to_instance(left.iter().map(SourceUse::site).collect(), |typer| {
            typer.pack_requires_met_with_laws(at, callee, generics, packs, &laws);
        });
    }

    /// What `value`, written for a parameter, is. Nothing it reports is kept:
    /// the call has read its arguments already.
    pub(super) fn written_input(&mut self, value: &SourceUse) -> Option<WrittenInput> {
        self.read_input(value).map(|(input, _)| input)
    }

    /// [`Typer::written_input`], with what the deferred calls in `value` say of
    /// the keys they pass on, which is taken back with the reading.
    fn read_input(&mut self, value: &SourceUse) -> Option<(WrittenInput, KeyReadings)> {
        if let Some(local) = self.source_local(&value.ungrouped())
            && matches!(self.flow.locals()[local].ty, Type::Function(_))
            && (self.env.signature.parameters.get(local))
                .is_some_and(|parameter| parameter.at == self.flow.locals()[local].at)
        {
            return Some((WrittenInput::Own(local), KeyReadings::new()));
        }
        let mark = self.mark();
        let before = self.deferred_key_mark();
        // EXPR-34, CTRL-16: this trial judges no test, and no branch that one
        // selects. Where the call leaves its arguments unread, an instance does.
        let tests = (value.operations())
            .any(|part| matches!(part.predicate(), Some(Predicate::Is | Predicate::Cast)));
        let read = self.with_position(Modes::JUDGING_NOTHING, tests, |typer| {
            typer.read_source(value, None)
        });
        let keys = (self.env.declaration.owner).map_or_else(KeyReadings::new, |owner| {
            let program = self.env.program;
            let mut keys = program.deferred_keys_since(owner, before);
            // TYPE-25.7: rollback also drops the ordinary calls in this
            // argument. Save their generic readings alongside deferred ones.
            if self.declares_keys() {
                read.walk(&mut |value| {
                    crate::instance_set::visit_anonymous_bodies(value, &mut |call| {
                        if let Some(arguments) = super::call_key_arguments(program, call) {
                            keys.push((
                                call.at,
                                arguments
                                    .filter(|(_, ty)| names_parameter(ty))
                                    .map(|(at, ty)| (at, ty.clone()))
                                    .collect(),
                            ));
                        }
                    })
                });
            }
            keys
        });
        self.take_back(mark, false);
        Some((WrittenInput::Value(Box::new(read)), keys))
    }

    /// GEN-18b: what is known of `law` of the function `input`.
    pub(super) fn pending_law(&self, law: Law, input: Option<&WrittenInput>) -> Option<bool> {
        match input? {
            WrittenInput::Own(parameter) => self.stated_law(law, *parameter),
            WrittenInput::Value(value) => self.law_value(law, value),
        }
    }

    /// GEN-2: what the call says of each generic parameter: what it writes
    /// after the name, the place of its result, its written arguments, then
    /// the packs it gives on.
    pub(super) fn pending_arguments(
        &mut self,
        (callee, signature): ((usize, usize), &Signature),
        list: &SourceUse,
        (entries, inputs): (&WrittenEntries, &[Option<WrittenInput>]),
        (written, expected): (Vec<(usize, Argument)>, Option<&Type>),
    ) -> Pending {
        let generics = &signature.generics;
        let mut found: Vec<Option<Argument>> = vec![None; generics.len()];
        for (slot, argument) in written {
            found[slot] = Some(argument);
        }
        let unit = &self.env.program.modules[callee.0];
        let braces_only = pack_and_callback(unit, signature).is_some();
        for (brace, name, value) in self.call_entries(list) {
            let slot = name.as_ref().and_then(|name| {
                given_generic(signature, (brace, name.text.as_ref()), braces_only)
            });
            let Some(slot) = slot else { continue };
            let expected = match &generics[slot].kind {
                GenericKind::Value(ty) if !names_parameter(ty) => Some(ty),
                _ => None,
            };
            if let Ok(constant) = self.source_constant(&value, expected) {
                found[slot] = Some(Argument::Constant(Constant {
                    text: value.ungrouped().text().to_string(),
                    value: constant,
                }));
            }
        }
        if let Some((result, expected)) = signature.result.as_ref().zip(expected) {
            infer_from_place(result, expected, false, generics, &mut found);
        }
        let mut packs: Vec<Option<TypePackArgument>> = vec![None; generics.len()];
        let inputs_of = |signature: &'_ Signature, pack| {
            names_pack(signature.parameters.iter().map(|one| &one.ty), pack)
        };
        for (index, (parameter, input)) in signature.parameters.iter().zip(inputs).enumerate() {
            // FN-17: a bare function name may need its template before
            // it has a function type. Keep only the speculative reading.
            let callback;
            let input = if let Some(WrittenInput::Value(value)) = input
                && !matches!(value.ty, Type::Function(_))
                && matches!(&parameter.ty, Type::Function(template) if template.named_pack.is_some())
                && let Some(source) = &entries.inputs[index]
                && let Type::Function(template) =
                    self.callback_template(&parameter.ty, generics, &found)
            {
                let mark = self.mark();
                callback = Some(WrittenInput::Value(Box::new(
                    self.function_argument(source, &template),
                )));
                self.take_back(mark, false);
                &callback
            } else {
                input
            };
            let ty = match input {
                Some(WrittenInput::Own(local)) => &self.flow.locals()[*local].ty,
                Some(WrittenInput::Value(value)) => &value.ty,
                None => continue,
            };
            infer(&parameter.ty, ty, generics, &mut found);
            // GEN-17, FN-19b: a concrete callback already gives all its
            // fixed inputs, even while the forwarded arguments are pending.
            if let (Type::Function(template), Type::Function(actual)) = (&parameter.ty, ty)
                && let Some(pack) = &template.named_pack
                && actual.named_pack.is_none()
                && actual
                    .ordinary_parameters()
                    .all(|p| p.declared().is_none_or(|p| p.pack.is_none()) && whole(p.ty()))
                && let Some(slot) = generics.iter().position(|generic| generic.at == pack.at)
            {
                packs[slot].get_or_insert_with(|| {
                    reflected_argument(slot, template, ty, reflect(template, ty))
                });
            }
            // GEN-17: a function parameter of the body reflects its pack.
            if let (Type::Function(template), Type::Function(actual)) = (&parameter.ty, ty)
                && let (Some(pack), Some(source)) = (&template.named_pack, &actual.named_pack)
                && template.ordinary_parameters().count() <= actual.ordinary_parameters().count()
                && actual.ordinary_parameters().all(|p| whole(p.ty()))
                && let Some(slot) = generics.iter().position(|generic| generic.at == pack.at)
            {
                // GEN-17a: of several functions that read a pack the first
                // names its entries, in the callee and in the body.
                let own = self.env.signature;
                let named = matches!(input, Some(WrittenInput::Own(local))
                    if inputs_of(own, source.at) == Some(*local)
                        && !own.parameters[*local].has_default)
                    && inputs_of(signature, pack.at) == Some(index);
                packs[slot].get_or_insert_with(|| {
                    // GEN-17: only the fixed inputs consumed by the template
                    // disappear. The remaining ones precede the caller's pack.
                    let prefix = reflected_argument(slot, template, ty, reflect(template, ty));
                    let marker = Type::Parameter {
                        at: source.at,
                        name: source.name.clone(),
                    };
                    given_pack(prefix, vec![(source.at, marker)], named)
                });
            }
        }
        let role = unit.declarations[callee.1].kind.role();
        let nonempty_tail = self.bind_given_packs(
            (unit, signature, role),
            list,
            entries,
            (&mut found, &mut packs),
        );
        let reached = self.reached(signature, list, (entries, inputs), expected);
        let (unwritten, unstated) =
            self.settle_unwritten((callee, signature), inputs, reached, (&mut found, &packs));
        let type_packs: Vec<_> = packs.into_iter().flatten().collect();
        let (generics, open) = said(signature, &found, &type_packs);
        Pending {
            generics,
            type_packs,
            open,
            nonempty_tail,
            unstated,
            found,
            unwritten,
        }
    }

    /// GEN-8d: the types of the callee whose parts the call may still learn: of
    /// a parameter that an entry can reach, of an argument that waits for an
    /// instance, and of the result where its place settles late.
    fn reached<'s>(
        &self,
        signature: &'s Signature,
        list: &SourceUse,
        (entries, inputs): (&WrittenEntries, &[Option<WrittenInput>]),
        expected: Option<&Type>,
    ) -> Vec<&'s Type> {
        let kinds: Vec<_> = spread_operands(list)
            .map(|spread| {
                let local = self.source_local(&spread.ungrouped())?;
                self.parameter_pack(self.pack_origin(local))?.pack
            })
            .collect();
        // A pack the body made may hold either kind, and all that follows the
        // function a pack is declared for goes to that pack (FN-18).
        let gives = |kind: Pack| {
            entries.functions_own || kinds.iter().any(|one| one.is_none_or(|one| one == kind))
        };
        let parameters = (signature.parameters.iter().zip(inputs))
            .filter(|(parameter, input)| match (parameter.pack, input) {
                (Some(Pack::Named), _) => gives(Pack::Named) || !entries.named_left.is_empty(),
                (Some(Pack::Positional), _) => {
                    gives(Pack::Positional) || !entries.positional_left.is_empty()
                }
                (None, Some(WrittenInput::Own(_))) => false,
                (None, Some(WrittenInput::Value(value))) => {
                    !self.env.signature.generics.is_empty() && waiting_for_part(self, value)
                }
                (None, None) => !entries.functions_own && !parameter.configuration,
            })
            .map(|(parameter, _)| &parameter.ty);
        let late = expected.is_some_and(|place| self.place_settles_late(place));
        parameters
            .chain(signature.result.iter().filter(|_| late))
            .collect()
    }

    /// GEN-2d: gives what the call leaves out its binding by the `requires`, or
    /// else its default. What an entry, the place of the result or a witness
    /// among the entries may still say is left open. Gives that, and those left
    /// to a law that the body does not state. `reached` has the types that the
    /// call may still learn a part of ([`Self::reached`]).
    fn settle_unwritten(
        &self,
        (callee, signature): ((usize, usize), &Signature),
        inputs: &[Option<WrittenInput>],
        reached: Vec<&Type>,
        (found, packs): (&mut [Option<Argument>], &[Option<TypePackArgument>]),
    ) -> (Unwritten, Vec<usize>) {
        let program = self.env.program;
        let declared = &program.modules[callee.0].declarations[callee.1];
        let generics = &signature.generics;
        let is_pack = |slot: usize| matches!(generics[slot].kind, GenericKind::Pack { .. });
        let bound: Vec<_> = (found.iter().zip(packs))
            .map(|(found, pack)| found.is_some() || pack.is_some())
            .collect();
        // A pack that holds one of the body's is known, but not its entries.
        let fixed: Vec<_> = (found.iter().zip(packs))
            .map(|(found, pack)| match pack {
                Some(pack) => pack.forwarded_from.is_none(),
                None => found.is_some(),
            })
            .collect();
        let mut known: Vec<_> = packs.iter().flatten().cloned().collect();
        // GEN-17a: which name an entry of a pack given on has is not known, but
        // that it is one, which no `i64` parameter takes and a `str` may.
        for pack in &mut known {
            if only_names(program, generics[pack.parameter].at) {
                // GEN-10b, GEN-17a: expose the representative name only to
                // binding_sources. The original pack keeps its unknown keys.
                pack.key_source = None;
                for key in &mut pack.keys {
                    if matches!(key, PackKey::Position(_)) {
                        *key = PackKey::Name(String::new());
                    }
                }
            }
        }
        // GEN-3c, GEN-10b: an equality binds one side by the other, and an `any`
        // of one, or of a set of types, by its witness. No other form binds.
        let sources = self.binding_sources(declared, generics, (&bound, &fixed), found, &known);
        // What an entry, an argument or the place may give, and what that and
        // the known inputs may bind in turn.
        let direct: Vec<_> = (0..generics.len())
            .map(|slot| {
                let named = || reached.iter().any(|ty| mentions(ty, &[generics[slot].at]));
                !bound[slot] && (is_pack(slot) || named())
            })
            .collect();
        let mut possible: Vec<_> = (0..generics.len())
            .map(|slot| bound[slot] || direct[slot])
            .collect();
        let mut waits: Vec<_> = (0..generics.len())
            .map(|slot| direct[slot] || is_pack(slot) && !fixed[slot])
            .collect();
        loop {
            let next = sources
                .iter()
                .find(|(slot, needs)| !possible[*slot] && needs.iter().all(|&need| possible[need]));
            let Some((slot, needs)) = next else { break };
            possible[*slot] = true;
            waits[*slot] = needs.iter().any(|&need| waits[need]);
        }
        let of = |slots: &dyn Fn(usize) -> bool| -> HashSet<Location> {
            (0..generics.len())
                .filter(|&slot| slots(slot))
                .map(|slot| generics[slot].at)
                .collect()
        };
        let awaited = of(&|slot| waits[slot] && !bound[slot]);
        // GEN-10b: what each `any` that can bind names, where no entry of
        // another place has a say in it.
        let anys: Vec<Vec<Location>> = (positive_anys(program, declared).iter())
            .map(|any| any.generic_reads(program).collect())
            .filter(|reads: &Vec<_>| {
                !(0..generics.len()).any(|slot| {
                    direct[slot] && !is_pack(slot) && reads.contains(&generics[slot].at)
                })
            })
            .collect();
        let defaults: Vec<_> = (generics.iter().zip(&*found))
            .map(|(generic, found)| {
                let left = found.is_none() && !awaited.contains(&generic.at);
                left.then(|| self.default_constant(declared, generic))?
            })
            .collect();
        let settle = |found: &mut [Option<Argument>]| {
            self.settle_omitted(declared, generics, &[], (&defaults, &awaited), found)
        };
        let omitted = settle(found);
        self.apply_law_defaults(
            callee,
            signature,
            &omitted.defaults(),
            found,
            &|typer, slot, law| typer.pending_law(law, inputs[slot].as_ref()),
        );
        let own = |slot: usize| matches!(inputs[slot], Some(WrittenInput::Own(_)));
        let unstated = (omitted.defaults().into_iter())
            .filter(|&index| {
                self.law_default_unstated(callee, signature, index, &own, &|typer, slot, law| {
                    typer.pending_law(law, inputs[slot].as_ref())
                })
            })
            .collect();
        // GEN-18: a law that is known now may complete what waited for it.
        for (value, &resolved) in found.iter_mut().zip(&omitted.resolved) {
            if resolved
                && matches!(value, Some(Argument::Constant(constant))
                    if crate::constant::contains_unknown(&constant.value))
            {
                *value = None;
            }
        }
        settle(found);
        let unwritten = Unwritten {
            awaited: of(&|slot| direct[slot]),
            witnessed: (0..generics.len())
                .filter(|&slot| {
                    let named = || anys.iter().any(|reads| reads.contains(&generics[slot].at));
                    found[slot].is_none() && !bound[slot] && !direct[slot] && named()
                })
                .collect(),
            defaults,
        };
        (unwritten, unstated)
    }

    /// FN-19: a let retains the same comprehension through further aliases.
    fn spread_for_requires(&mut self, spread: &SourceUse, dependent: bool) -> Option<GivenOn> {
        if spread.pack_comprehension() {
            return self.pending_comprehension(spread, dependent);
        }
        let local = self.pack_origin(self.source_local(spread)?);
        if let Some(BoundPack::Deferred(Some(node))) = self.flow.bound_packs().get(&local) {
            let node = node.clone();
            return self.pending_comprehension(&node, dependent);
        }
        let parameter = self.parameter_pack(local)?;
        let own = &self.env.signature.generics;
        // GEN-7c, FN-19b: a reread without pack inputs still needs the
        // declared width to determine which entries reach the callee's pack.
        let source = type_pack(parameter, own)
            .map(|slot| &own[slot])
            .or_else(|| self.declared_type_pack(local));
        let types = source.map(|generic| {
            (
                generic.at,
                Type::Parameter {
                    at: generic.at,
                    name: generic.name.clone(),
                },
            )
        });
        Some(GivenOn {
            kind: parameter.pack?,
            types,
        })
    }

    /// GEN-7c, FN-19: read an unconditional pass with a symbolic key. A
    /// requirement over the resulting pack can be stated over its source,
    /// replacing each entry by the pass's result type. A guard can remove
    /// keys, so it cannot use this one-to-one expansion.
    fn pending_comprehension(&mut self, node: &SourceUse, dependent: bool) -> Option<GivenOn> {
        let entry = node.iteration_body()?.ungrouped();
        if entry.conditional() {
            return None;
        }
        let domain = pack_operand(&node.iteration_domain()?)?;
        let program = self.env.program;
        let pack = declared_at(program, &domain)?;
        // FN-8b: the dependent pack takes the entire view, including
        // positions. Elsewhere mixed keys need the instance to split them.
        let kind = if !keyed_by_name(program, pack) {
            Pack::Positional
        } else if dependent || only_names(program, pack) {
            Pack::Named
        } else {
            // A reflected pack can have both names and positions.
            return None;
        };
        let name = node.name()?;
        let key = Location::new(self.env.file, name.span);
        let mark = self.mark();
        self.declare(&name.text, key, LocalKind::Iteration, Type::Unknown, true);
        self.flow.bind_symbolic_key(key, pack);
        let ty = self.with_position(Modes::NAMING_TESTS, true, |typer| {
            typer.read_source(&entry, None).ty
        });
        if !self.take_back(mark, false) {
            return None;
        }
        let pattern = substitute_with_members(
            &ty,
            &[],
            &|at, name, index| {
                (at == pack
                    && matches!(index.value, ConstantValue::Parameter { at, .. } if at == key))
                .then(|| Type::Parameter {
                    at,
                    name: name.to_owned(),
                })
            },
            1,
        );
        if !whole(&pattern)
            || mentions(&pattern, &[key])
            || pattern.any_part(
                &|part| {
                    matches!(part, Type::PackMember { key, .. }
                    if !matches!(key.value, ConstantValue::Int(_) | ConstantValue::Str(_)))
                },
                &|_| false,
            )
        {
            return None;
        }
        let marker = if matches!(pattern, Type::Parameter { at, .. } if at == pack) {
            pattern
        } else {
            Type::Expansion {
                pack,
                pattern: Box::new(pattern),
            }
        };
        Some(GivenOn {
            kind,
            types: Some((pack, marker)),
        })
    }

    /// FN-19b: a pack given on fills the fixed parameters the call leaves,
    /// then the pack of its own kind, after the entries that the call writes.
    fn bind_given_packs(
        &mut self,
        (unit, signature, role): (&Module, &Signature, Option<Role>),
        list: &SourceUse,
        entries: &WrittenEntries,
        (found, packs): (&mut [Option<Argument>], &mut [Option<TypePackArgument>]),
    ) -> Option<usize> {
        let mut nonempty_tail = None;
        let generics = &signature.generics;
        let spreads: Vec<_> = spread_operands(list)
            .map(|spread| self.spread_for_requires(&spread.ungrouped(), entries.functions_own))
            .collect::<Option<_>>()?;
        let dependent = dependent_slot(unit, signature);
        let listed = matches!(role, Some(Role::Value));
        let in_order = self.entries_in_order(&spreads);
        // Whether an entry may have gone to a fixed parameter.
        let mut fills = false;
        // How many fixed parameters have been left to the packs so far.
        let mut position: i64 = 0;
        for (index, (parameter, value)) in
            (signature.parameters.iter().zip(&entries.inputs)).enumerate()
        {
            let Some(kind) = parameter.pack else {
                if value.is_some() || parameter.configuration || entries.functions_own {
                    continue;
                }
                fills = true;
                // GEN-17: the entry's type is the pack's, under its key.
                position += 1;
                let (source, key) = match &spreads[..] {
                    [source] if source.kind == Pack::Positional => {
                        (source, ConstantValue::Int(position - 1))
                    }
                    [source] => (source, ConstantValue::Str(parameter.name.clone())),
                    _ => continue,
                };
                if parameter.has_default {
                    continue;
                }
                if let Some(types) = &source.types {
                    let named = keyed_by_name(self.env.program, types.0);
                    let ty = entry_type(types, key, named);
                    infer(&parameter.ty, &ty, generics, found);
                }
                continue;
            };
            let Some(slot) = type_pack(parameter, generics) else {
                continue;
            };
            let named = kind == Pack::Named;
            // FN-18: the pack of a function takes entries with no name too. Which
            // of its inputs each is only the function says.
            let all = dependent == Some(index);
            // FN-19b: a pack given on whose entries are of the other kind has
            // none for this one, whatever the fixed parameters took of it.
            if fills && (all || spreads.iter().any(|spread| spread.kind == kind)) {
                // Those left are known where their number is. A call that
                // leaves a fixed parameter writes no argument by position.
                if let Some(rest) = (in_order.as_ref().filter(|_| !all && !named))
                    .and_then(|entries| entries.get(position as usize..))
                {
                    packs[slot] = Some(TypePackArgument::positional(slot, rest.to_vec()));
                } else if !all
                    && !named
                    && let [
                        GivenOn {
                            kind: Pack::Positional,
                            types: Some((source, _)),
                        },
                    ] = &spreads[..]
                    && self.given_pack(*source).fewest > position.cast_unsigned()
                {
                    // GEN-10b, FN-19b: even the shortest pack leaves a witness.
                    nonempty_tail = Some(slot);
                }
                continue;
            }
            let unnamed = (entries.positional_left.iter())
                .filter(|_| all || !named)
                .map(|value| (None, value));
            let left: Vec<_> = unnamed
                .chain(
                    (entries.named_left.iter())
                        .filter(|_| named)
                        .map(|(name, value)| (Some(name.clone()), value)),
                )
                .collect();
            // TIME-9: what an endpoint carries is read with the call's inputs.
            if !left.is_empty() && matches!(parameter.ty, Type::Endpoint(_)) {
                continue;
            }
            let mut given = Vec::new();
            for (name, value) in left {
                let ty = match self.written_input(value) {
                    Some(WrittenInput::Own(local)) => self.flow.locals()[local].ty.clone(),
                    Some(WrittenInput::Value(value)) => {
                        self.inferred_from(listed, &value, Takes::Parameters)
                    }
                    None => Type::Unknown,
                };
                let key = name.map_or(PackKey::Position(given.len()), PackKey::Name);
                given.push((key, ty));
            }
            // FN-19: the names of a pack bind before its positions.
            let of = |kind: Pack| spreads.iter().filter(move |spread| spread.kind == kind);
            let sources: Option<Vec<_>> = if all {
                (of(Pack::Named).chain(of(Pack::Positional)))
                    .map(|spread| spread.types.clone())
                    .collect()
            } else {
                of(kind).map(|spread| spread.types.clone()).collect()
            };
            let keeps = named && !(all && of(Pack::Positional).next().is_some());
            let Some(sources) = sources else { continue };
            // One whose type the call does not say yet leaves the pack open.
            if !given.iter().all(|(_, ty)| whole(ty)) {
                continue;
            }
            packs[slot] = Some(given_pack(
                TypePackArgument::keyed(slot, given),
                sources,
                keeps,
            ));
        }
        nonempty_tail
    }

    /// FN-19b: the type of each entry that `spreads` give, in the order that
    /// they are bound in. `None` where one gives entries by name, which a fixed
    /// parameter anywhere may take, or where the body does not state how many
    /// an instance gives it.
    fn entries_in_order(&self, spreads: &[GivenOn]) -> Option<Vec<Type>> {
        let mut entries = Vec::new();
        for spread in spreads {
            let types = spread.types.as_ref()?;
            let (fewest, most) = self.stated_widths(types.0);
            let count = usize::try_from(fewest).ok()?;
            if spread.kind != Pack::Positional
                || most != Some(fewest)
                || entries.len().saturating_add(count) > ENTRIES
            {
                return None;
            }
            let named = keyed_by_name(self.env.program, types.0);
            entries.extend(
                (0..count as i64).map(|index| entry_type(types, ConstantValue::Int(index), named)),
            );
        }
        Some(entries)
    }
}

/// GEN-17: the type of the entry of a pack of the body, whose types are `types`,
/// that a fixed parameter takes by `key`: its name, or its place among them. The
/// keys of a pack that a function type reads may be names (GEN-17a).
fn entry_type((pack, marker): &(Location, Type), key: ConstantValue, named: bool) -> Type {
    let pattern = match marker {
        Type::Expansion { pattern, .. } => pattern.as_ref(),
        _ => marker,
    };
    let name = crate::pack_types::pack_name(pattern, *pack).unwrap_or_default();
    if let ConstantValue::Int(index) = key {
        return indexed_member((*pack, name), index, named, Some(pattern));
    }
    let member = Type::PackMember {
        pack: *pack,
        name,
        key: Constant {
            text: key.key().unwrap_or_default(),
            value: key,
        },
        by_position: false,
        sequence: None,
    };
    expand_pattern(pattern, *pack, &member)
}
