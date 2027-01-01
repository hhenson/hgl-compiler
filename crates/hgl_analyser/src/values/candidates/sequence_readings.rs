//! Compare the list, set and dictionary readings an operator's admitted
//! candidates supply to the same written sequence (EXPR-9, GEN-5g,
//! WRITE-7). The conditions of GEN-5g cited here are those before
//! hgl_spec#699, which has brackets always a list; the readings go with
//! #4064.

use super::adapting::{adapts, call_places};
use super::exact::same_struct;
use super::{AdmissionOptions, Candidate, Chosen, Given, Typer, not_null, parameter_type};
use crate::body::{
    Term,
    terms::{Aggregate, Literal},
};
use crate::hir::{Argument, Expr, ExprKind, Node, TypePackArgument};
use crate::layout_queries::LayoutChecks;
use crate::program::{OperatorRef, Program};
use crate::types::{Scalar, Signature, Type};
use crate::values::braces::contextual_parts;
use crate::values::call_terms::{Place, Wanted};
use crate::values::candidates::GivenOperands;
use crate::values::fit::whole;
use crate::values::operands::SourceOperands;
use crate::values::read_state::ExpressionFit;
use crate::values::requirements::each_member_sets;
use crate::values::selection::Specific;
use crate::values::{SourceUse, Written};
use crate::{codes, local_warning};
use hgl_diagnostics::{Category, Diagnostic};

/// Only the argument's result and its elements take the expected reading.
/// Calls, statements and conditions establish their own operand contexts.
pub(in crate::values) fn contains_sequence(node: Written<'_>) -> bool {
    let node = node.ungrouped();
    match node.aggregate() {
        Some(Aggregate::Sequence) => !node
            .entries()
            .any(|entry| matches!(entry.term(), Term::Atom(Literal::Absent))),
        Some(_) => node.entries().any(contains_sequence),
        None => {
            node.tagged_payload()
                .is_some_and(|(_, payload)| contains_sequence(payload))
                || node.contextual_values().any(contains_sequence)
        }
    }
}

/// Include a set or a dictionary supplied by a sibling or requested result
/// when a candidate has an unconstrained input parameter, or by the
/// membership a candidate's `requires` states for a pack's members (GEN-17).
pub(super) fn may_compete(
    program: &Program,
    candidates: &[Candidate],
    given: &[Given],
    wanted: &Wanted,
) -> bool {
    let alternative = |ty: &Type| matches!(ty, Type::Set(_) | Type::Dict { .. });
    let sized = |ty: &Type| matches!(ty, Type::List { size: Some(_), .. });
    candidates.len() > 1
        && given.iter().any(|arg| {
            arg.by_place && arg.operand(program).is_some_and(contains_sequence)
                || has_placed_sequence(program, &arg.value)
        })
        && (names_type(candidates, given, wanted, alternative)
            // GEN-5g, condition 1: a fixed-size list another argument gives.
            || given.iter().any(|arg| arg.ty().any_part(&sized, &|_| false))
            || candidates.iter().any(|&(module, declaration, _)| {
                let candidate = &program.modules[module].declarations[declaration];
                each_member_sets(program, module, candidate)
                    .iter()
                    .any(|sets| {
                        sets.types
                            .iter()
                            .any(|ty| ty.any_part(&alternative, &|_| false))
                    })
            }))
}

/// Whether a constructor, or a call that takes its type from its place, which is
/// `value` or stands in it, has a list alone (GEN-2b, GEN-2e). A dictionary's
/// entries are read again as its own types, and a constructor there no longer
/// tells whether it takes its type from its place.
fn has_placed_sequence(program: &Program, value: &Expr) -> bool {
    #[cfg(test)]
    super::tests::SEQUENCE_VISITS.with(|count| count.set(count.get() + 1));
    // GEN-5g, OPS-1: follow only the places collect_placed can reach.
    // In particular, a selected operator owns its operands, including the
    // entire prefix on the left of a chain of additions.
    let placed = |part: &Expr| has_placed_sequence(program, part);
    match &value.kind {
        ExprKind::Tuple(entries) | ExprKind::Sequence(entries) => entries.iter().any(placed),
        ExprKind::Pairs(entries) => entries
            .iter()
            .any(|(key, item)| placed(key) || placed(item)),
        ExprKind::Construct { arguments, .. } | ExprKind::Call { arguments, .. }
            if matches!(value.kind, ExprKind::Construct { .. }) || adapts(program, value) =>
        {
            value
                .ty
                .any_part(&|ty| matches!(ty, Type::List { .. }), &|_| false)
                || arguments.iter().any(|argument| placed(&argument.value))
        }
        kind => kind
            .branch_values()
            .is_some_and(|values| values.into_iter().any(placed)),
    }
}

/// Whether a candidate's parameter, an argument or the requested result has
/// a part that `sought` accepts.
fn names_type(
    candidates: &[Candidate],
    given: &[Given],
    wanted: &Wanted,
    sought: fn(&Type) -> bool,
) -> bool {
    let contains = |ty: &Type| ty.any_part(&sought, &|_| false);
    candidates
        .iter()
        .flat_map(|(_, _, signature)| &signature.parameters)
        .any(|parameter| contains(&parameter.ty))
        || given.iter().any(|arg| contains(arg.ty()))
        || wanted.place.is_some_and(contains)
}

/// The type a candidate supplies to an actual sequence at its source
/// location: values are a list or a set, pairs a list or a dictionary, and
/// empty brackets any of the three (EXPR-9). A trace's holes have no choice.
#[derive(Clone)]
struct Reading {
    source: SourceUse,
    ty: Type,
}

impl Reading {
    /// Read as a list, and not as a set or a dictionary.
    fn list(&self) -> bool {
        matches!(self.ty, Type::List { .. })
    }

    /// Read as the same of a list, a set and a dictionary as `other` is.
    fn alike(&self, other: &Self) -> bool {
        std::mem::discriminant(&self.ty) == std::mem::discriminant(&other.ty)
    }

    /// What a warning calls the reading, and the name it binds.
    fn named(&self) -> (&'static str, &'static str) {
        match self.ty {
            Type::Dict { .. } => ("dictionary", "entries"),
            _ => ("set", "members"),
        }
    }
}

/// The declarations to try, optionally within one selected combination of
/// sequence readings. Numeric precision is settled by all type fits within it.
#[derive(Clone, Copy)]
pub(super) struct CandidateGroup<'g, 's> {
    pub(super) candidates: &'g [Candidate<'s>],
    required: &'g [Reading],
    /// The readings of each candidate that R1 and R2 leave, apart. None
    /// where a candidate that is not told could still be one (GEN-5i).
    survivors: &'g [Vec<Reading>],
    /// The readings that brackets have alone, which they keep at an `any`.
    lists: &'g [Reading],
}

impl<'g, 's> CandidateGroup<'g, 's> {
    /// An ordinary call or an independent trial for one declaration.
    pub(super) fn all(candidates: &'g [Candidate<'s>]) -> Self {
        Self {
            candidates,
            required: &[],
            survivors: &[],
            lists: &[],
        }
    }

    /// A reflected callback trial retains the enclosing call's reading.
    pub(super) fn for_candidate<'t>(
        &'t self,
        candidate: &'t Candidate<'s>,
    ) -> CandidateGroup<'t, 's> {
        CandidateGroup {
            candidates: std::slice::from_ref(candidate),
            required: self.required,
            survivors: self.survivors,
            lists: self.lists,
        }
    }

    /// Whether the candidates are tried within one selected combination.
    pub(super) fn requires_reading(&self) -> bool {
        !self.required.is_empty()
    }

    /// Whether nothing shows that `ty` reads a sequence of `arg` otherwise
    /// than the selected combination does (GEN-5i, condition 1).
    pub(super) fn may_read_alike(&self, program: &Program, arg: &Given, ty: &Type) -> bool {
        let mut supplied = Vec::new();
        supply(program, arg, ty, self.lists, &mut supplied);
        compare(self.required, &supplied) == Specific::Same
    }

    /// Whether `ty` is known to read each sequence of `arg` as every
    /// candidate that R1 and R2 leave does (GEN-5i, condition 1): each gives
    /// every one written in it a reading, and the same. Brackets at an `any`
    /// can be without one, which another candidate's does not make up for.
    pub(super) fn reads_alike(&self, program: &Program, arg: &Given, ty: Option<&Type>) -> bool {
        // An argument that is not written has no sequence.
        let Some(node) = arg.operand(program) else {
            return true;
        };
        let mut supplied = Vec::new();
        if let Some(ty) = ty.filter(|ty| whole(ty)) {
            supply(program, arg, ty, self.lists, &mut supplied);
        }
        node.retain().operations().all(|part| {
            let part = part.view().ungrouped();
            let at = |reading: &&Reading| reading.source.site() == part.site();
            part.aggregate() != Some(Aggregate::Sequence)
                || supplied.iter().find(at).is_some_and(|own| {
                    let alike = |left: &Vec<Reading>| {
                        (left.iter().find(at)).is_some_and(|other| own.alike(other))
                    };
                    !self.survivors.is_empty() && self.survivors.iter().all(alike)
                })
        })
    }

    /// Test the instantiated slots, including a generic supplied by a sibling,
    /// before this arrangement can count as a type fit (GEN-5).
    pub(super) fn fits_reading(
        &self,
        program: &Program,
        given: &[Given],
        bound: &[Place],
        signature: &Signature,
        packs: &[TypePackArgument],
    ) -> bool {
        !self.requires_reading()
            || compare(
                self.required,
                &readings(program, given, bound, signature, packs, self.lists),
            ) == Specific::Same
    }
}

fn readings(
    program: &Program,
    given: &[Given],
    bound: &[Place],
    signature: &Signature,
    packs: &[TypePackArgument],
    lists: &[Reading],
) -> Vec<Reading> {
    let mut result = Vec::new();
    for (arg, &place) in given.iter().zip(bound) {
        if (arg.by_place || arg.alone.is_some())
            && let Some(ty) = parameter_type(signature, packs, place)
        {
            supply(program, arg, ty, lists, &mut result);
        }
    }
    result
}

/// The readings that `ty` supplies to the sequences written in `arg`.
fn supply(program: &Program, arg: &Given, ty: &Type, lists: &[Reading], out: &mut Vec<Reading>) {
    let Some(node) = arg.operand(program) else {
        return;
    };
    if arg.by_place {
        collect(program, node, ty, lists, out);
    }
    let alone = arg.alone.as_ref().unwrap_or(&arg.value.ty);
    collect_placed(program, (&arg.value, alone), node, ty, lists, out);
}

/// GEN-2b, GEN-2e, GEN-5g: the readings that `ty` supplies to the sequences in
/// the fields of a constructor, or the arguments of a call, that takes its type
/// from its place, and is `value` or stands in it. An `any` leaves each part
/// the reading of `lists`, which it has alone (EXPR-9).
fn collect_placed(
    program: &Program,
    (value, alone): (&Expr, &Type),
    node: Written<'_>,
    ty: &Type,
    lists: &[Reading],
    out: &mut Vec<Reading>,
) {
    let node = node.ungrouped();
    let ty = not_null(Some(ty)).unwrap_or(ty);
    let any = matches!(ty, Type::Scalar(Scalar::Any));
    let mut part = |value: &Expr, node: Written<'_>, ty: &Type| {
        collect_placed(program, (value, &value.ty), node, ty, lists, out);
    };
    match &value.kind {
        ExprKind::Tuple(entries) | ExprKind::Sequence(entries) if any => {
            for (value, node) in entries.iter().zip(node.entries()) {
                part(value, node, ty);
            }
        }
        ExprKind::Pairs(entries) if any => {
            for ((key, value), pair) in entries.iter().zip(node.entries()) {
                for (own, node) in [key, value].into_iter().zip(pair.entries()) {
                    part(own, node, ty);
                }
            }
        }
        ExprKind::Tuple(entries) => {
            if let Type::Tuple(types) = ty
                && entries.len() == types.len()
            {
                for ((value, node), ty) in entries.iter().zip(node.entries()).zip(types) {
                    part(value, node, ty);
                }
            }
        }
        ExprKind::Sequence(entries) => {
            if let Type::List { element, .. } | Type::Set(element) = ty {
                for (value, node) in entries.iter().zip(node.entries()) {
                    part(value, node, element);
                }
            }
        }
        ExprKind::Pairs(entries) => {
            if let Type::Dict { key, value } = ty {
                for ((own_key, own_value), pair) in entries.iter().zip(node.entries()) {
                    for ((own, node), ty) in
                        ([own_key, own_value].into_iter().zip(pair.entries())).zip([key, value])
                    {
                        part(own, node, ty);
                    }
                }
            }
        }
        ExprKind::Block { .. } | ExprKind::If { .. } => {
            let branches = value.kind.branch_values().into_iter().flatten();
            for (value, node) in branches.zip(node.contextual_values()) {
                part(value, node, ty);
            }
        }
        ExprKind::Construct { arguments, .. } | ExprKind::Call { arguments, .. }
            if adapts(program, value) || !matches!(value.kind, ExprKind::Call { .. }) =>
        {
            let places = |ty: &Type| -> Vec<Option<Type>> {
                if matches!(value.kind, ExprKind::Call { .. }) {
                    return call_places(program, value, ty);
                }
                let types = program.field_types(ty).filter(|_| same_struct(alone, ty));
                let types = types.unwrap_or_default();
                let place = |argument: &Argument| types.get(argument.parameter?).cloned();
                arguments.iter().map(place).collect()
            };
            let owns = places(alone);
            let types = if any {
                vec![Some(ty.clone()); arguments.len()]
            } else {
                places(ty)
            };
            let nodes: Vec<_> = node.arguments().map(|(_, node)| node).collect();
            if nodes.len() != arguments.len() {
                return;
            }
            for (index, (argument, node)) in arguments.iter().zip(nodes).enumerate() {
                let own = owns.get(index).cloned().flatten();
                let own = own.unwrap_or_else(|| argument.value.ty.clone());
                let Some(Some(ty)) = types.get(index) else {
                    continue;
                };
                collect(program, node, ty, lists, out);
                collect_placed(program, (&argument.value, &own), node, ty, lists, out);
            }
        }
        _ => {}
    }
}

/// EXPR-9: an `any` expects no collection. Brackets given to it are a list,
/// and so are those among the entries. Gives each sequence so read, whether
/// or not its entries make a list.
fn unexpected(node: Written<'_>, out: &mut Vec<SourceUse>) {
    let node = node.ungrouped();
    if node.aggregate().is_none() {
        if let Some((_, payload)) = node.tagged_payload() {
            unexpected(payload, out);
        }
        for part in node.contextual_values() {
            unexpected(part, out);
        }
        return;
    }
    if node.aggregate() == Some(Aggregate::Sequence) {
        out.push(node.retain());
    }
    for entry in node.entries() {
        unexpected(entry, out);
    }
}

/// The readings that `ty` supplies to `node`, with those of `lists` where
/// brackets are given to an `any`.
fn collect(
    program: &Program,
    node: Written<'_>,
    ty: &Type,
    lists: &[Reading],
    out: &mut Vec<Reading>,
) {
    let node = node.ungrouped();
    let ty = not_null(Some(ty)).unwrap_or(ty);
    // GEN-5g, FN-3, TYPE-16: follow the same payload that gives a
    // written literal its place in expression_read.
    if let Type::Atomic(payload) = ty {
        return collect(program, node, payload, lists, out);
    }
    if let Some(payload) = crate::values::fit::delta_payload(ty) {
        return collect(program, node, &payload, lists, out);
    }
    if matches!(ty, Type::Scalar(Scalar::Any)) {
        let mut sources = Vec::new();
        unexpected(node, &mut sources);
        out.extend(sources.into_iter().filter_map(|source| {
            let list = lists
                .iter()
                .find(|list| list.source.site() == source.site())?;
            Some(Reading {
                source,
                ty: list.ty.clone(),
            })
        }));
        return;
    }
    match (node.aggregate(), ty) {
        (Some(Aggregate::Sequence), Type::List { element, .. } | Type::Set(element)) => {
            if node
                .entries()
                .any(|entry| matches!(entry.term(), Term::Atom(Literal::Absent)))
            {
                return;
            }
            out.push(Reading {
                source: node.retain(),
                ty: ty.clone(),
            });
            for entry in node.entries() {
                collect(program, entry, element, lists, out);
            }
        }
        // TYPE-5: field order in a braced construction is independent
        // of declaration order. Use each instantiated field type.
        (Some(Aggregate::Braces), Type::Named { .. }) if node.keyed() => {
            if let Some(fields) = crate::layout_queries::fields_of(program, ty) {
                for (name, value) in crate::values::operands::arguments_of(&node.retain()) {
                    if let Some(name) = name
                        && let Some((_, field)) = fields
                            .iter()
                            .find(|(member, _)| member.name == name.text.as_ref())
                    {
                        collect(program, value.view(), field, lists, out);
                    }
                }
            }
        }
        (Some(Aggregate::Braces), Type::Set(element)) if !node.keyed() => {
            for entry in node.entries() {
                collect(program, entry, element, lists, out);
            }
        }
        (Some(shape @ (Aggregate::Sequence | Aggregate::Braces)), Type::Dict { key, value }) => {
            // Braces name their kind. Brackets with a value entry are no
            // dictionary.
            if shape == Aggregate::Sequence && node.entries().all(Written::pair) {
                out.push(Reading {
                    source: node.retain(),
                    ty: ty.clone(),
                });
            }
            for pair in node.entries().filter(|e| e.pair()) {
                for (part, ty) in pair.entries().zip([key.as_ref(), value.as_ref()]) {
                    collect(program, part, ty, lists, out);
                }
            }
        }
        (Some(Aggregate::Product), Type::Tuple(elements)) => {
            for (entry, ty) in node.entries().zip(elements) {
                collect(program, entry, ty, lists, out);
            }
        }
        (None, _) => contextual_parts(node, ty, |part, expected| {
            collect(program, part, expected, lists, out);
        }),
        _ => {}
    }
}

/// GEN-8: a public collection pattern determines the list/set reading at
/// its literal sites. The candidate can still take a more precise extent.
pub(super) fn compatible(
    program: &Program,
    given: &Given,
    public: &Type,
    candidate: &Type,
) -> bool {
    let Some(node) = given.operand(program) else {
        return true;
    };
    let mut required = Vec::new();
    let mut supplied = Vec::new();
    collect(program, node, public, &[], &mut required);
    collect(program, node, candidate, &[], &mut supplied);
    compare(&required, &supplied) == Specific::Same
}

/// GEN-5g before hgl_spec#699, condition 2: a list reading is preferred to a set or a
/// dictionary at the same site. Opposing preferences at different sites
/// give neither candidate precedence, and nothing orders a set and a
/// dictionary (condition 7).
fn compare(left: &[Reading], right: &[Reading]) -> Specific {
    let (mut better, mut worse, mut differs) = (false, false, false);
    for a in left {
        let differing = right
            .iter()
            .filter(|b| b.source.site() == a.source.site() && !b.alike(a));
        for b in differing {
            differs = true;
            better |= a.list();
            worse |= b.list();
        }
    }
    match (better, worse) {
        (true, false) => Specific::More,
        (false, true) => Specific::Less,
        (false, false) if !differs => Specific::Same,
        _ => Specific::Neither,
    }
}

/// GEN-5g.1–4: compare every list site, including declared patterns.
struct Reread {
    source: SourceUse,
    sized: bool,
}

fn rereads(
    program: &Program,
    given: &[Given],
    chosen: &Chosen<'_>,
    taken: &[Reading],
) -> Vec<Reread> {
    // GEN-2b: remove only bindings supplied by another argument.
    // A site still typed without those bindings (including a pack
    // entry or a type supplied by the result) is no re-reading.
    let mut independent = Vec::new();
    for (position, (arg, &place)) in given.iter().zip(&chosen.bound).enumerate() {
        if !(arg.by_place || arg.alone.is_some()) {
            continue;
        }
        let Some(pattern) = parameter_type(chosen.declared, &chosen.type_packs, place) else {
            continue;
        };
        let map: Vec<_> = chosen
            .declared
            .generics
            .iter()
            .zip(&chosen.generics)
            .zip(&chosen.decided_by)
            .filter_map(|((generic, value), source)| {
                source
                    .is_none_or(|other| other == position)
                    .then_some((generic.at, value))
            })
            .collect();
        let ty = super::substitute_within(pattern, &map);
        supply(program, arg, &ty, taken, &mut independent);
    }
    taken
        .iter()
        .filter_map(|read| match &read.ty {
            Type::List { size, .. } => Some(Reread {
                source: read.source.clone(),
                sized: size.is_some()
                    && !independent
                        .iter()
                        .any(|own| own.source.site() == read.source.site()),
            }),
            _ => None,
        })
        .collect()
}

/// GEN-5g, condition 2: the list a literal's entries make is preferred to a
/// re-reading of it. Preferences that cross order neither.
fn compare_rereads(left: &[Reread], right: &[Reread]) -> Specific {
    let (mut better, mut worse) = (false, false);
    for a in left {
        for b in right.iter().filter(|b| b.source.site() == a.source.site()) {
            better |= b.sized && !a.sized;
            worse |= a.sized && !b.sized;
        }
    }
    match (better, worse) {
        (false, false) => Specific::Same,
        (true, false) => Specific::More,
        (false, true) => Specific::Less,
        (true, true) => Specific::Neither,
    }
}

/// One admitted candidate with the combination of readings it takes.
struct Combination<'a> {
    chosen: Chosen<'a>,
    readings: Vec<Reading>,
    rereads: Vec<Reread>,
}

impl Combination<'_> {
    fn declared(&self) -> (usize, usize) {
        (self.chosen.module, self.chosen.declaration)
    }
}

/// Moves the candidates of `viable` that another outranks to `excluded`.
fn outrank<'a>(
    viable: &mut Vec<Combination<'a>>,
    excluded: &mut Vec<(usize, usize)>,
    compare: impl Fn(&Combination<'a>, &Combination<'a>) -> Specific,
) {
    let outranked: Vec<_> = viable
        .iter()
        .filter(|lower| {
            viable
                .iter()
                .any(|higher| compare(higher, lower) == Specific::More)
        })
        .map(Combination::declared)
        .collect();
    excluded.extend(outranked);
    viable.retain(|one| !excluded.contains(&one.declared()));
}

/// Whether two of `viable` compare as `sought` says.
fn any_pair<'a>(
    viable: &[Combination<'a>],
    sought: impl Fn(&Combination<'a>, &Combination<'a>) -> bool,
) -> bool {
    viable
        .iter()
        .enumerate()
        .any(|(i, one)| viable[..i].iter().any(|other| sought(one, other)))
}

impl<'a> Typer<'a> {
    /// EXPR-9: the lists that written sequences make of their entries, pairs
    /// among them, where a candidate takes them as an `any`. Brackets whose
    /// entries give no list, `[]` and `[1, "a"]`, are none. Those in the fields
    /// of a constructor or the arguments of a call keep the reading they have
    /// there with nothing expected (GEN-2b, GEN-2e).
    fn default_lists(
        &mut self,
        candidates: &[Candidate<'a>],
        given: &[Given],
        wanted: &Wanted,
    ) -> Vec<Reading> {
        let any = |ty: &Type| matches!(ty, Type::Scalar(Scalar::Any));
        if !names_type(candidates, given, wanted, any) {
            return Vec::new();
        }
        let mut sources = Vec::new();
        let mut defaults = std::collections::HashMap::new();
        let mut lists = Vec::new();
        for arg in given {
            if let Some(node) = arg.operand(self.env.program) {
                let program = self.env.program;
                let alone = arg.alone.as_ref().unwrap_or(&arg.value.ty);
                let mut own = Vec::new();
                collect_placed(program, (&arg.value, alone), node, alone, &[], &mut own);
                // GEN-5g, condition 6, as below.
                let mut fixed = Vec::new();
                if let Some(public) = &arg.explicit {
                    supply(program, arg, public, &[], &mut fixed);
                }
                lists.extend(own.into_iter().filter(|own| {
                    whole(&own.ty)
                        && !fixed
                            .iter()
                            .any(|read| !read.list() && read.source.site() == own.source.site())
                }));
            }
        }
        for arg in given.iter().filter(|arg| arg.by_place) {
            let Some(node) = arg.operand(self.env.program) else {
                continue;
            };
            let first = sources.len();
            unexpected(node, &mut sources);
            // CTRL-10, EXPR-17: a block tail or comprehension can name
            // locals that are in scope only while reading the whole operand.
            // An explicit tuple can still leave an entry at `any`. Filter
            // fixed readings by their individual source sites below.
            if sources.len() > first && arg.retried {
                arg.value.walk_nodes(&mut |node| {
                    if let Node::Expression(read) = node
                        && matches!(read.ty, Type::List { .. })
                        && whole(&read.ty)
                    {
                        defaults.insert(read.at, read.ty.clone());
                    }
                });
            }
            // GEN-5g, condition 6: a set or a dictionary that the public
            // parameter's type supplies is no choice.
            if let Some(public) = &arg.explicit {
                let mut fixed = Vec::new();
                collect(self.env.program, node, public, &[], &mut fixed);
                let own = sources.split_off(first);
                sources.extend(own.into_iter().filter(|source| {
                    !fixed
                        .iter()
                        .any(|read| !read.list() && read.source.site() == source.site())
                }));
            }
        }
        let any = Type::Scalar(Scalar::Any);
        for source in sources {
            if let Some(ty) = defaults.remove(&source.at()) {
                lists.push(Reading { source, ty });
                continue;
            }
            let tried = self.operand_fit(&source, None, &any, ExpressionFit::Value, true);
            if tried.value.admitted()
                && let Some(ty @ Type::List { .. }) = tried.value.value.map(|read| read.ty)
                && whole(&ty)
            {
                lists.push(Reading { source, ty });
            }
        }
        lists
    }

    /// Obtain the independently admitted interpretations before the ordinary
    /// precision and specificity rules choose among candidates of one reading.
    pub(super) fn sequence_candidates(
        &mut self,
        operator: OperatorRef,
        candidates: &[Candidate<'a>],
        given: &[Given],
        wanted: &Wanted,
        options: AdmissionOptions<'_>,
    ) -> Option<super::Selection<'a>> {
        let lists = self.default_lists(candidates, given, wanted);
        let mut viable = Vec::new();
        let mut unknown = false;
        for candidate in candidates {
            let ((choices, pending), _) = self.admit_reading(
                operator,
                CandidateGroup::all(std::slice::from_ref(candidate)),
                given,
                wanted,
                options,
            );
            unknown |= pending;
            for chosen in choices {
                let interpretation = readings(
                    self.env.program,
                    given,
                    &chosen.bound,
                    &chosen.taken,
                    &chosen.type_packs,
                    &lists,
                );
                let rereads = rereads(self.env.program, given, &chosen, &interpretation);
                viable.push(Combination {
                    chosen,
                    readings: interpretation,
                    rereads,
                });
            }
        }
        let by_kind = |a: &Combination<'a>, b: &Combination<'a>| compare(&a.readings, &b.readings);
        let by_reread =
            |a: &Combination<'a>, b: &Combination<'a>| compare_rereads(&a.rereads, &b.rereads);
        let differs = any_pair(&viable, |a, b| {
            by_kind(a, b) != Specific::Same || by_reread(a, b) != Specific::Same
        });
        if !differs && (unknown || viable.len() == candidates.len()) {
            return None;
        }
        // ERR-15: candidates taking fewer result payloads rank before any
        // GEN-5 preference. Count the actual reads of each admitted trial.
        let fewest = viable.iter().map(|one| one.chosen.result_reads).min()?;
        let mut excluded = Vec::new();
        viable.retain(|one| {
            if !differs || one.chosen.result_reads == fewest {
                return true;
            }
            excluded.push(one.declared());
            false
        });
        let alternatives: Vec<_> = viable
            .iter()
            .flat_map(|one| one.readings.iter())
            .filter(|r| !r.list())
            .cloned()
            .collect();
        outrank(&mut viable, &mut excluded, by_kind);
        outrank(&mut viable, &mut excluded, by_reread);
        // Distinct surviving combinations are ambiguous even if ordinary
        // numeric precision or signature specificity would break the tie.
        let crossed = any_pair(&viable, |a, b| {
            by_kind(a, b) == Specific::Neither || by_reread(a, b) == Specific::Neither
        });
        if crossed {
            let choices = viable.into_iter().map(|one| one.chosen).collect();
            return Some(((choices, unknown), Default::default()));
        }
        // Where the readings do not differ, `viable` still has candidates
        // that take more results, which R1 discards.
        let survivors: Vec<_> = (viable.iter())
            .filter(|one| !unknown && one.chosen.result_reads == fewest)
            .map(|one| one.readings.clone())
            .collect();
        // A declaration whose condition failed still settles numeric precision
        // when its parameter and result types fit the preferred reading.
        let required: Vec<_> = viable.into_iter().flat_map(|one| one.readings).collect();
        if required.is_empty() {
            return None;
        }
        let candidates: Vec<_> = candidates
            .iter()
            .copied()
            .filter(|(m, d, _)| !excluded.contains(&(*m, *d)))
            .collect();
        let group = CandidateGroup {
            candidates: &candidates,
            required: &required,
            survivors: &survivors,
            lists: &lists,
        };
        let ((mut selected, pending), diagnostics) =
            self.admit_reading(operator, group, given, wanted, options);
        if let [chosen] = selected.as_mut_slice()
            && !pending
        {
            let taken = readings(
                self.env.program,
                given,
                &chosen.bound,
                &chosen.taken,
                &chosen.type_packs,
                &lists,
            );
            chosen.sequence_warnings = self.reading_warnings(&taken, &alternatives);
        }
        Some(((selected, pending), diagnostics))
    }

    /// GEN-5g before hgl_spec#699, condition 5: a warning at each literal `taken` reads as a
    /// list for which another admitted combination, among `alternatives`,
    /// took a set or a dictionary, with a typed binding that selects it.
    fn reading_warnings(&self, taken: &[Reading], alternatives: &[Reading]) -> Vec<Diagnostic> {
        let mut warnings = Vec::new();
        for reading in taken.iter().filter(|reading| reading.list()) {
            let site = reading.source.site();
            // One of each kind: empty brackets can be both.
            let mut others: Vec<&Reading> = Vec::new();
            for other in alternatives.iter().filter(|r| r.source.site() == site) {
                if !others.iter().any(|known| known.alike(other)) {
                    others.push(other);
                }
            }
            if others.is_empty() {
                continue;
            }
            let source = reading.source.view();
            let kinds: Vec<_> = others.iter().map(|other| other.named().0).collect();
            let mut found = local_warning(
                Category::Operator,
                codes::local::OPERATOR_SEQUENCE_READING,
                reading.source.at(),
                format!(
                    "this sequence is read as a list (`{}`) and a {} reading also fits",
                    reading.ty,
                    kinds.join(" or a ")
                ),
                "GEN-5",
            );
            for other in others {
                let (kind, name) = other.named();
                found = found.with_note(format!(
                    "to select the {kind}, bind `let {name}: {} = {}` and pass `{name}`",
                    other.ty,
                    crate::brackets::in_braces(source, &other.ty)
                ));
            }
            warnings.push(found);
        }
        warnings
    }
}
