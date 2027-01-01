//! The field that a false `requires` is false of (GEN-3, GEN-10f, GEN-10g).
//! Part of the `requires` checks ([`super`]): it is looked for only as the
//! report of a rejected call is written, so a call that is accepted pays
//! nothing for it.
//!
//! In `each T in field_types(R) { ... }` it is the first field, in the view's
//! order, whose body is false. Where the body is a named operator requirement
//! of the field's type, the path goes on through the one candidate that takes
//! that type: `Fill.legs[].zone`. It ends at a type that none or several take.

use super::*;
use crate::substitution::infer;
use crate::types::NamedKind;

/// How many candidates one path goes through before it is given up: two can
/// ask each other of the same type.
const MOST_CANDIDATES: usize = 64;

/// A declaration whose `requires` is looked into, with what it is given.
#[derive(Clone, Copy)]
struct Asked<'g> {
    owner: (usize, usize),
    /// One for each generic parameter.
    generics: &'g [Argument],
    packs: &'g [hir::TypePackArgument],
}

/// A type in the one that the call gives, and the path to it.
#[derive(Clone)]
struct Place {
    path: String,
    ty: Type,
}

/// What looking into a false condition comes to.
enum Found {
    /// The type it is false of.
    Field(Box<Place>),
    /// A struct on the way again, which is refused for another of its fields.
    Repeat,
}

/// What a search has gone through.
#[derive(Default)]
struct Search {
    /// The structs on the way to where it is, the outermost first.
    structs: Vec<Type>,
    /// How many candidates it has gone through.
    candidates: usize,
}

/// The name that an `each` binds, and the type of the field it stands for.
type Bound<'b> = Option<(&'b TokenSite, &'b Type)>;

/// The type of the value that `ty` holds: a requirement asks of the `V` of an
/// `atomic<V>` field (TYPE-12).
fn payload(ty: &Type) -> &Type {
    match ty {
        Type::Atomic(value) => value,
        other => other,
    }
}

impl Place {
    /// The part of this one that has the type `ty`, as a candidate that takes
    /// this one names it: `list<T>` the element. `None` for no such part.
    fn part(&self, ty: &Type) -> Option<Self> {
        let path = &self.path;
        let is = |part: &Type| payload(part) == ty;
        let path = match payload(&self.ty) {
            own if own == ty => path.clone(),
            Type::Nullable(inner) if is(inner) => path.clone(),
            Type::List { element, .. } if is(element) => format!("{path}[]"),
            Type::Dict { value, .. } if is(value) => format!("{path}[]"),
            Type::Dict { key, .. } if is(key) => format!("keys({path})[]"),
            Type::Tuple(positions) => {
                let at = positions.iter().position(is)?;
                format!("{path}[{at}]")
            }
            _ => return None,
        };
        Some(Self {
            path,
            ty: ty.clone(),
        })
    }
}

/// The terms that `&&` joins in `condition`, or the whole of it.
fn conjuncts(condition: &SourceUse) -> Vec<SourceUse> {
    let mut terms = Vec::new();
    conjoined_terms(
        condition,
        &|node| node.predicate() != Some(Predicate::And),
        &mut terms,
    );
    terms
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
        if let Some(Place { path, ty }) = self.refused_field(callee, given, condition) {
            report.message = format!("{}: `{path}` is {}", report.message, ty.with_article());
        }
        report
    }

    /// The field that `condition`, the `requires` of `callee`, is false of.
    fn refused_field(
        &mut self,
        callee: (usize, usize),
        given: (&[Argument], &[hir::TypePackArgument]),
        condition: &SourceUse,
    ) -> Option<Place> {
        let looks_into = |node: &SourceUse| each_field(node) || node.constraint_call();
        if !conjuncts(condition).iter().any(looks_into) {
            return None;
        }
        let (generics, packs) = arguments_by_slot(self.env.program, callee, given);
        let asked = Asked {
            owner: callee,
            generics: &generics,
            packs: &packs,
        };
        // What the search tests and reports is no part of the call's reading.
        let mark = self.mark();
        let found = self.independent_selection(|typer| {
            typer.refused_by(asked, condition, (None, None), &mut Search::default())
        });
        self.take_back(mark, false);
        match found? {
            Found::Field(place) => Some(*place),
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
                field: bound,
                supplied_packs: true,
                ..TrialFacts::default()
            },
        )
        .and_then(|(_, held, _)| held)
    }

    /// The type that `condition`, a part of the `requires` of `asked`, is false
    /// of. `place` is what it is asked of, where that is not what the call gives.
    /// `None` where no conjunct says.
    fn refused_by(
        &mut self,
        asked: Asked<'_>,
        condition: &SourceUse,
        (bound, place): (Bound<'_>, Option<&Place>),
        search: &mut Search,
    ) -> Option<Found> {
        conjuncts(condition).iter().find_map(|part| {
            // An `each` inside another is judged with the names of both, which
            // one trial does not bind: the path ends at the outer one's field.
            let fields = bound.is_none() && each_field(part);
            let looked_into = fields || part.constraint_call();
            if !looked_into || self.part_told(asked, part, bound) != Some(false) {
                None
            } else if fields {
                self.refused_by_each(asked, part, place, search)
            } else {
                self.refused_by_call(asked, part, (bound, place), search)
            }
        })
    }

    /// [`Typer::refused_by`], of an `each` over the fields of a struct.
    fn refused_by_each(
        &mut self,
        asked: Asked<'_>,
        each: &SourceUse,
        place: Option<&Place>,
        search: &mut Search,
    ) -> Option<Found> {
        let program = self.env.program;
        let bound = each.quantifier_name()?;
        let body = each.iteration_body()?;
        let (_, subject) = field_view(each.iteration_domain()?)?;
        let (parameters, _) = required(program, asked.owner)?;
        let name = subject.bare_name();
        let position = parameters
            .iter()
            .position(|generic| Some(generic.name.as_str()) == name);
        let ty = match position {
            Some(position) => match asked.generics.get(position)? {
                Argument::Type(ty) => ty.clone(),
                Argument::Constant(_) | Argument::NoResult => return None,
            },
            None => named_subject(program, &subject)?,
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
        if search.structs.contains(&ty) {
            return Some(Found::Repeat);
        }
        let path = place.map_or_else(|| ty.to_string(), |place| place.path.clone());
        search.structs.push(ty.clone());
        let mut found = None;
        for (member, ty) in read.members.iter().zip(types) {
            if self.part_told(asked, &body, Some((bound, &ty))) != Some(false) {
                continue;
            }
            let field = Place {
                path: format!("{path}.{}", member.name),
                ty,
            };
            let within = (Some((bound, &field.ty)), Some(&field));
            found = self.refused_by(asked, &body, within, search);
            // GEN-10g: the repeat itself holds, so another field is why.
            if !matches!(found, Some(Found::Repeat)) {
                found = found.or(Some(Found::Field(Box::new(field))));
                break;
            }
        }
        search.structs.pop();
        found
    }

    /// [`Typer::refused_by`], of a named operator requirement (GEN-16).
    fn refused_by_call(
        &mut self,
        asked: Asked<'_>,
        call: &SourceUse,
        (bound, place): (Bound<'_>, Option<&Place>),
        search: &mut Search,
    ) -> Option<Found> {
        let end = || place.map(|place| Found::Field(Box::new(place.clone())));
        let mut operands = call.requirement_operands();
        let (Some(operand), None) = (operands.next(), operands.next()) else {
            return end();
        };
        let Some(ty) = self.supplied_type(asked, &operand, bound) else {
            return end();
        };
        let here = match place {
            Some(place) => match place.part(&ty) {
                Some(part) => part,
                None => return end(),
            },
            None => Place {
                path: ty.to_string(),
                ty,
            },
        };
        let deeper = self.refused_in_candidate(asked, call, &here, search);
        // The type that the call gives is no field of it.
        deeper.or_else(|| place.is_some().then_some(Found::Field(Box::new(here))))
    }

    /// What the one candidate that takes the type at `here` is false of, where
    /// one does and its own `requires` says.
    fn refused_in_candidate(
        &mut self,
        asked: Asked<'_>,
        call: &SourceUse,
        here: &Place,
        search: &mut Search,
    ) -> Option<Found> {
        if search.candidates == MOST_CANDIDATES {
            return None;
        }
        search.candidates += 1;
        let program = self.env.program;
        let operator = named_operator(program, call)?;
        let candidates = self.requirement_candidates(operator, asks_as_graph(program, asked.owner));
        let mut taking = Vec::new();
        for (module, declaration, signature) in candidates {
            let [parameter] = signature.parameters.as_slice() else {
                continue;
            };
            if parameter.pack.is_some() || !takes(&parameter.ty, &here.ty) {
                continue;
            }
            let mut found = vec![None; signature.generics.len()];
            infer(&parameter.ty, &here.ty, &signature.generics, &mut found);
            let generics = trial_arguments(&signature.generics, &found);
            let asked = Asked {
                owner: (module, declaration),
                generics: &generics,
                packs: &[],
            };
            // `S in struct` and its like say which types it is for.
            let condition = required(program, asked.owner).map(|(_, condition)| condition);
            let conditions = condition.as_ref().map(conjuncts).unwrap_or_default();
            let refuses = conditions.iter().any(|part| {
                let plain = part.quantifier().is_none()
                    && !part.operations().any(|node| node.constraint_call());
                plain && self.part_told(asked, part, None) == Some(false)
            });
            if !refuses {
                let bare = matches!(parameter.ty, Type::Parameter { .. });
                taking.push((asked.owner, generics, condition, bare));
            }
        }
        // GEN-5: `list<T>` is more specific than `T`.
        if taking.len() > 1 {
            taking.retain(|(.., bare)| !bare);
        }
        let [(owner, generics, Some(condition), _)] = taking.as_slice() else {
            return None;
        };
        let asked = Asked {
            owner: *owner,
            generics,
            packs: &[],
        };
        self.refused_by(asked, condition, (None, Some(here)), search)
    }

    /// The type that `operand` of a named operator requirement supplies, with
    /// what `asked` is given and the name of the `each` around it in place.
    fn supplied_type(
        &self,
        asked: Asked<'_>,
        operand: &SourceUse,
        bound: Bound<'_>,
    ) -> Option<Type> {
        let program = self.env.program;
        let (parameters, _) = required(program, asked.owner)?;
        let written = &program.written_of(operand.owner, operand.used)?.ty;
        let file = operand.at().file;
        let bound =
            bound.map(|(name, ty)| (Location::new(file, name.span), Argument::Type(ty.clone())));
        let own = parameters.iter().map(|generic| generic.at);
        let map: Vec<(Location, &Argument)> = own
            .zip(asked.generics)
            .chain(bound.iter().map(|(at, argument)| (*at, argument)))
            .collect();
        let ty = strip_null(substitute_within(written, &map))?;
        let ty = payload(&ty);
        (whole(ty) && !names_parameter(ty)).then(|| ty.clone())
    }
}
