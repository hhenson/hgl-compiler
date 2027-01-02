//! What a call asks of an operator before a candidate is selected: its public
//! generic arguments and its reflected keys (GEN-5, GEN-8, FN-17).

use super::call_terms::{Place, Wanted};
use super::candidates::{Given, Key, bound};
use super::dependent_packs::{
    Fault, MemberFault, PackTypes, dependent_slot, named_packs, operator_packs, reflects,
    specialize_named_pack,
};
use super::fit::{
    fitted_input_pattern, fixed_list_for_parameter, negated, no_context, open, placed, whole,
};
use super::forms::Taken;
use super::held::held_type;
use super::inference::{
    Misfit, defaulted_argument, infer_from_place, known_arguments, mentions,
    settle_argument_tuples, widen_inputs,
};
use super::operands::argument_place;
use super::operands::generic_default;
use super::pack_entries::spread_operands;
use super::reports::ResultOrigins;
use super::requirements::{intersect_results, result_sets, trial_arguments};
use super::shared_packs::{entries_by_name, pack_arguments, with_written_packs};
use super::slots::Takes;
use super::unification::{
    already_found, atomic_result_input, bare_parameter, has_tuple_equation, infer, infer_key_parts,
    settle_atomic_result, settle_tuple_inputs, type_pack,
};
use super::{SourceUse, Typer};
use crate::body::TokenSite;
use crate::constant::NoDefault;
use crate::declared::{agree, substitute_within};
use crate::hir::{Expr, ExprKind};
use crate::program::OperatorRef;
use crate::program_tables::{LiftedPlace, ReflectedCall};
use crate::substitution::Specialization;
use crate::types::{Argument, GenericKind, GenericParameter, Pack, Signature, Type};
use crate::values::call_terms::CallKeys;
use crate::values::candidates::GivenOperands;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::{codes, error, hir};
use hgl_diagnostics::{Category, Diagnostic, Location, Severity};

/// How the result of a candidate's call meets the type asked of it (GEN-5c).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OutputForm {
    /// As the type it is: a requirement asks for a result as written (GEN-16).
    Written,
    /// An ordinary value, which the place reads (ERR-12, ERR-15).
    Value,
    /// A connection, taken as ERR-15's table has it. `makes_success` is false
    /// where the operator itself declares a result whose success the candidate
    /// guarantees instead (condition 4).
    Connection { makes_success: bool },
}

/// What a call of an operator requests of its candidates: see
/// [`Typer::output_requested`].
pub(super) struct Requested {
    /// The operator's result with what is known of its generic
    /// parameters in place, when the call says something of it. For a
    /// reflected call it is the result projected through `type_packs`,
    /// where the result names a pack member or a newly bound generic.
    pub(super) place: Option<Type>,
    /// Complete result memberships, in declaration order (GEN-5c.5).
    pub(super) result_sets: Vec<Vec<Type>>,
    /// GEN-8: source slots for the optional selection report.
    pub(super) origins: ResultOrigins,
    /// Complete public inference, used by reflected pack constraints.
    pub(super) generics: Vec<Argument>,
    /// Arguments for the operator's defaults a candidate takes: an argument-derived
    /// type stays open until the candidate fits its source expression.
    pub(super) call_generics: Vec<Argument>,
    /// GEN-8d: bindings supplied by reflected requirements that the
    /// candidate signature alone cannot reconstruct for the public guard.
    reflected_bindings: Vec<usize>,
    /// Public keyed packs resolved by the same callback trial (GEN-6, GEN-17),
    /// in the order of their generic parameters. Empty for a call that
    /// reflects none.
    pub(super) type_packs: Vec<hir::TypePackArgument>,
    /// Failure to specialize or fit a default the call takes (GEN-8, GEN-13).
    pub(super) unfit: Option<Unfit>,
}

impl Requested {
    /// Add only the public slots reflection settled, keeping explicit
    /// arguments and leaving ordinary inputs to candidate fitting (GEN-5).
    pub(super) fn guard_arguments(&self, guard: &mut [Option<Argument>]) {
        for &index in &self.reflected_bindings {
            guard[index].get_or_insert_with(|| self.generics[index].clone());
        }
    }

    /// FN-17: each contextual callback trial gets its own public guard.
    pub(super) fn trial_guard(
        &self,
        written: Option<&[Option<Argument>]>,
    ) -> Option<Vec<Option<Argument>>> {
        if self.reflected_bindings.is_empty() {
            return None;
        }
        let mut guard = written.map_or_else(|| vec![None; self.generics.len()], <[_]>::to_vec);
        self.guard_arguments(&mut guard);
        Some(guard)
    }

    fn rejected(unfit: Unfit) -> Self {
        Self {
            place: None,
            result_sets: Vec::new(),
            origins: ResultOrigins::default(),
            generics: Vec::new(),
            call_generics: Vec::new(),
            reflected_bindings: Vec::new(),
            type_packs: Vec::new(),
            unfit: Some(unfit),
        }
    }
}

/// A request that cannot be completed for this operator call.
pub(super) enum Unfit {
    /// GEN-13: a listed result exceeded the type storage bound.
    StorageLimit,
    /// GEN-8: an argument referenced by the default has no binding.
    Unresolved { generic: usize },
    /// GEN-2d, GEN-8c: the default, `text`, has no value for what the call
    /// gives.
    Fails {
        generic: usize,
        text: String,
        why: NoDefault,
    },
    /// GEN-13: the default does not fit the parameter's concrete type.
    Mismatch {
        generic: usize,
        described: String,
        resolved: Box<Type>,
    },
}

impl Unfit {
    /// Report the failed request at the operator call.
    pub(super) fn diagnostic(&self, public: &Signature, at: Location) -> Diagnostic {
        match self {
            Self::StorageLimit => crate::key_types::storage_limit(at),
            Self::Unresolved { generic } => {
                let parameter = &public.generics[*generic].name;
                error(
                    Category::Type,
                    codes::GENERIC_UNRESOLVED,
                    at,
                    format!(
                        "this call leaves `{parameter}` unresolved: its default needs an unresolved generic argument"
                    ),
                    "GEN-8",
                )
            }
            Self::Fails { generic, text, why } => {
                why.report((&public.generics[*generic].name, text), "call", at)
            }
            Self::Mismatch {
                generic,
                described,
                resolved,
            } => {
                let parameter = &public.generics[*generic].name;
                error(
                    Category::Type,
                    codes::TYPE_MISMATCH,
                    at,
                    format!(
                        "this leaves `{parameter}` to its default, {described}, and `{parameter}` is `{resolved}` here"
                    ),
                    "GEN-13",
                )
            }
        }
    }
}

/// How the output request uses the inferred public bindings.
pub(super) enum OutputInputs<'a> {
    Inferred,
    Value(Vec<Option<Argument>>, &'a [hir::TypePackArgument]),
    DeclarationWitness,
}

/// What a call's place says of its result, a type parameter alone, before
/// the arguments are looked at (GEN-11a).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum PlaceBinding {
    /// It binds the parameter.
    Binds,
    /// It binds nothing (condition 2).
    Open,
    /// The arguments have yet to say what a type listed is.
    Waits,
}

/// What `arguments` put in place of the `generics` in a type, but for a type
/// pack, which is no one type (GEN-10).
pub(super) fn ordinary_arguments<'a>(
    generics: &[GenericParameter],
    arguments: &'a [Argument],
) -> Vec<(Location, &'a Argument)> {
    (generics.iter().zip(arguments))
        .filter(|(generic, _)| !matches!(generic.kind, GenericKind::Pack { .. }))
        .map(|(generic, argument)| (generic.at, argument))
        .collect()
}

/// The type packs that `requested` gives, each with its types. A pack the
/// call writes, or its place gives, is held as a tuple of them (GEN-8b).
pub(super) fn written_packs(
    generics: &[GenericParameter],
    requested: &[Option<Argument>],
) -> Vec<(Location, Vec<Type>)> {
    generics
        .iter()
        .zip(requested)
        .filter_map(|(generic, requested)| match requested {
            Some(Argument::Type(Type::Tuple(types)))
                if matches!(generic.kind, GenericKind::Pack { .. }) =>
            {
                Some((generic.at, types.clone()))
            }
            _ => None,
        })
        .collect()
}

/// What the place a call stands in says of the operator's generic
/// parameters (GEN-2). The candidate can resolve a result parameter
/// from its own inputs where the place leaves its type open. Of `supplied`,
/// the type of each input known, one that decides the `T` of an `atomic<T>`
/// result as a nullable goes before an `i64?` place (TYPE-9).
pub(super) fn from_place(
    public: &Signature,
    expected: Option<&Type>,
    supplied: &[Option<&Type>],
    found: &mut [Option<Argument>],
) {
    let (Some(result), Some(expected)) = (&public.result, expected) else {
        return;
    };
    if no_context(expected) {
        return;
    }
    if let Some(index) = atomic_result_input(public, expected, found) {
        let mut said = found.to_vec();
        for (parameter, actual) in public.parameters.iter().zip(supplied) {
            if let Some(actual) = actual
                && said[index].is_none()
            {
                infer(&parameter.ty, actual, &public.generics, &mut said);
            }
        }
        settle_tuple_inputs(
            &public_tuples(public, supplied),
            &public.generics,
            &mut said,
        );
        found[index] = said.swap_remove(index);
        settle_atomic_result(public, expected, index, found);
        return;
    }
    let _ = infer_from_place(result, expected, false, &public.generics, found);
}

/// GEN-3, GEN-10: a later input can settle a pack that an earlier tuple
/// could not split.
fn public_tuples<'a>(
    public: &'a Signature,
    supplied: &[Option<&'a Type>],
) -> Vec<(&'a Type, &'a Type)> {
    public
        .parameters
        .iter()
        .zip(supplied)
        .filter_map(|(parameter, actual)| Some((&parameter.ty, (*actual)?)))
        .filter(|(pattern, _)| has_tuple_equation(pattern, &public.generics))
        .collect()
}

/// The type given to each public parameter, where the call gives it one.
pub(super) fn public_inputs<'a>(public: &Signature, given: &'a [Given]) -> Vec<Option<&'a Type>> {
    let mut inputs = vec![None; public.parameters.len()];
    for argument in given {
        if let Some(index) = argument.key.public_parameter(public) {
            inputs[index] = Some(argument.ty());
        }
    }
    inputs
}

/// The parameters of `public` with a homogeneous pack written out, one for
/// each entry the call gives it, and what `type_of` says each is given, in
/// declaration order (GEN-2b, FN-8). The first entry of `xs: ...T` then says
/// what T is, as an argument of a fixed parameter does, whether it is written
/// or a spread gives it (FN-19).
pub(super) fn each_public_input<'a>(
    public: &Signature,
    given: &'a [Given],
    type_of: impl Fn(usize, &'a Given) -> &'a Type,
) -> (Signature, Vec<Option<&'a Type>>) {
    let pack = public.parameters.iter().position(|parameter| {
        parameter.pack == Some(Pack::Positional) && parameter.type_pack(&public.generics).is_none()
    });
    let input = |key: &Key| match key {
        Key::ForwardedPosition(None) => pack,
        key => key.input_parameter(public),
    };
    let mut parameters = Vec::new();
    let mut supplied = Vec::new();
    for (index, parameter) in public.parameters.iter().enumerate() {
        let before = parameters.len();
        for (position, argument) in given.iter().enumerate() {
            if input(&argument.key) == Some(index) {
                parameters.push(parameter.clone());
                supplied.push(Some(type_of(position, argument)));
            }
        }
        if parameters.len() == before {
            parameters.push(parameter.clone());
            supplied.push(None);
        }
    }
    let inputs = Signature {
        generics: public.generics.clone(),
        parameters,
        result: public.result.clone(),
        reference: public.reference,
    };
    (inputs, supplied)
}

/// GEN-8: the same destination can occur directly or as a fallible
/// success in an output membership requirement.
pub(super) fn output_parameter(public: &Signature, ty: &Type) -> Option<usize> {
    let result = match ty {
        Type::Result { value, error } if **error == Type::Error => value.as_ref(),
        other => other,
    };
    bare_parameter(result, &public.generics)
}

/// A literal's preliminary type is not a requested output (GEN-5).
/// Parentheses leave no HIR node; a minus retains its literal operand.
fn literal_input(value: &Expr) -> bool {
    matches!(value.kind, ExprKind::Literal(_)) || negated(value).is_some_and(literal_input)
}

impl<'a> Typer<'a> {
    /// GEN-2 and GEN-12: the operator's inputs resolve its generics in
    /// declaration order, whether for the requested output or to complete
    /// an FN-17 function template before binding static arguments.
    pub(super) fn infer_operator_inputs(
        &self,
        public: &Signature,
        found: &mut [Option<Argument>],
        supplied: &[Option<&Type>],
    ) {
        // The generic parameters an argument decided: what the call
        // writes, or its place expects, is not widened (GEN-2).
        let mut by_argument = vec![false; public.generics.len()];
        let generics = &public.generics;
        let fixed = already_found(generics, found);
        for (parameter, actual) in public.parameters.iter().zip(supplied) {
            let Some(actual) = *actual else {
                continue;
            };
            widen_inputs(
                &[(&parameter.ty, actual)],
                generics,
                &by_argument,
                found,
                &|a, b| self.widens(a, b),
            );
            let before: Vec<bool> = found.iter().map(Option::is_some).collect();
            // GEN-2b.8: one argument leaves the parts of a key open for another.
            let pattern = &parameter.ty;
            infer_key_parts(self.env.program, pattern, actual, generics, &fixed, found);
            infer(pattern, actual, generics, found);
            for (generic, was) in before.into_iter().enumerate() {
                by_argument[generic] |= !was && found[generic].is_some();
            }
        }
        let tuples = public_tuples(public, supplied);
        settle_argument_tuples(&tuples, generics, found, &mut by_argument);
        widen_inputs(&tuples, generics, &by_argument, found, &|a, b| {
            self.widens(a, b)
        });
    }

    /// GEN-5: compare the known parts of the requested output. A place
    /// may take an ordinary output's payload (ERR-12, ERR-15), and takes a
    /// connection as ERR-15's table has it (condition 3). A requirement
    /// probe takes the requested result as written: a candidate that
    /// gives a `result<R, error>` or an `R?` does not answer an arrow
    /// of the payload, because a required call cannot materialize the
    /// implicit read in an instance (GEN-16).
    ///
    /// Condition 6: a value function that lifting calls takes the value of a
    /// connection, an `atomic<S>` as its S and a window as its list (FN-12).
    /// What the place binds of the operator's result, and what the call
    /// writes, is asked of the connection itself.
    pub(super) fn candidate_result_admits(
        &self,
        wanted: &Wanted,
        result: Option<&Type>,
        form: OutputForm,
    ) -> bool {
        let Some(lifted) = &wanted.lifted else {
            return match (wanted.place, result) {
                (Some(expected), Some(result)) => self.result_meets(expected, result, form),
                (Some(_), None) => false,
                (None, _) => true,
            };
        };
        let Some(result) = result else {
            return false;
        };
        if wanted.place == Some(&lifted.place) && held_type(self.env.program, result) == *result {
            return self.result_meets(&lifted.place, result, form);
        }
        self.result_meets(&lifted.known, result, form)
            && self.result_passes(&lifted.place, result, form)
    }

    /// Whether a result of type `result` meets a request for `expected`, the
    /// call giving it as `form` says.
    pub(super) fn result_meets(&self, expected: &Type, result: &Type, form: OutputForm) -> bool {
        self.admits(expected, result)
            || match form {
                OutputForm::Written => false,
                OutputForm::Value => {
                    (matches!(result, Type::Nullable(_))
                        || matches!(result, Type::Result { error, .. } if **error == Type::Error))
                        && self.taken(expected, result).is_some()
                }
                OutputForm::Connection { makes_success } => self
                    .taken_as(expected, result, true)
                    .is_some_and(|taken| makes_success || taken != Taken::Success),
            }
    }

    /// GEN-5c, condition 6: whether a parameter of type `place` takes the value
    /// that lifting passes of a connection of `result` (FN-12).
    pub(super) fn result_passes(&self, place: &Type, result: &Type, form: OutputForm) -> bool {
        let passed = held_type(self.env.program, result);
        self.result_meets(place, &passed, form)
            // TYPE-10, GEN-5d: a parameter `list<V>` takes any size.
            || fixed_list_for_parameter(place, &passed)
    }

    /// GEN-11a, condition 2: what a place that takes `expected` from lifting
    /// says of the result of `callee`, an operator or a function. It binds
    /// nothing where the `requires` lists what the result can be, `expected`
    /// is none of it, and a type that the call writes, one of `said`, is and
    /// is passed as another type (FN-12). `known` is what is known of the
    /// generic parameters so far, for the types that the list names.
    pub(super) fn place_binding(
        &self,
        callee: OperatorRef,
        public: &Signature,
        (said, known): (&[Option<Argument>], &[Option<Argument>]),
        expected: &Type,
    ) -> PlaceBinding {
        let own: Vec<Location> = public.generics.iter().map(|generic| generic.at).collect();
        let result = match &public.result {
            Some(Type::Parameter { at, .. }) => own.iter().position(|own| own == at),
            _ => None,
        };
        let passed: Vec<&Type> = (said.iter().flatten())
            .filter_map(|said| match said {
                Argument::Type(ty) if held_type(self.env.program, ty) != *ty => Some(ty),
                _ => None,
            })
            .collect();
        if no_context(expected)
            || passed.is_empty()
            || result.is_none_or(|slot| said[slot].is_some())
        {
            return PlaceBinding::Binds;
        }
        let map: Vec<(Location, &Argument)> = (own.iter().copied().zip(known))
            .filter_map(|(at, known)| Some((at, known.as_ref()?)))
            .collect();
        let listed: Vec<Vec<Option<Type>>> = (self.result_memberships(callee, public))
            .unwrap_or_default()
            .iter()
            .map(|set| {
                let members = set.parts();
                members
                    .filter_map(|member| match self.listed_type(&member, &map, &own) {
                        Ok(Some((_, ty))) => ty.map(Some),
                        // The actual request reports a bound. This probe waits.
                        Ok(None) | Err(_) => Some(None),
                    })
                    .collect()
            })
            .collect();
        // Requirements joined by `&&` all hold: a type listed is in every set.
        let lists = |ty: &Type| {
            if (listed.iter()).all(|set| set.iter().flatten().any(|member| member == ty)) {
                Some(true)
            } else if (listed.iter()).any(|set| {
                (set.iter()).all(|member| member.as_ref().is_some_and(|member| member != ty))
            }) {
                Some(false)
            } else {
                None
            }
        };
        match lists(expected) {
            Some(true) => PlaceBinding::Binds,
            _ if passed.iter().all(|ty| lists(ty) == Some(false)) => PlaceBinding::Binds,
            Some(false) if passed.iter().any(|ty| lists(ty) == Some(true)) => PlaceBinding::Open,
            _ => PlaceBinding::Waits,
        }
    }

    /// GEN-5c, condition 6: the place `expected` of a call that a lifted value
    /// function takes. `found` is what the call writes of the operator's
    /// parameters and what the place binds of them.
    pub(super) fn lifted_place(
        &self,
        public: &Signature,
        expected: &Type,
        found: &[Option<Argument>],
    ) -> LiftedPlace {
        let own: Vec<Location> = public.generics.iter().map(|generic| generic.at).collect();
        let arguments = trial_arguments(&public.generics, found);
        let map = ordinary_arguments(&public.generics, &arguments);
        LiftedPlace {
            place: expected.clone(),
            known: public.result.as_ref().map_or(Type::Unknown, |result| {
                placed(substitute_within(result, &map), &own)
            }),
        }
    }

    /// The same for a symbol, which writes no type of its operator's result.
    pub(super) fn lifted_symbol_place(&self, public: &Signature, expected: &Type) -> LiftedPlace {
        let mut found = vec![None; public.generics.len()];
        from_place(public, Some(expected), &[], &mut found);
        self.lifted_place(public, expected, &found)
    }

    /// GEN-2d, GEN-8d: a public guard and an output request read the
    /// same defaults in the inferred places, including forward references.
    pub(super) fn resolve_public_defaults(
        &self,
        declaration: &crate::program::Declaration,
        public: &Signature,
        own: &[Location],
        packs: &[hir::TypePackArgument],
        found: &mut [Option<Argument>],
        law: impl Fn(&SourceUse) -> Option<crate::types::Constant>,
    ) -> Vec<usize> {
        let mut defaulted = Vec::new();
        self.bind_by_requirement(declaration, &public.generics, packs, found);
        super::requirements::take_defaults(
            found,
            |index, found| {
                let generic = &public.generics[index];
                let GenericKind::Value(ty) = &generic.kind else {
                    return None;
                };
                let default = generic_default(self.env.program, declaration, generic)?;
                // GEN-18a: settle predicates before reading dependent defaults.
                let constant = law(&default)
                    .unwrap_or_else(|| self.read_default(&default, ty, (own, found)).constant);
                let value = defaulted_argument(self, (constant, default.owner), index, own, found)?;
                defaulted.push(index);
                Some(value)
            },
            |found| self.bind_by_requirement(declaration, &public.generics, packs, found),
        );
        defaulted
    }

    /// Builds the request from the generic arguments known so far and the types
    /// of the inputs. A default that cannot stand is the request's `unfit`
    /// (GEN-5, GEN-8, GEN-13).
    pub(super) fn request_output(
        &self,
        operator: OperatorRef,
        public: &Signature,
        mut found: Vec<Option<Argument>>,
        supplied: &[Option<&Type>],
        said: bool,
        inputs: OutputInputs<'_>,
    ) -> Requested {
        let program = self.env.program;
        // GEN-5, GEN-6, GEN-8: a generic value default is a request for
        // that value, not for every input-derived type. Public checks below
        // still use every argument. Written types and the expected place
        // constrain a value call's result independently of input spelling.
        let value_call = matches!(inputs, OutputInputs::Value(..));
        let witness = matches!(inputs, OutputInputs::DeclarationWitness);
        let (requested_types, packs) = match inputs {
            OutputInputs::Value(types, packs) => (types, packs),
            _ => (found.clone(), &[][..]),
        };
        self.infer_operator_inputs(public, &mut found, supplied);
        let operator_declaration =
            &program.modules[operator.module].declarations[operator.declaration];

        // True when the call says something of the output itself: it
        // writes generic arguments, or one of the operator's takes its
        // default or is bound by its `requires`.
        let before: Vec<bool> = found.iter().map(Option::is_some).collect();
        let own_generics: Vec<Location> =
            public.generics.iter().map(|generic| generic.at).collect();
        let taken = self.resolve_public_defaults(
            operator_declaration,
            public,
            &own_generics,
            packs,
            &mut found,
            |_| None,
        );
        let mut reflected_bindings = Vec::new();
        let mut asked = said;
        let mut defaulted = Vec::new();
        for (index, generic) in public.generics.iter().enumerate() {
            if before[index] {
                continue;
            }
            if !packs.is_empty() && found[index].is_some() && !taken.contains(&index) {
                reflected_bindings.push(index);
            }
            if !matches!(generic.kind, GenericKind::Value(_)) {
                continue;
            }
            asked |= found[index].is_some();
            // GEN-2d: check only defaults taken or still unresolved. An
            // equality can bind another slot after taking those defaults.
            if (taken.contains(&index) || found[index].is_none())
                && let Some(default) = generic_default(program, operator_declaration, generic)
            {
                defaulted.push((index, default));
            }
        }
        for (index, default) in &defaulted {
            let generic = &public.generics[*index];
            let GenericKind::Value(ty) = &generic.kind else {
                continue;
            };
            if found[*index].is_none() {
                return Requested::rejected(Unfit::Unresolved { generic: *index });
            }
            if public
                .result
                .as_ref()
                .is_some_and(|ty| mentions(ty, &[generic.at]))
            {
                let read = self.read_default(default, ty, (&own_generics, &found));
                let known = (self.env.program, &self.constants);
                if let Some(why) = read.fault_of_constant(&own_generics, &found, known) {
                    return Requested::rejected(Unfit::Fails {
                        generic: *index,
                        text: read.constant.text,
                        why,
                    });
                }
            }
        }

        // A generic nothing has said anything of is left open: a type
        // as one not known, and a value as a constant not evaluated,
        // which agrees with any. So a `list<list<f64, cols>, rows>` with
        // `rows` 3 and `cols` not said is still asked to have three
        // rows.
        let explicit = trial_arguments(&public.generics, &found);
        let map = ordinary_arguments(&public.generics, &explicit);
        // GEN-13: a default the call takes is of its parameter's type
        // as the call resolves it. One that is not of the type as it is
        // declared is reported where it is declared, and is none of the
        // call's.
        let given = known_arguments(&public.generics, &found, None);
        let scope = (public.generics.as_slice(), given.as_slice());
        for (index, default) in defaulted {
            let GenericKind::Value(declared) = &public.generics[index].kind else {
                continue;
            };
            let resolved = placed(substitute_within(declared, &map), &own_generics);
            if let Some(Err(Misfit::Type(described))) =
                self.unfit_default(&default, &resolved, declared, scope)
            {
                return Requested::rejected(Unfit::Mismatch {
                    generic: index,
                    described,
                    resolved: Box::new(resolved),
                });
            }
        }
        // The output requested, as far as it is known: a `list<T, 3>`
        // with `T` not yet said is a list of three of anything.
        let written_packs = written_packs(&public.generics, &requested_types);
        let output_arguments: Vec<_> = public
            .generics
            .iter()
            .zip(&explicit)
            .zip(requested_types)
            .map(|((generic, inferred), requested)| match generic.kind {
                GenericKind::Plain | GenericKind::Type if value_call => {
                    requested.unwrap_or(Argument::Type(Type::Unknown))
                }
                _ => inferred.clone(),
            })
            .collect();
        let output_map = ordinary_arguments(&public.generics, &output_arguments);
        let place: Option<Type> = asked
            .then(|| {
                public
                    .result
                    .as_ref()
                    .map(|result| {
                        let result = with_written_packs(result, &output_map, &written_packs);
                        placed(program.normalize_keys(result), &own_generics)
                    })
                    .filter(|requested| !matches!(requested, Type::Unknown | Type::Hole))
            })
            .flatten();
        // GEN-4: an operator "owns ... generic relationships, and
        // requirements". Where its requirement says what its result may
        // be, a candidate's result is one of those.
        let mut origins = ResultOrigins::default();
        let Ok(result_sets) = self.listed_sets(
            operator,
            public,
            &map,
            &own_generics,
            (said && self.results.reports().is_some()).then_some(&mut origins),
        ) else {
            return Requested::rejected(Unfit::StorageLimit);
        };
        // GEN-6g: a candidate can take the default of any parameter.
        let keeps_call_arguments = public
            .parameters
            .iter()
            .any(|parameter| parameter.configuration || parameter.has_default)
            || reflects(&program.modules[operator.module], public);
        Requested {
            place,
            result_sets,
            origins,
            generics: if witness || keeps_call_arguments {
                explicit
            } else {
                Vec::new()
            },
            reflected_bindings,
            call_generics: if keeps_call_arguments {
                output_arguments
            } else {
                Vec::new()
            },
            type_packs: Vec::new(),
            unfit: None,
        }
    }

    /// The output a call of `operator` requests of its candidates
    /// (GEN-5), from what is known of the operator's generic parameters
    /// so far, `found`, and the type given to each of its parameters,
    /// `supplied`. `said` is true when the call writes generic
    /// arguments, which is a request in itself.
    ///
    /// GEN-8: "An operator's takes part in the output requested, in
    /// GEN-2's order: what the call writes, then what its place
    /// expects, then its arguments, and the default where none of them
    /// says." GEN-12: the arguments in the order the operator declares
    /// its parameters. GEN-2: "an abstract struct that the type decided
    /// inherits from widens the parameter to that struct". GEN-4: the
    /// operator's own requirement of its result.
    ///
    /// Named operator requirements (GEN-16) retain complete inference
    /// here. Value calls use `argument_output_requested`.
    pub(super) fn output_requested(
        &self,
        operator: OperatorRef,
        public: &Signature,
        found: Vec<Option<Argument>>,
        supplied: &[Option<&Type>],
        said: bool,
    ) -> Requested {
        self.request_output(
            operator,
            public,
            found,
            supplied,
            said,
            OutputInputs::Inferred,
        )
    }

    /// GEN-5, GEN-6, GEN-8: literal-aware calls keep generic value options
    /// without turning a literal's preliminary type into a result request.
    /// GEN-7 extends this to generic declaration bodies and instance rereads.
    /// Every candidate still checks every input.
    pub(super) fn argument_output_requested(
        &self,
        operator: OperatorRef,
        public: &Signature,
        found: Vec<Option<Argument>>,
        given: &[Given],
        said: bool,
    ) -> Requested {
        self.argument_output_with_packs(operator, public, found, given, said, &[])
    }

    /// GEN-8d: a reflected call completes its public request with the
    /// callback's packs before judging any default it would take.
    fn argument_output_with_packs(
        &self,
        operator: OperatorRef,
        public: &Signature,
        found: Vec<Option<Argument>>,
        given: &[Given],
        said: bool,
        packs: &[hir::TypePackArgument],
    ) -> Requested {
        let supplied = public_inputs(public, given);
        // GEN-2: a typed argument still decides its generic. Only literal,
        // contextual and callback readings wait for the candidate; an
        // unrelated literal flag cannot erase another argument's type.
        // GEN-7: concrete and generic-dependent calls in a generic
        // declaration body follow the same rule as non-generic bodies and
        // instance rereads (#3065).
        let mut requested = found.clone();
        let mut fixed = supplied.clone();
        let mut callback_generics = Vec::new();
        for argument in given {
            if argument.explicit.is_none()
                && (argument.by_place
                    || argument.alone.is_some()
                    || argument.by_function
                    || literal_input(&argument.value))
                && let Some(index) = argument.key.public_parameter(public)
            {
                fixed[index] = None;
                if argument.by_function {
                    for generic in &public.generics {
                        if mentions(&public.parameters[index].ty, &[generic.at]) {
                            callback_generics.push(generic.at);
                        }
                    }
                }
            }
        }
        // TYPE-14, GEN-5: `L?` collapses `L = T` and `L = T?` into the same
        // nullable type, so a later nullable parameter cannot settle `L` ahead
        // of a callback parameter that still waits for candidate selection.
        if !callback_generics.is_empty() {
            for (index, parameter) in public.parameters.iter().enumerate() {
                if let Type::Nullable(inner) = &parameter.ty
                    && let Type::Parameter { at, .. } = inner.as_ref()
                    && callback_generics.contains(at)
                {
                    fixed[index] = None;
                }
            }
        }
        self.infer_operator_inputs(public, &mut requested, &fixed);
        // GEN-6g, UNIT-8: a default in a generic body also waits for
        // the candidate to fit these inputs before inferring its types.
        self.request_output(
            operator,
            public,
            found,
            &supplied,
            said,
            OutputInputs::Value(requested, packs),
        )
    }

    /// GEN-4: keep the original members so a selection report can
    /// distinguish an output parameter from a coincidentally equal input.
    pub(super) fn result_memberships(
        &self,
        operator: OperatorRef,
        public: &Signature,
    ) -> Option<Vec<SourceUse>> {
        let Some(Type::Parameter { at, .. }) = &public.result else {
            return None;
        };
        let module = &self.env.program.modules[operator.module];
        let declaration = &module.declarations[operator.declaration];
        let condition = declaration.written_condition(self.env.program)?;
        let mut sets = Vec::new();
        result_sets(self.env.program, &condition, *at, &mut sets);
        Some(sets)
    }

    /// Binds the packs that the functions given to the operator reflect, and the
    /// result they project (FN-8, GEN-17). Before any candidate is read it
    /// checks that the functions, tuples and values sharing a pack agree on
    /// its keys and types, that each key the signature writes is in its pack
    /// (GEN-17b), and that the operator's `requires` holds for the packs.
    /// `Ok` holds the request, with the packs in `type_packs`; an `unfit`
    /// default in it is the caller's to report.
    ///
    /// `Err(fitting)` holds the positions in `given` of the callbacks still
    /// eligible for their own checks: where the pack of one callback is at
    /// fault, those whose packs hold without it. It is empty for any other
    /// failure.
    pub(super) fn reflected_operator_call(
        &mut self,
        (operator, public, dependent): (OperatorRef, &Signature, Option<usize>),
        (name, list): (&TokenSite, &SourceUse),
        (initial, said): (Vec<Option<Argument>>, bool),
        given: &mut [Given],
    ) -> Result<Requested, Vec<usize>> {
        let program = self.env.program;
        let unit = &program.modules[operator.module];
        // GEN-8d, FN-8: only exclusions need a provisional default.
        // Keep the original request for the final, post-reflection pass.
        let mut inferred = initial.clone();
        self.infer_operator_inputs(public, &mut inferred, &public_inputs(public, given));
        let provisional = self.arguments_for_reflection(
            unit,
            &unit.declarations[operator.declaration],
            public,
            &inferred,
        );
        let operator_generics = provisional.as_slice();
        // GEN-6: candidate-only options do not supply a public slot.
        // The candidate still receives them when the call is selected.
        let public_entries = given
            .iter()
            .enumerate()
            .filter(|(_, argument)| match &argument.key {
                Key::Configuration(_) | Key::Brace(_) => {
                    argument.key.public_parameter(public).is_some()
                }
                Key::Generic(_) => argument.key.generic_parameter(public).is_some(),
                _ => true,
            });
        let Some(placements) = bound(
            public,
            public,
            public_entries.clone().map(|(_, argument)| argument),
            dependent,
        ) else {
            return Err(Vec::new());
        };
        let mut slots = vec![None; given.len()];
        let mut places = vec![None; given.len()];
        for ((index, _), place) in public_entries.zip(placements) {
            slots[index] = place.parameter();
            places[index] = Some(place);
        }
        let reflected = operator_packs(
            program,
            (operator.module, public),
            operator_generics,
            given,
            &slots,
        );
        let mut resolved = match reflected {
            Ok(resolved) => resolved,
            Err(fault) => {
                if matches!(fault.fault, Fault::Deferred) && spread_operands(list).next().is_some()
                {
                    self.check_deferred_spread_candidates(operator, public, name, given);
                }
                self.operator_pack_fault((name, list), given, &fault);
                return Err(self.fitting_callbacks(
                    (operator.module, public),
                    operator_generics,
                    given,
                    (slots, &places, fault.callback),
                ));
            }
        };
        for (index, pack) in resolved.callbacks {
            specialize_named_pack(&mut given[index].value, Some(pack));
        }
        if !self.read_forwarded_functions(
            (operator.module, public),
            given,
            &slots,
            &mut resolved.packs,
        ) {
            return Err(Vec::new());
        }
        // GEN-2, GEN-17: the callbacks that reflect one pack are held to
        // one another and to the tuples and values the call gives it.
        // A callback that forwards its own pack fixes a prefix and bounds
        // the width. The public signature states that they share it:
        // a call whose callbacks or values disagree has no candidate, even
        // where a candidate takes its own types.
        let mut found: Vec<_> = operator_generics.iter().cloned().map(Some).collect();
        let mut requested = None;
        for index in 0..public.generics.len() {
            if resolved.packs.iter().any(|pack| pack.parameter == index) {
                super::shared_packs::reflected_tuple_input(
                    public,
                    given,
                    &slots,
                    &resolved.packs,
                    index,
                    &mut found,
                    |input, pattern| {
                        if !input.by_place {
                            return false;
                        }
                        // EXPR-5, GEN-5: try the whole tuple with all the
                        // requested packs, before input inference changes
                        // any sibling binding in `found`.
                        let (map, packs) = requested.get_or_insert_with(|| {
                            let map: Vec<_> = public
                                .generics
                                .iter()
                                .zip(operator_generics)
                                .filter(|(generic, _)| {
                                    !matches!(generic.kind, GenericKind::Pack { .. })
                                })
                                .map(|(generic, argument)| (generic.at, argument))
                                .collect();
                            let (_, packs) = self.public_packs(public, operator_generics.to_vec());
                            (map, packs)
                        });
                        PackTypes::new(&public.generics, packs)
                            .project(pattern, map)
                            .is_ok_and(|place| self.fits_argument_place(input, &place, true))
                    },
                );
            }
        }
        let mut held = super::inference::tuple_pack_bindings(
            &public.generics,
            &mut found,
            &self.env.signature.generics,
        );
        held.retain(|capture| {
            resolved
                .packs
                .iter()
                .any(|pack| pack.parameter == capture.parameter)
        });
        for (slot, parameter) in public.parameters.iter().enumerate() {
            let Some(generic) = type_pack(parameter, &public.generics) else {
                continue;
            };
            let values = given
                .iter()
                .zip(&slots)
                .filter(|(_, placed)| **placed == Some(slot))
                .map(|(argument, _)| argument);
            let names: Vec<_> = values.clone().map(|value| value.key.name()).collect();
            let inputs = super::shared_packs::fixed_inputs(&resolved.packs, generic, &names);
            let entries: Vec<_> = values
                .zip(inputs)
                .enumerate()
                .map(|(position, (argument, input))| {
                    let key = argument
                        .key
                        .name()
                        .map_or(crate::hir::PackKey::Position(position), |name| {
                            crate::hir::PackKey::Name(name.to_string())
                        });
                    // GEN-3, GEN-4, EXPR-5: supply the leading places
                    // before deciding if the public pack is known.
                    let ty = input
                        .map(|ty| self.without_empty_splices_in(ty))
                        .unwrap_or_else(|| argument.ty().clone());
                    (key, ty)
                })
                .collect();
            if entries.iter().all(|(_, ty)| whole(ty))
                && !held.iter().any(|pack| pack.parameter == generic)
            {
                held.push(crate::hir::TypePackArgument::keyed(generic, entries));
            }
        }
        if let Err(conflict) = self.hold_reflected_packs(
            public,
            given,
            &slots,
            (resolved.packs.clone(), resolved.reflectors.clone()),
            &mut held,
            None,
        ) {
            if let super::shared_packs::PackConflict::Tuple(at, message) = conflict {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::TYPE_MISMATCH,
                    at,
                    message,
                    "GEN-17",
                ));
                return Err(Vec::new());
            }
            let wanted = super::call_terms::Wanted {
                named_spread: None,
                said: None,
                place: None,
                among: None,
                explicit_result: false,
                lifted: None,
                callback: None,
            };
            let report = self.no_one_candidate(
                (name.text.as_ref(), Location::new(self.env.file, name.span)),
                public,
                (given, &wanted),
                (true, &[]),
            );
            self.results.diagnostics.emit(report);
            return Err(Vec::new());
        }
        held.sort_by_key(|pack| pack.parameter);
        resolved.packs = held;
        let at = Location::new(self.env.file, name.span);
        let packs = PackTypes::new(&public.generics, &resolved.packs);
        let mut request = self.argument_output_with_packs(
            operator,
            public,
            initial,
            given,
            said,
            &resolved.packs,
        );
        if request.unfit.is_some() {
            return Ok(request);
        }
        let generics = &request.generics;
        // GEN-10: a newly resolved result is a request even without
        // a written generic argument or expected result type.
        let newly_bound: Vec<_> = public
            .generics
            .iter()
            .zip(&inferred)
            .zip(generics)
            .filter_map(|((generic, before), value)| {
                (before.is_none() && !matches!(value, Argument::Type(Type::Unknown | Type::Hole))
                    && !matches!(value, Argument::Constant(c) if matches!(c.value, crate::types::ConstantValue::Unknown)))
                    .then_some(generic.at)
            })
            .collect();
        let map: Vec<_> = public
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(generics)
            .collect();
        if let Some(missing) =
            packs.written_member_fault(self.env.program, unit, operator.declaration, &map)
        {
            self.pack_member_fault(at, &missing);
            return Err(Vec::new());
        }
        let before = self.results.diagnostics.len();
        self.check_pack_requirements(
            at,
            (operator.module, operator.declaration),
            (generics, &resolved.packs),
            &[],
            |typer, requirement| {
                let wanted = Wanted {
                    named_spread: None,
                    place: request.place.as_ref(),
                    among: intersect_results(request.result_sets.iter().cloned()),
                    explicit_result: said,
                    lifted: None,
                    said: None,
                    callback: None,
                };
                let any = !typer.value_candidates(operator).is_empty();
                let mut report = typer
                    .no_one_candidate(
                        (name.text.as_ref(), at),
                        public,
                        (given, &wanted),
                        (any, &[]),
                    )
                    .with_note(requirement.message);
                report.related.extend(requirement.related);
                report
            },
        );
        if self.results.diagnostics.len() != before {
            return Err(Vec::new());
        }
        if let Some(result) = &public.result
            && (result.any_part(&|part| matches!(part, Type::PackMember { .. }), &|_| false)
                || (!newly_bound.is_empty() && mentions(result, &newly_bound)))
        {
            match packs.project(result, &map) {
                Ok(ty) if whole(&ty) => request.place = Some(ty),
                Ok(_) => {}
                Err(missing) => {
                    self.pack_member_fault(at, &missing);
                    return Err(Vec::new());
                }
            }
        }
        request.type_packs = resolved.packs;
        Ok(request)
    }

    /// GEN-5, EXPR-2, FN-18: even if a callback's reflected arguments
    /// are not known, the settled spread has already filled every fixed
    /// input it can reach. Check which candidates can bind those arguments
    /// and omit the remaining fixed inputs before deferring selection.
    fn check_deferred_spread_candidates(
        &mut self,
        operator: OperatorRef,
        public: &Signature,
        name: &TokenSite,
        given: &[Given],
    ) {
        let candidates = self.value_candidates(operator);
        if candidates.iter().any(|&(module, _, signature)| {
            let unit = &self.env.program.modules[module];
            let dependent = dependent_slot(unit, signature);
            bound(signature, public, given, dependent).is_some_and(|places| {
                self.fixed_candidate_inputs_supplied(
                    (signature, signature),
                    (operator, public),
                    (given, &places, None),
                    None,
                )
            })
        }) {
            return;
        }
        let wanted = Wanted {
            named_spread: None,
            place: None,
            among: None,
            explicit_result: false,
            lifted: None,
            said: None,
            callback: None,
        };
        let report = self.no_one_candidate(
            (name.text.as_ref(), Location::new(self.env.file, name.span)),
            public,
            (given, &wanted),
            (!candidates.is_empty(), &[]),
        );
        self.report_branch_admission(report);
    }

    /// Read the public request and reflected keys using this trial's callback.
    pub(super) fn trial_reflected_call(
        &mut self,
        operator: OperatorRef,
        public: &Signature,
        call: &ReflectedCall,
        given: &mut [Given],
    ) -> Result<Requested, ()> {
        let unit = &self.env.program.modules[operator.module];
        let mut request = if reflects(unit, public) {
            self.reflected_operator_call(
                (operator, public, dependent_slot(unit, public)),
                (&call.name, &call.list),
                (call.found.clone(), call.said),
                given,
            )
            .map_err(drop)?
        } else {
            self.argument_output_requested(operator, public, call.found.clone(), given, call.said)
        };
        if let Some(unfit) = request.unfit.take() {
            self.results
                .diagnostics
                .emit(unfit.diagnostic(public, Location::new(self.env.file, call.name.span)));
            return Err(());
        }
        Ok(request)
    }

    /// OPS-2, GEN-10, GEN-17: the positions of the callbacks whose own
    /// reflected packs hold where the callback at `faulted` rejects the
    /// call. Each callback's pack is reflected alone ([`operator_packs`]),
    /// so the call is read again without each rejected callback until the
    /// rest hold; those are specialized to their packs for their part
    /// check. A pack so bound is shared with each input whose type names
    /// it: where such an input is not of the type the pack makes it, the
    /// callback that bound the pack is rejected too.
    fn fitting_callbacks(
        &mut self,
        operator: (usize, &Signature),
        generics: &[Argument],
        given: &mut [Given],
        (slots, places, faulted): (Vec<Option<usize>>, &[Option<Place>], usize),
    ) -> Vec<usize> {
        let (_, public) = operator;
        let mut slots = slots;
        let mut rejected = vec![faulted];
        slots[faulted] = None;
        let resolved = loop {
            match operator_packs(self.env.program, operator, generics, given, &slots) {
                Ok(resolved) => break resolved,
                Err(fault) => {
                    slots[fault.callback] = None;
                    rejected.push(fault.callback);
                }
            }
        };
        for (index, pack) in resolved.callbacks {
            specialize_named_pack(&mut given[index].value, Some(pack));
        }
        let packs = PackTypes::new(&public.generics, &resolved.packs);
        let map: Vec<_> = public
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(generics)
            .collect();
        // The packs an input fails once the bound packs are in place: each
        // a parameter type names where the input does not fit it; the
        // pack that has no member a written `Ps[key]` names (GEN-17b);
        // and a value pack whose entries are not of its types or not as
        // many, none included (FN-8, GEN-10).
        let mut failed: Vec<Location> = Vec::new();
        // The packs no remaining callback bound, as one a rejected callback
        // reflects: what their members are is not known here.
        let discarded: Vec<Location> = public
            .generics
            .iter()
            .enumerate()
            .filter(|(index, generic)| {
                matches!(generic.kind, GenericKind::Pack { .. })
                    && !resolved.packs.iter().any(|pack| pack.parameter == *index)
            })
            .map(|(_, generic)| generic.at)
            .collect();
        // FN-8b: the entry that each argument of a value pack takes.
        let mut entries = vec![None; given.len()];
        for (pack, taken) in pack_arguments(public, &resolved.packs, &slots) {
            let names = taken.iter().map(|&at| given[at].key.name());
            for (&at, entry) in taken.iter().zip(entries_by_name(&pack.keys, names)) {
                entries[at] = Some((pack, entry));
            }
        }
        let placed = given.iter().zip(&slots).zip(places).zip(entries);
        for (((argument, slot), place), entry) in placed {
            let Some(parameter) = slot.map(|slot| &public.parameters[slot]) else {
                continue;
            };
            if argument.by_function || matches!(parameter.ty, Type::Function(_)) {
                continue;
            }
            if let (Some(Place::Pack(..)), Some(generic)) =
                (place, type_pack(parameter, &public.generics))
            {
                let Some((pack, entry)) = entry else {
                    continue;
                };
                let fits = (pack.types.get(entry))
                    .is_some_and(|ty| !whole(ty) || self.input_fits(argument, ty, &parameter.name));
                if !fits {
                    failed.push(public.generics[generic].at);
                }
                continue;
            }
            // Each member a pack has not fails that pack; the members
            // known are still fitted, the missing ones left unknown.
            let (ty, faults) = packs.project_known(&parameter.ty, &map, &discarded);
            let mut missing = 0;
            for fault in &faults {
                let generic = match fault {
                    MemberFault::Missing { pack, .. } => {
                        public.generics.iter().find(|generic| generic.name == *pack)
                    }
                    MemberFault::KeyKind { .. } => None,
                };
                match generic {
                    Some(generic) => {
                        failed.push(generic.at);
                        missing += 1;
                    }
                    None => failed.extend(named_packs(&parameter.ty)),
                }
            }
            // A position left unknown, by a missing member or a discarded
            // pack, takes anything: the known ones are still fitted.
            let known = missing == faults.len() && !open(&ty);
            if known && !self.input_fits(argument, &ty, &parameter.name) {
                failed.extend(named_packs(&parameter.ty));
            }
        }
        for (slot, parameter) in public.parameters.iter().enumerate() {
            let Some(generic) = type_pack(parameter, &public.generics) else {
                continue;
            };
            let Some(pack) = resolved.packs.iter().find(|pack| pack.parameter == generic) else {
                continue;
            };
            let count = places
                .iter()
                .filter(|place| matches!(place, Some(Place::Pack(at, _)) if *at == slot))
                .count();
            if pack.types.len() != count {
                failed.push(public.generics[generic].at);
            }
        }
        (0..given.len())
            .filter(|&index| {
                let Some(slot) = slots[index].filter(|_| !rejected.contains(&index)) else {
                    return false;
                };
                let Type::Function(template) = &public.parameters[slot].ty else {
                    return true;
                };
                template
                    .named_pack
                    .as_ref()
                    .is_none_or(|reflects| !failed.contains(&reflects.at))
            })
            .collect()
    }

    /// True when `argument` fits the parameter type `ty` as selection
    /// fits it: in context, so that the `1` of a tuple literal is an
    /// `f64` where one is expected (EXPR-5). The trial's reading and its
    /// reports are taken back. One that cannot be read again is taken to
    /// fit.
    fn input_fits(&mut self, argument: &Given, ty: &Type, name: &str) -> bool {
        if open(ty) || (whole(argument.ty()) && agree(ty, argument.ty())) {
            return true;
        }
        if argument.retried && !self.may_reread() {
            return true;
        }
        let mark = self.mark();
        let value = if argument.retried || argument.alone.is_some() {
            self.read_source_with_fit(
                argument.source(),
                argument_place(ty, argument.source()),
                super::expressions::ExpressionFit::InputPattern,
            )
        } else {
            argument.value.clone()
        };
        if !self.lifted_window(ty, true, &value, Takes::Parameters)
            && !self.lifted_atomic(ty, true, &value, Takes::Parameters)
            && !self.lifted_fixed_list(ty, &value)
        {
            let ty = fitted_input_pattern(&value, ty).unwrap_or_else(|| ty.clone());
            self.fit_input(value, &ty, &format!("the parameter `{name}`"));
        }
        let fits = !self.results.diagnostics.as_slice()[mark.results.diagnostics..]
            .iter()
            .any(|diagnostic| {
                diagnostic.severity == Severity::Error
                    && diagnostic.code.as_str() != codes::READING_LIMIT
            });
        self.take_back(mark, false);
        fits
    }
}
