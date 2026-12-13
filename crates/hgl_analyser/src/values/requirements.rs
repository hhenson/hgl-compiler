//! `requires`: whether a declaration's condition holds for the generic
//! arguments it is called or applied with, and the operations a generic
//! body may call because its requirements name them (GEN-3, GEN-7,
//! GEN-15, GEN-16). Part of the typing pass ([`super`]).

mod categories;
mod fields;
mod finite;
mod solving;

pub(crate) use categories::Categories;
pub(super) use fields::{field_types, field_view, over_fields};
use finite::{FiniteDomains, FiniteSlot};
use solving::TrialFacts;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::SourceUse;
use crate::body::{
    Term, TokenSite,
    terms::{
        Aggregate, CollectionMode, CoreName, Head, Literal, NameKey, Operand, Predicate, Primitive,
        Role as InputRole, TypeConstructor,
    },
};
use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location, Severity};
use hgl_source::FileId;

use super::Typer;
use super::candidates::{AtInstance, Given, Wanted};
use super::dependent_packs::PackTypes;
use super::fit::{open, whole};
use super::forwarded_packs::{visit_anonymous_bodies, walk_nested_calls};
use super::inference::{fixed, mentions, placed, unsaid};
use super::operands::ungrouped;
use super::operators::{Requested, from_place, has_generic_configuration_default, unreadable};
use crate::constant::Scope;
use crate::declared::{
    names_parameter, same_type, substitute_with_members, substitute_within, weight,
};
use crate::hir::{self, Callee, Expr, ExprKind, Form, ValueCategory};
use crate::instance_set::{InstanceKey, by_value};
use crate::program::{
    Binding, Declaration, DeclarationKind, LocalKind, OperatorRef, Phase, Program, Role,
};
use crate::types::{
    Argument, Constant, ConstantValue, Detail, GenericKind, GenericParameter, NamedKind, Signature,
    Type,
};
use crate::{codes, error};

impl Declaration {
    /// GEN-3: an incomplete requires clause has an insertion site,
    /// but no condition for the solver to test.
    pub(super) fn written_condition(&self, program: &Program) -> Option<SourceUse> {
        // A cold TYPE-18 query outside a declaration uses an ownerless stand-in.
        self.owner?;
        self.requirement(program)
            .filter(|node| node.store.origin(node.site()).is_written())
    }
}

impl SourceUse {
    /// GEN-15: test an operation beneath transparent constraint groups.
    pub(super) fn condition_term(&self) -> Self {
        let term = self.view().own().used.term;
        self.to(crate::body::Use {
            term,
            at: self.body().term_site(term),
        })
    }

    /// GEN-3: a comparison or membership between requirement operands.
    pub(super) fn relation(&self) -> bool {
        matches!(
            self.predicate(),
            Some(Predicate::Equal | Predicate::NotEqual | Predicate::Membership | Predicate::Is)
        )
    }

    /// GEN-10: a universal or existential test, distinct from a pack loop.
    pub(super) fn quantifier(&self) -> Option<CollectionMode> {
        match self.term() {
            Term::Iterate {
                collect: mode @ (CollectionMode::All | CollectionMode::Any),
                ..
            } => Some(*mode),
            _ => None,
        }
    }

    /// GEN-10: the name bound on each pass of a quantifier.
    pub(super) fn quantifier_name(&self) -> Option<&TokenSite> {
        let Term::Iterate { binders, .. } = self.term() else {
            return None;
        };
        binders.first()?.name.as_ref()
    }

    /// GEN-3: a generic option can occupy a written type name. A lexical
    /// reference alone also represents an expression or a Boolean condition.
    fn named_type(&self) -> bool {
        crate::body::walk::form(self.body(), self.used) == crate::body::WrittenForm::NamedType
    }

    /// FN-7, GEN-16: types written directly on parameters or operands. GEN-17
    /// also permits an index when it resolves to a pack member.
    pub(super) fn source_type(&self) -> bool {
        if !self.direct() {
            return false;
        }
        match self.term() {
            Term::Ref(NameKey::Builtin(_)) => true,
            Term::Apply {
                head: Head::Primitive(Primitive::Type(kind)),
                ..
            } => !matches!(kind, TypeConstructor::Pack | TypeConstructor::Function(_)),
            _ => self.named_type(),
        }
    }

    /// GEN-17: a direct pack index in a requirement.
    fn index_operand(&self) -> bool {
        self.direct()
            && matches!(
                self.term(),
                Term::Apply {
                    head: Head::Identity(CoreName::GetItem),
                    ..
                }
            )
    }

    /// GEN-3: a written set of alternatives for membership.
    pub(super) fn constraint_set(&self) -> bool {
        self.direct() && self.view().aggregate() == Some(Aggregate::Braces)
    }

    /// GEN-3: a category literal on the right of a relation.
    fn category_operand(&self) -> bool {
        matches!(self.term(), Term::Atom(Literal::Category(_)))
    }

    /// GEN-13: preserve the direct-query check pending #1630.
    fn type_query_operand(&self) -> bool {
        self.direct()
            && matches!(
                self.term(),
                Term::Apply {
                    head: Head::Primitive(Primitive::TypeQuery),
                    ..
                }
            )
    }

    /// GEN-13: the unqualified name in a direct type query.
    fn queried_name(&self) -> Option<Self> {
        if !self.type_query_operand() {
            return None;
        }
        let subject = ungrouped(self.operand(Operand::Sole)?);
        (subject.is_name() && !subject.qualified()).then_some(subject)
    }

    /// GEN-16: the written argument types, excluding the callee and result.
    fn requirement_operands(&self) -> impl Iterator<Item = Self> {
        self.view()
            .inputs()
            .iter()
            .filter(|i| i.role == InputRole::Positional)
            .filter_map(|i| self.view().child_use(i.value).map(super::Written::retain))
    }

    /// GEN-16: an absent arrow leaves the result unconstrained. A written
    /// arrow without a readable type makes the entire requirement unreadable.
    fn requirement_result(
        &self,
        read: impl FnOnce(&SourceUse) -> Option<Type>,
    ) -> Option<Option<Type>> {
        let Some(input) = self
            .view()
            .inputs()
            .iter()
            .find(|input| input.role == InputRole::Operand(Operand::Result))
        else {
            return Some(None);
        };
        read(&self.child(input.value)?).map(Some)
    }

    /// GEN-10 and GEN-15: the surrounding quantifiers and connectives.
    fn enclosing_conditions(&self) -> impl Iterator<Item = Self> {
        self.body()
            .parents
            .ancestors(self.used.term)
            .map(|used| self.to(used))
    }
}

impl<'a> Typer<'a> {
    /// GEN-7 and GEN-13: a concrete reread retains the lexical type of a
    /// forwarded value. Specialize dependent types with the caller's bindings.
    pub(super) fn forwarded_instance_types(
        &self,
        written: &SourceUse,
        named: &[(usize, SourceUse)],
    ) -> Vec<(usize, Type)> {
        let instance = self.env.instance();
        if instance.is_empty() {
            return Vec::new();
        }
        let map: Vec<_> = instance
            .iter()
            .map(|(at, argument)| (*at, argument))
            .collect();
        let positional = written
            .view()
            .inputs()
            .iter()
            .filter(|input| input.role == InputRole::Generic)
            .enumerate()
            .filter_map(|(index, input)| Some((index, written.child(input.value)?)));
        positional
            .chain(named.iter().cloned())
            .filter_map(|(index, source)| {
                let source = source.ungrouped();
                if !source.is_name() {
                    return None;
                }
                let Binding::Local {
                    at,
                    kind: LocalKind::GenericParameter,
                } = self.binding(&source)?
                else {
                    return None;
                };
                let ty = instance_value_type(
                    self.env.program,
                    &self.env.signature.generics,
                    &map,
                    self.env.inputs.generic_value_types,
                    *at,
                )?;
                Some((index, ty))
            })
            .collect()
    }

    /// GEN-13: capture concrete type evidence before substituting a written
    /// struct application's value arguments.
    pub(super) fn application_value_types(&self, arguments: &[Argument]) -> Vec<(usize, Type)> {
        let instance = self.env.instance();
        if instance.is_empty() {
            return Vec::new();
        }
        let map: Vec<_> = instance
            .iter()
            .map(|(at, argument)| (*at, argument))
            .collect();
        types_of_forwarded_values(
            self.env.program,
            &self.env.signature.generics,
            &map,
            self.env.inputs.generic_value_types,
            arguments,
        )
    }

    /// GEN-3: each type written in the declaration being read is held
    /// to the `requires` of the structs it applies, at any depth.
    ///
    /// The type is read as it is written. GEN-2: "A struct application
    /// supplies all or none". Where it writes generic arguments each is
    /// read where it stands, as a call's is; where it writes none each
    /// parameter has its default. An argument that is written is never
    /// taken for the default.
    pub(super) fn applications(&mut self) {
        let program = self.env.program;
        for written in program.owner_annotations(self.env.declaration.typing_owner()) {
            let mut found = Vec::new();
            struct_applications(&written.ty, &mut found);
            if !found
                .iter()
                .any(|(struct_, _)| required(program, *struct_).is_some())
            {
                continue;
            }
            // Each argument is held as the value it is (`crate::constant`),
            // however the type writes it, or as the default it takes.
            // Body-level applications whose `type(...)` arguments are still
            // deferred are checked once `written_type_at` resolves them.
            for (struct_, arguments) in &found {
                if arguments.iter().any(|argument| match argument {
                    Argument::Type(ty) => crate::constant::type_has_deferred_query(ty),
                    Argument::Constant(constant) => {
                        crate::constant::has_deferred_type_query(&constant.value)
                    }
                    Argument::NoResult => false,
                }) {
                    continue;
                }
                self.requires_met(written.at, *struct_, arguments);
            }
        }
    }

    /// GEN-3: checks `requires` on struct applications inside `ty` whose
    /// deferred `type(...)` arguments have just resolved in a body (TYPE-18).
    pub(super) fn check_resolved_struct_applications(&mut self, at: Location, ty: &Type) {
        let mut found = Vec::new();
        struct_applications(ty, &mut found);
        for (struct_, arguments) in &found {
            if required(self.env.program, *struct_).is_some() {
                self.requires_met(at, *struct_, arguments);
            }
        }
    }

    /// The generic value parameters of the declaration being read that
    /// its `requires` binds, each where it is declared with the constant
    /// it is bound to ([`Typer::bound`]).
    ///
    /// GEN-3: "A positive conjunctive equality may bind one unresolved
    /// generic from known data; under negation/disjunction it only tests
    /// already-resolved data." An equality of a generic value parameter
    /// with a constant, `M == .slow` or `.slow == M`, alone or joined to
    /// the rest by `&&`, binds the parameter to the constant's value as
    /// one of the parameter's type; one under `!` or `||`, and a
    /// membership, binds nothing.
    pub(super) fn bindings(&self) -> Vec<(Location, Argument)> {
        let Some(condition) = self.env.declaration.written_condition(self.env.program) else {
            return Vec::new();
        };
        let mut relations = Vec::new();
        conjoined_relations(&condition, &mut relations);
        let own: Vec<Location> = self.env.generic_locations();
        let mut bound: Vec<(Location, Argument)> = Vec::new();
        // GEN-3, GEN-6: a positive bool term states the same bound as
        // `flag == true`, and its negation as `flag == false`.
        fn bool_terms(node: &SourceUse, found: &mut Vec<(TokenSite, bool)>) {
            let node = &node.condition_term();
            match node.predicate() {
                Some(Predicate::And) => {
                    for side in node.parts() {
                        bool_terms(&side, found);
                    }
                }
                None if matches!(node.term(), Term::Ref(_)) => {
                    if let Some(name) = node.name() {
                        found.push((name, true));
                    }
                }
                Some(Predicate::Not) => {
                    let Some(inside) = node
                        .operand(Operand::Sole)
                        .map(|part| part.condition_term())
                    else {
                        return;
                    };
                    if matches!(inside.term(), Term::Ref(_))
                        && let Some(name) = inside.name()
                    {
                        found.push((name, false));
                    }
                }
                _ => {}
            }
        }
        let mut terms = Vec::new();
        bool_terms(&condition, &mut terms);
        for (name, value) in terms {
            if let Some(generic) = self.env.signature.generics.iter().find(|generic| {
                generic.name == name.text.as_ref()
                    && matches!(
                        generic.kind,
                        GenericKind::Value(Type::Scalar(crate::types::Scalar::Bool))
                    )
            }) {
                bound.push((
                    generic.at,
                    Argument::Constant(Constant {
                        text: value.to_string(),
                        value: ConstantValue::Bool(value),
                    }),
                ));
            }
        }
        for relation in relations {
            if relation.predicate() != Some(Predicate::Equal) {
                continue;
            }
            let Some((ref left, ref right)) = relation.predicate_pair() else {
                continue;
            };
            // The generic value parameter a lone name is.
            let parameter = |operand: &SourceUse| {
                let Binding::Local { at, .. } = operand
                    .named_type()
                    .then(|| self.binding(operand))
                    .flatten()?
                else {
                    return None;
                };
                self.env.signature.generics.iter().find(|generic| {
                    generic.at == *at && matches!(generic.kind, GenericKind::Value(_))
                })
            };
            let (generic, constant) = match (parameter(left), parameter(right)) {
                (Some(generic), None) => (generic, right),
                (None, Some(generic)) => (generic, left),
                _ => continue,
            };
            let GenericKind::Value(ty) = &generic.kind else {
                continue;
            };
            let Ok(value) = self.source_constant(constant, Some(ty)) else {
                continue;
            };
            if !crate::constant::worked_out(&value)
                || value.names_one_of(&own)
                || bound.iter().any(|(at, _)| *at == generic.at)
            {
                continue;
            }
            bound.push((
                generic.at,
                Argument::Constant(Constant {
                    text: constant.text().trim().to_string(),
                    value,
                }),
            ));
        }
        bound
    }

    /// Bind generic value arguments from the callee's positive conjunctive
    /// equalities, revisiting them until no more can be resolved. A fallback
    /// default is known data, but values derived from fallbacks remain
    /// replaceable by a binding from non-default data.
    pub(super) fn generic_value_equalities(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        found: &mut [Option<Argument>],
        fallback: &mut [bool],
    ) {
        let Some(condition) = declaration.written_condition(self.env.program) else {
            return;
        };
        let mut conjuncts = Vec::new();
        super::quantifiers::positive(&condition, &mut conjuncts);
        let own: Vec<Location> = generics.iter().map(|generic| generic.at).collect();
        for _ in 0..=generics.len() {
            let before = (found.to_vec(), fallback.to_vec());
            for relation in &conjuncts {
                if relation.predicate() != Some(Predicate::Equal) {
                    continue;
                }
                let Some((ref left, ref right)) = relation.predicate_pair() else {
                    continue;
                };
                let parameter = |operand: &SourceUse| {
                    let Binding::Local { at, .. } = operand
                        .named_type()
                        .then(|| self.binding(operand))
                        .flatten()?
                    else {
                        return None;
                    };
                    generics.iter().enumerate().find(|(_, generic)| {
                        generic.at == *at && matches!(generic.kind, GenericKind::Value(_))
                    })
                };
                let available = |index: usize| found[index].is_none() || fallback[index];
                let (index, constant, source) = match (parameter(left), parameter(right)) {
                    (Some((index, _)), None) if available(index) => (index, right, None),
                    (None, Some((index, _))) if available(index) => (index, left, None),
                    (Some((left_index, _)), Some((right_index, _))) => {
                        match (
                            available(left_index),
                            available(right_index),
                            found[left_index].is_some(),
                            found[right_index].is_some(),
                        ) {
                            (true, false, _, true) => (left_index, right, Some(right_index)),
                            (false, true, true, _) => (right_index, left, Some(left_index)),
                            (true, true, false, true) => (left_index, right, Some(right_index)),
                            (true, true, true, false) => (right_index, left, Some(left_index)),
                            _ => continue,
                        }
                    }
                    _ => continue,
                };
                let GenericKind::Value(ty) = &generics[index].kind else {
                    continue;
                };
                let resolved: Vec<Argument> = found
                    .iter()
                    .map(|argument| argument.clone().unwrap_or(Argument::Type(Type::Unknown)))
                    .collect();
                let map: Vec<_> = own.iter().copied().zip(&resolved).collect();
                let expected = substitute_within(ty, &map);
                let Ok(value) =
                    self.instance_default_value(constant.view(), &expected, (generics, &resolved))
                else {
                    continue;
                };
                if !crate::constant::worked_out(&value) || value.names_one_of(&own) {
                    continue;
                }
                found[index] = Some(Argument::Constant(Constant {
                    text: constant.text().trim().to_string(),
                    value,
                }));
                fallback[index] = source.is_some_and(|source| fallback[source]);
            }
            if found == before.0 && fallback == before.1 {
                break;
            }
        }
    }

    /// SOURCE-2 and GEN-7: the known type bound on a yield time's
    /// parameter, where its declaration states a finite set of types.
    pub(super) fn yield_time_types(&self, parameter: Location) -> Option<Vec<Type>> {
        let condition = self.env.declaration.written_condition(self.env.program)?;
        let own: Vec<Location> = self.env.generic_locations();
        self.type_bound(&condition, parameter, &own)
    }

    /// GEN-3 and GEN-7: the one concrete type a positive requirement allows
    /// for a generic parameter of this declaration.
    pub(super) fn singleton_type_bound(&self, ty: &Type) -> Option<Type> {
        let Type::Parameter { at, .. } = ty else {
            return None;
        };
        let own: Vec<Location> = self.env.generic_locations();
        if !own.contains(at) {
            return None;
        }
        let condition = self.env.declaration.written_condition(self.env.program)?;
        let bound = self.type_bound(&condition, *at, &own)?;
        let [only] = bound.as_slice() else {
            return None;
        };
        Some(only.clone())
    }

    /// A positive bound on `parameter` in `condition`. A conjunction
    /// holds only within each known bound. A disjunction has a bound
    /// only if each alternative has one. Unknown comparisons keep a
    /// member in the bound.
    fn type_bound(
        &self,
        condition: &SourceUse,
        parameter: Location,
        own: &[Location],
    ) -> Option<Vec<Type>> {
        let condition = &condition.condition_term();
        match condition.predicate() {
            Some(
                Predicate::Membership | Predicate::Is | Predicate::Equal | Predicate::NotEqual,
            ) => {
                let (at, members) = self.stated_membership(condition, own, false)?;
                if at != parameter {
                    return None;
                }
                members
                    .into_iter()
                    .map(|member| match member {
                        Argument::Type(ty) => Some(ty),
                        Argument::Constant(_) | Argument::NoResult => None,
                    })
                    .collect()
            }
            Some(Predicate::And | Predicate::Or) => {
                let (left, right) = condition.predicate_pair()?;
                let left = self.type_bound(&left, parameter, own);
                let right = self.type_bound(&right, parameter, own);
                if condition.predicate() == Some(Predicate::And) {
                    match (left, right) {
                        (Some(mut left), Some(right)) => {
                            left.retain(|ty| {
                                right
                                    .iter()
                                    .any(|other| same_type(ty, other) != Some(false))
                            });
                            Some(left)
                        }
                        (left, right) => left.or(right),
                    }
                } else if condition.predicate() == Some(Predicate::Or) {
                    let mut left = left?;
                    left.extend(right?);
                    Some(left)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// A relation that names the known members of one generic parameter.
    fn stated_membership(
        &self,
        relation: &SourceUse,
        own: &[Location],
        dependent_types: bool,
    ) -> Option<(Location, Vec<Argument>)> {
        let (left, right) = relation.predicate_pair()?;
        let Binding::Local { at, .. } = left.named_type().then(|| self.binding(&left)).flatten()?
        else {
            return None;
        };
        let generic = self
            .env
            .signature
            .generics
            .iter()
            .find(|generic| generic.at == *at)?;
        let within = relation.predicate() == Some(Predicate::Membership) && right.constraint_set();
        // A set can name another ordinary type parameter. Its alternatives
        // are supplied by that parameter's own finite domain (GEN-3, GEN-7).
        let type_at = |node: &SourceUse| -> Option<Type> {
            let ty = strip_null(self.env.written_of(node.owner, node.used)?.clone())?;
            let ordinary = dependent_types
                && within
                && matches!(&ty, Type::Parameter { at, .. }
                if self.env.signature.generics.iter().any(|p| p.at == *at && matches!(p.kind, GenericKind::Type | GenericKind::Plain)));
            (whole(&ty) && (ordinary || !mentions(&ty, own))).then_some(ty)
        };
        let equal = relation.predicate() == Some(Predicate::Equal);
        let members: Vec<Argument> = match &generic.kind {
            GenericKind::Type | GenericKind::Plain if within => right
                .parts()
                .map(|member| type_at(&member).map(Argument::Type))
                .collect::<Option<Vec<_>>>()?,
            GenericKind::Type | GenericKind::Plain if equal => {
                vec![Argument::Type(type_at(&right)?)]
            }
            GenericKind::Value(ty) if within => right
                .parts()
                .map(|member| {
                    let value = self.source_constant(&member, Some(ty)).ok()?;
                    (crate::constant::worked_out(&value) && !value.names_one_of(own)).then(|| {
                        Argument::Constant(Constant {
                            text: member.text().trim().to_string(),
                            value,
                        })
                    })
                })
                .collect::<Option<Vec<_>>>()?,
            _ => return None,
        };
        (!members.is_empty()).then_some((generic.at, members))
    }

    /// The types an operator's requirement admits for its result, with
    /// the call's generic arguments `map` in place: for `operator
    /// convert<T, V, O>(value: V) -> O requires O in {T, result<T,
    /// error>}` called as `convert<f64>(count)`, an `f64` and a
    /// `result<f64, error>`. `None` when the operator states none, or
    /// one of them still names a generic parameter.
    ///
    /// The requirement is read where it is `O in {types}` for the bare
    /// parameter `O` the result is, alone or joined to others by `&&`:
    /// where several are so joined, the result is in every set.
    pub(super) fn result_among(
        &self,
        operator: OperatorRef,
        public: &Signature,
        map: &[(Location, &Argument)],
        own: &[Location],
    ) -> Option<Vec<Type>> {
        let Some(Type::Parameter { at, .. }) = &public.result else {
            return None;
        };
        let module = &self.env.program.modules[operator.module];
        let declaration = &module.declarations[operator.declaration];
        let condition = declaration.written_condition(self.env.program)?;
        let mut sets = Vec::new();
        result_sets(self.env.program, &condition, *at, &mut sets);
        // The types one set admits; `None` for a set with a member that
        // is no type, or that still names a generic parameter. Such a
        // set says nothing here.
        let types_of = |set: &SourceUse| -> Option<Vec<Type>> {
            let mut types = Vec::new();
            for member in set.parts() {
                if !member.source_type() {
                    return None;
                }
                // What the `read` pass said the type written there
                // means.
                let written = self.env.program.written_of(member.owner, member.used)?;
                let ty = placed(substitute_within(&written.ty, map), own);
                if !whole(&ty) {
                    return None;
                }
                types.push(ty);
            }
            Some(types)
        };
        // Requirements joined by `&&` all hold: the result is in every
        // set.
        let mut among: Option<Vec<Type>> = None;
        for set in &sets {
            let Some(types) = types_of(set) else {
                continue;
            };
            among = Some(match among {
                None => types,
                Some(mut among) => {
                    among.retain(|ty| types.contains(ty));
                    among
                }
            });
        }
        among
    }

    /// Reports a `requires` that does not hold where a function is
    /// called, or a struct applied, with `generics` for its generic
    /// parameters. `at` is the call or the type, and `given` what it
    /// says of the generic value parameters.
    ///
    /// GEN-3: "A call of a function whose `requires` does not hold with
    /// the generic arguments the call resolves is rejected, and so is
    /// an application of a struct whose `requires` does not hold with
    /// its arguments." Nothing is reported where it cannot be told
    /// ([`requires_holds`]). A named operator requirement is told for a
    /// generic parameter of the declaration being read too: it holds
    /// where that declaration states it (GEN-7). `false` keeps an
    /// unproved reflected argument symbolic after reporting its failure.
    pub(super) fn requires_met(
        &mut self,
        at: Location,
        callee: (usize, usize),
        generics: &[Argument],
    ) -> bool {
        self.requires_met_with_types(at, callee, generics, &[])
    }

    /// GEN-13: a reread can retain types of values forwarded by name.
    pub(super) fn requires_met_with_types(
        &mut self,
        at: Location,
        callee: (usize, usize),
        generics: &[Argument],
        value_types: &[(usize, Type)],
    ) -> bool {
        if !self.check_forwarded_slots(at, callee, (generics, &[]), value_types) {
            return true;
        }
        // GEN-16: a `requires` that names no operator requirement begins
        // no whole test of its own, so a repeat an earlier test met must
        // not name its cycle here: the records of a whole test belong to
        // that test's report. A test underway keeps its own.
        self.solver.clear_idle_rejections();
        let past_requiring = self.solver.past_requiring();
        let cycles_before = self.solver.cycles();
        let Some((condition, held, unvalued)) = self.requires_for_trial(
            callee,
            (generics, &[]),
            None,
            TrialFacts {
                value_types,
                ..TrialFacts::default()
            },
        ) else {
            return true;
        };
        // A construction that writes its generic arguments,
        // `Sized<str>(value: "x")`, writes a type, of which the same
        // has been reported ([`applications`]).
        if unmet_reported(self.results.diagnostics, at) {
            return true;
        }
        // GEN-16: a cycle found under the test of this `requires` is
        // its rejection, already reported where the test began: the
        // call is reported no `requires.unmet` beside it.
        if self.solver.cycles() > cycles_before {
            return true;
        }
        let program = self.env.program;
        let own: Vec<Location> = self.env.generic_locations();
        // A struct applied with a generic parameter of the declaration
        // being read is told for each instance ([`instances_hold`]).
        let function =
            program.modules[callee.0].declarations[callee.1].kind != DeclarationKind::Struct;
        match held {
            Some(false) => {
                let mut report = unmet(program, callee, at, &condition);
                // GEN-16: the test that began at this call's requirement
                // left a candidate out as a repeat: the report names the
                // candidate and the requirement that came back to it.
                if let Some(note) = self.cycle_note() {
                    report = report.with_rule("GEN-3, GEN-16").with_note(note);
                }
                self.results.diagnostics.emit(report);
            }
            // GEN-7: a generic body "is judged once, where it is declared,
            // by what its `requires` states, and never again for the
            // generic arguments a call of it gives" (hhenson/hgl_spec#144:
            // so is a call in it of another generic function).
            None if function && (passes_on(generics, &own) || reflects(generics, &own)) => {
                return self.check_stated_requirements(
                    at,
                    callee,
                    (generics, &[]),
                    Some(&condition),
                );
            }
            // GEN-13: a requirement tested past [`REQUIRING`] is why it
            // is not told, and the call is not taken to hold. A struct
            // applied with the declaration's own parameters, `Only<T>?`
            // in `Outer<T>`, is told for each instance ([`instances_hold`]).
            None if self.solver.past_requiring() > past_requiring
                && !passes_on(generics, &own)
                && !reflects(generics, &own) =>
            {
                self.report_past_requiring(past_requiring, at);
            }
            None if unvalued && !passes_on(generics, &own) => self
                .results
                .diagnostics
                .emit(untold(program, callee, at, &condition)),
            _ => {}
        }
        true
    }

    /// GEN-3 and GEN-10: a function that receives resolved type packs
    /// must have a requirement known to hold for those types. Report
    /// both a false condition and a form this pass cannot judge. An
    /// unproved reflected member returns `false` as `requires_met` does.
    pub(super) fn pack_requires_met(
        &mut self,
        at: Location,
        callee: (usize, usize),
        generics: &[Argument],
        type_packs: &[hir::TypePackArgument],
    ) -> bool {
        self.pack_requires_met_with_types(at, callee, (generics, type_packs), &[])
    }

    /// GEN-10 and GEN-13: retain the types of values beside the packs.
    pub(super) fn pack_requires_met_with_types(
        &mut self,
        at: Location,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        value_types: &[(usize, Type)],
    ) -> bool {
        if !self.check_forwarded_slots(at, callee, (generics, type_packs), value_types) {
            return true;
        }
        if type_packs.iter().any(|pack| {
            pack.forwarded_from.is_some_and(|source| {
                !pack
                    .types
                    .iter()
                    .any(|ty| matches!(ty, Type::Parameter { at, .. } if *at == source))
            })
        }) {
            // GEN-10 tuple captures keep a marker and must prove the
            // callee's requirements under the body's own constraints.
            // GEN-17: a function parameter's reflected shape is supplied
            // by the caller of the enclosing declaration.
            return true;
        }
        let member_fault = std::cell::RefCell::new(None);
        let past_requiring = self.solver.past_requiring();
        let cycles_before = self.solver.cycles();
        let Some((condition, held, unvalued)) = self.requires_for_trial(
            callee,
            (generics, type_packs),
            Some(&member_fault),
            TrialFacts {
                value_types,
                ..TrialFacts::default()
            },
        ) else {
            return true;
        };
        if let Some(fault) = member_fault.into_inner() {
            self.pack_member_fault(at, &fault);
            return true;
        }
        if unmet_reported(self.results.diagnostics, at) {
            return true;
        }
        // GEN-16: a cycle found under the test of this `requires` is
        // its rejection, already reported where the test began.
        if self.solver.cycles() > cycles_before {
            return true;
        }
        let program = self.env.program;
        let own: Vec<_> = self.env.generic_locations();
        let report = match held {
            Some(true) => return true,
            Some(false) => unmet(program, callee, at, &condition),
            None if passes_on(generics, &own)
                || reflects(generics, &own)
                || packs_pass_on(type_packs, &own) =>
            {
                return self.check_stated_requirements(
                    at,
                    callee,
                    (generics, type_packs),
                    Some(&condition),
                );
            }
            // GEN-13: a requirement tested past [`REQUIRING`] is why.
            None if self.solver.past_requiring() > past_requiring => {
                self.report_past_requiring(past_requiring, at);
                return true;
            }
            None if unvalued => untold(program, callee, at, &condition),
            None => untold_with_reason(
                program,
                callee,
                at,
                &condition,
                "this compiler cannot judge the condition for these type packs",
            ),
        };
        self.results.diagnostics.emit(report);
        true
    }

    /// EXPR-5 and GEN-13: fit forwarded values before testing any callee
    /// condition. Struct applications with symbolic arguments are checked
    /// by the instance walk when it has the concrete bindings.
    fn check_forwarded_slots(
        &mut self,
        at: Location,
        callee: (usize, usize),
        (generics, packs): (&[Argument], &[hir::TypePackArgument]),
        value_types: &[(usize, Type)],
    ) -> bool {
        let program = self.env.program;
        if let Some(report) =
            forwarded_type_mismatch(program, callee, at, generics, (value_types, &[]))
        {
            self.results.diagnostics.emit(report);
            return false;
        }
        if program.modules[callee.0].declarations[callee.1].kind != DeclarationKind::Struct
            && !forwarded_slots(program, callee, generics, &self.env.generic_locations()).is_empty()
        {
            let before = self.results.diagnostics.len();
            self.check_stated_requirements(at, callee, (generics, packs), None);
            return self.results.diagnostics.len() == before;
        }
        true
    }

    /// GEN-10, ERR-9: an existential known to be false rejects the call
    /// before its missing binding is reported as an unresolved result.
    pub(super) fn pack_requires_rejects(
        &mut self,
        at: Location,
        callee: (usize, usize),
        generics: &[Option<Argument>],
        type_packs: &[hir::TypePackArgument],
    ) -> bool {
        if type_packs.is_empty()
            || type_packs
                .iter()
                .any(|pack| pack.forwarded_from.is_some() || pack.infer_from_arguments)
        {
            return false;
        }
        let Some((_, condition)) = required(self.env.program, callee) else {
            return false;
        };
        let mut conjuncts = Vec::new();
        super::quantifiers::positive(&condition, &mut conjuncts);
        if !conjuncts
            .iter()
            .any(|node| node.quantifier() == Some(CollectionMode::Any))
        {
            return false;
        }
        let generics: Vec<_> = generics
            .iter()
            .map(|argument| argument.clone().unwrap_or(Argument::Type(Type::Unknown)))
            .collect();
        let cycles_before = self.solver.cycles();
        let Some((condition, Some(false), _)) =
            self.requires_told_with_packs(callee, &generics, type_packs, None)
        else {
            return false;
        };
        // GEN-16: a cycle found under the test is its rejection,
        // already reported where the test began.
        if self.solver.cycles() > cycles_before {
            return false;
        }
        if !unmet_reported(self.results.diagnostics, at) {
            self.results
                .diagnostics
                .emit(unmet(self.env.program, callee, at, &condition));
        }
        true
    }

    /// Each member of `combination`, by the generic parameter it is of:
    /// `` `T` = `str` ``.
    fn members_named(&self, combination: &[(Location, Argument)]) -> Vec<String> {
        combination
            .iter()
            .map(|(at, member)| {
                let parameter = self
                    .env
                    .signature
                    .generics
                    .iter()
                    .find(|generic| generic.at == *at)
                    .map_or("_", |generic| generic.name.as_str());
                let member = match member {
                    Argument::Type(ty) => ty.to_string(),
                    Argument::Constant(constant) => constant.text.clone(),
                    Argument::NoResult => "none".to_string(),
                };
                format!("`{parameter}` = `{member}`")
            })
            .collect()
    }

    /// The rejection of a call at `at`, in the generic body being read, of
    /// `callee` with `generics`, which pass on the body's own generic
    /// parameters, where what the body's `requires` states of those does
    /// not make the callee's `requires`, `condition`, known to hold.
    /// `None` where it does.
    ///
    /// GEN-7: "It is judged once, where it is declared, by what its
    /// `requires` states" (hhenson/hgl_spec#144: a call of another generic
    /// function whose `requires` the body's own stated requirements do not
    /// make known to hold rejects where the body is declared). What the
    /// body states: an equality that binds a parameter (GEN-3), or a bound
    /// on the type of a value parameter (GEN-7c, GEN-13), and a
    /// membership, every member of which, and every combination of them
    /// for two parameters, must make the callee's `requires` hold. So under
    /// `requires Y in {i64, f64}` a call of `inner<X>` under `requires X in
    /// {i64, f64}` holds, and under a superset it does not; under
    /// `requires Y == 1.0` one of `one_only` under `requires X == 1.0`
    /// holds. A named operator requirement the callee states is answered
    /// by the body's own (GEN-16).
    fn check_stated_requirements(
        &mut self,
        at: Location,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        condition: Option<&SourceUse>,
    ) -> bool {
        let program = self.env.program;
        let own: Vec<Location> = self.env.generic_locations();
        let evidence_types = generics
            .iter()
            .filter_map(|argument| match argument {
                Argument::Type(ty) => Some(ty),
                _ => None,
            })
            .chain(type_packs.iter().flat_map(|pack| &pack.types))
            .collect::<Vec<_>>();
        let values: Vec<_> = own
            .iter()
            .copied()
            .filter(|at| passes_value_on(generics, *at))
            .collect();
        let forwarded: Vec<_> = generics.iter().filter_map(forwarded_parameter).collect();
        let dependencies = self.stated_member_dependencies(&evidence_types, &values);
        let reflected = evidence_types.iter().any(|ty| {
            ty.any_part(
                &|part| matches!(part, Type::PackMember { pack, .. } if own.contains(pack)),
                &|_| false,
            )
        });
        let branches = self.call_domains();
        let sources: Vec<_> = branches
            .iter()
            .map(|domains| {
                let sources = domains.value_sources(&forwarded);
                let relevant: Vec<_> = own
                    .iter()
                    .copied()
                    .filter(|at| {
                        sources.contains(at) || passes_on(generics, &[*at])
                            || packs_pass_on(type_packs, &[*at])
                            || self.env.signature.generics.iter().any(|generic| {
                                sources.contains(&generic.at)
                                    && matches!(&generic.kind, GenericKind::Value(ty) if mentions(ty, &[*at]))
                            })
                    })
                    .collect();
                (sources, relevant)
            })
            .collect();
        let slots = if condition.is_none() {
            forwarded_slots(program, callee, generics, &own)
        } else {
            Vec::new()
        };
        let mut trials = Vec::new();
        for (domains, (sources, relevant)) in branches.iter().zip(&sources) {
            let choices = domains.call_choices(relevant, &dependencies, sources);
            if choices.is_empty() {
                trials.push((domains, relevant, Vec::new()));
            } else {
                trials.extend(
                    domains
                        .call_trials(&choices)
                        .into_iter()
                        .map(|trial| (domains, relevant, trial)),
                );
            }
            if trials.len() > crate::INSTANCES {
                break;
            }
        }
        let bound = self.flow.bound.clone();
        let name = &program.modules[callee.0].declarations[callee.1].name;
        let body = &self.env.declaration.name;
        let mut remaining = crate::INSTANCES;
        let mut tried = false;
        let cannot_prove = |reason| {
            if let Some(condition) = condition {
                untold_with_reason(program, callee, at, condition, reason)
            } else {
                error(
                    Category::Type,
                    codes::TYPE_MISMATCH,
                    at,
                    format!(
                        "the forwarded generic arguments of `{name}` cannot be checked: {reason}"
                    ),
                    "EXPR-5",
                )
            }
        };
        if trials.len() > remaining {
            self.results.diagnostics.emit(cannot_prove(
                "the analyser's limit on combinations of stated requirements was reached",
            ));
            return !reflected;
        }
        for (domains, relevant, trial) in &trials {
            let mut combination = Vec::new();
            let mut value_types = Vec::new();
            for (slot, argument) in trial {
                match (slot, argument) {
                    (FiniteSlot::Parameter(at), _) => combination.push((*at, argument.clone())),
                    (FiniteSlot::ValueType(at), Argument::Type(ty)) => value_types.push((*at, ty)),
                    _ => {}
                }
            }
            let given: Vec<(Location, &Argument)> = bound
                .iter()
                .chain(&combination)
                .map(|(at, argument)| (*at, argument))
                .collect();
            // GEN-13: the declared source slot narrows explicit bounds
            // even when this trial supplies no value.
            if value_types.iter().any(|(at, trial_type)| {
                let actual = given
                    .iter()
                    .find_map(|(parameter, argument)| match argument {
                        Argument::Constant(constant) if parameter == at => Some(&constant.value),
                        _ => None,
                    });
                self.env
                    .signature
                    .generics
                    .iter()
                    .find(|generic| generic.at == *at)
                    .and_then(|generic| {
                        declared_value_type(program, generic, &given)
                            .or_else(|| value_argument_type(program, generic, actual?, &given))
                    })
                    .is_some_and(|actual| same_type(&actual, trial_type) == Some(false))
            }) {
                continue;
            }
            let projected = domains.with_trial_keys(&given);
            let domains = projected.as_ref().unwrap_or(domains);
            let Some(member_choices) = self.stated_member_choices(
                &evidence_types,
                &given,
                relevant,
                (&values, &value_types),
                domains,
            ) else {
                continue;
            };
            let (considered, member_trials) =
                domains.call_member_trials(&member_choices, trial, remaining);
            let Some(rest) = remaining.checked_sub(considered) else {
                self.results.diagnostics.emit(cannot_prove(
                    "the analyser's limit on combinations of stated requirements was reached",
                ));
                return !reflected;
            };
            remaining = rest;
            if member_trials.is_empty() {
                continue;
            }
            tried = true;
            // Keep the type by callee slot across substitution of the value.
            let callee_value_types: Vec<_> = generics
                .iter()
                .enumerate()
                .filter_map(|(index, argument)| {
                    let origin = forwarded_parameter(argument)?;
                    value_types
                        .iter()
                        .find_map(|(at, ty)| (*at == origin).then(|| (index, (*ty).clone())))
                })
                .collect();
            // ERR-9: "Failure during argument evaluation precedes later
            // admission checks": a generic argument worked out from the
            // body's parameters that fails for what the body admits.
            let made = Made {
                callee,
                generics: generics.to_vec(),
                generic_value_types: Vec::new(),
                type_packs: type_packs.to_vec(),
                constants: ConstArguments::default(),
                answers: Vec::new(),
                test_candidates: self.env.test_candidates,
                required: None,
                at,
                via: None,
            };
            if let Some(report) = argument_fails(program, &made, &given, &own) {
                self.results.diagnostics.emit(if combination.is_empty() {
                    report
                } else {
                    report.with_note(format!(
                        "for {}, which the `requires` of `{body}` admits",
                        self.members_named(&combination).join(" and ")
                    ))
                });
                return true;
            }
            let cycles_before = self.solver.cycles();
            let failed = member_trials.iter().find_map(|members| {
                let member_type = |pack, _: &str, key: &Constant| {
                    members.iter().find_map(|((at, stated), ty)| {
                        (*at == pack && stated.value.same(&key.value) == Some(true))
                            .then(|| ty.clone())
                    })
                };
                let bound = members.iter().map(|(_, ty)| weight(ty)).max().unwrap_or(1);
                let specialize =
                    |ty: &Type| substitute_with_members(ty, &given, &member_type, bound);
                let project = |ty: &Type| {
                    let ty = specialize(ty);
                    // A reflected trial can establish the identity of a
                    // parameter without choosing its concrete type (GEN-7).
                    if matches!(ty, Type::Parameter { .. })
                        && members
                            .iter()
                            .any(|(_, member)| same_type(member, &ty) == Some(true))
                    {
                        ty
                    } else {
                        placed(ty, &own)
                    }
                };
                let placed_generics = generics
                    .iter()
                    .map(|argument| match argument {
                        Argument::Type(ty) => Argument::Type(if condition.is_some() {
                            project(ty)
                        } else {
                            specialize(ty)
                        }),
                        _ => given_in(program, argument, &given, &own),
                    })
                    .collect::<Vec<_>>();
                let placed_packs = type_packs
                    .iter()
                    .cloned()
                    .map(|mut pack| {
                        pack.infer_from_arguments = false;
                        pack.place_types(project);
                        pack
                    })
                    .collect::<Vec<_>>();
                if condition.is_none() {
                    let mut types = callee_value_types.clone();
                    for &slot in &slots {
                        if types.iter().any(|(at, _)| *at == slot) {
                            continue;
                        }
                        let Some(origin) = forwarded_parameter(&generics[slot]) else {
                            continue;
                        };
                        if let Some(ty) = self.env.signature.generics.iter().find_map(|generic| {
                            (generic.at == origin)
                                .then(|| value_slot_type(generic))
                                .flatten()
                        }) {
                            types.push((slot, specialize(ty)));
                        }
                    }
                    return forwarded_type_mismatch(
                        program,
                        callee,
                        at,
                        &placed_generics,
                        (&types, &slots),
                    )
                    .map(Err);
                }
                let symbolic_member = members
                    .iter()
                    .any(|(_, ty)| matches!(ty, Type::Parameter { .. }));
                let before = self.solver.past_requiring();
                let held = self
                    .requires_for_trial(
                        callee,
                        (&placed_generics, &placed_packs),
                        None,
                        TrialFacts {
                            symbolic_member,
                            value_types: &callee_value_types,
                            ..TrialFacts::default()
                        },
                    )
                    .map(|(_, held, _)| held);
                (held != Some(Some(true))).then_some(Ok((held, before)))
            });
            let (held, before) = match failed {
                None => continue,
                Some(Ok(failed)) => failed,
                Some(Err(report)) => {
                    self.results.diagnostics.emit(report);
                    return true;
                }
            };
            let Some(condition) = condition else { continue };
            // GEN-16: a cycle found under a member's trial is its
            // rejection, already reported where the test began.
            if self.solver.cycles() > cycles_before {
                return !reflected;
            }
            // GEN-13: where the member's trial is not told for a
            // requirement tested past [`REQUIRING`], that is the reason,
            // as it is at a call that gives the member itself.
            if held != Some(Some(false)) && self.report_past_requiring(before, at) {
                return !reflected;
            }
            let mut members = self.members_named(&combination);
            for (at, ty) in value_types {
                if let Some(parameter) = self
                    .env
                    .signature
                    .generics
                    .iter()
                    .find(|param| param.at == at)
                {
                    members.push(format!("`type({})` = `{ty}`", parameter.name));
                }
            }
            let message = match (held, members.is_empty()) {
                (Some(Some(false)), false) => format!(
                    "the `requires` of `{name}` does not hold for this call for {}, which the \
                     `requires` of `{body}` admits",
                    members.join(" and ")
                ),
                (_, false) => format!(
                    "the `requires` of `{name}` is not known to hold for this call for {}, which \
                     the `requires` of `{body}` admits",
                    members.join(" and ")
                ),
                (Some(Some(false)), true) => format!(
                    "the `requires` of `{name}` does not hold for this call with what the \
                     `requires` of `{body}` binds"
                ),
                (_, true) => format!(
                    "the `requires` of `{name}` is not known to hold for this call under what the \
                     `requires` of `{body}` states"
                ),
            };
            let declared_in = &program.modules[callee.0];
            let declared = &declared_in.declarations[callee.1];
            self.results.diagnostics.emit(
                error(
                    Category::Constraint,
                    codes::REQUIRES_UNMET,
                    at,
                    message,
                    "GEN-7",
                )
                .with_related(
                    Location::new(declared_in.files[declared.file].file, condition.span()),
                    "the condition that is not known to hold",
                )
                .with_note(format!(
                    "a generic body is judged once, where it is declared, by what its \
                         `requires` states (GEN-7): state of `{body}`'s generic parameters what \
                         makes this hold"
                )),
            );
            return !reflected;
        }
        // An empty domain supplies no value to fit. The callee condition
        // still needs a witness under the stated finite requirements.
        if !tried && condition.is_some() {
            self.results.diagnostics.emit(cannot_prove(
                "no combination satisfies the stated finite requirements",
            ));
            return !reflected;
        }
        true
    }

    /// Positive equality and membership constrain a GEN-17 member's
    /// type. An `each` over the same pack's keys constrains every member.
    fn stated_pack_members(&self) -> Vec<StatedPackMember> {
        let Some(condition) = self.env.declaration.written_condition(self.env.program) else {
            return Vec::new();
        };
        let mut terms = Vec::new();
        conjoined_terms(
            &condition,
            &|kind| kind.relation() || kind.quantifier() == Some(CollectionMode::All),
            &mut terms,
        );
        self.stated_pack_member_terms(&terms)
    }

    /// Read reflected bounds in the current GEN-7c branch.
    fn stated_pack_member_terms(&self, terms: &[SourceUse]) -> Vec<StatedPackMember> {
        if !self
            .env
            .signature
            .generics
            .iter()
            .any(|slot| matches!(slot.kind, GenericKind::Pack { .. }))
        {
            return Vec::new();
        }
        let mut members = Vec::new();
        for term in terms {
            if term.relation() {
                members.extend(self.stated_member_bound(term));
                continue;
            }
            // An existential `any` never proves an arbitrary member's type.
            let Some(bound) = term.quantifier_name() else {
                continue;
            };
            let (Some((view, name)), Some(body)) = (
                term.iteration_domain().and_then(pack_view),
                term.iteration_body(),
            ) else {
                continue;
            };
            if view.bare_name() != Some("arg_keys") {
                continue;
            }
            let Some(Binding::Local { at, .. }) = self.binding(&name) else {
                continue;
            };
            let Some(pack) = self
                .env
                .signature
                .generics
                .iter()
                .find(|generic| generic.at == *at)
            else {
                continue;
            };
            let bound = Location::new(self.env.file, bound.span);
            let mut relations = Vec::new();
            conjoined_relations(&body, &mut relations);
            for relation in relations {
                let Some(mut member) = self.stated_member_bound(&relation) else {
                    continue;
                };
                if member.pack == pack.at
                    && matches!(member.key, StatedPackKey::One(ref key) if matches!(key.value, ConstantValue::Parameter { at, .. } if at == bound))
                {
                    member.key = StatedPackKey::Every(bound);
                    members.push(member);
                }
            }
        }
        members
    }

    /// The member and type bound stated in one GEN-3 relation.
    fn stated_member_bound(&self, relation: &SourceUse) -> Option<StatedPackMember> {
        if relation.predicate() == Some(Predicate::Membership) {
            return self.stated_member_membership(relation);
        }
        if relation.predicate() != Some(Predicate::Equal) {
            return None;
        }
        let (left, right) = relation.predicate_pair()?;
        let left = self.env.written_of(left.owner, left.used)?;
        let right = self.env.written_of(right.owner, right.used)?;
        // A relation to another member does not read either member's type.
        let readable = |given| {
            whole(given) && !given.any_part(&|ty| matches!(ty, Type::PackMember { .. }), &|_| false)
        };
        let (pack, key, given) = match (left, right) {
            (Type::PackMember { pack, key, .. }, given) if readable(given) => (pack, key, given),
            (given, Type::PackMember { pack, key, .. }) if readable(given) => (pack, key, given),
            _ => return None,
        };
        Some(StatedPackMember {
            pack: *pack,
            key: StatedPackKey::One(key.clone()),
            types: StatedMemberTypes::Equal(given.clone()),
        })
    }

    /// Ordinary parameters that supply a reflected member's stated type
    /// or key. Their memberships also constrain a call using that member
    /// (GEN-3, GEN-7, GEN-17).
    pub(super) fn stated_member_dependencies(
        &self,
        types: &[&Type],
        values: &[Location],
    ) -> Vec<Location> {
        let bounds = self.stated_pack_members();
        if bounds.is_empty() {
            return Vec::new();
        }
        let ordinary: Vec<_> = self
            .env
            .signature
            .generics
            .iter()
            .map(|slot| slot.at)
            .filter(|at| types.iter().any(|ty| mentions(ty, &[*at])))
            .collect();
        let (_, keys) = self.stated_member_keys(types, &ordinary, values, &bounds, &|_| None);
        let used: Vec<_> = bounds
            .iter()
            .filter(|member| {
                keys.iter().any(|(pack, key)| {
                    *pack == member.pack
                        && match &member.key {
                            StatedPackKey::One(stated) => {
                                stated.value.same(&key.value) != Some(false)
                            }
                            StatedPackKey::Every(_) => true,
                        }
                })
            })
            .collect();
        self.env.signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .filter(|at| {
                let one = &[*at];
                used.iter().any(|member| {
                    member.types.values().iter().any(|ty| mentions(ty, one))
                        || matches!(&member.key, StatedPackKey::One(key) if key.value.names_one_of(one))
                })
            })
            .collect()
    }

    /// The keys read by this call come first. Also include keys whose stated
    /// bounds can exclude an ordinary argument, so all parameters bounded
    /// through that same key participate in the trial.
    fn stated_member_keys(
        &self,
        types: &[&Type],
        ordinary: &[Location],
        values: &[Location],
        bounds: &[StatedPackMember],
        constant_at: &impl Fn(Location) -> Option<ConstantValue>,
    ) -> (usize, Vec<(Location, Constant)>) {
        let remember = |keys: &mut Vec<(Location, Constant)>, pack, key: &Constant| {
            let value = key.value.substituted(constant_at);
            if !keys
                .iter()
                .any(|(at, known)| *at == pack && known.value.same(&value) == Some(true))
            {
                keys.push((
                    pack,
                    Constant {
                        text: key.text.clone(),
                        value,
                    },
                ));
            }
        };
        let keys = RefCell::new(Vec::new());
        for ty in types {
            ty.any_part(
                &|part| {
                    if let Type::PackMember { pack, key, .. } = part
                        && self
                            .env
                            .signature
                            .generics
                            .iter()
                            .any(|slot| slot.at == *pack)
                    {
                        remember(&mut keys.borrow_mut(), *pack, key);
                    }
                    false
                },
                &|_| false,
            );
        }
        let mut keys = keys.into_inner();
        let used = keys.len();
        // A named key in the declaration can rule out an ordinary binding
        // even if the call uses just that parameter. An each alone promises
        // no key: an empty pack satisfies it as well.
        for bound in bounds {
            let binds_type = bound.types.values().iter().any(|ty| mentions(ty, ordinary));
            match &bound.key {
                StatedPackKey::One(key) if binds_type || key.value.names_one_of(values) => {
                    remember(&mut keys, bound.pack, key);
                }
                StatedPackKey::Every(_) if binds_type => {
                    for named in bounds {
                        if named.pack == bound.pack
                            && let StatedPackKey::One(key) = &named.key
                        {
                            remember(&mut keys, named.pack, key);
                        }
                    }
                }
                _ => {}
            }
        }
        (used, keys)
    }

    /// The finite choices a body states for the reflected members a
    /// call uses. Keep the key as well as the pack (GEN-3, GEN-7, GEN-17).
    /// None means the given ordinary bindings contradict a member's bounds.
    pub(super) fn stated_member_choices(
        &self,
        types: &[&Type],
        given: &[(Location, &Argument)],
        relevant: &[Location],
        (values, value_types): (&[Location], &[(Location, &Type)]),
        domains: &FiniteDomains,
    ) -> Option<Vec<MemberChoices>> {
        let mut bounds = domains.pack_members.clone();
        domains.add_member_bounds(&mut bounds, given, relevant, value_types)?;
        if bounds.is_empty() {
            return Some(Vec::new());
        }
        let constant_at = |at| match given.iter().find(|(declared, _)| *declared == at)?.1 {
            Argument::Constant(constant) => Some(constant.value.clone()),
            Argument::Type(_) | Argument::NoResult => None,
        };
        let (used, keys) = self.stated_member_keys(types, relevant, values, &bounds, &constant_at);
        let mut choices = Vec::new();
        for (index, (pack, key)) in keys.into_iter().enumerate() {
            let matching = bounds
                .iter()
                .filter(|member| {
                    member.pack == pack
                        && match &member.key {
                            StatedPackKey::One(stated) => {
                                stated.value.substituted(&constant_at).same(&key.value)
                                    == Some(true)
                            }
                            StatedPackKey::Every(_) => true,
                        }
                })
                .map(|member| {
                    member
                        .types
                        .values()
                        .iter()
                        .map(|ty| {
                            let ty = substitute_within(ty, given);
                            let ty = match member.key {
                                StatedPackKey::One(_) => ty,
                                StatedPackKey::Every(bound) => substitute_within(
                                    &ty,
                                    &[(bound, &Argument::Constant(key.clone()))],
                                ),
                            };
                            // GEN-3d: only a resolved strip_null contributes
                            // a type once the trial supplies its arguments.
                            strip_null(ty).unwrap_or(Type::Unknown)
                        })
                        .collect()
                })
                .collect();
            let types = self.intersect_member_bounds(matching)?;
            // Unused keys establish reachability only. Multiplying by their
            // possible types would repeat the same check of this call.
            if index < used && !types.is_empty() {
                choices.push(((pack, key), types));
            }
        }
        Some(choices)
    }

    /// Intersect all positive bounds stated for one reflected pack member
    /// regardless of conjunction order (GEN-3, GEN-7, GEN-10). Concrete
    /// bounds narrow the candidate set before open ones; open bounds never
    /// discard a type that an unresolved normalizing or open form can later
    /// become. An open type common to every bound is sufficient only if
    /// the remaining alternatives cannot supply another member type.
    /// An unproved member supplies no choices. Disjoint concrete bounds
    /// rule out this ordinary binding entirely.
    fn intersect_member_bounds(&self, bounds: Vec<Vec<Type>>) -> Option<Vec<Type>> {
        let is_concrete = |ty: &Type| {
            whole(ty)
                && !ty.any_part(
                    &|part| {
                        matches!(part, Type::Parameter { .. } | Type::PackMember { .. })
                            || matches!(
                                part,
                                Type::Function(template) if template.named_pack.is_some()
                            )
                    },
                    &|constant| constant.value.key().is_none(),
                )
        };
        let (mut closed, open): (Vec<Vec<Type>>, Vec<Vec<Type>>) = bounds
            .into_iter()
            .partition(|set| set.iter().all(is_concrete));
        let (base, closed_rest, open_rest) = if !closed.is_empty() {
            let first = closed.remove(0);
            // Only a definite mismatch excludes a trial. Equality can also
            // return unknown, which supplies no proof either way.
            if first.iter().all(|ty| {
                closed
                    .iter()
                    .any(|set| set.iter().all(|other| same_type(ty, other) == Some(false)))
            }) {
                return None;
            }
            (first, closed, open)
        } else if !open.is_empty() {
            // GEN-3, GEN-7: {T, str} and {T, f64} imply T even if T
            // itself becomes str or f64. Consider a member outside the
            // common alternatives: it must occur in every remaining set.
            let common: Vec<_> = open[0]
                .iter()
                .filter(|ty| {
                    open.iter()
                        .all(|set| set.iter().any(|other| same_type(ty, other) == Some(true)))
                })
                .cloned()
                .collect();
            let remaining: Vec<Vec<_>> = open
                .iter()
                .map(|set| {
                    set.iter()
                        .filter(|ty| {
                            !common
                                .iter()
                                .any(|known| same_type(ty, known) == Some(true))
                        })
                        .collect()
                })
                .collect();
            let exhausted = remaining.iter().any(|set| {
                set.iter().all(|ty| {
                    is_concrete(ty)
                        && remaining.iter().any(|other| {
                            other.iter().all(|candidate| {
                                same_type(ty, candidate) == Some(false)
                                    && (is_concrete(candidate)
                                        || !self.types_may_meet(ty, candidate))
                            })
                        })
                })
            });
            if !exhausted {
                return Some(Vec::new());
            }
            (common, Vec::new(), Vec::new())
        } else {
            return Some(Vec::new());
        };
        let mut intersected = Vec::new();
        for ty in base {
            if closed_rest.iter().all(|other| {
                other
                    .iter()
                    .any(|candidate| same_type(&ty, candidate) == Some(true))
            }) && open_rest.iter().all(|other| {
                other
                    .iter()
                    .any(|candidate| self.types_may_meet(&ty, candidate))
            }) && !intersected
                .iter()
                .any(|existing| same_type(existing, &ty) == Some(true))
            {
                intersected.push(ty);
            }
        }
        Some(intersected)
    }

    /// True when some valid instantiation of the enclosing generics may make
    /// `left` and `right` normalize to the same type (TYPE-9, TYPE-10, TYPE-14,
    /// TYPE-16, GEN-7). Used only so an open bound never discards a type that
    /// an unresolved normalizing or open form can later become.
    fn types_may_meet(&self, left: &Type, right: &Type) -> bool {
        fn atomic_may_unwrap(payload: &Type) -> bool {
            match payload {
                Type::Unknown
                | Type::Parameter { .. }
                | Type::PackMember { .. }
                | Type::Scalar(_)
                | Type::Error
                | Type::Result { .. }
                | Type::Atomic(_)
                | Type::Delta(_)
                | Type::Named {
                    kind: NamedKind::Enum | NamedKind::Native,
                    ..
                } => true,
                Type::Nullable(inner) => atomic_may_unwrap(inner),
                _ => false,
            }
        }
        fn delta_may_normalize(of: &Type) -> bool {
            match of {
                Type::Unknown
                | Type::Parameter { .. }
                | Type::PackMember { .. }
                | Type::Scalar(_)
                | Type::Error
                | Type::ErrorContext
                | Type::Result { .. }
                | Type::Named {
                    kind: NamedKind::Enum | NamedKind::Native,
                    ..
                }
                | Type::Delta(_)
                | Type::RollingWindow { .. }
                | Type::Tuple(_) => true,
                Type::Atomic(inner) => match inner.as_ref() {
                    // TYPE-16: `delta<atomic<W?>>` is a type of its own when W
                    // is composite, and normalizes via TYPE-9 when W is not.
                    Type::Nullable(payload) => atomic_may_unwrap(payload),
                    _ => true,
                },
                Type::Nullable(inner) => match inner.as_ref() {
                    // TYPE-16: a delta with its own identity is an ordinary
                    // value. Its nullable's delta keeps that identity too.
                    Type::Delta(payload) => delta_may_normalize(payload),
                    Type::Unknown
                    | Type::Parameter { .. }
                    | Type::PackMember { .. }
                    | Type::RollingWindow { .. }
                    | Type::Atomic(_)
                    | Type::Signal
                    | Type::Nullable(_) => true,
                    _ => false,
                },
                _ => false,
            }
        }
        let delta_can_change_shape = |ty: &Type| match ty {
            Type::Unknown | Type::Parameter { .. } | Type::PackMember { .. } => true,
            Type::Delta(inner) => delta_may_normalize(inner),
            _ => false,
        };
        if delta_can_change_shape(left) || delta_can_change_shape(right) {
            return true;
        }
        // TYPE-9: `Type::atomic(payload)` either stays `Atomic(payload)` or
        // unwraps to `payload` when `payload` is non-composite (`whole`), so
        // `atomic<T?>` can meet `i64?` or `atomic<list<i64>?>` but never `i64`
        // or `list<i64>?`.
        match (left, right) {
            (Type::Atomic(left_inner), Type::Atomic(right_inner)) => {
                return self.types_may_meet(left_inner, right_inner)
                    || (atomic_may_unwrap(left_inner) && self.types_may_meet(left_inner, right))
                    || (atomic_may_unwrap(right_inner) && self.types_may_meet(left, right_inner));
            }
            (Type::Atomic(inner), other) | (other, Type::Atomic(inner)) => {
                return atomic_may_unwrap(inner)
                    && atomic_may_unwrap(other)
                    && self.types_may_meet(inner, other);
            }
            _ => {}
        }
        let constants_may_meet = |left: &Constant, right: &Constant| {
            matches!(left.value, ConstantValue::Unknown)
                || matches!(right.value, ConstantValue::Unknown)
                || left.value.same(&right.value) != Some(false)
        };
        let is_pack_type = |ty: &Type| {
            matches!(
                ty,
                Type::Parameter { at, .. }
                    if self
                        .env.signature
                        .generics
                        .iter()
                        .find(|generic| generic.at == *at)
                        .is_none_or(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
            )
        };
        match (left, right) {
            (
                Type::Named {
                    module,
                    declaration,
                    arguments,
                    ..
                },
                Type::Named {
                    module: other_module,
                    declaration: other_declaration,
                    arguments: other_arguments,
                    ..
                },
            ) => {
                if module != other_module || declaration != other_declaration {
                    return false;
                }
                let has_pack = |args: &[Argument]| {
                    args.iter()
                        .any(|arg| matches!(arg, Argument::Type(ty) if is_pack_type(ty)))
                };
                if has_pack(arguments) || has_pack(other_arguments) {
                    return true;
                }
                arguments.len() == other_arguments.len()
                    && arguments
                        .iter()
                        .zip(other_arguments)
                        .all(|pair| match pair {
                            (Argument::Type(left), Argument::Type(right)) => {
                                self.types_may_meet(left, right)
                            }
                            (Argument::Constant(left), Argument::Constant(right)) => {
                                constants_may_meet(left, right)
                            }
                            (Argument::NoResult, Argument::NoResult) => true,
                            _ => false,
                        })
            }
            (Type::Tuple(left), Type::Tuple(right)) => {
                if left.iter().any(is_pack_type) || right.iter().any(is_pack_type) {
                    return true;
                }
                left.len() == right.len()
                    && left
                        .iter()
                        .zip(right)
                        .all(|(left, right)| self.types_may_meet(left, right))
            }
            (
                Type::List { element, size },
                Type::List {
                    element: other_element,
                    size: other_size,
                },
            ) => {
                let sizes = match (size, other_size) {
                    (Some(left), Some(right)) => {
                        constants_may_meet(left, right)
                            || left.value.same_extent(&right.value)
                            || right.value.same_extent(&left.value)
                    }
                    (Some(size), None) | (None, Some(size)) => size.value.key().is_none(),
                    (None, None) => true,
                };
                sizes && self.types_may_meet(element, other_element)
            }
            (Type::Set(left), Type::Set(right))
            | (Type::Endpoint(left), Type::Endpoint(right))
            | (Type::Delta(left), Type::Delta(right))
            | (Type::Nullable(left), Type::Nullable(right)) => self.types_may_meet(left, right),
            (
                Type::Dict { key, value },
                Type::Dict {
                    key: other_key,
                    value: other_value,
                },
            ) => self.types_may_meet(key, other_key) && self.types_may_meet(value, other_value),
            (
                Type::RollingWindow {
                    value,
                    maximum,
                    minimum,
                },
                Type::RollingWindow {
                    value: other_value,
                    maximum: other_maximum,
                    minimum: other_minimum,
                },
            ) => {
                let minimum = minimum.as_ref().unwrap_or(maximum);
                let other_minimum = other_minimum.as_ref().unwrap_or(other_maximum);
                constants_may_meet(maximum, other_maximum)
                    && constants_may_meet(minimum, other_minimum)
                    && self.types_may_meet(value, other_value)
            }
            (
                Type::Result { value, error },
                Type::Result {
                    value: other_value,
                    error: other_error,
                },
            ) => self.types_may_meet(value, other_value) && self.types_may_meet(error, other_error),
            (Type::Trace { cell: left, .. }, Type::Trace { cell: right, .. }) => {
                names_parameter(left) || names_parameter(right) || self.types_may_meet(left, right)
            }
            (Type::Function(left), Type::Function(right)) => {
                if left.value != right.value || left.reference != right.reference {
                    return false;
                }
                if left.named_pack.is_some() || right.named_pack.is_some() {
                    return true;
                }
                let left_params: Vec<_> = left.ordinary_parameters().collect();
                let right_params: Vec<_> = right.ordinary_parameters().collect();
                if left_params
                    .iter()
                    .chain(&right_params)
                    .any(|param| param.declared().is_some_and(|decl| decl.pack.is_some()))
                {
                    return true;
                }
                let results = match (&left.result, &right.result) {
                    (Some(left), Some(right)) => self.types_may_meet(left, right),
                    (None, None) => true,
                    (Some(_), None) => left.result_admits_none,
                    (None, Some(_)) => right.result_admits_none,
                };
                results
                    && left_params.len() == right_params.len()
                    && left_params
                        .iter()
                        .zip(&right_params)
                        .all(|(left, right)| self.types_may_meet(left.ty(), right.ty()))
            }
            (Type::Scalar(left), Type::Scalar(right)) => left == right,
            (Type::Signal, Type::Signal)
            | (Type::Error, Type::Error)
            | (Type::ErrorContext, Type::ErrorContext) => true,
            _ => false,
        }
    }

    /// A positive membership of a named member in a finite set of types.
    fn stated_member_membership(&self, relation: &SourceUse) -> Option<StatedPackMember> {
        let (member, set) = relation.predicate_pair()?;
        if !set.constraint_set() {
            return None;
        }
        let Type::PackMember { pack, key, .. } = self.env.written_of(member.owner, member.used)?
        else {
            return None;
        };
        let types: Vec<_> = set
            .parts()
            .map(|item| {
                let ty = self.env.written_of(item.owner, item.used)?;
                (whole(ty) && !ty.any_part(&|ty| matches!(ty, Type::PackMember { .. }), &|_| false))
                    .then(|| (*ty).clone())
            })
            .collect::<Option<_>>()?;
        (!types.is_empty()).then_some(StatedPackMember {
            pack: *pack,
            key: StatedPackKey::One(key.clone()),
            types: StatedMemberTypes::Alternatives(types),
        })
    }

    /// Reports a `requires` that does not hold, or is not told for a
    /// constant this compiler does not work out, for an instance a call
    /// at `at` makes: `callee` with `generics`, called at `made` in the
    /// body of what `at` calls ([`instances_hold`]).
    fn instance_met(
        &mut self,
        (at, made): (Location, Location),
        callee: (usize, usize),
        generics: &[Argument],
        value_types: &[(usize, Type)],
    ) {
        if let Some(report) =
            forwarded_type_mismatch(self.env.program, callee, at, generics, (value_types, &[]))
        {
            self.results
                .diagnostics
                .emit(report.with_related(made, "the generic application is here"));
            return;
        }
        let past_requiring = self.solver.past_requiring();
        let cycles_before = self.solver.cycles();
        let Some((condition, held, unvalued)) = self.requires_for_trial(
            callee,
            (generics, &[]),
            None,
            TrialFacts {
                value_types,
                ..TrialFacts::default()
            },
        ) else {
            return;
        };
        if unmet_reported(self.results.diagnostics, at) {
            return;
        }
        // GEN-16: a cycle found under the test of this `requires` is
        // its rejection, already reported where the test began.
        if self.solver.cycles() > cycles_before {
            return;
        }
        let program = self.env.program;
        let report = match held {
            Some(false) => unmet(program, callee, at, &condition),
            // GEN-13: a requirement tested past [`REQUIRING`] is why it
            // is not told, at the application that makes the instance.
            None => match self.past_requiring_since(past_requiring, at) {
                Some(report) if !limit_reported(self.results.diagnostics, at) => report,
                Some(_) => return,
                None if unvalued => untold(program, callee, at, &condition),
                None => return,
            },
            Some(true) => return,
        };
        let name = &program.modules[callee.0].declarations[callee.1].name;
        self.results.diagnostics.emit(report.with_related(
            made,
            format!(
                "`{name}` is called here, with the generic arguments this call gives the \
                 function it calls"
            ),
        ));
    }

    /// Whether the `requires` of `callee` holds with `generics` for its
    /// generic parameters: the condition, whether it holds (`None` where
    /// that is not told), and whether a constant it compares is one this
    /// compiler does not work out ([`Condition::unvalued`]). `None` for a
    /// callee that states no `requires`.
    /// GEN-18: a requirement may inspect the static function supplied at
    /// this call. Return whether such a requirement was handled here.
    pub(super) fn function_laws_met(
        &mut self,
        at: Location,
        callee: (usize, usize),
        generics: &[Argument],
        (packs, value_types): (&[hir::TypePackArgument], &[(usize, Type)]),
        arguments: &[hir::Argument],
    ) -> bool {
        let Some(condition) =
            self.env.program.modules[callee.0].declarations[callee.1].requirement(self.env.program)
        else {
            return false;
        };
        let Detail::Callable(signature) = &self.env.program.modules[callee.0].details[callee.1]
        else {
            return false;
        };
        let laws = super::law_calls::verdicts(&condition, &|node| {
            self.law_call(callee, signature, node, &|parameter| {
                arguments
                    .iter()
                    .find(|argument| argument.parameter == Some(parameter))
                    .map(|argument| &argument.value)
            })
        });
        if laws.is_empty() {
            return false;
        }
        if !self.check_forwarded_slots(at, callee, (generics, packs), value_types) {
            return true;
        }
        let cycles_before = self.solver.cycles();
        let Some((condition, held, _)) =
            self.requires_told_with_laws(callee, generics, packs, None, &laws)
        else {
            return true;
        };
        if unmet_reported(self.results.diagnostics, at) {
            return true;
        }
        // GEN-16: a cycle found under the test of this `requires` is
        // its rejection, already reported where the test began.
        if self.solver.cycles() > cycles_before {
            return true;
        }
        if held == Some(false) {
            self.results
                .diagnostics
                .emit(unmet(self.env.program, callee, at, &condition));
        } else if held.is_none() {
            self.results.diagnostics.emit(untold_with_reason(
                self.env.program,
                callee,
                at,
                &condition,
                "the function's declared law is not known for this call",
            ));
        }
        true
    }

    /// What a requirement asks of its operator's result, as the call it
    /// names would (GEN-8): the operator's result with its arrow, the
    /// types it is supplied with and the operator's defaults in place,
    /// or its arrow where those say nothing. The outer `None` is for a
    /// requirement no call meets: a default that call would take does
    /// not fit (GEN-13), or its arrow is not what the operator's result
    /// is with those in place.
    fn asked_by(&self, requirement: &Requirement) -> Option<Option<Type>> {
        let operator = requirement.operator;
        let arrow = requirement.result.as_ref();
        let Some(Detail::Callable(public)) = self.env.program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return Some(arrow.cloned());
        };
        let mut found: Vec<Option<Argument>> = vec![None; public.generics.len()];
        from_place(public, arrow, &mut found);
        let supplied = requirement_inputs(public, &requirement.operands);
        let Requested { place, unfit, .. } =
            self.output_requested(operator, public, found, &supplied, false);
        if unfit.is_some() {
            return None;
        }
        // An arrow the call's own output cannot be: see `callable`.
        if let (Some(place), Some(arrow)) = (&place, arrow)
            && !self.admits(arrow, place)
        {
            return None;
        }
        Some(place.or_else(|| arrow.cloned()))
    }

    /// What the enclosing declaration's requirements may speak for:
    /// its generic parameters, and the field value of each loop being
    /// read over a value of one (GEN-7, GEN-10).
    fn stated_for(&self) -> Vec<Location> {
        self.env
            .signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .chain(self.flow.field_items.iter().map(|(item, _, _)| *item))
            .collect()
    }

    /// The named operator requirements the enclosing declaration
    /// states: those that stand alone in its `requires`, or are joined
    /// to the rest by `&&`. One under a negation or a disjunction says
    /// nothing that holds for sure.
    ///
    /// GEN-16: "a named operator requirement tests callability with the
    /// supplied types. A result arrow constrains that operator's result
    /// type". The name is an operator when it is bound to one; a
    /// requirement supplied with what is no type is not read here.
    fn requirements(&self) -> Vec<Requirement> {
        let Some(condition) = self.env.declaration.written_condition(self.env.program) else {
            return Vec::new();
        };
        let mut calls = Vec::new();
        required_calls(&condition, &mut calls);
        let mut found: Vec<Requirement> = calls
            .iter()
            .enumerate()
            .filter_map(|(index, call)| {
                let (operator, operands, result) = self.requirement_of(call, &[])?;
                Some(Requirement {
                    index,
                    operator,
                    operands,
                    result,
                })
            })
            .collect();
        // GEN-10: the requirements the whole condition cannot hold
        // without, of the field value of each loop over a value of `S`
        // being read. They follow the others, which `answers` gives in
        // order.
        let mut index = calls.len();
        for (item, name, over) in &self.flow.field_items {
            let Type::Parameter { at: subject, .. } = over else {
                continue;
            };
            let field = Type::Parameter {
                name: name.clone(),
                at: *item,
            };
            for (operator, operands, result) in self.field_guarantees(&condition, *subject, &field)
            {
                found.push(Requirement {
                    index,
                    operator,
                    operands,
                    result,
                });
                index += 1;
            }
        }
        found
    }

    /// The operator a constraint call written in the enclosing
    /// declaration's `requires` names, the types it is supplied with and
    /// the type its arrow states, with `binding` in place of a
    /// quantifier's name. `None` for one that names no operator, or is
    /// supplied with what is no type.
    fn requirement_of(
        &self,
        call: &SourceUse,
        binding: &[(Location, Argument)],
    ) -> Option<(OperatorRef, Vec<Type>, Option<Type>)> {
        let program = self.env.program;
        // What the `read` pass said a type written here means, with a
        // quantifier's name in place.
        let type_at = |node: &SourceUse| -> Option<Type> {
            let ty = self.env.written_of(node.owner, node.used)?;
            let map: Vec<(Location, &Argument)> = binding
                .iter()
                .map(|(at, argument)| (*at, argument))
                .collect();
            Some(substitute_within(ty, &map))
        };
        let (module, declarations) = self.named_declarations(call)?;
        let declaration = declarations.iter().copied().find(|&declaration| {
            program.modules[module].declarations[declaration].kind == DeclarationKind::Operator
        })?;
        let mut operands = Vec::new();
        for part in call.requirement_operands() {
            if !part.source_type() {
                return None;
            }
            operands.push(type_at(&part)?);
        }
        let result = call.requirement_result(type_at)?;
        Some((
            OperatorRef {
                module,
                declaration,
            },
            operands,
            result,
        ))
    }

    /// GEN-10: the named operator requirements `node` cannot hold
    /// without, of `field`, a field of a value of the generic parameter
    /// declared at `subject`: those of an `each` over
    /// `field_types(S)`, `S` bound to that parameter, with its name in
    /// place of `field`. A conjunction has both sides', and a
    /// disjunction those both alternatives have, compared as resolved
    /// operations: the quantifier's name and how each is written do
    /// not matter.
    fn field_guarantees(
        &self,
        node: &SourceUse,
        subject: Location,
        field: &Type,
    ) -> Vec<(OperatorRef, Vec<Type>, Option<Type>)> {
        let node = &node.condition_term();
        match node.predicate() {
            Some(Predicate::And | Predicate::Or) => {
                let Some((left, right)) = node.predicate_pair() else {
                    return Vec::new();
                };
                let mut left = self.field_guarantees(&left, subject, field);
                let right = self.field_guarantees(&right, subject, field);
                if node.predicate() == Some(Predicate::And) {
                    left.extend(right);
                } else {
                    left.retain(|guarantee| right.contains(guarantee));
                }
                left
            }
            None if node.quantifier() == Some(CollectionMode::All) => {
                let (Some((_, name)), Some(body)) = (
                    node.iteration_domain().and_then(field_view),
                    node.iteration_body(),
                ) else {
                    return Vec::new();
                };
                // The parameter the name is bound to, however it is
                // spelled: `s::Row` names no generic parameter `Row`.
                let bound_to = match self.binding(&name) {
                    Some(Binding::Local {
                        at,
                        kind: LocalKind::GenericParameter,
                    }) => Some(*at),
                    _ => None,
                };
                let Some(bound) = node.quantifier_name() else {
                    return Vec::new();
                };
                if bound_to != Some(subject) {
                    return Vec::new();
                }
                let binding = [(
                    Location::new(self.env.file, bound.span),
                    Argument::Type(field.clone()),
                )];
                self.stated_guarantees(&body, &binding)
            }
            _ => Vec::new(),
        }
    }

    /// GEN-10: the named operator requirements the body of a quantifier
    /// cannot hold without, its name bound by `binding`. A conjunction
    /// has both sides', and a disjunction those both alternatives
    /// resolve to alike.
    fn stated_guarantees(
        &self,
        node: &SourceUse,
        binding: &[(Location, Argument)],
    ) -> Vec<(OperatorRef, Vec<Type>, Option<Type>)> {
        let node = &node.condition_term();
        match node.predicate() {
            Some(Predicate::Call) => self.requirement_of(node, binding).into_iter().collect(),
            Some(Predicate::And | Predicate::Or) => {
                let Some((left, right)) = node.predicate_pair() else {
                    return Vec::new();
                };
                let mut left = self.stated_guarantees(&left, binding);
                let right = self.stated_guarantees(&right, binding);
                if node.predicate() == Some(Predicate::And) {
                    left.extend(right);
                } else {
                    left.retain(|guarantee| right.contains(guarantee));
                }
                left
            }
            _ => Vec::new(),
        }
    }

    /// What the enclosing declaration's requirements say of a call of
    /// `operator` with the arguments `given`: `Some` when one of them
    /// is that call.
    ///
    /// GEN-7: "A generic body is checked under its stated
    /// requirements". A requirement is the call when it names the
    /// operator and is supplied with the arguments' types, each in its
    /// place: under `requires add_(T, T) -> T`, `add_(lhs, rhs)` of two
    /// `T` is a `T`, and so is `add_(rhs: b, lhs: a)`. An argument with
    /// no type of its own, a sequence or a tuple written out, is tried
    /// as the type the requirement supplies in its place: `[a] + [b]`
    /// under `requires add_(list<T>, list<T>) -> list<T>`.
    ///
    /// A requirement speaks for types of which one names a generic
    /// parameter of the declaration, its result's among them: any
    /// other call selects its candidate here, as it does in a body
    /// that has no generic parameter. `requested` is the output the
    /// call itself asks for, through the generic arguments it writes
    /// and the operator's defaults (GEN-8): a requirement that gives
    /// another is not this call. `expected` is the type the call's
    /// place expects, which chooses among requirements supplied alike.
    /// `written` is the operator's generic arguments as far as the call
    /// writes them, `make<T>()`: the requirement is one those agree
    /// with.
    pub(super) fn required(
        &mut self,
        operator: OperatorRef,
        given: &[&Given],
        (requested, expected): (Option<&Type>, Option<&Type>),
        written: Option<&[Option<Argument>]>,
    ) -> Option<Required> {
        let own = self.stated_for();
        if own.is_empty() {
            return None;
        }
        let Some(Detail::Callable(public)) = self.env.program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return None;
        };
        // EXPR-2: "Named arguments use the selected public callable's
        // parameter names". Each argument is given to one of the
        // operator's own parameters, by its position or by that
        // parameter's name (GEN-4). A name the operator does not
        // declare is an option of a candidate, which no requirement
        // speaks for.
        let mut places: Vec<RequiredPlace> = Vec::with_capacity(given.len());
        for argument in given {
            // One read as the type of its place whose first reading
            // stands was reported itself: the call is not judged here.
            if argument.by_place && !argument.retried {
                return None;
            }
            let parameter = argument.key.public_parameter(public)?;
            // A requirement names ordinary operands (GEN-16). Their
            // positions skip the configuration slots from FN-18.
            let operand = (!public.parameters[parameter].configuration).then(|| {
                public.parameters[..parameter]
                    .iter()
                    .filter(|parameter| !parameter.configuration)
                    .count()
            });
            places.push(RequiredPlace { operand, parameter });
        }
        // Past the function's bound no argument is tried, and the call
        // is left to be not judged where its candidates are read.
        if self.rereads == 0 && given.iter().any(|argument| argument.retried) {
            return None;
        }
        // What the call's place expects, where that is known.
        let wanted = expected.filter(|expected| !open(expected));
        let mut first: Option<Required> = None;
        // The argument given to each place, in the operator's order.
        let mut ordered: Vec<_> = given
            .iter()
            .zip(&places)
            .filter_map(|(&argument, place)| Some((place.operand?, argument)))
            .collect();
        ordered.sort_unstable_by_key(|&(operand, _)| operand);
        if ordered
            .iter()
            .enumerate()
            .any(|(index, &(operand, _))| index != operand)
        {
            return None;
        }
        for requirement in self.requirements() {
            // One that names a generic parameter of the declaration,
            // among the types it is supplied with or in its result:
            // `make() -> T`.
            let generic = requirement
                .operands
                .iter()
                .chain(&requirement.result)
                .any(|ty| mentions(ty, &own));
            if requirement.operator != operator
                || requirement.operands.len() != ordered.len()
                || !generic
            {
                continue;
            }
            // GEN-8: what the call requests is what it gets. Under
            // `requires window(T) -> list<T, 5>`, a `window(value)` that
            // takes the operator's default of three is another call, and
            // so is a `window<T, 5>(value)` under `requires window(T)`,
            // which asks for that default.
            let Some(asks) = self.asked_by(&requirement) else {
                continue;
            };
            if let Some(requested) = requested
                && !asks
                    .as_ref()
                    .is_some_and(|asks| self.admits(requested, asks))
            {
                continue;
            }
            // GEN-8: "A call may supply its generic arguments as a
            // generic constructor does". With them in place, what the
            // operator's own signature says of a parameter or of the
            // result is what the requirement says of it.
            if let Some(written) = written {
                // What the call does not write is left open, and agrees
                // with any: with `operator make<A, B>() -> tuple<A, B>`,
                // `make<T>()` asks for a `tuple<T, _>`, which a
                // requirement `make() -> tuple<U, T>` is not.
                let explicit: Vec<Argument> = written
                    .iter()
                    .zip(&public.generics)
                    .map(|(argument, generic)| {
                        argument.clone().unwrap_or_else(|| match generic.kind {
                            GenericKind::Value(_) => Argument::Constant(unsaid()),
                            _ => Argument::Type(Type::Unknown),
                        })
                    })
                    .collect();
                let map: Vec<(Location, &Argument)> =
                    fixed(&public.generics).zip(&explicit).collect();
                let agrees = public
                    .parameters
                    .iter()
                    .filter(|parameter| !parameter.configuration)
                    .zip(&requirement.operands)
                    .all(|(parameter, operand)| {
                        self.admits(&substitute_within(&parameter.ty, &map), operand)
                    })
                    && match (&public.result, &requirement.result) {
                        (Some(declared), Some(result)) => {
                            self.admits(&substitute_within(declared, &map), result)
                        }
                        _ => true,
                    };
                if !agrees {
                    continue;
                }
            }
            let mut supplied = true;
            for (operand, &(_, argument)) in requirement.operands.iter().zip(&ordered) {
                supplied &= if argument.retried {
                    // Read again as the type supplied; what the trial
                    // reports is taken back.
                    argument
                        .node
                        .as_ref()
                        .is_some_and(|node| self.fits_place(node, operand, false))
                } else {
                    *operand == argument.value.ty
                };
                if !supplied {
                    break;
                }
            }
            if !supplied {
                continue;
            }
            // GEN-5: "Match candidates against the requested output
            // before inputs". Of two requirements supplied alike, the
            // one whose arrow gives what the call's place expects is
            // the call: under `convert(T) -> i64 && convert(T) -> f64`
            // a place that expects an `f64` takes the second.
            let gives = match (wanted, requirement.result.as_ref().or(asks.as_ref())) {
                (Some(wanted), Some(result)) => self.admits(wanted, result),
                _ => true,
            };
            // What the call gives: what its arrow states, or where it
            // states none what the operator's defaults make its result.
            let required = Required {
                index: requirement.index,
                result: requirement.result.or(asks),
                operands: requirement.operands,
                places: places.clone(),
            };
            if gives {
                return Some(required);
            }
            // With none that gives it, the first supplied stands, and
            // its type is reported where it does not fit.
            first.get_or_insert(required);
        }
        first
    }

    /// The call of an operation the enclosing declaration requires
    /// (GEN-7): of the type the requirement's arrow states, and of no
    /// known type where it states none. No candidate is selected: that
    /// is done where the generic parameters are known. An argument
    /// whose first reading was taken back is read where it stands, as
    /// the type the requirement supplies.
    pub(super) fn call_required(
        &mut self,
        operator: OperatorRef,
        required: Required,
        given: Vec<Given>,
        mut operator_generics: Vec<Argument>,
        (form, at): (Form, Location),
    ) -> (ExprKind, Type) {
        let Required {
            index,
            result,
            operands,
            places,
        } = required;
        let public = match &self.env.program.modules[operator.module].details[operator.declaration]
        {
            Detail::Callable(public) => public,
            _ => unreachable!("a requirement names an operator signature"),
        };
        let implicit_configuration =
            operator_generics.is_empty() && has_generic_configuration_default(public);
        if implicit_configuration || !operator_generics.is_empty() {
            // The requirement supplies the ordinary operand types. A
            // brace entry is checked against those types (FN-18), so it
            // cannot redefine the generic type of an ordinary operand.
            let mut inferred = vec![None; public.generics.len()];
            from_place(public, result.as_ref(), &mut inferred);
            let supplied = requirement_inputs(public, &operands);
            if implicit_configuration {
                // A symbol has no written generic arguments. Resolve defaults
                // in the public signature with the requirement's operand types.
                let requested = self.output_requested(operator, public, inferred, &supplied, false);
                if let Some(unfit) = requested.unfit {
                    self.results.diagnostics.emit(unfit.diagnostic(public, at));
                    return (self.unselected(given, form), Type::Unknown);
                }
                operator_generics = requested.generics;
            } else {
                self.infer_operator_inputs(public, &mut inferred, &supplied);
                for (argument, found) in operator_generics.iter_mut().zip(inferred) {
                    if let Some(found) = found {
                        *argument = found;
                    }
                }
            }
        }
        let map: Vec<_> = fixed(&public.generics).zip(&operator_generics).collect();
        let configuration = places.iter().any(|place| place.operand.is_none()).then(|| {
            Box::new(hir::ConfigurationRead {
                raise: self.raise_here(),
                result: self.result_type().cloned(),
                anonymous: self.env.anonymous.is_some(),
            })
        });
        let arguments = given
            .into_iter()
            .zip(places)
            .map(|(given, place)| {
                let value = match place.operand {
                    Some(operand) if given.retried => self.argument_value(
                        given,
                        &operands[operand],
                        "the operand its requirement supplies",
                    ),
                    Some(_) => given.value,
                    None => {
                        let configuration = &public.parameters[place.parameter];
                        let ty = substitute_within(&configuration.ty, &map);
                        // Check the public place now. The candidate's
                        // place chooses its own form once it is known.
                        let value = self.argument_read(given, &ty);
                        self.fit(
                            value.clone(),
                            &ty,
                            &format!("configuration parameter `{}`", configuration.name),
                        );
                        value
                    }
                };
                hir::Argument {
                    parameter: Some(place.parameter),
                    pack: None,
                    value,
                }
            })
            .collect();
        let kind = ExprKind::Call {
            callee: Callee::Required {
                operator: (operator.module, operator.declaration),
                requirement: index,
                operator_generics,
                operator_type_packs: Vec::new(),
                configuration,
            },
            arguments,
            form,
            text: None,
            braced: Vec::new(),
            lifted: false,
        };
        (kind, result.unwrap_or(Type::Unknown))
    }
}

/// The public result fixed independently of the operator's generics. An open
/// or operand-dependent result cannot supply an arbitrary arrowed result
/// (GEN-7, GEN-16).
fn determined_public_result(public: &Signature) -> Option<Type> {
    let result = public.result.as_ref()?;
    let own: Vec<Location> = fixed(&public.generics).collect();
    (!mentions(result, &own) && whole(result)).then(|| result.clone())
}

/// GEN-16 names ordinary operand types. Output inference takes a slot
/// for every declared parameter, including FN-18 configuration slots.
fn requirement_inputs<'a>(
    signature: &Signature,
    operands: impl IntoIterator<Item = &'a Type>,
) -> Vec<Option<&'a Type>> {
    let mut operands = operands.into_iter();
    signature
        .parameters
        .iter()
        .map(|parameter| {
            if parameter.configuration {
                None
            } else {
                operands.next()
            }
        })
        .collect()
}

/// A requirement as it is read at a call ([`Typer::requirements_read`]):
/// the operator it names, the types it is supplied with, each with
/// where it is written, and the type its arrow states.
type Read = (OperatorRef, Vec<(SourceUse, Type)>, Option<Type>);

type RequirementType<'a> = dyn Fn(&SourceUse) -> Option<Type> + 'a;

/// The operator a constraint call names (GEN-16), through the binding
/// `resolve` gave its callee. `None` for a predicate, which names no
/// operator, and for a callee that binds no declaration.
fn named_operator(program: &Program, call: &SourceUse) -> Option<OperatorRef> {
    let Binding::Declarations {
        module,
        declarations,
    } = program.binding_of(call.owner, call.used)?
    else {
        return None;
    };
    let declaration = declarations.iter().copied().find(|&declaration| {
        program.modules[*module].declarations[declaration].kind == DeclarationKind::Operator
    })?;
    Some(OperatorRef {
        module: *module,
        declaration,
    })
}

/// Read a GEN-16 requirement using the types in scope at this occurrence.
pub(super) fn read_requirement(
    program: &Program,
    call: &SourceUse,
    written: &RequirementType<'_>,
) -> Option<Read> {
    let operator = named_operator(program, call)?;
    let mut operands = Vec::new();
    for part in call.requirement_operands() {
        if !part.source_type() && !part.index_operand() {
            return None;
        }
        let ty = written(&part)?;
        operands.push((part, ty));
    }
    let result = call.requirement_result(written)?;
    Some((operator, operands, result))
}

/// GEN-16: "a named operator requirement tests callability with the
/// supplied types", and "a requirement supplies types, and no place".
/// Reject an operand of a named operator requirement that is written as
/// a value, `answer(7)`, or a set, `answer({i64, str})`, where the
/// requirement is written.
///
/// A call that names no operator is a predicate, which is not a
/// requirement (GEN-18). A name that stands where a type does and is
/// none is reported by the pass that reads it (UNIT-10), and a pack
/// member `Ps[key]` is a type where the read table resolved it (GEN-17).
/// An index built on a name that nothing binds is left to the read that
/// reports the name (UNIT-10): it supplies nothing, so it is no value
/// either.
pub(crate) fn check_requirement_operands(program: &Program, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        for declaration in &module.declarations {
            let Some(clause) = declaration.written_condition(program) else {
                continue;
            };
            let file = module.files[declaration.file].file;
            for call in clause.operations().filter(|node| node.constraint_call()) {
                if named_operator(program, &call).is_none() {
                    continue;
                }
                for operand in call.requirement_operands() {
                    // GEN-17: a resolved pack member supplies a type.
                    // UNIT-10: leave an unbound index to name resolution.
                    if operand.source_type()
                        || operand.index_operand()
                            && (program.written_of(operand.owner, operand.used).is_some()
                                || !indexes_a_bound_name(program, &operand))
                    {
                        continue;
                    }
                    let what = if operand.constraint_set() {
                        "a set"
                    } else {
                        "a value"
                    };
                    diagnostics.emit(error(
                        Category::Constraint,
                        codes::REQUIREMENT_OPERAND,
                        Location::new(file, operand.span()),
                        format!("a named operator requirement supplies types, and this is {what}"),
                        "GEN-16",
                    ));
                }
            }
        }
    }
}

/// GEN-16 and UNIT-10: whether `operand`, an index written where a named
/// operator requirement supplies a type, is built on a name the program
/// binds. An index built on a name that nothing binds is already reported
/// where the name is read, `name.unknown`, and gives no basis for saying
/// the operand is a value. An index of any other shape is no name of the
/// program and stays a value.
fn indexes_a_bound_name(program: &Program, operand: &SourceUse) -> bool {
    operand
        .operand(Operand::Base)
        .is_some_and(|base| base.is_name() && program.binding_of(base.owner, base.used).is_some())
}

/// Why FMT-5 finds no conversion to text ([`Typer::text_converter`]).
pub(super) enum Unconverted {
    /// No one candidate of `convert` gives the text.
    NoCandidate,
    /// Which candidate does cannot be told.
    Untold,
}

/// A named operator requirement of a declaration (GEN-16): `add_(T, T)
/// -> T` requires that `add_` is callable with two values of `T`, and
/// that it gives a `T`.
struct Requirement {
    /// Its position among the constraint calls that hold wherever the
    /// declaration's `requires` does ([`required_calls`]).
    index: usize,
    /// The operator named.
    operator: OperatorRef,
    /// The types it is supplied with, in order.
    operands: Vec<Type>,
    /// The result its arrow states, when it has one.
    result: Option<Type>,
}

/// The requirement of the enclosing declaration that a call is
/// (GEN-7): see [`Typer::required`].
pub(super) struct Required {
    /// Its position among the declaration's requirements
    /// ([`Requirement::index`]).
    index: usize,
    /// The result its arrow states, when it has one.
    result: Option<Type>,
    /// The types it is supplied with, in the operator's order.
    operands: Vec<Type>,
    /// Each argument's two positions, in written argument order.
    places: Vec<RequiredPlace>,
}

#[derive(Clone)]
struct RequiredPlace {
    /// Position among the requirement's ordinary operands (GEN-16).
    /// A configuration argument has no operand position (FN-18).
    operand: Option<usize>,
    /// Index in the public signature, including configuration (FN-18).
    parameter: usize,
}

/// The constraint calls of a condition that hold wherever the condition
/// does: the condition itself, and each side of an `&&` (GEN-15).
fn required_calls(node: &SourceUse, calls: &mut Vec<SourceUse>) {
    let node = &node.condition_term();
    match node.predicate() {
        Some(Predicate::Call) => calls.push(node.clone()),
        Some(Predicate::And) => {
            for side in node.parts() {
                required_calls(&side, calls);
            }
        }
        _ => {}
    }
}

/// A pack and key paired with the member types admitted for this trial.
type MemberChoices = ((Location, Constant), Vec<Type>);

/// A reflected member type stated by a positive requirement (GEN-17).
#[derive(Clone)]
struct StatedPackMember {
    pack: Location,
    key: StatedPackKey,
    types: StatedMemberTypes,
}

#[derive(Clone)]
enum StatedMemberTypes {
    Equal(Type),
    Alternatives(Vec<Type>),
}

impl StatedMemberTypes {
    fn values(&self) -> &[Type] {
        match self {
            Self::Equal(ty) => std::slice::from_ref(ty),
            Self::Alternatives(types) => types,
        }
    }
}

/// One declared key, or the key parameter of a universal requirement.
#[derive(Clone)]
enum StatedPackKey {
    One(Constant),
    Every(Location),
}

/// The types a candidate's `requires` admits for every member of one of
/// its type packs: the set of `each arg in arg_keys(As) { As[arg] in
/// {...} }` (GEN-3, GEN-17). Each type may name the member's key, `arg`,
/// whose declaration is at `key`.
pub(super) struct EachMemberSet {
    /// The type pack the set constrains.
    pub(super) pack: Location,
    /// The declaration site of the pack whose keys the quantifier visits
    /// (GEN-10): the set holds of a member only under a key that pack has.
    pub(super) visited: Option<Location>,
    /// The quantified key, to be replaced by a member's own key.
    pub(super) key: Location,
    /// The types written in the set, as the candidate declares them.
    pub(super) types: Vec<Type>,
}

/// Each [`EachMemberSet`] a candidate's `requires` states, among the
/// terms that hold wherever the condition does.
pub(super) fn each_member_sets(
    program: &Program,
    module: usize,
    candidate: &Declaration,
) -> Vec<EachMemberSet> {
    let Some(condition) = candidate.written_condition(program) else {
        return Vec::new();
    };
    let declared_in = &program.modules[module];
    let file = declared_in.files[candidate.file].file;
    let written = |node: &SourceUse| {
        program
            .written_of(node.owner, node.used)
            .map(|entry| &entry.ty)
    };
    let mut terms = Vec::new();
    conjoined_terms(
        &condition,
        &|kind| kind.quantifier() == Some(CollectionMode::All),
        &mut terms,
    );
    let mut sets = Vec::new();
    for term in terms {
        // `each` itself is the first name, and the key the second.
        let Some(key) = term.quantifier_name() else {
            continue;
        };
        let key = Location::new(file, key.span);
        let (Some((view, visited)), Some(body)) = (
            term.iteration_domain().and_then(pack_view),
            term.iteration_body(),
        ) else {
            continue;
        };
        if view.bare_name() != Some("arg_keys") {
            continue;
        }
        let mut relations = Vec::new();
        conjoined_relations(&body, &mut relations);
        for relation in relations {
            if relation.predicate() != Some(Predicate::Membership) {
                continue;
            }
            let Some((member, set)) = relation.predicate_pair() else {
                continue;
            };
            if !set.constraint_set() {
                continue;
            }
            let Some(Type::PackMember {
                pack,
                key: member_key,
                ..
            }) = written(&member)
            else {
                continue;
            };
            if !matches!(member_key.value, ConstantValue::Parameter { at, .. } if at == key) {
                continue;
            }
            let Some(types) = set
                .parts()
                .map(|item| written(&item).cloned())
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            sets.push(EachMemberSet {
                pack: *pack,
                visited: match program.binding_of(visited.owner, visited.used) {
                    Some(Binding::Local { at, .. }) => Some(*at),
                    _ => None,
                },
                key,
                types,
            });
        }
    }
    sets
}

/// The relations of a condition that hold wherever the condition does
/// (GEN-15).
fn conjoined_relations(node: &SourceUse, relations: &mut Vec<SourceUse>) {
    conjoined_terms(node, &|kind| kind.relation(), relations);
}

/// Select terms only from the condition itself and the sides of `&&`.
pub(super) fn conjoined_terms(
    node: &SourceUse,
    take: &dyn Fn(&SourceUse) -> bool,
    terms: &mut Vec<SourceUse>,
) {
    let node = &node.condition_term();
    if take(node) {
        terms.push(node.clone());
    } else if node.predicate() == Some(Predicate::And) {
        for side in node.parts() {
            conjoined_terms(&side, take, terms);
        }
    }
}

/// The set of each requirement `name in {...}` in `node`: the relation
/// itself, the sides of an `&&`, and those in parentheses. Each must
/// hold, so the name is in every one of them.
fn result_sets(
    program: &Program,
    node: &SourceUse,
    parameter: Location,
    sets: &mut Vec<SourceUse>,
) {
    let node = &node.condition_term();
    match node.predicate() {
        Some(Predicate::Membership | Predicate::Is | Predicate::Equal | Predicate::NotEqual) => {
            let Some((ref left, ref right)) = node.predicate_pair() else {
                return;
            };
            let named = left.named_type()
                && matches!(
                    program.binding_of(left.owner, left.used),
                    Some(Binding::Local { at, .. }) if *at == parameter
                )
                && right.constraint_set()
                && node.predicate() == Some(Predicate::Membership);
            if named {
                sets.push(right.clone());
            }
        }
        Some(Predicate::And) => {
            for side in node.parts() {
                result_sets(program, &side, parameter, sets);
            }
        }
        _ => {}
    }
}

/// A call, in a typed body, of a function or a struct with generic
/// parameters: what it calls, what it gives those parameters, and where
/// it is written.
pub(super) struct Made {
    callee: (usize, usize),
    generics: Vec<Argument>,
    generic_value_types: Vec<(usize, Type)>,
    type_packs: Vec<hir::TypePackArgument>,
    constants: ConstArguments,
    /// What answers each requirement the callee states at this call
    /// (`hir::Answer`), with the call's generic arguments in place.
    answers: Vec<hir::Answer>,
    /// The module whose test candidates are in scope while making this call.
    test_candidates: Option<crate::TestCandidateScope>,
    /// For a call of an operation the enclosing declaration requires
    /// (`Callee::Required`), the requirement's position: what it calls
    /// is the candidate the instance's caller answers it with. `callee`,
    /// `generics` and `answers` say nothing then.
    required: Option<usize>,
    at: Location,
    /// A concrete forwarding path that exposed this call to the walk.
    via: Option<Rc<MakingPath>>,
}

type ConstArguments = crate::const_inputs::ReadInputs;

/// How many instances one call is followed to ([`crate::INSTANCES`]). A
/// recursion that gives new arguments each time, `grow<N * 2>` and
/// `grow<N * 2 + 1>` in `grow<const N: i64>`, makes instances without
/// end; what is past this many is not told, and is reported where it is
/// called from (`generic.instance_limit`).
use crate::INSTANCES;

/// How long, written out, an instance's generic arguments may grow: `S +
/// S` in `doubled<const S: str>` doubles a string at each instance. One
/// past it is not made, and is reported as [`INSTANCES`] is.
const ARGUMENTS: usize = 1 << 16;

/// How deep a type an instance's generic arguments may hold: `list<T>`
/// in `nest<T>` nests a list in a list at each instance. One past it is
/// not made, and is reported as [`INSTANCES`] is: the instances of a
/// type that grows so never end (GEN-13), and a type that deep is not
/// read further.
const NESTING: usize = 256;

/// How deep `ty` nests one type in another: one for a type that holds
/// none. It is counted with a list of what is still to look at, and not
/// by a function calling itself, so a type of any depth is counted.
fn nesting<'t>(ty: &'t Type) -> usize {
    let mut deepest = 0;
    let mut waiting: Vec<(&'t Type, usize)> = vec![(ty, 1)];
    while let Some((ty, depth)) = waiting.pop() {
        deepest = deepest.max(depth);
        let mut inside = |part: &'t Type| waiting.push((part, depth + 1));
        match ty {
            Type::Named { arguments, .. } => {
                for argument in arguments {
                    if let Argument::Type(argument) = argument {
                        inside(argument);
                    }
                }
            }
            Type::Tuple(elements) => elements.iter().for_each(&mut inside),
            Type::List { element: inner, .. }
            | Type::Set(inner)
            | Type::Endpoint(inner)
            | Type::Atomic(inner)
            | Type::Delta(inner)
            | Type::Trace { cell: inner, .. }
            | Type::Nullable(inner)
            | Type::StripNull(inner)
            | Type::RollingWindow { value: inner, .. } => inside(inner),
            Type::Dict { key, value } => {
                inside(key);
                inside(value);
            }
            Type::Result { value, error } => {
                inside(value);
                inside(error);
            }
            Type::Function(function) => function.types().for_each(&mut inside),
            Type::TypeValue
            | Type::Scalar(_)
            | Type::Parameter { .. }
            | Type::PackMember { .. }
            | Type::Signal
            | Type::Error
            | Type::ErrorContext
            | Type::Unknown => {}
        }
    }
    deepest
}

/// Tells the `requires` of each instance a call makes.
///
/// GEN-3: "A call of a function whose `requires` does not hold with the
/// generic arguments the call resolves is rejected." A call in a
/// generic body that passes on a parameter of its own, `one_only<Y>(v)`
/// in `outer<const Y: f64>`, resolves its arguments where a call gives
/// `Y` a value: `outer<2.0>(5.0)` makes `one_only<2.0>`, whose
/// `requires X == 1.0` does not hold. What is not told where the
/// generic body is read is told here, for each call that gives every
/// argument, through calls at any depth, and is reported at that call.
/// Not told is never taken to hold: one still not told for a constant
/// this compiler does not work out is reported too.
pub(super) fn instances_hold(
    program: &Program,
    mut given: Vec<Made>,
    source: &IndependentSourceBodies,
    store_keys: &mut crate::store_keys::KeyUses,
    diagnostics: &mut Diagnostics,
) {
    let declared_reports = diagnostics.len();
    // The generic parameters of `(module, declaration)`, by where each
    // is declared.
    let own = |(module, declaration): (usize, usize)| -> Vec<Location> {
        match program.modules[module].details.get(declaration) {
            Some(Detail::Callable(signature)) => signature.generics.iter().map(|g| g.at).collect(),
            Some(Detail::Struct(read)) => read.generics.iter().map(|g| g.at).collect(),
            _ => Vec::new(),
        }
    };
    // What each body makes that passes on a parameter of its own, by the
    // declaration it is the body of; and what every body makes that
    // gives every argument.
    let mut passed: HashMap<(usize, usize), Vec<Made>> = HashMap::new();
    let mut independent_roots: HashMap<_, HashSet<_>> = HashMap::new();
    // The declarations whose body gives a callee a generic argument it
    // works out from its own generic parameters.
    let mut computing: std::collections::HashSet<(usize, usize)> = std::collections::HashSet::new();
    let mut configured = std::collections::HashSet::new();
    let mut endpoint_reads = std::collections::HashSet::new();
    let mut dependent_indices = std::collections::HashSet::new();
    let mut dependent_patterns = std::collections::HashSet::new();
    // The declarations whose body has a `switch` label that names a
    // generic value parameter (CTRL-12), itself or in a constant
    // expression of it (GEN-8): what it comes to is only an instance's
    // (GEN-13), and two labels of one value reject there (CTRL-6).
    // Each concrete call of one is a root to check.
    let mut generic_value_labels = std::collections::HashSet::new();
    for (index, module) in program.modules.iter().enumerate() {
        for position in 0..module.declarations.len() {
            let mut made = Vec::new();
            let mut forwarding = false;
            if let Some(Some(body)) = module.bodies.get(position) {
                // FN-4/17: reaching the graph with a concrete callback
                // discovers the pair and consumers of its result. Its
                // provisional source role cannot supply either root.
                let roots = if program.callback_phase_bodies.contains(&(index, position)) {
                    source.body((index, position)).unwrap_or(body)
                } else {
                    body
                };
                made_in(program, roots, &mut made);
                forwarding = super::has_forwarded_calls(body);
                if has_generic_value_label(body) {
                    generic_value_labels.insert((index, position));
                }
            }
            let body_calls = made.len();
            let independent = source.body((index, position)).map(|body| {
                let mut calls = Vec::new();
                made_in(program, body, &mut calls);
                calls
                    .iter()
                    .map(|call| source_call_key(program, call))
                    .collect::<HashSet<_>>()
            });
            let declared = own((index, position));
            for (slot, default) in module
                .defaults
                .get(position)
                .into_iter()
                .flatten()
                .enumerate()
            {
                let Some(default) = default else { continue };
                if !module.declarations[position].declares_default(default) {
                    continue;
                }
                let checks_on_omission = matches!(
                    module.details.get(position),
                    Some(Detail::Callable(signature)) if signature.parameters.get(slot).is_some_and(
                        |parameter| super::operator_defaults::follows_omitted_default(parameter, default)
                    )
                );
                if checks_on_omission {
                    // UNIT-8: name resolution and dependencies have already
                    // checked the written default. A generic-dependent
                    // helper is made only where this default is used.
                    let mut default_calls = Vec::new();
                    made_by(program, &default.value, &mut default_calls);
                    made.extend(
                        default_calls
                            .into_iter()
                            .filter(|call| !default_passes_arguments(program, call, &declared)),
                    );
                } else {
                    made_by(program, &default.value, &mut made);
                }
            }
            // A struct a type written in it applies, a field's or a
            // parameter's (GEN-3: "an application of a struct whose
            // `requires` does not hold with its arguments").
            // TST-1: a test's own declaration sees the test's candidates.
            let scope = module.declarations[position]
                .test_only
                .then(|| crate::TestCandidateScope::of(program, module))
                .flatten();
            for written in program.owner_annotations(module.declarations[position].typing_owner()) {
                applied_in(&written.ty, written.at, scope, &mut made);
            }
            if !declared.is_empty()
                && super::operator_defaults::selects_configuration(program, module, position)
            {
                configured.insert((index, position));
            }
            if super::node_endpoint_reads(module, position, None) {
                endpoint_reads.insert((index, position));
            }
            if !declared.is_empty()
                && module
                    .bodies
                    .get(position)
                    .and_then(Option::as_ref)
                    .is_some_and(|body| {
                        super::has_dependent_index(program, (index, position), body)
                    })
            {
                dependent_indices.insert((index, position));
            }
            if !declared.is_empty()
                && module
                    .bodies
                    .get(position)
                    .and_then(Option::as_ref)
                    .is_some_and(|body| {
                        crate::formatting::has_dependent_formatting(
                            program,
                            (index, position),
                            body,
                        )
                    })
            {
                dependent_patterns.insert((index, position));
            }
            for (call_index, call) in made.into_iter().enumerate() {
                // FN-19 and GEN-7: in a body that forwards packs, a call
                // given an entry not yet read has a type no instance has.
                // Each instance reads the entry, and the forwarding walk
                // finds the call there with its type.
                if forwarding && call_index < body_calls && reads_pending_entry(&call) {
                    continue;
                }
                // ERR-9: a generic argument the body works out from its
                // own parameters, `times<(M * 2)>`, may fail where an
                // instance gives them: each is followed.
                if call
                    .generics
                    .iter()
                    .any(|argument| !computed(argument, &declared).is_empty())
                {
                    computing.insert((index, position));
                }
                let needs_instance = call_index < body_calls
                    && independent
                        .as_ref()
                        .is_some_and(|calls| !calls.contains(&source_call_key(program, &call)));
                if call.required.is_some()
                    || needs_instance
                    || passes_on(&call.generics, &declared)
                    // GEN-17: `Only<Ps[key]>` is told with the pack an
                    // instance is given.
                    || reflects(&call.generics, &declared)
                    || call
                        .type_packs
                        .iter()
                        .any(|pack| pack.forwarded_from.is_some())
                {
                    passed.entry((index, position)).or_default().push(call);
                } else {
                    let checks_const_inputs = call.constants.limit.is_some()
                        || call.constants.outgrown
                        || !call.constants.values.is_empty();
                    // A concrete reread checks the calls whose inputs changed.
                    // This call already has its own independent checking root.
                    if call_index < body_calls && (independent.is_some() || checks_const_inputs) {
                        independent_roots
                            .entry((index, position))
                            .or_default()
                            .insert(source_call_key(program, &call));
                    }
                    given.push(call);
                }
            }
        }
        for body in module
            .test_bodies
            .iter()
            .flatten()
            .chain(&module.store_body)
        {
            made_in(program, body, &mut given);
        }
        // A struct a type written in a test's statements applies, a
        // local's `Outer<i64>?` among them, as one written in a
        // declaration is, with the test's candidates in view (TST-1). A
        // declaration written in the test is the declaration walk's: its
        // `Outer<T>?` is told for each instance.
        let scope = crate::TestCandidateScope::of(program, module);
        for test in 0..module.tests.len() {
            for written in program.test_annotations(module, test) {
                applied_in(&written.ty, written.at, scope, &mut given);
            }
        }
        if let Some(run) = &module.run_body {
            made_by(program, &run.call, &mut given);
        }
        for constant in module.constants.iter().flatten() {
            made_by(program, &constant.value, &mut given);
        }
    }
    // The declarations whose calls reach a `requires` with what they
    // are given: an instance of any other makes none to tell.
    // A body that works out a generic argument from its own parameters
    // is followed for the instances it makes, whose evaluation may fail;
    // every body that passes its parameters on, whose instances may never
    // end (GEN-13: "Where the instances of one declaration never end when
    // the program is compiled, the program rejects"); and a body with a
    // call whose candidate each instance selects, which reaches the
    // candidate's.
    let mut reaching: std::collections::HashSet<(usize, usize)> = program
        .modules
        .iter()
        .enumerate()
        .flat_map(|(index, module)| {
            (0..module.declarations.len())
                .filter(|&position| module.selects_per_instance(position))
                .map(move |position| (index, position))
        })
        .chain(passed.keys().copied())
        .chain(computing)
        .chain(configured.iter().copied())
        .chain(endpoint_reads.iter().copied())
        .chain(dependent_indices.iter().copied())
        .chain(dependent_patterns.iter().copied())
        .chain(program.const_demands.keys().copied())
        .chain(program.generic_field_loops.iter().copied())
        .chain(program.generic_store_bodies.iter().copied())
        .chain(crate::type_values::instance_declarations(program))
        .chain(crate::key_types::instance_declarations(program))
        .chain(super::sizes::instance_declarations(program))
        .chain(deferring_declarations(program))
        .collect();
    loop {
        let more: Vec<(usize, usize)> = passed
            .iter()
            .filter(|(declared, _)| !reaching.contains(*declared))
            .filter(|(_, calls)| {
                calls.iter().any(|call| {
                    // What a requirement calls is known where the body's
                    // declaration is called: any candidate may be it.
                    call.required.is_some()
                        || required(program, call.callee).is_some()
                        || reaching.contains(&call.callee)
                })
            })
            .map(|(declared, _)| *declared)
            .collect();
        if more.is_empty() {
            break;
        }
        reaching.extend(more);
    }
    let test_body = |(module, declaration): (usize, usize), test_candidates: Option<_>| {
        test_candidates.is_some()
            && program.modules[module]
                .bodies
                .get(declaration)
                .is_some_and(Option::is_some)
    };
    let checks_instance = |callee, generics: &[Argument], test_candidates| {
        reaching.contains(&callee)
            || test_body(callee, test_candidates)
            || generics.contains(&Argument::NoResult)
            || generic_value_labels.contains(&callee)
    };
    // The instances the calls that give every argument make, each once
    // with every call it is made from: two calls of `wrap<1>` are one
    // instance of it.
    let mut roots: Vec<(Made, Vec<InstanceRoot>)> = Vec::new();
    let mut root_of: HashMap<InstanceKey, usize> = HashMap::new();
    for mut made in given
        .into_iter()
        .filter(|made| checks_instance(made.callee, &made.generics, made.test_candidates))
    {
        // A root whose input could not be read can still check the inputs
        // already known. Only exhaustion while following instances is a limit.
        let key = instance_key(program, &made);
        let from = InstanceRoot {
            at: made.at,
            via: made.via.take(),
        };
        match root_of.get(&key) {
            Some(&root) => roots[root].1.push(from),
            None => {
                root_of.insert(key, roots.len());
                roots.push((made, vec![from]));
            }
        }
    }
    if roots.is_empty() {
        return;
    }
    let tables: Vec<_> = program.modules.iter().map(super::tables).collect();
    let empty = Signature {
        generics: Vec::new(),
        parameters: Vec::new(),
        result: None,
        reference: false,
    };
    let mut rejected_calls = InstanceCallRejections::default();
    // GEN-7 reports a rejection once at each call written outside every
    // generic body. An instance a walk has told for one of those calls is
    // not told again for it: a call found inside a forwarding instance
    // starts a walk of its own that its root's walk can repeat. So each
    // instance a walk follows carries the root's calls not yet told it.
    let mut told = HashSet::<(InstanceKey, Location)>::new();
    for (root, all_calls) in roots {
        let root_key = instance_key(program, &root);
        let untold =
            |told: &HashSet<(InstanceKey, Location)>, key: &InstanceKey, calls: &[usize]| {
                calls
                    .iter()
                    .copied()
                    .filter(|&call| !told.contains(&(key.clone(), all_calls[call].at)))
                    .collect::<Vec<_>>()
            };
        let root_untold = untold(&told, &root_key, &(0..all_calls.len()).collect::<Vec<_>>());
        if root_untold.is_empty() {
            continue;
        }
        // Each instance this one makes followed once, by what it is: its
        // callee and its arguments, the root's own among them.
        let mut seen: std::collections::HashSet<InstanceKey> =
            std::collections::HashSet::from([root_key]);
        let mut waiting = std::collections::VecDeque::from([(root, None, root_untold)]);
        let mut parents = Vec::new();
        // How many instances of each declaration this one has made.
        let mut followed: HashMap<(usize, usize), usize> = HashMap::new();
        let mut exhausted = false;
        while let Some((made, parent, making)) = waiting.pop_front() {
            // TIME-8: source locations shared by other instances do not erase
            // the fixed store inputs of this making call. The guard restores
            // the outer context on every exit from this iteration.
            let _store_inputs = program.store_input_scope(made.callee, &made.constants.values);
            let root_calls: Vec<InstanceRoot> =
                making.iter().map(|&call| all_calls[call].clone()).collect();
            let from: Vec<_> = root_calls.iter().map(|call| call.at).collect();
            let key = instance_key(program, &made);
            told.extend(from.iter().map(|&at| (key.clone(), at)));
            let count = followed.entry(made.callee).or_insert(0);
            *count += 1;
            if *count > INSTANCES {
                past_the_limit(&from, made.callee, program, diagnostics);
                break;
            }
            let inner = passed.get(&made.callee).map_or(&[][..], Vec::as_slice);
            let selecting = program.modules.get(made.callee.0).map_or(&[][..], |unit| {
                unit.selecting
                    .get(made.callee.1)
                    .map_or(&[][..], Vec::as_slice)
            });
            let unit = &program.modules[made.callee.0];
            let graph = unit.phases.get(made.callee.1) == Some(&Some(Phase::Graph));
            let recheck_tests = test_body(made.callee, made.test_candidates);
            let recheck_graph =
                graph && (recheck_tests || !selecting.is_empty() || !made.answers.is_empty());
            // GEN-7: a required call is of its selected candidate's
            // result in the instance, which its requirement may not say.
            let recheck_results = selecting.iter().any(|call| call.result.is_some())
                || inner.iter().any(|call| call.required.is_some());
            let recheck_indices = dependent_indices.contains(&made.callee);
            let constants = made.constants.values.as_slice();
            let recheck_values = program.generic_field_loops.contains(&made.callee)
                || dependent_patterns.contains(&made.callee)
                || !constants.is_empty()
                || program.generic_store_bodies.contains(&made.callee)
                || crate::type_values::has_instance_query(program, made.callee)
                || defers_to_instances(program, made.callee);
            let recheck_resultless = made.generics.contains(&Argument::NoResult);
            // CTRL-6: a label that names a generic value parameter
            // (CTRL-12) comes to the value this call passes only in the
            // instance (GEN-13); judge the labels there.
            let recheck_labels = generic_value_labels.contains(&made.callee);
            let declaration = &unit.declarations[made.callee.1];
            if recheck_resultless
                && diagnostics.as_slice()[..declared_reports]
                    .iter()
                    .any(|report| {
                        let span = declaration.extent(program);
                        report.severity == Severity::Error
                            && report.primary.file == declaration.at.file
                            && (span.start..span.end).contains(&report.primary.span.start)
                    })
            {
                // ERR-9: the declaration already rejects. Do not
                // report a second reading of its resultless instance.
                continue;
            }
            // GEN-17: rechecking a reflected result's consumers needs the
            // actual members of the pack supplied by the making call.
            let inputs = made_inputs(&made);
            let declared = own(made.callee);
            let map: Vec<(Location, &Argument)> =
                declared.iter().copied().zip(&made.generics).collect();
            let chain = InstanceChain {
                made: &made,
                from: &root_calls,
                parent,
                parents: &parents,
            };
            let name_reports =
                crate::type_values::instance_parameter_names(program, made.callee, &made.generics);
            if !name_reports.is_empty() {
                let paths = chain.paths(program, &root_calls);
                for mut report in name_reports {
                    // TYPE-18 requires the declared name as primary, even
                    // when GEN-13 determines its kind at a making call.
                    for call in paths.iter().flatten() {
                        let label = format!("this call makes the instance `{}`", call.instance);
                        if !report
                            .related
                            .iter()
                            .any(|related| related.location == call.at && related.message == label)
                        {
                            report = report.with_related(call.at, label);
                        }
                    }
                    if !diagnostics.as_slice().contains(&report) {
                        diagnostics.emit(report);
                    }
                }
                continue;
            }
            let enclosing_packs = match &program.modules[made.callee.0].details[made.callee.1] {
                Detail::Callable(signature) => &signature.generics[..],
                Detail::Struct(read) => &read.generics[..],
                _ => &[],
            };
            let enclosing_packs =
                super::dependent_packs::PackTypes::new(enclosing_packs, &made.type_packs);
            let mut delta_reports = Diagnostics::new();
            crate::type_values::instance_deltas(
                program,
                made.callee,
                |ty| enclosing_packs.project(ty, &map).ok(),
                &mut delta_reports,
            );
            if delta_reports.has_errors() {
                let paths = chain.paths(program, &root_calls);
                for report in delta_reports.as_slice() {
                    emit_instance_report(report.clone(), &paths, diagnostics);
                }
                continue;
            }
            // TYPE-10, TYPE-11: the sizes the body's types have in the instance.
            let mut size_reports = Diagnostics::new();
            super::sizes::instance_sizes(program, made.callee, &made.generics, &mut size_reports);
            if size_reports.has_errors() {
                let paths = chain.paths(program, &root_calls);
                for report in size_reports.as_slice() {
                    emit_instance_report(report.clone(), &paths, diagnostics);
                }
                continue;
            }
            let mut key_reports = Diagnostics::new();
            crate::key_types::instance_key_types(
                program,
                made.callee,
                |ty| enclosing_packs.project(ty, &map).ok(),
                made.via.is_some(),
                &mut key_reports,
            );
            if key_reports.has_errors() {
                let paths = chain.paths(program, &root_calls);
                for report in key_reports.as_slice() {
                    if !diagnostics.as_slice().iter().any(|existing| {
                        existing.code == report.code
                            && paths
                                .iter()
                                .flatten()
                                .any(|call| existing.primary == call.at)
                    }) {
                        emit_instance_report(report.clone(), &paths, diagnostics);
                    }
                }
                continue;
            }
            let recheck_endpoints = endpoint_reads.contains(&made.callee)
                && matches!(
                    unit.details.get(made.callee.1),
                    Some(Detail::Callable(signature)) if super::node_endpoint_reads(
                        unit,
                        made.callee.1,
                        Some(&super::candidates::in_instance(signature, &map)),
                    )
                );
            let mut body_reports = Diagnostics::new();
            let mut instance_calls = Vec::new();
            let made_instance = if configured.contains(&made.callee) {
                super::operator_defaults::check_instance(
                    program,
                    made.callee,
                    (&made.generics, &made.answers),
                    inputs,
                    &mut instance_calls,
                    (diagnostics, &|| chain.paths(program, &root_calls)),
                    &mut body_reports,
                )
            } else if recheck_graph
                || recheck_endpoints
                || recheck_results
                || recheck_indices
                || recheck_values
                || recheck_tests
                || recheck_resultless
                || recheck_labels
            {
                read_instance(program, &made, &mut body_reports)
            } else {
                None
            };
            let instance = made_instance.as_deref().map(|made| &made.checked);
            if let Some(instance) = &instance
                && let Some(result_uses) = &instance.result_uses
            {
                if !result_uses.reports.is_empty() {
                    report_instance_result_uses(
                        program,
                        (made.callee, &made.generics, &made.type_packs),
                        result_uses,
                        &chain.paths(program, &root_calls),
                        diagnostics,
                    );
                }
                if result_uses.reports.has_errors() {
                    continue;
                }
            }
            // CTRL-6: a `switch` label of the instance that repeats
            // another's value rejects at the repeated label in the
            // source, with the calls that made the instance noted. The
            // generic pass reported a repeat of two labels it could
            // judge itself, which is not reported again here. One
            // instance made through two paths reports once: a report
            // already emitted carries the first path's calls as
            // related, so one is told by what it is, its code and its
            // place.
            if let Some(instance) = &instance
                && !instance.label_reports.is_empty()
            {
                let paths = chain.paths(program, &root_calls);
                for report in instance.label_reports.as_slice() {
                    if diagnostics.as_slice().iter().any(|existing| {
                        existing.code == report.code && existing.primary == report.primary
                    }) {
                        continue;
                    }
                    let mut report = report.clone();
                    for call in paths.iter().flatten() {
                        let label = format!("this call makes the instance `{}`", call.instance);
                        if !report
                            .related
                            .iter()
                            .any(|related| related.location == call.at && related.message == label)
                        {
                            report = report.with_related(call.at, label);
                        }
                    }
                    diagnostics.emit(report);
                }
                continue;
            }
            let mut replaced = HashSet::new();
            let reread_body = instance
                .as_ref()
                .is_some_and(|instance| instance.reread_body);
            if let Some(instance) = &instance
                && let Some(Some(declared_body)) = unit.bodies.get(made.callee.1)
            {
                if reread_body || source.body(made.callee).is_some() {
                    super::walk_body_calls(declared_body, &mut |call| {
                        replaced.insert(call.at);
                    });
                    concrete_body_calls(
                        program,
                        instance,
                        independent_roots.get(&made.callee),
                        &mut instance_calls,
                    );
                } else if recheck_graph || recheck_indices {
                    made_after_inference(program, declared_body, instance, &mut instance_calls);
                }
            }
            if (recheck_indices || recheck_values || recheck_tests || recheck_resultless)
                && !recheck_graph
                && !recheck_endpoints
            {
                let paths = chain.paths(program, &root_calls);
                for report in body_reports.as_slice() {
                    if (recheck_indices || recheck_values || recheck_tests)
                        && diagnostics.as_slice().contains(report)
                    {
                        continue;
                    }
                    emit_instance_report(report.clone(), &paths, diagnostics);
                }
                if body_reports.has_errors() {
                    // An ill-typed value body does not make calls its
                    // reread could only partially type (ERR-9).
                    continue;
                }
            }
            if recheck_graph && let Some(instance) = &instance {
                let constants = super::lifting::instance_constants(program, &instance.body);
                for (reports, message) in [
                    (&constants, "this place in the generic body needs a value"),
                    (
                        &body_reports,
                        "this destination in the generic graph is checked for this instance",
                    ),
                ] {
                    let mut elsewhere = Diagnostics::new();
                    for report in reports.as_slice() {
                        if diagnostics.as_slice().contains(report) {
                            continue;
                        }
                        if let Some(call) = selected_call_for_connection(selecting, report) {
                            rejected_calls.record(
                                program,
                                &chain,
                                call,
                                vec![report.clone()],
                                diagnostics,
                            );
                        } else {
                            elsewhere.emit(report.clone());
                        }
                    }
                    super::lifting::report_instance_checks(&elsewhere, &from, diagnostics, message);
                }
            }
            if recheck_endpoints {
                super::lifting::report_instance_checks(
                    &body_reports,
                    &from,
                    diagnostics,
                    "this endpoint read in the generic hook is checked for this instance",
                );
            }
            if let Some(instance) = &instance
                && !body_reports.has_errors()
            {
                store_keys.in_instance(program, &instance.body, made.at);
            }
            if inner.is_empty() && selecting.is_empty() && instance_calls.is_empty() {
                continue;
            }
            // What each call of the instance calls, with what it gives
            // the callee's generic parameters and what answers the
            // callee's requirements there, and where it is written.
            let mut calls: Vec<Resolved> = instance_calls
                .into_iter()
                .map(|call| Resolved {
                    callee: call.callee,
                    generics: call.generics,
                    generic_value_types: call.generic_value_types,
                    type_packs: call.type_packs,
                    constants: call.constants,
                    forwarded: false,
                    answers: call.answers,
                    test_candidates: call.test_candidates,
                    at: call.at,
                    via: call.via,
                })
                .collect();
            for call in inner.iter().filter(|call| !replaced.contains(&call.at)) {
                // A call of an operation the body requires is a call of
                // the candidate this instance's caller answers it with
                // (GEN-16); any other has the instance's arguments and
                // answers in place.
                let (callee, generics, mut type_packs, answers) = match call.required {
                    Some(position) => match made.answers.get(position) {
                        Some(hir::Answer::Candidate {
                            module,
                            declaration,
                            generics,
                            type_packs,
                            requirements,
                            ..
                        }) => (
                            (*module, *declaration),
                            generics.clone(),
                            type_packs.clone(),
                            requirements.clone(),
                        ),
                        _ => continue,
                    },
                    None => {
                        let generics: Vec<Argument> = call
                            .generics
                            .iter()
                            .map(|argument| match argument {
                                // GEN-17: `Only<Ps[key]>` with the pack this
                                // instance is given, `Only<i64>`.
                                Argument::Type(ty)
                                    if ty.any_part(
                                        &|part| matches!(part, Type::PackMember { .. }),
                                        &|_| false,
                                    ) =>
                                {
                                    enclosing_packs.project(ty, &map).map_or_else(
                                        |_| given_in(program, argument, &map, &declared),
                                        |ty| Argument::Type(placed(ty, &declared)),
                                    )
                                }
                                _ => given_in(program, argument, &map, &declared),
                            })
                            .collect();
                        // ERR-9: "Failure during argument evaluation
                        // precedes later admission checks."
                        // One fault is reported once where an instance
                        // is made, though both a type the body writes and
                        // a construction give it (ERR-9: "Do not demand
                        // cascaded diagnostics").
                        // One rejected where the body is declared is not
                        // reported again (ERR-9).
                        let rejected_there = diagnostics
                            .as_slice()
                            .iter()
                            .any(|earlier| earlier.primary == call.at);
                        if let Some(report) = argument_fails(program, call, &map, &declared)
                            .filter(|_| !rejected_there)
                        {
                            for &root in &from {
                                let mut report = report.clone();
                                report.primary = root;
                                let reported = diagnostics.as_slice().iter().any(|earlier| {
                                    earlier.code == report.code
                                        && earlier.primary == report.primary
                                        && earlier.message == report.message
                                });
                                if !reported {
                                    diagnostics.emit(report);
                                }
                            }
                            continue;
                        }
                        (
                            call.callee,
                            generics,
                            call.type_packs.clone(),
                            call.answers
                                .iter()
                                .map(|answer| {
                                    answered_in(
                                        program,
                                        answer,
                                        &map,
                                        &declared,
                                        &enclosing_packs,
                                        &made.answers,
                                    )
                                })
                                .collect(),
                        )
                    }
                };
                let forwarded = type_packs.iter().any(|pack| pack.forwarded_from.is_some());
                for pack in &mut type_packs {
                    pack.place_types(|ty| placed(substitute_within(ty, &map), &declared));
                    enclosing_packs.place_forwarded(pack);
                }
                // GEN-13: preserve the source type of this application's
                // own arguments before their bindings are substituted.
                let generic_value_types = types_of_forwarded_values(
                    program,
                    generic_parameters(program, made.callee),
                    &map,
                    &made.generic_value_types,
                    &call.generics,
                );
                calls.push(Resolved {
                    callee,
                    generics,
                    generic_value_types,
                    type_packs,
                    constants: call.constants.clone(),
                    forwarded,
                    answers,
                    test_candidates: call.test_candidates.or(made.test_candidates),
                    at: call.at,
                    via: None,
                });
            }
            // GEN-5: a call whose candidate a generic parameter of the
            // body selects is selected here, with this instance's types
            // ([`Typer::select_at_instance`]).
            if !reread_body && !selecting.is_empty() {
                let (module, declaration) = made.callee;
                let unit = &program.modules[module];
                // GEN-13: the body is read as the instance has it, each
                // generic value parameter of its type there.
                let signature = match unit.details.get(declaration) {
                    Some(Detail::Callable(signature)) => {
                        super::candidates::in_instance(signature, &map)
                    }
                    _ => empty.clone(),
                };
                let (written, arguments) = &tables[module];
                let sink = std::cell::RefCell::new(Vec::new());
                let found = super::Tables {
                    annotations: written,
                    applications: arguments,
                    selecting: &sink,
                };
                let item = &unit.declarations[declaration];
                let instance = declared.iter().copied().zip(made.generics.iter().cloned());
                let env = super::Env::new(program, unit, item, &signature, found)
                    .with_test_candidates(made.test_candidates)
                    .with_arguments(instance.collect());
                let mut typer = Typer::from_env(env, found.selecting, diagnostics);
                let body_locals = unit
                    .bodies
                    .get(declaration)
                    .and_then(Option::as_ref)
                    .map_or(&[][..], |body| body.locals.as_slice());
                let mut current_locals: Option<&[hir::Local]> = None;
                // The last put at each place: the reading of the call
                // that stands.
                let standing = selecting
                    .iter()
                    .enumerate()
                    .filter(|(index, call)| {
                        !selecting[index + 1..]
                            .iter()
                            .any(|later| later.at == call.at)
                    })
                    .map(|(_, call)| call);
                let selection_env = Rc::clone(&typer.env);
                let instance = selection_env.instance();
                for call in standing {
                    // A deferred anonymous call is read under its own
                    // lexical locals, with the same enclosing generics.
                    let locals = call.scope.as_deref().unwrap_or(body_locals);
                    if !current_locals.is_some_and(|current| std::ptr::eq(current, locals)) {
                        typer.use_instance_locals(
                            locals
                                .iter()
                                .map(|local| hir::Local {
                                    ty: placed(substitute_within(&local.ty, &map), &declared),
                                    ..local.clone()
                                })
                                .collect(),
                        );
                        current_locals = Some(locals);
                    }
                    let mut rejected =
                        |typer: &mut super::Typer, reports: Vec<hgl_diagnostics::Diagnostic>| {
                            rejected_calls.record(
                                program,
                                &chain,
                                call.name,
                                reports,
                                typer.results.diagnostics,
                            );
                        };
                    // ERR-9: "Failure during argument evaluation precedes
                    // later admission checks."
                    if let Some(report) = typer.option_fails(call) {
                        rejected(&mut typer, vec![report]);
                        continue;
                    }
                    match typer.select_at_instance(call, instance, &enclosing_packs, None) {
                        AtInstance::Selected(chosen, given) => {
                            let (module, declaration, generics) =
                                (chosen.module, chosen.declaration, chosen.generics.clone());
                            let type_packs = chosen.type_packs.clone();
                            // What the call is held to once its candidate
                            // is selected (`Typer::called`): a `var`
                            // parameter's place among them (FN-15).
                            let mark = typer.results.diagnostics.len();
                            let (kind, ty) = typer.called(
                                call.operator,
                                *chosen,
                                given,
                                Vec::new(),
                                (call.form, call.name),
                            );
                            let constants = match &kind {
                                ExprKind::Call {
                                    callee, arguments, ..
                                } => program.known_const_inputs(callee, arguments),
                                _ => ConstArguments::default(),
                            };
                            typer.fit_selected_result(
                                call,
                                Expr {
                                    kind,
                                    ty,
                                    at: call.at,
                                    category: ValueCategory::Unsettled,
                                },
                                |ty| placed(substitute_within(ty, &map), &declared),
                            );
                            let reports = typer.results.diagnostics.as_slice()[mark..].to_vec();
                            typer.results.diagnostics.truncate(mark);
                            let fails = !reports.is_empty();
                            rejected(&mut typer, reports);
                            if fails {
                                continue;
                            }
                            let answers = typer.answers(module, declaration, &generics);
                            calls.push(Resolved {
                                callee: (module, declaration),
                                generics,
                                generic_value_types: Vec::new(),
                                type_packs,
                                constants,
                                forwarded: false,
                                answers,
                                test_candidates: typer.env.test_candidates,
                                at: call.at,
                                via: None,
                            });
                        }
                        // GEN-5: "No match rejects; tied most-specific
                        // candidates are ambiguous."
                        AtInstance::Rejected(report) => rejected(&mut typer, vec![report]),
                        AtInstance::Untold => {}
                    }
                }
            }
            let mut link = None;
            for mut call in calls {
                if call.outgrown() {
                    exhausted = true;
                    break;
                }
                if call.checks_instance_requirements(program) {
                    let (module, declaration) = call.callee;
                    let unit = &program.modules[module];
                    let (written, arguments) = &tables[module];
                    let sink = std::cell::RefCell::new(Vec::new());
                    let found = super::Tables {
                        annotations: written,
                        applications: arguments,
                        selecting: &sink,
                    };
                    // TST-1: a struct's requires sees the making call's candidates.
                    let item = &unit.declarations[declaration];
                    let env = super::Env::new(program, unit, item, &empty, found)
                        .with_test_candidates(call.test_candidates);
                    let mut typer = Typer::from_env(env, found.selecting, diagnostics);
                    if !call.check_requirements(&mut typer, &from) {
                        continue;
                    }
                }
                call.generic_value_types = inherited_value_types(
                    program,
                    call.callee,
                    &call.generics,
                    call.generic_value_types,
                );
                let key = call.key(program);
                let Resolved {
                    callee,
                    generics,
                    generic_value_types,
                    type_packs,
                    constants,
                    answers,
                    test_candidates,
                    at,
                    via,
                    ..
                } = call;
                let child_calls = untold(&told, &key, &making);
                if checks_instance(callee, &generics, test_candidates)
                    && !child_calls.is_empty()
                    && seen.insert(key)
                {
                    let mut caller = *link.get_or_insert_with(|| {
                        let index = parents.len();
                        parents.push((
                            MakingCall::new(
                                program,
                                made.callee,
                                &made.generics,
                                &made.type_packs,
                                made.at,
                            ),
                            parent,
                        ));
                        index
                    });
                    if let Some(path) = via {
                        // The new instance is the first call on this path.
                        // Keep any omitted defaults between it and its body.
                        let defaults: Vec<_> = path.calls().skip(1).collect();
                        for default in defaults.into_iter().rev() {
                            let index = parents.len();
                            parents.push((default.clone(), Some(caller)));
                            caller = index;
                        }
                    }
                    waiting.push_back((
                        Made {
                            callee,
                            generics,
                            generic_value_types,
                            type_packs,
                            constants,
                            answers,
                            test_candidates,
                            required: None,
                            at,
                            via: None,
                        },
                        Some(caller),
                        child_calls,
                    ));
                }
            }
            if exhausted {
                past_the_limit(&from, made.callee, program, diagnostics);
                break;
            }
        }
    }
    rejected_calls.emit(diagnostics);
}

/// Whether a call's generic arguments hold a type not yet known: in a
/// forwarding body, that of a pack entry read before the entries are.
fn reads_pending_entry(call: &Made) -> bool {
    let unknown = |ty: &Type| ty.any_part(&|part| matches!(part, Type::Unknown), &|_| false);
    call.generics
        .iter()
        .any(|argument| matches!(argument, Argument::Type(ty) if unknown(ty)))
        || call
            .type_packs
            .iter()
            .flat_map(hir::TypePackArgument::types_with_prefix)
            .any(unknown)
}

/// One call in a chain of concrete instances, shown with the instance it makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct MakingCall {
    at: Location,
    instance: String,
}

/// A non-generic making site and the concrete forwarding path it exposes.
#[derive(Clone)]
struct InstanceRoot {
    at: Location,
    via: Option<Rc<MakingPath>>,
}

/// The calls from an instance out to the call written outside every
/// generic body, innermost first (GEN-7). The calls one instance makes
/// share its path, so a walk keeps one call for each instance it makes.
#[derive(Debug)]
pub(super) struct MakingPath {
    call: MakingCall,
    outer: Option<Rc<MakingPath>>,
}

impl MakingPath {
    /// `call`, made inside the instance whose path is `outer`.
    pub(super) fn new(call: MakingCall, outer: Option<Rc<MakingPath>>) -> Rc<Self> {
        Rc::new(Self { call, outer })
    }

    /// Each call on the path, from this one out.
    pub(super) fn calls(&self) -> impl Iterator<Item = &MakingCall> {
        std::iter::successors(Some(self), |path| path.outer.as_deref()).map(|path| &path.call)
    }
}

/// A long path is let go one call at a time, and not by a call for each.
impl Drop for MakingPath {
    fn drop(&mut self) {
        let mut outer = self.outer.take();
        while let Some(path) = outer {
            // `Rc::try_unwrap` takes the path where nothing else holds it.
            outer = Rc::try_unwrap(path)
                .ok()
                .and_then(|mut path| path.outer.take());
        }
    }
}

impl MakingCall {
    pub(super) fn new(
        program: &Program,
        callee: (usize, usize),
        generics: &[Argument],
        packs: &[hir::TypePackArgument],
        at: Location,
    ) -> Self {
        Self {
            at,
            instance: instance_name(program, callee, generics, packs),
        }
    }
}

/// Walk the saved parent indices from the innermost call to the root.
pub(super) fn making_path<'a>(
    current: MakingCall,
    mut parent: Option<usize>,
    parent_at: impl Fn(usize) -> &'a (MakingCall, Option<usize>),
) -> Vec<MakingCall> {
    let mut path = vec![current];
    while let Some(index) = parent {
        let (caller, previous) = parent_at(index);
        path.push(caller.clone());
        parent = *previous;
    }
    path
}

/// The route to this instance, recorded as parent links in the bounded walk.
struct InstanceChain<'a> {
    made: &'a Made,
    from: &'a [InstanceRoot],
    parent: Option<usize>,
    parents: &'a [(MakingCall, Option<usize>)],
}

impl InstanceChain<'_> {
    /// One path per supplying call, starting at the innermost instance.
    fn paths<'a>(
        &self,
        program: &Program,
        from: impl IntoIterator<Item = &'a InstanceRoot>,
    ) -> Vec<Vec<MakingCall>> {
        let current = MakingCall::new(
            program,
            self.made.callee,
            &self.made.generics,
            &self.made.type_packs,
            self.made.at,
        );
        let path = making_path(current, self.parent, |index| &self.parents[index]);
        let (root, inner) = path
            .split_last()
            .expect("the path contains its current call");
        from.into_iter()
            .map(|from| {
                let mut path = inner.to_vec();
                match &from.via {
                    Some(via) => path.extend(via.calls().cloned()),
                    None => path.push(MakingCall {
                        at: from.at,
                        instance: root.instance.clone(),
                    }),
                }
                path
            })
            .collect()
    }
}

/// Report the instance's rejection once at each outer making call.
/// Keep the failing body location and the intermediate calls beside it.
///
/// FN-4: an invariant rejection is also told at the call that makes the
/// instance directly, the site that fixes the invalid binding. A
/// forwarding caller of that same call does not repeat it there: both
/// reads point at the same operand, and the direct read exists on its
/// own when the caller is removed. A rejection only a caller's binding
/// makes is still told at that call.
pub(super) fn emit_instance_report(
    report: Diagnostic,
    paths: &[Vec<MakingCall>],
    diagnostics: &mut Diagnostics,
) {
    // A one-call path tells the rejection at the call that makes the
    // instance directly. Take out a repeat a forwarding caller of that
    // call told before this read.
    let direct: Vec<&[MakingCall]> = paths
        .iter()
        .filter(|path| path.len() == 1)
        .map(Vec::as_slice)
        .collect();
    for path in &direct {
        if let Some(call) = path.first() {
            drop_forwarded_repeats(diagnostics, &report, call.at);
        }
    }
    let told: Vec<Location> = direct
        .iter()
        .filter_map(|path| path.first().map(|call| call.at))
        .collect();
    // A longer path repeats the rejection at its outermost call unless
    // the direct read of the same innermost call already told it.
    let mut untold = Vec::new();
    for path in paths {
        if path.len() > 1 {
            let Some(inner) = path.first() else {
                continue;
            };
            if told.contains(&inner.at)
                || diagnostics
                    .as_slice()
                    .iter()
                    .any(|existing| told_at(existing, &report, inner.at))
            {
                continue;
            }
        }
        untold.push(path.as_slice());
    }
    emit_labeled_instance_report(
        report,
        &untold,
        diagnostics,
        "the instance's body rejects here",
    );
}

/// True when `existing` tells this rejection at `innermost`, the call
/// that makes the instance directly.
fn told_at(existing: &Diagnostic, report: &Diagnostic, innermost: Location) -> bool {
    existing.code == report.code
        && existing.message == report.message
        && existing.primary == innermost
        && existing.related.iter().any(|label| {
            label.location == report.primary && label.message == "the instance's body rejects here"
        })
}

/// Take out a repeat of this rejection told at a forwarding caller of
/// the call that now tells it directly.
fn drop_forwarded_repeats(diagnostics: &mut Diagnostics, report: &Diagnostic, innermost: Location) {
    let mut index = 0;
    while index < diagnostics.len() {
        let existing = &diagnostics.as_slice()[index];
        let repeat = existing.code == report.code
            && existing.message == report.message
            && existing.primary != innermost
            && existing.related.iter().any(|label| {
                label.location == innermost
                    && label.message.starts_with("this call makes the instance")
            })
            && existing.related.iter().any(|label| {
                label.location == report.primary
                    && label.message == "the instance's body rejects here"
            });
        if repeat {
            diagnostics.remove(index);
        } else {
            index += 1;
        }
    }
}

/// Report an instance error with a label that identifies its failing source.
pub(super) fn emit_labeled_instance_report(
    report: Diagnostic,
    paths: &[&[MakingCall]],
    diagnostics: &mut Diagnostics,
    source: &str,
) {
    let mut groups = HashMap::<Location, Vec<&[MakingCall]>>::new();
    for path in paths {
        if let Some(outer) = path.last() {
            groups.entry(outer.at).or_default().push(path);
        }
    }
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by_key(|(at, _)| (at.file, at.span.start, at.span.end));
    for (at, paths) in groups {
        let mut here = report.clone().with_related(report.primary, source);
        here.primary = at;
        for call in paths.into_iter().flatten() {
            let message = format!("this call makes the instance `{}`", call.instance);
            if call.at == at {
                if !here.notes.contains(&message) {
                    here = here.with_note(message);
                }
            } else if !here
                .related
                .iter()
                .any(|label| label.location == call.at && label.message == message)
            {
                here = here.with_related(call.at, message);
            }
        }
        if !diagnostics.as_slice().contains(&here) {
            diagnostics.emit(here);
        }
    }
}

/// Gather the paths that make each instance and give it this rejection.
#[derive(Default)]
struct InstanceCallRejections {
    by_instance: HashMap<InstanceKey, Vec<usize>>,
    reports: Vec<(Diagnostic, Vec<Vec<MakingCall>>)>,
}

impl InstanceCallRejections {
    fn record(
        &mut self,
        program: &Program,
        chain: &InstanceChain,
        call: Location,
        reports: Vec<Diagnostic>,
        diagnostics: &Diagnostics,
    ) {
        if reports.is_empty() {
            return;
        }
        // A call rejected for a `requires` makes no instance to judge
        // further (ERR-9: "Do not demand cascaded diagnostics").
        let callers: Vec<_> = chain
            .from
            .iter()
            .filter(|root| !unmet_reported(diagnostics, root.at))
            .collect();
        if callers.is_empty() {
            return;
        }
        let made = chain.made;
        let key = instance_key(program, made);
        let reports_of = self.by_instance.entry(key).or_default();
        let instance = instance_note(program, made.callee, &made.generics, &made.type_packs);
        let paths = chain.paths(program, callers);
        for report in reports {
            let mut report = report.with_note(&instance);
            if report.primary != call {
                let within = report.primary;
                report.primary = call;
                report = report.with_related(within, "here, in that call");
            }
            if let Some(index) = reports_of
                .iter()
                .copied()
                .find(|&index| self.reports[index].0 == report)
            {
                self.reports[index].1.extend_from_slice(&paths);
            } else {
                reports_of.push(self.reports.len());
                self.reports.push((report, paths.clone()));
            }
        }
    }

    fn emit(self, diagnostics: &mut Diagnostics) {
        for (report, paths) in self.reports {
            emit_instance_report(report, &paths, diagnostics);
        }
    }
}

/// An argument or setting that became a connection can point at the
/// selected call that supplies it. Other graph checks keep their own
/// destinations.
fn selected_call_for_connection(
    selecting: &[super::candidates::Selecting],
    report: &Diagnostic,
) -> Option<Location> {
    if report.code != Code::Catalogued(codes::CONNECTION_AS_CONSTANT)
        || !matches!(report.rule, Some("FN-3" | "FN-15" | "EXPR-14"))
    {
        return None;
    }
    selecting
        .iter()
        .filter(|call| contains_location(call.at, report.primary))
        .min_by_key(|call| call.at.span.end - call.at.span.start)
        .map(|call| call.name)
}

/// True where a `requires.unmet` has been reported at `at` already.
/// True where the bound on a requirement's test has been reported at a
/// span that starts where `at` does (GEN-13, ERR-9).
fn limit_reported(diagnostics: &Diagnostics, at: Location) -> bool {
    diagnostics.as_slice().iter().any(|earlier| {
        earlier.code == Code::Catalogued(codes::INSTANCE_LIMIT)
            && earlier.primary.file == at.file
            && earlier.primary.span.start == at.span.start
    })
}

fn unmet_reported(diagnostics: &Diagnostics, at: Location) -> bool {
    diagnostics.as_slice().iter().any(|earlier| {
        earlier.code == Code::Catalogued(codes::REQUIRES_UNMET)
            && earlier.primary.file == at.file
            && earlier.primary.span.start == at.span.start
    })
}

/// The output an arrowless requirement asks of a fixed-result
/// operator (GEN-8): a result no generic of the operator names,
/// whatever the call says. `first<T>(value: T) -> str` asks a `str`,
/// so an arrowless requirement of it and a call of it are one test.
fn fixed_result(program: &Program, operator: OperatorRef) -> Option<Type> {
    let Detail::Callable(public) = program.modules[operator.module]
        .details
        .get(operator.declaration)?
    else {
        return None;
    };
    let own: Vec<Location> = public.generics.iter().map(|generic| generic.at).collect();
    public
        .result
        .as_ref()
        .filter(|result| !mentions(result, &own))
        .cloned()
}

/// True where a `requires.cycle` has been reported at `at` already.
pub(super) fn cycle_reported(diagnostics: &Diagnostics, at: Location) -> bool {
    diagnostics.as_slice().iter().any(|earlier| {
        earlier.code == Code::Catalogued(codes::REQUIRES_CYCLE)
            && earlier.primary.file == at.file
            && earlier.primary.span.start == at.span.start
    })
}

/// The rejection of a test of a requirement that comes, with a negation
/// on the way, back to a candidate whose `requires` it is already
/// testing with the same types (GEN-16), at the call or the requirement
/// that began the whole test, `at`; `repeat` is where the requirement
/// the test comes back to is written, where it is known. The
/// catalogue's row for `requires.cycle` is proposed.
pub(super) fn cycle(
    program: &Program,
    operator: OperatorRef,
    at: Location,
    repeat: Option<Location>,
) -> Diagnostic {
    let name = &program.modules[operator.module].declarations[operator.declaration].name;
    let report = error(
        Category::Constraint,
        codes::REQUIRES_CYCLE,
        at,
        format!(
            "a test of the requirement `{name}` comes, with a negation on the way, back to a \
             candidate whose `requires` it is already testing with the same types"
        ),
        "GEN-16",
    );
    match repeat {
        Some(site) => report.with_related(site, "the requirement the test comes back to"),
        None => report,
    }
}

/// The rejection of a test of a requirement that comes, with no
/// negation on the way, back to a candidate whose `requires` it is
/// already testing with the same types, where a requirement tested on
/// the way holds with that candidate left out and does not hold with
/// it counted (GEN-10, GEN-16), at the call or the requirement that
/// began the whole test, `at`; `repeat` is where the requirement the
/// test comes back to is written. The catalogue's row for
/// `requires.cycle` is proposed.
pub(super) fn cycle_flip(
    program: &Program,
    operator: OperatorRef,
    at: Location,
    repeat: Option<Location>,
    rule: &'static str,
) -> Diagnostic {
    let name = &program.modules[operator.module].declarations[operator.declaration].name;
    let report = error(
        Category::Constraint,
        codes::REQUIRES_CYCLE,
        at,
        format!(
            "a test of the requirement `{name}` comes back to a candidate whose `requires` it \
             is already testing with the same types, and a requirement tested on the way holds \
             with that candidate left out and does not hold with it counted"
        ),
        rule,
    );
    match repeat {
        Some(site) => report.with_related(site, "the requirement the test comes back to"),
        None => report,
    }
}

/// What an instance a call makes is ([`InstanceKey`]): its declaration,
/// its generic arguments, what answers its requirements, its const inputs
/// and whose test candidates it sees. A constant argument is its value
/// however it is written, so `turn<0>` and the `turn<((N + 1) % 2)>` that
/// comes back to it are one instance. It is the key the instance is made
/// by ([`Program::make_instance`]).
fn instance_key(program: &Program, made: &Made) -> InstanceKey {
    program.instance_key(
        made.callee,
        &made.generics,
        &made.answers,
        made_inputs(made),
    )
}

/// The instance `made` makes, read once ([`Program::make_instance`]),
/// with what reading its body reported put in `body_reports` (GEN-7).
/// Each instance is made once, by its key: the walk reads the table's
/// entry (GEN-2).
fn read_instance(
    program: &Program,
    made: &Made,
    body_reports: &mut Diagnostics,
) -> Option<std::sync::Arc<crate::instance_set::Instance>> {
    let instance = program.instance(program.make_instance(
        made.callee,
        &made.generics,
        &made.answers,
        made_inputs(made),
    )?);
    body_reports.clone_from(&instance.faults().body);
    Some(instance)
}

/// GEN-7: whether the admission of `declaration` left a use to each
/// of its instances ([`Program::defer_to_instances`]): each instance
/// reads it, and reports what it finds at the call that makes it.
fn defers_to_instances(program: &Program, (module, declaration): (usize, usize)) -> bool {
    !program
        .deferred_in(program.modules[module].declarations[declaration].typing_owner())
        .is_empty()
}

/// The declarations whose admission left a use to their instances.
fn deferring_declarations(program: &Program) -> impl Iterator<Item = (usize, usize)> + '_ {
    program
        .modules
        .iter()
        .enumerate()
        .flat_map(|(module, unit)| (0..unit.declarations.len()).map(move |at| (module, at)))
        .filter(|&declaration| defers_to_instances(program, declaration))
}

/// The inputs a made call gives its instance.
fn made_inputs(made: &Made) -> crate::InstanceInputs<'_> {
    crate::InstanceInputs {
        type_packs: &made.type_packs,
        constants: &made.constants.values,
        generic_value_types: &made.generic_value_types,
        test_candidates: made.test_candidates,
        ..crate::InstanceInputs::default()
    }
}

/// The generic part of an instance's identity, within the GEN-13 walk's bounds.
pub(crate) fn bounded_instance_key(
    callee: (usize, usize),
    generics: &[Argument],
    type_packs: &[hir::TypePackArgument],
    answers: &[hir::Answer],
    generic_value_types: &[(usize, Type)],
) -> Option<String> {
    if generics
        .iter()
        .any(|argument| matches!(argument, Argument::Type(ty) if nesting(ty) > NESTING))
        || type_packs
            .iter()
            .flat_map(hir::TypePackArgument::types_with_prefix)
            .any(|ty| nesting(ty) > NESTING)
        || generic_value_types
            .iter()
            .any(|(_, ty)| nesting(ty) > NESTING)
    {
        return None;
    }
    let mut key = generic_instance_key(callee, generics, type_packs, answers);
    if !generic_value_types.is_empty() {
        key.push_str(&format!(
            "{:?}",
            generic_value_types
                .iter()
                .map(|(slot, ty)| (slot, by_value(ty)))
                .collect::<Vec<_>>()
        ));
    }
    (key.len() <= ARGUMENTS).then_some(key)
}

fn generic_instance_key(
    callee: (usize, usize),
    generics: &[Argument],
    type_packs: &[hir::TypePackArgument],
    answers: &[hir::Answer],
) -> String {
    let generics: Vec<String> = generics
        .iter()
        .map(|argument| match argument {
            Argument::Constant(constant) => format!("{:?}", constant.value),
            Argument::Type(ty) => format!("{:?}", by_value(ty)),
            Argument::NoResult => "no result".to_string(),
        })
        .collect();
    let packs = type_packs
        .iter()
        .map(|pack| {
            let reflected = pack.reflected.as_ref().map(|inputs| {
                let prefix = inputs
                    .prefix
                    .iter()
                    .map(|(key, ty)| (key, by_value(ty)))
                    .collect::<Vec<_>>();
                (inputs.fixed, prefix)
            });
            (
                pack.parameter,
                &pack.keys,
                pack.types.iter().map(by_value).collect::<Vec<_>>(),
                reflected,
            )
        })
        .collect::<Vec<_>>();
    format!("{callee:?}{generics:?}{packs:?}{answers:?}")
}

/// A call an instance makes: what it calls, with what it gives the
/// callee's generic parameters and what answers the callee's
/// requirements, and where it is written ([`instances_hold`]).
struct Resolved {
    callee: (usize, usize),
    generics: Vec<Argument>,
    generic_value_types: Vec<(usize, Type)>,
    type_packs: Vec<hir::TypePackArgument>,
    constants: ConstArguments,
    forwarded: bool,
    answers: Vec<hir::Answer>,
    test_candidates: Option<crate::TestCandidateScope>,
    at: Location,
    via: Option<Rc<MakingPath>>,
}

impl Resolved {
    /// GEN-13: stop following a call whose arguments exceed the walk's bounds.
    fn outgrown(&self) -> bool {
        self.constants.outgrown
            || bounded_instance_key(
                self.callee,
                &self.generics,
                &self.type_packs,
                &self.answers,
                &self.generic_value_types,
            )
            .is_none()
    }

    /// GEN-7: struct applications and forwarded packs are checked when
    /// the instance supplies their arguments.
    fn checks_instance_requirements(&self, program: &Program) -> bool {
        let (module, declaration) = self.callee;
        self.forwarded
            || program.modules[module].declarations[declaration].kind == DeclarationKind::Struct
                && (!self.generic_value_types.is_empty()
                    || required(program, self.callee).is_some())
    }

    /// Check the concrete arguments at each call that asks for this instance.
    fn check_requirements(&self, typer: &mut Typer<'_>, roots: &[Location]) -> bool {
        let before = typer.results.diagnostics.len();
        for &root in roots {
            if self.forwarded {
                let reported = typer.results.diagnostics.len();
                typer.check_forwarded_packs(root, self.callee, &self.generics, &self.type_packs);
                if typer.results.diagnostics.len() == reported {
                    typer.pack_requires_met_with_types(
                        root,
                        self.callee,
                        (&self.generics, &self.type_packs),
                        &self.generic_value_types,
                    );
                }
            } else {
                typer.instance_met(
                    (root, self.at),
                    self.callee,
                    &self.generics,
                    &self.generic_value_types,
                );
            }
        }
        !self.forwarded || typer.results.diagnostics.len() == before
    }

    /// GEN-2: identify the requested instance by its resolved inputs.
    fn key(&self, program: &Program) -> InstanceKey {
        program.instance_key(
            self.callee,
            &self.generics,
            &self.answers,
            crate::InstanceInputs {
                type_packs: &self.type_packs,
                constants: &self.constants.values,
                generic_value_types: &self.generic_value_types,
                test_candidates: self.test_candidates,
                ..crate::InstanceInputs::default()
            },
        )
    }
}

/// The constants in `argument`, a generic argument a call in a generic
/// body gives, that the body works out from its own generic parameters,
/// declared at `declared`: `M * 2`, `-M`, `[M, 1]`, and one in a type,
/// `list<i64, M + 1>`. A parameter passed on as it is, `M`, is none.
fn computed(argument: &Argument, declared: &[Location]) -> Vec<Constant> {
    let worked = |constant: &Constant| {
        constant.value.names_one_of(declared)
            && !matches!(constant.value, ConstantValue::Parameter { .. })
    };
    match argument {
        Argument::Constant(constant) if worked(constant) => vec![constant.clone()],
        Argument::Constant(_) | Argument::NoResult => Vec::new(),
        Argument::Type(ty) => {
            // `any_part` takes a closure that cannot change what it
            // captures: the constants found are kept in a `RefCell`.
            let found = std::cell::RefCell::new(Vec::new());
            ty.any_part(&|_| false, &|constant| {
                if worked(constant) {
                    found.borrow_mut().push(constant.clone());
                }
                false
            });
            found.into_inner()
        }
    }
}

/// The rejection of `call`, a call in a generic body, where a generic
/// argument it works out from the body's parameters, with what an
/// instance gives them, `map`, has no value: its evaluation fails, or
/// this compiler does not work it out. Its primary place is the call in
/// the body; the caller puts it where the instance is made.
///
/// ERR-9: "Required constant failures reject where specified." GEN-8:
/// "The value a call gives a generic value parameter is a compile-time
/// constant ... Any other rejects": the same argument written in place,
/// `times<(4 * 4611686018427387904)>`, is `generic.argument_constant`.
fn argument_fails(
    program: &Program,
    call: &Made,
    map: &[(Location, &Argument)],
    declared: &[Location],
) -> Option<hgl_diagnostics::Diagnostic> {
    let given = |at: Location| {
        map.iter()
            .find(|(own, _)| *own == at)
            .and_then(|(_, argument)| match argument {
                Argument::Constant(constant) => Some(constant.value.clone()),
                Argument::Type(_) | Argument::NoResult => None,
            })
    };
    let (module, declaration) = call.callee;
    let unit = program.modules.get(module)?;
    let parameters: &[GenericParameter] = match unit.details.get(declaration)? {
        Detail::Callable(signature) => &signature.generics,
        Detail::Struct(read) => &read.generics,
        _ => return None,
    };
    let callee = &unit.declarations[declaration].name;
    for (index, argument) in call.generics.iter().enumerate() {
        for constant in computed(argument, declared) {
            if crate::constant::worked_out(&constant.value.substituted(&given)) {
                continue;
            }
            let parameter = parameters.get(index).map_or_else(
                || "a generic parameter".to_string(),
                |generic| format!("`{}`", generic.name),
            );
            let why = if crate::constant::fails_when_given(&constant.value, &given) {
                "fails when it is evaluated for this call: an operation in it is out of its \
                 type's range, or divides by zero"
            } else {
                "is no compile-time constant for this call: this compiler does not work out its \
                 value"
            };
            let what = match argument {
                Argument::Constant(_) => format!(
                    "{parameter} of `{callee}` is a generic value parameter, and what it is \
                     given, `{}`, {why}",
                    constant.text
                ),
                Argument::Type(ty) => format!(
                    "{parameter} of `{callee}` is given `{ty}`, and `{}` in it {why}",
                    constant.text
                ),
                Argument::NoResult => continue,
            };
            return Some(
                error(
                    Category::Type,
                    codes::GENERIC_ARGUMENT_CONSTANT,
                    call.at,
                    what,
                    "GEN-8",
                )
                .with_related(
                    call.at,
                    format!(
                        "`{callee}` is called here, with the generic arguments this call gives \
                         the function it calls"
                    ),
                ),
            );
        }
    }
    None
}

/// Reports each call in `from` whose instances go past what is followed
/// ([`INSTANCES`], [`ARGUMENTS`]): what is past it is not told, and is
/// not taken to hold (GEN-3). `callee` is the declaration whose instance
/// was being followed there. One already rejected for a `requires` is
/// not reported again (ERR-9: "Do not demand cascaded diagnostics").
pub(super) fn past_the_limit(
    from: &[Location],
    (module, declaration): (usize, usize),
    program: &Program,
    diagnostics: &mut Diagnostics,
) {
    let name = &program.modules[module].declarations[declaration].name;
    let arguments = if program.needs_const_inputs((module, declaration)) {
        "compile-time arguments"
    } else {
        "generic arguments"
    };
    instance_limit(
        from,
        format!(
            "the instances of `{name}` this call makes do not end within the \
             {INSTANCES} this compiler follows, with {arguments} no longer than \
             {ARGUMENTS} characters written out and types in them no deeper than \
             {NESTING}: the `requires` and the {arguments} of those past them are \
             not told"
        ),
        diagnostics,
    );
}

/// Report the GEN-13 bound on pack shapes that keep growing along one call path.
pub(super) fn past_pack_growth_limit(
    at: Location,
    (module, declaration): (usize, usize),
    program: &Program,
    growth: usize,
    diagnostics: &mut Diagnostics,
) {
    let name = &program.modules[module].declarations[declaration].name;
    instance_limit(
        &[at],
        format!(
            "the instances of `{name}` this call makes keep adding pack entries beyond the \
             {growth} increases this compiler follows"
        ),
        diagnostics,
    );
}

fn instance_limit(from: &[Location], message: String, diagnostics: &mut Diagnostics) {
    for &at in from {
        let rejected = diagnostics.as_slice().iter().any(|earlier| {
            earlier.code == Code::Catalogued(codes::REQUIRES_UNMET)
                && earlier.primary.file == at.file
                && earlier.primary.span.start == at.span.start
        });
        // GEN-13 catalogues the code, proposed, for instances past
        // the implementation's bound.
        let report = crate::error(
            Category::Type,
            codes::INSTANCE_LIMIT,
            at,
            message.clone(),
            "GEN-13",
        );
        // GEN-13 and ERR-9: the call that makes the first of them rejects
        // once; a second walk that meets a bound there adds nothing.
        let limited = diagnostics.as_slice().iter().any(|earlier| {
            earlier.code == Code::Catalogued(codes::INSTANCE_LIMIT) && earlier.primary == at
        });
        if !rejected && !limited {
            diagnostics.emit(report);
        }
    }
}

/// The struct applications `ty`, written at `at`, makes, at any depth,
/// each that gives generic arguments.
fn applied_in(
    ty: &Type,
    at: Location,
    test_candidates: Option<crate::TestCandidateScope>,
    made: &mut Vec<Made>,
) {
    let mut found = Vec::new();
    struct_applications(ty, &mut found);
    for (callee, generics) in found {
        if !generics.is_empty() {
            made.push(Made {
                callee,
                generics,
                generic_value_types: Vec::new(),
                type_packs: Vec::new(),
                constants: ConstArguments::default(),
                answers: Vec::new(),
                test_candidates,
                required: None,
                at,
                via: None,
            });
        }
    }
}

/// GEN-7c: the declaration identity of a directly forwarded value.
fn forwarded_parameter(argument: &Argument) -> Option<Location> {
    match argument {
        Argument::Constant(Constant {
            value: ConstantValue::Parameter { at, .. },
            ..
        }) => Some(*at),
        _ => None,
    }
}

/// EXPR-5: a true condition still leaves each forwarded value held to
/// the receiving slot for every type the caller admits.
fn forwarded_slots(
    program: &Program,
    callee: (usize, usize),
    generics: &[Argument],
    own: &[Location],
) -> Vec<usize> {
    generic_parameters(program, callee)
        .iter()
        .zip(generics)
        .enumerate()
        .filter_map(|(slot, (parameter, argument))| {
            (value_slot_type(parameter).is_some()
                && forwarded_parameter(argument).is_some_and(|at| own.contains(&at)))
            .then_some(slot)
        })
        .collect()
}

/// A key supplied as a value argument can constrain that argument's own trials.
pub(super) fn passes_value_on(generics: &[Argument], parameter: Location) -> bool {
    generics.iter().any(
        |arg| matches!(arg, Argument::Constant(value) if value.value.names_one_of(&[parameter])),
    )
}

/// True where a generic argument names one of `declared`, the generic
/// parameters of the declaration the call is written in.
fn passes_on(generics: &[Argument], declared: &[Location]) -> bool {
    !declared.is_empty()
        && generics.iter().any(|argument| match argument {
            Argument::Constant(constant) => constant.value.names_one_of(declared),
            Argument::NoResult => false,
            Argument::Type(ty) => ty.any_part(
                &|part| matches!(part, Type::Parameter { at, .. } if declared.contains(at)),
                &|constant| constant.value.names_one_of(declared),
            ),
        })
}

/// True where a written argument reflects a member of a named pack
/// (GEN-17). Source requirement checking can read its stated type.
fn reflects(generics: &[Argument], packs: &[Location]) -> bool {
    generics.iter().any(|argument| match argument {
        Argument::Constant(_) | Argument::NoResult => false,
        Argument::Type(ty) => ty.any_part(
            &|part| matches!(part, Type::PackMember { pack, .. } if packs.contains(pack)),
            &|_| false,
        ),
    })
}

/// An inferred pack can pass on a type of the enclosing generic body too.
fn packs_pass_on(packs: &[hir::TypePackArgument], declared: &[Location]) -> bool {
    packs
        .iter()
        .flat_map(hir::TypePackArgument::types_with_prefix)
        .any(|ty| mentions(ty, declared))
}

/// `argument`, a generic argument a call in a generic body gives, with
/// what a call of that body gives its parameters, `map`, in place.
fn given_in(
    program: &Program,
    argument: &Argument,
    map: &[(Location, &Argument)],
    declared: &[Location],
) -> Argument {
    match argument {
        Argument::Constant(constant) => Argument::Constant(Constant {
            text: constant.text.clone(),
            value: program.specialize_constant(&constant.value, map),
        }),
        Argument::Type(ty) => Argument::Type(placed(program.specialize_type(ty, map), declared)),
        Argument::NoResult => Argument::NoResult,
    }
}

/// The calls of generic declarations `statements` make, at any depth.
fn made_in(program: &Program, body: &hir::Body, made: &mut Vec<Made>) {
    super::walk_body_calls(body, &mut |expression| made_at(program, expression, made));
}

/// True where a `switch` of the generic `body` has a label that names a
/// generic value parameter (CTRL-12), itself or in a constant
/// expression of it (GEN-8): what it comes to is only an instance's
/// (GEN-13), where two labels of one value reject (CTRL-6).
fn has_generic_value_label(body: &hir::Body) -> bool {
    let mut found = false;
    hir::walk_statement_nodes(&body.statements, &mut |node| {
        if found {
            return;
        }
        let hir::Node::Statement(hir::Stmt::Switch { cases, .. }) = node else {
            return;
        };
        found |= cases.iter().any(|case| {
            let mut in_label = false;
            case.label.walk(&mut |expression| {
                in_label |= matches!(expression.kind, hir::ExprKind::GenericValue { .. });
            });
            in_label
        });
    });
    found
}

/// The body as declared, read with provisional operator and pack results
/// unknown. Calls whose arguments still resolve can be checked at their
/// written sites, including in a generic declaration that is never made.
pub(super) struct IndependentSourceBodies(Vec<Vec<Option<hir::Body>>>);

impl IndependentSourceBodies {
    pub(super) fn body(&self, (module, declaration): (usize, usize)) -> Option<&hir::Body> {
        self.0.get(module)?.get(declaration)?.as_ref()
    }
}

pub(super) fn independent_source_bodies(program: &Program) -> IndependentSourceBodies {
    IndependentSourceBodies(
        program
            .modules
            .iter()
            .enumerate()
            .map(|(index, module)| {
                module
                    .bodies
                    .iter()
                    .zip(&module.selecting)
                    .enumerate()
                    .map(|(position, (body, selecting))| {
                        let body = body.as_ref()?;
                        let owner = module.declarations[position].typing_owner();
                        let sites = &program.body_tree.owner(owner).sites;
                        let mut unsettled: HashSet<_> = selecting
                            .iter()
                            .filter(|call| call.result.is_some())
                            .filter_map(|call| sites.at(call.at))
                            .collect();
                        super::walk_body_calls(body, &mut |value| {
                            if matches!(called_or_referenced(value), Some(Callee::DeferredPackCall))
                            {
                                unsettled.extend(sites.at(value.at));
                            }
                        });
                        if unsettled.is_empty()
                            && !program.callback_phase_bodies.contains(&(index, position))
                        {
                            return None;
                        }
                        super::independent_source_body(program, module, position, &unsettled)
                    })
                    .collect()
            })
            .collect(),
    )
}

fn source_call_key(program: &Program, call: &Made) -> (Location, InstanceKey) {
    (call.at, instance_key(program, call))
}

/// GEN-7: a failure in a selected result's use points at its call and
/// retains the ordinary diagnostic code and the concrete instance.
pub(super) fn report_instance_result_uses(
    program: &Program,
    ((module, declaration), generics, packs): (
        (usize, usize),
        &[Argument],
        &[hir::TypePackArgument],
    ),
    result_uses: &crate::instance::ResultUseChecks,
    paths: &[Vec<MakingCall>],
    diagnostics: &mut Diagnostics,
) {
    if result_uses.reports.is_empty() {
        return;
    }
    let unit = &program.modules[module];
    let instance = instance_note(program, (module, declaration), generics, packs);
    let calls = &result_uses.changed_results;
    for report in result_uses.reports.as_slice() {
        let mut report = report.clone().with_note(&instance);
        let changed = unit.bodies[declaration]
            .as_ref()
            .and_then(|body| changed_result_source(body, report.primary, calls));
        if let Some(changed) = changed
            && report.primary != changed
        {
            let use_at = report.primary;
            report = report.with_related(use_at, "this use checks the selected result");
            report.primary = changed;
        }
        emit_instance_report(report, paths, diagnostics);
    }
}

/// GEN-7: identify the enclosing declaration and its concrete arguments.
fn instance_note(
    program: &Program,
    (module, declaration): (usize, usize),
    generics: &[Argument],
    packs: &[hir::TypePackArgument],
) -> String {
    format!(
        "GEN-7: in `{}`",
        instance_name(program, (module, declaration), generics, packs)
    )
}

fn instance_name(
    program: &Program,
    (module, declaration): (usize, usize),
    generics: &[Argument],
    packs: &[hir::TypePackArgument],
) -> String {
    let name = &program.modules[module].declarations[declaration].name;
    let mut arguments = generics.iter().map(Argument::to_string).collect::<Vec<_>>();
    for pack in packs {
        if let Some(argument) = arguments.get_mut(pack.parameter) {
            let types = pack.types.iter().map(Type::to_string).collect::<Vec<_>>();
            *argument = format!("[{}]", types.join(", "));
        }
    }
    if arguments.is_empty() {
        return name.to_owned();
    }
    format!("{name}<{}>", arguments.join(", "))
}

/// Locate a changed call inside this use or through a local's initializer.
fn changed_result_source(
    body: &hir::Body,
    use_at: Location,
    calls: &[Location],
) -> Option<Location> {
    let within = |outer: Location| {
        unique_location(
            calls
                .iter()
                .copied()
                .filter(|&call| contains_location(outer, call)),
        )
    };
    if let Some(call) = within(use_at) {
        return Some(call);
    }
    let mut reads = HashMap::new();
    let mut initializers = HashMap::new();
    hir::walk_statement_nodes(&body.statements, &mut |node| match node {
        hir::Node::Expression(Expr {
            kind: ExprKind::Local(local),
            at,
            ..
        }) if matches!(body.locals[*local].kind, LocalKind::Let | LocalKind::Var) => {
            reads.insert(*at, *local);
        }
        hir::Node::Statement(hir::Stmt::Declare {
            local: declared,
            value: Some(value),
        }) if matches!(body.locals[*declared].kind, LocalKind::Let | LocalKind::Var) => {
            initializers.insert(*declared, value.at);
        }
        _ => {}
    });
    let mut at = use_at;
    let mut seen = HashSet::new();
    while seen.insert(at) {
        at = *initializers.get(reads.get(&at)?)?;
        if let Some(call) = within(at) {
            return Some(call);
        }
    }
    None
}

fn contains_location(outer: Location, inner: Location) -> bool {
    inner.file == outer.file
        && inner.span.start >= outer.span.start
        && inner.span.end <= outer.span.end
}

/// The only distinct source location, if the locations identify one.
fn unique_location(mut locations: impl Iterator<Item = Location>) -> Option<Location> {
    let first = locations.next()?;
    locations.all(|location| location == first).then_some(first)
}

/// A reread makes its own calls. The same final HIR is used regardless
/// of what caused the reread (GEN-7).
fn concrete_body_calls(
    program: &Program,
    instance: &crate::instance::CheckedInstance,
    independent: Option<&HashSet<(Location, InstanceKey)>>,
    made: &mut Vec<Made>,
) {
    let mut calls = Vec::new();
    instance.walk_calls(&mut |expression| made_at(program, expression, &mut calls));
    made.extend(calls.into_iter().filter(|call| {
        call.required.is_none()
            && !independent.is_some_and(|calls| calls.contains(&source_call_key(program, call)))
            && call.type_packs.iter().all(|pack| {
                pack.forwarded_from.is_none() && pack.types_with_prefix().all(super::fit::whole)
            })
            && call
                .generics
                .iter()
                .enumerate()
                .all(|(position, argument)| {
                    resolved_default_argument(argument)
                        || call
                            .type_packs
                            .iter()
                            .any(|pack| pack.parameter == position)
                })
    }));
}

/// Graph settlement can finish an unresolved call without rereading
/// the body. The source's already-resolved calls still stand there.
fn made_after_inference(
    program: &Program,
    source: &hir::Body,
    settled: &crate::instance::CheckedInstance,
    made: &mut Vec<Made>,
) {
    let mut pending = HashSet::new();
    walk_nested_calls(&source.statements, &mut |expression| {
        if super::calls::pending_function_inference(&expression.kind)
            || matches!(
                expression.kind,
                ExprKind::Call {
                    callee: Callee::DeferredOperator(_),
                    ..
                } | ExprKind::DeferredBinary { .. }
                    | ExprKind::DeferredNegation { .. }
            )
        {
            pending.insert(expression.at);
        }
    });
    if pending.is_empty() {
        return;
    }
    settled.walk_calls(&mut |expression| {
        if pending.contains(&expression.at)
            && let Some(callee @ (Callee::Function { .. } | Callee::Candidate { .. })) =
                called_or_referenced(expression)
            && callee.generics().iter().all(resolved_default_argument)
        {
            made_at(program, expression, made);
        }
    });
}

/// The calls of generic declarations `expression` makes, at any depth.
fn made_by(program: &Program, expression: &Expr, made: &mut Vec<Made>) {
    expression.walk(&mut |expression| {
        visit_anonymous_bodies(expression, &mut |part| made_at(program, part, made));
    });
}

fn default_passes_arguments(program: &Program, call: &Made, declared: &[Location]) -> bool {
    call.required.is_none()
        && matches!(
            program.modules[call.callee.0].details.get(call.callee.1),
            Some(Detail::Callable(_))
        )
        && forwards_default_types(&call.generics, &call.type_packs, |at| {
            declared.contains(&at)
        })
}

/// A type-only forwarding step can be recovered from the specialized
/// omitted default. Computed const arguments and packs still use the
/// declaration's instance walk to evaluate their own obligations.
pub(super) fn forwards_default_types(
    generics: &[Argument],
    type_packs: &[hir::TypePackArgument],
    owns: impl Fn(Location) -> bool,
) -> bool {
    type_packs.is_empty()
        && generics.iter().all(|argument| match argument {
            Argument::Type(ty) => !ty.any_part(
                &|part| matches!(part, Type::Unknown | Type::PackMember { .. }),
                &|constant| !resolved_default_constant(&constant.value),
            ),
            other => resolved_default_argument(other),
        })
        && generics.iter().any(|argument| match argument {
            Argument::Type(ty) => ty.any_part(
                &|part| matches!(part, Type::Parameter { at, .. } if owns(*at)),
                &|_| false,
            ),
            _ => false,
        })
}

/// Only calls specialization makes, rather than calls already known
/// when the written default was checked, get an omitted-default path.
pub(super) fn dependent_default_call_sites(
    program: &Program,
    owner: (usize, usize),
    expression: &Expr,
) -> Vec<Location> {
    let Detail::Callable(signature) = &program.modules[owner.0].details[owner.1] else {
        return Vec::new();
    };
    let declared: Vec<_> = signature
        .generics
        .iter()
        .map(|generic| generic.at)
        .collect();
    let mut calls = Vec::new();
    made_by(program, expression, &mut calls);
    calls
        .into_iter()
        .filter(|call| default_passes_arguments(program, call, &declared))
        .map(|call| call.at)
        .collect()
}

/// The calls an omitted, specialized default makes with resolved arguments
/// and evidence. Follow these as ordinary instances, including helper bodies
/// that can themselves omit an inherited default (GEN-16, UNIT-8).
pub(super) fn concrete_default_calls(
    program: &Program,
    expression: &Expr,
    (path, dependent_calls): (&Rc<MakingPath>, &[Location]),
    made: &mut Vec<Made>,
) {
    fn concrete(answer: &hir::Answer) -> bool {
        match answer {
            hir::Answer::Candidate {
                generics,
                requirements,
                ..
            } => {
                generics.iter().all(resolved_default_argument) && requirements.iter().all(concrete)
            }
            hir::Answer::Stated(_) | hir::Answer::Unread => false,
        }
    }
    let mut calls = Vec::new();
    made_by(program, expression, &mut calls);
    made.extend(calls.into_iter().filter_map(|mut call| {
        if call.required.is_some()
            || !call.generics.iter().all(resolved_default_argument)
            || !call.answers.iter().all(concrete)
        {
            return None;
        }
        if dependent_calls.contains(&call.at) {
            call.via = Some(MakingPath::new(
                MakingCall::new(
                    program,
                    call.callee,
                    &call.generics,
                    &call.type_packs,
                    call.at,
                ),
                Some(path.clone()),
            ));
        }
        Some(call)
    }));
}

/// The callable reached by a call or a function reference.
pub(super) fn called_or_referenced(expression: &Expr) -> Option<&Callee> {
    match &expression.kind {
        ExprKind::Call { callee, .. } => Some(callee),
        ExprKind::StaticCallable(callee) => Some(callee),
        _ => None,
    }
}

/// The instance a call, function reference, or struct construction makes.
fn made_at(program: &Program, expression: &Expr, made: &mut Vec<Made>) {
    match &expression.kind {
        ExprKind::Call {
            callee, arguments, ..
        } => make_call(
            callee,
            expression.at,
            program.known_const_inputs(callee, arguments),
            made,
        ),
        ExprKind::StaticCallable(callee) => made_callee(callee, expression.at, made),
        ExprKind::Construct {
            module,
            declaration,
            generic_value_types,
            ..
        } if let Type::Named { arguments, .. } = &expression.ty
            && !arguments.is_empty() =>
        {
            made.push(Made {
                callee: (*module, *declaration),
                generics: arguments.clone(),
                generic_value_types: generic_value_types.clone(),
                type_packs: Vec::new(),
                constants: ConstArguments::default(),
                answers: Vec::new(),
                test_candidates: None,
                required: None,
                at: expression.at,
                via: None,
            });
        }
        _ => {}
    }
}

/// Record the instance reached by a concrete call or static reference (GEN-7).
/// A call exposed by forwarding carries the supplying call's location.
pub(super) fn made_callee(callee: &Callee, at: Location, made: &mut Vec<Made>) {
    make_call(callee, at, ConstArguments::default(), made);
}

fn make_call(callee: &Callee, at: Location, constants: ConstArguments, made: &mut Vec<Made>) {
    match callee {
        Callee::Function {
            module,
            declaration,
            generics,
            type_packs,
            requirements,
            ..
        }
        | Callee::Candidate {
            module,
            declaration,
            generics,
            type_packs,
            requirements,
            ..
        } if !generics.is_empty()
            || !requirements.is_empty()
            || callee.test_candidates().is_some()
            || constants.limit.is_some()
            || constants.outgrown
            || !constants.values.is_empty() =>
        {
            made.push(Made {
                callee: (*module, *declaration),
                generics: generics.clone(),
                generic_value_types: callee.generic_value_types().to_vec(),
                type_packs: type_packs.clone(),
                constants,
                answers: requirements.clone(),
                test_candidates: callee.test_candidates(),
                required: None,
                at,
                via: None,
            })
        }
        // GEN-16: an operation the enclosing declaration requires, whose
        // candidate a call of that declaration answers.
        Callee::Required { requirement, .. } => made.push(Made {
            callee: (usize::MAX, usize::MAX),
            generics: Vec::new(),
            generic_value_types: Vec::new(),
            type_packs: Vec::new(),
            constants: ConstArguments::default(),
            answers: Vec::new(),
            test_candidates: None,
            required: Some(*requirement),
            at,
            via: None,
        }),
        _ => {}
    }
}

/// A deferred call resolved by forwarding carries the path from its
/// own location to the call that supplied the pack, and the const inputs
/// it gives in the forwarding instance (FN-1, GEN-7).
pub(super) fn made_forwarded_callee(
    callee: &Callee,
    constants: ConstArguments,
    at: Location,
    via: Rc<MakingPath>,
    made: &mut Vec<Made>,
) {
    let index = made.len();
    make_call(callee, at, constants, made);
    if let Some(call) = made.get_mut(index) {
        call.via = Some(via);
    }
}

/// `answer`, recorded at a call in a generic body, for an instance of
/// that body: the body's generic arguments, `map`, in place, and what
/// the instance's caller answers the body's own requirements with,
/// `answers`, in place of each it states (`Answer::Stated`).
fn answered_in(
    program: &Program,
    answer: &hir::Answer,
    map: &[(Location, &Argument)],
    declared: &[Location],
    enclosing_packs: &PackTypes<'_>,
    answers: &[hir::Answer],
) -> hir::Answer {
    match answer {
        hir::Answer::Candidate {
            operator,
            module,
            declaration,
            generics,
            type_packs,
            requirements,
        } => {
            let mut type_packs = type_packs.clone();
            for pack in &mut type_packs {
                pack.place_types(|ty| placed(substitute_within(ty, map), declared));
                enclosing_packs.place_forwarded(pack);
            }
            hir::Answer::Candidate {
                operator: *operator,
                module: *module,
                declaration: *declaration,
                generics: generics
                    .iter()
                    .map(|argument| given_in(program, argument, map, declared))
                    .collect(),
                type_packs,
                requirements: requirements
                    .iter()
                    .map(|answer| {
                        answered_in(program, answer, map, declared, enclosing_packs, answers)
                    })
                    .collect(),
            }
        }
        hir::Answer::Stated(position) => answers
            .get(*position)
            .cloned()
            .unwrap_or(hir::Answer::Unread),
        hir::Answer::Unread => hir::Answer::Unread,
    }
}

/// GEN-3: whether `ty` is in one of `categories`. Only a nominal
/// declaration has a category, and a struct's is told by whether it is
/// abstract. An unresolved parameter can use facts stated by its own
/// declaration's requirement.
pub(super) fn category_holds(program: &Program, ty: &Type, categories: Categories) -> Option<bool> {
    if let Some(known) = Categories::of(program, ty) {
        return Some(known.is_some_and(|category| category.within(categories)));
    }
    let (at, subject) = match ty {
        Type::Parameter { at, .. } => (*at, CategorySubject::Parameter(*at)),
        Type::PackMember { pack, key, .. } => (
            *pack,
            CategorySubject::Member {
                pack: *pack,
                key,
                guaranteed: guaranteed_member(program, *pack, key),
            },
        ),
        _ => return None,
    };
    for (index, module) in program.modules.iter().enumerate() {
        for (position, declaration) in module.declarations.iter().enumerate() {
            let Some((parameters, condition)) = required(program, (index, position)) else {
                continue;
            };
            if parameters.iter().any(|generic| generic.at == at) {
                let file = declaration.at.file;
                // A stated set within those asked holds; one apart from
                // them does not, and neither does one that excludes them.
                return category_facts(&condition, program, file, subject, true)
                    .into_iter()
                    .find_map(|(stated, positive)| {
                        if positive && stated.within(categories) {
                            Some(true)
                        } else if positive && stated.intersection(categories).is_empty()
                            || !positive && categories.within(stated)
                        {
                            Some(false)
                        } else {
                            None
                        }
                    });
            }
        }
    }
    None
}

/// The symbolic type whose declaration may state a category (GEN-3, GEN-17).
#[derive(Clone, Copy)]
enum CategorySubject<'a> {
    Parameter(Location),
    Member {
        pack: Location,
        key: &'a Constant,
        guaranteed: bool,
    },
}

/// GEN-7 and GEN-10: only an existing member inherits universal facts.
/// A known nonnegative key must be below the pack's effective minimum.
fn guaranteed_member(program: &Program, pack: Location, key: &Constant) -> bool {
    let ConstantValue::Int(position) = key.value else {
        return false;
    };
    u64::try_from(position).ok().is_some_and(|position| {
        type_pack_bounds(program, pack).is_some_and(|(minimum, _)| position < minimum)
    })
}

/// Facts implied by a true clause: the subject is in one of a set of
/// categories (`true`), or in none of them (`false`). Conjunction collects
/// facts; a disjunction keeps what both alternatives say, so
/// `S in struct || S in abstract struct` states a struct of either kind
/// (GEN-3). Negation reverses these operations rather than turning a
/// non-struct into an enum.
fn category_facts(
    node: &SourceUse,
    program: &Program,
    file: FileId,
    subject: CategorySubject<'_>,
    positive: bool,
) -> Vec<(Categories, bool)> {
    let node = &node.condition_term();
    match node.predicate() {
        Some(Predicate::Not) => node.operand(Operand::Sole).map_or_else(Vec::new, |inner| {
            category_facts(&inner, program, file, subject, !positive)
        }),
        Some(Predicate::And | Predicate::Or) => {
            let Some((left, right)) = node.predicate_pair() else {
                return Vec::new();
            };
            let mut left = category_facts(&left, program, file, subject, positive);
            let right = category_facts(&right, program, file, subject, positive);
            if (node.predicate() == Some(Predicate::And)) == positive {
                left.extend(right);
                return left;
            }
            // Either side holds: in one of A or in one of B is in one of
            // both sets; in none of A or in none of B is in none of what
            // they share.
            let mut either = Vec::new();
            for &(stated, inside) in &left {
                for &(other, also) in &right {
                    let fact = match (inside, also) {
                        (true, true) => (stated.union(other), true),
                        (false, false) if !stated.intersection(other).is_empty() => {
                            (stated.intersection(other), false)
                        }
                        _ => continue,
                    };
                    if !either.contains(&fact) {
                        either.push(fact);
                    }
                }
            }
            either
        }
        None if positive && node.quantifier() == Some(CollectionMode::All) => {
            let at = match subject {
                CategorySubject::Parameter(at)
                | CategorySubject::Member {
                    pack: at,
                    guaranteed: true,
                    ..
                } => at,
                CategorySubject::Member {
                    guaranteed: false, ..
                } => return Vec::new(),
            };
            let (Some(view), Some(body)) = (node.iteration_domain(), node.iteration_body()) else {
                return Vec::new();
            };
            let names_subject = |name: &SourceUse| {
                matches!(
                    program.binding_of(name.owner, name.used),
                    Some(Binding::Local { at: declared, .. }) if *declared == at
                )
            };
            // GEN-10: over a type that is no struct an `each` over
            // `field_types(S)` does not hold, so where it must hold `S`
            // is a struct, abstract or not.
            if let Some((_, name)) = field_view(view.clone()) {
                return if names_subject(&name) {
                    vec![(Categories::ANY_STRUCT, true)]
                } else {
                    Vec::new()
                };
            }
            let Some((view, name)) = pack_view(view) else {
                return Vec::new();
            };
            if view.bare_name() != Some("types") || !names_subject(&name) {
                return Vec::new();
            }
            let Some(bound) = node.quantifier_name() else {
                return Vec::new();
            };
            category_facts(
                &body,
                program,
                file,
                CategorySubject::Parameter(Location::new(file, bound.span)),
                true,
            )
        }
        Some(Predicate::Membership) => {
            let Some((left, right)) = node.predicate_pair() else {
                return Vec::new();
            };
            if !right.category_operand() {
                return Vec::new();
            }
            let matches = match subject {
                CategorySubject::Parameter(at) => matches!(
                    program.binding_of(left.owner, left.used),
                    Some(Binding::Local { at: declared, .. }) if *declared == at
                ),
                // GEN-17: a category asserted for one reflected key is
                // evidence only for that member.
                CategorySubject::Member { pack, key, .. } => program
                    .written_of(left.owner, left.used)
                    .is_some_and(|written| {
                        matches!(
                            &written.ty,
                            Type::PackMember { pack: written_pack, key: member_key, .. }
                                if *written_pack == pack
                                    && member_key.value.same(&key.value) == Some(true)
                        )
                    }),
            };
            if !matches {
                return Vec::new();
            }
            vec![(Categories::written(&right), positive)]
        }
        _ => Vec::new(),
    }
}

/// What a candidate's condition is checked against at a call.
pub(super) struct Condition<'c> {
    /// Declaration identities used to prove category facts of symbolic types.
    pub(super) program: &'c Program,
    /// The value an option has at the call: what the call gives it, or
    /// its default. `None` when it is no constant this pass reads.
    pub(super) value_of: &'c dyn Fn(&str) -> Option<ConstantValue>,
    /// What a constant the condition compares the option named with
    /// comes to, as a value of the option's type (`crate::constant`).
    /// `None` when it is no constant this pass reads.
    pub(super) constant: &'c dyn Fn(&SourceUse, &str) -> Option<ConstantValue>,
    /// What a generic parameter of the candidate stands for at the
    /// call. `None` for a name that is no generic parameter of it.
    pub(super) type_of: &'c dyn Fn(&str) -> Option<Type>,
    /// What a type written in the condition means, the candidate's
    /// generic parameters in place. `None` for what is no type, or is
    /// not known.
    pub(super) annotation: &'c dyn Fn(&SourceUse) -> Option<Type>,
    /// Whether a named operator requirement written in the condition
    /// holds at the call (GEN-16). `None` when it cannot be told.
    pub(super) callable: &'c dyn Fn(&SourceUse) -> Option<bool>,
    /// A category fact, including a caller's stated generic requirement.
    pub(super) category: &'c dyn Fn(&SourceUse, Categories) -> Option<bool>,
    /// Set where a comparison is not told because a value it compares
    /// is one this compiler does not work out: a constant held by its
    /// name, or one not worked out. Such a constant is not taken as
    /// known, so a `requires` not told for it is not taken to hold.
    pub(super) unvalued: &'c std::cell::Cell<bool>,
}

fn resolved_default_constant(value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Member(member) => member.of.is_some(),
        ConstantValue::List(values) | ConstantValue::Tuple(values) => {
            values.iter().all(resolved_default_constant)
        }
        ConstantValue::Parameter { .. }
        | ConstantValue::Named { .. }
        | ConstantValue::Constructed { .. }
        | ConstantValue::Unary(..)
        | ConstantValue::Binary(..)
        | ConstantValue::Unevaluated
        | ConstantValue::Unknown => false,
        _ => true,
    }
}

/// A concrete application names no type or value parameter and uses
/// only known constant values, including those nested inside its types.
pub(super) fn resolved_default_argument(argument: &Argument) -> bool {
    match argument {
        Argument::Type(ty) => !ty.any_part(
            &|part| matches!(part, Type::Parameter { .. } | Type::Unknown),
            &|constant| !resolved_default_constant(&constant.value),
        ),
        Argument::Constant(constant) => resolved_default_constant(&constant.value),
        Argument::NoResult => true,
    }
}

/// True where `value` is, or holds, a constant this compiler does not
/// work out: one held by its name (`ConstantValue::Named`), or one not
/// worked out. A generic value parameter is none: it is given its value
/// where the call that gives it is read.
fn unworked(value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Named { .. } | ConstantValue::Unevaluated => true,
        ConstantValue::Unary(_, operand) | ConstantValue::Constructed { from: operand, .. } => {
            unworked(operand)
        }
        ConstantValue::Binary(_, left, right) => unworked(left) || unworked(right),
        ConstantValue::List(values) | ConstantValue::Tuple(values) => values.iter().any(unworked),
        _ => false,
    }
}

/// [`ConstantValue::equals`] of two values a condition compares, noting
/// in `of` where it is not told for a value not worked out.
fn compared(left: &ConstantValue, right: &ConstantValue, of: &Condition) -> Option<bool> {
    let told = left.equals(right);
    if told.is_none() && (unworked(left) || unworked(right)) {
        of.unvalued.set(true);
    }
    told
}

/// GEN-3: `strip_null(T)` is T without its outer `?`, read from a type
/// that is resolved, and binds nothing. Where a T is not yet resolved
/// the type it stands in supplies none. A `?` within a part of T is
/// untouched: `strip_null(list<i64?>)` is `list<i64?>`.
pub(super) fn strip_null(ty: Type) -> Option<Type> {
    // The common case, a type that names no `strip_null`, is returned
    // whole. The rebuild below then runs only on a type written in a
    // `requires`, whose nesting the parser bounds; it calls itself for
    // parts, so a type grown deep by instances is not walked here.
    if !ty.any_part(&|part| matches!(part, Type::StripNull(_)), &|_| false) {
        return Some(ty);
    }
    let part = |ty: Type| strip_null(ty).map(Box::new);
    match ty {
        Type::StripNull(inner) => {
            let inner = strip_null(*inner)?;
            let resolved = !inner.any_part(
                &|part| {
                    matches!(
                        part,
                        Type::Parameter { .. } | Type::PackMember { .. } | Type::Unknown
                    )
                },
                &|_| false,
            );
            if resolved {
                Some(match inner {
                    Type::Nullable(payload) => *payload,
                    other => other,
                })
            } else {
                None
            }
        }
        Type::Named {
            name,
            module,
            declaration,
            kind,
            arguments,
        } => Some(Type::Named {
            name,
            module,
            declaration,
            kind,
            arguments: arguments
                .into_iter()
                .map(|argument| match argument {
                    Argument::Type(ty) => strip_null(ty).map(Argument::Type),
                    argument => Some(argument),
                })
                .collect::<Option<Vec<_>>>()?,
        }),
        Type::Tuple(elements) => Some(Type::Tuple(
            elements
                .into_iter()
                .map(strip_null)
                .collect::<Option<Vec<_>>>()?,
        )),
        Type::List { element, size } => Some(Type::List {
            element: part(*element)?,
            size,
        }),
        Type::Set(inner) => Some(Type::Set(part(*inner)?)),
        Type::Endpoint(inner) => Some(Type::Endpoint(part(*inner)?)),
        Type::Atomic(inner) => Some(Type::Atomic(part(*inner)?)),
        Type::Delta(inner) => Some(Type::Delta(part(*inner)?)),
        Type::Nullable(inner) => Some(Type::Nullable(part(*inner)?)),
        Type::Dict { key, value } => Some(Type::Dict {
            key: part(*key)?,
            value: part(*value)?,
        }),
        Type::RollingWindow {
            value,
            maximum,
            minimum,
        } => Some(Type::RollingWindow {
            value: part(*value)?,
            maximum,
            minimum,
        }),
        Type::Result { value, error } => Some(Type::Result {
            value: part(*value)?,
            error: part(*error)?,
        }),
        Type::Function(function) => Some(Type::Function(Box::new(crate::types::FunctionType {
            value: function.value,
            parameters: function
                .parameters
                .into_iter()
                .map(|parameter| {
                    let ty = match parameter {
                        crate::types::FunctionParameter::Fixed { name, ty } => {
                            crate::types::FunctionParameter::Fixed {
                                name,
                                ty: strip_null(ty)?,
                            }
                        }
                        other => other,
                    };
                    Some(ty)
                })
                .collect::<Option<Vec<_>>>()?,
            named_pack: function.named_pack,
            // GEN-3: an unresolved T in the result supplies no type
            // for the whole form, as it does in a parameter's type.
            result: match function.result {
                Some(result) => Some(strip_null(result)?),
                None => None,
            },
            result_admits_none: function.result_admits_none,
            reference: function.reference,
        }))),
        other => Some(other),
    }
}

/// [`same_type`] of two types a condition compares, noting in `of` where
/// it is not told for a constant in either that is not worked out:
/// `FBox<C>` beside `FBox<2.0>`, `C` computed by a call.
fn typed_alike(left: &Type, right: &Type, of: &Condition) -> Option<bool> {
    // ERR-9's unknown type agrees with any type for recovery. That
    // agreement cannot prove a requirement; a known mismatch still can.
    let told = match same_type(left, right) {
        Some(true) if !whole(left) || !whole(right) => None,
        answer => answer,
    };
    let unworked_in = |ty: &Type| ty.any_part(&|_| false, &|constant| unworked(&constant.value));
    if told.is_none() && (unworked_in(left) || unworked_in(right)) {
        of.unvalued.set(true);
    }
    told
}

/// The generic parameters of a function or a struct that states a
/// `requires`, and the condition it states. `None` for one that states
/// none.
fn required(
    program: &Program,
    (module, declaration): (usize, usize),
) -> Option<(&[GenericParameter], SourceUse)> {
    let declared_in = &program.modules[module];
    let declared = &declared_in.declarations[declaration];
    Some((
        generic_parameters(program, (module, declaration)),
        declared.written_condition(program)?,
    ))
}

/// GEN-13: both functions and structs can declare generic value slots.
fn generic_parameters(
    program: &Program,
    (module, declaration): (usize, usize),
) -> &[GenericParameter] {
    match program.modules[module].details.get(declaration) {
        Some(Detail::Callable(signature)) => &signature.generics,
        Some(Detail::Struct(read)) => &read.generics,
        _ => &[],
    }
}

/// An option of a candidate, by its name, with its type and the value a
/// call gives it, a default included (GEN-6).
pub(super) type CandidateOption = (String, Type, ConstantValue);

type QuantifiedCall<'a> = dyn Fn(&SourceUse, &RequirementType<'_>) -> Option<bool> + 'a;

/// What the place a `requires` is tested at says of it, beyond the
/// generic arguments ([`requires_holds`]).
struct Told<'t> {
    /// Whether this trial has established an outer type parameter's identity.
    symbolic_member: bool,
    /// GEN-7c: the stated type of each forwarded value by callee slot.
    value_types: &'t [(usize, Type)],
    /// The options of a candidate that are no generic parameters of it,
    /// each with its type and the value the call gives it (GEN-6).
    options: &'t [CandidateOption],
    /// What a constant written in the condition comes to as a value of
    /// the type given (`crate::constant`), read where the declaration
    /// is written. `None` where it is no constant read so.
    constant: &'t dyn Fn(&SourceUse, Option<&Type>) -> Option<ConstantValue>,
    /// Whether a named operator requirement holds (GEN-16). `None`
    /// when it cannot be told.
    callable: &'t dyn Fn(&SourceUse) -> Option<bool>,
    /// Read a requirement using this iteration's bound type or key.
    quantified: &'t QuantifiedCall<'t>,
    /// See [`Condition::unvalued`].
    unvalued: &'t std::cell::Cell<bool>,
    /// The types each pack parameter takes at the call (GEN-10).
    type_packs: &'t [hir::TypePackArgument],
    /// A failed pack member lookup while judging this condition.
    member_fault: Option<&'t std::cell::RefCell<Option<super::dependent_packs::MemberFault>>>,
}

/// GEN-6: what the operator's condition says of the types and values
/// bound by the candidate's declared parameters. Callability requirements
/// and options the declaration leaves open still need call-site facts.
pub(super) fn declared_requirement(
    scope: &Scope,
    operator: (usize, usize),
    arguments: &[Argument],
) -> Option<bool> {
    let (_, condition) = required(scope.program, operator)?;
    requires_holds(
        scope.program,
        operator,
        arguments,
        &condition,
        &Told {
            symbolic_member: false,
            value_types: &[],
            options: &[],
            constant: &|node, ty| crate::constant::read((node.owner, node.used), ty, scope).ok(),
            callable: &|_| None,
            quantified: &|_, _| None,
            unvalued: &std::cell::Cell::new(false),
            type_packs: &[],
            member_fault: None,
        },
    )
}

/// Whether `condition`, the `requires` of `declaration` of `module`,
/// holds with `generics` for the declaration's generic parameters
/// (GEN-3). `None` when it cannot be told: a generic argument is not
/// known, or names a generic parameter of the declaration it is
/// written in, which is no one type.
fn requires_holds(
    program: &Program,
    (module, declaration): (usize, usize),
    generics: &[Argument],
    condition: &SourceUse,
    place: &Told,
) -> Option<bool> {
    let (parameters, _) = required(program, (module, declaration))?;
    let declared_in = &program.modules[module];
    let declared = &declared_in.declarations[declaration];
    // The generic value parameter of the declaration named `name`, by
    // its position.
    let option = |name: &str| {
        parameters.iter().position(|generic| {
            matches!(generic.kind, GenericKind::Value(_)) && generic.name == name
        })
    };
    // GEN-3: the value it has is the constant the generic arguments give
    // it, a default included.
    let given = |name: &str| place.options.iter().find(|(option, _, _)| option == name);
    let value_of = |name: &str| -> Option<ConstantValue> {
        if let Some((_, _, value)) = given(name) {
            return Some(value.clone());
        }
        match generics.get(option(name)?)? {
            Argument::Constant(constant) => Some(constant.value.clone()),
            Argument::Type(_) | Argument::NoResult => None,
        }
    };
    let own: Vec<Location> = parameters.iter().map(|generic| generic.at).collect();
    let map: Vec<(Location, &Argument)> = own.iter().copied().zip(generics).collect();
    let value_type = |query: &SourceUse| {
        let parameter = queried_parameter(program, query)?;
        let index = parameters
            .iter()
            .position(|generic| generic.at == parameter)?;
        let parameter = &parameters[index];
        let Some(Argument::Constant(constant)) = generics.get(index) else {
            return Some(None);
        };
        // GEN-13: at a typed slot, the callee's type is the type of the
        // parameter. Only an unmarked slot inherits a forwarded type.
        if let Some((_, ty)) = place.value_types.iter().find(|(slot, _)| *slot == index) {
            return Some(match parameter.kind {
                GenericKind::Value(Type::Unknown) => Some(ty.clone()),
                _ => declared_value_type(program, parameter, &map),
            });
        }
        Some(value_argument_type(
            program,
            parameter,
            &constant.value,
            &map,
        ))
    };
    // A caller's bare type parameter has an identity that GEN-3 may
    // compare. A nested open form may still normalize at instantiation.
    let told = |ty: Type| {
        (whole(&ty)
            && (!names_parameter(&ty)
                || (place.symbolic_member
                    && matches!(&ty, Type::Parameter { at, .. } if !own.contains(at)))))
        .then_some(ty)
    };
    let type_of = |name: &str| -> Option<Type> {
        let index = parameters.iter().position(|generic| generic.name == name)?;
        match generics.get(index)? {
            Argument::Type(ty) => told(ty.clone()),
            Argument::Constant(_) | Argument::NoResult => None,
        }
    };
    let file = declared_in.files[declared.file].file;
    let pack = |view: &SourceUse, pack: &SourceUse| -> Option<&hir::TypePackArgument> {
        // `types` here is the language's pack view. A resolved name
        // belongs to a different declaration.
        if program.binding_of(view.owner, view.used).is_some() {
            return None;
        }
        let Binding::Local { at, .. } = program.binding_of(pack.owner, pack.used)? else {
            return None;
        };
        let parameter = parameters.iter().position(|generic| generic.at == *at)?;
        place
            .type_packs
            .iter()
            .find(|pack| pack.parameter == parameter)
    };
    let pack_types = super::dependent_packs::PackTypes::new(parameters, place.type_packs);
    let keyed_type = |node: &SourceUse, keys: &[ConstraintKey<'_>]| -> Option<Type> {
        let read = program.written_of(node.owner, node.used)?;
        let mut map = map.clone();
        map.extend(keys.iter().map(|key| (key.at, &key.argument)));
        // GEN-10: a known outer shape can rule out a quantified entry
        // without resolving every nested generic. same_type keeps a
        // possible match unknown; this check never contributes a binding.
        let projected = |ty| {
            if keys.is_empty() {
                told(placed(ty, &own))
            } else {
                Some(ty)
            }
        };
        // GEN-10: tuple operands expand captures even without an indexed
        // PackMember; a pack's ordinary generic slot is deliberately unknown.
        match pack_types.project(&read.ty, &map) {
            // GEN-3: `strip_null(T)` reads the resolved T without its
            // outer `?`; an unresolved T supplies no type.
            Ok(ty) => strip_null(ty).and_then(projected),
            Err(fault) => {
                if let Some(target) = place.member_fault {
                    target.borrow_mut().get_or_insert(fault);
                }
                None
            }
        }
    };
    let written = |node: &SourceUse| keyed_type(node, &[]);
    // GEN-10: `field_types(Row)` names a type where the declaration is
    // written: a struct, an enum or a native type, over which neither
    // quantifier holds. A struct that takes generic arguments names no
    // one type.
    let named = |name: &SourceUse| -> Option<Type> {
        let Binding::Declarations {
            module,
            declarations,
        } = program.binding_of(name.owner, name.used)?
        else {
            return None;
        };
        declarations.iter().find_map(|&declaration| {
            let declared = &program.modules[*module].declarations[declaration];
            let kind = match declared.kind {
                DeclarationKind::Struct => {
                    match program.modules[*module].details.get(declaration) {
                        // GEN-10: "one whose only parameter is a pack that
                        // admits none may be named bare", with the empty pack.
                        Some(Detail::Struct(read))
                            if matches!(
                                read.generics.as_slice(),
                                [] | [GenericParameter {
                                    kind: GenericKind::Pack { minimum: 0, .. },
                                    ..
                                }]
                            ) =>
                        {
                            NamedKind::Struct
                        }
                        _ => return None,
                    }
                }
                DeclarationKind::Enum => NamedKind::Enum,
                DeclarationKind::NativeType => NamedKind::Native,
                _ => return None,
            };
            Some(Type::Named {
                name: declared.name.clone(),
                module: *module,
                declaration,
                arguments: Vec::new(),
                kind,
            })
        })
    };
    let callable = |call: &SourceUse, keys: &[ConstraintKey<'_>]| {
        let written = |operand: &SourceUse| {
            let ty = placed(keyed_type(operand, keys)?, &own);
            (whole(&ty) && !names_parameter(&ty)).then_some(ty)
        };
        (place.quantified)(call, &written)
    };
    // A constant the condition compares an option with is a value of
    // the option's type (EXPR-5), its generic parameters in place.
    let constant = |node: &SourceUse, name: &str| -> Option<ConstantValue> {
        if let Some((_, ty, _)) = given(name) {
            return (place.constant)(node, Some(ty));
        }
        let ty = match &parameters[option(name)?].kind {
            GenericKind::Value(ty) => placed(substitute_within(ty, &map), &own),
            _ => return None,
        };
        (place.constant)(node, Some(&ty))
    };
    let category = |node: &SourceUse, category| {
        let raw = (node.named_type())
            .then(|| node.name())
            .flatten()
            .and_then(|name| {
                parameters
                    .iter()
                    .position(|generic| generic.name == name.text.as_ref())
            })
            .and_then(|index| generics.get(index))
            .and_then(|argument| match argument {
                Argument::Type(ty) => Some(ty.clone()),
                Argument::Constant(_) | Argument::NoResult => None,
            })
            .or_else(|| {
                let read = program.written_of(node.owner, node.used)?;
                pack_types.project(&read.ty, &map).ok()
            })?;
        category_holds(program, &raw, category)
    };
    holds_with_packs(
        condition,
        &Condition {
            program,
            value_of: &value_of,
            constant: &constant,
            type_of: &type_of,
            annotation: &written,
            callable: place.callable,
            category: &category,
            unvalued: place.unvalued,
        },
        Some(&PackScope {
            file,
            pack: &pack,
            annotation: &keyed_type,
            callable: &callable,
            constant: place.constant,
            named: &named,
            value_type: &value_type,
        }),
        &[],
    )
}

/// The rejection of a call of a function, or an application of a
/// struct, at `at`, whose `requires`, `condition`, does not hold
/// (GEN-3).
fn unmet(
    program: &Program,
    (module, declaration): (usize, usize),
    at: Location,
    condition: &SourceUse,
) -> hgl_diagnostics::Diagnostic {
    let declared_in = &program.modules[module];
    let declared = &declared_in.declarations[declaration];
    let what = match declared.kind {
        DeclarationKind::Struct => "application",
        _ => "call",
    };
    error(
        Category::Constraint,
        codes::REQUIRES_UNMET,
        at,
        format!(
            "the `requires` of `{}` does not hold for this {what}",
            declared.name
        ),
        "GEN-3",
    )
    .with_related(
        Location::new(declared_in.files[declared.file].file, condition.span()),
        "the condition that does not hold",
    )
}

/// The rejection of a call of a function, or an application of a
/// struct, at `at`, whose `requires`, `condition`, is not told for a
/// constant this compiler does not work out: such a constant is not
/// taken as known (UNIT-13), so the `requires` is not taken to hold
/// (GEN-3).
fn untold(
    program: &Program,
    (module, declaration): (usize, usize),
    at: Location,
    condition: &SourceUse,
) -> hgl_diagnostics::Diagnostic {
    untold_with_reason(
        program,
        (module, declaration),
        at,
        condition,
        "this compiler does not work out a constant it compares",
    )
}

/// A condition that cannot be judged has the diagnostic of an unmet
/// requirement and says why this compiler cannot tell whether it holds.
fn untold_with_reason(
    program: &Program,
    (module, declaration): (usize, usize),
    at: Location,
    condition: &SourceUse,
    reason: &str,
) -> hgl_diagnostics::Diagnostic {
    let declared_in = &program.modules[module];
    let declared = &declared_in.declarations[declaration];
    let what = match declared.kind {
        DeclarationKind::Struct => "application",
        _ => "call",
    };
    error(
        Category::Constraint,
        codes::REQUIRES_UNMET,
        at,
        format!(
            "the `requires` of `{}` is not known to hold for this {what}: {reason}",
            declared.name
        ),
        "GEN-3",
    )
    .with_related(
        Location::new(declared_in.files[declared.file].file, condition.span()),
        "the condition that is not told",
    )
}

/// Every struct a type applies, at any depth, with the generic
/// arguments it gives it: none for a struct that takes none.
fn struct_applications(ty: &Type, found: &mut Vec<((usize, usize), Vec<Argument>)>) {
    match ty {
        Type::Named {
            module,
            declaration,
            arguments,
            kind,
            ..
        } => {
            if *kind == NamedKind::Struct {
                found.push(((*module, *declaration), arguments.clone()));
            }
            for argument in arguments {
                if let Argument::Type(argument) = argument {
                    struct_applications(argument, found);
                }
            }
        }
        Type::Tuple(elements) => elements
            .iter()
            .for_each(|element| struct_applications(element, found)),
        Type::List { element, .. } => struct_applications(element, found),
        Type::Set(inner)
        | Type::Endpoint(inner)
        | Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Trace { cell: inner, .. }
        | Type::Nullable(inner)
        | Type::StripNull(inner) => struct_applications(inner, found),
        Type::Dict { key, value } => {
            struct_applications(key, found);
            struct_applications(value, found);
        }
        Type::RollingWindow { value, .. } => struct_applications(value, found),
        Type::Result { value, error } => {
            struct_applications(value, found);
            struct_applications(error, found);
        }
        Type::Function(function) => function
            .types()
            .for_each(|ty| struct_applications(ty, found)),
        Type::TypeValue
        | Type::Scalar(_)
        | Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown => {}
    }
}

/// Whether a candidate's condition holds at a call. `None` when it
/// cannot be told: the condition is of a form this pass does not read,
/// an option's value is no constant, or a type in it is not known.
///
/// GEN-6: a candidate compares "the option with constants: `requires
/// zero == .error`, `requires zero in {.ieee, .nan}`". GEN-3: a
/// condition "may use type/category membership, equalities": of a
/// generic parameter, `T == i64` or `T in {i64, f64}`. GEN-15:
/// "negation binds before conjunction, which binds before disjunction".
pub(super) fn holds(node: &SourceUse, of: &Condition) -> Option<bool> {
    holds_with_packs(node, of, None, &[])
}

/// A compile-time key bound by a GEN-17 quantifier.
#[derive(Clone)]
struct ConstraintKey<'a> {
    name: &'a str,
    at: Location,
    argument: Argument,
}

impl ConstraintKey<'_> {
    fn value(&self) -> Option<&ConstantValue> {
        match &self.argument {
            Argument::Constant(constant) => Some(&constant.value),
            Argument::Type(_) | Argument::NoResult => None,
        }
    }
}

type PackView<'a> = dyn Fn(&SourceUse, &SourceUse) -> Option<&'a hir::TypePackArgument> + 'a;
type KeyedType<'a> = dyn Fn(&SourceUse, &[ConstraintKey<'_>]) -> Option<Type> + 'a;
type KeyedCall<'a> = dyn Fn(&SourceUse, &[ConstraintKey<'_>]) -> Option<bool> + 'a;
type ScopedConstant<'a> = dyn Fn(&SourceUse, Option<&Type>) -> Option<ConstantValue> + 'a;

/// The known packs and written types of a declaration being specialized.
struct PackScope<'a> {
    file: FileId,
    pack: &'a PackView<'a>,
    annotation: &'a KeyedType<'a>,
    callable: &'a KeyedCall<'a>,
    constant: &'a ScopedConstant<'a>,
    /// The type a name written in the condition declares, a struct
    /// that takes no generic argument (GEN-10's `field_types(Row)`).
    named: &'a dyn Fn(&SourceUse) -> Option<Type>,
    /// GEN-7c: read a forwarded value's type using the caller's trial.
    /// The outer option identifies a generic query in this scope, and
    /// the inner option gives its type when known.
    value_type: &'a dyn Fn(&SourceUse) -> Option<Option<Type>>,
}

/// GEN-13: a resolved generic argument has the type of its written
/// slot, or the ordinary type of the constant for an unmarked parameter.
fn value_argument_type(
    program: &Program,
    parameter: &GenericParameter,
    value: &ConstantValue,
    given: &[(Location, &Argument)],
) -> Option<Type> {
    if matches!(value, ConstantValue::Named { .. }) {
        return declared_value_type(program, parameter, given);
    }
    if !resolved_default_constant(value) || !crate::constant::worked_out(value) {
        return None;
    }
    match parameter.kind {
        GenericKind::Value(Type::Unknown) => crate::constant::ordinary_type(program, value),
        _ => declared_value_type(program, parameter, given),
    }
}

/// GEN-13: the ordinary type specified by a value slot whose dependencies
/// have been resolved. A value parameter inferred from usage can be untyped.
fn declared_value_type(
    program: &Program,
    parameter: &GenericParameter,
    given: &[(Location, &Argument)],
) -> Option<Type> {
    let ty = program.specialize_type(value_slot_type(parameter)?, given);
    (whole(&ty) && !names_parameter(&ty)).then_some(ty)
}

fn value_slot_type(parameter: &GenericParameter) -> Option<&Type> {
    match &parameter.kind {
        GenericKind::Value(ty) if *ty != Type::Unknown => Some(ty),
        _ => None,
    }
}

fn instance_value_type(
    program: &Program,
    parameters: &[GenericParameter],
    map: &[(Location, &Argument)],
    inherited: &[(usize, Type)],
    at: Location,
) -> Option<Type> {
    let (slot, parameter) = parameters
        .iter()
        .enumerate()
        .find(|(_, parameter)| parameter.at == at)?;
    let value = map
        .iter()
        .find_map(|(parameter, argument)| match argument {
            Argument::Constant(constant) if *parameter == at => Some(&constant.value),
            _ => None,
        })?;
    declared_value_type(program, parameter, map)
        .or_else(|| {
            inherited
                .iter()
                .find_map(|(index, ty)| (*index == slot).then(|| ty.clone()))
        })
        .or_else(|| value_argument_type(program, parameter, value, map))
}

fn types_of_forwarded_values(
    program: &Program,
    parameters: &[GenericParameter],
    map: &[(Location, &Argument)],
    inherited: &[(usize, Type)],
    arguments: &[Argument],
) -> Vec<(usize, Type)> {
    arguments
        .iter()
        .enumerate()
        .filter_map(|(slot, arg)| {
            let at = forwarded_parameter(arg)?;
            Some((
                slot,
                instance_value_type(program, parameters, map, inherited, at)?,
            ))
        })
        .collect()
}

/// GEN-13: read each concretely supplied generic value's type before
/// placing its argument into a call of a different declaration.
pub(crate) fn placed_value_types(
    program: &Program,
    owner: (usize, usize),
    bindings: &[(Location, &Argument)],
    inherited: &[(usize, Type)],
    arguments: &[Argument],
) -> Vec<(usize, Type)> {
    types_of_forwarded_values(
        program,
        generic_parameters(program, owner),
        bindings,
        inherited,
        arguments,
    )
}

/// GEN-13: carry only the evidence that an unmarked receiver cannot
/// already read from the value. Canonicalize the order for instance keys.
pub(crate) fn inherited_value_types(
    program: &Program,
    callee: (usize, usize),
    arguments: &[Argument],
    mut types: Vec<(usize, Type)>,
) -> Vec<(usize, Type)> {
    let parameters = generic_parameters(program, callee);
    types.retain(|(slot, ty)| {
        parameters
            .get(*slot)
            .is_some_and(|parameter| matches!(parameter.kind, GenericKind::Value(Type::Unknown)))
            && matches!(arguments.get(*slot), Some(Argument::Constant(constant)) if
                crate::constant::ordinary_type(program, &constant.value)
                    .is_none_or(|ordinary| same_type(&ordinary, ty) != Some(true)))
    });
    types.sort_unstable_by_key(|(slot, _)| *slot);
    types
}

/// GEN-7c and EXPR-5: report a forwarded value type that cannot give a
/// value to the receiving slot. A known constant can also fix a list size.
fn forwarded_type_mismatch(
    program: &Program,
    callee: (usize, usize),
    at: Location,
    generics: &[Argument],
    (value_types, required): (&[(usize, Type)], &[usize]),
) -> Option<Diagnostic> {
    if value_types.is_empty() && required.is_empty() {
        return None;
    }
    let parameters = generic_parameters(program, callee);
    let given: Vec<_> = parameters
        .iter()
        .map(|parameter| parameter.at)
        .zip(generics)
        .collect();
    parameters.iter().zip(generics).enumerate().find_map(|(slot, (parameter, argument))| {
        let source_type = value_types.iter().find_map(|(index, ty)| (*index == slot).then_some(ty));
        if source_type.is_none() && !required.contains(&slot) {
            return None;
        }
        let expected = program.specialize_type(value_slot_type(parameter)?, &given);
        let Argument::Constant(constant) = argument else { return None };
        let name = &program.modules[callee.0].declarations[callee.1].name;
        let place = format!("the generic parameter `{}` of `{name}`", parameter.name);
        let Some(ty) = source_type
            .cloned()
            .or_else(|| crate::constant::ordinary_type(program, &constant.value))
        else {
            if matches!(expected, Type::Nullable(_)) && matches!(constant.value, ConstantValue::Null) {
                return None;
            }
            return Some(error(
                Category::Type, codes::TYPE_MISMATCH, at,
                format!("the forwarded argument's type is not known to fit {place}, which is `{expected}`"),
                "EXPR-5",
            ));
        };
        let known = resolved_default_constant(&constant.value);
        let mismatch = !whole(&ty) || !whole(&expected)
            || !forwarded_identity(&ty, &expected, known)
            || (!known && super::fit::unsized_at_sized_pattern(&expected, &ty));
        let fault = if mismatch {
            crate::constant::Fault::Mismatch(Some(Box::new(ty)))
        } else {
            let read = crate::constant::Typed::of(constant.value.clone(), Some(ty));
            crate::constant::fit(read, Some(&expected), program).err()?
        };
        fault.report(at, &place, &expected)
    })
}

/// TYPE-3 and TYPE-10: preserve nominal identity and prove any symbolic
/// extent that the concrete payload cannot supply.
fn forwarded_identity(actual: &Type, expected: &Type, known: bool) -> bool {
    match (actual, expected) {
        (Type::Nullable(actual), Type::Nullable(expected)) => {
            forwarded_identity(actual, expected, known)
        }
        (actual, Type::Nullable(expected)) => forwarded_identity(actual, expected, known),
        (
            Type::List {
                element: a,
                size: actual,
            },
            Type::List {
                element: b,
                size: expected,
            },
        ) => {
            expected.as_ref().is_none_or(|expected| {
                expected.value.key().is_some()
                    && (known
                        || actual
                            .as_ref()
                            .is_none_or(|actual| actual.value.key().is_some()))
                    || actual
                        .as_ref()
                        .is_some_and(|actual| actual.value.same(&expected.value) == Some(true))
            }) && forwarded_identity(a, b, known)
        }
        (Type::Tuple(a), Type::Tuple(b)) => a
            .iter()
            .zip(b)
            .all(|(a, b)| forwarded_identity(a, b, known)),
        (Type::Named { .. }, Type::Named { .. }) => same_type(actual, expected) == Some(true),
        _ if names_parameter(actual) || names_parameter(expected) => {
            same_type(actual, expected) == Some(true)
        }
        _ => true,
    }
}

/// GEN-13: a value parameter's type can be known before its value.
fn queried_type(
    operand: &SourceUse,
    of: &Condition,
    scope: Option<&PackScope<'_>>,
) -> Option<Type> {
    scope
        .and_then(|scope| (scope.value_type)(operand))
        .unwrap_or_else(|| {
            let name = queried_option(operand)?;
            let value = (of.value_of)(&name)?;
            crate::constant::ordinary_type(of.program, &value)
        })
}

/// GEN-3: a disjunction of category memberships of one operand, written
/// the same in each, as that operand and the categories it names.
fn category_disjunction(node: &SourceUse) -> Option<(SourceUse, Categories)> {
    let node = &node.condition_term();
    match node.predicate() {
        Some(Predicate::Or) => {
            let (left, right) = node.predicate_pair()?;
            let (left, categories) = category_disjunction(&left)?;
            let (right, more) = category_disjunction(&right)?;
            super::written::same_operand(left.view(), right.view())
                .then(|| (left, categories.union(more)))
        }
        Some(Predicate::Membership) => {
            let (left, right) = node.predicate_pair()?;
            (right.category_operand()).then(|| (left, Categories::written(&right)))
        }
        _ => None,
    }
}

/// GEN-3, GEN-13: whether the type `left` writes or describes is in one
/// of the categories `category` holds.
fn category_membership(
    left: &SourceUse,
    category: Categories,
    of: &Condition,
    scope: Option<&PackScope<'_>>,
    keys: &[ConstraintKey<'_>],
) -> Option<bool> {
    // The option is the lone name; the read pass has checked that it
    // names one.
    fn option(operand: &SourceUse) -> Option<&str> {
        operand.named_type().then(|| operand.bare_name()).flatten()
    }
    // GEN-13: `type(e)` is a `Type`: the category is held by
    // the type it describes, and told only where that is
    // resolved. An unevaluated query is not told.
    if left.type_query_operand() {
        let ty = queried_type(left, of, scope).or_else(|| match (scope?.constant)(left, None)? {
            ConstantValue::Type(ty) => Some(*ty),
            _ => None,
        });
        return category_holds(of.program, &ty?, category);
    }
    if option(left).and_then(|name| (of.value_of)(name)).is_some()
        || (!left.named_type()
            && !left.source_type()
            && scope.is_some_and(|scope| (scope.constant)(left, None).is_some()))
    {
        return Some(false);
    }
    let ty = option(left)
        .and_then(|name| {
            keys.iter()
                .rev()
                .find(|key| key.name == name)
                .and_then(|key| match &key.argument {
                    Argument::Type(ty) => Some(ty.clone()),
                    _ => None,
                })
        })
        .or_else(|| option(left).and_then(|name| (of.type_of)(name)))
        .or_else(|| (scope?.annotation)(left, keys));
    if let Some(ty) = ty
        && let Some(held) = category_holds(of.program, &ty, category)
    {
        return Some(held);
    }
    (of.category)(left, category)
}

/// The verdict for a condition with any resolved type packs in scope.
fn holds_with_packs(
    node: &SourceUse,
    of: &Condition,
    scope: Option<&PackScope<'_>>,
    keys: &[ConstraintKey<'_>],
) -> Option<bool> {
    let node = &node.condition_term();
    match node.predicate() {
        Some(Predicate::Not) => {
            holds_with_packs(&node.operand(Operand::Sole)?, of, scope, keys).map(|held| !held)
        }
        None if node.quantifier().is_some() => each_holds(node, of, scope?, keys),
        None if matches!(node.term(), Term::Ref(_)) => {
            let name = node.name()?;
            match (of.value_of)(name.text.as_ref()) {
                Some(ConstantValue::Bool(value)) => Some(value),
                _ => {
                    of.unvalued.set(true);
                    None
                }
            }
        }
        // GEN-16: a named operator requirement.
        Some(Predicate::Call) => (of.callable)(node).or_else(|| {
            if keys.is_empty() {
                return None;
            }
            (scope?.callable)(node, keys)
        }),
        Some(Predicate::And | Predicate::Or) => {
            // GEN-3: `T in struct || T in abstract struct` asks whether T
            // is in either category, which a struct of either kind known
            // only as that answers where neither side alone is told.
            if let Some((left, categories)) = category_disjunction(node) {
                return category_membership(&left, categories, of, scope, keys);
            }
            // Recovery can leave either side missing. The first written
            // operand can still settle the connective on its own.
            let mut sides = [Operand::Left, Operand::Right]
                .into_iter()
                .filter_map(|slot| node.operand(slot));
            let left = holds_with_packs(&sides.next()?, of, scope, keys);
            let both = node.predicate() == Some(Predicate::And);
            if left == Some(!both) {
                return left;
            }
            let right = holds_with_packs(&sides.next()?, of, scope, keys);
            match (left, right) {
                (Some(left), Some(right)) if both => Some(left && right),
                (Some(left), Some(right)) => Some(left || right),
                // One side settles it whatever the other is.
                (Some(false), _) | (_, Some(false)) if both => Some(false),
                (Some(true), _) | (_, Some(true)) if !both => Some(true),
                _ => None,
            }
        }
        Some(Predicate::Membership | Predicate::Is | Predicate::Equal | Predicate::NotEqual) => {
            let (ref left, ref right) = node.predicate_pair()?;
            // The option is the lone name; the read pass has checked
            // that it names one.
            fn option(operand: &SourceUse) -> Option<&str> {
                operand.named_type().then(|| operand.bare_name()).flatten()
            }
            let within = node.predicate() == Some(Predicate::Membership);
            if within && right.category_operand() {
                return category_membership(left, Categories::written(right), of, scope, keys);
            }
            let key = |operand: &SourceUse| {
                let name = option(operand)?;
                keys.iter()
                    .rev()
                    .find(|key| key.name == name)
                    .and_then(ConstraintKey::value)
            };
            if within
                && let Some((view, pack)) = pack_view(right.clone())
                && view.bare_name() == Some("arg_keys")
            {
                let scope = scope?;
                let left_key = key(left)
                    .cloned()
                    .or_else(|| option(left).and_then(|name| (of.value_of)(name)))
                    .or_else(|| (scope.constant)(left, None))?;
                if !matches!(left_key, ConstantValue::Str(_) | ConstantValue::Int(_)) {
                    return None;
                }
                return Some((scope.pack)(&view, &pack)?.member(&left_key).is_some());
            }
            if matches!(
                node.predicate(),
                Some(Predicate::Equal | Predicate::NotEqual)
            ) {
                let equal = node.predicate() == Some(Predicate::Equal);
                if let Some((known, operand)) = key(left)
                    .map(|key| (key, right))
                    .or_else(|| key(right).map(|key| (key, left)))
                {
                    let other = key(operand)
                        .cloned()
                        .or_else(|| (scope?.constant)(operand, None))?;
                    return known.equals(&other).map(|same| same == equal);
                }
            }
            let written = |operand: &SourceUse| {
                (of.annotation)(operand)
                    .or_else(|| queried_type(operand, of, scope))
                    .or_else(|| (scope?.annotation)(operand, keys))
            };
            // A generic parameter of the candidate: the condition is of
            // the type it stands for. `T == i64`, `T in {i64, f64}`.
            // Each is told as a constant's equality is, in three answers
            // ([`same_type`]): `FBox<X>` is not known to be `FBox<2.0>`
            // while `X` is not given.
            // GEN-13: `type(N)` of a value parameter is the ordinary type
            // of the value the call gives it, and says nothing of what
            // that value is. A declaration-time trial can supply just
            // its type (GEN-7c).
            if let Some(ty) = option(left)
                .and_then(|name| (of.type_of)(name))
                .or_else(|| queried_type(left, of, scope))
                .or_else(|| (scope?.annotation)(left, keys))
            {
                return if matches!(
                    node.predicate(),
                    Some(Predicate::Equal | Predicate::NotEqual)
                ) {
                    typed_alike(&written(right)?, &ty, of)
                        .map(|same| same == (node.predicate() == Some(Predicate::Equal)))
                } else if within && right.constraint_set() {
                    let mut found = Some(false);
                    let mut remaining = false;
                    for member in right.parts() {
                        let Some(member_ty) = written(&member) else {
                            // GEN-3: an alternative that names
                            // `strip_null(T)` where T is not resolved
                            // supplies no type, at any depth; the set
                            // is the alternatives that remain.
                            if member.operations().any(|part| {
                                matches!(
                                    part.term(),
                                    Term::Apply {
                                        head: Head::Primitive(Primitive::Type(
                                            TypeConstructor::StripNull
                                        )),
                                        ..
                                    }
                                )
                            }) {
                                continue;
                            }
                            return None;
                        };
                        remaining = true;
                        match typed_alike(&member_ty, &ty, of) {
                            Some(true) => return Some(true),
                            Some(false) => {}
                            None => found = None,
                        }
                    }
                    if !remaining {
                        return None;
                    }
                    found
                } else {
                    None
                };
            }
            if (matches!(
                node.predicate(),
                Some(Predicate::Equal | Predicate::NotEqual)
            )) && let Some(ty) = option(right)
                .and_then(|name| (of.type_of)(name))
                .or_else(|| queried_type(right, of, scope))
                .or_else(|| (scope?.annotation)(right, keys))
            {
                return typed_alike(&written(left)?, &ty, of)
                    .map(|same| same == (node.predicate() == Some(Predicate::Equal)));
            }
            // What an operand that is a constant comes to as a value of
            // the option `name`'s type: the value another option has at
            // the call where it names one (GEN-3: "equalities, the
            // membership of a constant in a set of constants", of two
            // options too: `N == M`, `N in {M, 5}`), and otherwise the
            // constant it is.
            let operand = |operand: &SourceUse, name: &str| -> Option<ConstantValue> {
                option(operand)
                    .and_then(|other| (of.value_of)(other))
                    .or_else(|| (of.constant)(operand, name))
            };
            if matches!(
                node.predicate(),
                Some(Predicate::Equal | Predicate::NotEqual)
            ) {
                // The option is the operand that has a value at the call:
                // the left where both do.
                let left_value = option(left).filter(|name| (of.value_of)(name).is_some());
                let right_value = option(right).filter(|name| (of.value_of)(name).is_some());
                let (name, constant) = match (left_value, right_value) {
                    (Some(name), _) => (name, right),
                    (None, Some(name)) => (name, left),
                    (None, None) => return None,
                };
                // The language's `==` (`ConstantValue::equals`). GEN-3:
                // "An equality of two constants there is the `==` a
                // program evaluates, and not their sameness (UNIT-13):
                // with `const k: f64`, `requires k == 0.0` holds where `k`
                // is `-0.0`." Where the value is not known, whether it
                // holds is not either.
                compared(&(of.value_of)(name)?, &operand(constant, name)?, of)
                    .map(|same| same == (node.predicate() == Some(Predicate::Equal)))
            } else if within {
                let name = option(left)?;
                if !right.constraint_set() {
                    return None;
                }
                let value = (of.value_of)(name)?;
                // GEN-3: "the membership of a constant in a set of
                // constants": it holds where it is one of them, and does
                // not where it is known to be none.
                let mut found = Some(false);
                for member in right.parts() {
                    match operand(&member, name).and_then(|member| compared(&value, &member, of)) {
                        Some(true) => return Some(true),
                        Some(false) => {}
                        None => found = None,
                    }
                }
                found
            } else {
                None
            }
        }
        _ => None,
    }
}

/// GEN-13: the name `N` of a requirement operand `type(N)`, the query of
/// one name, which constrains the ordinary type of a value parameter.
pub(super) fn queried_option(operand: &SourceUse) -> Option<String> {
    Some(operand.queried_name()?.name()?.text.to_string())
}

/// GEN-7c: identify the binding a type query supplies evidence for.
fn queried_parameter(program: &Program, query: &SourceUse) -> Option<Location> {
    let subject = query.queried_name()?;
    let Binding::Local {
        at,
        kind: LocalKind::GenericParameter,
    } = program.binding_of(subject.owner, subject.used)?
    else {
        return None;
    };
    Some(*at)
}

/// GEN-10: test every selected type, with the quantifier's name bound
/// to that member. One false test settles the verdict even where
/// another is untold. An empty pack has no false or untold test.
fn each_holds(
    node: &SourceUse,
    of: &Condition,
    scope: &PackScope<'_>,
    keys: &[ConstraintKey<'_>],
) -> Option<bool> {
    let existential = node.quantifier() == Some(CollectionMode::Any);
    let bound = node.quantifier_name()?;
    let iterable = node.iteration_domain()?;
    let body = node.iteration_body()?;
    if let Some((_, subject)) = field_view(iterable.clone()) {
        // GEN-10: the type the view is of: a name an enclosing
        // quantifier binds, or a generic parameter of the declaration.
        // `alias::Row` is only a declaration of the module aliased.
        let name = subject.bare_name();
        let ty = name
            .and_then(|name| {
                keys.iter()
                    .rev()
                    .find(|key| key.name == name)
                    .and_then(|key| match &key.argument {
                        Argument::Type(ty) => Some(ty.clone()),
                        Argument::Constant(_) | Argument::NoResult => None,
                    })
            })
            .or_else(|| name.and_then(|name| (of.type_of)(name)))
            .or_else(|| (scope.named)(&subject))?;
        // "Over a type that is no struct neither quantifier holds."
        let Some(types) = field_types(of.program, &ty)? else {
            return Some(false);
        };
        let mut held = Some(!existential);
        for ty in &types {
            match type_pass(&body, of, scope, keys, bound, ty) {
                Some(value) if value == existential => return Some(value),
                Some(_) => {}
                None => held = None,
            }
        }
        return held;
    }
    let (view, pack) = pack_view(iterable)?;
    let pack = (scope.pack)(&view, &pack)?;
    let mut held = Some(!existential);
    if view.bare_name() == Some("arg_keys") {
        let at = Location::new(scope.file, bound.span);
        let mut nested = keys.to_vec();
        for key in &pack.keys {
            let value = match key {
                hir::PackKey::Name(name) => ConstantValue::Str(name.clone()),
                hir::PackKey::Position(position) => {
                    ConstantValue::Int(i64::try_from(*position).ok()?)
                }
            };
            nested.push(ConstraintKey {
                name: bound.text.as_ref(),
                at,
                argument: Argument::Constant(Constant {
                    text: bound.text.as_ref().to_string(),
                    value,
                }),
            });
            // GEN-17: written operands such as Field<key> take this
            // pass's key before falling back to an enclosing type binding.
            let written = |operand: &SourceUse| {
                (scope.annotation)(operand, &nested).or_else(|| (of.annotation)(operand))
            };
            let here = Condition {
                annotation: &written,
                ..*of
            };
            let checked = holds_with_packs(&body, &here, Some(scope), &nested);
            nested.pop();
            match checked {
                Some(value) if value == existential => return Some(value),
                Some(_) => {}
                None => held = None,
            }
        }
        return held;
    }
    for ty in &pack.types {
        // GEN-10: a zero-length forwarded pack contributes no element
        // to an each/any view, even while its tuple marker is symbolic.
        let source = match ty {
            Type::Parameter { at, .. }
                if pack.tuple_sources.contains(at) || pack.forwarded_from == Some(*at) =>
            {
                Some(*at)
            }
            _ => None,
        };
        let bounds = source.and_then(|at| type_pack_bounds(of.program, at));
        if bounds.is_some_and(|(_, maximum)| maximum == Some(0)) {
            continue;
        }
        match type_pass(&body, of, scope, keys, bound, ty) {
            Some(value) if value == existential => {
                // A decisive any-true or each-false answer needs an
                // actual element. A symbolic pack may still be empty.
                if source.is_some() && bounds.is_none_or(|(minimum, _)| minimum == 0) {
                    held = None;
                } else {
                    return Some(value);
                }
            }
            Some(_) => {}
            None => held = None,
        }
    }
    held
}

/// GEN-10: the body of a quantifier with its name bound to `ty`.
fn type_pass(
    body: &SourceUse,
    of: &Condition,
    scope: &PackScope<'_>,
    keys: &[ConstraintKey<'_>],
    bound: &TokenSite,
    ty: &Type,
) -> Option<bool> {
    let bound_at = Location::new(scope.file, bound.span);
    let mut nested = keys.to_vec();
    nested.push(ConstraintKey {
        name: bound.text.as_ref(),
        at: bound_at,
        argument: Argument::Type(ty.clone()),
    });
    let type_of = |name: &str| {
        if name == bound.text.as_ref() {
            (whole(ty) && !names_parameter(ty)).then(|| ty.clone())
        } else {
            (of.type_of)(name)
        }
    };
    let written = |operand: &SourceUse| {
        if operand.named_type()
            && matches!(
                of.program.binding_of(operand.owner, operand.used),
                Some(Binding::Local { at, .. }) if *at == bound_at
            )
        {
            type_of(bound.text.as_ref())
        } else {
            (scope.annotation)(operand, &nested).or_else(|| (of.annotation)(operand))
        }
    };
    let here = Condition {
        type_of: &type_of,
        annotation: &written,
        ..*of
    };
    holds_with_packs(body, &here, Some(scope), &nested)
}

/// GEN-10: explicit bounds guarantee lengths; fixed tuple items do not.
/// A `tuple<Us>` parameter admits the empty pack (EXPR-8), so it proves
/// no lower bound of its own.
pub(super) fn type_pack_bounds(program: &Program, at: Location) -> Option<(u64, Option<u64>)> {
    for detail in program.modules.iter().flat_map(|module| &module.details) {
        let (generics, parameters) = match detail {
            Detail::Callable(signature) => (&signature.generics, &signature.parameters[..]),
            Detail::Struct(structure) => (&structure.generics, &[][..]),
            _ => continue,
        };
        let Some(generic) = generics.iter().find(|generic| generic.at == at) else {
            continue;
        };
        let GenericKind::Pack {
            mut minimum,
            mut maximum,
        } = generic.kind
        else {
            return None;
        };
        for parameter in parameters {
            if parameter.pack.is_some()
                && matches!(parameter.ty, Type::Parameter { at: declared, .. } if declared == at)
            {
                minimum = minimum.max(parameter.pack_bounds.0);
                maximum = maximum.into_iter().chain(parameter.pack_bounds.1).min();
            }
        }
        return Some((minimum, maximum));
    }
    None
}

/// The view name and pack name in a `types(Ts)` or `arg_keys(Ps)` form.
pub(super) fn pack_view(source: SourceUse) -> Option<(SourceUse, SourceUse)> {
    let (view, pack) = view_operands(source)?;
    (matches!(view.bare_name(), Some("types" | "arg_keys")) && !pack.qualified())
        .then_some((view, pack))
}

/// GEN-10: a single named operand of a pack or field view.
fn view_operands(source: SourceUse) -> Option<(SourceUse, SourceUse)> {
    let source = source.ungrouped();
    let view = source.callee()?;
    // A recovery gap in either list can have a positional role. Count
    // only inputs in the argument list's written preorder range.
    let list = source.store.origin(source.list_site()?);
    let range = list.source_order..list.source_order.saturating_add(list.written_node_count);
    let arity = source
        .view()
        .inputs()
        .iter()
        .filter(|input| range.contains(&source.body().origin(input.at).source_order))
        .take(2)
        .count();
    if !view.is_name() || view.qualified() || arity != 1 {
        return None;
    }
    let subject = source.view().arguments().next()?.1.ungrouped().retain();
    subject.is_name().then_some((view, subject))
}

#[cfg(test)]
mod tests {
    use super::strip_null;
    use crate::types::{FunctionParameter, FunctionType, Scalar, Type};

    /// A value function of one `i64` input, with the result `result`.
    fn function(result: Option<Type>) -> Type {
        Type::Function(Box::new(FunctionType {
            value: true,
            parameters: vec![FunctionParameter::Fixed {
                name: None,
                ty: Type::Scalar(Scalar::I64),
            }],
            named_pack: None,
            result,
            result_admits_none: false,
            reference: false,
        }))
    }

    /// GEN-3: where a T of `strip_null(T)` is not resolved, the whole
    /// type it stands in supplies none, a function type included: the
    /// result is not merely dropped, which would make a function with
    /// no result of the form.
    #[test]
    fn an_unresolved_strip_null_in_a_function_result_supplies_no_type() {
        let unresolved = function(Some(Type::StripNull(Box::new(Type::Unknown))));
        assert_eq!(strip_null(unresolved), None);
        let stripped = function(Some(Type::StripNull(Box::new(Type::Nullable(Box::new(
            Type::Scalar(Scalar::I64),
        ))))));
        assert_eq!(
            strip_null(stripped),
            Some(function(Some(Type::Scalar(Scalar::I64))))
        );
    }
}
