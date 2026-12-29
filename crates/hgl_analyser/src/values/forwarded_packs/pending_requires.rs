//! What a callee requires of a call that gives a pack on (GEN-7c). The call
//! waits for the pack's entries (FN-19): which parameter each is bound to,
//! and whether it fits. What the callee's `requires` asks does not wait: the
//! body states enough where it is declared, or the call rejects there.
//!
//! [`crate::values::calls`] asks this for each call it leaves to the instances.

use crate::body::TokenSite;
use crate::body::terms::Predicate;
use crate::declared::names_parameter;
use crate::hir::{Expr, TypePackArgument};
use crate::laws::Law;
use crate::types::{
    Argument, CallArguments, Constant, ConstantValue, Detail, GenericKind, Pack, Signature, Type,
};
use crate::values::dependent_packs::{WrittenEntries, given_generic, pack_and_callback};
use crate::values::fit::whole;
use crate::values::inference::{mentions, unsaid};
use crate::values::law_calls::{unstated_note, verdicts};
use crate::values::operands::{DeclarationOperands, SourceOperands, generic_default};
use crate::values::pack_entries::spread_operands;
use crate::values::requirements::conjoined_terms;
use crate::values::unification::{infer, infer_from_place, type_pack};
use crate::values::{SourceUse, Typer};
use hgl_diagnostics::Location;
use std::collections::HashSet;

/// What the call says of the callee before the pack's entries are known.
struct Pending {
    generics: Vec<Argument>,
    type_packs: Vec<TypePackArgument>,
    /// The generic parameters of the callee it leaves unsaid.
    open: Vec<Location>,
    /// Which it leaves to a default that asks a law of the body's own function,
    /// which the body does not state, by position.
    unstated: Vec<usize>,
}

/// One pack of the body, given on whole.
struct GivenOn {
    kind: Pack,
    /// The type pack its entries' types are, with its name.
    types: Option<(Location, String)>,
}

/// What a call writes for one parameter of its callee.
enum WrittenInput {
    /// The body's own function parameter, whose laws the body states or not.
    Own(usize),
    /// Another value, as the call reads it.
    Value(Box<Expr>),
}

/// The callee's pack at `slot` where it is the body's pack `source`, whole.
/// `named` is whether its keys are names, the same as that one's (GEN-17a).
fn whole_pack(slot: usize, (at, name): (Location, String), named: bool) -> TypePackArgument {
    let mut pack = TypePackArgument::positional(slot, vec![Type::Parameter { name, at }]);
    pack.forwarded_from = Some(at);
    pack.tuple_sources = vec![at];
    pack.keys_forwarded = named;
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
            (given, expected),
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
        let given = (&call.generics[..], &call.type_packs[..]);
        // GEN-7c: each conjunct is judged by what it names. One of a parameter
        // that only an entry can say is the instance's.
        let mut left = Vec::new();
        conjoined_terms(
            &condition,
            &|term| term.predicate() != Some(Predicate::And),
            &mut left,
        );
        left.retain(|part| {
            (part.generic_reads(program)).any(|at| call.open.contains(&at))
                || part.operations().any(|node| unread.contains(&node.site()))
        });
        // GEN-3: but for what is false whatever the entries are.
        for part in &left {
            if self.condition_refuses(callee, given, &laws, part) {
                self.reject_unmet(at, callee, given, &condition);
                return;
            }
        }
        let laws: Vec<_> = (laws.into_iter())
            .filter(|(site, _)| !unread.contains(site))
            .collect();
        self.leaving_to_instance(left.iter().map(SourceUse::site).collect(), |typer| {
            typer.pack_requires_met_with_laws(at, callee, given.0, given.1, &laws);
        });
    }

    /// What `value`, written for a parameter, is. Nothing it reports is kept:
    /// the call has read its arguments already.
    fn written_input(&mut self, value: &SourceUse) -> Option<WrittenInput> {
        if let Some(local) = self.source_local(&value.ungrouped())
            && matches!(self.flow.locals()[local].ty, Type::Function(_))
            && (self.env.signature.parameters.get(local))
                .is_some_and(|parameter| parameter.at == self.flow.locals()[local].at)
        {
            return Some(WrittenInput::Own(local));
        }
        let mark = self.mark();
        let read = self.read_source(value, None);
        self.take_back(mark, false);
        Some(WrittenInput::Value(Box::new(read)))
    }

    /// GEN-18b: what is known of `law` of the function `input`.
    fn pending_law(&self, law: Law, input: Option<&WrittenInput>) -> Option<bool> {
        match input? {
            WrittenInput::Own(parameter) => self.stated_law(law, *parameter),
            WrittenInput::Value(value) => self.law_value(law, value),
        }
    }

    /// GEN-2: what the call says of each generic parameter: what it writes
    /// after the name, the place of its result, its written arguments, then
    /// the packs it gives on.
    fn pending_arguments(
        &mut self,
        (callee, signature): ((usize, usize), &Signature),
        list: &SourceUse,
        (entries, inputs): (&WrittenEntries, &[Option<WrittenInput>]),
        (given, expected): (Option<&CallArguments>, Option<&Type>),
    ) -> Pending {
        let generics = &signature.generics;
        let is_pack = |slot: usize| matches!(generics[slot].kind, GenericKind::Pack { .. });
        let mut found: Vec<Option<Argument>> = vec![None; generics.len()];
        let explicit = given.into_iter().flat_map(|given| &given.arguments);
        for (slot, (_, argument)) in explicit.enumerate() {
            if slot >= generics.len() || is_pack(slot) {
                break;
            }
            found[slot] = Some(argument.clone());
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
        for (parameter, input) in signature.parameters.iter().zip(inputs) {
            let ty = match input {
                Some(WrittenInput::Own(local)) => &self.flow.locals()[*local].ty,
                Some(WrittenInput::Value(value)) => &value.ty,
                None => continue,
            };
            infer(&parameter.ty, ty, generics, &mut found);
            // GEN-17: a function parameter of the body reflects its pack.
            if let (Type::Function(template), Type::Function(actual)) = (&parameter.ty, ty)
                && let (Some(pack), Some(source)) = (&template.named_pack, &actual.named_pack)
                && template.ordinary_parameters().count() == actual.ordinary_parameters().count()
                && let Some(slot) = generics.iter().position(|generic| generic.at == pack.at)
            {
                packs[slot] = Some(whole_pack(slot, (source.at, source.name.clone()), true));
            }
        }
        self.bind_given_packs(signature, list, entries, (&mut found, &mut packs));
        let unstated = self.settle_unwritten((callee, signature), inputs, (&mut found, &packs));
        let mut open = Vec::new();
        for (slot, generic) in generics.iter().enumerate() {
            let said = match &found[slot] {
                _ if is_pack(slot) => packs[slot].is_some(),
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
        }
        let unsaid = |slot: usize| match generics[slot].kind {
            GenericKind::Value(_) => Argument::Constant(unsaid()),
            _ => Argument::Type(Type::Unknown),
        };
        Pending {
            generics: (found.into_iter().enumerate())
                .map(|(slot, found)| found.unwrap_or_else(|| unsaid(slot)))
                .collect(),
            type_packs: packs.into_iter().flatten().collect(),
            open,
            unstated,
        }
    }

    /// GEN-2d: gives what the call leaves out its binding by the `requires`, or
    /// else its default. What an entry, the place of the result or a witness
    /// among the entries may still say is left open. Gives those left to a law
    /// that the body does not state.
    fn settle_unwritten(
        &self,
        (callee, signature): ((usize, usize), &Signature),
        inputs: &[Option<WrittenInput>],
        (found, packs): (&mut [Option<Argument>], &[Option<TypePackArgument>]),
    ) -> Vec<usize> {
        let program = self.env.program;
        let declared = &program.modules[callee.0].declarations[callee.1];
        let generics = &signature.generics;
        let types = (signature.parameters.iter().map(|parameter| &parameter.ty))
            .chain(&signature.result)
            .collect::<Vec<_>>();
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
        let known: Vec<_> = packs.iter().flatten().cloned().collect();
        // GEN-3c, GEN-10b: an equality binds one side by the other, and an `any`
        // of one, or of a set of types, by its witness. No other form binds.
        let sources = self.binding_sources(declared, generics, (&bound, &fixed), found, &known);
        // What an entry or the place may give, and what that may bind in turn.
        let mut awaited: Vec<_> = (0..generics.len())
            .map(|slot| {
                let named = || types.iter().any(|ty| mentions(ty, &[generics[slot].at]));
                is_pack(slot) && !fixed[slot] || !bound[slot] && named()
            })
            .collect();
        loop {
            let next = sources.iter().find(|(slot, needs)| {
                !bound[*slot] && !awaited[*slot] && needs.iter().any(|&need| awaited[need])
            });
            let Some(&(slot, _)) = next else { break };
            awaited[slot] = true;
        }
        let awaited: HashSet<Location> = (generics.iter().zip(awaited))
            .filter_map(|(generic, awaited)| awaited.then_some(generic.at))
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
        unstated
    }

    /// FN-19b: a pack given on fills the fixed parameters the call leaves,
    /// then the pack of its own kind.
    fn bind_given_packs(
        &self,
        signature: &Signature,
        list: &SourceUse,
        entries: &WrittenEntries,
        (found, packs): (&mut [Option<Argument>], &mut [Option<TypePackArgument>]),
    ) {
        let generics = &signature.generics;
        let own = &self.env.signature.generics;
        let mut spreads = Vec::new();
        for spread in spread_operands(list) {
            let Some(parameter) = self
                .source_local(&spread.ungrouped())
                .and_then(|local| self.parameter_pack(self.pack_origin(local)))
            else {
                // A pack the body made says nothing here.
                return;
            };
            spreads.push(GivenOn {
                kind: parameter.pack.unwrap_or(Pack::Positional),
                types: type_pack(parameter, own).map(|slot| (own[slot].at, own[slot].name.clone())),
            });
        }
        let only = |kind: Pack| {
            let mut of = spreads.iter().filter(|spread| spread.kind == kind);
            of.next().filter(|_| of.next().is_none())
        };
        // Whether an entry may have gone to a fixed parameter.
        let mut fills = false;
        let mut position = 0;
        for (parameter, value) in signature.parameters.iter().zip(&entries.inputs) {
            let Some(kind) = parameter.pack else {
                if value.is_some() || parameter.configuration || entries.functions_own {
                    continue;
                }
                fills = true;
                // GEN-17: the entry's type is the pack's, under its key.
                let (source, key) = match &spreads[..] {
                    [source] if source.kind == Pack::Positional => {
                        position += 1;
                        (source, ConstantValue::Int(position - 1))
                    }
                    [source] => (source, ConstantValue::Str(parameter.name.clone())),
                    _ => continue,
                };
                if parameter.has_default {
                    continue;
                }
                if let Some((pack, name)) = &source.types {
                    let member = Type::PackMember {
                        pack: *pack,
                        name: name.clone(),
                        key: Constant {
                            text: key.key().unwrap_or_default(),
                            value: key,
                        },
                        by_position: false,
                        sequence: None,
                    };
                    infer(&parameter.ty, &member, generics, found);
                }
                continue;
            };
            let Some(slot) = type_pack(parameter, generics) else {
                continue;
            };
            let named = kind == Pack::Named;
            let taken = if named {
                entries.named_left
            } else {
                entries.positional_left
            };
            if fills || taken {
                continue;
            }
            if spreads.iter().all(|spread| spread.kind != kind) {
                packs[slot].get_or_insert_with(|| TypePackArgument::positional(slot, Vec::new()));
            } else if let Some(source) = only(kind).and_then(|source| source.types.clone()) {
                packs[slot] = Some(whole_pack(slot, source, named));
            }
        }
    }
}
