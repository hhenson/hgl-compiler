//! What each instance judges of the types its declaration writes, beside
//! their sizes ([`super::sizes`]), their keys and their deltas
//! (`key_types`, `type_values`): a type parameter bound to `signal`
//! (TYPE-12), a `ref` mark on an input or result (FN-16) and how many
//! arguments a struct application gives (GEN-10c).
//! In a body these are GEN-7's I11 and I10. A signature and a struct's
//! declaration are held to the rules themselves, by the types an instance
//! gives them. Part of the typing pass ([`super`]); the instance walk
//! (`values/instance_walk`) asks for the reports and moves each
//! to the call, or the written application, that makes the instance
//! (GEN-7p).
//!
//! The instance walk does not read a default. UNIT-8 judges one only for the
//! call or the construction that leaves it out, so `omitted_defaults` asks
//! for its types there, through [`branch_types`].
//!
//! What a body does with a `signal` in its expressions, an entry of a
//! tuple or `delta_value` of it, is judged by reading the body again
//! ([`Need::Signal`](crate::obligations::Need::Signal)).

use crate::substitution::Specialization;
use crate::values::tables::BranchTables;
use crate::values::written::OperandUses;
use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location};

use crate::body::Slot;
use crate::declared::packs_of;
use crate::hir::TypePackArgument;
use crate::key_types::applied_packs;
use crate::pack_types::PackTypes;
use crate::program::{Program, Role};
use crate::signals::is_signal;
use crate::type_parts::too_large;
use crate::types::{
    Argument, ConstantValue, Detail, FunctionType, GenericKind, NamedKind, Parameter, Signature,
    Type,
};
use crate::{codes, error};

/// Limits of the GEN-10c field walk for spread argument counts.
const DEPTH: usize = 32;
const APPLICATIONS: usize = 256;

/// The instance walk must count pack spreads in struct applications
/// (GEN-7 I10, GEN-10c) and check dependent `ref` marks (FN-16) even
/// when the body reads no endpoint.
pub(crate) fn instance_declarations(program: &Program) -> Vec<(usize, usize)> {
    let mut declarations = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for declaration in 0..unit.declarations.len() {
            let needs_instance = match unit.details.get(declaration) {
                Some(Detail::Callable(signature)) => {
                    let packs = type_packs(signature);
                    let marks = signature.reference
                        || signature
                            .parameters
                            .iter()
                            .any(|parameter| parameter.reference);
                    (!packs.is_empty() || (marks && !signature.generics.is_empty()))
                        && written_types(program, (module, declaration), signature)
                            .iter()
                            .any(|written| {
                                written.dependent_ref().is_some() || spreads_in(written.ty, &packs)
                            })
                }
                Some(Detail::Struct(read)) => {
                    let packs = packs_of(&read.generics);
                    !packs.is_empty()
                        && read
                            .parents
                            .iter()
                            .chain(read.members.iter().map(|member| &member.ty))
                            .any(|ty| spreads_in(ty, &packs))
                }
                _ => false,
            };
            if needs_instance {
                declarations.push((module, declaration));
            }
        }
    }
    declarations
}

/// Reports the first type `callee` writes that is none in the instance
/// `given` and `type_packs` make (ERR-9: one fault rejects the instance).
/// For a struct, `given` is its application's arguments as written.
/// `project` puts the instance's types and packs in place.
pub(crate) fn instance_types(
    program: &Program,
    callee: (usize, usize),
    (given, packs_given): (&[Argument], &[TypePackArgument]),
    composes: impl Fn(Location) -> bool,
    project: impl Fn(&Type) -> Option<Type>,
    diagnostics: &mut Diagnostics,
) {
    let signature = match program.modules[callee.0].details.get(callee.1) {
        Some(Detail::Callable(signature)) => signature,
        Some(Detail::Struct(read)) => {
            // ERR-9: an application that gives another number of arguments
            // has been refused where it is written.
            let mut seen = Vec::new();
            let widths = read.pack_widths(packs_given);
            if miscounted(program, callee, given, widths.as_deref()).is_none()
                && let Some(fault) = field_fault(
                    program,
                    callee,
                    given,
                    widths.as_deref(),
                    (&[], 0),
                    &mut seen,
                )
            {
                fault.report(fault.field, None, diagnostics);
            }
            return;
        }
        _ => return,
    };
    let signals = SignalInputs::new(program, signature, given, packs_given);
    // CTRL-16, GEN-10c: only count spreads in arms and passes this instance composes.
    let written = written_types(program, callee, signature)
        .into_iter()
        .filter(|written| composes(written.at));
    types_stand(program, written, &signals, project, diagnostics);
}

/// [`instance_types`] of `types`, each where it is written: in a branch that
/// a test of a type selects, judged for the instance that selects it
/// (GEN-7j), or in a default, judged for the call that leaves it out
/// (UNIT-8). `map` and `packs` are what that gives the generic parameters.
pub(super) fn branch_types<'t>(
    program: &Program,
    types: impl Iterator<Item = (Location, &'t Type)>,
    (map, packs): (&[(Location, &Argument)], &PackTypes<'_>),
    project: impl Fn(&Type) -> Option<Type>,
    diagnostics: &mut Diagnostics,
) {
    let given = packs.bindings().iter().copied();
    let signals = SignalInputs::of(program, map.to_vec(), given);
    let place = Place::Other;
    let written = types.map(|(at, ty)| WrittenAt { at, ty, place });
    types_stand(program, written, &signals, project, diagnostics);
}

/// Reports the first of the types `written` that is none in the instance.
fn types_stand<'t>(
    program: &Program,
    written: impl Iterator<Item = WrittenAt<'t>>,
    signals: &SignalInputs<'_>,
    project: impl Fn(&Type) -> Option<Type>,
    diagnostics: &mut Diagnostics,
) {
    for written in written {
        // FN-16, TYPE-11, TYPE-12: only the whole type under the mark
        // matters. A signal result is already barred by TYPE-12 below.
        if let Some(target) = written.dependent_ref()
            && let Some(bound) = project(target)
            && invalid_ref_target(&bound, written.place == Place::RefInput)
        {
            diagnostics.emit(ref_position_error(
                written.at,
                format!("this instance gives `{target}` the type `{bound}`"),
            ));
            return;
        }
        // TYPE-12: a `signal` "is not a result, nested shape, field,
        // const value, local's annotation"; in a body, I11.
        if written.place != Place::ValueInput
            && signals.misplaced(written.ty, written.place == Place::Input)
        {
            let ty = written.ty;
            diagnostics.emit(
                error(
                    Category::Type,
                    codes::SIGNAL_POSITION,
                    written.at,
                    format!("this instance gives `{ty}` a `signal`, which is the whole type of an input, and nothing else"),
                    "TYPE-12",
                )
                .with_note("it is not a result, a field, or a part of another type"),
            );
            return;
        }
        // GEN-10c: the expansion stands for as many arguments as its pack
        // holds in the instance, in a field of the struct applied too.
        let mut applications = Vec::new();
        dependent_applications(written.ty, &mut applications);
        let mut seen = Vec::new();
        for application in applications {
            if let Some(projected) = project(application)
                && let Some(fault) = application_fault(program, &projected, (&[], 0), &mut seen)
            {
                fault.report(written.at, Some((application, &projected)), diagnostics);
                return;
            }
        }
    }
}

/// FN-16: only the whole type under a ref mark matters.
pub(super) fn invalid_ref_target(ty: &Type, input: bool) -> bool {
    matches!(ty.omission_removed(), Type::RollingWindow { .. }) || input && is_signal(ty)
}

/// FN-16: a resolved ref mark rejects at the site selected by the reader.
pub(super) fn ref_position_error(at: Location, target: String) -> Diagnostic {
    error(
        Category::FunctionKind,
        codes::REF_POSITION,
        at,
        format!("{target}, which cannot be marked `ref`"),
        "FN-16",
    )
}

/// Where a written type stands for TYPE-12 and FN-16.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// The type of a temporal input, which may be `signal` as a whole.
    Input,
    /// A node's temporal input marked `ref`.
    RefInput,
    /// A node's result marked `ref`.
    RefResult,
    /// An ordinary input or result of a value function. FN-1 checks the
    /// argument for `type.not_ordinary` and treats callbacks separately.
    ValueInput,
    /// Any other place.
    Other,
}

/// A type a declaration writes.
struct WrittenAt<'t> {
    at: Location,
    ty: &'t Type,
    place: Place,
}

impl WrittenAt<'_> {
    /// FN-16, TYPE-14: a mark whose target the instance supplies, under
    /// an optional input's `?` too. Fixed targets are checked at declaration.
    fn dependent_ref(&self) -> Option<&Type> {
        if !matches!(self.place, Place::RefInput | Place::RefResult) {
            return None;
        }
        let ty = match self.ty {
            Type::Nullable(inner) => inner.as_ref(),
            ty => ty,
        };
        matches!(ty, Type::Parameter { .. } | Type::PackMember { .. }).then_some(ty)
    }
}

/// The types `declaration` writes that every instance of it has, each
/// where it is written: those of its signature, then those of its `expect`
/// lines and its body, annotations before the generic arguments of calls.
/// Its `requires` is judged by itself (GEN-3).
fn written_types<'p>(
    program: &'p Program,
    (module, declaration): (usize, usize),
    signature: &'p Signature,
) -> Vec<WrittenAt<'p>> {
    let declared = &program.modules[module].declarations[declaration];
    let owner = declared.typing_owner();
    let value = declared.kind.role() == Some(Role::Value);
    let nth = |configuration: bool, index: u32| {
        signature
            .parameters
            .iter()
            .filter(|parameter| parameter.configuration == configuration)
            .nth(index as usize)
    };
    let input = |parameter: &'p Parameter| {
        // FN-1, FN-17: the callback's own phase governs its inputs.
        let place = if matches!(parameter.ty, Type::Function(_)) {
            Place::Other
        } else if value {
            Place::ValueInput
        } else if parameter.constant {
            Place::Other
        } else if parameter.reference {
            Place::RefInput
        } else {
            Place::Input
        };
        (&parameter.ty, place)
    };
    let mut found = Vec::new();
    for &(slot, root) in &program.body_tree.owner(owner).roots {
        let whole = match slot {
            Slot::GenericType(index) => match signature.generics.get(index as usize) {
                Some(generic) => match &generic.kind {
                    GenericKind::Value(ty) => Some((ty, Place::Other)),
                    _ => None,
                },
                None => None,
            },
            Slot::ConfigType(index) => nth(true, index).map(input),
            Slot::ParamType(index) => nth(false, index).map(input),
            Slot::Result => signature.result.as_ref().map(|ty| {
                let place = if value {
                    Place::ValueInput
                } else if signature.reference {
                    Place::RefResult
                } else {
                    Place::Other
                };
                (ty, place)
            }),
            Slot::Expect(_) | Slot::Body => {
                found.extend(program.types_in(owner, root).map(|(at, ty)| WrittenAt {
                    at,
                    ty,
                    place: Place::Other,
                }));
                None
            }
            _ => None,
        };
        if let Some((ty, place)) = whole {
            let at = program.operand_use(owner, root).at();
            found.push(WrittenAt { at, ty, place });
        }
    }
    found
}

/// The type parameters and packs an instance gives a `signal`.
struct SignalInputs<'g> {
    program: &'g Program,
    /// What the instance gives each generic parameter: the key a value
    /// parameter names a pack's member by.
    map: Vec<(Location, &'g Argument)>,
    /// Where each parameter bound to one is declared, and each pack that
    /// holds one.
    declared: Vec<Location>,
    /// Each pack that holds one, for a member read by its key (GEN-17).
    packs: Vec<(Location, &'g TypePackArgument)>,
}

impl<'g> SignalInputs<'g> {
    fn new(
        program: &'g Program,
        signature: &Signature,
        given: &'g [Argument],
        packs_given: &'g [TypePackArgument],
    ) -> Self {
        let map = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(given)
            .collect();
        let packs = packs_given
            .iter()
            .filter_map(|pack| Some((signature.generics.get(pack.parameter)?.at, pack)));
        Self::of(program, map, packs)
    }

    /// [`Self::new`] of what the instance gives each generic parameter and
    /// each type pack, by where it is declared.
    fn of(
        program: &'g Program,
        map: Vec<(Location, &'g Argument)>,
        packs: impl Iterator<Item = (Location, &'g TypePackArgument)>,
    ) -> Self {
        let packs: Vec<_> = packs
            .filter(|(_, pack)| pack.types.iter().any(is_signal))
            .collect();
        let declared = map
            .iter()
            .filter(|(_, argument)| matches!(argument, Argument::Type(ty) if is_signal(ty)))
            .map(|(at, _)| *at)
            .chain(packs.iter().map(|(at, _)| *at))
            .collect();
        Self {
            program,
            map,
            declared,
            packs,
        }
    }

    /// Whether `ty` puts a `signal` where none may stand. `input` is true
    /// where `ty` is the whole type of a temporal input (TYPE-12).
    fn misplaced(&self, ty: &Type, input: bool) -> bool {
        if self.declared.is_empty() {
            return false;
        }
        match ty {
            Type::Parameter { at, .. } => !input && self.declared.contains(at),
            Type::PackMember { pack, key, .. } => {
                !input
                    && self
                        .packs
                        .iter()
                        .find(|(at, _)| at == pack)
                        .is_some_and(|(_, pack)| {
                            // GEN-17: a key a value parameter gives is known
                            // here. One a loop binds is not: the body's
                            // reading judges each pass.
                            let key = self.program.specialize_constant(
                                None,
                                &crate::constant::Constants::unscoped(),
                                &key.value,
                                &self.map,
                            );
                            matches!(key, ConstantValue::Str(_) | ConstantValue::Int(_))
                                && pack.member(&key).is_some_and(is_signal)
                        })
            }
            // The `?` marks an input that may be left out (TYPE-14), and
            // an endpoint is of the input itself (TIME-9).
            Type::Nullable(inner) | Type::StripNull(inner) | Type::Endpoint(inner) => {
                self.misplaced(inner, input)
            }
            // FN-1, FN-17, GEN-10: fixed and reflected inputs alike
            // admit signals only in a temporal function type.
            Type::Function(function) => {
                let FunctionType {
                    value,
                    parameters,
                    named_pack,
                    result,
                    ..
                } = function.as_ref();
                parameters
                    .iter()
                    .any(|parameter| self.misplaced(parameter.ty(), !value))
                    || (*value
                        && named_pack
                            .as_ref()
                            .is_some_and(|pack| self.declared.contains(&pack.at)))
                    || result
                        .as_ref()
                        .is_some_and(|result| self.misplaced(result, false))
            }
            _ => super::sizes::parts(ty)
                .into_iter()
                .any(|part| self.misplaced(part, false)),
        }
    }
}

/// A struct application that gives another number of arguments than the
/// struct takes, by the fields it was reached through.
struct Miscount {
    /// The fields from the type written, outermost first.
    path: Vec<String>,
    /// Where the innermost of them is declared, or the struct whose parent
    /// it is.
    field: Location,
    /// The application, with the instance's arguments in place.
    application: Type,
    /// Where the struct it names is declared.
    declared: Location,
    problem: String,
}

impl Miscount {
    /// Reports this at `at`. `written` is the application the declaration
    /// writes there, and what it is in the instance.
    fn report(&self, at: Location, written: Option<(&Type, &Type)>, diagnostics: &mut Diagnostics) {
        let (application, problem) = (&self.application, &self.problem);
        let message = match (written, self.path.is_empty()) {
            (Some((written, projected)), true) => {
                format!("`{written}` is `{projected}` in this instance: {problem}")
            }
            (Some((written, projected)), false) => format!(
                "`{written}` is `{projected}` in this instance, and its field `{}` holds `{application}`: {problem}",
                self.path.join(".")
            ),
            (None, true) => format!("a parent is `{application}` in this instance: {problem}"),
            (None, false) => format!(
                "the field `{}` holds `{application}` in this instance: {problem}",
                self.path.join(".")
            ),
        };
        diagnostics.emit(
            error(
                Category::Type,
                codes::GENERIC_ARGUMENT_COUNT,
                at,
                message,
                "GEN-10",
            )
            .with_related(self.declared, "declared here"),
        );
    }
}

/// GEN-10c.4: an inferred application must meet the same bounds as a
/// written one, including spreads in its parents and fields.
pub(super) fn valid_struct_counts(program: &Program, ty: &Type) -> bool {
    application_fault(program, ty, (&[], 0), &mut Vec::new()).is_none()
}

type SeenApplication = ((usize, usize), Vec<Argument>, Option<Vec<usize>>);

/// The first miscounted struct application in `ty`, a type with the
/// instance's arguments in place, itself or in the fields of a struct it
/// applies. `path` is the fields followed to it, and `depth` how many
/// structs, a parent among them, which adds no field: structs that inherit
/// from one another with larger arguments each turn end there. `seen` holds
/// each application followed, once.
fn application_fault(
    program: &Program,
    ty: &Type,
    (path, depth): (&[(String, Location)], usize),
    seen: &mut Vec<SeenApplication>,
) -> Option<Miscount> {
    if let Type::Named {
        module,
        declaration,
        arguments,
        widths,
        kind: NamedKind::Struct,
        ..
    } = ty
    {
        let callee = (*module, *declaration);
        if let Some((declared, problem)) = miscounted(program, callee, arguments, widths.as_deref())
        {
            return Some(Miscount {
                path: path.iter().map(|(name, _)| name.clone()).collect(),
                field: path.last().map_or(declared, |(_, at)| *at),
                application: ty.clone(),
                declared,
                problem,
            });
        }
        if let Some(fault) = field_fault(
            program,
            callee,
            arguments,
            widths.as_deref(),
            (path, depth),
            seen,
        ) {
            return Some(fault);
        }
    }
    super::sizes::parts(ty)
        .into_iter()
        .find_map(|part| application_fault(program, part, (path, depth), seen))
}

/// [`application_fault`] of the parents and the fields of the struct
/// `callee`, applied to `arguments`. An application whose arguments are
/// not all known is followed in the instance that gives them, and one that
/// gives a pack what is no type has been refused where it is written
/// (ERR-9).
fn field_fault(
    program: &Program,
    callee: (usize, usize),
    arguments: &[Argument],
    widths: Option<&[usize]>,
    (path, depth): (&[(String, Location)], usize),
    seen: &mut Vec<SeenApplication>,
) -> Option<Miscount> {
    let Some(Detail::Struct(read)) = program.modules[callee.0].details.get(callee.1) else {
        return None;
    };
    let unknown = |argument: &Argument| match argument {
        Argument::Type(ty) => {
            too_large(ty)
                || ty.any_part(
                    &|part| {
                        matches!(
                            part,
                            Type::Unknown
                                | Type::Hole
                                | Type::Parameter { .. }
                                | Type::PackMember { .. }
                                | Type::Expansion { .. }
                        )
                    },
                    &|_| false,
                )
        }
        Argument::Constant(_) | Argument::NoResult => false,
    };
    if depth >= DEPTH
        || seen.len() >= APPLICATIONS
        || arguments.iter().any(unknown)
        || seen.iter().any(|(id, given, split)| {
            *id == callee && given == arguments && split.as_deref() == widths
        })
    {
        return None;
    }
    let given = applied_packs(read, arguments, widths);
    if read.generics.is_empty() || given.len() != packs_of(&read.generics).len() {
        return None;
    }
    seen.push((callee, arguments.to_vec(), widths.map(<[usize]>::to_vec)));
    let map = read.single_arguments_in(arguments, widths);
    let packs = PackTypes::new(&read.generics, &given);
    let mut follow = |ty: &Type, path: &[(String, Location)]| {
        // What names no parameter of the struct is told where it is written.
        let mut applications = Vec::new();
        dependent_applications(ty, &mut applications);
        applications.into_iter().find_map(|application| {
            let projected = packs.project(application, &map).ok()?;
            application_fault(program, &projected, (path, depth + 1), seen)
        })
    };
    let at = program.modules[callee.0].declarations[callee.1].at;
    for parent in &read.parents {
        if let Some(mut fault) = follow(parent, path) {
            if fault.path.len() == path.len() {
                fault.field = at;
            }
            return Some(fault);
        }
    }
    read.members.iter().find_map(|member| {
        let mut path = path.to_vec();
        path.push((member.name.clone(), member.at));
        follow(&member.ty, &path)
    })
}

/// Where each type pack of `signature` is declared.
fn type_packs(signature: &Signature) -> Vec<Location> {
    packs_of(&signature.generics)
}

/// Whether a struct application in `ty`, at any depth, has an expansion of
/// a type pack among its own arguments. `...Ts` is held as the pack's
/// parameter itself ([`Type::Expansion`]).
fn spreads_in(ty: &Type, packs: &[Location]) -> bool {
    ty.any_part(
        &|part| {
            matches!(part, Type::Named { arguments, kind: NamedKind::Struct, .. }
                if arguments.iter().any(|argument| spreads(argument, packs)))
        },
        &|_| false,
    )
}

/// The outermost struct applications in `ty` whose arguments name a generic
/// parameter as a type: what they are is known only in an instance.
fn dependent_applications<'t>(ty: &'t Type, found: &mut Vec<&'t Type>) {
    if let Type::Named {
        kind: NamedKind::Struct,
        ..
    } = ty
    {
        if ty.any_part(
            &|part| matches!(part, Type::Parameter { .. } | Type::PackMember { .. }),
            &|_| false,
        ) {
            found.push(ty);
        }
        return;
    }
    for part in super::sizes::parts(ty) {
        dependent_applications(part, found);
    }
}

/// Whether an argument stands for as many as a type pack holds (GEN-10).
fn spreads(argument: &Argument, packs: &[Location]) -> bool {
    match argument {
        Argument::Type(Type::Expansion { .. }) => true,
        Argument::Type(Type::Parameter { at, .. }) => packs.contains(at),
        _ => false,
    }
}

/// Where the struct `callee` is declared and what is wrong with how many
/// `arguments` an application gives it, if it is wrong (GEN-2, GEN-10).
/// An inferred `widths` split checks each slot directly; a flat application
/// checks the `StructType::taken` split via [`crate::read::flat_struct_arity`].
fn miscounted(
    program: &Program,
    (module, declaration): (usize, usize),
    arguments: &[Argument],
    widths: Option<&[usize]>,
) -> Option<(Location, String)> {
    // A sequence a caller has still to supply is counted in its instance.
    if arguments.iter().any(|argument| {
        matches!(
            argument,
            Argument::Type(Type::Expansion { .. } | Type::Unknown | Type::Hole)
        )
    }) {
        return None;
    }
    let Detail::Struct(read) = program.modules[module].details.get(declaration)? else {
        return None;
    };
    let declared = &program.modules[module].declarations[declaration];
    if let Some(widths) = widths
        && widths.len() == read.generics.len()
        && widths.iter().sum::<usize>() == arguments.len()
    {
        for (generic, &width) in read.generics.iter().zip(widths) {
            let (minimum, maximum) = match generic.kind {
                GenericKind::Pack { minimum, maximum } => (minimum, maximum),
                _ => (1, Some(1)),
            };
            let width = width as u64;
            if width < minimum || maximum.is_some_and(|most| width > most) {
                return Some((
                    declared.at,
                    format!(
                        "`{}` cannot take {width} arguments for `{}`",
                        declared.name, generic.name
                    ),
                ));
            }
        }
        return None;
    }
    let given = arguments.len() as u64;
    let Some((fewest, most)) =
        crate::read::flat_struct_arity(read.generics.iter().map(|generic| match generic.kind {
            GenericKind::Pack { minimum, maximum } => Some((minimum, maximum)),
            _ => None,
        }))
    else {
        return Some((
            declared.at,
            format!(
                "`{}` cannot be applied with a flat argument list: a pack after the first does \
                 not admit 1 argument",
                declared.name
            ),
        ));
    };
    if given >= fewest && most.is_none_or(|most| given <= most) {
        return None;
    }
    let count = |count: u64| match count {
        1 => "1 argument".to_string(),
        count => format!("{count} arguments"),
    };
    let takes = match most {
        Some(most) if most == fewest => count(fewest),
        Some(most) => format!("from {fewest} to {most} arguments"),
        None => format!("at least {}", count(fewest)),
    };
    let verb = if given == 1 { "is" } else { "are" };
    Some((
        declared.at,
        format!(
            "`{}` takes {takes}, and {given} {verb} given",
            declared.name
        ),
    ))
}

/// FN-1, FN-17, GEN-10, TYPE-12: only a temporal function type admits a
/// signal in its named input pack, whatever the receiver's phase.
/// Supply the pack directly so callback matching cannot reject the
/// argument before the instance check (#3193).
#[test]
fn a_signal_in_a_named_pack_requires_a_temporal_function_type() {
    let program = crate::tests::analyse_callback(
        "module m\n\
         fn value<...Ts>(f: const fn(...{Ts}) -> bool) -> bool => true\n\
         fn temporal<...Ts>(f: fn(...{Ts}) -> bool) -> bool => true\n\
         const fn receiver<...Ts>(f: const fn(...{Ts}) -> bool) -> bool => true\n\
         const fn accepts<...Ts>(f: fn(...{Ts}) -> bool) -> bool => true\n",
    );
    let reports = |declaration, last| {
        let pack = TypePackArgument::positional(0, vec![Type::Scalar(crate::Scalar::I64), last]);
        let mut diagnostics = Diagnostics::new();
        instance_types(
            &program,
            (0, declaration),
            (&[], &[pack]),
            |_| true,
            |_| None,
            &mut diagnostics,
        );
        diagnostics
    };
    for (value, temporal) in [(0, 1), (2, 3)] {
        assert!(reports(value, Type::Scalar(crate::Scalar::I64)).is_empty());
        assert!(reports(temporal, Type::Signal).is_empty());
        let rejected = reports(value, Type::Signal);
        assert_eq!(rejected.len(), 1);
        assert_eq!(
            rejected.as_slice()[0].code,
            hgl_diagnostics::Code::Catalogued(codes::SIGNAL_POSITION)
        );
    }
}

/// GEN-10c, GEN-10d: a retained `widths` split checks each pack against its
/// own cardinality bounds rather than the combined total alone.
#[test]
fn inferred_widths_are_checked_per_slot() {
    let program = crate::tests::analyse_callback(
        "module m\n\
         struct Split<...As{0:1}, ...Bs{2}> { left: tuple<...As>\n right: tuple<...Bs> }\n",
    );
    let args = [
        Argument::Type(Type::Scalar(crate::Scalar::I64)),
        Argument::Type(Type::Scalar(crate::Scalar::Str)),
        Argument::Type(Type::Scalar(crate::Scalar::Bool)),
    ];
    // Three arguments total: [1, 2] fits As{0:1} and Bs{2}; [2, 1] fails both.
    assert!(miscounted(&program, (0, 0), &args, Some(&[1, 2])).is_none());
    assert!(miscounted(&program, (0, 0), &args, Some(&[2, 1])).is_some());
    // Without a retained split, the flat split gives Bs 1 argument, failing Bs{2}.
    assert!(miscounted(&program, (0, 0), &args, None).is_some());
}
