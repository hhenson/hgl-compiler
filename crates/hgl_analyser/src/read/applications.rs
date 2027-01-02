//! Resolves named types and reads generic arguments and constants.

use crate::constant::ConstantSubstitution;
use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location, ReportId};

use crate::body::terms::{
    CollectionMode, CoreName, Head, IterationKind, NameKey, Operand, Policy, Predicate, Primitive,
    Role as InputRole, Term,
};
use crate::body::walk;
use crate::body::{OwnerBody, OwnerId, OwnerRole, Slot, TokenSite, Use, WrittenForm};
use crate::constant::{Fault, NoDefault, Refused, Scope, Typed};
use crate::declared::{substitute_with_packs, substitute_within, unforwarded, weight};
use crate::program::{Binding, Declaration, DeclarationKind, LocalKind, Program};
use crate::substitution::infer;
use crate::types::{
    Argument, Constant, ConstantValue, GenericKind, GenericParameter, NamedKind, Type, WrittenType,
};
use crate::written_use::OperandUses;
use crate::{codes, error, local_error};

use super::declarations::{DescriptorUse, Form, Kind, generic_forms};
use super::lengths::{Range as Beside, Stretch, Tries, Undecided, some_lengths_fit};
use super::scan::{GenericList, generic_list};
use super::{Holds, Id, Position, Reader, default_of, type_position, written_type};

/// TYPE-3, GEN-7a: full signatures decide struct inheritance. A caller's
/// requirements can settle a set element at any depth, but a known
/// difference must still reject before substitution.
fn needs_signature(read: &Typed, expected: Option<&Type>) -> bool {
    let (Some(actual), Some(expected)) = (read.ty(), expected) else {
        return false;
    };
    match &read.value {
        ConstantValue::Named { .. } | ConstantValue::Struct(..) => awaits_parents(actual, expected),
        ConstantValue::Parameter { .. } => {
            awaits_parents(actual, expected) || unresolved_set(actual, expected)
        }
        _ => false,
    }
}

/// TYPE-3, GEN-8: whether one whole struct is given where another is
/// expected, which only the parents in the full signatures can judge. A
/// struct inside a list or another collection is invariant, and is none.
fn awaits_parents(actual: &Type, expected: &Type) -> bool {
    // TYPE-14: reject a nullable in a required slot while its declared
    // type is still at hand.
    (!matches!(actual, Type::Nullable(_)) || matches!(expected, Type::Nullable(_)))
        && crate::constant::struct_place(actual)
        && crate::constant::struct_place(expected)
}

/// GEN-7a: `unforwarded` has already ruled out incompatible shapes.
/// Follow the wrappers admitted by `fit` to the invariant comparison.
fn unresolved_set(actual: &Type, expected: &Type) -> bool {
    match (actual, expected) {
        (Type::Nullable(a), Type::Nullable(b))
        | (Type::List { element: a, .. }, Type::List { element: b, .. }) => unresolved_set(a, b),
        (_, Type::Nullable(inner)) => unresolved_set(actual, inner),
        (Type::Tuple(a), Type::Tuple(b)) => a.iter().zip(b).any(|(a, b)| unresolved_set(a, b)),
        (Type::Set(_), Type::Set(_)) => crate::declared::same_type(actual, expected).is_none(),
        _ => false,
    }
}

/// A bare struct's value at `at`, once a requirement or default binds it.
fn bare_value(
    own: &[Location],
    arguments: &[Option<Argument>],
    at: Location,
) -> Option<ConstantValue> {
    let index = own.iter().position(|&place| place == at)?;
    let Argument::Constant(value) = arguments[index].as_ref()? else {
        return None;
    };
    Some(value.value.clone())
}

/// GEN-2d.2: what the `requires` of a struct named bare binds, before its
/// defaults and again after them.
struct BareEqualities {
    /// The parameters of the struct, each a value.
    generics: Vec<GenericParameter>,
    /// GEN-3c: each side of an equality that is one of them.
    values: Vec<ValueEquality>,
    /// GEN-10b: each positive `any` over the fields of a struct.
    fields: Vec<FieldEquality>,
}

/// GEN-3c, GEN-2d.2: an equality in the `requires` of a struct named bare, one
/// side of which is a parameter of the struct.
struct ValueEquality {
    /// The position of that parameter.
    slot: usize,
    /// The other side, and how it is written.
    offer: Constant,
    /// Where the other side stands in the struct's declaration.
    used: Use,
    /// The positions of the parameters that the other side names.
    names: Vec<usize>,
}

/// The value of a default or an equality of a struct named bare that waits
/// until the declarations are read, `used` of `owner` (TYPE-18, OPS-12): a
/// `type(e)`, or a comparison that the program declares a candidate for.
/// `applied_at` is the struct's name where the failure of a default is that
/// application's (GEN-2d, item 7).
fn waiting_value(
    program: &Program,
    (owner, used): (OwnerId, Use),
    applied_at: Option<Location>,
) -> ConstantValue {
    program.keep_query_source(owner, used);
    let body = program.body_tree.owner(owner);
    let file = program.body_tree.files[body.key.file as usize].file;
    let span = body.origin(walk::own(body, used).at).span;
    ConstantValue::DeferredDefaultQuery {
        at: Location::new(file, span),
        applied_at,
    }
}

/// Whether one of the arguments at `positions` still waits for the
/// declarations ([`waiting_value`]), so that what names it waits too.
fn names_waiting(positions: &[usize], arguments: &[Option<Argument>]) -> bool {
    positions.iter().any(|&index| {
        matches!(&arguments[index], Some(Argument::Constant(constant))
            if crate::constant::has_deferred_type_query(&constant.value))
    })
}

impl BareEqualities {
    /// Fills each empty slot of `found` that an equality decides.
    fn bind(&self, (program, owner): (&Program, OwnerId), found: &mut [Option<Argument>]) {
        if self.values.is_empty() && self.fields.is_empty() {
            return;
        }
        let own: Vec<Location> = self.generics.iter().map(|generic| generic.at).collect();
        crate::constant_terms::take_defaults(
            found,
            |index, found| {
                let given = |at| bare_value(&own, found, at);
                let value = self.values.iter().find_map(|equality| {
                    let ValueEquality {
                        slot,
                        offer,
                        used,
                        names,
                    } = equality;
                    if *slot != index {
                        return None;
                    }
                    // GEN-2d.2, OPS-12: one that waits for the declarations
                    // is worked out with the defaults that do.
                    if crate::constant::has_deferred_type_query(&offer.value)
                        || names_waiting(names, found)
                    {
                        return (names.iter().all(|&index| found[index].is_some())).then(|| {
                            Argument::Constant(Constant {
                                text: offer.text.clone(),
                                value: waiting_value(program, (owner, *used), None),
                            })
                        });
                    }
                    let value = offer.value.substituted(&given);
                    (crate::constant::worked_out(&value)
                        && !crate::constant::contains_unknown(&value)
                        && !value.names_one_of(&own))
                    .then(|| {
                        Argument::Constant(Constant {
                            text: offer.text.clone(),
                            value,
                        })
                    })
                });
                value.or_else(|| {
                    let offers = self.fields.iter();
                    offers
                        .filter_map(|any| any.offer(&self.generics, found))
                        .find_map(|(slot, size)| (slot == index).then_some(size))
                })
            },
            |_| {},
        );
    }
}

/// GEN-10b, GEN-2d.2: a positive `any T in field_types(Row) { T == list<i64, N> }`
/// in the `requires` of a struct named bare.
struct FieldEquality {
    /// The type equated with a field: `list<i64, N>`.
    pattern: Type,
    /// The types of the fields, in order. `None` for one that this pass does
    /// not read and that may fit.
    fields: Vec<Option<Type>>,
    /// Whether the `any` is the whole `requires`: the first field that fits
    /// decides it then. Beside another conjunct all that fit have to agree
    /// (GEN-3c, condition 3).
    first: bool,
}

impl FieldEquality {
    /// The list size it binds, with the position of its parameter, given what
    /// is `found`. GEN-3c.1, GEN-10b.3: it binds one parameter, where every
    /// other that the type names is resolved.
    fn offer(
        &self,
        generics: &[GenericParameter],
        found: &[Option<Argument>],
    ) -> Option<(usize, Argument)> {
        let known: Vec<_> = generics
            .iter()
            .zip(found)
            .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
            .collect();
        let pattern = substitute_within(&self.pattern, &known);
        let mut unresolved = generics.iter().enumerate().filter(|(index, generic)| {
            found[*index].is_none() && crate::declared::mentions(&pattern, &[generic.at])
        });
        let (Some((slot, generic)), None) = (unresolved.next(), unresolved.next()) else {
            return None;
        };
        let mut bound: Option<Argument> = None;
        for field in &self.fields {
            let field = field.as_ref()?;
            let mut trial = vec![None; generics.len()];
            infer(&pattern, field, generics, &mut trial);
            let size = trial[slot].take();
            let map: Vec<_> = size.iter().map(|size| (generic.at, size)).collect();
            // A parameter named twice, `list<list<i64, N>, N>`, took its
            // first size, and is held to the other here.
            match crate::declared::same_type(&substitute_within(&pattern, &map), field) {
                Some(true) => {}
                Some(false) => continue,
                None => return None,
            }
            let size = size?;
            let Argument::Constant(Constant {
                value: ConstantValue::Int(_),
                ..
            }) = &size
            else {
                return None;
            };
            if bound.as_ref().is_some_and(|bound| *bound != size) {
                return None;
            }
            bound = Some(size);
            if self.first {
                break;
            }
        }
        Some((slot, bound?))
    }
}

/// `1 argument`, `2 arguments`.
fn arguments(count: u64) -> String {
    match count {
        1 => "1 argument".to_string(),
        count => format!("{count} arguments"),
    }
}

/// The parameters that written arguments are given to, and how the
/// arguments divide among them (GEN-10).
#[derive(Clone)]
struct Slots {
    /// The name and kind of each.
    parameters: Vec<(String, Kind)>,
    /// The place of the pack among them, when there is one.
    pack: Option<usize>,
    /// How many parameters after the pack take the last arguments. A
    /// struct's application writes every argument, so all of them do
    /// (GEN-10c). In a call's list a pack takes every argument from its
    /// place on.
    after: usize,
    /// How many arguments the pack takes: the fewest and the most.
    holds: Beside,
}

/// A written argument: its own kind, unknown where nothing tells it, the
/// pack it spreads, and how many arguments it stands for.
type Written = (Kind, Option<Location>, Beside);

/// GEN-10d, GEN-14: an application whose arguments are judged together
/// ([`Reader::judge_list`]). Where one names a parameter of the declaration
/// whose kind settles only once the whole signature is read (GEN-13), the
/// application is judged again then ([`Reader::judge_open_lists`]).
pub(super) struct OpenList {
    /// The parameters of the struct applied.
    given: Slots,
    /// The struct, and its name.
    target: Option<Id>,
    target_name: String,
    /// The arguments, and the parameter that each one with no kind yet names.
    listed: Vec<Written>,
    plain: Vec<(usize, Location)>,
    /// The first expansion whose length is a range.
    argument: Use,
}

/// A written argument before it is read.
struct Entry {
    /// The argument.
    argument: Use,
    /// The type pack it spreads, when it spreads one.
    source: Option<Location>,
    /// How many arguments it stands for.
    length: Beside,
    /// How many arguments there are behind it in the list.
    behind: Beside,
}

/// The sum of two numbers of arguments, each a range: an expansion of an
/// exact length advances what is before the next argument by that many, and
/// one whose length is a range widens it (GEN-10).
fn add((fewest, most): Beside, (least, greatest): Beside) -> Beside {
    (
        fewest.saturating_add(least),
        most.zip(greatest)
            .and_then(|(most, count)| most.checked_add(count)),
    )
}

/// GEN-2a, GEN-10c, GEN-10d: how many arguments a flat written struct
/// application takes under the `StructType::taken` split. Every non-pack
/// parameter takes 1, the first pack takes its declared `(minimum, maximum)`
/// range, and every later pack takes 1 (returning `None` where a later pack's
/// bounds exclude 1).
pub(crate) fn flat_struct_arity(
    parameters: impl IntoIterator<Item = Option<(u64, Option<u64>)>>,
) -> Option<Beside> {
    let mut seen_pack = false;
    parameters
        .into_iter()
        .try_fold((0, Some(0)), |total, pack| {
            let takes = match pack {
                None => (1, Some(1)),
                Some((minimum, maximum)) if !seen_pack => {
                    seen_pack = true;
                    (minimum, maximum)
                }
                Some((minimum, maximum)) => {
                    if minimum > 1 || maximum.is_some_and(|most| most < 1) {
                        return None;
                    }
                    (1, Some(1))
                }
            };
            Some(add(total, takes))
        })
}

/// The types an application gives its pack: where the pack is declared, and
/// the types, or `None` where they are not known.
type HeldPack = (Location, Option<Vec<Type>>);

/// The generic parameters that the arguments of one `<...>` are given to.
struct TargetParameters {
    /// The name of the generic type, empty where they are given to none.
    target_name: String,
    /// The name of the declaration whose value parameters they are read for.
    values_name: String,
    /// The name and kind of each written parameter.
    given: Slots,
    /// Where each written parameter is among all of them, for `types` and
    /// `places`, which hold every parameter.
    slots: Vec<usize>,
    /// The type of each value parameter, where it is known.
    types: Vec<Option<Type>>,
    /// Where each parameter is declared.
    places: Vec<Location>,
}

impl TargetParameters {
    /// Where the parameters with nothing in `bound` are declared, but for a
    /// pack.
    fn left_open(&self, bound: &[Option<Argument>]) -> Vec<Location> {
        (self.slots.iter().zip(&self.given.parameters))
            .filter(|(slot, (_, kind))| {
                *kind != Kind::Pack && bound.get(**slot).is_some_and(Option::is_none)
            })
            .filter_map(|(slot, _)| self.places.get(*slot).copied())
            .collect()
    }

    /// True where the type `ty` of the value parameter at `slot` mentions
    /// another parameter that has no argument yet: one after it, one whose
    /// argument is in `deferred`, or one with nothing in `bound`. So
    /// `<const V: T, T>` and `<const Factors: list<T>, T>` check against the
    /// final type (GEN-8, GEN-13).
    fn awaits(
        &self,
        ty: &Type,
        slot: Option<usize>,
        bound: &[Option<Argument>],
        deferred: &[DeferredConstant],
    ) -> bool {
        self.places.iter().enumerate().any(|(index, &place)| {
            let pending = slot.is_none_or(|slot| index > slot)
                || deferred
                    .iter()
                    .any(|item| item.parameter_index == Some(index))
                || (bound.get(index).is_some_and(Option::is_none)
                    && slot.is_none_or(|slot| index != slot));
            pending && type_mentions_location(ty, place)
        })
    }
}

/// The packs that a list of arguments spreads (GEN-10d).
struct Spread {
    /// How many types each pack may hold.
    lengths: Vec<Beside>,
    /// For each argument the place in `lengths` of the pack it spreads, or
    /// `None` where it is one argument.
    sources: Vec<Option<usize>>,
}

impl Spread {
    /// Reads each argument's pack, and how many arguments it stands for.
    fn of(list: impl Iterator<Item = (Option<Location>, Beside)>) -> Spread {
        let mut packs = Vec::new();
        let mut lengths = Vec::new();
        let sources = list
            .map(|(source, length)| {
                let source = source?;
                let known = packs.iter().position(|pack| *pack == source);
                Some(known.unwrap_or_else(|| {
                    packs.push(source);
                    lengths.push(length);
                    packs.len() - 1
                }))
            })
            .collect();
        Spread { lengths, sources }
    }

    /// The arguments in `places`, which must be `takes` in number.
    fn stretch(&self, places: std::ops::Range<usize>, takes: Beside) -> Stretch {
        let mut stretch = Stretch {
            single: 0,
            times: vec![0; self.lengths.len()],
            takes,
        };
        for source in &self.sources[places] {
            match source {
                Some(pack) => stretch.times[*pack] += 1,
                None => stretch.single += 1,
            }
        }
        stretch
    }
}

impl Slots {
    /// The place of each parameter an argument may be given to, with
    /// `before` and `behind` it in the list. Empty where one of them is
    /// past the parameters.
    fn places(&self, before: Beside, behind: Beside) -> Vec<usize> {
        let index = |count: u64| usize::try_from(count).unwrap_or(usize::MAX);
        let (first, last) = (index(before.0), before.1.map_or(usize::MAX, index));
        let count = self.parameters.len();
        let Some(pack) = self.pack else {
            return if last < count {
                (first..=last).collect()
            } else {
                Vec::new()
            };
        };
        let mut found: Vec<usize> = (first..pack).take_while(|at| *at <= last).collect();
        if last >= pack {
            let most = behind.1.map_or(usize::MAX, index);
            if most >= self.after {
                found.push(pack);
            }
            // The parameter next to the pack has the most behind it.
            found.extend(
                (index(behind.0)..self.after)
                    .rev()
                    .filter(|behind| *behind <= most)
                    .map(|behind| count - 1 - behind),
            );
        }
        found
    }

    /// True where the pack may take a type of an argument that stands for
    /// at most `at_most`, with `before` and `behind` it in the list. An
    /// expansion of several may begin before the pack, or end after it.
    fn pack_reached(&self, before: Beside, behind: Beside, at_most: Option<u64>) -> bool {
        let more = at_most.map(|most| most.saturating_sub(1));
        let start = (
            before.0,
            before
                .1
                .zip(more)
                .and_then(|(at, more)| at.checked_add(more)),
        );
        self.pack
            .is_some_and(|pack| self.places(start, add(behind, (0, more))).contains(&pack))
    }

    /// True where some number of types for each pack that `list` spreads
    /// gives every parameter an argument, one of its kind where `kinds`,
    /// and the pack a number it takes. A pack spread twice has one length
    /// (GEN-10d, condition 4). For arguments with parameters after the pack.
    fn placed(&self, list: &[Written], kinds: bool, tries: &mut Tries) -> Result<bool, Undecided> {
        if self.holds.1.is_some_and(|most| most < self.holds.0) {
            return Ok(false);
        }
        let spread = Spread::of(list.iter().map(|&(_, source, length)| (source, length)));
        let whole = spread.stretch(0..list.len(), self.takes(0..self.parameters.len()));
        if !kinds {
            return some_lengths_fit(&spread.lengths, &[whole], tries);
        }
        self.matched(list, &spread, (0, 0), &mut vec![whole], tries)
    }

    /// How many arguments the parameters in `places` take: one each, and
    /// the pack among them what it holds.
    fn takes(&self, places: std::ops::Range<usize>) -> Beside {
        let count = places.len() as u64;
        if !self.pack.is_some_and(|pack| places.contains(&pack)) {
            return (count, Some(count));
        }
        let fixed = count - 1;
        add((fixed, Some(fixed)), self.holds)
    }

    /// True where the values of `list` from the first of `next` on can be
    /// given, in their order, to the value parameters from the second on,
    /// for lengths that also fit `stretches`.
    ///
    /// Every value goes to a value parameter and every value parameter has
    /// one, so the two match one to one, and the arguments before a value
    /// and those behind it are as many as the parameters there take. The
    /// two sides and the whole say the same twice, but each is narrowed by
    /// itself: only the side of the pack shows that what is spread there
    /// twice cannot be an odd number.
    /// An argument or a parameter whose kind nothing tells may be either.
    /// A match that fails counts in `tries`, and past their limit there is no
    /// answer.
    fn matched(
        &self,
        list: &[Written],
        spread: &Spread,
        (argument, parameter): (usize, usize),
        stretches: &mut Vec<Stretch>,
        tries: &mut Tries,
    ) -> Result<bool, Undecided> {
        // What the matches so far leave no lengths for needs no more tried.
        if !some_lengths_fit(&spread.lengths, stretches, tries)? {
            return Ok(false);
        }
        let may_be_value = |kind| matches!(kind, Kind::Value | Kind::Unknown);
        // Up to the first that must be matched, each may be the next one.
        let until = |kinds: &mut dyn Iterator<Item = Kind>, from: usize| {
            let must = kinds.skip(from).position(|kind| kind == Kind::Value);
            must.map(|at| from + at)
        };
        let last_argument = until(&mut list.iter().map(|(kind, ..)| *kind), argument);
        let last_parameter = until(
            &mut self.parameters.iter().map(|(_, kind)| *kind),
            parameter,
        );
        if last_argument.is_none() && last_parameter.is_none() {
            return Ok(true);
        }
        let arguments = argument..last_argument.map_or(list.len(), |last| last + 1);
        let parameters = parameter..last_parameter.map_or(self.parameters.len(), |last| last + 1);
        for at in arguments {
            if !may_be_value(list[at].0) {
                continue;
            }
            for to in parameters.clone() {
                let kind = self.parameters[to].1;
                // Two of no known kind match anything as they are.
                if !may_be_value(kind) || (kind, list[at].0) == (Kind::Unknown, Kind::Unknown) {
                    continue;
                }
                let behind = self.takes(to + 1..self.parameters.len());
                let known = stretches.len();
                stretches.push(spread.stretch(0..at, self.takes(0..to)));
                stretches.push(spread.stretch(at + 1..list.len(), behind));
                let fits = self.matched(list, spread, (at + 1, to + 1), stretches, tries)?;
                stretches.truncate(known);
                if fits {
                    return Ok(true);
                }
                tries.fail()?;
            }
        }
        Ok(false)
    }

    /// The first of `places`, where each is of a kind `is` admits.
    fn all(&self, places: &[usize], is: impl Fn(Kind) -> bool) -> Option<&(String, Kind)> {
        let all = places.iter().all(|&at| is(self.parameters[at].1));
        places
            .first()
            .filter(|_| all)
            .map(|&at| &self.parameters[at])
    }

    /// The value parameter that an expansion gives one of its types to,
    /// where that is certain (GEN-14): a type after its first, up to
    /// `ahead` of them from its start and up to `back` from its end. The
    /// expansion has at least `count` types, `before` arguments before it
    /// and `behind` after it.
    fn covered(
        &self,
        (before, behind): (Beside, Beside),
        count: u64,
        (ahead, back): (u64, u64),
    ) -> Option<&(String, Kind)> {
        let value = |at: usize| Some(&self.parameters[at]).filter(|(_, kind)| *kind == Kind::Value);
        let until = self.pack.unwrap_or(self.parameters.len()) as u64;
        let fixed = (before.1 == Some(before.0))
            .then(|| before.0.saturating_add(1)..before.0.saturating_add(1).saturating_add(ahead));
        let last = (behind.1 == Some(behind.0)).then_some(0..back.min(self.after as u64));
        fixed
            .into_iter()
            .flat_map(|places| places.start..places.end.min(until))
            .find_map(|at| value(at as usize))
            .or_else(|| {
                last.into_iter().flatten().find_map(|from_end| {
                    let after = behind.0.saturating_add(from_end);
                    let reaches = before.0.saturating_add(count - 1 - from_end) >= until;
                    (reaches && after < self.after as u64)
                        .then(|| value(self.parameters.len() - 1 - after as usize))
                        .flatten()
                })
            })
    }
}

/// True when `ty` mentions `target` as either a type parameter or a
/// value parameter inside a size or generic argument (GEN-8, GEN-13).
fn type_mentions_location(ty: &Type, target: Location) -> bool {
    ty.any_part(
        &|part| {
            matches!(part, Type::Parameter { at, .. } | Type::Expansion { pack: at, .. } if *at == target)
        },
        &|constant| constant.value.names_one_of(&[target]),
    )
}

/// Substitutes every already-resolved generic argument in `bound` into a
/// value parameter's declared type `ty` (GEN-8, GEN-13). Holes (`_`) and
/// unresolved arguments stay unmapped so open parameters remain open.
/// `pack` is where an application's type pack is declared and the types
/// it holds, which its tuple expands (GEN-10d); a type that names a pack
/// whose types are not known expects nothing.
fn substitute_expected(
    ty: &Type,
    places: &[Location],
    bound: &[Option<Argument>],
    pack: Option<&HeldPack>,
) -> Option<Type> {
    let pack = pack.filter(|(at, _)| type_mentions_location(ty, *at));
    let map: Vec<(Location, &Argument)> = places
        .iter()
        .zip(bound)
        .filter_map(|(&place, given)| {
            let argument = given.as_ref()?;
            match argument {
                Argument::Type(Type::Unknown | Type::Hole) | Argument::NoResult => None,
                Argument::Constant(constant)
                    if matches!(
                        constant.value,
                        ConstantValue::Unknown | ConstantValue::Unevaluated
                    ) =>
                {
                    None
                }
                _ => Some((place, argument)),
            }
        })
        .collect();
    let substituted = if let Some((at, types)) = pack {
        let types = types.as_ref()?;
        substitute_with_packs(
            ty,
            &map,
            &|_, _, _| None,
            &|named| (named == *at).then(|| types.clone()),
            types.iter().map(weight).fold(1, usize::saturating_add),
        )
    } else if map.is_empty() {
        ty.clone()
    } else {
        substitute_within(ty, &map)
    };
    (!matches!(substituted, Type::Parameter { .. })).then_some(substituted)
}

/// A value argument whose declared type mentions a later generic parameter
/// in the same `<...>` list, deferred until all arguments in that list have
/// been read (GEN-8, GEN-13).
struct DeferredConstant {
    /// Index in the returned `arguments` vector.
    argument_index: usize,
    /// Parameter index in `places`, when the slot is fixed.
    parameter_index: Option<usize>,
    /// The written constant argument.
    node: Use,
    /// The parameter's declared type before substitution.
    raw_type: Type,
    /// Human-readable place description for diagnostics.
    place: Option<String>,
    /// Present when the argument was a lone name resolved via `value_name`.
    value_name: Option<String>,
}

/// How a lone `NamedType` in a value slot resolves as a constant.
enum ValueNameKind {
    /// A contextual `Type` lookup error already recorded on the module.
    ContextualReport,
    /// A lone name bound to a compile-time value, carrying its written text.
    Constant(String),
}

impl Reader<'_> {
    // ---- Named types ----

    /// True when the name `node` writes is qualified, `pc::Curve`.
    fn qualified(&self, node: Use) -> bool {
        walk::written_path(self.body(), walk::own(self.body(), node))
            .is_some_and(|path| path.iter().any(TokenSite::is_qualifier))
    }

    /// True when the node `node` is a named type given generic
    /// arguments, `Box<i64>`: a specialization.
    fn specialized(&self, node: Use) -> bool {
        matches!(
            self.body().term(walk::own(self.body(), node).term),
            Term::Apply {
                head: Head::Primitive(Primitive::Specialize),
                ..
            }
        )
    }

    /// `Quote`, `pc::Curve`, `Box<i64>`, or a generic parameter.
    pub(super) fn named(&mut self, node: Use, position: Position) -> Type {
        let body = self.body();
        let node = walk::own(body, node);
        // TYPE-18: `Type` is the language's type of a type, not a
        // declaration supplied by the program or by core.
        if !self.qualified(node) && self.name_of(node).is_some_and(|name| &*name.text == "Type") {
            if let Some(list) = generic_list(body, node) {
                // TYPE-18 gives Type no parameters. Still read supplied
                // arguments so their own errors are not hidden (GEN-2).
                self.arguments(
                    &list,
                    Position::ARGUMENT,
                    None,
                    None,
                    false,
                    &mut Tries::default(),
                );
                self.diagnostics.emit(error(
                    Category::Type,
                    codes::GENERIC_ARGUMENT_COUNT,
                    self.location(node),
                    "`Type` is not a generic type and takes no generic arguments".to_string(),
                    "GEN-2",
                ));
            }
            return Type::TypeValue;
        }
        let list = generic_list(body, node);
        let name = self.name_of(node);
        if let Some(reports) = self.program.default_type_reports_of(self.owner, node) {
            self.diagnostics.extend(reports.iter().cloned());
        }
        let binding = self.binding(node);
        // The type the name is bound to, when it is one. A type is one
        // declaration; only a pair of functions is two (FN-4).
        let target: Option<Id> = match binding {
            Some(Binding::Declarations {
                module,
                declarations,
            }) => {
                let declared = &self.program.modules[*module].declarations;
                declarations
                    .iter()
                    .copied()
                    .find(|&index| {
                        matches!(
                            declared[index].kind,
                            DeclarationKind::Struct
                                | DeclarationKind::Enum
                                | DeclarationKind::NativeType
                        )
                    })
                    .map(|index| (*module, index))
            }
            _ => None,
        };
        // The arguments are read whatever the name is, so that what is
        // wrong inside them is reported.
        // TYPE-12: a struct's generic argument counts where its fields
        // use it. In particular, a use only inside delta is ordinary.
        let struct_target = target.is_some_and(|(module, declaration)| {
            self.program.modules[module].declarations[declaration].kind == DeclarationKind::Struct
        });
        let mut tries = Tries::default();
        let arguments = list.as_ref().map_or(Vec::new(), |list| {
            self.arguments(
                list,
                Position {
                    value: position.value,
                    struct_argument: position.struct_argument || struct_target,
                    ..Position::ARGUMENT
                },
                target,
                None,
                false,
                &mut tries,
            )
        });
        // No binding: the name is left for the prelude, or the resolver
        // has reported it.
        let (Some(name), Some(binding)) = (name, binding) else {
            return Type::Unknown;
        };
        match binding {
            Binding::Local {
                at,
                kind: LocalKind::GenericParameter,
            } => {
                // `...{Fields<i64>}` names no type pack, and has been
                // reported as that (FN-8).
                let in_named_pack = self.holds(node) == Holds::Pack;
                self.generic(name, *at, list.is_some() && !in_named_pack, position)
            }
            Binding::Local { at, kind } => {
                // A parameter among a constraint's operands: the report
                // says what a constraint may name.
                let in_constraint = *kind == LocalKind::Parameter
                    && matches!(self.holds(node), Holds::Relation | Holds::Set);
                self.not_a_type(name, kind.describe(), *at, in_constraint);
                Type::Unknown
            }
            Binding::Declarations {
                module,
                declarations,
            } => {
                let declared = &self.program.modules[*module].declarations;
                let Some((_, index)) = target else {
                    let first = &declared[declarations[0]];
                    let what = match first.kind {
                        DeclarationKind::Operator => "an operator".to_string(),
                        kind => format!("a {}", kind.describe()),
                    };
                    self.not_a_type(name, &what, first.at, false);
                    return Type::Unknown;
                };
                let declaration = &declared[index];
                // GEN-2a, GEN-2d: a bare type needs a default for every
                // slot, even those its requirements will bind.
                let defaults = (list.is_none() && !position.bare)
                    .then(|| self.defaults_of((*module, index), name))
                    .flatten();
                let arguments = match defaults {
                    Some(defaults) => defaults,
                    None => {
                        let of = (*module, index);
                        // A count the kinds were judged by has its answer.
                        if !tries.past() && tries.counted != Some(true) {
                            // A sink of its own says whether the count is
                            // refused: the reader's does not grow by a report
                            // that it has already (ERR-9).
                            let mut reports = Diagnostics::new();
                            self.argument_count(
                                name,
                                of,
                                list.as_ref(),
                                position,
                                &mut tries,
                                &mut reports,
                            );
                            let accepted = reports.is_empty();
                            self.diagnostics.absorb(reports);
                            // GEN-2a, ERR-9: a rejected application supplies
                            // no type for inference or conformance checks.
                            if !accepted {
                                return Type::Unknown;
                            }
                        }
                        // Past the limit neither check has an answer, and
                        // the limit is the one report (GEN-10, ERR-9).
                        if tries.past() {
                            self.take_back_reports(&tries.misplaced);
                            self.length_limit(self.at(name.span), declaration);
                            return Type::Unknown;
                        }
                        arguments
                    }
                };
                let mut arguments = arguments;
                // TYPE-25.8: a struct's parameter matters to key identity
                // only if the struct uses it in a collection key.
                self.program
                    .normalize_key_arguments(*module, index, &mut arguments, None);
                let ty = Type::Named {
                    widths: None,
                    name: declaration.name.clone(),
                    module: *module,
                    declaration: index,
                    arguments,
                    kind: match declaration.kind {
                        DeclarationKind::Enum => NamedKind::Enum,
                        DeclarationKind::NativeType => NamedKind::Native,
                        _ => NamedKind::Struct,
                    },
                };
                if let Type::Named {
                    kind: NamedKind::Struct,
                    arguments,
                    ..
                } = &ty
                    && !arguments.is_empty()
                {
                    self.struct_applications.push((
                        crate::body::TermKey::new(self.owner, node.term),
                        WrittenType {
                            at: self.location(node),
                            ty: ty.clone(),
                        },
                    ));
                }
                ty
            }
        }
    }

    /// Reports a name that stands where a type does and is none.
    /// `in_constraint` is true for a parameter among a constraint's
    /// operands, where one is not read (GEN-3).
    fn not_a_type(
        &mut self,
        name: &TokenSite,
        what: &str,
        declared: Location,
        in_constraint: bool,
    ) {
        let mut report = error(
            Category::Type,
            codes::TYPE_NOT_A_TYPE,
            self.at(name.span),
            format!("`{}` is {what}, not a type", name.text),
            "UNIT-10",
        )
        .with_related(declared, "declared here");
        if in_constraint {
            report = report.with_note(super::parameter_note(self.body(), declared));
        }
        self.diagnostics.emit(report);
    }

    /// A generic parameter named as a type (GEN-13): "A generic
    /// parameter denotes a type, type pack, or compile-time ordinary
    /// value."
    fn generic(
        &mut self,
        name: &TokenSite,
        declared: Location,
        applied: bool,
        position: Position,
    ) -> Type {
        let parameter = Type::Parameter {
            name: name.text.to_string(),
            at: declared,
        };
        if applied {
            self.diagnostics.emit(
                error(
                    Category::Type,
                    codes::GENERIC_ARGUMENT_COUNT,
                    self.at(name.span),
                    format!(
                        "`{}` is a generic parameter and takes no generic arguments",
                        name.text
                    ),
                    "GEN-13",
                )
                .with_related(declared, "declared here"),
            );
            // It stands where a type does, which is what it is taken
            // for: one report for one fault.
            self.note_type(declared, self.at(name.span));
            return parameter;
        }
        // One bound by `each T in ...` is not among the declaration's
        // own; it is a type.
        let kind = self
            .generics
            .iter()
            .find(|generic| generic.at == declared)
            .map(|generic| Kind::of(&generic.kind));
        match kind {
            // GEN-2: "A type pack is a sequence, not a singular source
            // type." In an expansion's pattern its pack is one (GEN-30).
            Some(Kind::Pack) if !position.pack && !self.expanding.contains(&declared) => {
                self.diagnostics.emit(
                    error(
                        Category::Type,
                        codes::TYPE_NOT_A_TYPE,
                        self.at(name.span),
                        format!(
                            "`{}` is a type pack: a sequence of types, not one type",
                            name.text
                        ),
                        "GEN-2",
                    )
                    .with_related(declared, "declared here"),
                );
                Type::Unknown
            }
            Some(Kind::Value) if !position.constant => {
                self.diagnostics.emit(
                    error(
                        Category::Type,
                        codes::TYPE_NOT_A_TYPE,
                        self.at(name.span),
                        format!("`{}` is a generic value parameter, not a type", name.text),
                        "GEN-13",
                    )
                    .with_related(declared, "declared here"),
                );
                Type::Unknown
            }
            // GEN-13: a plain parameter named where a type stands is
            // used as a type. Where a value might stand as well, the
            // use says nothing yet.
            Some(Kind::Unknown) => {
                if !position.constant {
                    self.note_type(declared, self.at(name.span));
                } else if self.unsettled_target {
                    self.note_dependent(declared);
                } else {
                    self.note_open(declared);
                }
                parameter
            }
            _ => parameter,
        }
    }

    /// GEN-2: "A generic struct application supplies all arguments ...
    /// Partial applications and `_` struct arguments are not admitted."
    fn argument_count(
        &self,
        name: &TokenSite,
        target: Id,
        list: Option<&GenericList>,
        position: Position,
        tries: &mut Tries,
        diagnostics: &mut Diagnostics,
    ) {
        let declaration: &Declaration = &self.program.modules[target.0].declarations[target.1];
        // How many the type declares under the flat `StructType::taken` split
        // (GEN-10c, GEN-10d).
        let forms = self
            .body_of(target)
            .map(|(_, body)| generic_forms(body))
            .unwrap_or_default();
        let arity = flat_struct_arity(forms.iter().map(|(_, _, form)| match form {
            Form::Pack(minimum, maximum) => Some((*minimum, *maximum)),
            Form::Plain | Form::Value => None,
        }));
        let Some((fewest, most)) = arity else {
            if list.is_none() && position.bare {
                return;
            }
            diagnostics.emit(
                error(
                    Category::Type,
                    codes::GENERIC_ARGUMENT_COUNT,
                    self.at(name.span),
                    format!(
                        "`{}` cannot be applied with a flat argument list: a pack after the first \
                         does not admit 1 argument",
                        declaration.name
                    ),
                    "GEN-2",
                )
                .with_related(declaration.at, "declared here"),
            );
            return;
        };
        let takes = match most {
            Some(most) if most == fewest => arguments(fewest),
            Some(most) => format!("from {fewest} to {most} arguments"),
            None => format!("at least {}", arguments(fewest)),
        };

        // GEN-2a, GEN-10c.4: a bare struct type stands only where it has no
        // generic parameters, each parameter has a default (handled before
        // this check), or its only parameter is a pack that admits none.
        let bare_allowed =
            forms.is_empty() || matches!(forms.as_slice(), [(_, _, Form::Pack(0, _))]);
        let problem = match list {
            None if bare_allowed || position.bare => return,
            None => format!(
                "`{}` is a generic type and is given no arguments: it takes {takes}",
                declaration.name
            ),
            Some(_) if forms.is_empty() => format!(
                "`{}` is not a generic type and takes no generic arguments",
                declaration.name
            ),
            Some(list) => {
                // How many are given. An argument that names a type pack
                // passes on as many types as the pack holds (GEN-10),
                // which is a range until the pack is resolved.
                let mut given_fewest: u64 = 0;
                let mut given_most: Option<u64> = Some(0);
                let sources: Vec<(Option<Location>, Beside)> = list
                    .entries
                    .iter()
                    // ERR-9: recovery tokens occupy no GEN-8 slot.
                    .filter(|argument| self.form(**argument) != WrittenForm::Error)
                    .map(|&argument| match self.pack_source(argument) {
                        Some((pack, bounds)) => (Some(pack), bounds),
                        None => (None, (1, Some(1))),
                    })
                    .collect();
                for (_, (minimum, maximum)) in &sources {
                    given_fewest = given_fewest.saturating_add(*minimum);
                    // `zip` gives `None`, no limit, when either has
                    // none; a sum past the largest `u64` is no limit
                    // either.
                    given_most = given_most
                        .zip(*maximum)
                        .and_then(|(most, more)| most.checked_add(more));
                }
                // Rejected only when no length the packs may have fits.
                // Whether the length a pack is resolved to fits is for
                // the pass that resolves it.
                let too_many = most.is_some_and(|most| given_fewest > most);
                let too_few = given_most.is_some_and(|given_most| given_most < fewest);
                // GEN-10d, condition 4: expansions of one pack give as many
                // types each, so `...list<Ts>, ...Ts` gives twice its length,
                // and a count between the fewest and the most may be none.
                let spread = Spread::of(sources.iter().copied());
                let whole = spread.stretch(0..sources.len(), (fewest, most));
                let fits = if too_many || too_few {
                    None
                } else {
                    tries.counted.or_else(|| {
                        some_lengths_fit(&spread.lengths, std::slice::from_ref(&whole), tries).ok()
                    })
                };
                if fits == Some(false) {
                    let given = self.each_given(&whole, &sources);
                    let problem =
                        format!("`{}` takes {takes}, and {given} given", declaration.name);
                    diagnostics.emit(
                        error(
                            Category::Type,
                            codes::GENERIC_ARGUMENT_COUNT,
                            self.at(name.span),
                            problem,
                            "GEN-2",
                        )
                        .with_related(declaration.at, "declared here"),
                    );
                    return;
                }
                if !too_many && !too_few {
                    return;
                }
                let given = match given_most {
                    Some(1) if given_fewest == 1 => "1 is".to_string(),
                    Some(most) if most == given_fewest => format!("{most} are"),
                    Some(most) => format!("from {given_fewest} to {most} are"),
                    // The sum stopped at the largest `u64`.
                    None if given_fewest == u64::MAX => "more than can be counted are".to_string(),
                    None => format!("at least {given_fewest} are"),
                };
                format!("`{}` takes {takes}, and {given} given", declaration.name)
            }
        };
        diagnostics.emit(
            error(
                Category::Type,
                codes::GENERIC_ARGUMENT_COUNT,
                self.at(name.span),
                problem,
                "GEN-2",
            )
            .with_related(declaration.at, "declared here"),
        );
    }

    /// Takes back the reports at the positions `reports`, in their order.
    fn take_back_reports(&mut self, reports: &[usize]) {
        if let Some(&first) = reports.first() {
            self.diagnostics
                .take_from(first, |at, _| reports.contains(&at));
        }
    }

    /// Reports an application whose arguments the compiler stopped trying
    /// to fit to the parameters. It is a limit of this compiler, and says
    /// nothing of whether they fit (GEN-10).
    fn length_limit(&mut self, at: Location, declaration: &Declaration) {
        self.diagnostics.emit(
            local_error(
                Category::Type,
                codes::local::LENGTH_LIMIT,
                at,
                format!(
                    "the compiler stopped before it could tell whether these arguments fit \
                     `{}`: the type packs among them have too many possible lengths",
                    declaration.name
                ),
                "GEN-10",
            )
            .with_note("give the type packs exact cardinalities, such as `{2}`")
            .with_related(declaration.at, "declared here"),
        );
    }

    /// How many arguments a list gives for each type of the packs it
    /// spreads: `1 and 2 for each type of one pack are`, and with several
    /// packs each by its name.
    fn each_given(&self, whole: &Stretch, sources: &[(Option<Location>, Beside)]) -> String {
        let mut parts = Vec::new();
        if whole.single > 0 {
            parts.push(whole.single.to_string());
        }
        if let [times] = whole.times.as_slice() {
            parts.push(format!("{times} for each type of one pack"));
        } else {
            let mut named: Vec<Location> = Vec::new();
            for pack in sources.iter().filter_map(|(source, _)| *source) {
                if named.contains(&pack) {
                    continue;
                }
                let times = whole.times[named.len()];
                named.push(pack);
                let pack = self.generics.iter().find(|generic| generic.at == pack);
                let name = pack.map_or("", |pack| pack.name.as_str());
                parts.push(format!("{times} for each type of `{name}`"));
            }
        }
        let last = parts.pop().unwrap_or_default();
        if parts.is_empty() {
            format!("{last} are")
        } else {
            format!("{} and {last} are", parts.join(", "))
        }
    }

    /// The type pack of the declaration being read that a generic argument
    /// spreads, and how many types it passes on: the fewest and the most
    /// (GEN-10). `None` for any other argument, which is one.
    fn pack_source(&self, argument: Use) -> Option<(Location, (u64, Option<u64>))> {
        // GEN-30: a pattern stands for as many as its pack holds.
        let pattern = self
            .expansion_of(argument)
            .filter(|_| !(self.named_type(argument) && self.bare_named_type(argument)));
        let at = match pattern {
            Some(pack) => pack,
            None => {
                if !self.named_type(argument) || self.specialized(argument) {
                    return None;
                }
                let binding = self.binding(argument)?;
                let Binding::Local {
                    at,
                    kind: LocalKind::GenericParameter,
                } = binding
                else {
                    return None;
                };
                // GEN-30 (proposed), condition 1: in its own expansion's
                // pattern a pack's lone name is one of its types.
                if self.expanding.contains(at) && self.expansion_of(argument).is_none() {
                    return None;
                }
                *at
            }
        };
        self.generics
            .iter()
            .find(|generic| generic.at == at)
            .and_then(|generic| match generic.kind {
                // ERR-9: `{1:0}` has been reported, and is read as `{1}`.
                GenericKind::Pack { minimum, maximum } => {
                    Some((at, (minimum, maximum.map(|most| most.max(minimum)))))
                }
                _ => None,
            })
    }

    /// The generic parameters that the arguments of a `<...>` are given to:
    /// those of `target`, or else of `values_of` ([`Reader::arguments`]).
    fn target_parameters(&self, target: Option<Id>, values_of: Option<Id>) -> TargetParameters {
        // The name and kind of each written generic parameter of the target.
        // GEN-8: a callable's named pack (`...{Fields}`) takes no written
        // generic arguments, so it is omitted from the positional parameter list.
        let declared = target
            .or(values_of)
            .and_then(|of| self.body_of(of))
            .map(|(_, body)| body);
        let forms = declared.map(generic_forms).unwrap_or_default();
        let named_packs = declared
            .map(super::scan::named_pack_names)
            .unwrap_or_default();
        let slots = super::scan::written_slots(&forms, &named_packs);
        let kinds = target.or(values_of).and_then(|of| self.kinds.get(&of));
        let parameters: Vec<(String, Kind)> = slots
            .iter()
            .map(|&slot| {
                let kind = kinds.and_then(|kinds| kinds.get(slot)).copied();
                (
                    forms[slot].1.text.to_string(),
                    kind.unwrap_or(Kind::Unknown),
                )
            })
            .collect();
        let declaration =
            target.map(|(module, index)| &self.program.modules[module].declarations[index]);
        let target_name = declaration.map_or(String::new(), |target| target.name.clone());
        let is_struct = declaration.is_some_and(|target| target.kind == DeclarationKind::Struct);
        let pack = slots
            .iter()
            .position(|&slot| matches!(forms[slot].2, Form::Pack(..)));
        let after = pack
            .filter(|_| is_struct)
            .map_or(0, |pack| parameters.len() - pack - 1);
        // GEN-10c, GEN-10d: in a flat struct application (`StructType::taken`),
        // the first pack absorbs the remainder and every later pack takes 1.
        // ERR-9: `{1:0}` has been reported, and is read as `{1}`.
        let mut packs = slots.iter().filter_map(|&slot| match forms[slot].2 {
            Form::Pack(fewest, most) => Some((fewest, most.map(|most| most.max(fewest)))),
            _ => None,
        });
        let first = packs.next();
        let later_valid = packs.all(|(fewest, most)| fewest <= 1 && most.is_none_or(|m| m >= 1));
        let holds = match first {
            Some(_) if is_struct && !later_valid => (1, Some(0)),
            Some(bounds) => bounds,
            None => (0, None),
        };
        let given = Slots {
            parameters,
            pack,
            after,
            holds,
        };

        // The type of each value parameter of what the arguments are
        // given to, and where each of its parameters is declared, with
        // its name: a value parameter's type may be a type parameter's,
        // given by an argument before it.
        let (types, places, values_name) = match target.or(values_of) {
            Some(of) => (
                self.parameter_types(of),
                self.parameter_places(of),
                self.program.modules[of.0].declarations[of.1].name.clone(),
            ),
            None => (Vec::new(), Vec::new(), String::new()),
        };
        TargetParameters {
            target_name,
            values_name,
            given,
            slots,
            types,
            places,
        }
    }

    /// The arguments written in `list`, in order, with how many each stands
    /// for: one, or for the name of a type pack as many as the pack holds,
    /// which is at least a number and at most another, or no limit (GEN-10).
    fn entries(&self, list: &GenericList) -> Vec<Entry> {
        let mut entries: Vec<Entry> = list
            .entries
            .iter()
            // ERR-9: recovery tokens occupy no GEN-8 slot.
            .filter(|argument| self.form(**argument) != WrittenForm::Error)
            .map(|&argument| {
                let (source, length) = match self.pack_source(argument) {
                    Some((pack, bounds)) => (Some(pack), bounds),
                    None => (None, (1, Some(1))),
                };
                Entry {
                    argument,
                    source,
                    length,
                    behind: (0, Some(0)),
                }
            })
            .collect();
        let mut behind: Beside = (0, Some(0));
        for entry in entries.iter_mut().rev() {
            entry.behind = behind;
            behind = add(behind, entry.length);
        }
        entries
    }

    /// Whether the arguments of a `<...>` are a callable's: of a call, which
    /// has no target, or of an `instantiate` (GEN-8).
    fn has_signature(&self, target: Option<Id>) -> bool {
        target.is_none_or(|(module, index)| {
            !matches!(
                self.program.modules[module].declarations[index].kind,
                DeclarationKind::Struct | DeclarationKind::NativeType
            )
        })
    }

    /// The place of the parameter at `slot` for a report: `` `N` of `S` ``.
    fn parameter_place(
        &self,
        of: Id,
        parameters: &TargetParameters,
        slot: usize,
    ) -> Option<String> {
        let declared = parameters.places.get(slot)?;
        let (_, body) = self.body_of(of)?;
        generic_forms(body)
            .into_iter()
            .find(|(_, name, _)| name.span == declared.span)
            .map(|(_, name, _)| format!("`{}` of `{}`", name.text, parameters.values_name))
    }

    /// Reads a type argument. `unsettled` says that nothing has settled the
    /// kind of its parameter (GEN-13).
    ///
    /// Keep the parts that `argument` writes for the check of key types. An
    /// argument that is no key loses them before that check (TYPE-25.8).
    fn keyed_argument(&mut self, argument: Use, position: Position, unsettled: bool) -> Type {
        let before = std::mem::replace(&mut self.unsettled_target, unsettled);
        let ty = self.type_argument(argument, position);
        self.unsettled_target = before;
        if ty.any_part(&|part| matches!(part, Type::Keyed(..)), &|_| false)
            && ty != ty.without_key_parts()
        {
            self.key_type_inputs.push(crate::types::KeyTypeInput {
                generic: true,
                key: crate::body::TermKey::new(self.owner, argument.term),
                at: self.location(argument),
                ty: ty.clone(),
                dict: false,
            });
        }
        ty
    }

    /// The kind that one argument of `<...>` has of its own, as it was read
    /// (GEN-14). Each argument that an expansion passes on is a type.
    fn kind_read(&self, argument: Use, read: Option<&Argument>, expands: bool) -> Kind {
        match read {
            _ if expands => Kind::Type,
            Some(Argument::Constant(_)) => Kind::Value,
            Some(Argument::Type(ty)) if !ty.is_untold() && !self.named_type(argument) => Kind::Type,
            Some(Argument::Type(Type::Named { .. })) => Kind::Type,
            // GEN-14: so is a parameter that is settled as one.
            Some(Argument::Type(ty)) if self.is_type_parameter(ty) => Kind::Type,
            _ => Kind::Unknown,
        }
    }

    /// The arguments of `<...>`: each a type or a constant.
    ///
    /// `target` is the generic type they are given to, when the name
    /// before them is one. Each argument is then read for the parameter
    /// it is given to (GEN-14): "Check each argument against the
    /// corresponding parameter kind."
    ///
    /// `values_of` is the declaration whose generic value parameters the
    /// constants among them are read for, where that is not `target`: a
    /// function or an operator the arguments are written after, which is
    /// no type (GEN-8).
    ///
    /// `tries` counts the failed tries of the check that the arguments fit
    /// a struct's parameters. Where it is past its limit afterwards, that
    /// is not known, and the caller reports it.
    pub(super) fn arguments(
        &mut self,
        list: &GenericList,
        position: Position,
        target: Option<Id>,
        values_of: Option<Id>,
        defer_contextual: bool,
        tries: &mut Tries,
    ) -> Vec<Argument> {
        let parameters = self.target_parameters(target, values_of);
        let TargetParameters {
            target_name,
            given,
            slots,
            types,
            places,
            ..
        } = &parameters;
        let mut written: Vec<Written> = Vec::new();
        // The arguments that name a parameter whose kind is not settled.
        let mut plain: Vec<(usize, Location)> = Vec::new();
        let entries = self.entries(list);
        // GEN-10d, GEN-14: with parameters after the pack, the kinds of the
        // arguments may fit for no number of types that an expansion holds.
        // This is the first expansion whose length is a range.
        let ranged = (entries.iter())
            .find(|entry| given.after > 0 && entry.length.1 != Some(entry.length.0))
            .map(|entry| entry.argument);
        if ranged.is_some() {
            self.set_reports_aside();
        }
        let mut arguments = Vec::new();
        // Bound generic arguments indexed by target parameter position, so
        // dependent value types (`list<T>`, `list<T, N>`, `<const V: T, T>`)
        // can substitute resolved earlier and later arguments (GEN-8, GEN-13).
        let mut bound: Vec<Option<Argument>> = vec![None; places.len()];
        let mut deferred: Vec<DeferredConstant> = Vec::new();
        // The types an application gives its pack, unless an expansion of
        // another pack or an argument that is no type is among them.
        // A callable may infer its pack from the call's operands (GEN-10).
        let mut held = given
            .pack
            .and_then(|pack| Some((*places.get(slots[pack])?, target.map(|_| Vec::new()))));
        let mut before: Beside = (0, Some(0));
        for entry in entries {
            let Entry {
                argument,
                source,
                length: (at_least, at_most),
                behind,
            } = entry;
            let kind = self.form(argument);
            // The places this argument, or the first type of an expansion,
            // may land on. A pack that may hold nothing is given to no
            // parameter for certain.
            let places_here = if at_least > 0 {
                let rest = (at_least - 1, at_most.map(|most| most - 1));
                given.places(before, add(behind, rest))
            } else {
                Vec::new()
            };
            // One place: the parameter is known.
            let known_at = match places_here.as_slice() {
                [at] => Some(*at),
                _ => None,
            };
            // A call's arguments are held to their kinds once the callee's
            // role is known (FN-4).
            let judged: &[usize] = if target.is_some() { &places_here } else { &[] };
            let parameter = known_at
                .filter(|_| target.is_some())
                .map(|at| &given.parameters[at]);
            let type_slot = given.all(judged, |kind| matches!(kind, Kind::Type | Kind::Pack));
            let value_slots = given.all(judged, |kind| kind == Kind::Value);
            let mut want = parameter.map_or(Kind::Unknown, |(_, kind)| *kind);
            // GEN-14, TYPE-18: the contextual descriptor spelling follows
            // a callable's declared slot too. Keep ordinary name lookup for
            // value and undetermined slots, including a constant named Type.
            if target.is_none()
                && let Some(at) = known_at
                && self.named_type(argument)
                && (self.bare_named_type(argument)
                    && self
                        .name_of(argument)
                        .is_some_and(|name| &*name.text == "Type")
                    || self
                        .program
                        .contextual_type_reports_of(self.owner, argument)
                        .is_some())
            {
                want = given.parameters[at].1;
            }
            // Where every place the packs before leave for the
            // argument is of one kind, it is given to that kind of
            // parameter wherever it lands (GEN-14, GEN-10).
            if want == Kind::Unknown
                && let Some((_, kind)) = type_slot.or(value_slots)
            {
                want = *kind;
            }
            // What a value given to this parameter is a value of
            // (EXPR-5), with what an earlier argument gave a type or value
            // parameter in place: the `T` of `S<T, const v: T>` and the
            // `list<T>` of `width<T, const Factors: list<T>>` (GEN-8, GEN-13).
            // FN-4, GEN-8: the other role can declare a different value type.
            let at = known_at.filter(|_| !defer_contextual).map(|at| slots[at]);
            let raw_expected = at.and_then(|at| types.get(at).cloned().flatten());
            // When `target` is known (a struct application or `instantiate`),
            // defer a value argument whose declared type depends on a later or
            // still-deferred parameter in this `<...>` list.
            let defers = target.is_some()
                && raw_expected
                    .as_ref()
                    .is_some_and(|ty| parameters.awaits(ty, at, &bound, &deferred));
            let expected = raw_expected
                .as_ref()
                .and_then(|ty| substitute_expected(ty, places, &bound, held.as_ref()));
            let place = at
                .zip(target.or(values_of))
                .and_then(|(at, of)| self.parameter_place(of, &parameters, at));
            // GEN-10, GEN-13a: a slot of a type that is read only with the
            // program's types, `const K: dict<str, i64>`, still says
            // whether a type fits it.
            if raw_expected.is_none()
                && let Some((at, of)) = at.zip(target.or(values_of))
                && let Some(admits) = self.slot_admits(of, at)
            {
                self.note_admits(argument, Some(admits));
            }
            // A pack of several types fills as many places as it holds
            // at least. Each after the first is a type given to that
            // parameter too, and a value parameter among them takes
            // none (GEN-14).
            let others = at_least.saturating_sub(1);
            // Of a length that is a range the last type is not known to be
            // the first, which is judged below.
            let from_end = if at_most == Some(at_least) || value_slots.is_some() {
                others
            } else {
                at_least
            };
            if target.is_some()
                && let Some((name, _)) =
                    given.covered((before, behind), at_least, (others, from_end))
            {
                let message = format!(
                    "`{target_name}` takes a value for `{name}`, and `{}` passes on types",
                    self.text(argument)
                );
                let at = self.diagnostics.len();
                if self.argument_kind(argument, Some(message)) {
                    tries.misplaced.push(at);
                }
            }
            let start = before;
            before = add(before, (at_least, at_most));

            let argument_index = arguments.len();
            if defer_contextual
                && self.named_type(argument)
                && !self.specialized(argument)
                && let Some(value_error) = self
                    .program
                    .contextual_type_reports_of(self.owner, argument)
                    .and_then(|reports| {
                        reports
                            .iter()
                            .find(|report| report.code.as_str() == codes::DEFAULT_FORMAL_ARGUMENT)
                    })
                    .cloned()
            {
                // The value reading is excluded. Retain the type and its
                // diagnostics independently until this pair's role is known.
                let before = self.diagnostics.len();
                let ty = self.type_(argument, position);
                let reports = self.diagnostics.as_slice()[before..].to_vec();
                self.diagnostics.truncate(before);
                self.paired_default_names.insert(
                    self.program.body_tree.annotation_key(self.owner, argument),
                    crate::program::PairedDefaultName {
                        value_error,
                        type_errors: reports,
                    },
                );
                arguments.push(Argument::Type(ty));
            } else if defer_contextual
                && self.named_type(argument)
                && !self.qualified(argument)
                && !self.specialized(argument)
                && self
                    .name_of(argument)
                    .is_some_and(|name| &*name.text == "Type")
            {
                // FN-4/6, GEN-14: a pair can declare different kinds.
                // Keep the contextual spelling until body typing selects
                // its role, rather than using declaration order.
                arguments.push(Argument::Type(Type::TypeValue));
            } else if kind == WrittenForm::Hole {
                // GEN-8: `_` in an `instantiate` keeps a parameter open.
                arguments.push(Argument::Type(Type::Unknown));
            } else if !type_position(self.body(), argument) && !self.indexed_pack(argument) {
                // An expression is a value (GEN-14).
                if let Some((name, _)) = type_slot {
                    let at = self.diagnostics.len();
                    if self.value_in_type_slot(argument, target_name, name) {
                        tries.misplaced.push(at);
                    }
                }
                if type_slot.is_none()
                    && defers
                    && let Some(raw_type) = raw_expected
                {
                    deferred.push(DeferredConstant {
                        argument_index,
                        parameter_index: at,
                        node: argument,
                        raw_type,
                        place,
                        value_name: None,
                    });
                    arguments.push(Argument::Constant(Constant {
                        text: self.text(argument),
                        value: ConstantValue::Unevaluated,
                    }));
                } else {
                    // GEN-13a, EXPR-5: a bare callable value slot may get
                    // its type from a struct in the completed signature.
                    let awaits_signature = self.has_signature(target)
                        && raw_expected.is_none()
                        && known_at.is_some_and(|slot| given.parameters[slot].1 == Kind::Value);
                    let constant = self.constant(
                        argument,
                        expected.as_ref(),
                        place.as_deref(),
                        awaits_signature,
                    );
                    arguments.push(Argument::Constant(constant));
                }
            } else if let Some(found_name) =
                self.resolve_value_name(argument, want, type_slot.is_some())
            {
                // The parser reads a lone name as a type. One that names
                // a value is a constant.
                match (found_name, type_slot) {
                    // GEN-14: a named constant is the wrong kind before
                    // it needs a value. Keep the failed argument open for
                    // error recovery.
                    (ValueNameKind::Constant(_), Some((name, _))) => {
                        let at = self.diagnostics.len();
                        if self.value_in_type_slot(argument, target_name, name) {
                            tries.misplaced.push(at);
                        }
                        arguments.push(Argument::Type(Type::Unknown));
                    }
                    (ValueNameKind::ContextualReport, _) => {
                        arguments.push(Argument::Constant(self.held(
                            argument,
                            Err(Fault::Reported),
                            expected.as_ref(),
                            place.as_deref(),
                        )));
                    }
                    // GEN-14a, condition 4: a call holds its arguments to
                    // their kinds once its callee is selected (FN-4), and
                    // reports this one there (`generic_arguments`). It is no
                    // failed constant too: a type parameter asks for none.
                    (ValueNameKind::Constant(text), None)
                        if target.is_none()
                            && (defer_contextual
                                || known_at.is_some_and(|at| {
                                    matches!(given.parameters[at].1, Kind::Type | Kind::Pack)
                                }))
                            && self.runtime_name(argument) =>
                    {
                        arguments.push(Argument::Constant(Constant {
                            text,
                            value: ConstantValue::Unevaluated,
                        }));
                    }
                    (ValueNameKind::Constant(text), None) => {
                        if defers && let Some(raw_type) = raw_expected {
                            deferred.push(DeferredConstant {
                                argument_index,
                                parameter_index: at,
                                node: argument,
                                raw_type,
                                place,
                                value_name: Some(text.clone()),
                            });
                            arguments.push(Argument::Constant(Constant {
                                text,
                                value: ConstantValue::Unevaluated,
                            }));
                        } else {
                            let read = self.typed_constant(argument, expected.as_ref());
                            let value = self
                                .held(argument, read, expected.as_ref(), place.as_deref())
                                .value;
                            arguments.push(Argument::Constant(Constant { text, value }));
                        }
                    }
                }
            } else {
                let ty = self.read_type_argument(
                    argument,
                    want,
                    position,
                    parameter.is_some(),
                    (value_slots.map(|(name, _)| name.as_str()), target_name),
                    &mut tries.misplaced,
                );
                arguments.push(Argument::Type(ty));
            }
            let own_kind =
                self.kind_read(argument, arguments.get(argument_index), source.is_some());
            if own_kind == Kind::Unknown
                && self.in_signature
                && let Some(Argument::Type(Type::Parameter { at, .. })) =
                    arguments.get(argument_index)
            {
                plain.push((written.len(), *at));
            }
            written.push((own_kind, source, (at_least, at_most)));
            // GEN-10d: an expansion of no types gives none to the pack.
            if at_most == Some(0) {
                continue;
            }
            // An argument that may be the pack's leaves its types unknown
            // unless it is one type of it.
            if given.pack_reached(start, behind, at_most) {
                if let Some((_, types)) = &mut held {
                    let one = known_at.is_some() && at_most == Some(1);
                    match (types.as_mut(), arguments.get(argument_index)) {
                        (Some(types), Some(Argument::Type(ty))) if one && !ty.is_untold() => {
                            types.push(ty.clone());
                        }
                        _ => *types = None,
                    }
                }
            } else if let Some(slot) = at
                && at_most == Some(1)
                && slot < bound.len()
            {
                bound[slot] = arguments.get(argument_index).cloned();
            }
        }
        // ERR-9: where an argument is rejected, the list is not judged too.
        if let Some(argument) = ranged
            && self.take_reports_back(&mut tries.misplaced)
        {
            let open = OpenList {
                given: given.clone(),
                target,
                target_name: target_name.clone(),
                listed: written,
                plain,
                argument,
            };
            self.judge_list(open, tries);
        }
        // GEN-8, GEN-13: resolve deferred dependent value arguments once
        // every parameter in the same `<...>` list has been read.
        // GEN-3c, GEN-13a: what an `instantiate` leaves out can still be
        // given by the `requires` of its callable, once that is read.
        let omitted = if self.has_signature(target) {
            parameters.left_open(&bound)
        } else {
            Vec::new()
        };
        let known = (places.as_slice(), omitted.as_slice());
        self.evaluate_deferred(deferred, known, held.as_ref(), &mut bound, &mut arguments);
        arguments
    }

    /// Reads one generic type or pack argument and records a kind mismatch
    /// when every slot it can land in requires a value (GEN-10, GEN-13, GEN-14).
    fn read_type_argument(
        &mut self,
        argument: Use,
        want: Kind,
        position: Position,
        has_parameter: bool,
        (value_slot, target_name): (Option<&str>, &str),
        misplaced: &mut Vec<usize>,
    ) -> Type {
        // A type slot also admits a pack (GEN-10).
        let position = match want {
            Kind::Type | Kind::Pack => Position {
                value: position.value,
                struct_argument: position.struct_argument,
                ..Position::PACK
            },
            Kind::Value | Kind::Unknown => position,
        };
        // A lone name given to a parameter of the target whose
        // kind nothing has settled says nothing of what the
        // name is (GEN-13).
        let unsettled = has_parameter && want == Kind::Unknown;
        let ty = self.keyed_argument(argument, position, unsettled);
        // A name that is not known may yet be a constant; one
        // known to be a type is not: a declared type, or a
        // generic parameter settled as a type.
        let is_type = !self.named_type(argument)
            || matches!(
                ty,
                Type::TypeValue | Type::Named { .. } | Type::Expansion { .. }
            )
            || self.is_type_parameter(&ty);
        // Where its place is known, the parameter there takes a
        // value; where the packs before leave several, every
        // one of them is a value slot (GEN-14).
        if is_type && let Some(name) = value_slot {
            let at = self.diagnostics.len();
            let message = format!(
                "`{target_name}` takes a value for `{name}`, and `{}` is a type",
                self.text(argument)
            );
            if self.argument_kind(argument, Some(message)) {
                misplaced.push(at);
            }
        }
        ty
    }

    /// Gives the reader a sink of its own, which says whether what is read
    /// next is rejected: the one before does not grow by a report that it has
    /// already (ERR-9). [`Reader::take_reports_back`] ends it.
    fn set_reports_aside(&mut self) {
        // `mem::take` leaves an empty sink in the place of the one it gives.
        let before = std::mem::take(self.diagnostics);
        self.set_aside.push(before);
    }

    /// Puts back the sink that [`Reader::set_reports_aside`] took and adds what
    /// was reported since. `misplaced` has places among those reports, and is
    /// given those of the ones added. True where nothing was reported.
    fn take_reports_back(&mut self, misplaced: &mut Vec<usize>) -> bool {
        let before = self.set_aside.pop().expect("a sink was set aside");
        let mut reports = std::mem::replace(self.diagnostics, before);
        for warning in reports.take_warnings() {
            self.diagnostics.defer_warning(warning);
        }
        let places = std::mem::take(misplaced);
        for (place, report) in reports.as_slice().iter().enumerate() {
            let at = self.diagnostics.len();
            if self.diagnostics.emit(report.clone()) && places.contains(&place) {
                misplaced.push(at);
            }
        }
        reports.is_empty()
    }

    /// Reports an application for which no length of its packs gives each
    /// parameter of `target` an argument of its kind, at the expansion
    /// `argument` (GEN-10d, GEN-14).
    fn no_length_fits(&mut self, argument: Use, target: &str) {
        let message = format!(
            "no number of types that `{}` may hold gives each parameter of `{target}` \
             an argument of its kind",
            self.text(argument)
        );
        self.argument_kind(argument, Some(message));
    }

    /// Reports an application that fits by the number of its arguments and,
    /// by their kinds, for no length of its packs. One that fits so far is
    /// kept where the kind of an argument is still to settle. The count found
    /// stays in `tries`, for the check of the number of the arguments.
    fn judge_list(&mut self, open: OpenList, tries: &mut Tries) {
        tries.counted = open.given.placed(&open.listed, false, tries).ok();
        if tries.counted != Some(true) {
            return;
        }
        match open.given.placed(&open.listed, true, tries) {
            Ok(false) => self.no_length_fits(open.argument, &open.target_name),
            Ok(true)
                if !open.plain.is_empty()
                    && (self.open_lists.iter()).all(|other| other.argument != open.argument) =>
            {
                self.open_lists.push(open);
            }
            _ => {}
        }
    }

    /// GEN-13, GEN-14: judges the applications of the signature that named a
    /// parameter before its kind was settled.
    pub(super) fn judge_open_lists(&mut self) {
        for open in std::mem::take(&mut self.open_lists) {
            let mut listed = open.listed;
            for (at, declared) in open.plain {
                if let Some(generic) = self.generics.iter().find(|generic| generic.at == declared) {
                    listed[at].0 = Kind::of(&generic.kind);
                }
            }
            match open.given.placed(&listed, true, &mut Tries::default()) {
                Ok(true) => {}
                Ok(false) => self.no_length_fits(open.argument, &open.target_name),
                Err(Undecided) => {
                    if let Some((module, declaration)) = open.target {
                        let at = self.location(open.argument);
                        let declared = &self.program.modules[module].declarations[declaration];
                        self.length_limit(at, declared);
                    }
                }
            }
        }
    }

    /// Evaluates the value arguments that waited for other arguments of the
    /// same list, each once those its type mentions have a value, and what
    /// waits in a circle in the order written. Puts each in `bound` and in
    /// `arguments` (GEN-8, GEN-13).
    fn evaluate_deferred(
        &mut self,
        mut pending: Vec<DeferredConstant>,
        (places, omitted): (&[Location], &[Location]),
        held: Option<&HeldPack>,
        bound: &mut [Option<Argument>],
        arguments: &mut [Argument],
    ) {
        loop {
            let pending_slots: Vec<usize> = pending
                .iter()
                .filter_map(|item| item.parameter_index)
                .collect();
            let mut next = Vec::new();
            let mut progressed = false;
            for item in pending {
                let waits_on_deferred = places.iter().enumerate().any(|(index, &place)| {
                    item.parameter_index != Some(index)
                        && pending_slots.contains(&index)
                        && type_mentions_location(&item.raw_type, place)
                });
                if waits_on_deferred {
                    next.push(item);
                    continue;
                }
                self.evaluate_deferred_constant(item, (places, omitted), held, bound, arguments);
                progressed = true;
            }
            if next.is_empty() || !progressed {
                for item in next {
                    self.evaluate_deferred_constant(
                        item,
                        (places, omitted),
                        held,
                        bound,
                        arguments,
                    );
                }
                break;
            }
            pending = next;
        }
    }

    /// Evaluates one deferred dependent value argument using all currently
    /// resolved arguments in `bound` (GEN-8, GEN-13, EXPR-5). One that fails
    /// in its own type, where a parameter in `omitted` can still give it
    /// another, is left to the check of the request.
    fn evaluate_deferred_constant(
        &mut self,
        item: DeferredConstant,
        (places, omitted): (&[Location], &[Location]),
        held: Option<&HeldPack>,
        bound: &mut [Option<Argument>],
        arguments: &mut [Argument],
    ) {
        let expected = substitute_expected(&item.raw_type, places, bound, held);
        let evaluated = match item.value_name {
            Some(text) => {
                let read = self.typed_constant(item.node, expected.as_ref());
                let value = self
                    .held(item.node, read, expected.as_ref(), item.place.as_deref())
                    .value;
                Constant { text, value }
            }
            None => {
                let awaits_omitted =
                    (omitted.iter()).any(|at| type_mentions_location(&item.raw_type, *at));
                self.constant(
                    item.node,
                    expected.as_ref(),
                    item.place.as_deref(),
                    awaits_omitted,
                )
            }
        };
        let result = Argument::Constant(evaluated);
        arguments[item.argument_index] = result.clone();
        if let Some(slot) = item.parameter_index
            && slot < bound.len()
        {
            bound[slot] = Some(result);
        }
    }

    /// True when `ty` is a generic parameter known to stand for types:
    /// one of the declaration being read that is settled as a type, a
    /// type pack, or a name bound by `each T in ...`.
    fn is_type_parameter(&self, ty: &Type) -> bool {
        let Type::Parameter { at, .. } = ty else {
            return false;
        };
        match self.generics.iter().find(|generic| generic.at == *at) {
            Some(generic) => {
                matches!(generic.kind, GenericKind::Type | GenericKind::Pack { .. })
            }
            // One bound by `each T in ...` is not among the
            // declaration's own; it is a type (GEN-10).
            None => true,
        }
    }

    /// Reports `message`, where there is one, as the wrong kind of argument
    /// (GEN-14). True where that added a report.
    fn argument_kind(&mut self, argument: Use, message: Option<String>) -> bool {
        message.is_some_and(|message| {
            self.diagnostics.emit(error(
                Category::Type,
                codes::GENERIC_ARGUMENT_KIND,
                self.location(argument),
                message,
                "GEN-14",
            ))
        })
    }

    /// Reports a value that can only land in type slots (GEN-14). True
    /// where that added a report.
    fn value_in_type_slot(&mut self, argument: Use, target: &str, parameter: &str) -> bool {
        self.argument_kind(
            argument,
            Some(format!(
                "`{target}` takes a type for `{parameter}`, and `{}` is a value",
                self.text(argument)
            )),
        )
    }

    /// True for the lone name of a local or a parameter, which holds what
    /// it does only when the program runs.
    fn runtime_name(&self, node: Use) -> bool {
        matches!(
            self.binding(node),
            Some(Binding::Local { kind, .. }) if *kind != LocalKind::GenericParameter
        )
    }

    /// Determines whether a lone `NamedType` names a value.
    ///
    /// GEN-14 checks constants and generic value parameters even where
    /// a type is required. TYPE-18 gives the contextual spelling `Type`
    /// its descriptor reading in those slots. GEN-14a, condition 4: a
    /// local or a parameter is a value too where every place the name may
    /// take is a type's, `type_only`.
    fn resolve_value_name(
        &mut self,
        node: Use,
        want: Kind,
        type_only: bool,
    ) -> Option<ValueNameKind> {
        if !self.named_type(node) || self.specialized(node) {
            return None;
        }
        let name = self.name_of(node)?;
        let contextual_type = &*name.text == "Type" && !self.qualified(node);
        let type_required = matches!(want, Kind::Type | Kind::Pack);
        let has_value_report = self
            .program
            .contextual_type_reports_of(self.owner, node)
            .is_some();
        if type_required && (contextual_type || has_value_report) {
            return None;
        }
        let binding = self.binding(node);
        if want == Kind::Value && has_value_report {
            return Some(ValueNameKind::ContextualReport);
        }
        let Some(binding) = binding else {
            if has_value_report {
                // A failed ordinary value lookup is not a second reading as
                // the descriptor type. held emits the retained lookup report.
                return Some(ValueNameKind::ContextualReport);
            }
            return None;
        };
        match binding {
            Binding::Local {
                at,
                kind: LocalKind::GenericParameter,
            } => {
                // `?` on an `Option` leaves the function with `None`
                // when there is nothing: here, for a parameter bound by
                // `each ... in`, which is a type.
                let kind = self
                    .generics
                    .iter()
                    .find(|generic| generic.at == *at)
                    .map(|generic| Kind::of(&generic.kind))?;
                match kind {
                    Kind::Value => {}
                    Kind::Unknown if want == Kind::Value => {
                        self.note_value(*at, self.at(name.span));
                    }
                    _ => return None,
                }
            }
            Binding::Local { .. } if !type_required || type_only => {}
            Binding::Local { .. } => return None,
            // UNIT-13: a constant of a module is "a compile-time
            // constant where a generic value argument (GEN-8) ...
            // requires one".
            Binding::Declarations {
                module,
                declarations,
            } => match declarations.as_slice() {
                &[declaration]
                    if self.program.modules[*module].declarations[declaration].kind
                        == DeclarationKind::Constant => {}
                _ if contextual_type
                    && declarations.iter().all(|&declaration| {
                        !matches!(
                            self.program.modules[*module].declarations[declaration].kind,
                            DeclarationKind::Struct
                                | DeclarationKind::Enum
                                | DeclarationKind::NativeType
                        )
                    }) => {}
                _ => return None,
            },
        }
        Some(ValueNameKind::Constant(name.text.to_string()))
    }

    /// The type of the generic value parameter declared at `declared`;
    /// `None` when what is declared there is not one.
    pub(super) fn value_type(&self, declared: Location) -> Option<&Type> {
        self.generics
            .iter()
            .find(|generic| generic.at == declared)
            .and_then(|generic| match &generic.kind {
                GenericKind::Value(ty) => Some(ty),
                _ => None,
            })
    }

    // ---- Constants ----

    /// What the constant expression `node` reads as, nothing yet held
    /// to its place's type (`crate::constant`).
    pub(super) fn typed_constant(
        &self,
        node: Use,
        expected: Option<&Type>,
    ) -> Result<Typed, Fault> {
        let owner = self.owner;
        self.constant_scope(|scope| crate::constant::typed((owner, node), expected, scope))
    }

    /// Reads a constant in the declaration's compile-time scope.
    pub(super) fn constant_scope<T>(&self, read: impl FnOnce(&Scope<'_>) -> T) -> T {
        // A closure: a function written in place, which may use what is
        // in scope around it; here, `self`.
        self.scope_with(&|at| self.value_type(at).cloned(), read)
    }

    /// What the list size `node` reads as. TYPE-10: "A generic value
    /// parameter declared with a type other than `i64` is no size; one
    /// declared with none is a size (GEN-13)". So a parameter written
    /// with no type is an `i64` here, and `N * 2` an `i64` worked out
    /// from it, as it is for `const N: i64`.
    pub(super) fn typed_list_size(&self, node: Use) -> Result<Typed, Fault> {
        let count = Type::Scalar(crate::types::Scalar::I64);
        let untyped = |at: Location| {
            self.generics.iter().any(|generic| {
                generic.at == at
                    && matches!(
                        generic.kind,
                        GenericKind::Plain | GenericKind::Value(Type::Unknown | Type::Hole)
                    )
            })
        };
        let parameter = |at: Location| {
            if untyped(at) {
                Some(count.clone())
            } else {
                self.value_type(at).cloned()
            }
        };
        self.scope_with(&parameter, |scope| {
            crate::constant::typed((self.owner, node), Some(&count), scope)
        })
    }

    /// Reads a constant whose generic value parameters have the types
    /// `parameter` gives.
    fn scope_with<T>(
        &self,
        parameter: &dyn Fn(Location) -> Option<Type>,
        read: impl FnOnce(&Scope<'_>) -> T,
    ) -> T {
        let scope = Scope {
            program: self.program,
            file: self.file,
            parameter,
            arguments: &[],
            type_packs: &[],
            present: &[],
            constants: &self.constants,
        };
        read(&scope)
    }

    /// Whether `node` is a generic argument of a function or an operator, and
    /// not of a struct.
    fn argument_of_a_call(&self, node: Use) -> bool {
        self.holds(node) == Holds::GenericArguments
            && self
                .parent_use(node)
                .and_then(|callee| self.callable_named(callee))
                .is_some()
    }

    /// FN-7, GEN-8c: whether `node`, which has no value here, is an argument of
    /// a call that the typing pass may give one, with the declarations read: a
    /// direct call, or a comparison of two struct constants, decides it. That
    /// pass types bodies, conditions, a constant's value and the defaults of
    /// parameters and fields, and no written type.
    fn waits_for_typing(&self, node: Use, expected: Option<&Type>) -> bool {
        let body = self.body();
        let typed = match body.parents.root(node.term) {
            Some(
                Slot::Body
                | Slot::Expect(_)
                | Slot::Value
                | Slot::ParamDefault(_)
                | Slot::ConfigDefault(_),
            ) => true,
            // TYPE-18: an enum's numbers and an operator's properties are read
            // with the declarations.
            Some(Slot::MemberValue(_)) => body.declaration.role == OwnerRole::Struct,
            _ => false,
        };
        typed
            && self.argument_of_a_call(node)
            && !self.rejected_comparison_run(node)
            && !self.may_read_field_name_at_call(node)
            && self.constant_scope(|scope| {
                crate::constant::waits_for_declarations((self.owner, node), expected, scope)
            })
    }

    /// GEN-14, condition 3: a comparison run is rejected when its first
    /// comparison is a malformed application.
    fn rejected_comparison_run(&self, mut node: Use) -> bool {
        let body = self.body();
        loop {
            let Term::Apply {
                head: Head::Identity(CoreName::Binary(operator)),
                inputs,
            } = body.term(node.term)
            else {
                return false;
            };
            if !operator.is_comparison() {
                return false;
            }
            let Some(left) = inputs
                .iter()
                .find(|input| input.role == InputRole::Operand(Operand::Left))
            else {
                return false;
            };
            if walk::form(body, left.value) != WrittenForm::Binary {
                return self.program.is_rejected_application(self.owner, node);
            }
            node = left.value;
        }
    }

    /// CTRL-12, CTRL-16 and GEN-8: the first binding of an enclosing `for`,
    /// or of a list's loop form, can acquire a constant when the body types
    /// its iterable: a field's name, or a range's value.
    /// Check binding locations so a shadowing ordinary local stays ordinary.
    fn may_read_field_name_at_call(&self, node: Use) -> bool {
        if self.holds(node) != Holds::GenericArguments {
            return false;
        }
        let Some((module, declaration)) = self
            .parent_use(node)
            .and_then(|callee| self.callable_named(callee))
        else {
            return false;
        };
        let kind = self.program.modules[module].declarations[declaration].kind;
        if kind == DeclarationKind::Operator {
            // GEN-5: each pass selects its own candidate. A field's name
            // reaches the candidates' requirements first (#2239).
            return self.reads_range_name(node);
        }
        kind.binding_role().is_some() && self.reads_loop_name(node, |_| true)
    }

    /// CTRL-16, GEN-7c, condition 5: a generic argument of a struct can read
    /// the name of a range, which the pass that reads the type gives a value.
    fn may_read_range_name_in_type(&self, node: Use) -> bool {
        self.holds(node) == Holds::GenericArguments
            && self
                .parent_use(node)
                .and_then(|applied| self.callable_named(applied))
                .is_none()
            && self.reads_range_name(node)
    }

    /// CTRL-16, TYPE-10, TYPE-11: what the size `node` of a list or a window,
    /// read as `read`, is where it reads the name of a range: open, for the
    /// pass that reads the type. `None` for any other size.
    pub(super) fn range_name_size(
        &self,
        node: Use,
        read: &Result<Typed, Fault>,
    ) -> Option<ConstantValue> {
        if !matches!(read, Err(Fault::NotConstant)) || !self.reads_range_name(node) {
            return None;
        }
        self.program.keep_query_source(self.owner, node);
        Some(ConstantValue::DeferredTypeQuery(self.location(node)))
    }

    /// Whether `node` reads the name of a loop around it over a range.
    fn reads_range_name(&self, node: Use) -> bool {
        self.reads_loop_name(node, |domain| {
            matches!(
                domain,
                Term::Apply {
                    head: Head::Primitive(Primitive::Range),
                    ..
                }
            )
        })
    }

    /// Whether `node` reads the first name of a loop around it, over a domain
    /// that `over` admits.
    fn reads_loop_name(&self, node: Use, over: impl Fn(&Term) -> bool) -> bool {
        let body = self.body();
        walk::references(body, node).any(|reference| {
            let Some(Binding::Local {
                at,
                kind: LocalKind::Iteration,
            }) = self.binding(reference)
            else {
                return false;
            };
            // CTRL-12, EXPR-17: check the first binding of each enclosing loop.
            body.parents
                .ancestors(node.term)
                .filter_map(|part| match body.term(part.term) {
                    Term::Iterate {
                        kind: IterationKind::Each,
                        collect: CollectionMode::Nothing | CollectionMode::List,
                        binders,
                        domain,
                        ..
                    } if over(body.term(domain.term)) => binders.first()?.name.as_ref(),
                    _ => None,
                })
                .any(|name| self.at(name.span) == *at)
        })
    }

    /// The constant that the expression `node` is as a value of `expected`, for
    /// the place that `place` names ([`Self::held`]). Where `may_defer` and its
    /// evaluation fails, it stays unevaluated: a type that its place gets later
    /// can still admit it (GEN-13a, EXPR-5).
    fn constant(
        &mut self,
        node: Use,
        expected: Option<&Type>,
        place: Option<&str>,
        may_defer: bool,
    ) -> Constant {
        let read = self.typed_constant(node, expected);
        let constant = if may_defer && read.as_ref().is_ok_and(Typed::evaluation_failed) {
            Constant {
                text: self.text(node),
                value: ConstantValue::Unevaluated,
            }
        } else {
            self.held(node, read, expected, place)
        };
        self.note_values_in(node);
        constant
    }

    /// The constant `node` is, read as `read`, held as a value of
    /// `expected`. Where `place` names its place, a value of another
    /// type is reported (`type.mismatch`, EXPR-5), and so is a member
    /// its enum does not have (`member.unknown`, TYPE-7) and `.member`
    /// where no enum is expected (`enum.context_type`, TYPE-7).
    pub(super) fn held(
        &mut self,
        node: Use,
        read: Result<Typed, Fault>,
        expected: Option<&Type>,
        place: Option<&str>,
    ) -> Constant {
        // GEN-14: a type slot never reaches constant evaluation, so value-only
        // lookup failures cannot reject a valid descriptor argument there.
        // Keep ordinary UNIT/FN diagnostics when this path selects a value.
        if self.named_type(node)
            && let Some(reports) = self.program.contextual_type_reports_of(self.owner, node)
        {
            self.diagnostics.extend(reports.iter().cloned());
        }
        self.note_held(node, expected);
        if place.is_some() {
            self.warn_brackets(node, expected);
        }
        // GEN-8c, UNIT-13: a value function can compute a generic argument
        // in a struct type as well as at a call (GEN-14a).
        let read = match read {
            Err(Fault::NotConstant) if self.holds(node) == Holds::GenericArguments => {
                let used = (self.owner, node);
                self.constant_scope(|scope| crate::constant::computed(used, expected, scope))
            }
            read => read,
        };
        let failed = (read.as_ref()).is_ok_and(Typed::evaluation_failed);
        // GEN-13c, UNIT-13: even an earlier module has no prepared
        // members yet. Keep the name until the typing pass can read
        // the fields, including inherited ones, for the instance key.
        let read = if place.is_some() {
            read.map(Typed::keeping_alias)
        } else {
            read
        };
        let forwarded = expected
            .filter(|_| place.is_some())
            .and_then(|expected| self.misforwarded(read.as_ref().ok()?, expected));
        let value = match forwarded {
            Some(found) => Err(Fault::Mismatch(Some(Box::new(found)))),
            None => read.and_then(|read| {
                if place.is_some() && needs_signature(&read, expected) {
                    return Ok(read.value);
                }
                crate::constant::fit(read, expected, self.program)
            }),
        };
        let value = match value {
            // TYPE-18, GEN-8: a constant depending on `type(e)` cannot be
            // judged until declaration signatures, struct fields and body
            // locals are available. Defer it without losing operand errors.
            Ok(value) if crate::constant::has_deferred_type_query(&value) => {
                self.program.keep_query_source(self.owner, node);
                ConstantValue::DeferredTypeQuery(self.location(node))
            }
            // FN-7, GEN-8c: the typing pass follows what this one cannot.
            ref value @ (Ok(_) | Err(Fault::NotConstant))
                if place.is_some()
                    && !failed
                    && !value.as_ref().is_ok_and(crate::constant::worked_out)
                    && self.waits_for_typing(node, expected) =>
            {
                self.program.keep_query_source(self.owner, node);
                ConstantValue::DeferredTypeQuery(self.location(node))
            }
            // GEN-8: a generic value argument is "a compile-time
            // constant ... Any other rejects." One whose value this pass
            // does not work out cannot be told from another, and is
            // rejected as that.
            Ok(value) if place.is_some() && !crate::constant::worked_out(&value) => {
                // GEN-14, condition 3: a rejected application has already
                // been diagnosed by the resolver.
                if let Some(place) = place
                    && !(self.argument_of_a_call(node) && self.rejected_comparison_run(node))
                {
                    let used = (self.owner, node);
                    let why = Refused::unvalued(self.program, used, failed, &self.constants);
                    let report = why.report(self.location(node), place);
                    let id = self.diagnostics.emit_numbered(report.clone());
                    if !failed {
                        self.note_set_block(node, expected, place, (id, report));
                    }
                }
                ConstantValue::Unknown
            }
            Ok(value) => value,
            Err(Fault::NotConstant)
                if place.is_some() && self.may_read_field_name_at_call(node) =>
            {
                self.field_name_arguments
                    .insert(self.program.body_tree.annotation_key(self.owner, node));
                ConstantValue::Unevaluated
            }
            // The body's reading resolves it as it does a `type(e)`, in each
            // pass (`values/requirements/deferred.rs`), or refuses it there.
            Err(Fault::NotConstant)
                if place.is_some() && self.may_read_range_name_in_type(node) =>
            {
                self.program.keep_query_source(self.owner, node);
                ConstantValue::DeferredTypeQuery(self.location(node))
            }
            Err(Fault::NotConstant) if place.is_some() => {
                if let Some(place) = place {
                    let why = Refused::NoConstant("it is known only when the program runs");
                    let report = why.report(self.location(node), place);
                    self.diagnostics.emit(report);
                }
                ConstantValue::Unknown
            }
            Err(fault) => {
                if let (Some(place), Some(expected)) = (place, expected) {
                    let at = self.location(node);
                    if let Some(report) = fault.report(at, place, expected) {
                        self.diagnostics.emit(report);
                    }
                }
                match fault {
                    // What is no constant is the same as nothing.
                    Fault::NotConstant => ConstantValue::Unevaluated,
                    // What has been reported says nothing more (ERR-9).
                    _ => ConstantValue::Unknown,
                }
            }
        };
        Constant {
            text: self.text(node),
            value,
        }
    }

    /// EXPR-9: keeps `node`, an argument for a place of type `expected` that is
    /// refused here by `report`, where it is a block that may stand for a set of
    /// one member. Whether a comma makes it a constant set is asked once the
    /// candidates of its comparisons are selected (GEN-5): see
    /// [`super::SetBlock`].
    fn note_set_block(
        &mut self,
        node: Use,
        expected: Option<&Type>,
        place: &str,
        (report, told): (ReportId, Diagnostic),
    ) {
        let written = self.program.operand_use(self.owner, node);
        let Some((_, member)) =
            expected.and_then(|expected| crate::brackets::one_member(written, expected))
        else {
            return;
        };
        let parameters = (self.generics.iter())
            .filter_map(|generic| match &generic.kind {
                GenericKind::Value(ty) => Some((generic.at, ty.clone())),
                _ => None,
            })
            .collect();
        self.set_blocks.push(super::SetBlock {
            owner: self.owner,
            used: node,
            report,
            told,
            branch: None,
            place: place.to_string(),
            member: member.clone(),
            parameters,
        });
    }

    /// EXPR-9: warns of each set and dictionary that `node`, an argument for a
    /// place of type `expected`, writes in brackets.
    fn warn_brackets(&mut self, node: Use, expected: Option<&Type>) {
        let used = (self.owner, node);
        let found =
            self.constant_scope(|scope| crate::constant::bracket_warnings(used, expected, scope));
        for warning in found {
            self.diagnostics.defer_warning(warning);
        }
    }

    /// EXPR-5, GEN-13a: the type for which a generic value parameter of
    /// this declaration, passed on as `read`, is no value of `expected`:
    /// that of its mark, or one its `requires` states (GEN-13b). A slot
    /// of a type this pass does not read alone, a signature read before
    /// the `requires`, what the `requires` says of a type, and whether one
    /// struct inherits from another (TYPE-3) are for the typing pass
    /// (`values/requirements/forwarded.rs`).
    fn misforwarded(&self, read: &Typed, expected: &Type) -> Option<Type> {
        let ConstantValue::Parameter { at, .. } = &read.value else {
            return None;
        };
        let generic = self.generics.iter().find(|generic| generic.at == *at)?;
        let stated = generic.stated_types.as_deref().unwrap_or_default();
        let own: Vec<Location> = self.generics.iter().map(|generic| generic.at).collect();
        unforwarded(read.ty(), stated, expected, &own)
            .filter(|ty| !awaits_parents(ty, expected))
            .cloned()
    }

    /// GEN-3c: a bare type has only value parameters. Collect the two
    /// possible directions of each positive equality, and each positive `any`
    /// over a struct's fields ([`Self::field_equality`]), leaving negations
    /// and disjunctions for the ordinary requirement check.
    fn bare_equalities(
        &self,
        target: Id,
        own: &[Location],
        types: &[Option<Type>],
    ) -> BareEqualities {
        let mut offers = BareEqualities {
            generics: Vec::new(),
            values: Vec::new(),
            fields: Vec::new(),
        };
        let Some((owner, body)) = self.body_of(target) else {
            return offers;
        };
        let forms = generic_forms(body);
        let slots = own.iter().zip(&forms).zip(types);
        offers.generics = slots
            .map(|((at, (_, name, _)), ty)| GenericParameter {
                name: name.text.to_string(),
                at: *at,
                kind: GenericKind::Value(ty.clone().unwrap_or(Type::Unknown)),
                inferred_list_size: false,
                stated_types: None,
                result_only: false,
                keyed_by_name: false,
            })
            .collect();
        let mut pending: Vec<_> = body.root(Slot::Requires).into_iter().collect();
        let index = |at| own.iter().position(|&place| place == at);
        let scope = Scope {
            program: self.program,
            file: own[0].file,
            parameter: &|at| types[index(at)?].clone(),
            arguments: &[],
            type_packs: &[],
            present: &[],
            constants: &self.constants,
        };
        // GEN-10b: with no sibling conjunct, the first field that fits an
        // `any` decides it.
        let alone = pending.first().copied();
        while let Some(node) = pending.pop() {
            let (predicate, inputs) = match body.term(walk::ungrouped(body, node).term) {
                Term::Apply {
                    head: Head::Primitive(Primitive::Predicate(predicate)),
                    inputs,
                } => (predicate, inputs),
                Term::Iterate {
                    collect: CollectionMode::Any,
                    domain,
                    binders,
                    body: test,
                    ..
                } => {
                    if let Some(name) = binders.first().and_then(|binder| binder.name.as_ref()) {
                        let bound = Location::new(own[0].file, name.span);
                        offers.fields.extend(self.field_equality(
                            (owner, body),
                            (*domain, bound, *test),
                            alone == Some(node),
                        ));
                    }
                    continue;
                }
                _ => continue,
            };
            let [left, right] = inputs.as_slice() else {
                continue;
            };
            let (left, right) = (left.value, right.value);
            if *predicate == Predicate::And {
                pending.extend([right, left]);
            } else if *predicate == Predicate::Equal {
                for (slot, other) in [(left, right), (right, left)] {
                    let slot = walk::ungrouped(body, slot);
                    if let Some(Binding::Local { at, .. }) = self.program.binding_of(owner, slot)
                        && let Some(i) = index(*at)
                        && let Ok(value) =
                            crate::constant::read((owner, other), types[i].as_ref(), &scope)
                    {
                        let text = walk::text(body, other);
                        offers.values.push(ValueEquality {
                            slot: i,
                            offer: Constant { text, value },
                            used: other,
                            names: crate::constant::generic_reads(self.program, (owner, other))
                                .filter_map(index)
                                .collect(),
                        });
                    }
                }
            }
        }
        offers
    }

    /// GEN-10b, GEN-2d.2: a positive
    /// `any T in field_types(Row) { T == list<i64, N> }`, read for what it
    /// binds for a bare struct ([`FieldEquality`]). The quantifier is given
    /// as what it ranges over, where its name is bound and its body.
    /// `first` says that it is the whole `requires`. `None` where this pass
    /// cannot tell: a `Row` with parameters or parents.
    fn field_equality(
        &self,
        (owner, body): (OwnerId, &OwnerBody),
        (domain, bound, test): (Use, Location, Use),
        first: bool,
    ) -> Option<FieldEquality> {
        let pattern = self.field_pattern((owner, body), (bound, test))?;
        let id = self.viewed_struct((owner, body), domain)?;
        let (row_owner, row) = self.body_of(id)?;
        let inherits = (row.roots.iter()).any(|(slot, _)| matches!(slot, Slot::Base(_)));
        if inherits || !row.declaration.generics.is_empty() {
            return None;
        }
        let unit = &self.program.modules[id.0];
        let file = unit.files[unit.declarations[id.1].file].file;
        let members = row.declaration.members.iter();
        let mut fields = Vec::new();
        for field in members.filter(|member| member.policy == Policy::Field) {
            let written = written_type(row, field.annotation);
            let read = written.and_then(|written| {
                crate::constant::written_type(
                    (row_owner, row, written),
                    self.program,
                    file,
                    &self.constants,
                )
            });
            // A declared type is none of the built-in forms, whatever its
            // arguments are.
            let declared = written.is_some_and(|written| {
                matches!(
                    row.term(walk::own(row, written).term),
                    Term::Ref(NameKey::Lexical(_))
                        | Term::Apply {
                            head: Head::Primitive(Primitive::Specialize),
                            ..
                        }
                )
            });
            if read.is_none()
                && declared
                && !matches!(pattern, Type::Named { .. } | Type::Parameter { .. })
            {
                continue;
            }
            fields.push(read);
        }
        Some(FieldEquality {
            pattern,
            fields,
            first,
        })
    }

    /// GEN-10b: the type that `test`, the body of a quantifier, equates with
    /// the name bound at `bound`: the `list<i64, N>` of `T == list<i64, N>`.
    fn field_pattern(
        &self,
        (owner, body): (OwnerId, &OwnerBody),
        (bound, test): (Location, Use),
    ) -> Option<Type> {
        let Term::Apply {
            head: Head::Primitive(Primitive::Predicate(Predicate::Equal)),
            inputs,
        } = body.term(walk::ungrouped(body, test).term)
        else {
            return None;
        };
        let [left, right] = inputs.as_slice() else {
            return None;
        };
        let (left, right) = (
            walk::ungrouped(body, left.value),
            walk::ungrouped(body, right.value),
        );
        let named = |used: Use| {
            matches!(
                self.program.binding_of(owner, used),
                Some(Binding::Local { at, .. }) if *at == bound
            )
        };
        let other = match (named(left), named(right)) {
            (true, false) => right,
            (false, true) => left,
            _ => return None,
        };
        crate::constant::written_type(
            (owner, body, other),
            self.program,
            bound.file,
            &self.constants,
        )
    }

    /// GEN-10: the struct whose fields `domain`, written as
    /// `field_types(Row)`, ranges over.
    fn viewed_struct(&self, (owner, body): (OwnerId, &OwnerBody), domain: Use) -> Option<Id> {
        let Term::Apply {
            head: Head::Callable(view),
            inputs,
        } = body.term(walk::ungrouped(body, domain).term)
        else {
            return None;
        };
        // UNIT-10: a name the program binds is that declaration's call.
        if walk::text(body, *view) != crate::FIELD_TYPES
            || self.program.binding_of(owner, *view).is_some()
        {
            return None;
        }
        let [subject] = inputs.as_slice() else {
            return None;
        };
        let subject = walk::ungrouped(body, subject.value);
        let Binding::Declarations {
            module,
            declarations,
        } = self.program.binding_of(owner, subject)?
        else {
            return None;
        };
        let unit = &self.program.modules[*module];
        declarations
            .iter()
            .find(|&&index| unit.declarations[index].kind == DeclarationKind::Struct)
            .map(|&index| (*module, index))
    }

    /// The default of every generic parameter of `declaration` of
    /// `module`, as the arguments of an application that supplies none:
    /// `Some` only where it has generic parameters and each is a value
    /// with a default (GEN-2). Each is read as a value of its
    /// parameter's type, in the file the declaration is written in. One
    /// that fails for what another one takes is reported at the
    /// application, `name` (GEN-2d, GEN-8c).
    fn defaults_of(&mut self, (module, index): Id, name: &TokenSite) -> Option<Vec<Argument>> {
        let declaration = &self.program.modules[module].declarations[index];
        let (owner, body) = self.body_of((module, index))?;
        let forms = generic_forms(body);
        if forms.is_empty() {
            return None;
        }
        let file = self.program.modules[module].files[declaration.file].file;
        let types = self.parameter_types((module, index));
        // Where each parameter is declared: what a default that names one
        // is bound to.
        let own: Vec<Location> = forms
            .iter()
            .map(|(_, name, _)| Location::new(file, name.span))
            .collect();
        // GEN-2d.8, TST-1: a default has the value its declaration gives it,
        // whoever names the struct.
        let declaring = &self.program.modules[module];
        let view = crate::TestCandidateScope::of(self.program, declaring, declaration.test_only);
        let apart = self.constants.apart_in(view);
        let constants = apart.as_ref().unwrap_or(&self.constants);
        let at_name = self.at(name.span);
        // GEN-2d, items 7 and 8: a default that another parameter decides is
        // judged at the application, and any other where it is declared
        // (`signatures`).
        let by_application = |default: Use| {
            crate::constant_terms::names_generic_parameter(self.program, (owner, default))
        };
        let waiting = |default: Use| {
            let applied_at = by_application(default).then_some(at_name);
            waiting_value(self.program, (owner, default), applied_at)
        };
        let mut defaults = Vec::new();
        for (position, (parameter, _, form)) in forms.iter().enumerate() {
            let default = match form {
                Form::Value => default_of(body, parameter)?,
                Form::Plain | Form::Pack(..) => return None,
            };
            defaults.push(self.read_bare_default(
                (owner, default, file),
                (position, &types, &own),
                constants,
                at_name,
            ));
        }
        // GEN-2d, GEN-8: as at a call, a default may name a later
        // parameter. A cycle leaves the dependent slots unresolved.
        let mut arguments = vec![None; forms.len()];
        // GEN-2d.2–4: close equalities before any defaults, then again
        // after all reachable defaults have been taken together.
        let offers = self.bare_equalities((module, index), &own, &types);
        let source = (self.program, owner);
        offers.bind(source, &mut arguments);
        let mut taken = vec![false; forms.len()];
        let resolve = |position: usize, arguments: &[Option<Argument>]| {
            let (default, value, dependencies) = &defaults[position];
            if dependencies.iter().any(|&index| arguments[index].is_none()) {
                return None;
            }
            let given = |at| bare_value(&own, arguments, at);
            let text = walk::text(body, *default);
            // GEN-2d, OPS-12: what names one that waits is read after it.
            if names_waiting(dependencies, arguments) {
                let value = waiting(*default);
                return Some(Argument::Constant(Constant { text, value }));
            }
            let rejected =
                |why: NoDefault| why.report((&forms[position].1.text, &text), "type", at_name);
            let known = (self.program, constants);
            let value =
                if let Some(why) = crate::constant::default_failure(value, &given, known, None) {
                    self.diagnostics.emit(rejected(why));
                    ConstantValue::Unknown
                } else {
                    value.substituted(&given)
                };
            // LEX-12, GEN-2d, item 7.
            let value = if !crate::constant::worked_out(&value)
                && !crate::constant::has_deferred_type_query(&value)
                && constants.reads_left_out(self.program, (owner, *default))
            {
                if by_application(*default) {
                    self.diagnostics.emit(rejected(NoDefault::LeftOut));
                }
                ConstantValue::Unknown
            } else {
                value
            };
            taken[position] = true;
            Some(Argument::Constant(Constant { text, value }))
        };
        crate::constant_terms::take_defaults(&mut arguments, resolve, |found| {
            offers.bind(source, found)
        });
        if arguments.iter().any(Option::is_none) {
            self.diagnostics.emit(error(
                Category::Type,
                codes::GENERIC_UNRESOLVED,
                self.at(name.span),
                format!("the defaults of `{}` form a cycle", name.text),
                "GEN-8",
            ));
            // ERR-9: the arity is correct. Recover as for missing arguments.
            return Some(Vec::new());
        }
        // GEN-2d.8, TST-1: two struct constants are compared once the fields
        // are read, and with the candidates that the declaration sees. Where the
        // reader sees others, such a default waits with the arguments in it.
        if apart.is_some() {
            for ((argument, at), _) in
                (arguments.iter_mut().zip(&own).zip(taken)).filter(|(_, taken)| *taken)
            {
                if let Some(Argument::Constant(constant)) = argument
                    && crate::constant::holds_comparison(&constant.value)
                    && !crate::constant::has_deferred_type_query(&constant.value)
                {
                    // Its comparison reports nothing, so no place is kept.
                    let waiting = ConstantValue::DeferredDefaultQuery {
                        at: *at,
                        applied_at: None,
                    };
                    let value = std::mem::replace(&mut constant.value, waiting);
                    self.program.keep_bare_default(*at, owner, value);
                }
            }
        }
        arguments.into_iter().collect()
    }

    /// Reads one bare generic value parameter default and collects the earlier
    /// or later parameter indices it depends on (GEN-2d, GEN-8c).
    fn read_bare_default(
        &self,
        (owner, default, file): (OwnerId, Use, hgl_source::FileId),
        (position, types, own): (usize, &[Option<Type>], &[Location]),
        constants: &crate::constant::Constants,
        at_name: Location,
    ) -> (Use, ConstantValue, Vec<usize>) {
        let expected = types
            .get(position)
            .cloned()
            .flatten()
            .filter(|ty| !matches!(ty, Type::Parameter { .. }));
        let read = {
            let scope = Scope {
                program: self.program,
                file,
                parameter: &|at| types.get(own.iter().position(|own| *own == at)?)?.clone(),
                arguments: &[],
                type_packs: &[],
                present: &[],
                constants,
            };
            let used = (owner, default);
            match crate::constant::read(used, expected.as_ref(), &scope) {
                // GEN-2d.8, GEN-8c: a default that a value function or an
                // `if` computes has one value, as an argument written so has.
                Err(Fault::NotConstant) => {
                    crate::constant::computed(used, expected.as_ref(), &scope).and_then(|read| {
                        crate::constant::fit(read, expected.as_ref(), self.program)
                    })
                }
                read => read,
            }
        };
        // What is wrong with a default is reported where it is
        // written (`signatures`), and says nothing more (ERR-9).
        let value = match read {
            Ok(value) if crate::constant::has_deferred_type_query(&value) => {
                let applied_at =
                    crate::constant_terms::names_generic_parameter(self.program, (owner, default))
                        .then_some(at_name);
                waiting_value(self.program, (owner, default), applied_at)
            }
            Ok(value) => value,
            Err(Fault::NotConstant) => ConstantValue::Unevaluated,
            Err(_) => ConstantValue::Unknown,
        };
        // One that waits does not hold the parameters it names.
        let waits = crate::constant::has_deferred_type_query(&value);
        let written: Vec<_> = (waits.then_some((owner, default)).into_iter())
            .flat_map(|used| crate::constant::generic_reads(self.program, used))
            .collect();
        let dependencies: Vec<_> = own
            .iter()
            .enumerate()
            .filter_map(|(index, at)| {
                (value.names_one_of(&[*at]) || written.contains(at)).then_some(index)
            })
            .collect();
        (default, value, dependencies)
    }

    /// The type each generic parameter of `target` is declared with, as
    /// far as it is read before the program's types are
    /// ([`crate::constant::written_type`]): `None` for a type parameter
    /// and a pack, and for a value parameter of a type not read so.
    fn parameter_types(&self, (module, index): Id) -> Vec<Option<Type>> {
        let declaration = &self.program.modules[module].declarations[index];
        let file = self.program.modules[module].files[declaration.file].file;
        let Some((owner, body)) = self.body_of((module, index)) else {
            return Vec::new();
        };
        generic_forms(body)
            .iter()
            .map(|(parameter, _, form)| match form {
                Form::Value => written_type(body, parameter.annotation).and_then(|written| {
                    crate::constant::written_type(
                        (owner, body, written),
                        self.program,
                        file,
                        &self.constants,
                    )
                }),
                Form::Plain | Form::Pack(..) => None,
            })
            .collect()
    }

    /// Whether a type can be the value of the value parameter at `slot` of
    /// `target` (TYPE-18), by the form its type is written in; `None` for
    /// another parameter, and where the form does not tell.
    fn slot_admits(&self, (module, index): Id, slot: usize) -> Option<bool> {
        let (owner, body) = self.body_of((module, index))?;
        let (parameter, _, Form::Value) = generic_forms(body).into_iter().nth(slot)? else {
            return None;
        };
        let written = written_type(body, parameter.annotation)?;
        let declaration = &self.program.modules[module].declarations[index];
        self.written_admits(
            (owner, body, written),
            declaration.at.file,
            DescriptorUse::Destination,
        )
    }

    /// The generic parameters of `target`, by where each is declared.
    fn parameter_places(&self, (module, index): Id) -> Vec<Location> {
        let declaration = &self.program.modules[module].declarations[index];
        let file = self.program.modules[module].files[declaration.file].file;
        let Some((_, body)) = self.body_of((module, index)) else {
            return Vec::new();
        };
        generic_forms(body)
            .iter()
            .map(|(_, name, _)| Location::new(file, name.span))
            .collect()
    }
}
