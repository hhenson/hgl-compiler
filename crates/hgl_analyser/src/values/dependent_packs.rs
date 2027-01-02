//! Compile-time matching of a dependent argument pack (FN-8, GEN-17).

use super::modes::Modes;
use crate::body::TokenSite;
use crate::near_names::{among_given, among_names};
use crate::values::SourceUse;
use crate::values::call_terms::CallKeys;
use crate::values::operands::SourceOperands;
use crate::values::tables::BranchTables;
use std::collections::{HashMap, HashSet};

use hgl_diagnostics::{Among, Category, Location, Section};

use super::arguments::given_none;
use super::callback_evidence::{CallbackEvidence, CallbackInputs};
use super::candidates::{DependentCallback, Given, typed_by_place};
use super::fit::whole;
use super::inference::{Places, mentions, pack_bounds};
use super::operands::has_ordered_block;
use super::slots::{Assigned, Takes, must_be_given};
use super::unification::type_pack;
use super::{Candidate, Typer};
use crate::hir::{Callee, Expr, ExprKind, PackKey, ReflectedInputs, TypePackArgument};
pub(crate) use crate::pack_types::{MemberFault, PackTypes};
use crate::types::{
    Argument as GenericArgument, ConstantValue, Detail, FunctionType, GenericKind,
    GenericParameter, Pack, Signature, Type,
};
use crate::{Module, Program};
use crate::{codes, error};

impl PackTypes<'_> {
    /// A known key must exist when a declaration writes its member type.
    /// Requirements evaluate their own member lookups conditionally.
    pub(super) fn written_member_fault(
        &self,
        program: &crate::Program,
        unit: &Module,
        declaration: usize,
        map: &[(Location, &GenericArgument)],
    ) -> Option<MemberFault> {
        if self.bindings().is_empty() {
            return None;
        }
        program
            .pack_member_types(unit.declarations[declaration].typing_owner())
            .find_map(|ty| self.project(ty, map).err())
    }
}

/// The named pack declared for one of this declaration's callbacks (FN-8).
pub(super) fn dependent_slot(module: &Module, signature: &Signature) -> Option<usize> {
    signature
        .parameters
        .iter()
        .position(|parameter| module.dependent_packs.contains_key(&parameter.at))
}

/// The parameter taking the function that `pack`, among the parameters of
/// `signature`, is declared for (FN-8b).
///
/// FN-18: "every argument in the parentheses after that function is the
/// function's own", so a name written there is the pack's, and is not
/// looked for among the declaration's parameters.
pub(super) fn callback_slot(module: &Module, signature: &Signature, pack: usize) -> Option<usize> {
    let function = module.dependent_packs[&signature.parameters[pack].at].function;
    signature
        .parameters
        .iter()
        .position(|parameter| parameter.at == function)
}

/// [`dependent_slot`] with that pack's [`callback_slot`].
pub(super) fn pack_and_callback(
    module: &Module,
    signature: &Signature,
) -> Option<(usize, Option<usize>)> {
    dependent_slot(module, signature).map(|pack| (pack, callback_slot(module, signature, pack)))
}

/// GEN-8: the generic value parameter of `signature` that an entry a call
/// writes under `name` gives, in braces where `brace`. FN-18: with
/// `braces_only`, where a pack is declared for the callee's function, a name in
/// the parentheses is that function's.
pub(super) fn given_generic(
    signature: &Signature,
    (brace, name): (bool, &str),
    braces_only: bool,
) -> Option<usize> {
    // EXPR-10: only braces give a configuration parameter.
    let configures = brace
        && (signature.parameters.iter())
            .any(|parameter| parameter.configuration && parameter.name == name);
    if configures || braces_only && !brace {
        return None;
    }
    (signature.generics.iter())
        .position(|generic| matches!(generic.kind, GenericKind::Value(_)) && generic.name == name)
}

/// What the entries that a call writes are given to (FN-18, FN-19b).
pub(super) struct WrittenEntries {
    /// EXPR-10: braced names also supplied by position.
    pub(super) duplicates: Vec<TokenSite>,
    /// The value written for each parameter of the callee.
    pub(super) inputs: Vec<Option<SourceUse>>,
    /// The entries with a name, and those with none, that are left for a pack.
    /// Those bind before the entries of a pack that is given on (FN-19).
    pub(super) named_left: Vec<(String, SourceUse)>,
    pub(super) positional_left: Vec<SourceUse>,
    /// Whether the parentheses give the function that the callee's pack is
    /// declared for. All that follows, each entry of a pack that is given on
    /// too, is then that function's.
    pub(super) functions_own: bool,
}

/// Whether a declaration binds packs from its static function arguments.
pub(super) fn reflects(module: &Module, signature: &Signature) -> bool {
    dependent_slot(module, signature).is_some()
        || signature.parameters.iter().any(|parameter| {
            matches!(&parameter.ty, Type::Function(template) if template.named_pack.is_some())
        })
}

/// The packs and callback specializations an operator's call supplies.
pub(super) struct OperatorPacks {
    pub(super) packs: Vec<TypePackArgument>,
    /// For each of `packs`, the written argument position of the callback
    /// whose function type reflects it; none for a dependent pack (GEN-17).
    pub(super) reflectors: Vec<Option<usize>>,
    /// Each supplied callback's own typed pack, by written argument position.
    pub(super) callbacks: Vec<(usize, TypePackArgument)>,
    /// The inputs supplied to the dependent callback before widening (GEN-5m).
    pub(super) inferred: Option<Box<InferredInputs>>,
}

/// Readings of a call's arguments, each with the argument's position.
type ReadEntries = Vec<(usize, Expr)>;

/// The argument types that selected this trial's callback (GEN-5m, GEN-17).
pub(super) struct InferredInputs {
    /// The receiving callback parameter.
    pub(super) slot: usize,
    /// One entry per written argument, retaining gaps without a comparable input.
    pub(super) supplied: Vec<Option<InputMatch>>,
}

/// How a reflected callback takes the type supplied by one reading (GEN-5m).
pub(super) enum InputMatch {
    /// The callback takes the supplied type as it is.
    Exact(Type),
    /// The callback takes the nullable form of this supplied type.
    Widened(Type),
}

/// A mismatch of an operator's public dependent call.
pub(super) struct OperatorFault {
    pub(super) callback: usize,
    pub(super) supplied: Vec<usize>,
    /// The names that the pack's `without` keeps from the callback.
    pub(super) without: Vec<String>,
    pub(super) fault: Fault,
}

/// FN-8 and GEN-17: add pack keys to an operator or candidate after its
/// ordinary inputs and compile-time options have been resolved.
pub(super) fn operator_packs(
    program: &Program,
    (module, signature): (usize, &Signature),
    generics: &[GenericArgument],
    given: &[Given],
    slots: &[Option<usize>],
) -> Result<OperatorPacks, OperatorFault> {
    let declared = &program.modules[module];
    let dependent = dependent_slot(declared, signature);
    let metadata =
        dependent.map(|index| &declared.dependent_packs[&signature.parameters[index].at]);
    let mut result = OperatorPacks {
        packs: Vec::new(),
        reflectors: Vec::new(),
        callbacks: Vec::new(),
        inferred: None,
    };
    for (index, parameter) in signature.parameters.iter().enumerate() {
        let Type::Function(template) = &parameter.ty else {
            continue;
        };
        let matching = metadata.filter(|pack| pack.function == parameter.at);
        if template.named_pack.is_none() && matching.is_none() {
            continue;
        }
        let Some(callback) = slots.iter().position(|slot| *slot == Some(index)) else {
            continue;
        };
        let value = &given[callback].value;
        // FN-8b, GEN-17: judged before any count, as the report names the input.
        if let Some(missing) = missing_fixed_input(signature, (index, dependent), &value.ty, |at| {
            (slots.iter().zip(given))
                .filter(|(slot, _)| **slot == Some(at))
                .map(|(_, argument)| argument.key.name())
                .collect()
        }) {
            return Err(OperatorFault {
                callback,
                supplied: Vec::new(),
                without: Vec::new(),
                fault: Fault::Missing(missing),
            });
        }
        let mut reflected = reflect(template, &value.ty);
        if let Some(metadata) = matching
            && let Some(dependent) = dependent
        {
            let supplied: Vec<_> = slots
                .iter()
                .enumerate()
                .filter_map(|(index, slot)| (*slot == Some(dependent)).then_some(index))
                .collect();
            let arguments: Vec<_> = supplied
                .iter()
                .map(|&index| (given[index].key.name(), &given[index].value))
                .collect();
            let without: Vec<_> = metadata
                .without
                .iter()
                .filter_map(|at| {
                    let index = signature
                        .generics
                        .iter()
                        .position(|generic| generic.at == *at)?;
                    let GenericArgument::Constant(value) = generics.get(index)? else {
                        return None;
                    };
                    Some(exclusion_names(&value.value))
                })
                .flatten()
                .collect();
            let bound = bind(program, template, value, &arguments, &without).map_err(|fault| {
                OperatorFault {
                    callback,
                    supplied: supplied.clone(),
                    without: without.iter().map(ToString::to_string).collect(),
                    fault,
                }
            })?;
            if let Some(reading) = &given[callback].dependent_callback
                && template.named_pack.is_some()
            {
                result.inferred = Some(Box::new(InferredInputs {
                    slot: index,
                    supplied: inputs_met(reading, &supplied, given.len(), &bound),
                }));
            }
            reflected = bound.reflected;
            if let Some(pack) = bound.own_named {
                result.callbacks.push((callback, pack));
            }
            if let Some(generic) = type_pack(&signature.parameters[dependent], &signature.generics)
            {
                result
                    .packs
                    .push(TypePackArgument::keyed(generic, bound.captured));
                result.reflectors.push(None);
            }
        }
        if let Some(reflects) = &template.named_pack
            && let Some(index) = signature
                .generics
                .iter()
                .position(|generic| generic.at == reflects.at)
        {
            let bounds = reflected_bounds(reflects, &signature.generics[index]);
            let count = reflected.len() as u64;
            // GEN-10: a callback that forwards a pack of its own reflects
            // only the types before it, the fewest the pack can have; the
            // width another settles is held to these bounds by the caller.
            let forwards =
                matches!(&value.ty, Type::Function(actual) if actual.named_pack.is_some());
            if (count < bounds.0 && !forwards) || bounds.1.is_some_and(|maximum| count > maximum) {
                return Err(OperatorFault {
                    callback,
                    supplied: Vec::new(),
                    without: Vec::new(),
                    fault: Fault::Cardinality {
                        parameter: index,
                        count,
                        bounds,
                        excess: None,
                    },
                });
            }
            let mut pack = reflected_argument(index, template, &value.ty, reflected);
            // GEN-17: a callback that forwards a pack of its own gives the
            // pack only the types before it; the rest is that pack.
            if let Type::Function(actual) = &value.ty {
                pack.forwarded_from = actual.named_pack.as_ref().map(|pack| pack.at);
            }
            result.packs.push(pack);
            result.reflectors.push(Some(callback));
        }
    }
    Ok(result)
}

/// How each public input type that `reading` inferred meets the callback's
/// input of the same key in `bound`, in the written order of the arguments.
/// `supplied` holds the places of the pack's arguments among the `given` ones
/// of the call.
///
/// GEN-6f, GEN-17: options can change the reflected order and even the name a
/// positional argument binds. Look up each key in this trial's Ps and keep the
/// written order of As (GEN-5e).
fn inputs_met(
    reading: &DependentCallback,
    supplied: &[usize],
    given: usize,
    bound: &Bound<'_>,
) -> Vec<Option<InputMatch>> {
    let inputs: HashMap<_, _> = bound.reflected.iter().map(|(key, ty)| (key, ty)).collect();
    // A receiver option can take an argument out of its pack.
    // Keep that gap when pairing the public readings with Ps.
    let mut by_argument = vec![None; given];
    for (&position, (key, _)) in supplied.iter().zip(&bound.captured) {
        by_argument[position] = inputs.get(key).copied();
    }
    (reading.supplied.iter().zip(&reading.inferred))
        .map(|(&position, ty)| {
            let ty = ty.as_ref()?;
            let input = by_argument[position]?;
            match input {
                _ if input == ty => Some(InputMatch::Exact(ty.clone())),
                Type::Nullable(inner) if inner.as_ref() == ty => {
                    Some(InputMatch::Widened(ty.clone()))
                }
                _ => None,
            }
        })
        .collect()
}

/// FN-8b, GEN-17: the first fixed input of a callback that a call leaves out,
/// by its position among the callback's parameters. `actual` is the callback
/// given to the parameter at `slot`, and `names` has the name of each argument
/// given to the value pack at a slot.
///
/// A callback that forwards a pack of the caller's, `const fn(a: f64, ...{Us})`,
/// has the name `a` whatever `Us` is, so an ordinary named pack that shares its
/// type pack has to give `a`. This is the rule of hgl_spec#748, which a ruling on
/// #5830 puts in force before its pin. Only the first callback names the pack
/// (GEN-17a).
/// The pack at `dependent` is matched to its callback by [`bind`], and the names
/// of a callback with no tail wait for #5669.
fn missing_fixed_input<'n>(
    signature: &Signature,
    (slot, dependent): (usize, Option<usize>),
    actual: &Type,
    names: impl Fn(usize) -> Vec<Option<&'n str>>,
) -> Option<usize> {
    let (Type::Function(template), Type::Function(actual)) =
        (&signature.parameters[slot].ty, actual)
    else {
        return None;
    };
    actual.named_pack.as_ref()?;
    let pack = template.named_pack.as_ref()?.at;
    if names_pack(signature.parameters.iter().map(|own| &own.ty), pack) != Some(slot) {
        return None;
    }
    signature
        .parameters
        .iter()
        .enumerate()
        .filter(|(position, parameter)| {
            parameter.pack == Some(Pack::Named)
                && Some(*position) != dependent
                && type_pack(parameter, &signature.generics)
                    .is_some_and(|generic| signature.generics[generic].at == pack)
        })
        .find_map(|(position, _)| {
            let given = names(position);
            if given.contains(&None) {
                return None;
            }
            // The template's own inputs come first and are not in the pack.
            (actual.parameters.iter().enumerate())
                .filter(|(_, input)| input.declared().is_none_or(|own| !own.configuration))
                .skip(template.parameters.len())
                .find(|(_, input)| {
                    input.declared().is_none_or(must_be_given)
                        && input
                            .name()
                            .is_some_and(|name| !given.contains(&Some(name)))
                })
                .map(|(index, _)| index)
        })
}

/// The packs a written type names, by their generic parameters: each
/// `Ps` and each `Ps[key]` in it (GEN-17).
pub(super) fn named_packs(ty: &Type) -> Vec<Location> {
    // `any_part` takes a shared closure: the cell lets it collect.
    let named = std::cell::RefCell::new(Vec::new());
    ty.any_part(
        &|part| {
            if let Type::Parameter { at, .. } | Type::PackMember { pack: at, .. } = part {
                named.borrow_mut().push(*at);
            }
            false
        },
        &|_| false,
    );
    named.into_inner()
}

/// The bounds from both the declared generic and the reflecting function type.
pub(super) fn reflected_bounds(
    reflects: &crate::ReflectedPack,
    generic: &GenericParameter,
) -> (u64, Option<u64>) {
    let (minimum, maximum) = reflects.bounds;
    let (lower, upper) = declared_bounds(generic);
    (minimum.max(lower), maximum.into_iter().chain(upper).min())
}

/// GEN-39b.7: a candidate must accept every width the dispatch admits.
pub(super) fn covers_widths(
    (min, max): (u64, Option<u64>),
    (low, high): (u64, Option<u64>),
) -> bool {
    min <= low && max.is_none_or(|max| high.is_some_and(|high| high <= max))
}

/// The bounds a generic pack is declared with (GEN-10c).
fn declared_bounds(generic: &GenericParameter) -> (u64, Option<u64>) {
    match generic.kind {
        crate::GenericKind::Pack { minimum, maximum } => (minimum, maximum),
        _ => (0, None),
    }
}

/// Whether a pack within `bounds` can hold `count` entries (GEN-10c).
fn admits((low, high): (u64, Option<u64>), count: u64) -> bool {
    count >= low && high.is_none_or(|high| count <= high)
}

impl<'a> Typer<'a> {
    /// Read callback identity and dependent keys before fitting arguments
    /// whose written types themselves use a pack member (GEN-17). The
    /// flag is true when the arguments of a pack declared for the
    /// callback do not match it (FN-8), which is reported at the call.
    /// The positions of the callbacks read here whose part check waits
    /// for the call's shared packs (OPS-2, [`Typer::check_selected_callback`])
    /// are the third, with the index among the reports of each count
    /// fault of a callback's own reflected pack: that fault is the
    /// callback's, wherever it is placed.
    pub(super) fn read_dependent_call(
        &mut self,
        (name, list): (&TokenSite, &SourceUse),
        (callable, dependent): (Candidate<'_>, Option<usize>),
        places: &Places,
        (map, defaulted): (&[(Location, &GenericArgument)], &[usize]),
        (assigned, values): (&mut [Assigned], &mut [Option<Expr>]),
    ) -> (Vec<TypePackArgument>, bool, (Vec<usize>, Vec<usize>)) {
        let program = self.env.program;
        let (module, _, signature) = callable;
        let mut deferred = Vec::new();
        let mut owned = Vec::new();
        let declared = &program.modules[module];
        // FN-19: computed or forwarded entries can still fill this callback's inputs.
        // Its written reference can be read against its template.
        let dependent = dependent
            .filter(|_| !self.pending_spread(list, true))
            .map(|slot| {
                let parameter = &signature.parameters[slot];
                (slot, &declared.dependent_packs[&parameter.at])
            });
        let evidence = dependent
            .map(|_| CallbackEvidence::from_callables(program, [(callable, map, defaulted)]));
        let mut packs = Vec::new();
        // The packs whose own declared bound a callback has reported.
        let mut bound_reported = HashSet::new();
        let mut rejected = false;
        for (index, parameter) in signature.parameters.iter().enumerate() {
            let Type::Function(template) = &parameter.ty else {
                continue;
            };
            let for_this = dependent.filter(|(_, pack)| pack.function == parameter.at);
            if template.named_pack.is_none() && for_this.is_none() {
                continue;
            }
            let Some(position) = assigned.iter().position(|entry| entry.slot == Some(index)) else {
                continue;
            };
            let Type::Function(template) = crate::declared::substitute_within(&parameter.ty, map)
            else {
                continue;
            };
            let mut supplied = Vec::new();
            let mut kept = Vec::new();
            let mut excluded = Vec::new();
            if let Some((slot, declaration)) = for_this {
                (supplied, kept) = self.read_dependent_entries((slot, places), assigned);
                excluded = pack_exclusions(declaration, map);
            }
            let arguments: Vec<_> = supplied
                .iter()
                .map(|(offset, value)| (assigned[*offset].name_text(), value))
                .collect();
            let anonymous_entries: Vec<_> = supplied
                .iter()
                .map(|(offset, _)| &assigned[*offset])
                .filter(|entry| entry.forwarded.is_none() && entry.value.ungrouped().lambda())
                .map(|entry| &entry.value)
                .collect();
            let result_shapes =
                if for_this.is_some() && evidence.as_ref().is_some_and(|value| !value.is_empty()) {
                    self.sibling_result_shapes(
                        signature,
                        match &parameter.ty {
                            Type::Function(written) => written.result.as_ref(),
                            _ => None,
                        },
                        map,
                        assigned.iter().filter_map(|entry| {
                            Some((&signature.parameters[entry.slot?].ty, &entry.value))
                        }),
                    )
                } else {
                    Vec::new()
                };
            // GEN-18, GEN-34.3: the trial of an anonymous function's inputs
            // asks the laws of the other functions too.
            let written = assigned[position].value.ungrouped();
            let law_inputs = if for_this.is_some() && (written.reference() || written.lambda()) {
                self.callback_law_inputs(
                    callable,
                    defaulted,
                    index,
                    assigned
                        .iter()
                        .zip(values.iter())
                        .filter_map(|(entry, value)| {
                            let known = value
                                .as_ref()
                                .or_else(|| entry.forwarded.as_ref().map(|(_, value)| value));
                            Some((entry.slot?, &entry.value, known))
                        }),
                )
            } else {
                Vec::new()
            };
            // FN-8d, ERR-9: while an exclusion is unknown the pack's keys are
            // not, so what the callback's selection reports is taken back;
            // the call reports that exclusion alone.
            let unknown = for_this.is_some_and(|(_, pack)| unknown_exclusion(pack, map));
            let mark = unknown.then(|| self.mark());
            // OPS-2, GEN-17: what a structural `==` the callback reaches
            // compares part by part is checked once the shared packs
            // have settled, where a mismatch with them is the report.
            let inputs = CallbackInputs {
                supplied: for_this.is_some().then_some(&arguments),
                anonymous_entries: &anonymous_entries,
                excluded: &excluded,
                evidence: evidence.as_ref().filter(|_| for_this.is_some()),
                inferred: None,
                result_shapes: &result_shapes,
                law_inputs: &law_inputs,
            };
            let mut callback = self.with_position(Modes::DEFER_PARTS, true, |typer| {
                typer.function_argument_with_inputs(&assigned[position].value, &template, &inputs)
            });
            // Whether the callback's part check waits for the shared
            // packs: not where its reading was taken back, nor where its
            // reflected pack's count rejects it below, wherever that is
            // reported (GEN-10).
            let mut defer = mark.is_none();
            if let Some(mark) = mark {
                self.take_back(mark, false);
            }
            let mut reflected = reflect(&template, &callback.ty);
            if let Some((slot, _)) = for_this {
                match bind(program, &template, &callback, &arguments, &excluded) {
                    Ok(bound) => {
                        reflected = bound.reflected;
                        let mut captured = bound.captured;
                        let own_named = bound.own_named;
                        // FN-8d, ERR-9: an exclusion that read as unknown
                        // leaves the keys unknown, and so what they reach.
                        rejected |= !unknown
                            && !self.read_plain_functions(
                                &callback,
                                &supplied,
                                &mut captured,
                                assigned,
                                values,
                            );
                        // FN-8, TST-5, UNIT-8: only after matching callback keys
                        // can an entry be known to omit its input or supply ticks.
                        let evaluating = matches!(places.patterns[slot], Type::Trace { .. });
                        let mut entries = Vec::new();
                        for ((offset, _), (key, mut ty)) in supplied.iter().zip(captured) {
                            let entry = &mut assigned[*offset];
                            if entry.forwarded.is_none() {
                                let input = match (&callback.ty, &key) {
                                    (Type::Function(actual), PackKey::Name(name)) => actual
                                        .ordinary_parameters()
                                        .find(|p| p.name() == Some(name)),
                                    _ => None,
                                };
                                if super::operands::written_null(&entry.value)
                                    && input.is_some_and(|p| {
                                        p.declared().map_or_else(
                                            || super::held::marks_omission(program, p.ty()),
                                            |declared| {
                                                super::held::null_is_omission(program, declared)
                                            },
                                        )
                                    })
                                {
                                    entry.omitted = true;
                                    continue;
                                }
                                // FN-8, TST-5: a positional pack has numbered keys.
                                // Its reflection supplies the type of each position.
                                if evaluating
                                    && let Some(cell) = input.map(|p| p.ty()).or_else(|| {
                                        reflected.iter().find(|(k, _)| k == &key).map(|(_, ty)| ty)
                                    })
                                    && super::held::signal_cell(cell)
                                {
                                    ty = cell.clone();
                                }
                            }
                            if let Some((index, recorded)) = &mut entry.pack {
                                *index = entries.len();
                                *recorded = key.clone();
                            }
                            entries.push((key, ty));
                        }
                        if let Some(slot) =
                            type_pack(&signature.parameters[slot], &signature.generics)
                        {
                            packs.push(TypePackArgument::keyed(slot, entries));
                        }
                        specialize_named_pack(&mut callback, own_named);
                    }
                    Err(Fault::Deferred) => {}
                    // FN-8d, ERR-9: an exclusion that read as unknown, a
                    // constant of the wrong type, leaves the keys unknown.
                    // The call reports that mismatch, not what follows.
                    Err(_) if unknown => {}
                    Err(fault) => {
                        rejected = true;
                        let sites: Vec<_> = supplied
                            .iter()
                            .map(|(offset, _)| {
                                let entry = &assigned[*offset];
                                let at = Location::new(
                                    self.env.file,
                                    entry
                                        .name
                                        .as_ref()
                                        .map_or_else(|| entry.value.span(), |token| token.span),
                                );
                                (at, entry.name_text())
                            })
                            .collect();
                        self.dependent_fault((name, list), &callback, (&sites, &excluded), &fault)
                    }
                }
            }
            if let Some(reflects) = &template.named_pack
                && let Some(slot) = signature
                    .generics
                    .iter()
                    .position(|generic| generic.at == reflects.at)
            {
                let generic = &signature.generics[slot];
                let bounds = reflected_bounds(reflects, generic);
                let mut reflected = reflected_argument(slot, &template, &callback.ty, reflected);
                if let Type::Function(actual) = &callback.ty {
                    reflected.forwarded_from = actual.named_pack.as_ref().map(|pack| pack.at);
                }
                // FN-8d, ERR-9: while an exclusion is unknown, an unresolved
                // callback can appear as an empty reflected pack. GEN-10's
                // cardinality check waits for the resolved reflection.
                // ERR-9: a callback that failed to read has an unknown type
                // and reflects nothing; its read reported the failure (#1762).
                let read = !matches!(callback.ty, Type::Unknown | Type::Hole);
                if reflected.forwarded_from.is_none() && !unknown && read {
                    let count = reflected.types.len() as u64;
                    let counted = self.results.diagnostics.len();
                    // GEN-10, ERR-9: the pack's own bound is one fact,
                    // reported at the first callback that breaks it; the
                    // bound a function type writes is that callback's.
                    let held = if bound_reported.contains(&slot) {
                        reflects.bounds
                    } else {
                        bounds
                    };
                    self.check_pack_count(
                        list,
                        &reflects.name,
                        held,
                        &vec![callback.at; reflected.types.len()],
                    );
                    let reported = self.results.diagnostics.len();
                    if reported != counted && !admits(declared_bounds(generic), count) {
                        bound_reported.insert(slot);
                    }
                    defer &= admits(bounds, count);
                    owned.extend(counted..reported);
                }
                // ERR-9: a failed callback supplies no keys. An empty
                // pack would make a sibling Ps[key] report pack.name.
                if read {
                    packs.push(reflected);
                }
            }
            if defer {
                deferred.push(position);
            } else if self.modes.defer_parts()
                && matches!(callback.kind, ExprKind::StaticCallable(_))
            {
                // FN-17, CTRL-12: this reading, kept while part checks
                // wait, keeps no callback its count rejected, so that a
                // kept lambda's replay does not check it (#1786).
                callback.kind = ExprKind::Unread;
            }
            values[position] = Some(callback);
            for (entry, value) in kept {
                values[entry].get_or_insert(value);
            }
        }
        packs.sort_by_key(|pack| pack.parameter);
        (packs, rejected, (deferred, owned))
    }

    /// FN-8b, GEN-17: reports the first callback with a fixed input that the
    /// call leaves out ([`missing_fixed_input`]), and whether there is one.
    pub(super) fn leaves_out_fixed_input(
        &mut self,
        call: (&TokenSite, &SourceUse),
        (module, _, signature): Candidate<'_>,
        assigned: &[Assigned],
        values: &[Option<Expr>],
    ) -> bool {
        let dependent = dependent_slot(&self.env.program.modules[module], signature);
        let missing = assigned.iter().zip(values).find_map(|(entry, value)| {
            let (slot, callback) = (entry.slot?, value.as_ref()?);
            let index =
                missing_fixed_input(signature, (slot, dependent), &callback.ty, |position| {
                    (assigned.iter())
                        .filter(|entry| entry.slot == Some(position))
                        .map(Assigned::name_text)
                        .collect()
                })?;
            Some((callback, index))
        });
        if let Some((callback, index)) = missing {
            self.dependent_fault(call, callback, (&[], &[]), &Fault::Missing(index));
        }
        missing.is_some()
    }

    /// FN-8, GEN-17: reads the entries of the pack at `slot`, which is declared
    /// for a callback, for the types that select the callback. Gives each with
    /// its position among `assigned`, and again those that are not read again in
    /// their place.
    ///
    /// EXPR-5: an entry that has its whole type, which does not turn on its
    /// place, stands as it is read, as an ordinary argument does. So calls that
    /// nest in such packs are read once. Any other is taken back and read again
    /// where the key it takes is known, which the construct's allowance bounds.
    fn read_dependent_entries(
        &mut self,
        (slot, places): (usize, &Places),
        assigned: &[Assigned],
    ) -> (ReadEntries, ReadEntries) {
        // The pack takes each entry's own type, unless the call writes the
        // types or another argument says what they are.
        let own_types = places.written_pack.is_none()
            && !matches!(
                places.patterns[slot],
                Type::Trace { .. } | Type::Endpoint(_)
            )
            && places.slots[slot].type_pack.is_some_and(|generic| {
                let at = places.generics[generic].at;
                (places.patterns.iter().enumerate())
                    .all(|(index, pattern)| index == slot || !mentions(pattern, &[at]))
            });
        // CTRL-10: a block may assign what a later entry reads, so with one all
        // are read in turn and taken back together.
        let ordered = assigned
            .iter()
            .any(|entry| has_ordered_block(&entry.value))
            .then(|| self.mark());
        let mut supplied = Vec::new();
        let mut kept = Vec::new();
        let mut again = Vec::new();
        for (position, entry) in assigned.iter().enumerate() {
            if entry.slot != Some(slot) {
                continue;
            }
            let node = &entry.value;
            if let Some((_, value)) = &entry.forwarded {
                supplied.push((position, value.clone()));
                continue;
            }
            if node.ungrouped().lambda() {
                let unread = Expr::unsettled(ExprKind::Unread, Type::Unknown, node.at());
                supplied.push((position, unread));
                continue;
            }
            let mark = ordered.is_none().then(|| self.mark());
            let reported = self.results.diagnostics.len();
            let place = Some((&places.slots[slot], false));
            let value = self
                .argument(Some(slot), node, place, Takes::Parameters)
                .value;
            let function =
                matches!(value.ty, Type::Function(_)) || self.deferred_pack_function(node);
            let stands = own_types
                && mark.is_some()
                && !function
                && self.results.diagnostics.len() == reported
                && whole(&value.ty)
                && !typed_by_place(node);
            if stands {
                kept.push((position, value.clone()));
            } else {
                if let Some(mark) = mark {
                    self.take_back(mark, false);
                }
                if !function {
                    again.push((position, value.ty.clone()));
                }
            }
            supplied.push((position, value));
        }
        if let Some(mark) = ordered {
            self.take_back(mark, false);
        }
        for (position, ty) in again {
            // The call is rejected with the report of the spent allowance.
            if !self.may_reread() {
                let at = assigned[position].value.at();
                kept.push((position, Expr::unsettled(ExprKind::Unread, ty, at)));
            }
        }
        (supplied, kept)
    }

    /// Gives each entry the call `list` writes to its parameter of `signature`,
    /// a declaration of `unit`: by its name, or in turn. Those are bound before
    /// a pack's entries (FN-19b). FN-18: "every argument in the parentheses
    /// after that function is the function's own". An entry that gives a generic
    /// value parameter (GEN-8) is given to none.
    pub(super) fn written_entries(
        &self,
        unit: &Module,
        signature: &Signature,
        list: &SourceUse,
    ) -> WrittenEntries {
        let dependent = pack_and_callback(unit, signature);
        let function = dependent.and_then(|(_, function)| function);
        let mut written = WrittenEntries {
            duplicates: Vec::new(),
            inputs: vec![None; signature.parameters.len()],
            named_left: Vec::new(),
            positional_left: Vec::new(),
            functions_own: false,
        };
        // EXPR-10, FN-18: reserve the ordinary positions up to the
        // callback before assigning braced names, as in assign_dependent.
        let entries = self.call_entries(list);
        let positions = entries.iter().filter(|(_, name, _)| name.is_none()).count();
        let reserved = signature
            .positional_parameters()
            .take_while(|(slot, _)| function.is_none_or(|last| *slot <= last))
            .take(positions)
            .last()
            .map(|(slot, _)| slot);
        for (brace, name, value) in entries {
            let slot = match &name {
                _ if written.functions_own && !brace => None,
                Some(name) => {
                    let name = name.text.as_ref();
                    if given_generic(signature, (brace, name), dependent.is_some()).is_some() {
                        continue;
                    }
                    signature.parameters.iter().position(|parameter| {
                        parameter.pack.is_none()
                            && (brace || !parameter.configuration)
                            && parameter.name == name
                    })
                }
                None => (signature.positional_parameters())
                    .map(|(slot, _)| slot)
                    .find(|&slot| written.inputs[slot].is_none()),
            };
            match slot {
                Some(slot) => {
                    if brace
                        && !signature.parameters[slot].configuration
                        && reserved.is_some_and(|last| slot <= last)
                        && let Some(name) = name
                    {
                        written.duplicates.push(name);
                        continue;
                    }
                    written.inputs[slot] = Some(value);
                    written.functions_own |= !brace && function == Some(slot);
                }
                None => match name {
                    Some(name) => written.named_left.push((name.text.to_string(), value)),
                    None => written.positional_left.push(value),
                },
            }
        }
        written
    }

    /// FN-18, FN-19b: a call that gives on a pack is checked once an
    /// instance supplies the pack's entries. A parameter that no entry can
    /// reach is left with nothing in every instance, and is reported where
    /// the call is written, as the instance would report it (EXPR-2).
    ///
    /// FN-4: in composition the entries may decide which definition of a
    /// pair the call takes, so one of a pair is reported only where neither
    /// definition is given it. What one alone lacks is the instance's to say.
    pub(super) fn check_unreached_parameters(
        &mut self,
        name: &TokenSite,
        list: &SourceUse,
        (module, declaration): (usize, usize),
        paired: impl FnOnce() -> Option<usize>,
    ) {
        let (mut missing, mut duplicates) = self.unreached_parameters(list, (module, declaration));
        if missing.is_empty() && duplicates.is_empty() {
            return;
        }
        if let Some(other) = paired() {
            let (lacks, repeated) = self.unreached_parameters(list, (module, other));
            duplicates.retain(|name| repeated.iter().any(|other| name.span == other.span));
            missing.retain(|parameter| lacks.contains(parameter));
        }
        for duplicate in duplicates {
            self.results.diagnostics.emit(error(
                Category::Name,
                codes::ARGUMENT_DUPLICATE,
                Location::new(self.env.file, duplicate.span),
                format!("`{}` is given twice", duplicate.text),
                "EXPR-2",
            ));
        }
        for parameter in missing {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::ARGUMENT_MISSING,
                Location::new(self.env.file, name.span),
                given_none(name, parameter, Takes::Parameters.noun()),
                "EXPR-2",
            ));
        }
    }

    /// The names of the parameters that a call giving on a pack leaves with
    /// nothing whatever the pack holds. FN-18: once the parentheses give the
    /// function, all that follows, the pack's entries among them, is the
    /// function's own, so what must be given and is not by then never is.
    /// None where the call does not write the function: the pack may hold it.
    fn unreached_parameters(
        &self,
        list: &SourceUse,
        (module, declaration): (usize, usize),
    ) -> (Vec<&'a str>, Vec<TokenSite>) {
        let program = self.env.program;
        let unit = &program.modules[module];
        let Some(Detail::Callable(signature)) = unit.details.get(declaration) else {
            return Default::default();
        };
        let written = self.written_entries(unit, signature, list);
        if !written.functions_own {
            return (Vec::new(), written.duplicates);
        }
        let missing = signature
            .positional_parameters()
            .filter(|&(index, parameter)| {
                written.inputs[index].is_none() && must_be_given(parameter)
            })
            .map(|(_, parameter)| parameter.name.as_str())
            .collect();
        (missing, written.duplicates)
    }

    /// FN-17e condition 2: as [`Self::read_forwarded_functions`], for the
    /// call of a plain function. `supplied` are the pack's arguments by
    /// their written position and `captured` their entries, whose types the
    /// functions read here complete. False when an entry was rejected.
    fn read_plain_functions(
        &mut self,
        callback: &Expr,
        supplied: &[(usize, Expr)],
        captured: &mut [(PackKey, Type)],
        assigned: &[Assigned],
        values: &mut [Option<Expr>],
    ) -> bool {
        let Type::Function(actual) = &callback.ty else {
            return true;
        };
        let reported = self.results.diagnostics.len();
        for ((offset, _), (key, ty)) in supplied.iter().zip(captured.iter_mut()) {
            let entry = &assigned[*offset];
            if entry.forwarded.is_some() || !self.deferred_pack_function(&entry.value) {
                continue;
            }
            if let Some(value) = self.pack_function(&entry.value, actual, key) {
                *ty = value.ty.clone();
                values[*offset] = Some(value);
            }
        }
        if self.results.diagnostics.len() == reported {
            let entries: Vec<_> = supplied
                .iter()
                .zip(captured.iter())
                .map(|((offset, value), (key, _))| (values[*offset].as_ref().unwrap_or(value), key))
                .collect();
            self.forwarded_function_laws_met(callback, &entries);
        }
        self.results.diagnostics.len() == reported
    }

    /// FN-8 and FN-17: read each written function in a pack declared for a
    /// callback against the callback parameter its key reaches. A pack
    /// gives each entry its argument as a call of the callback does, so a
    /// function reaches only a parameter that takes one, and is read
    /// against that parameter's function type. Its type then enters the
    /// pack, so the instance's body checks the call it reaches (FN-19).
    /// False when an entry was rejected.
    pub(super) fn read_forwarded_functions(
        &mut self,
        (module, signature): (usize, &Signature),
        given: &mut [Given],
        slots: &[Option<usize>],
        packs: &mut [TypePackArgument],
    ) -> bool {
        let reported = self.results.diagnostics.len();
        let declared = &self.env.program.modules[module];
        let Some(dependent) = dependent_slot(declared, signature) else {
            return true;
        };
        let function = declared.dependent_packs[&signature.parameters[dependent].at].function;
        let Some(callback) = signature
            .parameters
            .iter()
            .position(|parameter| parameter.at == function)
            .and_then(|slot| slots.iter().position(|given| *given == Some(slot)))
        else {
            return true;
        };
        let Type::Function(actual) = given[callback].value.ty.clone() else {
            return true;
        };
        let Some(pack) = type_pack(&signature.parameters[dependent], &signature.generics)
            .and_then(|generic| packs.iter_mut().find(|pack| pack.parameter == generic))
        else {
            return true;
        };
        let supplied = slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| (*slot == Some(dependent)).then_some(index));
        for (entry, index) in supplied.enumerate() {
            if !self.forwarded_function(&given[index]) {
                continue;
            }
            let Some(node) = given[index].node.clone() else {
                continue;
            };
            let Some(key) = pack.keys.get(entry) else {
                continue;
            };
            if let Some(value) = self.pack_function(&node, &actual, key) {
                pack.types[entry] = value.ty.clone();
                given[index].value = value;
            }
        }
        if self.results.diagnostics.len() == reported {
            let entries: Vec<_> = slots
                .iter()
                .zip(given.iter())
                .filter(|(slot, _)| **slot == Some(dependent))
                .map(|(_, entry)| &entry.value)
                .zip(&pack.keys)
                .collect();
            self.forwarded_function_laws_met(&given[callback].value, &entries);
        }
        self.results.diagnostics.len() == reported
    }

    /// FN-17e condition 2: read the function at `node` against the
    /// parameter of `actual` that its key reaches. A parameter taking a
    /// value reads it as a value. A named pack of the callback's own
    /// has no single parameter type to read against.
    fn pack_function(
        &mut self,
        node: &SourceUse,
        actual: &FunctionType,
        key: &PackKey,
    ) -> Option<Expr> {
        let reached = actual.parameters.iter().find(|input| {
            let packed = input.declared().and_then(|parameter| parameter.pack);
            match key {
                PackKey::Name(name) => input.name() == Some(name.as_str()) && packed.is_none(),
                PackKey::Position(_) => packed == Some(Pack::Positional),
            }
        });
        let Some(reached) = reached else {
            // A matched name in the callback's own named pack has no
            // function template. Read the lambda, or the function
            // parameter, as a value (FN-17).
            return (node.ungrouped().lambda() || self.names_function_parameter(node))
                .then(|| self.read_source(node, Some(&Type::Unknown)));
        };
        let Type::Function(template) = reached.ty() else {
            // FN-17: the parameter it reaches takes no function, and
            // the entry is read there as a value is.
            return Some(self.read_source(node, Some(&Type::Unknown)));
        };
        let mut value = self.function_argument(node, template);
        // FN-17: the function given has the function type's
        // parameter and result types, so its entry is of that type.
        if matches!(value.ty, Type::Function(_)) {
            value.ty = reached.ty().clone();
        }
        Some(value)
    }

    /// GEN-18 condition 2, FN-17e condition 2: the `requires` of the
    /// function `callback`, where it asks a law of its own parameter,
    /// judged with the functions that `entries`, the pack declared for the
    /// callback, give it by key. The law is not known where the callback
    /// is read, before the pack binds that parameter. One of a parameter
    /// `entries` gives no function is not asked.
    fn forwarded_function_laws_met(&mut self, callback: &Expr, entries: &[(&Expr, &PackKey)]) {
        let ExprKind::StaticCallable(target) = &callback.kind else {
            return;
        };
        let Callee::Function {
            module,
            declaration,
            generics,
            type_packs,
            ..
        } = target.as_ref()
        else {
            return;
        };
        let target = (*module, *declaration);
        if self.function_laws(target, &[]).is_empty() {
            return;
        }
        let Detail::Callable(signature) = &self.env.program.modules[target.0].details[target.1]
        else {
            return;
        };
        let arguments: Vec<_> = entries
            .iter()
            .filter_map(|(value, key)| {
                let PackKey::Name(name) = key else {
                    return None;
                };
                let slot = signature
                    .parameters
                    .iter()
                    .position(|parameter| parameter.name == *name)?;
                Some(crate::hir::Argument {
                    parameter: Some(slot),
                    pack: None,
                    value: (*value).clone(),
                })
            })
            .collect();
        // FN-8d: a parameter the pack leaves out is given no function here.
        self.given_on_requires_met(callback.at, target, (generics, type_packs), &arguments);
    }

    /// FN-17e: a pack entry can defer an anonymous function until matching
    /// finds its template. Ordinary unknown operands still read its body.
    /// So does the name of a function parameter, which condition 1 lets the
    /// body give on to a parameter that takes a function.
    pub(super) fn deferred_pack_function(&self, node: &SourceUse) -> bool {
        node.ungrouped().lambda()
            || self.deferred_function(node)
            || self.names_function_parameter(node)
    }

    /// Whether `node` is the name of a parameter of function type (FN-17).
    fn names_function_parameter(&self, node: &SourceUse) -> bool {
        let name = node.ungrouped();
        name.is_name()
            && self
                .source_local(&name)
                .is_some_and(|local| matches!(self.flow.locals()[local].ty, Type::Function(_)))
    }

    /// A function written in a pack declared for a callback, not yet read
    /// against the callback parameter it reaches (FN-8, FN-17).
    pub(super) fn forwarded_function(&self, given: &Given) -> bool {
        !given.by_function
            && matches!(given.value.kind, ExprKind::Unread)
            && given
                .node
                .as_ref()
                .is_some_and(|node| self.deferred_pack_function(node))
    }

    /// Check reflected bounds and written member types now that the
    /// caller has supplied the pack's keys (GEN-10, GEN-17).
    pub(super) fn check_forwarded_packs(
        &mut self,
        at: Location,
        (module, declaration): (usize, usize),
        arguments: &[GenericArgument],
        packs: &[TypePackArgument],
    ) {
        let unit = &self.env.program.modules[module];
        let Detail::Callable(signature) = &unit.details[declaration] else {
            return;
        };
        let before = self.results.diagnostics.len();
        for parameter in &signature.parameters {
            let Type::Function(template) = &parameter.ty else {
                continue;
            };
            let Some(reflects) = &template.named_pack else {
                continue;
            };
            for pack in packs.iter().filter(|pack| pack.forwarded_from.is_none()) {
                let generic = &signature.generics[pack.parameter];
                if generic.at == reflects.at {
                    self.check_pack_count_at(
                        at,
                        &reflects.name,
                        reflected_bounds(reflects, generic),
                        pack.types.len() as u64,
                    );
                }
            }
        }
        if self.results.diagnostics.len() == before {
            let map: Vec<_> = signature
                .generics
                .iter()
                .map(|generic| generic.at)
                .zip(arguments)
                .collect();
            let reflected = PackTypes::new(&signature.generics, packs);
            if let Some(fault) =
                reflected.written_member_fault(self.env.program, unit, declaration, &map)
            {
                self.pack_member_fault(at, &fault);
            }
        }
    }

    /// Report a failure in the operator's public dependent call shape.
    pub(super) fn operator_pack_fault(
        &mut self,
        call: (&TokenSite, &SourceUse),
        given: &[Given],
        fault: &OperatorFault,
    ) {
        let sites: Vec<_> = fault
            .supplied
            .iter()
            .map(|&index| (given[index].value.at, given[index].key.name()))
            .collect();
        let without: Vec<&str> = fault.without.iter().map(String::as_str).collect();
        let callback = &given[fault.callback].value;
        self.dependent_fault(call, callback, (&sites, &without), &fault.fault);
    }

    /// Report callback matching problems at their original argument.
    fn dependent_fault(
        &mut self,
        (name, list): (&TokenSite, &SourceUse),
        callback: &Expr,
        (supplied, without): (&[(Location, Option<&str>)], &[&str]),
        fault: &Fault,
    ) {
        let call = Location::new(self.env.file, name.span);
        let closing = Location::new(
            self.env.file,
            hgl_source::Span::new(list.span().end - 1, list.span().end),
        );
        let at = |index: usize| supplied[index].0;
        let given_name = |index: usize| supplied[index].1.unwrap_or("argument");
        let parameter = |index| match &callback.ty {
            Type::Function(actual) => actual
                .parameters
                .get(index)
                .and_then(crate::FunctionParameter::name)
                .unwrap_or("argument"),
            _ => "argument",
        };
        let report = match *fault {
            Fault::Deferred => return,
            Fault::Order(index)
                if self.results.diagnostics.as_slice().iter().any(|reported| {
                    reported.primary == at(index) && reported.code.as_str() == codes::ARGUMENT_ORDER
                }) =>
            {
                return;
            }
            Fault::Order(index) => error(
                Category::Type,
                codes::ARGUMENT_ORDER,
                at(index),
                "an argument with no name follows a named one".into(),
                "EXPR-2",
            ),
            Fault::Unexpected(index) => error(
                Category::Type,
                codes::ARGUMENT_UNEXPECTED,
                at(index),
                "the callback has no parameter for this positional argument".into(),
                "FN-8",
            ),
            Fault::Unknown(index) => error(
                Category::Name,
                codes::ARGUMENT_UNKNOWN,
                at(index),
                format!(
                    "the callback has no available parameter `{}`",
                    given_name(index)
                ),
                "FN-8",
            )
            .seeking(
                given_name(index),
                among_available(callback, list.owner, supplied, without),
            ),
            Fault::Duplicate(index) => error(
                Category::Name,
                codes::ARGUMENT_DUPLICATE,
                at(index),
                format!("`{}` is given twice", given_name(index)),
                "EXPR-2",
            ),
            Fault::Missing(index) => error(
                Category::Type,
                codes::ARGUMENT_MISSING,
                call,
                format!(
                    "the callback is given no `{}`, a parameter with no default",
                    parameter(index)
                ),
                "FN-8",
            ),
            Fault::Cardinality {
                parameter: index,
                count,
                bounds,
                excess,
            } => error(
                Category::Type,
                codes::PACK_CARDINALITY,
                excess.map_or(closing, at),
                format!(
                    "the callback's pack `{}` takes {} but is given {count}",
                    parameter(index),
                    if let Some(upper) = bounds.1 {
                        format!("from {} through {upper} arguments", bounds.0)
                    } else {
                        format!("at least {} arguments", bounds.0)
                    }
                ),
                "GEN-10",
            ),
        };
        self.results.diagnostics.emit(report);
    }
}

/// The parameter names a dependent pack leaves for the enclosing declaration.
pub(super) fn pack_exclusions<'a>(
    dependent: &crate::program::DependentPack,
    map: &[(Location, &'a GenericArgument)],
) -> Vec<&'a str> {
    dependent
        .without
        .iter()
        .filter_map(|at| map.iter().find(|(declared, _)| declared == at))
        .filter_map(|(_, argument)| match argument {
            GenericArgument::Constant(constant) => Some(&constant.value),
            _ => None,
        })
        .flat_map(exclusion_names)
        .collect()
}

/// True when a constant of a pack's `without` clause read as unknown, as
/// one of the wrong type does (FN-8d).
fn unknown_exclusion(
    dependent: &crate::program::DependentPack,
    map: &[(Location, &GenericArgument)],
) -> bool {
    dependent.without.iter().any(|at| {
        map.iter().any(|(declared, argument)| {
            declared == at
                && matches!(argument, GenericArgument::Constant(constant)
                    if matches!(constant.value, ConstantValue::Unknown))
        })
    })
}

/// The names supplied by one constant in a `without` clause (FN-8).
pub(super) fn exclusion_names(value: &ConstantValue) -> Vec<&str> {
    match value {
        ConstantValue::Str(name) => vec![name.as_str()],
        ConstantValue::StringSet(names) => names.iter().map(String::as_str).collect(),
        _ => Vec::new(),
    }
}

/// Install the callback's own resolved named pack without changing its identity.
pub(super) fn specialize_named_pack(callback: &mut Expr, pack: Option<TypePackArgument>) {
    let Some(pack) = pack else { return };
    let ExprKind::StaticCallable(callee) = &mut callback.kind else {
        return;
    };
    let (Callee::Function { type_packs, .. } | Callee::Candidate { type_packs, .. }) =
        std::sync::Arc::make_mut(callee)
    else {
        return;
    };
    if let Some(given) = type_packs
        .iter_mut()
        .find(|given| given.parameter == pack.parameter)
    {
        *given = pack;
    }
}

/// The static callback and the two packs that its matching determines.
#[derive(Debug, PartialEq)]
pub(super) struct Bound<'a> {
    /// The selected callback, with its existing specialization and identity.
    pub(super) callee: &'a Callee,
    /// Ps, in declaration order followed by the positions of its own pack.
    pub(super) reflected: Vec<(PackKey, Type)>,
    /// As, in the order the arguments were written, with their original types.
    pub(super) captured: Vec<(PackKey, Type)>,
    /// The entries that belong to the callback's own generic named pack.
    pub(super) own_named: Option<TypePackArgument>,
}

/// A problem to report at the argument or call responsible for it.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Fault {
    /// The callback or its function type is still open.
    Deferred,
    /// A positional argument follows a named one, at this argument index.
    Order(usize),
    /// No positional slot takes this argument index.
    Unexpected(usize),
    /// No parameter takes this named argument index.
    Unknown(usize),
    /// This argument index gives the same fixed parameter twice.
    Duplicate(usize),
    /// No argument gives this required parameter index.
    Missing(usize),
    /// A pack of the callback has the wrong number of arguments.
    Cardinality {
        /// The callback's pack parameter.
        parameter: usize,
        /// The number of arguments it was given.
        count: u64,
        /// Its inclusive lower and upper bounds.
        bounds: (u64, Option<u64>),
        /// The first excess argument, or the call's closing parenthesis.
        excess: Option<usize>,
    },
}

/// A fixed slot that participates in argument matching.
struct Ordinary<'a> {
    index: usize,
    name: &'a str,
    required: bool,
    configuration: bool,
    filled: bool,
}

/// GEN-17a: the first of `inputs`, the types of a declaration's parameters,
/// whose function type reads the type pack at `pack`: the function given
/// there names the entries of the pack.
pub(super) fn names_pack<'t>(
    mut inputs: impl Iterator<Item = &'t Type>,
    pack: Location,
) -> Option<usize> {
    inputs.position(|ty| reads_names(ty, pack))
}

/// Whether a function type in `ty` reads the type pack at `pack` (GEN-17).
pub(super) fn reads_names(ty: &Type, pack: Location) -> bool {
    ty.any_part(
        &|part| {
            matches!(part, Type::Function(function)
                if function.named_pack.as_ref().is_some_and(|named| named.at == pack))
        },
        &|_| false,
    )
}

/// Reflect the ordinary suffix of an unapplied callback (GEN-17). Its
/// own packs contribute types when a dependent call supplies arguments.
pub(super) fn reflect(template: &FunctionType, callback: &Type) -> Vec<(PackKey, Type)> {
    let Type::Function(actual) = callback else {
        return Vec::new();
    };
    actual
        .ordinary_parameters()
        .skip(template.parameters.len())
        .filter(|input| {
            input
                .declared()
                .is_none_or(|parameter| parameter.pack.is_none())
        })
        // An input the function type did not name is reached by its position
        // in the reflection, as a `tuple<Ps>` gives it (FN-17, GEN-17).
        .enumerate()
        .map(|(position, input)| {
            let key = input.name().map_or(PackKey::Position(position), |name| {
                PackKey::Name(name.to_string())
            });
            (key, input.ty().clone())
        })
        .collect()
}

/// Keep the original inputs excluded from a reflection for later forwarding.
pub(super) fn reflected_argument(
    parameter: usize,
    template: &FunctionType,
    callback: &Type,
    entries: Vec<(PackKey, Type)>,
) -> TypePackArgument {
    let mut pack = TypePackArgument::keyed(parameter, entries);
    if let Type::Function(actual) = callback {
        let fixed = template.parameters.len();
        let prefix = actual
            .ordinary_parameters()
            .take(fixed)
            .map(|input| {
                (
                    input.name().map(|name| PackKey::Name(name.to_string())),
                    input.ty().clone(),
                )
            })
            .collect();
        pack.reflected = Some(ReflectedInputs {
            fixed,
            prefix,
            // GEN-17a: `bind` gives a pack's entries their own positions,
            // and reads only a function that names each of its inputs.
            numbered_by_place: actual
                .ordinary_parameters()
                .any(|input| input.name().is_none()),
            forwarded: actual.named_pack.as_ref().map(|pack| pack.name.clone()),
        });
    }
    pack
}

/// What an unknown name among the arguments `supplied` to `callback` may be: a
/// parameter of it that neither another argument nor `without` takes (FN-8).
fn among_available(
    callback: &Expr,
    owner: crate::body::OwnerId,
    supplied: &[(Location, Option<&str>)],
    without: &[&str],
) -> Option<Among> {
    let (ExprKind::StaticCallable(callee), Type::Function(actual)) = (&callback.kind, &callback.ty)
    else {
        return None;
    };
    let named = supplied.iter().filter_map(|(_, name)| *name);
    let taken: Vec<String> = named
        .chain(without.iter().copied())
        .map(String::from)
        .collect();
    let positions = supplied.iter().filter(|(_, name)| name.is_none()).count();
    let declared = match &**callee {
        Callee::Function {
            module,
            declaration,
            ..
        } => (*module, *declaration),
        // Its inputs have the names of the operator's parameters.
        Callee::Candidate { operator, .. } => *operator,
        // Its parameters are written in this call.
        Callee::Anonymous(_) => {
            let names = actual.parameters.iter().filter_map(|input| input.name());
            let free = names.filter(|name| !taken.iter().any(|one| one == *name));
            return Some(among_names(
                "the callback",
                "a parameter",
                free.skip(positions),
            ));
        }
        _ => return None,
    };
    let taken = (taken, positions);
    Some(among_given(
        "the callback",
        declared,
        owner,
        Section::Callback,
        taken,
    ))
}

/// Match the compile-time arguments of a dependent call (FN-8). Input
/// names and argument indices refer to the arguments left by the outer
/// call. The generic values of `without` have already been read as names.
pub(super) fn bind<'a>(
    program: &Program,
    template: &FunctionType,
    callback: &'a Expr,
    supplied: &[(Option<&str>, &Expr)],
    without: &[&str],
) -> Result<Bound<'a>, Fault> {
    let (ExprKind::StaticCallable(callee), Type::Function(actual)) = (&callback.kind, &callback.ty)
    else {
        return Err(Fault::Deferred);
    };
    if matches!(
        **callee,
        Callee::Parameter { .. } | Callee::Required { .. } | Callee::Unread
    ) || actual.named_pack.is_some()
    {
        return Err(Fault::Deferred);
    }
    let fixed = template.parameters.len();
    let mut reflected = Vec::new();
    let mut ordinary = Vec::new();
    let mut positional = None;
    let mut named = None;
    let mut position = 0;
    for (index, input) in actual.parameters.iter().enumerate() {
        let name = input.name().ok_or(Fault::Deferred)?;
        let parameter = input.declared();
        let configuration = parameter.is_some_and(|parameter| parameter.configuration);
        let in_pack = !configuration && position >= fixed;
        position += usize::from(!configuration);
        let excluded = without.contains(&name);
        match parameter.and_then(|parameter| parameter.pack) {
            Some(Pack::Positional) => {
                if !excluded && let Some(parameter) = parameter {
                    positional = Some((index, parameter));
                }
            }
            Some(Pack::Named) => {
                if !excluded && let Some(parameter) = parameter {
                    named = Some((index, parameter));
                }
            }
            None => {
                if in_pack {
                    reflected.push((PackKey::Name(name.to_string()), input.ty().clone()));
                }
                if !excluded {
                    // UNIT-8: nullable parameters can be omitted without a
                    // default. FN-15: a var parameter must always be given.
                    let required = parameter.is_some_and(|parameter| parameter.var)
                        || !parameter.is_some_and(|parameter| parameter.has_default)
                            && !matches!(input.ty(), Type::Nullable(_));
                    ordinary.push(Ordinary {
                        index,
                        name,
                        required,
                        configuration,
                        // FN-18, MESH-1.5: the reference or a default
                        // supplies configuration before FN-8 binds inputs.
                        filled: configuration,
                    });
                }
            }
        }
    }

    let mut captured = Vec::with_capacity(supplied.len());
    let mut positions = Vec::new();
    let mut names = Vec::new();
    let mut named_seen = false;
    for (index, (name, argument)) in supplied.iter().enumerate() {
        let key = if let Some(name) = name {
            named_seen = true;
            if let Some(slot) = ordinary.iter_mut().find(|slot| slot.name == *name) {
                if slot.configuration {
                    return Err(Fault::Unknown(index));
                }
                if slot.filled {
                    return Err(Fault::Duplicate(index));
                }
                slot.filled = true;
                PackKey::Name(slot.name.to_string())
            } else {
                let excluded = without.contains(name)
                    && actual.parameters.iter().any(|input| {
                        input.name() == Some(name)
                            && input
                                .declared()
                                .is_none_or(|parameter| parameter.pack.is_none())
                    });
                if named.is_none() || excluded {
                    return Err(Fault::Unknown(index));
                }
                if names.iter().any(|(previous, _)| previous == name) {
                    return Err(Fault::Duplicate(index));
                }
                names.push((*name, index));
                PackKey::Name((*name).to_string())
            }
        } else {
            if named_seen {
                return Err(Fault::Order(index));
            }
            if let Some(slot) = ordinary.iter_mut().find(|slot| !slot.filled) {
                slot.filled = true;
                PackKey::Name(slot.name.to_string())
            } else if positional.is_some() {
                let position = positions.len();
                positions.push(index);
                PackKey::Position(position)
            } else {
                return Err(Fault::Unexpected(index));
            }
        };
        captured.push((key, argument.ty.clone()));
    }
    if let Some(slot) = ordinary.iter().find(|slot| slot.required && !slot.filled) {
        return Err(Fault::Missing(slot.index));
    }

    let generics = callee
        .declaration()
        .and_then(|(module, declaration)| program.modules.get(module)?.details.get(declaration))
        .and_then(|detail| match detail {
            Detail::Callable(signature) => Some(signature.generics.as_slice()),
            _ => None,
        })
        .unwrap_or_default();

    if let Some((index, parameter)) = positional {
        let written = type_pack(parameter, generics).and_then(|generic| {
            callee
                .type_packs()
                .iter()
                .find(|pack| pack.parameter == generic)
        });
        let bounds = pack_bounds(parameter, generics, written);
        let count = positions.len() as u64;
        if count < bounds.0 || bounds.1.is_some_and(|maximum| count > maximum) {
            return Err(Fault::Cardinality {
                parameter: index,
                count,
                bounds,
                excess: bounds
                    .1
                    .and_then(|maximum| usize::try_from(maximum).ok())
                    .and_then(|maximum| positions.get(maximum))
                    .copied(),
            });
        }
        reflected.extend((0..positions.len()).map(|position| {
            let ty = written.map_or(&parameter.ty, |pack| &pack.types[position]);
            (PackKey::Position(position), ty.clone())
        }));
    }
    let mut own_named = None;
    if let Some((index, parameter)) = named {
        let bounds = pack_bounds(parameter, generics, None);
        let count = names.len() as u64;
        if count < bounds.0 || bounds.1.is_some_and(|maximum| count > maximum) {
            return Err(Fault::Cardinality {
                parameter: index,
                count,
                bounds,
                excess: bounds
                    .1
                    .and_then(|maximum| usize::try_from(maximum).ok())
                    .and_then(|maximum| names.get(maximum))
                    .map(|(_, index)| *index),
            });
        }
        // FN-8: its own named pack takes the types the arguments already
        // have and reflects the keys in the order they are written.
        let entries = names.into_iter().map(|(_, index)| captured[index].clone());
        if let Some(generic) = type_pack(parameter, generics) {
            own_named = Some(TypePackArgument::keyed(generic, entries.clone().collect()));
        }
        reflected.extend(entries);
    }
    Ok(Bound {
        callee,
        reflected,
        captured,
        own_named,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scalar;
    use crate::hir::{Stmt, ValueCategory};
    use crate::tests::analyse_callback;

    fn callback(program: &Program) -> (&FunctionType, &Expr) {
        let module = program.module("m").unwrap();
        let call = *module.scope["use_it"].first().unwrap();
        let [
            Stmt::Return {
                value: Some(value), ..
            },
        ] = module.bodies[call].as_ref().unwrap().statements.as_slice()
        else {
            panic!("use_it does not return the call");
        };
        let ExprKind::Call {
            callee, arguments, ..
        } = &value.kind
        else {
            panic!("use_it does not return a call");
        };
        let (callee_module, declaration) = callee.declaration().unwrap();
        let Detail::Callable(signature) = &program.modules[callee_module].details[declaration]
        else {
            panic!("inspect is not callable");
        };
        let Type::Function(template) = &signature.parameters[0].ty else {
            panic!("inspect has no function parameter");
        };
        (template, &arguments[0].value)
    }

    fn value(near: &Expr, ty: Scalar) -> Expr {
        Expr {
            kind: ExprKind::Unread,
            at: near.at,
            ty: Type::Scalar(ty),
            category: ValueCategory::Value,
            widened: false,
        }
    }

    fn entry(name: &str, ty: Scalar) -> (PackKey, Type) {
        (PackKey::Name(name.to_string()), Type::Scalar(ty))
    }

    #[test]
    fn a_stated_sequence_gets_only_the_keys_from_its_instance() {
        // GEN-17a: a tuple equality has already supplied the types.
        let program = analyse_callback(
            "module m\nconst fn relay<...Us>(g: const fn(...{Us}) -> bool) -> bool => true\n",
        );
        let module = program.module("m").unwrap();
        let Detail::Callable(signature) = &module.details[module.scope["relay"][0]] else {
            panic!("relay is not callable");
        };
        let supplied = TypePackArgument::keyed(0, vec![entry("a", Scalar::I64)]);
        let mut bound = TypePackArgument::positional(0, supplied.types.clone());
        bound.key_source = Some(signature.generics[0].at);
        bound.pending_keys = Some(Box::new(crate::hir::PendingPackKeys {
            start: 0,
            present: supplied.keys.clone(),
            absent: Vec::new(),
        }));
        // GEN-17b: a placeholder has no key, even at a known position.
        assert!(bound.member(&ConstantValue::Int(0)).is_none());
        let named = ConstantValue::Str("a".into());
        assert_eq!(bound.member(&named), supplied.types.first());
        // GEN-17b: the name alone gives no position in a mixed pack.
        let mut mixed = bound.clone();
        mixed.types.push(Type::Scalar(Scalar::Bool));
        mixed.keys.push(PackKey::Position(1));
        assert!(mixed.member(&named).is_none());
        // GEN-17a/b: position zero is occupied. Only the bool can be a.
        mixed
            .pending_keys
            .as_mut()
            .unwrap()
            .present
            .push(PackKey::Position(0));
        assert_eq!(mixed.member(&named), mixed.types.get(1));
        assert_eq!(
            mixed.pending_membership(&PackKey::Name("other".into())),
            Some(false)
        );
        assert_eq!(mixed.pending_membership(&PackKey::Position(2)), Some(false));
        let key = ConstantValue::Int(0);
        assert!(crate::constant::known_pack_membership(&bound, &key).is_none());
        PackTypes::new(&signature.generics, std::slice::from_ref(&supplied))
            .place_forwarded(&mut bound);
        assert_eq!(bound, supplied);
    }

    #[test]
    fn a_forwarded_sequence_keeps_its_keys_in_order() {
        // GEN-17a.2 (#5283): `total(scale: f64, values: ...f64)` has the
        // keys `scale, 0, 1, 2`. An input with no name is numbered as in
        // `reflect`, after the fixed inputs are taken.
        let program = analyse_callback(
            "module m\nconst fn relay<...Us>(g: const fn(...{Us}) -> bool) -> bool => true\n",
        );
        let module = program.module("m").unwrap();
        let Detail::Callable(signature) = &module.details[module.scope["relay"][0]] else {
            panic!("relay is not callable");
        };
        let name = || PackKey::Name("scale".to_string());
        let at = PackKey::Position;
        let real = Type::Scalar(Scalar::F64);
        let keyed = |keys: &[PackKey]| {
            let entries = keys.iter().map(|key| (key.clone(), real.clone()));
            TypePackArgument::keyed(0, entries.collect())
        };
        let reflected = |fixed: usize, prefix: &[Option<PackKey>], numbered_by_place: bool| {
            Some(ReflectedInputs {
                fixed,
                prefix: (prefix.iter().map(|key| (key.clone(), real.clone()))).collect(),
                numbered_by_place,
                forwarded: None,
            })
        };
        let forward = |given: &TypePackArgument, mut pack: TypePackArgument| {
            pack.forwarded_from = Some(signature.generics[0].at);
            PackTypes::new(&signature.generics, std::slice::from_ref(given))
                .place_forwarded(&mut pack);
            assert_eq!(pack.types, vec![real.clone(); pack.keys.len()]);
            pack
        };

        let mixed = [name(), at(0), at(1), at(2)];
        // The inputs in front of the given pack, its keys, the fixed inputs
        // of the function type that takes them, and the keys left for it.
        let own_pack = [
            (vec![], &mixed[..], 0, &mixed[..]),
            (vec![Some(name())], &mixed[1..], 0, &mixed[..]),
            (vec![], &mixed[..], 1, &mixed[1..]),
            (vec![], &mixed[..], 2, &mixed[1..3]),
        ];
        let by_place = [
            // Keys as in the second row above, but of an input with no name.
            (vec![Some(name())], &[at(0)][..], 0, &[name(), at(1)][..]),
            // An input with no name takes position 0.
            (vec![None], &[at(0)][..], 0, &[at(0), at(1)][..]),
            (vec![None], &[at(0)][..], 1, &[at(0)][..]),
            (vec![], &[at(0), at(1)][..], 1, &[at(0)][..]),
            // Its position counts the names left before it, not those taken.
            (
                vec![Some(name()), None],
                &mixed[..0],
                0,
                &[name(), at(1)][..],
            ),
            (vec![Some(name()), None], &mixed[..0], 1, &[at(0)][..]),
            (
                vec![None, Some(name())],
                &[at(0)][..],
                0,
                &[at(0), name(), at(2)][..],
            ),
            (
                vec![None, Some(name())],
                &[at(0)][..],
                1,
                &[name(), at(1)][..],
            ),
            (vec![None], &[name(), at(1)][..], 1, &[name(), at(1)][..]),
            (vec![], &[name(), at(1)][..], 1, &[at(0)][..]),
        ];
        let rows = (own_pack.into_iter().map(|row| (false, row)))
            .chain(by_place.into_iter().map(|row| (true, row)));
        for (by_place, (prefix, keys, fixed, expected)) in rows {
            let mut given = keyed(keys);
            given.reflected = reflected(prefix.len(), &prefix, by_place);
            let mut pack = keyed(&[]);
            // The origin is that of the inputs given, not of the receiver.
            pack.reflected = reflected(fixed, &[], !by_place);
            let pack = forward(&given, pack);
            assert_eq!(pack.keys, expected, "{prefix:?} {keys:?} {fixed}");
            let inputs = pack.reflected.unwrap();
            assert_eq!(inputs.prefix.len(), fixed);
            assert_eq!(inputs.numbered_by_place, by_place);
        }
        // A tuple's capture has the callback's keys without its reflection.
        // `scale, 1` is an input's place there too, also when given on again.
        let mut first = keyed(&[]);
        first.reflected = reflected(0, &[], false);
        let first = forward(&keyed(&[name(), at(1)]), first);
        assert!(first.reflected.as_ref().unwrap().numbered_by_place);
        let mut second = keyed(&[]);
        second.reflected = reflected(0, &[], false);
        assert_eq!(forward(&first, second).keys, [name(), at(1)]);
        // A pack that reflects no function takes the entries after its own.
        for (own, keys, expected) in [
            (&mixed[..0], &mixed[..], &mixed[..]),
            (&mixed[..1], &mixed[1..], &mixed[..]),
            (&mixed[..2], &mixed[1..3], &mixed[..]),
        ] {
            assert_eq!(forward(&keyed(keys), keyed(own)).keys, expected);
        }
    }

    #[test]
    fn a_forwarded_position_keeps_the_origin_of_its_input() {
        // GEN-17a, GEN-7e (#5283): past the fixed `scale`, an input with no
        // name and an entry of a function's own pack both have the key 0. A
        // function type with no fixed input has the keys of a direct
        // reflection of each.
        let program = analyse_callback(
            "module m
const fn inspect<...Ps>(f: const fn(f64, ...{Ps}) -> i64) -> i64 => 1
const fn stated(h: const fn(scale: f64, f64) -> i64) -> i64 => 1
const fn total(scale: f64, values: ...f64) -> i64 => 1
const fn use_it() -> i64 => inspect(total)",
        );
        let signature = |name: &str| {
            let module = program.module("m").unwrap();
            let Detail::Callable(signature) = &module.details[module.scope[name][0]] else {
                panic!("{name} is not callable");
            };
            signature
        };
        let (template, total) = callback(&program);
        let whole = FunctionType {
            parameters: Vec::new(),
            ..template.clone()
        };
        let real = value(total, Scalar::F64);
        let supplied = [(None, &real), (None, &real)];
        let own = |template| {
            let bound = bind(&program, template, total, &supplied, &[]).unwrap();
            bound.reflected
        };
        let stated = &signature("stated").parameters[0].ty;
        let generics = &signature("inspect").generics;
        let scale = PackKey::Name("scale".to_string());
        for (callback, entries, direct, position) in [
            (
                stated,
                reflect(template, stated),
                reflect(&whole, stated),
                1,
            ),
            (&total.ty, own(template), own(&whole), 0),
        ] {
            let given = reflected_argument(0, template, callback, entries);
            assert_eq!(given.keys, [PackKey::Position(0)]);
            let forwarding = Type::Function(Box::new(template.clone()));
            let mut pack = reflected_argument(0, &whole, &forwarding, Vec::new());
            pack.forwarded_from = Some(generics[0].at);
            PackTypes::new(generics, std::slice::from_ref(&given)).place_forwarded(&mut pack);
            assert_eq!(pack.keys, [scale.clone(), PackKey::Position(position)]);
            let direct: Vec<_> = direct.into_iter().map(|(key, _)| key).collect();
            assert_eq!(pack.keys, direct);
        }
    }

    #[test]
    fn fixed_slots_match_as_a_call_and_keep_source_types_and_order() {
        // GEN-17: the fixed template prefix does not belong to Ps, which
        // still keeps the defaulted slot. FN-8: As keeps the arguments'
        // types, with declaration names even for positional arguments.
        let program = analyse_callback(
            "module m
const fn inspect<...Ps>(f: const fn(prefix: i64, ...{Ps}) -> i64) -> i64 => 1
const fn target(prefix: i64, key: str, price: f64, weight: f64 = 1.0) -> i64 => 1
const fn use_it() -> i64 => inspect(target)",
        );
        let (template, callback) = callback(&program);
        let integer = value(callback, Scalar::I64);
        let flag = value(callback, Scalar::Bool);
        let bound = bind(
            &program,
            template,
            callback,
            &[
                (None, &integer),
                (Some("price"), &flag),
                (Some("key"), &integer),
            ],
            &[],
        )
        .unwrap();
        let ExprKind::StaticCallable(callee) = &callback.kind else {
            panic!("expected callback");
        };
        assert!(std::ptr::eq(bound.callee, callee.as_ref()));
        assert_eq!(
            bound.reflected,
            [
                entry("key", Scalar::Str),
                entry("price", Scalar::F64),
                entry("weight", Scalar::F64)
            ]
        );
        assert_eq!(
            bound.captured,
            [
                entry("prefix", Scalar::I64),
                entry("price", Scalar::Bool),
                entry("key", Scalar::I64)
            ]
        );
    }

    #[test]
    fn exclusions_leave_matching_but_stay_in_reflection() {
        let program = analyse_callback(
            "module m
const fn inspect<...Ps>(f: const fn(...{Ps}) -> i64) -> i64 => 1
const fn target(index: i64, key: str, price: f64, weight: f64 = 1.0) -> i64 => 1
const fn use_it() -> i64 => inspect(target)",
        );
        let (template, callback) = callback(&program);
        let integer = value(callback, Scalar::I64);
        let exclusions = ["key", "index", "absent"];
        let matched = bind(
            &program,
            template,
            callback,
            &[(None, &integer)],
            &exclusions,
        )
        .unwrap();
        assert_eq!(
            matched.reflected,
            [
                entry("index", Scalar::I64),
                entry("key", Scalar::Str),
                entry("price", Scalar::F64),
                entry("weight", Scalar::F64)
            ]
        );
        assert_eq!(matched.captured, [entry("price", Scalar::I64)]);
        assert_eq!(
            bind(&program, template, callback, &[], &exclusions),
            Err(Fault::Missing(2))
        );
        assert_eq!(
            bind(
                &program,
                template,
                callback,
                &[(Some("key"), &integer)],
                &exclusions
            ),
            Err(Fault::Unknown(0))
        );
        assert_eq!(
            bind(
                &program,
                template,
                callback,
                &[(None, &integer), (Some("price"), &integer)],
                &exclusions
            ),
            Err(Fault::Duplicate(1))
        );
    }

    #[test]
    fn the_callbacks_own_positional_pack_reflects_positions_and_keeps_bounds() {
        // FN-8 and GEN-17: declared element types enter Ps for each
        // actual pack argument; a heterogenous pack takes its written
        // type sequence from the selected callback.
        let program = analyse_callback(
            "module m
const fn inspect<...Ps>(f: const fn(...{Ps}) -> f64) -> i64 => 1
const fn total<...Items>(scale: f64, items: ...Items) -> f64 => scale
const fn use_it() -> i64 => inspect(total<i64, bool>)",
        );
        let (template, callback) = callback(&program);
        let integer = value(callback, Scalar::I64);
        let scale = value(callback, Scalar::F64);
        let matched = bind(
            &program,
            template,
            callback,
            &[(None, &scale), (None, &integer), (None, &integer)],
            &[],
        )
        .unwrap();
        assert_eq!(
            matched.reflected,
            [
                entry("scale", Scalar::F64),
                (PackKey::Position(0), Type::Scalar(Scalar::I64)),
                (PackKey::Position(1), Type::Scalar(Scalar::Bool))
            ]
        );
        assert_eq!(
            matched.captured[2],
            (PackKey::Position(1), Type::Scalar(Scalar::I64))
        );
        assert_eq!(
            bind(&program, template, callback, &[(None, &scale)], &[]),
            Err(Fault::Cardinality {
                parameter: 1,
                count: 0,
                bounds: (2, Some(2)),
                excess: None
            })
        );
        let excluded = bind(&program, template, callback, &[(None, &scale)], &["items"]).unwrap();
        assert_eq!(excluded.reflected, [entry("scale", Scalar::F64)]);
    }

    #[test]
    fn the_callbacks_own_named_pack_reflects_the_keys_it_takes() {
        // FN-8: fixed slots are reflected even when the callback's
        // named pack takes no argument. Captured names extend Ps and As.
        let program = analyse_callback(
            "module m
const fn inspect<...Ps>(f: const fn(...{Ps}) -> i64) -> i64 => 1
const fn target<...Fields>(price: i64, fields: ...{Fields}) -> i64 => price
const fn use_it() -> i64 => inspect(target)",
        );
        let (template, callback) = callback(&program);
        let integer = value(callback, Scalar::I64);
        let matched = bind(&program, template, callback, &[(None, &integer)], &[]).unwrap();
        let [pack] = matched.callee.type_packs() else {
            panic!("expected an empty callback pack for specialization");
        };
        assert_eq!(pack.parameter, 0);
        assert!(pack.types.is_empty());
        assert_eq!(matched.reflected, [entry("price", Scalar::I64)]);
        assert_eq!(matched.captured, [entry("price", Scalar::I64)]);
        let matched = bind(
            &program,
            template,
            callback,
            &[(None, &integer), (Some("extra"), &integer)],
            &[],
        )
        .unwrap();
        assert_eq!(
            matched.reflected,
            [entry("price", Scalar::I64), entry("extra", Scalar::I64)]
        );
        assert_eq!(matched.captured, matched.reflected);
    }
}
