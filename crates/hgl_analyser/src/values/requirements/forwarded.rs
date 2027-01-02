//! A generic value parameter passed on to a marked slot, `take<N>` for
//! `const M: Box<i64>` (EXPR-5, GEN-13a). The written-type pass judges the
//! slots whose type it can read alone; here every signature is known, and
//! what the declaration states of its types. Part of [`super`].

use super::*;
use crate::body::Slot;
use crate::constant::Fault;
use crate::declared::{forward_match, mentions};
use crate::types::Scalar;

/// GEN-8: recover the generic entry even inside a larger annotation.
/// A constructor's recorded type ends at `>`, before its field values.
fn struct_entry(
    program: &Program,
    owner: OwnerId,
    at: Location,
    target: (usize, usize),
    arguments: &[Argument],
    index: usize,
    mut occurrence: usize,
) -> Option<Location> {
    let body = program.body_tree.owner(owner);
    for (key, written) in &program.module_of(owner)?.struct_applications {
        if key.owner() != owner
            || written.at.file != at.file
            || !(at.span.start..at.span.end).contains(&written.at.span.start)
        {
            continue;
        }
        let Type::Named {
            module,
            declaration,
            arguments: given,
            ..
        } = &written.ty
        else {
            continue;
        };
        if (*module, *declaration) == target && given.as_slice() == arguments {
            if occurrence != 0 {
                occurrence -= 1;
                continue;
            }
            let term = key.term();
            let used = Use {
                term,
                at: body.term_site(term),
            };
            return Some(crate::read::generic_location(body, used, index, at));
        }
    }
    None
}

impl Typer<'_> {
    /// Holds the arguments `ty` gives the struct it applies, written at
    /// `at`: a field, a signature, a local or a construction (#1699).
    pub(super) fn struct_forwards_fit(
        &mut self,
        at: Location,
        (module, declaration): (usize, usize),
        arguments: &[Argument],
        widths: Option<&[usize]>,
        occurrence: impl Fn() -> usize,
    ) {
        let unit = &self.env.program.modules[module];
        let Some(Detail::Struct(read)) = unit.details.get(declaration) else {
            return;
        };
        let name = &unit.declarations[declaration].name;
        let program = self.env.program;
        let owner = self.env.declaration.typing_owner();
        let occurrence = &occurrence;
        // GEN-10c: fixed slots on either side of a pack take one entry.
        // Look up the original generic inputs only for a diagnostic.
        let fixed = read.generics.iter().enumerate();
        let slots = fixed.filter_map(|(slot, generic)| {
            if matches!(generic.kind, GenericKind::Pack { .. }) {
                return None;
            }
            let index = match widths {
                Some(counts) => counts[..slot].iter().sum(),
                None => read.taken(slot, arguments.len()).next()?,
            };
            let location = move || {
                struct_entry(
                    program,
                    owner,
                    at,
                    (module, declaration),
                    arguments,
                    index,
                    occurrence(),
                )
                .unwrap_or(at)
            };
            Some((slot, &arguments[index], location))
        });
        self.misforwarded(name, &read.generics, slots);
    }

    /// Whether a forwarded parameter or a concrete struct argument fails
    /// to fit a marked slot of `callee`. Reported at the argument.
    /// `given` pairs each argument with its slot and diagnostic location.
    pub(in crate::values) fn misforwarded<'g, F: Fn() -> Location>(
        &mut self,
        callee: &str,
        generics: &[GenericParameter],
        given: impl Iterator<Item = (usize, &'g Argument, F)>,
    ) -> bool {
        let given: Vec<_> = given
            .take_while(|(slot, _, _)| !matches!(generics[*slot].kind, GenericKind::Pack { .. }))
            .collect();
        let map: Vec<_> = given
            .iter()
            .map(|(slot, argument, _)| (generics[*slot].at, *argument))
            .collect();
        self.misforwarded_in(callee, generics, &map, given)
    }

    /// GEN-13a: check only the supplied sites, using all bindings known
    /// at the call, including type arguments written before the braces.
    pub(in crate::values) fn misforwarded_in<'g, F: Fn() -> Location>(
        &mut self,
        callee: &str,
        generics: &[GenericParameter],
        map: &[(Location, &Argument)],
        given: impl IntoIterator<Item = (usize, &'g Argument, F)>,
    ) -> bool {
        let mut found = false;
        let size = Type::Scalar(Scalar::I64);
        for (slot, argument, at) in given {
            let slot = &generics[slot];
            let (GenericKind::Value(ty), Argument::Constant(value)) = (&slot.kind, argument) else {
                continue;
            };
            // TYPE-10: a plain parameter that is the size of a list is an `i64`.
            let sizes = slot.inferred_list_size && *ty == Type::Unknown;
            let expected = substitute_within(if sizes { &size } else { ty }, map);
            let refused = match &value.value {
                ConstantValue::Parameter { at: own, .. } => {
                    // The callee's parameters the call has still to infer.
                    let open: Vec<_> = generics
                        .iter()
                        .map(|generic| generic.at)
                        .filter(|at| map.iter().all(|(given, _)| given != at))
                        .collect();
                    let in_body = || self.written_in_body(at());
                    self.refused_forward(*own, &expected, (generics, &open), in_body)
                        .map(|ty| Fault::Mismatch(Some(Box::new(ty))))
                }
                // GEN-8, TYPE-3: only now are the canonical arguments and
                // parents of a named constant's declared type available.
                other => self.refused_struct_value(other, &expected),
            };
            let Some(refused) = refused else {
                continue;
            };
            found = true;
            let place = format!("`{}` of `{callee}`", slot.name);
            if let Some(report) = refused.report(at(), &place, &expected) {
                self.results.diagnostics.emit(report);
            }
        }
        found
    }

    /// The declaration reader leaves applied structs to the full type
    /// checker. A dependent place is fitted once inference supplies it.
    fn refused_struct_value(&self, value: &ConstantValue, expected: &Type) -> Option<Fault> {
        let structure = crate::constant::struct_place(expected);
        if !structure
            && !matches!(
                value,
                ConstantValue::Named { .. } | ConstantValue::Struct(..)
            )
        {
            return None;
        }
        if !whole(expected) || names_parameter(expected) {
            return None;
        }
        if matches!(value, ConstantValue::Null) {
            return (!matches!(expected, Type::Nullable(_))).then_some(Fault::Mismatch(None));
        }
        let declared = |(module, declaration): (usize, usize)| match self.env.program.modules
            [module]
            .details
            .get(declaration)?
        {
            Detail::Constant(ty) => Some(ty),
            _ => None,
        };
        // `const M: Base<i64>? = CHILD` is held as `CHILD`, and is a value of
        // its own declared type all the same.
        let actual = match value {
            ConstantValue::Named {
                module,
                declaration,
                alias: Some(alias),
                ..
            } => {
                let written = declared(**alias)?;
                // ERR-9: a declaration whose value does not fit has been
                // reported there. Its use makes no instance, and says no more.
                // A `T?` read as a `T` is for the evaluation (ERR-12).
                if let Some(root) = declared((*module, *declaration))
                    && crate::constant::struct_place(root)
                    && crate::constant::struct_place(written)
                    && !self.admits(written, crate::constant::non_null(root))
                {
                    return Some(Fault::Reported);
                }
                written.clone()
            }
            value => self.value_type_from_signature(value)?,
        };
        ((structure || crate::constant::struct_place(&actual)) && !self.admits(expected, &actual))
            .then(|| Fault::Mismatch(Some(Box::new(actual))))
    }

    /// The type the parameter declared at `own` may have for which it is
    /// no value of `expected`. Where that is not known, one is refused if
    /// `expected` is a type of its own, as a body is judged where it is
    /// declared (GEN-7a, D1). A slot whose type names one of `open`, which
    /// the call still infers, or a parameter of this declaration, the `T`
    /// of `x: Fixed<T, K>` (GEN-2), is one that a call decides. A type that
    /// spreads a pack is not judged here. `in_body` tells whether the place is
    /// written in the body, and not in the signature.
    fn refused_forward(
        &self,
        own: Location,
        expected: &Type,
        (callee, open): (&[GenericParameter], &[Location]),
        in_body: impl Fn() -> bool,
    ) -> Option<Type> {
        let generics = &self.env.signature.generics;
        let source = generics.iter().find(|generic| generic.at == own)?;
        let packs: Vec<_> = generics
            .iter()
            .chain(callee)
            .filter(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
            .map(|generic| generic.at)
            .collect();
        let spreads = |ty: &Type| {
            mentions(ty, &packs)
                || ty.any_part(&|part| matches!(part, Type::Expansion { .. }), &|_| false)
        };
        // GEN-7, TYPE-10: the body reads one that is the size of a list as an
        // `i64`. What else the signature makes of it is judged at a call.
        let size = Type::Scalar(Scalar::I64);
        let declared = match &source.kind {
            GenericKind::Value(ty) if !crate::constant::unknown(ty) => Some(ty),
            GenericKind::Value(_) if source.inferred_list_size && in_body() => Some(&size),
            _ => None,
        };
        // GEN-13a: membership can list values directly, as well as
        // listing their types in a condition on type(X).
        let choices;
        let types = if let Some(ty) = declared {
            std::slice::from_ref(ty)
        } else if let Some(types) = &source.stated_types {
            types.as_slice()
        } else {
            let domains = self.finite_domains();
            choices = domains
                .parameter_choices(own)?
                .iter()
                .filter_map(|choice| {
                    let Argument::Constant(value) = choice else {
                        return None;
                    };
                    crate::constant::given_type(self.env.program, &value.value)
                })
                .collect::<Vec<_>>();
            choices.as_slice()
        };
        types
            .iter()
            .find(|ty| {
                !spreads(ty) && !spreads(expected) && !self.fits_as_stated(expected, ty, open)
            })
            .cloned()
    }

    /// Whether `at` is in the body of the declaration being read.
    fn written_in_body(&self, at: Location) -> bool {
        let declaration = self.env.declaration;
        let body = self.env.program.body_tree.owner(declaration.typing_owner());
        body.root(Slot::Body).is_some_and(|root| {
            let span = body.origin(root.at).span;
            at.file == declaration.at.file && (span.start..span.end).contains(&at.span.start)
        })
    }

    /// True where every value of type `ty` is one of `expected`, for each
    /// type and value the `requires` lets the parameters they name be
    /// (GEN-3, GEN-7a): `Box<T>` is `Box<i64>` under `T == i64`.
    fn fits_as_stated(&self, expected: &Type, ty: &Type, open: &[Location]) -> bool {
        let own = self.env.generic_locations();
        let fits = |expected: &Type, ty: &Type| {
            self.admits(expected, ty)
                || forward_match(
                    ty,
                    expected,
                    &own,
                    mentions(expected, open) || mentions(expected, &own),
                )
        };
        if fits(expected, ty) {
            return true;
        }
        let domains = self.finite_domains();
        let choices: Vec<_> = domains
            .memberships()
            .into_iter()
            .filter(|(at, _)| mentions(expected, &[*at]) || mentions(ty, &[*at]))
            .collect();
        if choices.is_empty() {
            return false;
        }
        let trials = domains.ordinary_trials(&choices);
        // Past the limit nothing is known of the product (GEN-3).
        trials.len() > crate::INSTANCES
            || trials.iter().all(|trial| {
                let map: Vec<_> = trial.iter().map(|(at, given)| (*at, given)).collect();
                fits(
                    &substitute_within(expected, &map),
                    &substitute_within(ty, &map),
                )
            })
    }
}
