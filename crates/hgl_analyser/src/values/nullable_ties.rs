//! A named operator requirement whose candidates tie on a nullable
//! operand has no one answer (GEN-5, GEN-16), and a call does not get one
//! by reading that operand (ERR-12).
//!
//! This is part of the analyser's candidate admission. `solving` tells
//! it which requirements tie, and `candidates` asks it, before a
//! candidate's conditions are judged with operands read, which of their
//! requirements those reads may not answer.
//!
//! The question is answered with the conditions themselves. A requirement,
//! as it is asked with some operand types and result arrow, does not hold
//! for a reading where there is another reading of the same call at which
//! it ties, a read of a `T?` changes its operands, the operands and the
//! arrow are then those asked, and the operator's and the candidate's
//! conditions could hold but for the tie.

use std::collections::HashMap;
use std::rc::Rc;

use crate::body::Site;
use crate::body::terms::{Operand, Predicate};
use crate::declared::substitute_within;
use crate::hir;
use crate::program::{OperatorRef, Program};
use crate::types::{Argument, GenericKind, Signature};
use crate::{ConstantValue, Type};
use hgl_diagnostics::{Category, Location};

use super::Typer;
use super::candidates::{Given, Place, Wanted};
use super::dependent_packs::PackTypes;
use super::inference::{infer, infer_from_place, mentions, placed, type_pack};
use super::operands::SourceUse;
use super::requirement_solver::Tested;
use super::requirements::{CandidateOption, category_disjunction, strip_null_where_resolved};

/// Whether `ty` is a `T?` or holds one, as `list<str?>` does. A read of
/// a `T?` argument can change such an operand of a requirement.
pub(super) fn holds_nullable(ty: &Type) -> bool {
    ty.any_part(&|part| matches!(part, Type::Nullable(_)), &|_| false)
}

/// GEN-10: on a pass of `each E in types(Ps)` or `any E in types(Ps)`,
/// the name `E` stands for one entry of the pack `Ps`. GEN-17: on a pass
/// of `each k in arg_keys(Ps)`, `k` is that entry's key, and `Ps[k]` the
/// entry. A requirement in the body is asked with one of these for each
/// such quantifier it is in.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PackEntry {
    /// Where the quantifier's name is bound.
    pub(super) name: Location,
    /// The generic parameter that declares the pack.
    pub(super) pack: Location,
    /// The entry's position in the pack.
    pub(super) position: usize,
    /// GEN-17: the entry's key, where the name stands for that and not
    /// for its type. The key can name an entry of another pack too:
    /// `Ts[k]` on a pass of `each k in arg_keys(Ps)`.
    pub(super) key: Option<hir::PackKey>,
}

/// One requirement as it is asked: where it is written, and the types it
/// is supplied with and asked to give. A quantifier asks one that is
/// written once with other types on each pass, in its operands or in its
/// result arrow alone (GEN-10).
#[derive(Clone, PartialEq)]
struct Ask {
    site: Site,
    operands: Vec<Type>,
    result: Option<Type>,
}

/// What a declaration's generic parameters stand for once the reads under
/// judgement are made.
#[derive(Default)]
struct AsRead {
    /// The parameters a read changes, each with what it is bound to then.
    changed: Vec<(Location, Argument)>,
    /// The declaration's inferred type packs, read or not: how many types
    /// one takes says which parts of a supplied type are its own (GEN-10).
    /// `Rc` shares them, unchanged, among the copies made for each
    /// requirement and quantifier pass.
    packs: Rc<[PackAsRead]>,
    /// GEN-17: the key a quantifier pass binds, by where it is bound.
    members: Vec<(Location, hir::PackKey)>,
}

/// One type pack as [`AsRead`] has it.
#[derive(Clone)]
struct PackAsRead {
    at: Location,
    /// How many types it takes.
    length: usize,
    /// The types it takes once the reads are made, where those are other
    /// types.
    read: Option<Vec<Type>>,
    /// GEN-17: each type's name or position, in the same order.
    keys: Vec<hir::PackKey>,
}

impl AsRead {
    fn map(&self) -> Vec<(Location, &Argument)> {
        self.changed
            .iter()
            .map(|(at, argument)| (*at, argument))
            .collect()
    }

    /// The type pack that `written` names, where it names one.
    fn pack(&self, written: &Type) -> Option<&PackAsRead> {
        let Type::Parameter { at, .. } = written else {
            return None;
        };
        self.packs.iter().find(|pack| pack.at == *at)
    }

    /// The same, with the name of each quantifier pass in `passes` bound
    /// to what its entry of a read pack is once read (GEN-10). On a pass
    /// of `each E in types(Us)`, `E` is one entry of `Us`, so a read that
    /// changes that entry changes `E`. The name of a pass of `arg_keys` is
    /// bound to its key, read or not: the key can name an entry of a pack
    /// the read changes, though the pack it is a key of is not (GEN-17).
    fn on_passes(&self, passes: &[PackEntry]) -> AsRead {
        let mut changed = self.changed.clone();
        let mut members = self.members.clone();
        for pass in passes {
            if let Some(key) = &pass.key {
                members.push((pass.name, key.clone()));
                continue;
            }
            let read = (self.packs.iter())
                .find(|pack| pack.at == pass.pack)
                .and_then(|pack| pack.read.as_ref()?.get(pass.position));
            if let Some(read) = read {
                changed.push((pass.name, Argument::Type(read.clone())));
            }
        }
        AsRead {
            changed,
            packs: Rc::clone(&self.packs),
            members,
        }
    }

    /// GEN-17: what `Ps[key]` of the pack declared at `pack` is once read,
    /// where the key is written or a quantifier pass binds it, and the
    /// read changes the pack. The key names the entry by `Ps`'s own keys.
    fn member(&self, pack: Location, key: &ConstantValue) -> Option<&Type> {
        let key = match key {
            ConstantValue::Parameter { at, .. } => (self.members.iter())
                .find(|(name, _)| name == at)?
                .1
                .clone(),
            ConstantValue::Str(name) => hir::PackKey::Name(name.clone()),
            ConstantValue::Int(position) => {
                hir::PackKey::Position(usize::try_from(*position).ok()?)
            }
            _ => return None,
        };
        let pack = self.packs.iter().find(|read| read.at == pack)?;
        let position = pack.keys.iter().position(|entry| *entry == key)?;
        pack.read.as_ref()?.get(position)
    }
}

/// The generic parameters named by the operands the requirement at `node`
/// supplies. Its result arrow supplies none.
fn operand_reads(program: &Program, node: &SourceUse) -> Vec<Location> {
    node.requirement_operands()
        .flat_map(|operand| operand.generic_reads(program).collect::<Vec<_>>())
        .collect()
}

/// The type an operand written as `template` and supplied as `supplied`
/// has once the parameters in `as_read` are bound so. The two are walked
/// together, so that a part the map does not decide, such as a
/// quantifier's name, stays as it is supplied.
fn supplied_once_read(template: &Type, supplied: &Type, as_read: &AsRead) -> Type {
    let read_packs = as_read.packs.iter().filter(|pack| pack.read.is_some());
    let changed: Vec<Location> = (as_read.changed.iter().map(|(at, _)| *at))
        .chain(read_packs.map(|pack| pack.at))
        .collect();
    if !mentions(template, &changed) {
        return supplied.clone();
    }
    if let Type::StripNull(inner) = template {
        return stripped_once_read(inner, supplied, as_read);
    }
    // GEN-17: `Ps[k]` on a pass is the entry its key names. One that no
    // pass or position resolves is as supplied: it names no other type.
    if let Type::PackMember { pack, key, .. } = template {
        return as_read
            .member(*pack, &key.value)
            .unwrap_or(supplied)
            .clone();
    }
    let part = |template: &Type, supplied: &Type| {
        Box::new(supplied_once_read(template, supplied, as_read))
    };
    match (template, supplied) {
        (Type::Tuple(written), Type::Tuple(given)) => {
            match elements_once_read(written, given, as_read) {
                Some(read) => Type::Tuple(read),
                None => supplied.clone(),
            }
        }
        (Type::List { element: of, .. }, Type::List { element, size }) => Type::List {
            element: part(of, element),
            size: size.clone(),
        },
        (Type::Nullable(of), Type::Nullable(inner)) => Type::Nullable(part(of, inner)),
        (Type::Set(of), Type::Set(inner)) => Type::Set(part(of, inner)),
        (Type::Endpoint(of), Type::Endpoint(inner)) => Type::Endpoint(part(of, inner)),
        (Type::Atomic(of), Type::Atomic(inner)) => Type::Atomic(part(of, inner)),
        (Type::Delta(of), Type::Delta(inner)) => Type::Delta(part(of, inner)),
        (
            Type::Dict {
                key: of_key,
                value: of,
            },
            Type::Dict { key, value },
        ) => Type::Dict {
            key: part(of_key, key),
            value: part(of, value),
        },
        (
            Type::Result {
                value: of,
                error: of_error,
            },
            Type::Result { value, error },
        ) => Type::Result {
            value: part(of, value),
            error: part(of_error, error),
        },
        (
            Type::Named {
                arguments: written, ..
            },
            Type::Named {
                name,
                module,
                declaration,
                kind,
                arguments,
            },
        ) => match arguments_once_read(written, arguments, as_read) {
            Some(arguments) => Type::Named {
                name: name.clone(),
                module: *module,
                declaration: *declaration,
                kind: *kind,
                arguments,
            },
            None => supplied.clone(),
        },
        _ => {
            // GEN-3: `strip_null(T)` is the same type whether the T is
            // read or not.
            match strip_null_where_resolved(substitute_within(template, &as_read.map())) {
                Type::StripNull(_) => supplied.clone(),
                read => read,
            }
        }
    }
}

/// The same for the elements of a tuple. GEN-10: a type pack among them
/// stands for as many of the supplied elements as it takes, so the
/// elements written after it are beside later ones. `None` where the two
/// do not line up.
fn elements_once_read(written: &[Type], supplied: &[Type], as_read: &AsRead) -> Option<Vec<Type>> {
    let mut rest = supplied;
    let mut read = Vec::with_capacity(supplied.len());
    for template in written {
        let pack = as_read.pack(template);
        let (taken, after) = rest.split_at_checked(pack.map_or(1, |pack| pack.length))?;
        match pack {
            Some(pack) => read.extend_from_slice(pack.read.as_deref().unwrap_or(taken)),
            None => read.push(supplied_once_read(template, &taken[0], as_read)),
        }
        rest = after;
    }
    rest.is_empty().then_some(read)
}

/// The same for the arguments of a struct application, in which a type
/// pack expands as it does among a tuple's elements.
fn arguments_once_read(
    written: &[Argument],
    supplied: &[Argument],
    as_read: &AsRead,
) -> Option<Vec<Argument>> {
    let mut rest = supplied;
    let mut read = Vec::with_capacity(supplied.len());
    for template in written {
        let pack = match template {
            Argument::Type(template) => as_read.pack(template),
            Argument::Constant(_) | Argument::NoResult => None,
        };
        let (taken, after) = rest.split_at_checked(pack.map_or(1, |pack| pack.length))?;
        match (pack, template) {
            (
                Some(PackAsRead {
                    read: Some(types), ..
                }),
                _,
            ) => {
                read.extend(types.iter().cloned().map(Argument::Type));
            }
            (Some(_), _) => read.extend_from_slice(taken),
            (None, Argument::Type(template)) => match &taken[0] {
                Argument::Type(ty) => {
                    read.push(Argument::Type(supplied_once_read(template, ty, as_read)));
                }
                other => read.push(other.clone()),
            },
            (None, _) => read.push(taken[0].clone()),
        }
        rest = after;
    }
    rest.is_empty().then_some(read)
}

/// The inferred type packs of `trial`'s candidate, each with what it takes
/// once the trial's operands are supplied as `read` and its result is
/// asked as `requested` (GEN-10). An argument that a pack captures is that
/// pack's entry. A pack written inside a type is bound by the inference
/// that bound it for the trial, so it is found under whatever that
/// inference looks into, and in the same order: the requested result
/// before the parameters (GEN-5).
fn packs_once_read(
    trial: &CandidateTrial<'_>,
    read: &[Type],
    requested: Option<&Type>,
) -> Vec<PackAsRead> {
    let generics = &trial.declared.generics;
    let mut found: Vec<Option<Argument>> = vec![None; generics.len()];
    // The operands whose parameter's type may bind a pack: those the reads
    // change, and those they do not.
    let mut changed: Vec<(&Type, &Type)> = Vec::new();
    let mut unchanged: Vec<(&Type, &Type)> = Vec::new();
    for ((place, given), read) in trial.bound.iter().zip(trial.given).zip(read) {
        let Some(slot) = place.parameter() else {
            continue;
        };
        let parameter = &trial.declared.parameters[slot];
        if let Some(generic) = type_pack(parameter, generics) {
            let captured = trial.type_packs.iter().find(|p| p.parameter == generic);
            if let (Place::Pack(_, position), Some(captured)) = (*place, captured) {
                let types = found[generic]
                    .get_or_insert_with(|| Argument::Type(Type::Tuple(captured.types.clone())));
                if let Argument::Type(Type::Tuple(types)) = types
                    && let Some(entry) = types.get_mut(position)
                {
                    *entry = read.clone();
                }
            }
        } else if given.ty() != read {
            changed.push((&parameter.ty, read));
        } else {
            unchanged.push((&parameter.ty, read));
        }
    }
    // What the result binds splits a sequence an operand is matched
    // against, leaving the rest to the other packs. It is no read of the
    // pack: that is only what an operand gives it, below.
    if let (Some(result), Some(requested)) = (&trial.declared.result, requested) {
        let mut by_result = vec![None; generics.len()];
        infer_from_place(result, requested, false, generics, &mut by_result);
        for pack in trial.type_packs {
            if let Some(found @ None) = found.get_mut(pack.parameter) {
                *found = by_result[pack.parameter].take();
            }
        }
    }
    let bound = |found: &[Option<Argument>]| {
        (trial.type_packs.iter())
            .filter(|pack| matches!(found.get(pack.parameter), Some(Some(_))))
            .count()
    };
    loop {
        // One operand can split between two packs only once another has
        // bound one of them, so go on until none binds more.
        loop {
            let before = bound(&found);
            for (pattern, actual) in &changed {
                infer(pattern, actual, generics, &mut found);
            }
            if bound(&found) == before {
                break;
            }
        }
        // An operand the reads do not change binds a pack only where those
        // they do change have not, and one at a time: what it decides may
        // split one of them.
        let before = bound(&found);
        let decides = unchanged.iter().any(|(pattern, actual)| {
            infer(pattern, actual, generics, &mut found);
            bound(&found) > before
        });
        if !decides {
            break;
        }
    }
    (trial.type_packs.iter())
        .filter_map(|pack| {
            let generic = pack.parameter;
            let captures = (trial.declared.parameters.iter())
                .any(|parameter| type_pack(parameter, generics) == Some(generic));
            let given = if captures {
                found.get(generic)?.clone()
            } else {
                // A read of the pack is what an operand the reads change
                // binds it to, the other packs split as they were found.
                // One that only the requested result binds has none.
                let mut own = found.clone();
                *own.get_mut(generic)? = None;
                for (pattern, actual) in &changed {
                    infer(pattern, actual, generics, &mut own);
                }
                own.swap_remove(generic)
            };
            let types = match given {
                Some(Argument::Type(Type::Tuple(types))) if types.len() == pack.types.len() => {
                    Some(types)
                }
                _ => None,
            };
            Some(PackAsRead {
                at: generics.get(pack.parameter)?.at,
                length: pack.types.len(),
                read: types.filter(|types| *types != pack.types),
                keys: pack.keys.clone(),
            })
        })
        .collect()
}

/// GEN-2: `trial` as the read call binds it, its operands supplied as
/// `read` and its result asked as `call` has it. That call binds a generic
/// parameter from the result it is asked to give first, then from its
/// operands in parameter order, the first that decides it deciding it, as
/// the trial did; a type pack beside them is bound by whatever operand
/// splits it, and a parameter its conditions alone decide by them (GEN-3,
/// GEN-10). This is not [`AsRead`], which takes a parameter from the
/// operand a read changes first, to say which ties are on the read.
fn bound_at_read(
    program: &Program,
    trial: &CandidateTrial<'_>,
    read: &[Type],
    call: ReadCall,
) -> AtRead {
    let declared = trial.declared;
    let generics = &declared.generics;
    let mut found: Vec<Option<Argument>> = vec![None; generics.len()];
    let requested = call.as_ref().and_then(|(place, _)| place.as_ref());
    if let (Some(result), Some(place)) = (&declared.result, requested) {
        infer_from_place(result, place, false, generics, &mut found);
    }
    // A value pack is bound by the operands it captures, each as read,
    // whatever the result says of it, as the call binds it (GEN-10).
    let mut operands: Vec<(usize, &Type)> = Vec::new();
    let mut captures: Vec<usize> = Vec::new();
    for (place, read) in trial.bound.iter().zip(read) {
        let Some(slot) = place.parameter() else {
            continue;
        };
        let Some(generic) = type_pack(&declared.parameters[slot], generics) else {
            operands.push((slot, read));
            continue;
        };
        let captured = trial.type_packs.iter().find(|p| p.parameter == generic);
        if let (Place::Pack(_, position), Some(captured)) = (*place, captured) {
            if !captures.contains(&generic) {
                captures.push(generic);
                found[generic] = Some(Argument::Type(Type::Tuple(captured.types.clone())));
            }
            if let Some(Argument::Type(Type::Tuple(types))) = &mut found[generic]
                && let Some(entry) = types.get_mut(position)
            {
                *entry = read.clone();
            }
        }
    }
    // `sort_by_key` is stable: the operands of one slot keep their order.
    operands.sort_by_key(|(slot, _)| *slot);
    let bound = |found: &[Option<Argument>]| found.iter().filter(|f| f.is_some()).count();
    // One operand can split between two packs only once another has bound
    // one of them, so go on until none binds more.
    loop {
        let before = bound(&found);
        for (slot, read) in &operands {
            infer(&declared.parameters[*slot].ty, read, generics, &mut found);
        }
        if bound(&found) == before {
            break;
        }
    }
    let type_packs: Vec<hir::TypePackArgument> = (trial.type_packs.iter())
        .map(|pack| {
            let types = match found.get(pack.parameter) {
                Some(Some(Argument::Type(Type::Tuple(types))))
                    if types.len() == pack.types.len() =>
                {
                    types.clone()
                }
                _ => pack.types.clone(),
            };
            hir::TypePackArgument {
                types,
                ..pack.clone()
            }
        })
        .collect();
    // GEN-3, GEN-10: a parameter that only a positive equality or `any`
    // of the conditions decides, `K` of `requires K == T`, is decided by
    // them from what the read binds, not kept as the trial bound it.
    let (module, declaration) = trial.candidate;
    let declaration = &program.modules[module].declarations[declaration];
    super::quantifiers::bind(program, declaration, generics, &type_packs, &mut found);
    let is_pack = |index: usize| matches!(generics[index].kind, GenericKind::Pack { .. });
    let at_read: Vec<Argument> = (trial.generics.iter().zip(&found).enumerate())
        .map(|(index, (bound, found))| match found {
            Some(found) if !is_pack(index) => found.clone(),
            _ => bound.clone(),
        })
        .collect();
    // The parameters and result as the read call takes them: each that
    // names a parameter or pack the read binds otherwise is the declared
    // one specialized again (GEN-10, GEN-17).
    let own: Vec<Location> = generics.iter().map(|generic| generic.at).collect();
    let changed: Vec<Location> = (own.iter().zip(at_read.iter().zip(trial.generics)))
        .map(|(at, (now, then))| (*at, now != then))
        .chain(
            (type_packs.iter().zip(trial.type_packs))
                .filter_map(|(now, then)| Some((generics.get(now.parameter)?.at, now != then))),
        )
        .filter_map(|(at, changed)| changed.then_some(at))
        .collect();
    let map: Vec<(Location, &Argument)> = own.iter().copied().zip(&at_read).collect();
    let types = PackTypes::new(generics, &type_packs);
    let project = |written: &Type| {
        let projected = types.project(written, &map).unwrap_or(Type::Unknown);
        placed(projected, &own)
    };
    // A value pack's parameter stays its pack's, as the trial's does: the
    // entries it takes are the pack's types (GEN-10).
    let mut taken = trial.taken.clone();
    for (parameter, written) in taken.parameters.iter_mut().zip(&declared.parameters) {
        if mentions(&written.ty, &changed) && type_pack(written, generics).is_none() {
            parameter.ty = project(&written.ty);
        }
    }
    if let Some(written) = &declared.result
        && mentions(written, &changed)
    {
        taken.result = Some(project(written));
    }
    AtRead {
        generics: at_read,
        type_packs,
        taken,
        read: read.to_vec(),
        call,
        success: None,
    }
}

/// The `result<T, error>` of a place that is one, or that is one made
/// nullable, with its `T`: the success a candidate tried for it alone
/// gives (GEN-5, GEN-6). The result is without the place's `?`, as the
/// trial has it.
fn success_of(place: Option<&Type>) -> Option<(&Type, &Type)> {
    match super::fit::not_null(place) {
        Some(result @ Type::Result { value, error }) if **error == Type::Error => {
            Some((result, value))
        }
        _ => None,
    }
}

/// The operator's tuple-captured type packs, bound to `whole`, with what
/// each takes once bound to `read` where that is other types of the same
/// number (GEN-10).
fn public_packs_as_read(
    public: &Signature,
    whole: &[hir::TypePackArgument],
    read: &[hir::TypePackArgument],
) -> Vec<PackAsRead> {
    (whole.iter())
        .filter_map(|pack| {
            let read = read.iter().find(|read| read.parameter == pack.parameter);
            Some(PackAsRead {
                at: public.generics.get(pack.parameter)?.at,
                length: pack.types.len(),
                read: read
                    .filter(|read| read.types.len() == pack.types.len() && read.types != pack.types)
                    .map(|read| read.types.clone()),
                keys: pack.keys.clone(),
            })
        })
        .collect()
}

/// The same for a type written as `strip_null(inner)`. GEN-3: that is
/// `inner` without its outer `?`, so where `inner` has a shape of its own,
/// as `tuple<A, F>` has, it is that shape that the supplied type has, and
/// the two are walked together.
fn stripped_once_read(inner: &Type, supplied: &Type, as_read: &AsRead) -> Type {
    match inner {
        // GEN-17: `Ps[k]` is the entry its key names once read, as it is
        // unstripped (#1903).
        Type::PackMember { pack, key, .. } => match as_read.member(*pack, &key.value) {
            Some(Type::Nullable(payload)) => payload.as_ref().clone(),
            Some(read) => read.clone(),
            None => supplied.clone(),
        },
        Type::Parameter { .. } | Type::Unknown => match substitute_within(inner, &as_read.map()) {
            Type::Nullable(payload) => *payload,
            Type::Parameter { .. }
            | Type::PackMember { .. }
            | Type::StripNull(_)
            | Type::Unknown => supplied.clone(),
            read => read,
        },
        Type::Nullable(payload) => supplied_once_read(payload, supplied, as_read),
        shaped => supplied_once_read(shaped, supplied, as_read),
    }
}

/// The types the requirement at `node`, supplied with `supplied`, is
/// supplied with once the parameters in `as_read` are bound so. `None`
/// where that changes none of them: a tie of it is on no read.
fn operands_once_read(
    program: &Program,
    node: &SourceUse,
    supplied: &[Type],
    as_read: &AsRead,
) -> Option<Vec<Type>> {
    let read: Vec<Type> = node
        .requirement_operands()
        .zip(supplied)
        .map(
            |(operand, ty)| match program.written_of(operand.owner, operand.used) {
                Some(written) => supplied_once_read(&written.ty, ty, as_read),
                None => ty.clone(),
            },
        )
        .collect();
    (read != supplied).then_some(read)
}

/// The result the requirement at `node`, asked to give `result`, is asked
/// to give once the parameters in `as_read` are bound so.
fn result_once_read(
    program: &Program,
    node: &SourceUse,
    result: Option<&Type>,
    as_read: &AsRead,
) -> Option<Type> {
    let asked = result?;
    let written =
        node.requirement_result(|part| Some(program.written_of(part.owner, part.used)?.ty.clone()));
    Some(match written.flatten() {
        Some(template) => supplied_once_read(&template, asked, as_read),
        None => asked.clone(),
    })
}

/// What the requirements of the conditions being judged do about ties.
#[derive(Default)]
enum Asking {
    /// The conditions of a candidate for a call. A tie is no more than a
    /// requirement that does not hold.
    #[default]
    Call,
    /// The same, noting each requirement as it is asked.
    Noting,
    /// The conditions of a candidate for a requirement. A tie of one whose
    /// operands change once `as_read` is read is a tie on the outer
    /// requirement's operand. A tie on a `T?` the candidate writes itself,
    /// or infers from the requested result, is not. `at_read` is the trial
    /// as the outer reads make it, where they change it.
    Requirement {
        as_read: AsRead,
        at_read: Option<Rc<AtRead>>,
    },
    /// The same conditions at another reading, asked whether they could
    /// hold. One that ties, and whose operands change once `as_read` is
    /// read, is taken to hold. One that does not hold there is told so,
    /// though the reading under judgement gives it other types: the
    /// conditions then fail for more than the tie, and the read is called
    /// for (#1832). While `searching` for a tie none is told, so that each
    /// one is come to.
    Proof { as_read: AsRead, searching: bool },
}

/// A candidate trial for a requirement as the outer reads make it: its
/// generic arguments, its inferred type packs, and its parameters.
pub(super) struct AtRead {
    generics: Vec<Argument>,
    type_packs: Vec<hir::TypePackArgument>,
    taken: Signature,
    /// The operands it is supplied once read, by argument.
    read: Vec<Type>,
    /// What the read call asks of its result, and the types the
    /// operator's own requirement admits for it (GEN-8). `None` where
    /// that call would be rejected before any candidate is tried.
    call: ReadCall,
    /// The `result<T, error>` the read call asks for, where the trial is
    /// for its success alone and `call` has that `T`.
    success: Option<Type>,
}

/// What one trial of a candidate's conditions knows of nullable ties.
#[derive(Default)]
pub(super) struct TieFrame {
    /// The requirements that do not hold for the trial's reading.
    blocked: Vec<Ask>,
    asking: Asking,
    /// What `asking` took note of. For a proof, a requirement that tied
    /// stands here with the types it is asked with once read.
    noted: Vec<Ask>,
    /// The candidate's generic parameters whose read a requirement in
    /// `blocked` refused.
    refused: Vec<usize>,
    /// The types the requirement being tested is asked with once the
    /// outer reads are made, where those are other types.
    supplied_read: Option<Vec<Type>>,
    /// The result it is asked to give once they are made, where that is
    /// another type.
    result_read: Option<Type>,
    /// What the call it names asks of its result once they are made
    /// (GEN-8), where they are.
    read_call: Option<ReadCall>,
}

/// What the call a requirement names asks of its result once the outer
/// reads are made, and the types the operator's own requirement admits
/// for it (GEN-8). `None` where that call would be rejected before any
/// candidate is tried (GEN-13).
pub(super) type ReadCall = Option<(Option<Type>, Option<Vec<Type>>)>;

impl TieFrame {
    /// Mark in `held` the parameters whose read was refused, and give
    /// whether one was not marked before: a reading that keeps it whole
    /// is then still to be tried.
    pub(super) fn keep_refused_whole(&self, held: &mut [bool]) -> bool {
        let mut more = false;
        for &parameter in &self.refused {
            more |= !std::mem::replace(&mut held[parameter], true);
        }
        more
    }
}

/// What the typer knows of nullable ties.
#[derive(Default)]
pub(super) struct NullableTies {
    /// How many requirement tests so far have had no answer for a tie.
    /// Not rolled back: a test compares it before and after.
    count: u32,
    /// The requirements counted, so that a kept answer is counted again
    /// for the next candidate that asks it. One that tied only below
    /// itself is counted again for the same outer reads, of its operands
    /// and of its result (#1886, #1902).
    requirements: Vec<(Tested, Option<OuterReads>)>,
    /// Each requirement tested with outer reads, with those reads: whether
    /// it ties below itself depends on them, so a kept answer tells it only
    /// for the same reads.
    tested_reads: Vec<(Tested, OuterReads)>,
    frame: TieFrame,
    /// The construct whose search for readings was last reported as too
    /// long.
    limited: Option<Location>,
    /// The quantifier passes the requirement about to be tested is asked
    /// on (GEN-10). Its test takes them.
    passes: Vec<PackEntry>,
}

/// The types a requirement under test is asked with once the outer reads
/// are made, and the result it is asked to give then, where that is
/// another.
type OuterReads = (Vec<Type>, Option<Type>);

/// What [`NullableTies::begin_requirement`] set aside for one test.
pub(super) struct RequirementScope {
    frame: TieFrame,
    count: u32,
    asked: Ask,
    /// The result it is asked to give once the outer reads are made.
    result_read: Option<Type>,
}

/// How one requirement's test went, for [`NullableTies::judged`].
pub(super) struct RequirementOutcome {
    tied: bool,
    asked: Ask,
    /// The requirement as it is asked once the outer reads are made,
    /// where those give it other operands.
    read: Option<Ask>,
}

impl NullableTies {
    /// Whether the requirement at `node`, supplied with `operands` and
    /// asked to give `result`, may not be answered for the reading being
    /// judged.
    pub(super) fn blocks(
        &self,
        node: &SourceUse,
        operands: &[(SourceUse, Type)],
        result: Option<&Type>,
    ) -> bool {
        self.frame.blocked.iter().any(|ask| {
            ask.site == node.site()
                && ask.result.as_ref() == result
                && ask.operands.iter().eq(operands.iter().map(|(_, ty)| ty))
        })
    }

    /// The types the requirement being tested is supplied with once the
    /// outer reads are made, where those are other types.
    pub(super) fn read_operands(&self) -> Option<&[Type]> {
        self.frame.supplied_read.as_deref()
    }

    /// The result it is asked to give once they are made, where that is
    /// another type.
    pub(super) fn read_arrow(&self) -> Option<&Type> {
        self.frame.result_read.as_ref()
    }

    /// Note what the call the requirement names asks of its result once
    /// the outer reads are made.
    pub(super) fn ask_read_call(&mut self, call: Option<ReadCall>) {
        self.frame.read_call = call;
    }

    /// Ask the next requirement tested on the quantifier passes `passes`,
    /// or on none.
    pub(super) fn ask_on_passes(&mut self, passes: &[PackEntry]) {
        self.passes = passes.to_vec();
    }

    /// Begin the test of the requirement at `node`, supplied with
    /// `operands` and asked to give `result`. The candidates it tries have
    /// conditions of their own, so this trial's frame is set aside.
    pub(super) fn begin_requirement(
        &mut self,
        program: &Program,
        node: &SourceUse,
        operands: &[(SourceUse, Type)],
        result: Option<&Type>,
    ) -> RequirementScope {
        let asked = Ask {
            site: node.site(),
            operands: operands.iter().map(|(_, ty)| ty.clone()).collect(),
            result: result.cloned(),
        };
        let passes = std::mem::take(&mut self.passes);
        let (supplied_read, result_read) = match &self.frame.asking {
            Asking::Requirement { as_read, .. } | Asking::Proof { as_read, .. } => {
                let on_passes;
                let as_read = if passes.is_empty() {
                    as_read
                } else {
                    on_passes = as_read.on_passes(&passes);
                    &on_passes
                };
                (
                    operands_once_read(program, node, &asked.operands, as_read),
                    result_once_read(program, node, result, as_read),
                )
            }
            Asking::Call | Asking::Noting => (None, None),
        };
        let below = TieFrame {
            supplied_read,
            result_read: result_read.clone().filter(|read| Some(read) != result),
            ..TieFrame::default()
        };
        RequirementScope {
            frame: std::mem::replace(&mut self.frame, below),
            count: self.count,
            asked,
            result_read,
        }
    }

    /// End that test.
    pub(super) fn end_requirement(&mut self, scope: RequirementScope) -> RequirementOutcome {
        let below = std::mem::replace(&mut self.frame, scope.frame);
        let tied = self.count > scope.count;
        self.count = scope.count;
        let read = below.supplied_read.map(|operands| Ask {
            site: scope.asked.site,
            operands,
            result: scope.result_read,
        });
        RequirementOutcome {
            tied,
            asked: scope.asked,
            read,
        }
    }

    /// What a requirement comes to for the conditions being judged, given
    /// what its test came to and how it went.
    pub(super) fn judged(
        &mut self,
        outcome: RequirementOutcome,
        verdict: Option<bool>,
    ) -> Option<bool> {
        let tied = outcome.read.filter(|_| outcome.tied);
        match &self.frame.asking {
            Asking::Call => verdict,
            Asking::Noting => {
                self.frame.noted.push(outcome.asked);
                verdict
            }
            Asking::Requirement { .. } => {
                if let Some(read) = tied {
                    self.count += 1;
                    self.frame.noted.push(read);
                }
                verdict
            }
            Asking::Proof { searching, .. } => {
                let searching = *searching;
                let holds = if let Some(read) = tied {
                    self.frame.noted.push(read);
                    Some(true)
                } else {
                    verdict
                };
                if searching { None } else { holds }
            }
        }
    }

    /// The count to give [`NullableTies::answered`] once the requirement
    /// about to be tested has its candidates.
    pub(super) fn count(&self) -> u32 {
        self.count
    }

    /// The outer reads the requirement about to be tested is asked with,
    /// where there are any.
    fn outer_reads(&self) -> Option<OuterReads> {
        let supplied = self.frame.supplied_read.clone()?;
        Some((supplied, self.frame.result_read.clone()))
    }

    /// Whether a kept answer to `key` tells whether it ties for the outer
    /// reads it is asked with now: there are none, or it was tested with
    /// the same. Otherwise it is to be tested again (#1886, #1902).
    pub(super) fn replays(&self, key: &Tested) -> bool {
        self.outer_reads().is_none_or(|reads| {
            (self.tested_reads.iter()).any(|(tested, read)| tested == key && *read == reads)
        })
    }

    /// Count a kept answer again where it was a tie.
    pub(super) fn kept(&mut self, key: Option<&Tested>) {
        let reads = self.outer_reads();
        let again = |(tested, read): &(Tested, Option<OuterReads>)| {
            Some(tested) == key && (read.is_none() || *read == reads)
        };
        if self.requirements.iter().any(again) {
            self.count += 1;
        }
    }

    /// Count a requirement that `selected` candidates answer. Several
    /// that tie on a nullable operand give it no answer, and so does a
    /// tie below it that left none. A tie below a requirement that is
    /// answered is not counted.
    pub(super) fn answered(
        &mut self,
        before: u32,
        selected: usize,
        nullable_operand: bool,
        key: Option<&Tested>,
    ) {
        let tied = match selected {
            0 => self.count > before,
            1 => false,
            _ => nullable_operand,
        };
        self.count = before + u32::from(tied);
        if let (Some(key), Some(reads)) = (key, self.outer_reads()) {
            let tested = (key.clone(), reads);
            if !self.tested_reads.contains(&tested) {
                self.tested_reads.push(tested);
            }
        }
        if let Some(key) = key.filter(|_| tied) {
            let below = if selected == 0 {
                self.outer_reads()
            } else {
                None
            };
            let counted = (key.clone(), below);
            if !self.requirements.contains(&counted) {
                self.requirements.push(counted);
            }
        }
    }
}

/// One candidate as a call tries it, with what its conditions and the
/// operator's are judged from.
pub(super) struct CandidateTrial<'t> {
    pub(super) operator: OperatorRef,
    pub(super) public: &'t Signature,
    /// The candidate's module and declaration.
    pub(super) candidate: (usize, usize),
    /// The candidate as it is declared, and as the trial takes it.
    pub(super) declared: &'t Signature,
    pub(super) taken: &'t Signature,
    /// What the trial binds the candidate's generic parameters to.
    pub(super) generics: &'t [Argument],
    pub(super) type_packs: &'t [hir::TypePackArgument],
    pub(super) given: &'t [Given],
    pub(super) bound: &'t [Place],
    pub(super) place: Option<&'t Type>,
    /// Whether the call widens an integer literal, and converts an
    /// argument to its payload, as [`Typer::fits_call`] takes them.
    pub(super) fit: (bool, bool),
    /// GEN-5, GEN-6: the `result<T, error>` the call's place expects,
    /// where the candidate is tried for its success alone: `place` is
    /// then that `T`, and the candidate must guarantee the success.
    pub(super) success: Option<&'t Type>,
}

/// The ways one generic parameter of a candidate can be bound, for a
/// proof about one trial.
struct Binding {
    forms: Vec<Argument>,
    /// Per form: what it becomes once the `T?` in it that the trial reads
    /// is read. The form itself where the trial reads none.
    as_read: Vec<Argument>,
}

impl Binding {
    fn fixed(argument: &Argument, as_read: Option<&Argument>) -> Self {
        Binding {
            forms: vec![argument.clone()],
            as_read: vec![as_read.unwrap_or(argument).clone()],
        }
    }

    fn nullable(&self) -> bool {
        self.forms != self.as_read
    }

    /// The readings of `whole` (ERR-12, ERR-15), where a trial that binds
    /// `taken` has one of them.
    fn readable(whole: &Argument, taken: &Argument) -> Self {
        let mut types = Vec::new();
        // The forms that hold a `T?`, each with that T.
        let mut stripped = Vec::new();
        if let Argument::Type(ty) = whole {
            types.push(ty.clone());
            match ty {
                Type::Nullable(value) => {
                    types.push(value.as_ref().clone());
                    stripped.push((0, value.as_ref().clone()));
                }
                Type::Result { value, .. } => {
                    types.push(value.as_ref().clone());
                    if let Type::Nullable(required) = value.as_ref() {
                        types.push(required.as_ref().clone());
                        stripped.push((0, required.as_ref().clone()));
                        stripped.push((1, required.as_ref().clone()));
                    }
                }
                _ => {}
            }
        }
        let forms: Vec<Argument> = types.into_iter().map(Argument::Type).collect();
        if !forms.contains(taken) {
            return Binding::fixed(taken, None);
        }
        let as_read = forms
            .iter()
            .enumerate()
            .map(|(form, whole)| {
                let reads = stripped
                    .iter()
                    .any(|(of, ty)| *of == form && *taken == Argument::Type(ty.clone()));
                if reads { taken } else { whole }.clone()
            })
            .collect();
        Binding { forms, as_read }
    }
}

/// Whose condition a part of a proof is written in.
#[derive(Clone, Copy)]
enum Writer {
    Operator,
    Candidate,
}

/// A part of a condition that the connectives join: a relation, a
/// requirement, a quantifier.
#[derive(Clone)]
struct Atom {
    writer: Writer,
    node: SourceUse,
    /// The candidate's generic parameters that can change it.
    names: Vec<usize>,
    /// Where set, the atom asks whether a requirement in it ties that is
    /// this one once read.
    tie: Option<Ask>,
}

/// A condition as its connectives join its atoms (GEN-15).
enum Formula {
    Not(Box<Formula>),
    All(Vec<Formula>),
    Any(Vec<Formula>),
    Atom(usize),
}

/// The truth values something takes over a set of readings.
#[derive(Clone, Copy)]
struct Truth {
    holds: bool,
    fails: bool,
}

/// The search would take more evaluations than one proof is given.
struct TooLong;

/// The most times one proof asks what an atom comes to at a reading. An
/// answer kept from before counts too: the branches of a search can ask
/// for those alone, without end.
const MOST_EVALUATIONS: usize = 1 << 16;

/// The most generic parameters of one candidate that readings are tried
/// with kept whole, each with and without its read.
const MOST_KEPT_WHOLE: usize = 8;

/// The most readings of one candidate for a call tried with a `T?` kept
/// whole: as many as [`MOST_KEPT_WHOLE`] parameters give.
pub(super) const MOST_KEPT_WHOLE_TRIALS: usize = 1 << MOST_KEPT_WHOLE;

/// The conditions of one candidate trial, ready to be judged at other
/// readings of the call.
struct Proof<'t> {
    trial: &'t CandidateTrial<'t>,
    readings: Vec<Binding>,
    /// The candidate's inferred type packs, with what the outer reads make
    /// of them where the candidate is tried for a requirement.
    packs: Rc<[PackAsRead]>,
    /// For each generic parameter of the operator, the candidate's
    /// parameters that decide it.
    decided_by: Vec<Vec<usize>>,
    laws: Vec<(Site, Option<bool>)>,
    options: Vec<CandidateOption>,
    atoms: Vec<Atom>,
    conditions: Vec<usize>,
    roots: Vec<Formula>,
    /// What each atom came to, by the forms of the parameters it names.
    told: HashMap<(usize, Vec<usize>), Truth>,
    left: usize,
    /// Where set, each atom is judged as a call judges it, with these
    /// requirements not holding, and holds only where it is told to.
    without: Option<Vec<Ask>>,
    /// Where the candidate is tried for a requirement: what the outer
    /// reads bind the generic parameters to, the operator's among them.
    /// The operator's are read from the result asked once read, which the
    /// trial's own place does not give (#1902).
    outer: Option<Rc<[(Location, Argument)]>>,
}

impl<'t> Proof<'t> {
    fn new(typer: &Typer<'_>, trial: &'t CandidateTrial<'t>, readings: Vec<Binding>) -> Self {
        let program = typer.env.program;
        let decided_by = trial
            .public
            .generics
            .iter()
            .map(|generic| {
                let mut deciders = Vec::new();
                for (parameter, slot) in trial
                    .public
                    .parameters
                    .iter()
                    .zip(trial.public.candidate_parameters(trial.taken))
                {
                    let Some(declared) = slot.and_then(|slot| trial.declared.parameters.get(slot))
                    else {
                        continue;
                    };
                    if !mentions(&parameter.ty, &[generic.at]) {
                        continue;
                    }
                    for (index, own) in trial.declared.generics.iter().enumerate() {
                        if mentions(&declared.ty, &[own.at]) && !deciders.contains(&index) {
                            deciders.push(index);
                        }
                    }
                }
                deciders
            })
            .collect();
        let (module, declaration) = trial.candidate;
        let candidate = program.modules[module].declarations[declaration].requirement(program);
        let operator = program.modules[trial.operator.module].declarations
            [trial.operator.declaration]
            .requirement(program);
        let (laws, options) = match &candidate {
            Some(condition) => typer.candidate_condition_facts(trial, condition),
            None => Default::default(),
        };
        let packs = (trial.type_packs.iter())
            .filter_map(|pack| {
                Some(PackAsRead {
                    at: trial.declared.generics.get(pack.parameter)?.at,
                    length: pack.types.len(),
                    read: None,
                    keys: pack.keys.clone(),
                })
            })
            .collect();
        let mut proof = Proof {
            trial,
            readings,
            packs,
            decided_by,
            laws,
            options,
            atoms: Vec::new(),
            conditions: Vec::new(),
            roots: Vec::new(),
            told: HashMap::new(),
            left: MOST_EVALUATIONS,
            without: None,
            outer: None,
        };
        for (writer, condition) in [(Writer::Operator, operator), (Writer::Candidate, candidate)] {
            if let Some(condition) = condition {
                let root = proof.formula(program, writer, &condition);
                proof.roots.push(root);
            }
        }
        proof.conditions = (0..proof.atoms.len()).collect();
        proof
    }

    fn formula(&mut self, program: &Program, writer: Writer, node: &SourceUse) -> Formula {
        let node = node.condition_term();
        match node.predicate() {
            Some(Predicate::Not) => {
                if let Some(operand) = node.operand(Operand::Sole) {
                    return Formula::Not(Box::new(self.formula(program, writer, &operand)));
                }
            }
            // GEN-3: a disjunction of categories of one operand is one
            // question of it.
            Some(connective @ (Predicate::And | Predicate::Or))
                if category_disjunction(&node).is_none() =>
            {
                if let Some((left, right)) = node.predicate_pair() {
                    let all = connective == Predicate::And;
                    // A run of one connective is one list of parts.
                    let mut parts = Vec::new();
                    for side in [left, right] {
                        match self.formula(program, writer, &side) {
                            Formula::All(inner) if all => parts.extend(inner),
                            Formula::Any(inner) if !all => parts.extend(inner),
                            side => parts.push(side),
                        }
                    }
                    return if all {
                        Formula::All(parts)
                    } else {
                        Formula::Any(parts)
                    };
                }
            }
            _ => {}
        }
        let reads: Vec<Location> = node.generic_reads(program).collect();
        let names = self.names(writer, &reads);
        self.atoms.push(Atom {
            writer,
            node,
            names,
            tie: None,
        });
        Formula::Atom(self.atoms.len() - 1)
    }

    /// The candidate's generic parameters that can change what is written
    /// by `writer` with the generic parameters `reads`.
    fn names(&self, writer: Writer, reads: &[Location]) -> Vec<usize> {
        let mut names = Vec::new();
        match writer {
            Writer::Candidate => {
                for (index, generic) in self.trial.declared.generics.iter().enumerate() {
                    if reads.contains(&generic.at) {
                        names.push(index);
                    }
                }
            }
            Writer::Operator => {
                for (generic, deciders) in self.trial.public.generics.iter().zip(&self.decided_by) {
                    if reads.contains(&generic.at) {
                        names.extend(deciders.iter().copied());
                    }
                }
            }
        }
        names.sort_unstable();
        names.dedup();
        names
    }

    /// The generic arguments and inferred type packs of `writer`'s
    /// declaration where the candidate's parameters are bound to
    /// `arguments`. GEN-10: a pack the operator's tuple captures is a
    /// sequence, as at the call.
    fn written_with(
        &self,
        typer: &Typer<'_>,
        writer: Writer,
        arguments: &[Argument],
    ) -> (Vec<Argument>, Vec<hir::TypePackArgument>) {
        match writer {
            Writer::Candidate => (arguments.to_vec(), self.trial.type_packs.to_vec()),
            Writer::Operator => typer.public_bindings(
                self.trial.operator,
                self.trial.public,
                (
                    &self.taken_with(arguments),
                    (self.trial.type_packs, self.trial.bound),
                ),
                (self.trial.place, None),
                self.trial.given,
            ),
        }
    }

    /// The inferred type packs a condition of `writer`'s is judged with,
    /// bound to `whole`, with what they take once bound to `read`. A
    /// candidate's are the trial's, and no read of the call changes them.
    /// Where the candidate is tried for a requirement, an operator's pack
    /// is what the outer reads make of it, read from the operands
    /// ([`Typer::weigh_nested_ties`]); one the candidate's parameters give
    /// would lose a pack of the candidate's that it stands beside.
    fn packs(
        &self,
        writer: Writer,
        whole: &[hir::TypePackArgument],
        read: &[hir::TypePackArgument],
    ) -> Rc<[PackAsRead]> {
        match writer {
            Writer::Candidate => Rc::clone(&self.packs),
            Writer::Operator => public_packs_as_read(self.trial.public, whole, read)
                .into_iter()
                .map(|pack| {
                    (self.packs.iter())
                        .find(|outer| outer.at == pack.at && outer.length == pack.length)
                        .cloned()
                        .unwrap_or(pack)
                })
                .collect(),
        }
    }

    /// Judge `atom` as it is written, with `arguments` for the generic
    /// parameters of the declaration that writes it.
    fn judge(
        &self,
        typer: &mut Typer<'_>,
        atom: &Atom,
        (arguments, packs): (&[Argument], &[hir::TypePackArgument]),
        frame: TieFrame,
    ) -> (Option<bool>, TieFrame) {
        let mark = typer.mark();
        let judged = typer.with_tie_frame(frame, |typer| match atom.writer {
            Writer::Candidate => typer.condition_part_holds(
                self.trial.candidate,
                (arguments, packs),
                (&self.laws, &self.options),
                &atom.node,
            ),
            Writer::Operator => typer.condition_part_holds(
                (self.trial.operator.module, self.trial.operator.declaration),
                (arguments, packs),
                (&[], &[]),
                &atom.node,
            ),
        });
        typer.take_back(mark, false);
        judged
    }

    /// The requirements the conditions ask at the trial's own reading,
    /// those in `blocked` not holding.
    fn asked(&self, typer: &mut Typer<'_>, blocked: &[Ask]) -> Vec<Ask> {
        let mut asked = Vec::new();
        for &index in &self.conditions {
            let atom = &self.atoms[index];
            let (arguments, packs) = self.written_with(typer, atom.writer, self.trial.generics);
            let frame = TieFrame {
                blocked: blocked.to_vec(),
                asking: Asking::Noting,
                ..TieFrame::default()
            };
            asked.extend(self.judge(typer, atom, (&arguments, &packs), frame).1.noted);
        }
        asked
    }

    /// Whether keeping the candidate's parameter `name` whole, with the
    /// others as the trial binds them, supplies the requirement at `node`
    /// other types than it is `asked` with. A parameter named only under
    /// `strip_null` does not (GEN-3).
    fn changes_operands(
        &self,
        typer: &Typer<'_>,
        writer: Writer,
        node: &SourceUse,
        asked: &Ask,
        name: usize,
    ) -> bool {
        let binding = &self.readings[name];
        let generics = match writer {
            Writer::Candidate => &self.trial.declared.generics,
            Writer::Operator => &self.trial.public.generics,
        };
        let mut wholes = binding
            .forms
            .iter()
            .zip(&binding.as_read)
            .filter(|(whole, read)| whole != read);
        let (_, asked_packs) = self.written_with(typer, writer, self.trial.generics);
        wholes.any(|(whole, _)| {
            let mut arguments = self.trial.generics.to_vec();
            arguments[name] = whole.clone();
            let (arguments, packs) = self.written_with(typer, writer, &arguments);
            let kept = AsRead {
                packs: self.packs(writer, &asked_packs, &packs),
                changed: generics
                    .iter()
                    .map(|generic| generic.at)
                    .zip(arguments)
                    .collect(),
                members: Vec::new(),
            };
            operands_once_read(typer.env.program, node, &asked.operands, &kept).is_some()
        })
    }

    fn evaluate(&self, typer: &mut Typer<'_>, atom: &Atom, chosen: &[usize]) -> Truth {
        let of = |forms: fn(&Binding) -> &Vec<Argument>| -> Vec<Argument> {
            self.readings
                .iter()
                .zip(chosen)
                .map(|(binding, &form)| forms(binding)[form].clone())
                .collect()
        };
        let (arguments, packs) =
            self.written_with(typer, atom.writer, &of(|binding| &binding.forms));
        let generics = match atom.writer {
            Writer::Candidate => &self.trial.declared.generics,
            Writer::Operator => &self.trial.public.generics,
        };
        let (read, read_packs) = match (atom.writer, &self.outer) {
            // GEN-2: the result asked once read binds the operator's
            // generics before the operands do, so they are those the outer
            // reads give. Its packs are `self.packs` already.
            (Writer::Operator, Some(outer)) => {
                let read = (generics.iter().zip(&arguments))
                    .map(|(generic, whole)| {
                        let read = outer.iter().find(|(at, _)| *at == generic.at);
                        read.map_or(whole, |(_, read)| read).clone()
                    })
                    .collect();
                (read, packs.clone())
            }
            _ => self.written_with(typer, atom.writer, &of(|binding| &binding.as_read)),
        };
        let as_read = AsRead {
            packs: self.packs(atom.writer, &packs, &read_packs),
            changed: generics
                .iter()
                .zip(arguments.iter().zip(read))
                .filter(|(_, (whole, read))| *whole != read)
                .map(|(generic, (_, read))| (generic.at, read))
                .collect(),
            members: Vec::new(),
        };
        let frame = match &self.without {
            Some(blocked) => TieFrame {
                blocked: blocked.clone(),
                ..TieFrame::default()
            },
            None => TieFrame {
                asking: Asking::Proof {
                    as_read,
                    searching: atom.tie.is_some(),
                },
                ..TieFrame::default()
            },
        };
        let (held, frame) = self.judge(typer, atom, (&arguments, &packs), frame);
        if self.without.is_some() {
            let holds = held == Some(true);
            return Truth {
                holds,
                fails: !holds,
            };
        }
        match &atom.tie {
            Some(ask) => {
                let holds = frame.noted.contains(ask);
                Truth {
                    holds,
                    fails: !holds,
                }
            }
            None => Truth {
                holds: held != Some(false),
                fails: held != Some(true),
            },
        }
    }

    /// The candidate as the trial takes it, but with `arguments` for its
    /// generic parameters where those differ from the trial's.
    fn taken_with(&self, arguments: &[Argument]) -> Signature {
        let own: Vec<Location> = self.trial.declared.generics.iter().map(|g| g.at).collect();
        let changed: Vec<Location> = own
            .iter()
            .zip(arguments.iter().zip(self.trial.generics))
            .filter(|(_, (now, then))| now != then)
            .map(|(at, _)| *at)
            .collect();
        let map: Vec<(Location, &Argument)> = own.iter().copied().zip(arguments).collect();
        let mut taken = self.trial.taken.clone();
        for (parameter, declared) in taken
            .parameters
            .iter_mut()
            .zip(&self.trial.declared.parameters)
        {
            if mentions(&declared.ty, &changed) {
                parameter.ty = placed(substitute_within(&declared.ty, &map), &own);
            }
        }
        taken
    }

    /// What `atom` comes to over the forms `allowed` leaves the
    /// parameters it names, those `fixed` decides aside.
    fn atom(
        &mut self,
        typer: &mut Typer<'_>,
        index: usize,
        fixed: &[Option<usize>],
        allowed: &[Vec<usize>],
    ) -> Result<Truth, TooLong> {
        let atom = self.atoms[index].clone();
        let choices: Vec<Vec<usize>> = atom
            .names
            .iter()
            .map(|&name| fixed[name].map_or_else(|| allowed[name].clone(), |form| vec![form]))
            .collect();
        let mut chosen: Vec<usize> = allowed.iter().map(|forms| forms[0]).collect();
        let mut at = vec![0; choices.len()];
        let mut truth = Truth {
            holds: false,
            fails: false,
        };
        loop {
            let key: Vec<usize> = at.iter().zip(&choices).map(|(&i, of)| of[i]).collect();
            for (&name, &form) in atom.names.iter().zip(&key) {
                chosen[name] = form;
            }
            let key = (index, key);
            self.left = self.left.checked_sub(1).ok_or(TooLong)?;
            let one = match self.told.get(&key) {
                Some(&told) => told,
                None => {
                    let told = self.evaluate(typer, &atom, &chosen);
                    self.told.insert(key, told);
                    told
                }
            };
            truth.holds |= one.holds;
            truth.fails |= one.fails;
            if truth.holds && truth.fails {
                return Ok(truth);
            }
            // The next combination, counting with one digit a parameter.
            let Some(digit) = (0..at.len()).find(|&i| at[i] + 1 < choices[i].len()) else {
                return Ok(truth);
            };
            at[..digit].fill(0);
            at[digit] += 1;
        }
    }

    /// How many readings of its parameters `formula` is told over, at most.
    fn cost(&self, formula: &Formula, fixed: &[Option<usize>], allowed: &[Vec<usize>]) -> usize {
        match formula {
            Formula::Atom(index) => self.atoms[*index]
                .names
                .iter()
                .filter(|&&name| fixed[name].is_none())
                .fold(1, |cost: usize, &name| {
                    cost.saturating_mul(allowed[name].len())
                }),
            Formula::Not(inner) => self.cost(inner, fixed, allowed),
            Formula::All(parts) | Formula::Any(parts) => {
                parts.iter().fold(0, |cost: usize, part| {
                    cost.saturating_add(self.cost(part, fixed, allowed))
                })
            }
        }
    }

    fn truth(
        &mut self,
        typer: &mut Typer<'_>,
        formula: &Formula,
        fixed: &[Option<usize>],
        allowed: &[Vec<usize>],
    ) -> Result<Truth, TooLong> {
        match formula {
            Formula::Atom(index) => self.atom(typer, *index, fixed, allowed),
            Formula::Not(inner) => {
                let inner = self.truth(typer, inner, fixed, allowed)?;
                Ok(Truth {
                    holds: inner.fails,
                    fails: inner.holds,
                })
            }
            Formula::All(parts) | Formula::Any(parts) => {
                let all = matches!(formula, Formula::All(_));
                let mut joined = Truth {
                    holds: all,
                    fails: !all,
                };
                // The parts told over the fewest readings first: one may
                // settle the rest.
                let mut ordered: Vec<&Formula> = parts.iter().collect();
                ordered.sort_by_cached_key(|part| self.cost(part, fixed, allowed));
                for part in ordered {
                    let part = self.truth(typer, part, fixed, allowed)?;
                    if all {
                        joined.holds &= part.holds;
                        joined.fails |= part.fails;
                        if !joined.holds {
                            break;
                        }
                    } else {
                        joined.holds |= part.holds;
                        joined.fails &= part.fails;
                        if !joined.fails {
                            break;
                        }
                    }
                }
                Ok(joined)
            }
        }
    }

    /// Whether the conditions, and the atom `also` where one is given,
    /// could hold together at one reading that `allowed` leaves.
    ///
    /// The parameters in `first` are decided before anything is judged.
    /// Each atom is then told over the readings of the parameters it
    /// names, so alternatives that each name their own cost their own
    /// readings and no more. Of the rest, only a parameter that several
    /// atoms name is decided in turn, and only while the conditions could
    /// still hold.
    fn possible(
        &mut self,
        typer: &mut Typer<'_>,
        (also, first): (Option<usize>, &[usize]),
        fixed: &mut [Option<usize>],
        allowed: &[Vec<usize>],
    ) -> Result<bool, TooLong> {
        let open =
            |name: usize, fixed: &[Option<usize>]| fixed[name].is_none() && allowed[name].len() > 1;
        let mut next = first.iter().copied().find(|&name| open(name, fixed));
        if next.is_none() {
            if let Some(index) = also
                && !self.atom(typer, index, fixed, allowed)?.holds
            {
                return Ok(false);
            }
            let roots = std::mem::take(&mut self.roots);
            let mut holds = Ok(true);
            for root in &roots {
                holds = self
                    .truth(typer, root, fixed, allowed)
                    .map(|truth| truth.holds);
                if !matches!(holds, Ok(true)) {
                    break;
                }
            }
            self.roots = roots;
            if !holds? {
                return Ok(false);
            }
            let mut mentioned = vec![0; self.readings.len()];
            for index in self.conditions.iter().copied().chain(also) {
                for &name in &self.atoms[index].names {
                    mentioned[name] += 1;
                }
            }
            next = (0..mentioned.len())
                .filter(|&name| open(name, fixed) && mentioned[name] > 1)
                .max_by_key(|&name| mentioned[name]);
        }
        let Some(name) = next else {
            return Ok(true);
        };
        let mut found = Ok(false);
        for &form in &allowed[name] {
            fixed[name] = Some(form);
            found = self.possible(typer, (also, first), fixed, allowed);
            if !matches!(found, Ok(false)) {
                break;
            }
        }
        fixed[name] = None;
        found
    }
}

impl Typer<'_> {
    /// Run one part of a candidate's trial with `frame`, and give the
    /// frame back with what the part noted in it.
    pub(super) fn with_tie_frame<T>(
        &mut self,
        frame: TieFrame,
        trial: impl FnOnce(&mut Self) -> T,
    ) -> (T, TieFrame) {
        let outer = std::mem::replace(&mut self.nullable_ties.frame, frame);
        let result = trial(self);
        (
            result,
            std::mem::replace(&mut self.nullable_ties.frame, outer),
        )
    }

    /// The frame to judge the conditions of `trial` with. `requirement`:
    /// the candidate is tried for a requirement. `whole` is given for a
    /// trial that reads its operands: what the parameters are bound to
    /// with each argument whole, and which of them the trial may read.
    pub(super) fn tie_frame(
        &mut self,
        trial: &CandidateTrial<'_>,
        requirement: bool,
        whole: Option<(&[Argument], &[bool])>,
    ) -> TieFrame {
        if requirement {
            let (as_read, at_read) = self.parameters_once_read(trial);
            return TieFrame {
                asking: Asking::Requirement {
                    as_read,
                    at_read: at_read.map(Rc::new),
                },
                ..TieFrame::default()
            };
        }
        match whole {
            Some(whole) => self.blocked_by_ties(trial, whole),
            None => TieFrame::default(),
        }
    }

    /// For a candidate tried for a requirement: what its generic
    /// parameters, and the operator's, are bound to once the outer reads
    /// are made, for those that the requirement's operands decide
    /// otherwise then. A parameter that only the requested result decides
    /// is none of them. With it, the trial as those reads make it.
    fn parameters_once_read(&self, trial: &CandidateTrial<'_>) -> (AsRead, Option<AtRead>) {
        let Some(read) = &self.nullable_ties.frame.supplied_read else {
            return (AsRead::default(), None);
        };
        let generics = &trial.declared.generics;
        // GEN-8: the read call asks of its result what its operands and
        // arrow do once read, as `answered` has it; with the whole place
        // where that is not told.
        let call = (self.nullable_ties.frame.read_call.clone()).unwrap_or_else(|| {
            let requested = self.nullable_ties.frame.result_read.as_ref();
            Some((requested.or(trial.place).cloned(), None))
        });
        // GEN-5, GEN-6: a trial for the success of a `result<T, error>`
        // place is for the read call's `T` (#1886).
        let mut success = None;
        let call = call.map(
            |(place, among)| match (trial.success, success_of(place.as_ref())) {
                (Some(_), Some((result, payload))) => {
                    let payload = payload.clone();
                    success = Some(result.clone());
                    (Some(payload), among)
                }
                _ => (place, among),
            },
        );
        let place = call.as_ref().and_then(|(place, _)| place.as_ref());
        let packs = packs_once_read(trial, read, place);
        // GEN-10: the trial has decided how a written sequence splits
        // between its packs. Seeded with that, inference binds what stands
        // beside them whichever operand it comes to first.
        let mut found: Vec<Option<Argument>> = vec![None; generics.len()];
        for (pack, as_read) in trial.type_packs.iter().zip(&packs) {
            if let Some(found) = found.get_mut(pack.parameter) {
                let types = as_read.read.as_ref().unwrap_or(&pack.types);
                *found = Some(Argument::Type(Type::Tuple(types.clone())));
            }
        }
        let mut taken = trial.taken.clone();
        // An operand that the reads change decides a parameter before one
        // they do not.
        for changes in [true, false] {
            for ((place, given), read) in trial.bound.iter().zip(trial.given).zip(read) {
                let Some(slot) = place.parameter() else {
                    continue;
                };
                let parameter = &trial.declared.parameters[slot];
                if (given.ty() != read) != changes || type_pack(parameter, generics).is_some() {
                    continue;
                }
                infer(&parameter.ty, read, generics, &mut found);
                if changes {
                    taken.parameters[slot].ty = read.clone();
                }
            }
        }
        let own: Vec<(Location, Argument)> = (generics.iter().zip(trial.generics).zip(found))
            .filter_map(|((generic, bound), found)| {
                let read = found.filter(|read| read != bound)?;
                (!matches!(generic.kind, GenericKind::Pack { .. })).then_some((generic.at, read))
            })
            .collect();
        let at_read = AtRead {
            success,
            ..bound_at_read(self.env.program, trial, read, call.clone())
        };
        // The candidate's packs, their entries as read.
        let read_type_packs: Vec<hir::TypePackArgument> = (trial.type_packs.iter())
            .zip(&packs)
            .map(|(pack, as_read)| {
                let mut pack = pack.clone();
                if let Some(types) = &as_read.read {
                    pack.types.clone_from(types);
                }
                pack
            })
            .collect();
        let public = |taken: &Signature, packs, place: Option<&Type>| {
            let taken = (taken, (packs, trial.bound));
            self.public_bindings(
                trial.operator,
                trial.public,
                taken,
                (place, None),
                trial.given,
            )
        };
        // GEN-10: the operator's packs, as its own condition is judged
        // with them. The arrow the reads change binds them as read,
        // splitting a sequence as it does for the trial (#1902).
        let ((whole, whole_packs), (read_arguments, read_packs)) = (
            public(trial.taken, trial.type_packs, trial.place),
            public(&taken, &read_type_packs, place),
        );
        // A parameter of the candidate that the reads change: its type,
        // or an entry a pack of it captures.
        let changes = |slot: usize| {
            trial.taken.parameters.get(slot).map(|p| &p.ty)
                != taken.parameters.get(slot).map(|p| &p.ty)
                || (trial.bound.iter().zip(trial.given).zip(read)).any(|((place, given), read)| {
                    place.parameter() == Some(slot) && given.ty() != read
                })
        };
        // A public parameter is read where a public parameter that names it
        // takes an operand the reads change. One that only the requested
        // result decides is none, as of the candidate's own.
        let supplied: Vec<Location> = (trial.public.generics.iter())
            .filter(|generic| {
                (trial.public.parameters.iter())
                    .zip(trial.public.candidate_parameters(trial.declared))
                    .any(|(parameter, slot)| {
                        slot.is_some_and(changes) && mentions(&parameter.ty, &[generic.at])
                    })
            })
            .map(|generic| generic.at)
            .collect();
        let public_packs = public_packs_as_read(trial.public, &whole_packs, &read_packs)
            .into_iter()
            .map(|pack| PackAsRead {
                read: pack.read.filter(|_| supplied.contains(&pack.at)),
                ..pack
            });
        let public = trial
            .public
            .generics
            .iter()
            .zip(whole.into_iter().zip(read_arguments))
            .filter(|(generic, (whole, read))| whole != read && supplied.contains(&generic.at))
            .map(|(generic, (_, read))| (generic.at, read));
        let as_read = AsRead {
            changed: own.into_iter().chain(public).collect(),
            packs: packs.into_iter().chain(public_packs).collect(),
            members: Vec::new(),
        };
        (as_read, Some(at_read))
    }

    /// GEN-5, GEN-16: the requirements of `trial`'s conditions, as they
    /// are asked, that its reads may not answer.
    fn blocked_by_ties(
        &mut self,
        trial: &CandidateTrial<'_>,
        (whole, readable): (&[Argument], &[bool]),
    ) -> TieFrame {
        let readings: Vec<Binding> = trial
            .generics
            .iter()
            .enumerate()
            .map(|(index, taken)| match whole.get(index) {
                Some(whole) if readable.get(index) == Some(&true) => {
                    Binding::readable(whole, taken)
                }
                _ => Binding::fixed(taken, None),
            })
            .collect();
        let mut frame = TieFrame::default();
        if !readings.iter().any(Binding::nullable) {
            return frame;
        }
        let program = self.env.program;
        let mut proof = Proof::new(self, trial, readings);
        let requirements: Vec<(usize, SourceUse)> = proof
            .atoms
            .iter()
            .enumerate()
            .flat_map(|(index, atom)| {
                atom.node
                    .operations()
                    .filter(|node| node.predicate() == Some(Predicate::Call))
                    .map(move |node| (index, node))
            })
            .collect();
        let every: Vec<Vec<usize>> = proof
            .readings
            .iter()
            .map(|binding| (0..binding.forms.len()).collect())
            .collect();
        let mut judged: Vec<Ask> = Vec::new();
        // A requirement that does not hold can bring the conditions to
        // another: the next pass of an `any`. So ask until none is new.
        loop {
            let before = frame.blocked.len();
            for ask in proof.asked(self, &frame.blocked) {
                if judged.contains(&ask) {
                    continue;
                }
                judged.push(ask.clone());
                let Some((index, node)) = requirements
                    .iter()
                    .find(|(_, node)| node.site() == ask.site)
                else {
                    continue;
                };
                let writer = proof.atoms[*index].writer;
                let mut supplying = proof.names(writer, &operand_reads(program, node));
                let nullable: Vec<usize> = supplying
                    .iter()
                    .copied()
                    .filter(|&name| proof.readings[name].nullable())
                    .collect();
                if nullable.is_empty() {
                    continue;
                }
                supplying.retain(|name| !nullable.contains(name));
                supplying.splice(0..0, nullable.iter().copied());
                proof.atoms.push(Atom {
                    tie: Some(ask.clone()),
                    ..proof.atoms[*index].clone()
                });
                let asking = Some(proof.atoms.len() - 1);
                let mut fixed = vec![None; every.len()];
                match proof.possible(self, (asking, &supplying), &mut fixed, &every) {
                    Ok(false) => {}
                    Ok(true) => {
                        for name in nullable {
                            if !frame.refused.contains(&name)
                                && proof.changes_operands(self, writer, node, &ask, name)
                            {
                                frame.refused.push(name);
                            }
                        }
                        frame.blocked.push(ask);
                    }
                    Err(TooLong) => {
                        self.report_tie_search();
                        frame.refused.clear();
                        return frame;
                    }
                }
            }
            if frame.blocked.len() == before {
                break;
            }
        }
        // Each parameter kept whole doubles the readings to try.
        if frame.refused.len() > MOST_KEPT_WHOLE {
            self.report_tie_search();
            frame.refused.clear();
        }
        frame
    }

    /// A candidate tried for a requirement was not admitted. Where
    /// requirements of its own tied since the count was `before`, that is
    /// a tie of the outer requirement only if the candidate's conditions
    /// could have held but for them.
    pub(super) fn weigh_nested_ties(
        &mut self,
        trial: &CandidateTrial<'_>,
        frame: &TieFrame,
        before: u32,
    ) {
        let Asking::Requirement { as_read, at_read } = &frame.asking else {
            return;
        };
        if frame.noted.is_empty() {
            return;
        }
        let readings: Vec<Binding> = trial
            .declared
            .generics
            .iter()
            .zip(trial.generics)
            .map(|(generic, bound)| {
                let read = as_read.changed.iter().find(|(at, _)| *at == generic.at);
                Binding::fixed(bound, read.map(|(_, read)| read))
            })
            .collect();
        let allowed = vec![vec![0]; readings.len()];
        let mut fixed = vec![None; readings.len()];
        let mut proof = Proof::new(self, trial, readings);
        proof.packs = Rc::clone(&as_read.packs);
        proof.outer = Some(as_read.changed.iter().cloned().collect());
        let count = self.nullable_ties.count;
        let possible = proof.possible(self, (None, &[]), &mut fixed, &allowed);
        if possible.is_err() {
            self.report_tie_search();
        }
        // GEN-5, GEN-16: the outer read may bring the conditions to hold
        // without what tied, by another disjunct or another pass of an
        // `any` (GEN-10). The read then answers the outer requirement, and
        // the tie refuses only the requirement that tied, not the read
        // (#1886).
        let tied = match (possible, at_read) {
            (Ok(false), _) => false,
            (Ok(true), Some(at_read)) => !self.holds_without(trial, at_read, &frame.noted),
            _ => true,
        };
        self.nullable_ties.count = if tied { count } else { before };
    }

    /// Whether the conditions of `trial`, as `at_read` has it, hold with
    /// none of the requirements in `tied` holding.
    fn holds_without(
        &mut self,
        trial: &CandidateTrial<'_>,
        at_read: &AtRead,
        tied: &[Ask],
    ) -> bool {
        // GEN-5 A3 to A5: the read call is admitted only where the
        // candidate fits it as any call's candidate must, before its
        // conditions are told: `via<X>(t: X, u: list<X>)` takes no
        // `list<str?>` once `X` is `str`.
        let Some((place, among)) = &at_read.call else {
            return false;
        };
        let given: Vec<Given> = (trial.given.iter().zip(&at_read.read))
            .map(|(given, read)| {
                let mut given = given.clone();
                given.value.ty = read.clone();
                given
            })
            .collect();
        let wanted = Wanted {
            said: None,
            place: place.as_ref(),
            among: among.clone(),
            explicit_result: false,
            callback: None,
        };
        let program = self.env.program;
        let (module, declaration) = trial.candidate;
        let candidate = &program.modules[module].declarations[declaration];
        let operator =
            &program.modules[trial.operator.module].declarations[trial.operator.declaration];
        let (widening, converting) = trial.fit;
        if !self.fits_call(
            (module, candidate, &at_read.taken),
            (operator, trial.public),
            &at_read.type_packs,
            (&given, trial.bound, &wanted),
            (widening, converting, true),
        ) {
            return false;
        }
        // GEN-6: one tried for the success of a `result<T, error>` must
        // guarantee it at the read too.
        if let Some(result) = &at_read.success
            && !candidate.kind.candidate().is_some_and(|(role, _)| {
                super::candidate_contracts::guarantees_success(
                    trial.public,
                    &at_read.taken,
                    role,
                    result,
                )
            })
        {
            return false;
        }
        let read = CandidateTrial {
            generics: &at_read.generics,
            type_packs: &at_read.type_packs,
            taken: &at_read.taken,
            given: &given,
            place: place.as_ref(),
            ..*trial
        };
        let readings: Vec<Binding> = (at_read.generics.iter())
            .map(|argument| Binding::fixed(argument, None))
            .collect();
        let allowed = vec![vec![0]; readings.len()];
        let mut fixed = vec![None; readings.len()];
        let mut proof = Proof::new(self, &read, readings);
        proof.without = Some(tied.to_vec());
        matches!(
            proof.possible(self, (None, &[]), &mut fixed, &allowed),
            Ok(true)
        )
    }

    /// The compiler's own bound on a search for readings was passed, so
    /// the call is not judged.
    pub(super) fn report_tie_search(&mut self) {
        if self.nullable_ties.limited == Some(self.construct) {
            return;
        }
        self.nullable_ties.limited = Some(self.construct);
        self.results.diagnostics.emit(crate::error(
            Category::Type,
            crate::codes::READING_LIMIT,
            self.construct,
            "judging whether a candidate's `requires` calls for reading these arguments \
             tries more readings of them than this compiler does for one statement"
                .to_string(),
            "GEN-5",
        ));
    }
}
