//! The field that a false `requires` is false of (GEN-3, GEN-10f, GEN-10g).
//! Part of the `requires` checks ([`super`]): it is looked for only as the
//! report of a rejected call is written, so a call that is accepted pays
//! nothing for it.
//!
//! In `each T in field_types(R) { ... }` it is the first field, in the view's
//! order, whose body is false. Where the body is a named operator requirement
//! of the field's type, the path goes on through the one candidate that takes
//! that type: `Fill.legs[].zone`. It ends at a type that none or several take.

use super::solving::{RED_ZONE, STACK_GROWTH};
use super::*;
use crate::substitution::infer;
use crate::types::NamedKind;
use crate::values::requirement_solver::REQUIRING;

/// Where a part of the type that the call gives stands in it.
#[derive(Clone, PartialEq)]
struct Spot {
    /// `Fill.legs[]`.
    path: String,
    /// Whether it is all that the call gives, which is no field.
    whole: bool,
    /// The type that is there, which the report gives.
    ty: Type,
}

/// A part of the type that the call gives, as a condition asks of it.
struct Place {
    at: Spot,
    /// The type that the condition is asked of: `f64?` for the operand `T?` of
    /// a field that is an `f64`.
    ty: Type,
}

/// A declaration whose `requires` is looked into, with what it is given.
#[derive(Clone, Copy)]
struct Asked<'g> {
    owner: (usize, usize),
    /// One for each generic parameter.
    generics: &'g [Argument],
    packs: &'g [hir::TypePackArgument],
    /// Each type written in its parameters, and where what it stands for is.
    spots: &'g [(Type, Spot)],
}

/// What looking into a false condition comes to.
enum Found {
    /// The type it is false of.
    Field(Box<Place>),
    /// A requirement that is being looked into already, back through a field:
    /// it holds there (GEN-10g), so another field is why.
    Repeat,
}

/// A candidate on the way to where a search is.
struct Active {
    /// The operator it was reached by. None for what the call names.
    operator: Option<OperatorRef>,
    owner: (usize, usize),
    generics: Vec<Argument>,
    /// How many views of fields were open as it was reached.
    fields: usize,
}

/// The way to where a search is.
struct Search {
    active: Vec<Active>,
    /// How many views of fields are open.
    fields: usize,
}

/// The name that an `each` binds, and the field it stands for.
type Bound<'b> = Option<(&'b TokenSite, &'b Place)>;

/// The type of the value that `ty` holds: a requirement asks of the `V` of an
/// `atomic<V>` field (TYPE-12).
fn payload(ty: &Type) -> &Type {
    match ty {
        Type::Atomic(value) => value,
        other => other,
    }
}

/// `ty` as written, without the forms that leave it at the same place.
fn bare(ty: &Type) -> &Type {
    match ty {
        Type::Atomic(inner) | Type::Nullable(inner) | Type::StripNull(inner) => bare(inner),
        other => other,
    }
}

/// Notes in `spots` where each type written in `pattern` stands, which takes
/// what is at `at`: in `list<T>` the `T` is an element. A part is told by where
/// it is written, as two parts can have one type.
fn note_spots(pattern: &Type, at: Spot, spots: &mut Vec<(Type, Spot)>) {
    let pattern = bare(pattern);
    let within = |path: String, held: &Type| Spot {
        path,
        whole: false,
        ty: held.clone(),
    };
    let path = &at.path;
    match (pattern, bare(&at.ty)) {
        (Type::List { element, .. }, Type::List { element: held, .. }) => {
            note_spots(element, within(format!("{path}[]"), held), spots);
        }
        (Type::Dict { key, value }, Type::Dict { key: k, value: v }) => {
            note_spots(key, within(format!("keys({path})[]"), k), spots);
            note_spots(value, within(format!("{path}[]"), v), spots);
        }
        (Type::Tuple(positions), Type::Tuple(held)) => {
            for (position, (ty, held)) in positions.iter().zip(held).enumerate() {
                // What follows a pack has no position of its own here.
                if matches!(ty, Type::Expansion { .. }) {
                    break;
                }
                note_spots(ty, within(format!("{path}[{position}]"), held), spots);
            }
        }
        _ => {}
    }
    spots.push((pattern.clone(), at));
}

/// Whether `node` is an `each` over the fields of a struct (GEN-10f).
fn each_field(node: &SourceUse) -> bool {
    node.quantifier() == Some(CollectionMode::All) && over_fields(node)
}

/// Whether a parameter written `pattern` takes a `ty` as it is, and not
/// widened to a nullable.
fn takes(pattern: &Type, ty: &Type) -> bool {
    let widened = matches!(pattern, Type::Nullable(_)) && !matches!(ty, Type::Nullable(_));
    !widened && same_type(pattern, ty) != Some(false)
}

impl Asked<'_> {
    /// Where the type `written` in the `requires` is, in what the call gives.
    fn spot(&self, written: &Type) -> Option<&Spot> {
        let written = bare(written);
        let found = self
            .spots
            .iter()
            .find(|(ty, _)| same_type(ty, written) == Some(true));
        found.map(|(_, spot)| spot)
    }
}

impl Typer<'_> {
    /// The rejection at `at` of a call of a function, or an application of a
    /// struct, whose `requires`, `condition`, is false with the arguments
    /// `given`. It names the field that the condition is false of, where there
    /// is one (GEN-10f).
    pub(super) fn unmet_with_field(
        &mut self,
        callee: (usize, usize),
        at: Location,
        condition: &SourceUse,
        given: (&[Argument], &[hir::TypePackArgument]),
    ) -> Diagnostic {
        let mut report = unmet(self.env.program, callee, at, condition);
        if let Some(Spot { path, ty, .. }) = self.refused_field(callee, given, condition) {
            let ty = ty.with_article();
            report.message = format!("{}: `{path}` is {ty}", report.message);
        }
        report
    }

    /// The field that `condition`, the `requires` of `callee`, is false of.
    fn refused_field(
        &mut self,
        callee: (usize, usize),
        given: (&[Argument], &[hir::TypePackArgument]),
        condition: &SourceUse,
    ) -> Option<Spot> {
        let looks_into = |node: &SourceUse| each_field(node) || node.constraint_call();
        if !conjuncts_of(condition).iter().any(looks_into) {
            return None;
        }
        let (generics, packs) = arguments_by_slot(self.env.program, callee, given);
        let (parameters, _) = required(self.env.program, callee)?;
        // Each type that the call gives is the start of a path of its own.
        let spots: Vec<_> = parameters
            .iter()
            .zip(generics.iter())
            .filter_map(|(parameter, argument)| {
                let Argument::Type(ty) = argument else {
                    return None;
                };
                let written = Type::Parameter {
                    name: parameter.name.clone(),
                    at: parameter.at,
                };
                let spot = Spot {
                    path: ty.to_string(),
                    whole: true,
                    ty: ty.clone(),
                };
                Some((written, spot))
            })
            .collect();
        let asked = Asked {
            owner: callee,
            generics: &generics,
            packs: &packs,
            spots: &spots,
        };
        let mut search = Search {
            active: vec![Active {
                operator: None,
                owner: callee,
                generics: generics.to_vec(),
                fields: 0,
            }],
            fields: 0,
        };
        // What the search tests and reports is no part of the call's reading.
        let mark = self.mark();
        let found = self
            .independent_selection(|typer| typer.refused_by(asked, condition, None, &mut search));
        self.take_back(mark, false);
        match found? {
            Found::Field(place) => Some(place.at),
            Found::Repeat => None,
        }
    }

    /// Whether `part` of the `requires` of `asked` holds, with the name of the
    /// `each` around it bound.
    fn part_told(&mut self, asked: Asked<'_>, part: &SourceUse, bound: Bound<'_>) -> Option<bool> {
        self.requires_for_trial(
            asked.owner,
            (asked.generics, asked.packs),
            None,
            TrialFacts {
                part: Some(part),
                field: bound.map(|(name, field)| (name, &field.ty)),
                supplied_packs: true,
                ..TrialFacts::default()
            },
        )
        .and_then(|(_, held, _)| held)
    }

    /// The type that `condition`, a part of the `requires` of `asked`, is false
    /// of. `None` where no conjunct says.
    fn refused_by(
        &mut self,
        asked: Asked<'_>,
        condition: &SourceUse,
        bound: Bound<'_>,
        search: &mut Search,
    ) -> Option<Found> {
        let mut repeat = None;
        for part in &conjuncts_of(condition) {
            // An `each` inside another is judged with the names of both, which
            // one trial does not bind: the path ends at the outer one's field.
            let fields = bound.is_none() && each_field(part);
            let looked_into = fields || part.constraint_call();
            if !looked_into || self.part_told(asked, part, bound) != Some(false) {
                continue;
            }
            let found = if fields {
                self.refused_by_each(asked, part, search)
            } else {
                self.refused_by_call(asked, part, bound, search)
            };
            match found {
                Some(Found::Repeat) => repeat = found,
                Some(_) => return found,
                None => {}
            }
        }
        repeat
    }

    /// [`Typer::refused_by`], of an `each` over the fields of a struct.
    fn refused_by_each(
        &mut self,
        asked: Asked<'_>,
        each: &SourceUse,
        search: &mut Search,
    ) -> Option<Found> {
        let program = self.env.program;
        let name = each.quantifier_name()?;
        let body = each.iteration_body()?;
        let (_, subject) = field_view(each.iteration_domain()?)?;
        let (parameters, _) = required(program, asked.owner)?;
        let position = parameters
            .iter()
            .position(|generic| Some(generic.name.as_str()) == subject.bare_name());
        let (ty, path) = match position {
            Some(position) => {
                let Argument::Type(ty) = asked.generics.get(position)? else {
                    return None;
                };
                let parameter = &parameters[position];
                let written = Type::Parameter {
                    name: parameter.name.clone(),
                    at: parameter.at,
                };
                (ty.clone(), asked.spot(&written)?.path.clone())
            }
            // `field_types(Row)` is of a struct that the condition names. A
            // parameter can take it: `flat(value: Row)`.
            None => {
                let ty = named_subject(program, &subject)?;
                let path = match asked.spot(&ty) {
                    Some(spot) => spot.path.clone(),
                    None => ty.to_string(),
                };
                (ty, path)
            }
        };
        let Type::Named {
            module,
            declaration,
            kind: NamedKind::Struct,
            ..
        } = &ty
        else {
            return None;
        };
        let Some(Detail::Struct(read)) = program.modules[*module].details.get(*declaration) else {
            return None;
        };
        let types = field_types(program, &ty)??;
        search.fields += 1;
        let mut found = None;
        for (member, ty) in read.members.iter().zip(types) {
            let at = Spot {
                path: format!("{path}.{}", member.name),
                whole: false,
                ty: ty.clone(),
            };
            let field = Place { at, ty };
            let bound = Some((name, &field));
            if self.part_told(asked, &body, bound) != Some(false) {
                continue;
            }
            found = self.refused_by(asked, &body, bound, search);
            // GEN-10g: the repeat itself holds, so another field is why.
            if !matches!(found, Some(Found::Repeat)) {
                found = found.or(Some(Found::Field(Box::new(field))));
                break;
            }
        }
        search.fields -= 1;
        found
    }

    /// [`Typer::refused_by`], of a named operator requirement (GEN-16). One of
    /// several operands says where it is false only where they are all one
    /// part: `compare_(T, T)`.
    fn refused_by_call(
        &mut self,
        asked: Asked<'_>,
        call: &SourceUse,
        bound: Bound<'_>,
        search: &mut Search,
    ) -> Option<Found> {
        let operands: Option<Vec<Place>> = call
            .requirement_operands()
            .map(|operand| self.operand_place(asked, &operand, bound))
            .collect();
        let mut operands = operands?;
        let here = operands.pop()?;
        if (operands.iter()).any(|other| other.at != here.at || other.ty != here.ty) {
            return None;
        }
        let deeper = self.refused_in_candidate(asked, call, (&here, operands.len() + 1), search);
        deeper.or_else(|| (!here.at.whole).then(|| Found::Field(Box::new(here))))
    }

    /// What the one candidate that takes `count` operands, each what is at
    /// `here`, is false of, where one does and its own `requires` says.
    fn refused_in_candidate(
        &mut self,
        asked: Asked<'_>,
        call: &SourceUse,
        (here, count): (&Place, usize),
        search: &mut Search,
    ) -> Option<Found> {
        let program = self.env.program;
        let operator = named_operator(program, call)?;
        let candidates = self.requirement_candidates(operator, asks_as_graph(program, asked.owner));
        let mut taking = Vec::new();
        for (module, declaration, signature) in candidates {
            let ordinary: Vec<_> = signature
                .parameters
                .iter()
                .filter(|parameter| !parameter.configuration)
                .collect();
            let Some((given, rest)) = ordinary.split_at_checked(count) else {
                continue;
            };
            if !rest.iter().all(|parameter| parameter.has_default)
                || !(given.iter())
                    .all(|parameter| parameter.pack.is_none() && takes(&parameter.ty, &here.ty))
            {
                continue;
            }
            let mut found = vec![None; signature.generics.len()];
            let mut spots = Vec::new();
            for parameter in given {
                infer(&parameter.ty, &here.ty, &signature.generics, &mut found);
                note_spots(&parameter.ty, here.at.clone(), &mut spots);
            }
            let generics = trial_arguments(&signature.generics, &found);
            let owner = (module, declaration);
            let asked = Asked {
                owner,
                generics: &generics,
                packs: &[],
                spots: &spots,
            };
            // `S in struct` and its like say which types it is for.
            let condition = required(program, owner).map(|(_, condition)| condition);
            let conditions = condition.as_ref().map(conjuncts_of).unwrap_or_default();
            let refuses = conditions.iter().any(|part| {
                let plain = part.quantifier().is_none()
                    && !part.operations().any(|node| node.constraint_call());
                plain && self.part_told(asked, part, None) == Some(false)
            });
            if !refuses {
                let any =
                    (given.iter()).all(|parameter| matches!(parameter.ty, Type::Parameter { .. }));
                taking.push((any, owner, generics, spots, condition));
            }
        }
        // GEN-5: `list<T>` is more specific than `T`.
        if taking.len() > 1 {
            taking.retain(|(any, ..)| !any);
        }
        let Some((_, owner, generics, spots, Some(condition))) = taking.pop() else {
            return None;
        };
        if !taking.is_empty() {
            return None;
        }
        let same = |active: &&Active| active.owner == owner && active.generics == generics;
        if let Some(active) = search.active.iter().rev().find(same) {
            // One that comes back through no field is left out (GEN-16).
            return (search.fields > active.fields).then_some(Found::Repeat);
        }
        // GEN-13: the solver judges so many of one operator, and a chain
        // through several is not bounded.
        let of_operator = |active: &&Active| active.operator == Some(operator);
        if search.active.iter().filter(of_operator).count() >= REQUIRING {
            return None;
        }
        search.active.push(Active {
            operator: Some(operator),
            owner,
            generics: generics.clone(),
            fields: search.fields,
        });
        let asked = Asked {
            owner,
            generics: &generics,
            packs: &[],
            spots: &spots,
        };
        let found = stacker::maybe_grow(RED_ZONE, STACK_GROWTH, || {
            self.refused_by(asked, &condition, None, search)
        });
        search.active.pop();
        found
    }

    /// The type that `operand` of a named operator requirement supplies, with
    /// what `asked` is given and the name of the `each` around it in place, and
    /// where that is. `None` for a type that the condition makes itself.
    fn operand_place(
        &self,
        asked: Asked<'_>,
        operand: &SourceUse,
        bound: Bound<'_>,
    ) -> Option<Place> {
        let program = self.env.program;
        let (parameters, _) = required(program, asked.owner)?;
        let written = &program.written_of(operand.owner, operand.used)?.ty;
        let file = operand.at().file;
        let bound = bound.map(|(name, field)| {
            let ty = Argument::Type(field.ty.clone());
            (Location::new(file, name.span), ty, &field.at)
        });
        let at = match (&bound, bare(written)) {
            (Some((name, _, at)), Type::Parameter { at: used, .. }) if name == used => *at,
            _ => asked.spot(written)?,
        };
        let own = parameters.iter().map(|generic| generic.at);
        let map: Vec<(Location, &Argument)> = own
            .zip(asked.generics)
            .chain(bound.iter().map(|(name, ty, _)| (*name, ty)))
            .collect();
        let ty = strip_null(substitute_within(written, &map))?;
        let ty = payload(&ty);
        (whole(ty) && !names_parameter(ty)).then(|| Place {
            at: at.clone(),
            ty: ty.clone(),
        })
    }
}
