//! Resolves named types and reads generic arguments and constants.

use hgl_diagnostics::{Category, Location};

use crate::body::terms::{CollectionMode, Head, IterationKind, Primitive, Term};
use crate::body::walk;
use crate::body::{TokenSite, Use, WrittenForm};
use crate::constant::{Fault, Scope, Typed};
use crate::declared::substitute_within;
use crate::program::{Binding, Declaration, DeclarationKind, LocalKind};
use crate::types::{Argument, Constant, ConstantValue, GenericKind, NamedKind, Type, WrittenType};
use crate::{codes, error};

use super::declarations::{Form, Kind, generic_forms};
use super::scan::{GenericList, generic_list};
use super::{Holds, Id, Position, Reader, default_of, type_position, written_type};

/// `1 argument`, `2 arguments`.
fn arguments(count: u64) -> String {
    match count {
        1 => "1 argument".to_string(),
        count => format!("{count} arguments"),
    }
}

/// The parameter a position names (GEN-10): among the fixed
/// parameters, or, at and past a pack's place, the pack's, which
/// takes every argument from its place on. `None` where the position
/// is past the parameters and there is no pack.
fn parameter_at(
    parameters: &[(String, Kind)],
    pack_at: Option<usize>,
    at: u64,
) -> Option<&(String, Kind)> {
    if let Some(pack) = pack_at
        && at >= pack as u64
    {
        return parameters.get(pack);
    }
    usize::try_from(at).ok().and_then(|at| parameters.get(at))
}

/// Where every place a preceding pack may leave for the next
/// argument is a type slot, the parameter at the fewest place to
/// name in a report: a type parameter's or the pack's. `None` where
/// some place is a value parameter or none (GEN-14).
fn all_type_slots(
    parameters: &[(String, Kind)],
    pack_at: Option<usize>,
    fewest: u64,
    most: Option<u64>,
) -> Option<&(String, Kind)> {
    let named = parameter_at(parameters, pack_at, fewest)?;
    if !matches!(named.1, Kind::Type | Kind::Pack) {
        return None;
    }
    // The first position that is the pack's or past the parameters.
    let fixed_end = pack_at.unwrap_or(parameters.len()) as u64;
    match most {
        Some(most) => {
            // A place past the fixed parameters with no pack is none.
            if most >= fixed_end && pack_at.is_none() {
                return None;
            }
            // The fixed parameters the places cover must all be type
            // slots too; from the pack on they are.
            let upto = most.min(fixed_end.saturating_sub(1));
            let mut at = fewest.saturating_add(1);
            while at <= upto {
                let index = usize::try_from(at).unwrap_or(usize::MAX);
                if !matches!(parameters[index].1, Kind::Type | Kind::Pack) {
                    return None;
                }
                at = at.saturating_add(1);
            }
        }
        // No limit: with no pack, some place past the parameters is
        // none.
        None if pack_at.is_none() => return None,
        // Otherwise every fixed parameter from the fewest on must be
        // a type slot.
        None => {
            let from = usize::try_from(fewest).unwrap_or(usize::MAX);
            for (_, kind) in parameters.iter().skip(from) {
                if !matches!(*kind, Kind::Type | Kind::Pack) {
                    return None;
                }
            }
        }
    }
    Some(named)
}

/// Where every place a preceding pack may leave for the next
/// argument is a value parameter, the parameter at the fewest place
/// to name in a report. `None` where some place is a type slot, the
/// pack's, or none (GEN-14).
fn all_value_slots(
    parameters: &[(String, Kind)],
    pack_at: Option<usize>,
    fewest: u64,
    most: Option<u64>,
) -> Option<&(String, Kind)> {
    // A value slot is one of the fixed parameters before the pack.
    let most = most?;
    let fixed_end = pack_at.unwrap_or(parameters.len()) as u64;
    if most >= fixed_end {
        return None;
    }
    let named = parameter_at(parameters, pack_at, fewest)?;
    if named.1 != Kind::Value {
        return None;
    }
    let mut at = fewest.saturating_add(1);
    while at <= most {
        let index = usize::try_from(at).unwrap_or(usize::MAX);
        if parameters[index].1 != Kind::Value {
            return None;
        }
        at = at.saturating_add(1);
    }
    Some(named)
}

/// True when `ty` mentions `target` as either a type parameter or a
/// value parameter inside a size or generic argument (GEN-8, GEN-13).
fn type_mentions_location(ty: &Type, target: Location) -> bool {
    ty.any_part(
        &|part| matches!(part, Type::Parameter { at, .. } if *at == target),
        &|constant| constant.value.names_one_of(&[target]),
    )
}

/// Substitutes every already-resolved generic argument in `bound` into a
/// value parameter's declared type `ty` (GEN-8, GEN-13). Holes (`_`) and
/// unresolved arguments stay unmapped so open parameters remain open.
fn substitute_expected(ty: &Type, places: &[Location], bound: &[Option<Argument>]) -> Option<Type> {
    let map: Vec<(Location, &Argument)> = places
        .iter()
        .zip(bound)
        .filter_map(|(&place, given)| {
            let argument = given.as_ref()?;
            match argument {
                Argument::Type(Type::Unknown) | Argument::NoResult => None,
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
    let substituted = if map.is_empty() {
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
                self.arguments(&list, Position::ARGUMENT, None, None, false);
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
            for report in reports {
                if !self.diagnostics.as_slice().contains(report) {
                    self.diagnostics.emit(report.clone());
                }
            }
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
        // Where an ordinary value type is required, the arguments of a
        // generic type are held to it too: a `Box<atomic<Quote>>` is no
        // more an ordinary value than a `list<atomic<Quote>>` is.
        let arguments = list.as_ref().map_or(Vec::new(), |list| {
            self.arguments(
                list,
                Position {
                    value: position.value,
                    ..Position::ARGUMENT
                },
                target,
                None,
                false,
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
                // A parameter among a constraint's operands that is no
                // const option (see `names_an_option`): the report says
                // what a constraint may name.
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
                // GEN-2: "Where an application supplies none, a generic
                // value parameter that nothing says anything of takes
                // its default". A type position infers nothing, so a
                // type named bare is the type with every default, where
                // every parameter has one.
                let defaults = (list.is_none() && !position.bare)
                    .then(|| self.defaults_of((*module, index), node))
                    .flatten();
                let arguments = match defaults {
                    Some(defaults) => defaults,
                    None => {
                        self.argument_count(name, (*module, index), list.as_ref(), position);
                        arguments
                    }
                };
                let ty = Type::Named {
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
    /// operands, where a const option may stand and this one is none.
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
            // GEN-3: "It cannot inspect temporal values". GEN-6: a
            // candidate compares "a const option" with constants.
            report = report.with_note(
                "a constraint compares a `const` option with constants with `==` or `in`, \
                 and reads no other parameter (GEN-3, GEN-6)",
            );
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
        &mut self,
        name: &TokenSite,
        target: Id,
        list: Option<&GenericList>,
        position: Position,
    ) {
        let declaration: &Declaration = &self.program.modules[target.0].declarations[target.1];
        // How many the type declares: its fixed parameters, and what a
        // pack among them may add (GEN-10).
        let mut fixed: u64 = 0;
        let mut pack = None;
        let forms = self
            .body_of(target)
            .map(|(_, body)| generic_forms(body))
            .unwrap_or_default();
        for (_, _, form) in &forms {
            match form {
                Form::Pack(minimum, maximum) => pack = Some((*minimum, *maximum)),
                Form::Plain | Form::Value => fixed += 1,
            }
        }
        // A cardinality may be any integer literal, so the sums are
        // taken with care. `saturating_add` stops at the largest `u64`
        // where a sum would pass it; `checked_add` gives `None`, which
        // here is no limit.
        let fewest = fixed.saturating_add(pack.map_or(0, |(minimum, _)| minimum));
        // `None`: no limit.
        let most = match pack {
            None => Some(fixed),
            Some((_, maximum)) => maximum.and_then(|maximum| fixed.checked_add(maximum)),
        };
        let takes = match most {
            Some(most) if most == fewest => arguments(fewest),
            Some(most) => format!("from {fewest} to {most} arguments"),
            None => format!("at least {}", arguments(fewest)),
        };

        let problem = match list {
            // A type that needs none may be named bare.
            None if fewest == 0 || position.bare => return,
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
                // GEN-10d, condition 4: expansions of one pack give as many
                // types each, so `...list<Ts>, ...Ts` gives twice its length.
                let mut fixed: u64 = 0;
                let mut spread: Vec<(Location, (u64, Option<u64>), u64)> = Vec::new();
                for argument in list
                    .entries
                    .iter()
                    .copied()
                    // ERR-9: recovery tokens occupy no GEN-8 slot.
                    .filter(|argument| self.form(*argument) != WrittenForm::Error)
                {
                    let source = self.pack_source(argument);
                    match source {
                        Some((pack, bounds)) => {
                            match spread.iter_mut().find(|(at, ..)| *at == pack) {
                                Some((_, _, times)) => *times += 1,
                                None => spread.push((pack, bounds, 1)),
                            }
                        }
                        None => fixed += 1,
                    }
                    let (minimum, maximum) = source.map_or((1, Some(1)), |(_, bounds)| bounds);
                    given_fewest = given_fewest.saturating_add(minimum);
                    // `zip` gives `None`, no limit, when either has
                    // none; a sum past the largest `u64` is no limit
                    // either.
                    given_most = given_most
                        .zip(maximum)
                        .and_then(|(most, more)| most.checked_add(more));
                }
                // Rejected only when no length the packs may have fits.
                // Whether the length a pack is resolved to fits is for
                // the pass that resolves it.
                let too_many = most.is_some_and(|most| given_fewest > most);
                let too_few = given_most.is_some_and(|given_most| given_most < fewest);
                // One pack spread more than once: no length of it may give
                // a count the struct takes.
                let unfitting = match spread.as_slice() {
                    [(_, (least, greatest), times)] if *times > 1 => {
                        !fits_some_length(fixed, *times, (*least, *greatest), (fewest, most))
                    }
                    _ => false,
                };
                if unfitting && !too_many && !too_few {
                    let times = spread[0].2;
                    let given = if fixed == 0 {
                        format!("{times} for each type of one pack are")
                    } else {
                        format!("{fixed} and {times} for each type of one pack are")
                    };
                    let problem =
                        format!("`{}` takes {takes}, and {given} given", declaration.name);
                    self.diagnostics.emit(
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
        self.diagnostics.emit(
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

    /// How many types a generic argument passes on when it names a type
    /// pack of the declaration being read: the fewest and the most
    /// (GEN-10). `None` for any other argument, which is one.
    fn pack_bounds(&self, argument: Use) -> Option<(u64, Option<u64>)> {
        self.pack_source(argument).map(|(_, bounds)| bounds)
    }

    /// [`Reader::pack_bounds`], with the pack the argument spreads.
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
                GenericKind::Pack { minimum, maximum } => Some((at, (minimum, maximum))),
                _ => None,
            })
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
    pub(super) fn arguments(
        &mut self,
        list: &GenericList,
        position: Position,
        target: Option<Id>,
        values_of: Option<Id>,
        defer_contextual: bool,
    ) -> Vec<Argument> {
        // The name and kind of each written generic parameter of the target.
        // GEN-8: a callable's named pack (`...{Fields}`) takes no written
        // generic arguments, so it is omitted from the positional parameter list.
        let (target_name, parameters): (String, Vec<(String, Kind)>) = match target {
            Some((module, index)) => {
                let declaration = &self.program.modules[module].declarations[index];
                let kinds = self.kinds.get(&(module, index));
                let declared = self.body_of((module, index)).map(|(_, body)| body);
                let named_packs = declared
                    .map(super::scan::named_pack_names)
                    .unwrap_or_default();
                let parameters = declared
                    .map(generic_forms)
                    .unwrap_or_default()
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, name, form))| {
                        !(matches!(form, Form::Pack(..))
                            && named_packs.iter().any(|named| *named == *name.text))
                    })
                    .map(|(position, (_, name, _))| {
                        let kind = kinds
                            .and_then(|kinds| kinds.get(position))
                            .copied()
                            .unwrap_or(Kind::Unknown);
                        (name.text.to_string(), kind)
                    })
                    .collect();
                (declaration.name.clone(), parameters)
            }
            None => (String::new(), Vec::new()),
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
        let mut arguments = Vec::new();
        // Bound generic arguments indexed by target parameter position, so
        // dependent value types (`list<T>`, `list<T, N>`, `<const V: T, T>`)
        // can substitute resolved earlier and later arguments (GEN-8, GEN-13).
        let mut bound: Vec<Option<Argument>> = vec![None; places.len()];
        let mut deferred: Vec<DeferredConstant> = Vec::new();
        // The parameter positions the next argument may land on,
        // after the packs before it: the fewest and the most, where
        // `None` most is no limit (GEN-10). A pack argument of an
        // exact length keeps one place; one whose length is a range
        // widens the places. A position at or past a pack
        // parameter's is the pack's, which takes every argument from
        // its place on.
        let mut next_fewest: u64 = 0;
        let mut next_most: Option<u64> = Some(0);
        // The place of the target's pack parameter, when it has one.
        let pack_at = parameters.iter().position(|(_, kind)| *kind == Kind::Pack);
        for &argument in &list.entries {
            // ERR-9: recovery tokens occupy no GEN-8 slot.
            let kind = self.form(argument);
            if kind == WrittenForm::Error {
                continue;
            }
            // How many arguments this one stands for: one, or for the
            // name of a type pack as many as the pack holds, which is
            // at least a number and at most another, or no limit.
            let (at_least, at_most) = match self.pack_bounds(argument) {
                None => (1, Some(1)),
                Some((minimum, maximum)) => (minimum, maximum),
            };
            // The places this argument itself may land on, kept for
            // the checks below: after the advance they would be the
            // next argument's.
            let fewest = next_fewest;
            let most = next_most;
            // The packs before leave one place when their lengths are
            // all exact.
            let known_at = next_most.filter(|most| *most == next_fewest);
            // A pack that may hold nothing is given to no parameter for
            // certain.
            let parameter = if at_least > 0 {
                known_at.and_then(|at| parameter_at(&parameters, pack_at, at))
            } else {
                None
            };
            let type_slot = (at_least > 0)
                .then(|| all_type_slots(&parameters, pack_at, fewest, most))
                .flatten();
            let mut want = parameter.map_or(Kind::Unknown, |(_, kind)| *kind);
            // GEN-14, TYPE-18: the contextual descriptor spelling follows
            // a callable's declared slot too. Keep ordinary name lookup for
            // value and undetermined slots, including a constant named Type.
            if target.is_none()
                && known_at.is_some()
                && at_least > 0
                && self.named_type(argument)
                && (self.bare_named_type(argument)
                    && self
                        .name_of(argument)
                        .is_some_and(|name| &*name.text == "Type")
                    || self
                        .program
                        .contextual_type_reports_of(self.owner, argument)
                        .is_some())
                && let Some(kinds) = values_of.and_then(|id| self.kinds.get(&id))
            {
                want = kinds
                    .get(usize::try_from(next_fewest).unwrap_or(usize::MAX))
                    .or_else(|| kinds.last().filter(|kind| **kind == Kind::Pack))
                    .copied()
                    .unwrap_or(Kind::Unknown);
            }
            // Where every place the packs before leave for the
            // argument is of one kind, it is given to that kind of
            // parameter wherever it lands (GEN-14, GEN-10).
            if want == Kind::Unknown && at_least > 0 {
                if let Some((_, kind)) = type_slot {
                    want = *kind;
                } else if let Some((_, kind)) = all_value_slots(&parameters, pack_at, fewest, most)
                {
                    want = *kind;
                }
            }
            // What a value given to this parameter is a value of
            // (EXPR-5), with what an earlier argument gave a type or value
            // parameter in place: the `T` of `S<T, const v: T>` and the
            // `list<T>` of `width<T, const Factors: list<T>>` (GEN-8, GEN-13).
            let at = if at_least > 0 { known_at } else { None };
            let at = at.and_then(|at| usize::try_from(at).ok());
            let raw_expected = at.and_then(|at| types.get(at).cloned().flatten());
            // When `target` is known (a struct application or `instantiate`),
            // defer a value argument whose declared type depends on a later or
            // still-deferred parameter in this `<...>` list so `<const V: T, T>`
            // and `<const Factors: list<T>, T>` check against the final type.
            let should_defer = |raw: &Option<Type>,
                                bound: &[Option<Argument>],
                                deferred: &[DeferredConstant],
                                current_slot: Option<usize>|
             -> bool {
                let Some(ty) = raw else {
                    return false;
                };
                if target.is_none() {
                    return false;
                }
                places.iter().enumerate().any(|(index, &place)| {
                    let pending = match current_slot {
                        Some(slot) => index > slot,
                        None => true,
                    } || deferred
                        .iter()
                        .any(|item| item.parameter_index == Some(index))
                        || (bound.get(index).is_some_and(Option::is_none)
                            && current_slot.is_none_or(|slot| index != slot));
                    pending && type_mentions_location(ty, place)
                })
            };
            let expected = raw_expected
                .as_ref()
                .and_then(|ty| substitute_expected(ty, &places, &bound));
            let place = at
                .and_then(|at| places.get(at))
                .and_then(|declared| {
                    let of = target.or(values_of)?;
                    let (_, body) = self.body_of(of)?;
                    generic_forms(body)
                        .into_iter()
                        .find(|(_, name, _)| name.span == declared.span)
                        .map(|(_, name, _)| name.text.to_string())
                })
                .map(|name| format!("`{name}` of `{values_name}`"));
            // A pack of several types fills as many places as it holds
            // at least. Each after the first is a type given to that
            // parameter too, and a value parameter among them takes
            // none (GEN-14).
            let covered = usize::try_from(at_least).unwrap_or(usize::MAX);
            let value_slot = parameters
                .iter()
                .skip(
                    usize::try_from(next_fewest)
                        .unwrap_or(usize::MAX)
                        .saturating_add(1),
                )
                .take(covered.saturating_sub(1))
                .take_while(|(_, kind)| *kind != Kind::Pack)
                .find(|(_, kind)| *kind == Kind::Value)
                .filter(|_| known_at.is_some());
            if let Some((name, _)) = value_slot {
                let message = format!(
                    "`{target_name}` takes a value for `{name}`, and `{}` passes on types",
                    self.text(argument)
                );
                self.argument_kind(argument, Some(message));
            }
            // The argument's length advances the places the next
            // argument may land on (GEN-10): an exact length by that
            // many, and a range to an interval. A pack parameter
            // takes every argument from its place on, and the places
            // at and past it are all the pack's.
            next_fewest = next_fewest.saturating_add(at_least);
            next_most = next_most
                .zip(at_most)
                .and_then(|(most, count)| most.checked_add(count));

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
                    self.value_in_type_slot(argument, &target_name, name);
                }
                if type_slot.is_none()
                    && should_defer(&raw_expected, &bound, &deferred, at)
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
                    arguments.push(Argument::Constant(self.constant(
                        argument,
                        expected.as_ref(),
                        place.as_deref(),
                    )));
                }
            } else if let Some(found_name) = self.resolve_value_name(argument, want) {
                // The parser reads a lone name as a type. One that names
                // a value is a constant.
                match (found_name, type_slot) {
                    // GEN-14: a named constant is the wrong kind before
                    // it needs a value. Keep the failed argument open for
                    // error recovery.
                    (ValueNameKind::Constant(_), Some((name, _))) => {
                        self.value_in_type_slot(argument, &target_name, name);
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
                    (ValueNameKind::Constant(text), None) => {
                        if should_defer(&raw_expected, &bound, &deferred, at)
                            && let Some(raw_type) = raw_expected
                        {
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
                let position = match want {
                    // Where a type goes, a type pack may be passed on.
                    // What the place around the type asks of an
                    // ordinary value is asked of its arguments too.
                    Kind::Type | Kind::Pack => Position {
                        value: position.value,
                        ..Position::PACK
                    },
                    Kind::Value | Kind::Unknown => position,
                };
                // A lone name given to a parameter of the target whose
                // kind nothing has settled says nothing of what the
                // name is (GEN-13).
                let unsettled = parameter.is_some() && want == Kind::Unknown;
                let before = std::mem::replace(&mut self.unsettled_target, unsettled);
                let ty = self.type_argument(argument, position);
                self.unsettled_target = before;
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
                let value_slot = is_type
                    .then(|| {
                        parameter
                            .filter(|(_, kind)| *kind == Kind::Value)
                            .or_else(|| {
                                (at_least > 0)
                                    .then(|| all_value_slots(&parameters, pack_at, fewest, most))
                                    .flatten()
                            })
                    })
                    .flatten();
                if let Some((name, _)) = value_slot {
                    self.argument_kind(
                        argument,
                        Some(format!(
                            "`{target_name}` takes a value for `{name}`, and `{}` is a type",
                            self.text(argument)
                        )),
                    );
                }
                arguments.push(Argument::Type(ty));
            }
            if let Some(slot) = at
                && slot < bound.len()
            {
                bound[slot] = arguments.get(argument_index).cloned();
            }
        }
        // GEN-8, GEN-13: resolve deferred dependent value arguments once
        // every parameter in the same `<...>` list has been read.
        if !deferred.is_empty() {
            let mut pending = deferred;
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
                    self.evaluate_deferred_constant(item, &places, &mut bound, &mut arguments);
                    progressed = true;
                }
                if next.is_empty() || !progressed {
                    for item in next {
                        self.evaluate_deferred_constant(item, &places, &mut bound, &mut arguments);
                    }
                    break;
                }
                pending = next;
            }
        }
        arguments
    }

    /// Evaluates one deferred dependent value argument using all currently
    /// resolved arguments in `bound` (GEN-8, GEN-13, EXPR-5).
    fn evaluate_deferred_constant(
        &mut self,
        item: DeferredConstant,
        places: &[Location],
        bound: &mut [Option<Argument>],
        arguments: &mut [Argument],
    ) {
        let expected = substitute_expected(&item.raw_type, places, bound);
        let evaluated = match item.value_name {
            Some(text) => {
                let read = self.typed_constant(item.node, expected.as_ref());
                let value = self
                    .held(item.node, read, expected.as_ref(), item.place.as_deref())
                    .value;
                Constant { text, value }
            }
            None => self.constant(item.node, expected.as_ref(), item.place.as_deref()),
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

    fn argument_kind(&mut self, argument: Use, message: Option<String>) {
        if let Some(message) = message {
            self.diagnostics.emit(error(
                Category::Type,
                codes::GENERIC_ARGUMENT_KIND,
                self.location(argument),
                message,
                "GEN-14",
            ));
        }
    }

    /// Reports a value that can only land in type slots (GEN-14).
    fn value_in_type_slot(&mut self, argument: Use, target: &str, parameter: &str) {
        self.argument_kind(
            argument,
            Some(format!(
                "`{target}` takes a type for `{parameter}`, and `{}` is a value",
                self.text(argument)
            )),
        );
    }

    /// Determines whether a lone `NamedType` names a value.
    ///
    /// GEN-14 checks constants and generic value parameters even where
    /// a type is required. TYPE-18 gives the contextual spelling `Type`
    /// its descriptor reading in those slots.
    fn resolve_value_name(&mut self, node: Use, want: Kind) -> Option<ValueNameKind> {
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
            Binding::Local { .. } if !type_required => {}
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

    /// The constant expression `node`, read as a value of `expected`,
    /// the type its place expects (EXPR-5); `None` where that is not
    /// known. `place` names the place for a report: `` `X` of `Box` ``.
    fn constant(&mut self, node: Use, expected: Option<&Type>, place: Option<&str>) -> Constant {
        let read = self.typed_constant(node, expected);
        let constant = self.held(node, read, expected, place);
        self.note_values_in(node);
        constant
    }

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
                        GenericKind::Plain | GenericKind::Value(Type::Unknown)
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
            constants: &self.constants,
        };
        read(&scope)
    }

    /// CTRL-12 and GEN-8: the first binding of an enclosing `for` can
    /// acquire a constant field name when the body types its iterable.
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
        let body = self.body();
        self.program.modules[module].declarations[declaration]
            .kind
            .binding_role()
            .is_some()
            && walk::references(body, node).any(|reference| {
                let Some(Binding::Local {
                    at,
                    kind: LocalKind::Iteration,
                }) = self.binding(reference)
                else {
                    return false;
                };
                // CTRL-12: check the first binding of each enclosing `for` statement.
                body.parents
                    .ancestors(node.term)
                    .filter_map(|part| match body.term(part.term) {
                        Term::Iterate {
                            kind: IterationKind::Each,
                            collect: CollectionMode::Nothing,
                            binders,
                            ..
                        } => binders.first()?.name.as_ref(),
                        _ => None,
                    })
                    .any(|name| self.at(name.span) == *at)
            })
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
            for report in reports {
                if !self.diagnostics.as_slice().contains(report) {
                    self.diagnostics.emit(report.clone());
                }
            }
        }
        let value = read.and_then(|read| crate::constant::fit(read, expected, self.program));
        let value = match value {
            // TYPE-18, GEN-8: a constant depending on `type(e)` cannot be
            // judged until declaration signatures, struct fields and body
            // locals are available. Defer it without losing operand errors.
            Ok(value) if crate::constant::has_deferred_type_query(&value) => {
                self.program.keep_query_source(self.owner, node);
                ConstantValue::DeferredTypeQuery(self.location(node))
            }
            // GEN-8: a generic value argument is "a compile-time
            // constant ... Any other rejects." One whose value this pass
            // does not work out cannot be told from another, and is
            // rejected as that.
            Ok(value) if place.is_some() && !crate::constant::worked_out(&value) => {
                if let Some(place) = place {
                    self.diagnostics.emit(error(
                        Category::Type,
                        codes::GENERIC_ARGUMENT_CONSTANT,
                        self.location(node),
                        format!(
                            "{place} is a generic value parameter, and this is no compile-time \
                             constant: this compiler does not work out its value"
                        ),
                        "GEN-8",
                    ));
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
            Err(Fault::NotConstant) if place.is_some() => {
                if let Some(place) = place {
                    self.diagnostics.emit(error(
                        Category::Type,
                        codes::GENERIC_ARGUMENT_CONSTANT,
                        self.location(node),
                        format!(
                            "{place} is a generic value parameter, and this is no compile-time \
                             constant: it is known only when the program runs"
                        ),
                        "GEN-8",
                    ));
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

    /// The default of every generic parameter of `declaration` of
    /// `module`, as the arguments of an application that supplies none:
    /// `Some` only where it has generic parameters and each is a value
    /// with a default (GEN-2). Each is read as a value of its
    /// parameter's type, in the file the declaration is written in. One
    /// that fails for what an earlier one takes is reported at the
    /// application, `node` (GEN-2d, GEN-8c).
    fn defaults_of(&mut self, (module, index): Id, node: Use) -> Option<Vec<Argument>> {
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
        let mut arguments = Vec::new();
        for (position, (parameter, _, form)) in forms.iter().enumerate() {
            let default = match form {
                Form::Value => default_of(body, parameter)?,
                Form::Plain | Form::Pack(..) => return None,
            };
            let expected = types
                .get(position)
                .cloned()
                .flatten()
                .filter(|ty| !matches!(ty, Type::Parameter { .. }));
            let read = {
                let scope = Scope {
                    program: self.program,
                    file,
                    parameter: &|_| None,
                    arguments: &[],
                    type_packs: &[],
                    constants: &self.constants,
                };
                crate::constant::read((owner, default), expected.as_ref(), &scope)
            };
            let at = Location::new(file, body.origin(walk::own(body, default).at).span);
            // What is wrong with a default is reported where it is
            // written (`signatures`), and says nothing more (ERR-9).
            let value = match read {
                Ok(value) if crate::constant::has_deferred_type_query(&value) => {
                    self.program.keep_query_source(owner, default);
                    ConstantValue::DeferredDefaultQuery(at)
                }
                Ok(value) => value,
                Err(Fault::NotConstant) => ConstantValue::Unevaluated,
                Err(_) => ConstantValue::Unknown,
            };
            // A default that names a parameter before its own is of the
            // value that one takes: `W2` of `struct W2<const A: i64 = 1,
            // const B: i64 = A>` is `W2<1, 1>`. One that names its own,
            // or one after it, gives it no value (GEN-8: "A call rejects
            // when it leaves a generic parameter unresolved"), and the
            // struct is written with too few arguments.
            let given = |at| {
                let before = own.iter().position(|own| *own == at)?;
                match arguments.get(before)? {
                    Argument::Constant(given) => Some(given.value.clone()),
                    Argument::Type(_) | Argument::NoResult => None,
                }
            };
            let value = if crate::constant::fails_when_given(&value, &given) {
                self.diagnostics.emit(error(
                    Category::Type,
                    codes::GENERIC_ARGUMENT_CONSTANT,
                    self.location(node),
                    format!(
                        "this leaves `{}` to its default, `{}`, which fails when it is evaluated \
                         for this type: an operation in it is out of its type's range, divides \
                         by zero or names no member of its enum",
                        forms[position].1.text,
                        walk::text(body, default)
                    ),
                    "GEN-8",
                ));
                ConstantValue::Unknown
            } else {
                value.substituted(&given)
            };
            if value.names_one_of(&own) {
                return None;
            }
            arguments.push(Argument::Constant(Constant {
                text: walk::text(body, default),
                value,
            }));
        }
        Some(arguments)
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

/// GEN-10d, condition 4: whether `fixed` arguments and `times` of each
/// type of a pack that holds from `least` to `greatest` may be a count
/// from `fewest` to `most`, for some length of the pack.
fn fits_some_length(
    fixed: u64,
    times: u64,
    (least, greatest): (u64, Option<u64>),
    (fewest, most): (u64, Option<u64>),
) -> bool {
    // The least length that reaches `fewest`.
    let needed = fewest.saturating_sub(fixed).div_ceil(times).max(least);
    if greatest.is_some_and(|greatest| needed > greatest) {
        return false;
    }
    most.is_none_or(|most| fixed.saturating_add(times.saturating_mul(needed)) <= most)
}
