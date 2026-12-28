//! What a callee requires of a call that gives a pack on (GEN-7c). The call
//! waits for the pack's entries (FN-19): which parameter each is bound to,
//! and whether it fits. What the callee's `requires` asks does not wait: the
//! body states enough where it is declared, or the call rejects there.
//!
//! [`crate::values::calls`] asks this for each call it leaves to the instances.

use crate::body::terms::Predicate;
use crate::hir::{Expr, TypePackArgument};
use crate::laws::Law;
use crate::program::Binding;
use crate::types::{
    Argument, CallArguments, Constant, ConstantValue, Detail, GenericKind, Pack, Signature, Type,
};
use crate::values::dependent_packs::pack_and_callback;
use crate::values::fit::whole;
use crate::values::inference::unsaid;
use crate::values::law_calls::verdicts;
use crate::values::operands::{DeclarationOperands, SourceOperands};
use crate::values::pack_entries::spread_operands;
use crate::values::requirements::conjoined_terms;
use crate::values::unification::{infer, infer_from_place, type_pack};
use crate::values::{SourceUse, Typer};
use hgl_diagnostics::Location;

/// What the call says of the callee before the pack's entries are known.
struct Pending {
    generics: Vec<Argument>,
    type_packs: Vec<TypePackArgument>,
    /// The generic parameters of the callee it leaves unsaid.
    open: Vec<Location>,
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
    /// GEN-7c, GEN-18b, FN-19b: the `requires` of `callee` at a call, at
    /// `at`, whose arguments `list` give a pack of the body on.
    pub(in crate::values) fn pending_call_requires(
        &mut self,
        at: Location,
        callee: (usize, usize),
        list: &SourceUse,
        (given, expected): (Option<&CallArguments>, Option<&Type>),
    ) {
        let program = self.env.program;
        let unit = &program.modules[callee.0];
        let Detail::Callable(signature) = &unit.details[callee.1] else {
            return;
        };
        let Some(condition) = unit.declarations[callee.1].requirement(program) else {
            return;
        };
        let supplied = self.written_for(signature, list);
        let inputs: Vec<_> = supplied
            .iter()
            .map(|value| self.written_input(value.as_ref()?))
            .collect();
        let laws = verdicts(&condition, &|node| {
            self.law_answer(callee, signature, node, &|typer, slot, law| {
                typer.pending_law(law, inputs[slot].as_ref())
            })
        });
        // A law of a function that the call does not settle here is the
        // instance's to read.
        let unread = verdicts(&condition, &|node| {
            self.law_answer(callee, signature, node, &|_, slot, _| {
                Some(matches!(inputs[slot], Some(WrittenInput::Own(_))))
            })
        })
        .iter()
        .zip(&laws)
        .any(|((_, own), (_, answer))| *own == Some(false) && answer.is_none());
        let call = self.pending_arguments(
            callee,
            (signature, list),
            (&supplied, &inputs),
            (given, expected),
        );
        let open = |part: &SourceUse| {
            part.operations().any(|node| {
                matches!(program.binding_of(node.owner, node.used), Some(Binding::Local { at, .. })
                    if call.open.contains(at))
            })
        };
        let given = (&call.generics[..], &call.type_packs[..]);
        if !unread && !open(&condition) {
            self.pack_requires_met_with_laws(at, callee, given.0, given.1, &laws);
            return;
        }
        // A parameter that only an entry can say is the instance's too. What
        // no entry changes is not.
        let mut conjuncts = Vec::new();
        conjoined_terms(
            &condition,
            &|term| term.predicate() != Some(Predicate::And),
            &mut conjuncts,
        );
        for part in &conjuncts {
            // GEN-3: what is false whatever the entries are.
            if self.condition_refuses(callee, given, &laws, part) {
                self.reject_unmet(at, callee, given, &condition);
                return;
            }
            // GEN-18b, condition 3: a law of the body's own function, asked
            // by itself, that the body does not state.
            let own = (laws.iter()).any(|(site, answer)| *site == part.site() && answer.is_none());
            if own && !unread {
                self.reject_unstated_law(at, callee, given, &condition);
                return;
            }
        }
    }

    /// The argument the call writes for each parameter. Those are bound
    /// before a pack's entries (FN-19b).
    fn written_for(&self, signature: &Signature, list: &SourceUse) -> Vec<Option<SourceUse>> {
        let entries = self.call_entries(list);
        let mut positional = entries.iter().filter(|(_, name, _)| name.is_none());
        let mut fixed = true;
        (signature.parameters.iter())
            .map(|parameter| {
                let named = entries.iter().find_map(|(brace, name, value)| {
                    (name.as_ref()?.text.as_ref() == parameter.name
                        && (!brace || parameter.configuration))
                        .then_some(value)
                });
                fixed &= parameter.pack.is_none();
                if named.is_some() || parameter.configuration || !fixed {
                    return named.cloned();
                }
                positional.next().map(|(_, _, value)| value.clone())
            })
            .collect()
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
        callee: (usize, usize),
        (signature, list): (&Signature, &SourceUse),
        (supplied, inputs): (&[Option<SourceUse>], &[Option<WrittenInput>]),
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
        for (_, name, value) in self.call_entries(list) {
            let slot = generics.iter().position(|generic| {
                matches!(generic.kind, GenericKind::Value(_))
                    && (name.as_ref()).is_some_and(|name| name.text.as_ref() == generic.name)
            });
            if let Some(slot) = slot
                && let Ok(constant) = self.source_constant(&value, None)
            {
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
        self.bind_given_packs(
            callee,
            (signature, list),
            supplied,
            (&mut found, &mut packs),
        );
        let mut open = Vec::new();
        for (slot, generic) in generics.iter().enumerate() {
            let said = match &found[slot] {
                _ if is_pack(slot) => packs[slot].is_some(),
                Some(Argument::Type(ty)) => whole(ty),
                Some(Argument::Constant(constant)) => {
                    !matches!(constant.value, ConstantValue::Unknown)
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
        }
    }

    /// FN-19b: a pack given on fills the fixed parameters the call leaves,
    /// then the pack of its own kind.
    fn bind_given_packs(
        &self,
        callee: (usize, usize),
        (signature, list): (&Signature, &SourceUse),
        supplied: &[Option<SourceUse>],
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
        // FN-18: once the parentheses give the function that a pack is `for`,
        // each entry is that function's, and none fills a fixed parameter.
        let functions_own = pack_and_callback(&self.env.program.modules[callee.0], signature)
            .and_then(|(_, function)| function)
            .is_some_and(|function| supplied[function].is_some());
        let entries = self.call_entries(list);
        let mut left: Vec<_> = (entries.iter())
            .filter(|(brace, _, _)| !brace)
            .map(|(_, name, value)| (name.as_ref().map(|name| name.text.to_string()), value))
            .filter(|(name, _)| {
                (name.as_ref()).is_none_or(|name| generics.iter().all(|own| own.name != *name))
            })
            .collect();
        left.retain(|(_, value)| !supplied.iter().flatten().any(|used| used == *value));
        let only = |kind: Pack| {
            let mut of = spreads.iter().filter(|spread| spread.kind == kind);
            of.next().filter(|_| of.next().is_none())
        };
        // Whether an entry may have gone to a fixed parameter.
        let mut fills = false;
        let mut position = 0;
        for (parameter, value) in signature.parameters.iter().zip(supplied) {
            let Some(kind) = parameter.pack else {
                if value.is_some() || parameter.configuration || functions_own {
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
            if fills || left.iter().any(|(name, _)| name.is_some() == named) {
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
