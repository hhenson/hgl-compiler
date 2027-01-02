//! A call's arguments, each given to a parameter of a function or to a
//! field of a struct (EXPR-2, TYPE-3, TYPE-5); the arguments of a call
//! once checked, and one given to an endpoint. Part of the typing pass ([`super`]).

use super::call_terms::{CallKeys, OperatorOptions, options_of};
use super::operands::{argument_place, ungrouped, written_null};
use super::slots::{Assigned, Slot, Takes};
use crate::body::terms::{Literal, Term};
use crate::body::{Site, TokenSite};
use crate::declared::MemberTypes;
use crate::hir::{self, Expr, ExprKind, Hook, Value, ValueCategory};
use crate::near_names::{among_call, call_site};
use crate::program::Program;
use crate::values::SourceUse;
use crate::values::operands::SourceOperands;
use std::borrow::Cow;
use std::collections::HashSet;

use hgl_diagnostics::{Category, Location, Section, Severity};

use super::Typer;
use super::dependent_packs::given_generic;
use super::fit::{
    field_value_type, fixed_list_for_parameter, is_atomic_field, is_callback_operand, whole,
};
use super::held::{held_type, holds_trace, ordinary_place, publications, takes_ticks};
use super::inference::{
    Places, has_tuple_equation, infer_complete, mentions, revisit_tuple_inputs,
};
use super::shared_packs::{contextual_inputs, is_pack, waiting_for_input, without_packs};
use super::unification::whole_parameter;
use crate::types::{
    Argument, Detail, GenericKind, GenericParameter, NamedKind, Pack, StructType, Type,
};
use crate::{codes, error};

/// GEN-32: record the keys supplied to a named pack while a tuple
/// expansion still stands for its types. `names` has one entry for each
/// argument, which is under its position where it has no name.
pub(super) fn capture_named_pack_keys<'a>(
    pack: &mut hir::TypePackArgument,
    names: impl Iterator<Item = Option<&'a str>>,
) {
    pack.keys_from_arguments = true;
    pack.keys = names
        .enumerate()
        .map(|(position, name)| {
            name.map_or(hir::PackKey::Position(position), |name| {
                hir::PackKey::Name(name.to_string())
            })
        })
        .collect();
}

/// GEN-32: a supplied tuple can determine the types of a named pack.
/// A pack already placed or expressly written takes ordinary FN-8 arguments.
fn tuple_named_slot(
    places: &Places<'_>,
    placed: &[Option<Argument>],
    supplied: &[bool],
) -> Option<usize> {
    places.slots.iter().enumerate().find_map(|(slot, input)| {
        let index = input.type_pack?;
        let at = places.generics[index].at;
        if input.pack != Some(Pack::Named) || placed[index].is_some() {
            return None;
        }
        let supplied = places
            .patterns
            .iter()
            .enumerate()
            .filter_map(|(position, pattern)| {
                (supplied[position] && places.slots[position].pack.is_none()).then_some(*pattern)
            });
        tuple_decides_names(supplied, at).then_some(slot)
    })
}

/// GEN-32. A supplied tuple before any naming callback decides the pack.
fn tuple_decides_names<'t>(mut inputs: impl Iterator<Item = &'t Type>, at: Location) -> bool {
    inputs.find_map(|pattern| {
        let tuple = pattern.any_part(
            &|part| matches!(part, Type::Tuple(_)) && crate::substitution::spreads(part, at),
            &|_| false,
        );
        (tuple || super::dependent_packs::reads_names(pattern, at)).then_some(tuple)
    }) == Some(true)
}

/// GEN-32, FN-8. The same positional route for operators and their candidates.
pub(super) fn tuple_named_parameter(
    signature: &crate::types::Signature,
    supplied: impl Fn(usize) -> bool,
) -> Option<usize> {
    let parameters = &signature.parameters;
    let slot = parameters
        .iter()
        .position(|p| p.pack == Some(Pack::Named))?;
    let generic = parameters[slot].type_pack(&signature.generics)?;
    let inputs = parameters
        .iter()
        .enumerate()
        .filter(|(i, p)| supplied(*i) && p.pack.is_none())
        .map(|(_, p)| &p.ty);
    tuple_decides_names(inputs, signature.generics[generic].at).then_some(slot)
}

/// How much a declaration can check before the spread supplies its entries.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SpreadCheck {
    /// Check only that the names used are bound.
    Names,
    /// Check the arguments written before the dependent pack.
    Prefix,
    /// A tuple also establishes the pack whose keys are forwarded.
    Tuple,
}

/// Pack destinations available after the fixed positional slots.
struct PackRouting<'a> {
    /// The callable whose named pack can receive a whole spread.
    signature: Option<&'a crate::types::Signature>,
    /// The dependent pack's slot and the slot of the function it is for.
    dependent: Option<(usize, Option<usize>)>,
    /// A named pack whose types can come from a tuple already supplied.
    tuple_named: &'a dyn Fn(&[bool]) -> Option<usize>,
}

impl<'a> Typer<'a> {
    /// Assign a generic call, with tuple evidence eligible to supply
    /// a named pack's types (GEN-32).
    pub(super) fn assign_inferred(
        &mut self,
        (name, list): (&TokenSite, &SourceUse),
        places: &Places<'_>,
        found: &[Option<Argument>],
        takes: Takes,
        dependent: Option<(usize, Option<usize>)>,
    ) -> (Vec<Assigned>, bool) {
        let named = |supplied: &[bool]| tuple_named_slot(places, found, supplied);
        self.assign_dependent(
            name,
            list,
            places.slots,
            takes,
            places.aside,
            PackRouting {
                signature: places.callable.map(|(_, _, signature)| signature),
                dependent,
                tuple_named: &named,
            },
        )
    }

    /// FN-19, GEN-17a: when the only spread supplies the whole named
    /// value pack, there are no other arguments to supply its keys.
    pub(super) fn forwards_named_spread(
        &self,
        list: &SourceUse,
        places: &Places<'_>,
        assigned: &[Assigned],
        slot: usize,
        pack: &hir::TypePackArgument,
    ) -> bool {
        let [Type::Parameter { at: source, .. }] = pack.types.as_slice() else {
            return false;
        };
        let slots = places.slots.iter().enumerate().map(|(index, input)| {
            let filled = assigned.iter().any(|entry| entry.slot == Some(index));
            (input.name, input.pack, input.configuration || filled)
        });
        pack.tuple_sources.as_slice() == [*source]
            && assigned.iter().all(|entry| entry.slot != Some(slot))
            && self.named_spread_source(list) == Some(*source)
            && self.spread_keys_avoid_slots(*source, slots, places.aside.iter().copied(), slot)
    }

    /// FN-19. A single named parameter pack, including a local alias,
    /// whose names are not determined by a callback.
    fn named_spread_source(&self, list: &SourceUse) -> Option<Location> {
        let mut spreads = list.spreads();
        let spread = spreads.next()?;
        let local = self.source_local(&spread.ungrouped())?;
        let parameter = self.parameter_pack(self.pack_origin(local))?;
        let signature = self.env.signature;
        let source = signature.generics[parameter.type_pack(&signature.generics)?].at;
        (spreads.next().is_none()
            && parameter.pack == Some(Pack::Named)
            && super::dependent_packs::names_pack(
                signature.parameters.iter().map(|p| &p.ty),
                source,
            )
            .is_none())
        .then_some(source)
    }

    /// FN-19: both assignment and inference leave these entries for the instance.
    pub(super) fn pending_spread(&self, list: &SourceUse, dependent: bool) -> bool {
        self.deferred_computed_spread(list) || dependent && self.pending_named_spread(list)
    }

    /// GEN-7c, FN-19: a dependent pack waits for the callback's keys,
    /// but the written prefix can already be checked.
    fn pending_named_spread(&self, list: &SourceUse) -> bool {
        self.env.inputs.pack_inputs.is_none()
            && list.spreads().any(|spread| {
                self.source_local(&spread.ungrouped())
                    .and_then(|local| self.parameter_pack(self.pack_origin(local)))
                    .is_some_and(|parameter| parameter.pack == Some(Pack::Named))
            })
    }

    /// FN-19. Functions and operators use the same declaration-time
    /// spread check. Only braces can supply generics beside a dependent pack.
    pub(super) fn spread_receiver<'s>(
        &mut self,
        list: &SourceUse,
        unit: &'s crate::Module,
        declaration: usize,
        operator: Option<crate::program::OperatorRef>,
    ) -> (Option<&'s Type>, SpreadCheck) {
        let Detail::Callable(signature) = &unit.details[declaration] else {
            return (None, SpreadCheck::Names);
        };
        if self.env.inputs.pack_inputs.is_some() || list.spreads().next().is_none() {
            return (signature.result.as_ref(), SpreadCheck::Names);
        }
        let braces_only = super::dependent_packs::dependent_slot(unit, signature).is_some();
        let options =
            operator.map(|op| options_of(signature, &self.requirement_candidates(op, true)));
        let spread = self.named_tuple_spread(list, signature, braces_only, options.as_ref());
        let check = if spread.is_some() {
            SpreadCheck::Tuple
        } else if braces_only && self.pending_named_spread(list) {
            // EXPR-10, FN-18: check_unreached_parameters diagnoses a
            // braced duplicate. Reading the ill-placed prefix first
            // would check the callback against an ordinary parameter.
            if operator.is_none()
                && !self
                    .written_entries(unit, signature, list)
                    .duplicates
                    .is_empty()
            {
                return (signature.result.as_ref(), SpreadCheck::Names);
            }
            SpreadCheck::Prefix
        } else {
            SpreadCheck::Names
        };
        (signature.result.as_ref(), check)
    }

    /// GEN-7c, GEN-32. Before expansion a tuple and a whole spread can
    /// already identify the same pack. Judge the keys at the declaration
    /// while leaving the actual entries for the instance. GEN-8b excludes
    /// this named pack from Signature::written_generics, so a written
    /// generic prefix still leaves it to the tuple.
    pub(super) fn named_tuple_spread(
        &self,
        list: &SourceUse,
        signature: &crate::types::Signature,
        braces_only: bool,
        options: Option<&OperatorOptions<'_>>,
    ) -> Option<Location> {
        if self.env.inputs.pack_inputs.is_some() {
            return None;
        }
        let source = self.named_spread_source(list)?;
        let mut positional = signature.positional_parameters();
        let mut filled = vec![false; signature.parameters.len()];
        let receiver = signature
            .parameters
            .iter()
            .position(|p| p.pack == Some(Pack::Named))?;
        let generic = signature.parameters[receiver].type_pack(&signature.generics)?;
        let at = signature.generics[generic].at;
        let mut tuple = false;
        for (brace, name, value) in self.call_entries(list) {
            let slot = match (options, name) {
                // GEN-6, EXPR-10. A candidate-only option has no public
                // slot. Classify it with the same precedence as expansion.
                (Some(options), Some(name)) if brace || !braces_only => {
                    let key = options.name_key(name.text.as_ref(), brace);
                    match key.public_parameter(signature) {
                        Some(index) => index,
                        None if options.accepts_name(&key) => continue,
                        None => return None,
                    }
                }
                (None, Some(name))
                    if given_generic(signature, (brace, name.text.as_ref()), braces_only)
                        .is_some() =>
                {
                    continue;
                }
                (_, Some(name)) => signature
                    .parameters
                    .iter()
                    .position(|p| p.pack.is_none() && p.name == name.text.as_ref())?,
                (_, None) => positional.next()?.0,
            };
            filled[slot] = true;
            if let Type::Tuple(pattern) = &signature.parameters[slot].ty
                && matches!(pattern.as_slice(), [Type::Parameter { at: pack, .. }] if *pack == at)
                && let Some(local) = self.source_local(&value.ungrouped())
                && let Type::Tuple(types) = &self.flow.locals()[local].ty
                && matches!(types.as_slice(), [Type::Parameter { at, .. }] if *at == source)
            {
                tuple = true;
            }
        }
        if !tuple
            || signature
                .parameters
                .iter()
                .enumerate()
                .any(|(i, p)| !filled[i] && p.pack.is_none() && super::slots::must_be_given(p))
            || super::dependent_packs::names_pack(signature.parameters.iter().map(|p| &p.ty), at)
                .is_some()
        {
            return None;
        }
        Some(source)
    }

    /// GEN-8, FN-19. Candidate options can also intercept a forwarded name.
    pub(super) fn candidate_spread_fits(
        &self,
        source: Location,
        signature: &crate::types::Signature,
        bound: &[super::call_terms::Place],
        receiver: usize,
    ) -> bool {
        let slots = signature.parameters.iter().enumerate().map(|(index, p)| {
            let filled = bound.iter().any(|place| place.parameter() == Some(index));
            (p.name.as_str(), p.pack, p.configuration || filled)
        });
        let aside = signature.generics.iter().filter_map(|generic| {
            matches!(generic.kind, GenericKind::Value(_)).then_some(generic.name.as_str())
        });
        self.spread_keys_avoid_slots(source, slots, aside, receiver)
    }

    /// GEN-2: finish inference for a constructor whose supplied fields
    /// included an unsettled value. As with source inference, the first
    /// eligible field in declared order decides each argument (GEN-2e).
    pub(super) fn infer_settled_fields(
        &self,
        ty: Type,
        fields: (&[hir::Argument], &[hir::ContextualArgument]),
    ) -> Option<Type> {
        let named = ty.clone();
        // A later field must wait if this one can still decide the slot.
        self.infer_fields_with(ty, fields, |field| {
            if whole(&field.ty) {
                return Some(field.ty.clone());
            }
            // GEN-2b, item 4: a field of a pack whose graph values have all
            // settled says no more, and a later whole one decides it.
            (self.holds_a_pack(&named) && !waiting_for_input(self, field))
                .then(|| self.contextual_input_type(field))
        })
    }

    /// GEN-10: true for a struct that declares a type pack.
    fn holds_a_pack(&self, ty: &Type) -> bool {
        matches!(ty, Type::Named { module, declaration, kind: NamedKind::Struct, .. }
            if matches!(&self.env.program.modules[*module].details[*declaration],
                Detail::Struct(structure) if structure.generics.iter().any(is_pack)))
    }

    /// ERR-9: a field that one of the reports since `from` is about is not
    /// judged again by the graph instance.
    pub(super) fn set_reported_aside(
        &self,
        from: usize,
        fields: &mut [hir::Argument],
        contextual: &mut Vec<hir::ContextualArgument>,
    ) {
        if !self.modes.graph() {
            return;
        }
        for report in &self.results.diagnostics.as_slice()[from..] {
            let at = report.primary;
            let holds = |field: &hir::Argument| {
                let own = field.value.at;
                own.file == at.file
                    && own.span.start <= at.span.start
                    && at.span.end <= own.span.end
            };
            if report.severity == Severity::Error
                && let Some(position) = fields.iter().position(holds)
            {
                fields[position].value.kind = ExprKind::Unread;
                fields[position].value.ty = Type::Unknown;
                contextual.retain(|source| source.position != position);
            }
        }
    }

    /// GEN-2b, GEN-10c: the bounds of the pack of `structure` judge the width a
    /// graph settled in `arguments`.
    pub(super) fn check_settled_pack(
        &mut self,
        at: Location,
        structure: &StructType,
        arguments: &[Argument],
    ) {
        if let Some(slot) = only_pack(&structure.generics)
            && let pack = &structure.generics[slot]
            && let GenericKind::Pack { minimum, maximum } = pack.kind
        {
            let width = structure.taken(slot, arguments.len()).len() as u64;
            self.report_pack_width(
                codes::GENERIC_ARGUMENT_COUNT,
                at,
                &pack.name,
                (minimum, maximum),
                width,
            );
        }
    }

    /// GEN-1c: what an earlier field decided once the field `value`, of type
    /// `later`, is read. `None` while its type can still widen it (GEN-7).
    fn widened_by(&self, decided: &Type, later: Option<Type>, value: &Expr) -> Option<Type> {
        match later {
            Some(later) if self.widens(decided, &later) => Some(later),
            None if self.may_widen(decided) && waiting_for_input(self, value) => None,
            _ => Some(decided.clone()),
        }
    }

    /// GEN-2e: what settled fields say of each generic parameter of the struct
    /// `ty`, as [`Self::fields_say`] gives it.
    pub(super) fn fields_offer(
        &self,
        ty: &Type,
        fields: (&[hir::Argument], &[hir::ContextualArgument]),
    ) -> Option<Vec<Option<Argument>>> {
        self.fields_say(ty, fields, |field| Some(self.contextual_input_type(field)))
    }

    /// The declaration of the struct `ty`.
    fn structure(&self, ty: &Type) -> Option<&'a StructType> {
        let Type::Named {
            module,
            declaration,
            kind: NamedKind::Struct,
            ..
        } = ty
        else {
            return None;
        };
        match &self.env.program.modules[*module].details[*declaration] {
            Detail::Struct(structure) => Some(structure),
            _ => None,
        }
    }

    /// GEN-2b, TYPE-5: contextual replay can recover parts of a field
    /// from its children. None means the field still needs a graph pass.
    pub(super) fn infer_fields_with(
        &self,
        mut ty: Type,
        fields: (&[hir::Argument], &[hir::ContextualArgument]),
        input: impl Fn(&Expr) -> Option<Type>,
    ) -> Option<Type> {
        let found = self.fields_say(&ty, fields, input)?;
        let structure = self.structure(&ty)?;
        let generics = &structure.generics;
        let split = generics.iter().filter(|generic| is_pack(generic)).count() > 1;
        if split && found.iter().any(Option::is_none) {
            return None;
        }
        let Type::Named {
            arguments, widths, ..
        } = &mut ty
        else {
            return None;
        };
        // GEN-10d: the fields say where each pack ends, and the type keeps it.
        if split {
            let packs: Vec<_> = (found.iter().enumerate())
                .filter(|(index, _)| is_pack(&generics[*index]))
                .filter_map(|(index, found)| match found {
                    Some(Argument::Type(Type::Tuple(types))) => Some((index, types.as_slice())),
                    _ => None,
                })
                .collect();
            *widths = self.env.program.inferred_widths(structure, &packs);
        }
        let count = arguments.len();
        *arguments = found
            .into_iter()
            .enumerate()
            .flat_map(|(index, inferred)| match inferred {
                Some(Argument::Type(Type::Tuple(types))) if is_pack(&generics[index]) => {
                    types.into_iter().map(Argument::Type).collect()
                }
                Some(inferred) => vec![inferred],
                None => arguments[structure.taken(index, count)].to_vec(),
            })
            .collect();
        Some(ty)
    }

    /// GEN-2e: what the construction of `ty` already has for each generic
    /// parameter of its struct, or its fields then say, in declared order. A
    /// pack is the tuple of its types.
    fn fields_say(
        &self,
        ty: &Type,
        (fields, contextual): (&[hir::Argument], &[hir::ContextualArgument]),
        input: impl Fn(&Expr) -> Option<Type>,
    ) -> Option<Vec<Option<Argument>>> {
        let structure = self.structure(ty)?;
        let Type::Named { arguments, .. } = ty else {
            return None;
        };
        let generics = &structure.generics;
        // GEN-10d: the types of a pack stand in its place among the
        // struct's arguments, as many as its neighbours leave. The
        // arguments alone do not split between two packs, so the fields
        // then say afresh what each parameter is.
        let split = generics.iter().filter(|generic| is_pack(generic)).count() > 1;
        let fits = match only_pack(generics) {
            Some(_) => arguments.len() + 1 >= generics.len(),
            None => split || arguments.len() == generics.len(),
        };
        if !fits {
            return None;
        }
        let count = arguments.len();
        let mut found: Vec<_> = generics
            .iter()
            .enumerate()
            .map(|(index, generic)| {
                if split {
                    return None;
                }
                let given = &arguments[structure.taken(index, count)];
                if is_pack(generic) {
                    let types: Vec<_> = given
                        .iter()
                        .filter_map(|argument| match argument {
                            Argument::Type(ty) if whole(ty) => Some(ty.clone()),
                            _ => None,
                        })
                        .collect();
                    return (types.len() == given.len())
                        .then_some(Argument::Type(Type::Tuple(types)));
                }
                match &given[0] {
                    Argument::Type(ty) if generic.kind == GenericKind::Type && !whole(ty) => None,
                    argument => Some(argument.clone()),
                }
            })
            .collect();
        // GEN-2e, GEN-1c: the first field declared decides, and a later one
        // of an abstract parent widens what a field decided, not what the
        // construction already had.
        let inferred_here: Vec<_> = found.iter().map(Option::is_none).collect();
        let mut order: Vec<_> = fields.iter().enumerate().collect();
        order.sort_by_key(|(_, field)| field.parameter.unwrap_or(usize::MAX));
        let mut tuples = Vec::new();
        for (position, field) in order {
            let Some(pattern) = field
                .parameter
                .and_then(|slot| structure.members.get(slot))
                .map(|field| &field.ty)
            else {
                continue;
            };
            // A written `null` never decides a parameter (EXPR-9).
            if matches!(field.value.kind, ExprKind::Literal(Value::Null)) {
                continue;
            }
            let unfound: Vec<_> = generics
                .iter()
                .zip(&found)
                .filter(|(_, found)| found.is_none())
                .map(|(generic, _)| generic.at)
                .collect();
            if let Some(index) = whole_parameter(pattern, generics)
                && inferred_here[index]
                && let Some(Argument::Type(decided @ Type::Named { .. })) = &found[index]
            {
                // GEN-1c, TYPE-9: compare the payloads. An ordinary
                // field value already has the payload type.
                let later = input(&field.value).map(|ty| match (pattern, ty) {
                    (Type::Atomic(_), Type::Atomic(payload)) => *payload,
                    (_, ty) => ty,
                });
                let widened = self.widened_by(decided, later, &field.value)?;
                found[index] = Some(Argument::Type(widened));
                continue;
            }
            if !mentions(pattern, &unfound) {
                continue;
            }
            let source = contextual.iter().find(|source| source.position == position);
            let field_pattern = (!self.composes(&field.value) && is_atomic_field(pattern))
                .then(|| field_value_type(pattern));
            let pattern = field_pattern.as_ref().unwrap_or(pattern);
            let mut inputs = Vec::new();
            match source.and_then(|source| source.offers.as_ref()) {
                Some(ty) if whole(ty) => inputs.push((pattern.clone(), ty.clone())),
                // Its parts can still say what the whole does not.
                Some(_) => {
                    let mut parts = Vec::new();
                    let program = self.env.program;
                    contextual_inputs(program, generics, pattern, &field.value, &mut parts);
                    inputs.extend(
                        parts
                            .into_iter()
                            .map(|(pattern, part)| (pattern, self.contextual_input_type(part))),
                    );
                }
                None => inputs.push((pattern.clone(), input(&field.value)?)),
            }
            // GEN-2b, item 4: a partial field decides no pack, even where
            // another field gave its open part a type.
            let partial = source.map_or(&[][..], |source| &source.partial);
            for (pattern, ty) in inputs {
                if ty.is_untold() {
                    continue;
                }
                let ty = without_packs(&pattern, ty, generics, partial);
                let actual = self
                    .inference_input(&pattern, &ty, generics, &found, None)
                    .clone();
                infer_complete(&pattern, &actual, generics, &mut found);
                if generics.iter().any(is_pack) && has_tuple_equation(&pattern, generics) {
                    tuples.push((pattern, actual));
                }
            }
        }
        let tuples: Vec<_> = tuples.iter().map(|(ty, actual)| (ty, actual)).collect();
        revisit_tuple_inputs(&tuples, generics, &mut found, infer_complete);
        Some(found)
    }

    /// Gives each argument of `list` to one of `slots`: the parameters
    /// of a function, or the fields of a struct, as `takes` says.
    ///
    /// EXPR-2: "Positional arguments precede named ones; reject
    /// duplicates, unknown names, missing required arguments, and wrong
    /// types. Named arguments use the selected public callable's
    /// parameter names." TYPE-5: a constructor's "arguments are named,
    /// each for a field the struct has, a parent's included, in any
    /// order; it takes no positional argument."
    ///
    /// The arguments come back in written order. Captured arguments
    /// keep both their pack's slot and their key within it (FN-8).
    /// Their values are not read here.
    pub(super) fn assign(
        &mut self,
        callee: &TokenSite,
        list: &SourceUse,
        slots: &[Slot],
        takes: Takes,
        aside: &[&str],
    ) -> Vec<Assigned> {
        let routing = PackRouting {
            signature: None,
            dependent: None,
            tuple_named: &|_| None,
        };
        self.assign_dependent(callee, list, slots, takes, aside, routing)
            .0
    }

    /// Says which names the spreads of the call `list` give, `names`, for its
    /// unknown names reported after the first `from` (FN-19). A body that is
    /// read before its packs are known says so of positional packs alone.
    pub(super) fn note_forwarded(&mut self, from: usize, list: &SourceUse, names: Vec<String>) {
        if self.results.diagnostics.len() == from || list.spreads().next().is_none() {
            return;
        }
        let known = self.env.inputs.pack_inputs.is_some()
            || list.spreads().all(|spread| {
                self.source_local(&spread.ungrouped())
                    .and_then(|local| self.parameter_pack(self.pack_origin(local)))
                    .is_some_and(|parameter| parameter.pack == Some(Pack::Positional))
            });
        if known {
            let site = call_site(list.owner, list.used);
            let reports = &mut self.results.diagnostics;
            reports.name_forwarded(from, site, names);
        }
    }

    /// A dependent named pack takes the remaining positional arguments
    /// as well as names. Their callback slots are settled separately (FN-8).
    /// `dependent` is that pack's slot and its function's.
    /// Also return whether a computed spread still has entries to supply
    /// so inference checks the same partial assignment (FN-19).
    fn assign_dependent(
        &mut self,
        callee: &TokenSite,
        list: &SourceUse,
        slots: &[Slot],
        takes: Takes,
        aside: &[&str],
        PackRouting {
            signature,
            dependent,
            tuple_named,
        }: PackRouting<'_>,
    ) -> (Vec<Assigned>, bool) {
        let (dependent, function) = dependent.unzip();
        let function = function.flatten();
        let what = takes.noun();
        let callee_at = if list.view().keyed() {
            list.list_at()
        } else {
            Location::new(self.env.file, callee.span)
        };
        let pack = |kind| {
            let mut matches = slots
                .iter()
                .enumerate()
                .filter(|(_, slot)| slot.pack == Some(kind));
            let first = matches.next().map(|(index, _)| index);
            // #336: once the pinned catalogue has pack.duplicate, a
            // second pack of the same kind will be rejected at its declaration.
            (first.is_some(), first.filter(|_| matches.next().is_none()))
        };
        let (has_positional_pack, positional_pack) = pack(Pack::Positional);
        let (has_named_pack, named_pack) = pack(Pack::Named);
        let mut pack_locations = vec![Vec::new(); slots.len()];
        let mut pack_names = HashSet::new();
        // Which slots have been given a value.
        let mut filled = vec![false; slots.len()];
        let mut named_seen = false;
        // Whether the parentheses have given the function (FN-18).
        let mut function_given = false;
        // Whether a constructor was given an argument with no name. Which
        // field it was meant for is not known, so no field is then
        // reported as missing (ERR-9).
        let mut unnamed_field = false;
        let mut arguments = Vec::new();
        let reported = self.results.diagnostics.len();
        let entries = self.call_entries(list);
        // EXPR-2 and EXPR-10: braces can name an ordinary slot, but the
        // parentheses' positional arguments still start at the first
        // ordinary parameter. Keep the value reads in written order.
        let reserved_through = if entries.first().is_some_and(|(brace, ..)| *brace) {
            let positional = entries.iter().filter(|(_, name, _)| name.is_none()).count();
            slots
                .iter()
                .enumerate()
                .filter(|(_, slot)| slot.takes_position())
                // FN-18: a position after the function is the function's
                // own, and keeps no later parameter from the braces.
                .take_while(|(index, _)| function.is_none_or(|function| *index <= function))
                .take(positional)
                .last()
                .map(|(index, _)| index)
        } else {
            None
        };
        // FN-19: written arguments bind first. Forwarded names then
        // bind ahead of forwarded positions, which take the slots left.
        let computed = self.pending_spread(list, dependent.is_some());
        let spreads = if computed {
            Vec::new()
        } else {
            self.forwarded_arguments(list)
        };
        let written = entries
            .into_iter()
            .map(|(brace, name, value)| (brace, name, value, None));
        let expanded = spreads.into_iter().map(|entry| {
            (
                false,
                None,
                entry.source,
                Some((entry.key, entry.value, entry.input)),
            )
        });
        for (brace, name, value, forwarded) in written.chain(expanded) {
            let at = value.at();
            let name_text = name
                .as_ref()
                .map(|token| token.text.as_ref())
                .or(match &forwarded {
                    Some((hir::PackKey::Name(name), ..)) => Some(name.as_str()),
                    _ => None,
                });
            let slot = match name_text {
                // TYPE-5: "it takes no positional argument."
                None if takes == Takes::Fields => {
                    unnamed_field = true;
                    self.results.diagnostics.emit(error(
                        Category::Type,
                        codes::ARGUMENT_UNEXPECTED,
                        at,
                        format!(
                            "a struct's fields are given by name: `{}(field: value)`",
                            callee.text.as_ref()
                        ),
                        "TYPE-5",
                    ));
                    None
                }
                None => {
                    if named_seen && forwarded.is_none() {
                        self.results.diagnostics.emit(error(
                            Category::Type,
                            codes::ARGUMENT_ORDER,
                            at,
                            "an argument with no name follows a named one: positional \
                             arguments come first"
                                .to_string(),
                            "EXPR-2",
                        ));
                    }
                    // The first positional slot not yet filled, then
                    // the pack captures what follows (FN-8), and all that
                    // follows the function it is for (FN-18).
                    let next = slots.iter().enumerate().find_map(|(index, slot)| {
                        (!function_given && !filled[index] && slot.takes_position())
                            .then_some(index)
                    });
                    let tuple_named =
                        if next.is_none() && !has_positional_pack && dependent.is_none() {
                            tuple_named(&filled)
                        } else {
                            None
                        };
                    if next.is_none()
                        && !has_positional_pack
                        && dependent.is_none()
                        && tuple_named.is_none()
                    {
                        let fixed = slots.iter().filter(|slot| slot.takes_position()).count();
                        self.results.diagnostics.emit(error(
                            Category::Type,
                            codes::ARGUMENT_UNEXPECTED,
                            at,
                            format!(
                                "`{}` has {fixed} {what}{}, and this is one more",
                                callee.text.as_ref(),
                                if fixed == 1 { "" } else { "s" }
                            ),
                            "EXPR-2",
                        ));
                    }
                    next.or(positional_pack).or(dependent).or(tuple_named)
                }
                Some(text) => {
                    named_seen |= !brace && forwarded.is_none();
                    let name_at = name
                        .as_ref()
                        .map_or(at, |name| Location::new(self.env.file, name.span));
                    // EXPR-10, SVC-3: a service has the option `path`
                    // whatever its key is named, so one name can be an
                    // option, which braces give, and a parameter, which
                    // the parentheses do.
                    let named = |configuration: bool| {
                        slots.iter().position(|slot| {
                            slot.pack.is_none()
                                && slot.name == text
                                && slot.configuration == configuration
                        })
                    };
                    let found = named(brace)
                        .or_else(|| named(!brace))
                        .filter(|_| brace || !function_given);
                    let configuration = found.is_some_and(|index| slots[index].configuration);
                    // EXPR-10: configuration names bind first, then
                    // generic value parameters, then ordinary ones.
                    // FN-18: the parentheses of a declaration with
                    // a dependent pack supply that callback's arguments.
                    if !(configuration && brace)
                        && (brace || dependent.is_none())
                        && aside.contains(&text)
                    {
                        if forwarded.is_some() {
                            self.report_forwarded_generic_value(callee, text, name_at);
                        }
                        continue;
                    }
                    let found = found.filter(|_| {
                        (!configuration || brace) && !(brace && takes == Takes::Fields)
                    });
                    match found {
                        Some(index)
                            if filled[index]
                                || brace
                                    && slots[index].takes_position()
                                    && reserved_through.is_some_and(|last| index <= last) =>
                        {
                            self.results.diagnostics.emit(error(
                                Category::Name,
                                codes::ARGUMENT_DUPLICATE,
                                name_at,
                                format!("`{text}` is given twice"),
                                "EXPR-2",
                            ));
                            None
                        }
                        Some(index) => Some(index),
                        // A named pack takes the names the others
                        // leave (FN-8).
                        None if has_named_pack
                            && (!configuration || !brace && dependent.is_some())
                            && (!brace || dependent.is_none()) =>
                        {
                            if named_pack.is_some() && !pack_names.insert(text.to_string()) {
                                self.results.diagnostics.emit(error(
                                    Category::Name,
                                    codes::ARGUMENT_DUPLICATE,
                                    name_at,
                                    format!("`{text}` is given twice"),
                                    "EXPR-2",
                                ));
                                None
                            } else {
                                named_pack
                            }
                        }
                        None => {
                            // After the function a name is one of its own.
                            let section = if brace {
                                Section::Braces
                            } else {
                                Section::Arguments
                            };
                            let among = (brace || !function_given).then(|| {
                                let call = (list.owner, list.used);
                                among_call(&callee.text, None, call, section)
                            });
                            self.results.diagnostics.emit(
                                error(
                                    Category::Name,
                                    codes::ARGUMENT_UNKNOWN,
                                    name_at,
                                    format!("`{}` has no {what} `{text}`", callee.text.as_ref()),
                                    if configuration { "FN-18" } else { "EXPR-2" },
                                )
                                .seeking(text, among),
                            );
                            None
                        }
                    }
                }
            };
            function_given |= !brace && slot.is_some() && slot == function;
            let pack = slot.and_then(|index| {
                filled[index] = true;
                slots[index].pack.map(|kind| {
                    let site = name
                        .as_ref()
                        .map_or(at, |name| Location::new(self.env.file, name.span));
                    capture_key(&mut pack_locations[index], kind, name_text, site)
                })
            });
            let forwarded = forwarded.map(|(key, entry, input)| {
                let borrowed =
                    slot.is_some_and(|index| matches!(slots[index].ty, Type::Endpoint(_)));
                let entry = if borrowed {
                    self.borrow_forwarded_entry(entry, input.as_ref())
                } else {
                    if let Some(input) = &input {
                        self.read_forwarded_entry(input, &key, &entry, &value);
                    }
                    entry
                };
                (key, entry)
            });
            arguments.push(Assigned {
                omitted: false,
                slot,
                pack,
                name,
                value,
                forwarded,
            });
        }
        if !computed && self.results.diagnostics.len() != reported {
            let keys = arguments.iter().filter_map(|one| one.forwarded.as_ref());
            let names: Vec<String> = keys
                .filter_map(|(key, _)| match key {
                    hir::PackKey::Name(name) => Some(name.clone()),
                    hir::PackKey::Position(_) => None,
                })
                .collect();
            self.note_forwarded(reported, list, names);
        }
        for (index, slot) in slots.iter().enumerate() {
            if slot.required
                && (!computed || slot.configuration)
                && slot.pack.is_none()
                && !filled[index]
                && !unnamed_field
            {
                let missing = if slot.name.is_empty() {
                    format!(
                        "`{}` needs an argument at position {}",
                        callee.text.as_ref(),
                        index + 1
                    )
                } else {
                    given_none(callee, slot.name, what)
                };
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::ARGUMENT_MISSING,
                    callee_at,
                    missing,
                    if slot.configuration {
                        "FN-18"
                    } else {
                        "EXPR-2"
                    },
                ));
            }
        }
        for index in [positional_pack, named_pack].into_iter().flatten() {
            if Some(index) == named_pack
                && let Some(signature) = signature
                && let Some(source) =
                    self.named_tuple_spread(list, signature, dependent.is_some(), None)
            {
                // hold_call_pack checks the type pack's bounds against
                // the tuple. Check only the value parameter's own bounds here.
                let input = &signature.parameters[index];
                self.check_spread_bounds(list, &input.name, input.pack_bounds, source);
                continue;
            }
            if let Some(caller) = slots[index].written_out
                && !computed
            {
                self.check_written_out_count(
                    list,
                    slots[index].name,
                    caller,
                    &pack_locations[index],
                );
            }
            self.check_value_pack_count(
                list,
                slots[index].name,
                slots[index].pack_bounds,
                &pack_locations[index],
                computed,
            );
        }
        // UNIT-8: a `null` that leaves its input out has taken its place,
        // and been counted there, and is then no argument.
        arguments.retain(|argument| {
            argument.forwarded.is_some()
                || !argument.slot.is_some_and(|index| slots[index].omits_null)
                || !written_null(&argument.value)
        });
        (arguments, computed)
    }

    /// GEN-8 and FN-19: an ordinary pack entry is a runtime value,
    /// including when its original argument was a literal.
    pub(super) fn report_forwarded_generic_value(
        &mut self,
        callee: &TokenSite,
        name: &str,
        at: Location,
    ) {
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::GENERIC_ARGUMENT_CONSTANT,
            at,
            format!(
                "a forwarded pack entry is a runtime value, but the generic value parameter `{name}` of `{}` needs a compile-time constant",
                callee.text.as_ref()
            ),
            "GEN-8",
        ));
    }

    /// GEN-10, FN-19. Every possible width of a whole named spread must
    /// fit its receiver, even before the instance has individual entries.
    pub(super) fn check_spread_bounds(
        &mut self,
        list: &SourceUse,
        name: &str,
        bounds: (u64, Option<u64>),
        source: Location,
    ) {
        if bounds == (0, None) {
            return;
        }
        let widths = self.stated_widths(source);
        if !super::unification::widths_fit(widths, bounds) {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::PACK_CARDINALITY,
                list.list_at(),
                format!("the forwarded pack does not guarantee the cardinality of `{name}`"),
                "GEN-10",
            ));
        }
    }

    /// FN-19, GEN-7: a deferred computed spread can still supply missing
    /// entries. Written values already count against the maximum.
    pub(super) fn check_value_pack_count(
        &mut self,
        list: &SourceUse,
        name: &str,
        (minimum, maximum): (u64, Option<u64>),
        given: &[Location],
        computed: bool,
    ) {
        self.check_pack_count(
            list,
            name,
            (if computed { 0 } else { minimum }, maximum),
            given,
        );
    }

    /// GEN-10 and the owner's decision on #336: blame the first excess
    /// argument, or the closing parenthesis if the pack has too few.
    pub(super) fn check_pack_count(
        &mut self,
        list: &SourceUse,
        name: &str,
        (minimum, maximum): (u64, Option<u64>),
        given: &[Location],
    ) {
        self.check_pack_width(
            list,
            name,
            (minimum, maximum),
            given.len() as u64,
            |index| given[index],
        );
    }

    /// [`Typer::check_pack_count`] for a pack of `count` entries that are
    /// not listed one by one; `excess` gives where the entry at an index is.
    pub(super) fn check_pack_width(
        &mut self,
        list: &SourceUse,
        name: &str,
        (minimum, maximum): (u64, Option<u64>),
        count: u64,
        excess: impl FnOnce(usize) -> Location,
    ) {
        let at = if let Some(maximum) = maximum
            && count > maximum
        {
            excess(maximum as usize)
        } else if count < minimum {
            self.closing_at(list)
        } else {
            return;
        };
        self.check_pack_count_at(at, name, (minimum, maximum), count);
    }

    /// The closing parenthesis of a call's argument list `list`.
    fn closing_at(&self, list: &SourceUse) -> Location {
        list.list_site()
            .and_then(|site| {
                list.store
                    .origin(site)
                    .tokens
                    .iter()
                    .find_map(|(role, token)| {
                        (*role == crate::body::TokenRole::Close).then_some(token)
                    })
            })
            .map_or_else(
                || list.list_at(),
                |token| Location::new(self.env.file, token.span),
            )
    }

    /// GEN-29a (proposed), condition 3: arguments written out for a
    /// callee's pack whose written types expand a pack of the caller's
    /// are as many as it holds for every pack the caller may be given,
    /// from `least` to `greatest`. One beyond the least rejects at that
    /// argument, and fewer than the greatest at the closing parenthesis.
    pub(super) fn check_written_out_count(
        &mut self,
        list: &SourceUse,
        name: &str,
        (least, greatest): (u64, Option<u64>),
        given: &[Location],
    ) {
        let count = given.len() as u64;
        let at = if count > least {
            given[least as usize]
        } else if greatest.is_none_or(|greatest| count < greatest) {
            self.closing_at(list)
        } else {
            return;
        };
        let greatest = greatest.map_or_else(|| "any number".to_string(), |most| most.to_string());
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::PACK_CARDINALITY,
            at,
            format!(
                "the pack `{name}` may hold from {least} to {greatest} types, and {count} written out are not as many for every one of those"
            ),
            "GEN-29",
        ));
    }

    /// Check a pack whose argument count became known in an instance (GEN-10).
    pub(super) fn check_pack_count_at(
        &mut self,
        at: Location,
        name: &str,
        (minimum, maximum): (u64, Option<u64>),
        count: u64,
    ) {
        self.report_pack_width(codes::PACK_CARDINALITY, at, name, (minimum, maximum), count);
    }

    /// GEN-10 uses the generic argument count code for a struct's pack.
    pub(super) fn report_pack_width(
        &mut self,
        code: &'static str,
        at: Location,
        name: &str,
        (minimum, maximum): (u64, Option<u64>),
        count: u64,
    ) {
        let (bound, direction) = if let Some(maximum) = maximum
            && count > maximum
        {
            (maximum, "at most")
        } else if count < minimum {
            (minimum, "at least")
        } else {
            return;
        };
        let direction = if maximum == Some(minimum) {
            "exactly"
        } else {
            direction
        };
        let arguments = if bound == 1 { "argument" } else { "arguments" };
        self.results.diagnostics.emit(error(
            Category::Type,
            code,
            at,
            format!("the pack `{name}` takes {direction} {bound} {arguments} and is given {count}"),
            "GEN-10",
        ));
    }

    /// Gives each argument of `list` to one of `slots` and reads its
    /// value, which is of the slot's type.
    pub(super) fn bind(
        &mut self,
        callee: &TokenSite,
        list: &SourceUse,
        slots: &[Slot],
        takes: Takes,
    ) -> Vec<hir::Argument> {
        self.bind_checked(callee, list, slots, takes, &mut Default::default())
    }

    /// Keep the written argument beside its fitted value for Core checks.
    pub(super) fn bind_checked(
        &mut self,
        callee: &TokenSite,
        list: &SourceUse,
        slots: &[Slot],
        takes: Takes,
        checked: &mut CheckedArguments,
    ) -> Vec<hir::Argument> {
        self.assign(callee, list, slots, takes, &[])
            .into_iter()
            .map(
                |Assigned {
                     slot,
                     pack,
                     value,
                     forwarded,
                     ..
                 }| {
                    // No generic parameter here: a slot that is a trace is
                    // one an eval gives (TST-5).
                    let expected = slot.map(|index| {
                        let slot = &slots[index];
                        (slot, matches!(slot.ty, Type::Trace { .. }))
                    });
                    checked.push(Some(&value));
                    if let Some((_, read)) = forwarded {
                        let value = match expected {
                            Some((slot, traced)) => self.fit_forwarded(read, slot, traced, takes),
                            None => read,
                        };
                        hir::Argument {
                            parameter: slot,
                            pack: pack.map(|(_, key)| key),
                            value,
                        }
                    } else {
                        let mut argument = self.argument(slot, &value, expected, takes);
                        argument.pack = pack.map(|(_, key)| key);
                        argument
                    }
                },
            )
            .collect()
    }

    /// The argument written at `node`, given to `slot`. One given to
    /// nothing is read for what it reports itself. With
    /// the slot is whether it is a trace an eval gives (TST-5).
    ///
    /// A value that holds a trace, given to a place that takes none,
    /// is not held to the place's type: where it may go is for the
    /// call or the construction to report once it is built (TST-3).
    pub(super) fn argument(
        &mut self,
        parameter: Option<usize>,
        node: &SourceUse,
        slot: Option<(&Slot, bool)>,
        takes: Takes,
    ) -> hir::Argument {
        let value = match slot {
            Some((
                Slot {
                    ty: Type::Function(template),
                    ..
                },
                _,
            )) => self.function_argument(node, template),
            // FN-17: a parameter whose type was rejected may take a function.
            Some((
                Slot {
                    ty: Type::Unknown | Type::Hole,
                    ..
                },
                _,
            )) if self.deferred_function(node) => self.unknown_operand(node),
            None => self.unknown_operand(node),
            Some((slot, true)) if takes_ticks(&slot.ty) || written_null(node) => {
                self.written_trace(node, slot)
            }
            Some((slot, traced)) => {
                let value = if takes == Takes::Fields && is_atomic_field(&slot.ty) {
                    let ordinary = field_value_type(&slot.ty);
                    // TYPE-4, TYPE-5, TYPE-9, FN-3: an `atomic<V>` field
                    // takes an ordinary value of `V` (and `null` for
                    // `atomic<W?>`), as its default does. In a graph, a
                    // block or `if` may instead yield an atomic connection
                    // matching `slot.ty`; try that reading first when
                    // rereading is permitted.
                    if self.modes.graph()
                        && !self.env.testing()
                        && self.modes.hook().is_none()
                        // EXPR-1: ignore grouping only when choosing the trial.
                        && (node.ungrouped().block() || node.conditional())
                        && self.may_reread()
                    {
                        let mark = self.mark();
                        let reported = self.results.diagnostics.len();
                        let candidate = self.read_source(node, Some(&slot.ty));
                        if self.results.diagnostics.len() == reported && self.composes(&candidate) {
                            candidate
                        } else {
                            self.take_back(mark, false);
                            self.read_source(node, Some(&ordinary))
                        }
                    } else {
                        self.read_source(node, Some(&ordinary))
                    }
                } else {
                    let place = argument_place(&slot.ty, node);
                    // FN-12, TYPE-10: a block or branch can supply an
                    // endpoint or a fixed list. Keep its actual type.
                    // GEN-5c condition 6: a call is asked for the value
                    // that lifting passes, a call of a tail among them.
                    let lifted = slot.listed && self.in_composition();
                    let sized = slot.any_size
                        && super::slots::takes_any_size(&slot.ty)
                        && (node.ungrouped().block() || node.ungrouped().conditional());
                    if takes == Takes::Parameters && (lifted || sized) {
                        self.read_source_with_fit(
                            node,
                            place,
                            if lifted {
                                super::expressions::ExpressionFit::LiftedParameter
                            } else {
                                super::expressions::ExpressionFit::ListParameter
                            },
                        )
                    } else {
                        self.read_source(node, place)
                    }
                };
                if slot.name.is_empty()
                    && let Some(index) = parameter
                {
                    // FN-17e: a fixed input of a function type can be unnamed.
                    self.fit_argument_as(value, slot, traced, takes, Some(index + 1))
                } else {
                    self.fit_argument(value, slot, traced, takes)
                }
            }
        };
        hir::Argument {
            parameter,
            pack: None,
            value,
        }
    }

    /// The trace given to a parameter of an eval's call, where it is a
    /// `null` or the parameter is a `signal`.
    ///
    /// TST-5: a signal "takes a trace of ticks, written out where it is
    /// given", so a trace that is bound is none. A `null` is no trace for
    /// any parameter (TYPE-14); one that leaves its input out has not come
    /// this far (UNIT-8, [`null_is_omission`](super::held::null_is_omission)).
    pub(super) fn written_trace(&mut self, node: &SourceUse, slot: &Slot) -> Expr {
        let ticks = takes_ticks(&slot.ty);
        if written_null(node) {
            let mut report = error(
                Category::Type,
                codes::TYPE_MISMATCH,
                node.at(),
                format!(
                    "`null` is no trace, and the parameter `{}` of an eval takes one",
                    slot.name
                ),
                "TYPE-14",
            );
            if ticks {
                report = report.with_note(TICKS);
            } else {
                if !slot.required {
                    report = report.with_note(format!(
                        "leave `{}` out for an input that is never valid",
                        slot.name
                    ));
                }
                if matches!(slot.ty.trace_payload(), Some(Type::Nullable(_))) {
                    report = report.with_note("a published null is a cell: `[null]`");
                }
            }
            self.results.diagnostics.emit(report);
            return unread_at(node);
        }
        if node.ungrouped().sequence() {
            return self.read_source(node, Some(&slot.ty));
        }
        self.unread_unless_reported(node, |typer| typer.bound_ticks(node.at(), slot.name))
    }

    /// Reports a trace that is not written out, given to the `signal`
    /// parameter `name` (TST-5).
    pub(super) fn bound_ticks(&mut self, at: Location, name: &str) {
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::TYPE_MISMATCH,
                at,
                format!(
                    "the parameter `{name}` is a `signal`, whose trace is written out where it \
                     is given"
                ),
                "TST-5",
            )
            .with_note(TICKS),
        );
    }

    /// One cell of a signal's trace. TST-5: "each cell is the literal
    /// `true`, a tick of the signal in that cycle, or `_` ... Any other
    /// cell rejects, `null`, a constant that is `true`, and `false` among
    /// them". The eval's entry replays a tick as a publication of a `bool`.
    pub(super) fn tick(&mut self, node: &SourceUse) -> Expr {
        if matches!(node.ungrouped().term(), Term::Atom(Literal::Bool(true))) {
            return Expr {
                kind: ExprKind::Literal(Value::Bool(true)),
                ty: super::BOOL,
                ..unread_at(node)
            };
        }
        self.unread_unless_reported(node, |typer| {
            typer.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                node.at(),
                format!("this is no cell of a signal's trace: {TICKS}"),
                "TST-5",
            ));
        })
    }

    /// Reads `node`, which is no value of its place, for what it reports
    /// itself, and calls `report` where that is nothing (ERR-9).
    fn unread_unless_reported(&mut self, node: &SourceUse, report: impl FnOnce(&mut Self)) -> Expr {
        let reported = self.results.diagnostics.len();
        // TST-5: an open place can suppress a contextual error even
        // when the expression supplies no type of its own.
        self.unknown_operand(node);
        if self.results.diagnostics.len() == reported && !self.explained(node.at(), 0) {
            report(self);
        }
        unread_at(node)
    }

    /// Fits a forwarded pack entry (FN-19). A function, given on to a
    /// parameter that takes one, fits as the function it names does: by
    /// that parameter's function type (FN-8, FN-17).
    pub(super) fn fit_forwarded(
        &mut self,
        value: Expr,
        slot: &Slot<'_>,
        traced: bool,
        takes: Takes,
    ) -> Expr {
        let (Type::Function(template), Type::Function(actual)) = (&slot.ty, &value.ty) else {
            return self.fit_argument(value, slot, traced, takes);
        };
        if self.fits_template(template, actual) {
            return value;
        }
        self.template_mismatch(value.at, template, actual);
        Expr {
            kind: ExprKind::Unread,
            ty: Type::Unknown,
            ..value
        }
    }

    /// The type `value` says the generic parameters of the place it is
    /// given to stand for; `listed` is true for a parameter of a value
    /// function. GEN-11: "No type holds a reference
    /// (TYPE-12), so argument inference removes none: a generic binds
    /// from the type of the connection it is given, at a `ref` parameter
    /// as at any other (FN-16)." A connection given to a function's
    /// parameter in composition says it with the `?` that marks omission
    /// removed, which is no part of what it is given (TYPE-14), and a
    /// window's given to a value function's parameter as the list it
    /// holds (`lifted_window`).
    ///
    /// FN-1: a value function's "parameter and result types are ordinary
    /// value types", and GEN-1: "ordinary positions require value
    /// types", which a window is not (TYPE-12). TYPE-11: a window's
    /// value "given to a lifted helper (FN-12), is a `list<V>` of the
    /// values held". So what a window says of the parameter it is given
    /// is that list, whatever the parameter's pattern: the `T` of
    /// `list<T>` is V, and a bare `T` is `list<V>`. An `atomic<S>` says S in
    /// the same way, at any depth but in a `delta` (GEN-5d, FN-6, TYPE-9):
    /// the T of a `dict<str, T>` given a `dict<str, atomic<Order>>` is
    /// `Order`.
    pub(super) fn inferred_from(&self, listed: bool, value: &Expr, takes: Takes) -> Type {
        // GEN-5d, FN-17b: a callback operand stands for the connection
        // the function is to be given, even outside composition.
        let callback = listed && is_callback_operand(value);
        if takes != Takes::Parameters || !(self.composes(value) || callback) {
            return value.ty.clone();
        }
        let given = self.omission_removed(&value.ty);
        if listed {
            return held_type(self.env.program, given);
        }
        given.clone()
    }

    /// GEN-5c.6: a window or atomic given as a literal entry keeps its
    /// connection. TYPE-10's size exception belongs to the parameter itself.
    pub(super) fn lifted_entry(&self, value: &Expr, expected: &Type) -> bool {
        self.composes(value)
            && (self.lifted_atomic(expected, true, value, Takes::Parameters)
                || self.lifted_window(expected, true, value, Takes::Parameters))
    }

    /// EXPR-33, FN-12: the type of the value that lifting passes for `entry`,
    /// an entry of a set or a dictionary that is a call: an `atomic<V>` is
    /// its V, and a window the list of its values.
    pub(super) fn passed_entry(&self, entry: &Expr) -> Type {
        self.inferred_from(true, entry, Takes::Parameters)
    }

    /// FN-12, TYPE-10: a parameter or block tail may also give a fixed list.
    pub(super) fn lifted_tail(&self, value: &Expr, expected: &Type) -> bool {
        self.lifted_entry(value, expected) || self.lifted_fixed_list(expected, value)
    }

    /// TYPE-10, GEN-5d: check size against the connection itself or,
    /// for a value function, the ordinary value that lifting passes.
    /// The caller decides whether the parameter accepts any size (GEN-2b).
    /// Keep the original connection for FN-12 admission.
    pub(super) fn fixed_list_input(&self, expected: &Type, listed: bool, value: &Expr) -> bool {
        fixed_list_for_parameter(expected, self.omission_removed(&value.ty))
            || listed && self.lifted_fixed_list(expected, value)
    }

    /// The additional size match available only after reading a connection.
    pub(super) fn lifted_fixed_list(&self, expected: &Type, value: &Expr) -> bool {
        if !super::fit::unsized_list(expected) {
            return false;
        }
        let given = self.omission_removed(&value.ty);
        if !matches!(given, Type::Atomic(_) | Type::List { .. }) {
            return false;
        }
        if !(self.composes(value) || is_callback_operand(value)) {
            return false;
        }
        let read = held_type(self.env.program, given);
        read != *given && fixed_list_for_parameter(expected, &read)
    }

    /// True where `value`, given to a parameter of type `ty`, is an
    /// atomic, or holds one at some depth, whose complete ordinary payload the parameter takes
    /// (TYPE-9: "`atomic<V>` stops expansion at a complete ordinary V",
    /// and "an atomic payload is an ordinary value type"). The argument
    /// stays the atomic: in composition a lifted value helper (FN-12)
    /// reads the payload whole once per publication, and in value code
    /// an atomic value is its payload.
    pub(super) fn lifted_atomic(
        &self,
        ty: &Type,
        listed: bool,
        value: &Expr,
        takes: Takes,
    ) -> bool {
        takes == Takes::Parameters
            && listed
            && match ordinary_place(self.env.program, self.omission_removed(&value.ty)) {
                // GEN-5d: the atomics stand at any depth but in a `delta`.
                Cow::Owned(payload) => self.admits(ty, &payload),
                Cow::Borrowed(_) => false,
            }
    }

    /// Fits an already-read argument, including a forwarded pack entry.
    pub(super) fn fit_argument(
        &mut self,
        value: Expr,
        slot: &Slot<'_>,
        traced: bool,
        takes: Takes,
    ) -> Expr {
        self.fit_argument_as(value, slot, traced, takes, None)
    }

    fn fit_argument_as(
        &mut self,
        value: Expr,
        slot: &Slot<'_>,
        traced: bool,
        takes: Takes,
        position: Option<usize>,
    ) -> Expr {
        let value = if slot.listed {
            publications(value)
        } else {
            value
        };
        self.fit_prepared_argument_as(value, slot, traced, takes, position)
    }

    /// Fits an argument whose publication read has already been chosen.
    pub(super) fn fit_prepared_argument(
        &mut self,
        value: Expr,
        slot: &Slot<'_>,
        traced: bool,
        takes: Takes,
    ) -> Expr {
        self.fit_prepared_argument_as(value, slot, traced, takes, None)
    }

    /// TYPE-12, FN-1: a value function takes a whole argument even
    /// when a heterogeneous pack supplies no type to fit it to.
    pub(super) fn check_value_argument(
        &mut self,
        value: Expr,
        slot: &Slot<'_>,
        takes: Takes,
    ) -> Expr {
        if slot.listed
            && takes == Takes::Parameters
            && !matches!(slot.ty, Type::Endpoint(_))
            && self.reject_window_value(&value)
        {
            return Expr::unsettled(ExprKind::Unread, Type::Unknown, value.at);
        }
        value
    }

    fn fit_prepared_argument_as(
        &mut self,
        value: Expr,
        slot: &Slot<'_>,
        traced: bool,
        takes: Takes,
        position: Option<usize>,
    ) -> Expr {
        // TYPE-12: check before inference can reject the generic result
        // or a fit can widen a concrete child to its abstract parent.
        let value = self.check_value_argument(value, slot, takes);
        // FN-12: a window's connection given to a value function's
        // `list<V>` in composition (`lifted_window`), and an atomic
        // given to a lifted value helper that takes its payload whole
        // (`lifted_atomic`), stay as they are: the helper reads them.
        let lifted = self.lifted_window(&slot.ty, slot.listed, &value, takes)
            || self.lifted_atomic(&slot.ty, slot.listed, &value, takes);
        // TYPE-10: a list argument keeps its actual size; an unsized
        // parameter of a value function, or one declared `const`, takes
        // its entries in order. A connection's fixed list is taken by
        // an unsized input too, and a lifted value function waits for
        // it whole (FN-12). An earlier argument that decides the list
        // type also decides its size (GEN-2b).
        let fixed_list = takes == Takes::Parameters
            && slot.any_size
            && (self.composes(&value) || slot.listed || slot.constant)
            && self.fixed_list_input(&slot.ty, slot.listed, &value);
        // TYPE-14, TST-5: each publication of T can replay at a T? input.
        // Preserve the trace's original cell type and notation. The cells are
        // compared, as an `atomic<V>` publishes a V and no `delta<V>`: it is
        // no V as a connection, and its trace is none of a V (TYPE-9).
        let nullable_trace = traced
            && matches!(
                (slot.ty.trace_payload(), &value.ty),
                (Some(Type::Nullable(payload)), Type::Trace { cell, .. })
                    if Type::trace_cell((*payload).clone()) == **cell
            );
        if lifted || fixed_list || nullable_trace || (!traced && holds_trace(&value)) {
            value
        } else {
            let place = position.map_or_else(
                || format!("the {} `{}`", takes.noun(), slot.name),
                |position| format!("argument {position}"),
            );
            if takes == Takes::Parameters {
                self.fit_input(value, &slot.ty, &place)
            } else if !self.composes(&value) && is_atomic_field(&slot.ty) {
                // TYPE-4, TYPE-5, TYPE-9, FN-3: an ordinary value given to
                // an `atomic<V>` field fits its payload `V` (and `V?` for
                // `atomic<V>?`), as its default does. A connection stays
                // held to the declared `atomic<...>` boundary (EXPR-5).
                let expected = field_value_type(&slot.ty);
                self.fit(value, &expected, &place)
            } else {
                self.fit(value, &slot.ty, &place)
            }
        }
    }

    /// Reports a trace given to a field, or to a parameter of a
    /// function that is no `const fn` (TST-3).
    pub(super) fn trace_escape(&mut self, at: Location, takes: Takes) {
        let how = match takes {
            Takes::Fields => "it is stored in no field",
            Takes::Parameters => "it is a temporal argument only of an eval",
        };
        self.report_trace_escape(at, how);
    }

    /// TST-3: a trace cannot be stored inside an ordinary value.
    pub(super) fn trace_storage(&mut self, at: Location) {
        self.report_trace_escape(at, "it is stored in no ordinary value");
    }

    fn report_trace_escape(&mut self, at: Location, how: &str) {
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::TRACE_ESCAPE,
                at,
                format!("this is a trace, a value of the test: {how}"),
                "TST-3",
            )
            .with_note("a trace is bound with `let`, compared, and given to a `const fn`"),
        );
    }
}

/// What a `signal`'s trace holds (TST-5), as a report says it.
const TICKS: &str = "each cell is `true`, a tick, or `_`, as in `[true, _]`";

/// What stands for an argument or a cell that was rejected.
fn unread_at(node: &SourceUse) -> Expr {
    Expr {
        kind: ExprKind::Unread,
        ty: Type::Unknown,
        at: node.at(),
        category: ValueCategory::Unsettled,
        widened: false,
    }
}

/// Retain a capture's destination key and its place in that pack.
fn capture_key(
    locations: &mut Vec<Location>,
    kind: Pack,
    name: Option<&str>,
    at: Location,
) -> (usize, hir::PackKey) {
    let position = locations.len();
    locations.push(at);
    let key = match (kind, name) {
        (Pack::Named, Some(name)) => hir::PackKey::Name(name.to_string()),
        _ => hir::PackKey::Position(position),
    };
    (position, key)
}

/// The position of the type pack of `generics`, where there is just one.
fn only_pack(generics: &[GenericParameter]) -> Option<usize> {
    let mut packs = (0..generics.len()).filter(|slot| is_pack(&generics[*slot]));
    packs.next().filter(|_| packs.next().is_none())
}

/// True when `given` are arguments the generic parameters of `read` can
/// be given: as many, where there is no type pack, and each a type or a
/// value as its parameter is (GEN-2, GEN-14).
pub(super) fn applies(read: &StructType, given: &[Argument]) -> bool {
    let generics = &read.generics;
    let packed = generics
        .iter()
        .any(|generic| matches!(generic.kind, GenericKind::Pack { .. }));
    (packed || generics.len() == given.len())
        && generics
            .iter()
            .enumerate()
            .flat_map(|(slot, generic)| {
                let taken = &given[read.taken(slot, given.len())];
                taken.iter().map(move |given| (&generic.kind, given))
            })
            .all(|pair| match pair {
                (GenericKind::Value(_), Argument::Type(ty)) => {
                    matches!(ty, Type::Unknown | Type::Hole)
                }
                (GenericKind::Value(_), _) | (_, Argument::Type(_) | Argument::NoResult) => true,
                (_, Argument::Constant(_)) => false,
            })
}

/// TIME-8, TIME-12 and FMT-3 need the arguments in binding order, after fitting.
/// These Core calls, a service's (SVC-3, SVC-7) and one of a function with a
/// `const` parameter (FN-1) keep their sites through the call checks.
#[derive(Default)]
pub(super) enum CheckedArguments {
    /// No source check on this call.
    #[default]
    Skip,
    /// Each bound argument and its original written occurrence.
    Bound(Vec<Option<Site>>),
    /// GEN-12: only typed arguments remain after graph inference.
    Settled,
}

/// An argument of an endpoint operation or an `endpoint<T>` parameter as
/// every check reads it: EXPR-1, "Parentheses select grouping", so
/// `valid((quote.bid))` names what `valid(quote.bid)` does, and grouping
/// never changes what an argument is, its admission or its guard.
pub(super) fn endpoint_argument(node: &SourceUse) -> SourceUse {
    ungrouped(node.clone())
}

impl CheckedArguments {
    /// The call checks that read the source: those of [`Self::settles`], and
    /// what a `const` parameter is given.
    pub(super) fn new(program: &Program, module: usize, declaration: usize) -> Self {
        let constant = matches!(
            &program.modules[module].details[declaration],
            Detail::Callable(signature)
                if signature.parameters.iter().any(|parameter| parameter.constant)
        );
        if constant || Self::settles(program, module, declaration) {
            Self::Bound(Vec::new())
        } else {
            Self::Skip
        }
    }

    /// Native renderers, schedule, services and meshes have a source-based
    /// check that a graph makes again once the call settles.
    pub(super) fn settles(program: &Program, module: usize, declaration: usize) -> bool {
        let declared = &program.modules[module].declarations[declaration];
        declared.kind.interface().is_some()
            || declared.kind == crate::program::DeclarationKind::Mesh
            || Some(module) == program.core()
                && matches!(
                    declared.name.as_str(),
                    "schedule" | "format" | "_format" | "_format_value"
                )
    }

    /// Keep the position of an unwritten witness too (GEN-6).
    pub(super) fn push(&mut self, node: Option<&SourceUse>) {
        if let Self::Bound(sites) = self {
            sites.push(node.map(SourceUse::site));
        }
    }
}

impl<'a> Typer<'a> {
    /// For core's activity query, defer a child's shape until its pack
    /// entry is fitted, then apply the direct-input rule (TIME-9, GEN-7).
    pub(super) fn read_endpoint_given(&mut self, node: &SourceUse, defer_child: bool) -> Expr {
        let at = node.at();
        let named = endpoint_argument(node);
        // TIME-9: "a child of one, `parts[1]`, `quote.bid` or
        // `parts[i]`", in a hook.
        let reported = self.results.diagnostics.len();
        // ERR-14, FN-19: the name of a pack entry gives the entry's endpoint.
        if self.modes.hook().is_some()
            && let Some(local) = self.held_entry_named(&named)
            && let Some(entry) = self.entry_endpoint(local, at)
        {
            if self.modes.hook() == Some(Hook::Start) {
                let name = self.flow.locals()[local].name.clone();
                self.input_lifecycle(at, &name);
            }
            return Expr {
                ty: Type::Endpoint(Box::new(entry.ty.clone())),
                kind: ExprKind::ChildEndpointOf(Box::new(entry)),
                at,
                category: ValueCategory::Unsettled,
                widened: false,
            };
        }
        if self.modes.hook().is_some()
            && let Some(found) = self.read_child_endpoint(named.view(), defer_child, true)
        {
            if let Some(child) = found {
                self.child_in_start(at, &child);
                let ty = Type::Endpoint(Box::new(child.ty.clone()));
                return Expr {
                    kind: ExprKind::ChildEndpointOf(Box::new(child)),
                    ty,
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                };
            }
            if self.results.diagnostics.len() != reported {
                return Expr {
                    kind: ExprKind::Unread,
                    ty: Type::Unknown,
                    at,
                    category: ValueCategory::Unsettled,
                    widened: false,
                };
            }
        }
        let local = named
            .is_name()
            .then(|| self.source_local(&named))
            .flatten()
            .filter(|&local| {
                self.modes.hook().is_some()
                    && (self.is_temporal_input(local) || Some(local) == self.flow.out())
            });
        let Some(local) = local else {
            self.results.diagnostics.emit(
                error(
                    Category::Phase,
                    codes::ENDPOINT_ARGUMENT,
                    at,
                    "an `endpoint<T>` parameter takes a temporal input of the node by its \
                     name, or `out`"
                        .to_string(),
                    "TIME-9",
                )
                .with_note(if self.modes.hook().is_some() {
                    "a state, a `const` parameter and an expression have no endpoint"
                } else {
                    "an endpoint is given in a node's hook: a graph and a value function have \
                     no input of their own to give"
                }),
            );
            return Expr {
                kind: ExprKind::Unread,
                ty: Type::Unknown,
                at,
                category: ValueCategory::Unsettled,
                widened: false,
            };
        };
        // TIME-5, TIME-7: borrowing a direct endpoint in `start`
        // observes an input or output before it can be read.
        if self.modes.hook() == Some(Hook::Start) {
            if Some(local) == self.flow.out() {
                self.out_lifecycle(
                    at,
                    "`out` is neither read nor written in `start`".to_string(),
                );
            } else {
                let name = self.flow.locals()[local].name.clone();
                self.input_lifecycle(at, &name);
            }
        }
        Expr {
            kind: ExprKind::EndpointOf(local),
            ty: Type::Endpoint(Box::new(self.flow.locals()[local].ty.clone())),
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        }
    }
}

/// The message for a parameter or field that a call leaves with nothing.
pub(super) fn given_none(callee: &TokenSite, name: &str, what: &str) -> String {
    format!(
        "`{}` is given no `{name}`, a {what} with no default",
        callee.text.as_ref()
    )
}
