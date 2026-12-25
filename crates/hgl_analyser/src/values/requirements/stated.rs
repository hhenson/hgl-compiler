//! What a generic body's own `requires` says of a call the body makes
//! (GEN-7c), beyond the finite domains ([`super::finite`]): a condition the
//! callee states as the body does holds for everything the body admits,
//! and a trial the body's own condition excludes is not one it admits.

use super::required;
use super::{
    FiniteDomains, conjoined_terms, declared_requirement, field_view, forwarded_parameter, identity,
};
use crate::body::Site;
use crate::body::terms::{Operand, Predicate};
use crate::constant::Scope;
use crate::declared::{same_type, substitute_within};
use crate::program::{Binding, LocalKind};
use crate::types::{Argument, ConstantValue, GenericKind, GenericParameter, Type};
use crate::values::fit::whole;
use crate::values::inference::unsaid;
use crate::values::{SourceUse, Typer};
use hgl_diagnostics::Location;

/// The callee's side of a comparison: its generic parameters and what the
/// call gives each, with each quantifier's name as the body's own.
#[derive(Clone)]
struct Given<'g> {
    parameters: &'g [GenericParameter],
    generics: &'g [Argument],
    names: Vec<(Location, Argument)>,
}

impl Given<'_> {
    fn map(&self) -> Vec<(Location, &Argument)> {
        let names = self.names.iter().map(|(at, name)| (*at, name));
        let own = self.parameters.iter().map(|generic| generic.at);
        own.zip(self.generics).chain(names).collect()
    }
}

impl Typer<'_> {
    /// The combinations of `memberships` to judge a call for. More than the
    /// limit are left whole for the caller to report.
    pub(super) fn admitted_trials(
        &self,
        domains: &FiniteDomains,
        memberships: &[(Location, Vec<Argument>)],
    ) -> Vec<Vec<(Location, Argument)>> {
        let mut trials = domains.ordinary_trials(memberships);
        if trials.len() <= crate::INSTANCES {
            trials.retain(|trial| self.admits_trial(trial));
        }
        trials
    }

    /// Whether the body's own `requires` leaves `trial` open. GEN-7c: a
    /// call is judged for what the body admits, so not for the `i64` of
    /// `T in {i64, f64} && T != i64`. A named operator requirement is not
    /// told here: a module read later may add the candidate it asks for.
    pub(super) fn admits_trial(&self, trial: &[(Location, Argument)]) -> bool {
        let program = self.env.program;
        let generics = &self.env.signature.generics;
        let own = program.modules.iter().enumerate().find_map(|(at, module)| {
            let declaration = module
                .declarations
                .iter()
                .position(|declared| declared.at == self.env.declaration.at)?;
            std::ptr::eq(module, self.env.module).then_some((at, declaration))
        });
        let Some(own) = own else {
            return true;
        };
        let arguments: Vec<_> = generics
            .iter()
            .map(|generic| {
                trial
                    .iter()
                    .chain(self.flow.bound())
                    .find(|(at, _)| *at == generic.at)
                    .map(|(_, given)| given.clone())
                    .unwrap_or_else(|| match generic.kind {
                        GenericKind::Value(_) => Argument::Constant(unsaid()),
                        _ => Argument::Type(Type::Unknown),
                    })
            })
            .collect();
        let map: Vec<_> = generics
            .iter()
            .map(|generic| generic.at)
            .zip(&arguments)
            .collect();
        let parameter = |at| {
            let generic = generics.iter().find(|generic| generic.at == at)?;
            match &generic.kind {
                GenericKind::Value(ty) => Some(substitute_within(ty, &map)),
                _ => None,
            }
        };
        let scope = Scope {
            program,
            file: self.env.file,
            parameter: &parameter,
            arguments: &map,
            type_packs: &[],
            constants: &self.constants,
        };
        declared_requirement(&scope, own, &arguments) != Some(false)
    }

    /// The parts of `condition`, the `requires` of `callee`, that the body's
    /// own `requires` states as a conjunct, with `generics` in place.
    /// GEN-7c: each holds for everything the body admits.
    pub(super) fn stated_parts(
        &self,
        callee: (usize, usize),
        generics: &[Argument],
        condition: &SourceUse,
    ) -> Vec<Site> {
        let program = self.env.program;
        let mut stated = Vec::new();
        let (Some((parameters, _)), Some(own)) = (
            required(program, callee),
            self.env.declaration.written_condition(program),
        ) else {
            return stated;
        };
        if parameters.len() != generics.len() {
            return stated;
        }
        let mut conjuncts = Vec::new();
        conjoined_terms(
            &own,
            &|node| node.predicate() != Some(Predicate::And),
            &mut conjuncts,
        );
        let given = Given {
            parameters,
            generics,
            names: Vec::new(),
        };
        let mut left = vec![condition.condition_term()];
        while let Some(part) = left.pop() {
            // GEN-13: what the body states of the type of one value is
            // tried type by type ([`Typer::prove_stated_types`]).
            let of_a_value = part
                .predicate_pair()
                .is_some_and(|(a, b)| a.type_query_operand() != b.type_query_operand());
            if !of_a_value
                && conjuncts
                    .iter()
                    .any(|own| self.same_condition(&part, own, &given))
            {
                stated.push(part.site());
            } else if matches!(
                part.predicate(),
                Some(Predicate::Not | Predicate::And | Predicate::Or)
            ) {
                left.extend(part.parts().map(|side| side.condition_term()));
            }
        }
        stated
    }

    /// Whether `callee`, a condition of the callee, is `own`, one of the
    /// body's, by what the names, types and constants in them stand for.
    /// A named operator requirement is answered by the body's own (GEN-16).
    fn same_condition(&self, callee: &SourceUse, own: &SourceUse, given: &Given<'_>) -> bool {
        let (callee, own) = (&callee.condition_term(), &own.condition_term());
        if callee.quantifier().is_some() || own.quantifier().is_some() {
            return callee.quantifier() == own.quantifier()
                && self.same_field_test(callee, own, given).unwrap_or(false);
        }
        if callee.predicate() != own.predicate() {
            return false;
        }
        let sides = |slot| {
            callee
                .operand(slot)
                .zip(own.operand(slot))
                .is_some_and(|(callee, own)| self.same_condition(&callee, &own, given))
        };
        match callee.predicate() {
            Some(Predicate::Not) => sides(Operand::Sole),
            Some(Predicate::And | Predicate::Or) => sides(Operand::Left) && sides(Operand::Right),
            Some(Predicate::Call) => false,
            Some(relation) => {
                let (Some((left, right)), Some((own_left, own_right))) =
                    (callee.predicate_pair(), own.predicate_pair())
                else {
                    return false;
                };
                let same = |callee: &SourceUse, own: &SourceUse| self.same_term(callee, own, given);
                same(&left, &own_left) && same(&right, &own_right)
                    || matches!(relation, Predicate::Equal | Predicate::NotEqual)
                        && same(&left, &own_right)
                        && same(&right, &own_left)
            }
            None => self.same_value(callee, own, given).unwrap_or(false),
        }
    }

    /// GEN-10: two quantifiers over the fields of one type whose bodies are
    /// one condition of the field's type.
    fn same_field_test(
        &self,
        callee: &SourceUse,
        own: &SourceUse,
        given: &Given<'_>,
    ) -> Option<bool> {
        let (_, subject) = field_view(callee.iteration_domain()?)?;
        let (_, own_subject) = field_view(own.iteration_domain()?)?;
        let (subject, own_subject) = (self.type_name(&subject)?, self.type_name(&own_subject)?);
        let subject = substitute_within(&subject, &given.map());
        if same_type(&subject, &own_subject) != Some(true) {
            return Some(false);
        }
        let bound = |node: &SourceUse| {
            let name = node.quantifier_name()?;
            Some((
                Location::new(node.view().at().file, name.span),
                name.text.to_string(),
            ))
        };
        let ((at, _), (own_at, name)) = (bound(callee)?, bound(own)?);
        let mut given = given.clone();
        given
            .names
            .push((at, Argument::Type(Type::Parameter { name, at: own_at })));
        Some(self.same_condition(&callee.iteration_body()?, &own.iteration_body()?, &given))
    }

    /// The type a bare name of a generic parameter, or of a quantifier's
    /// field type, stands for.
    fn type_name(&self, node: &SourceUse) -> Option<Type> {
        let Binding::Local { at, .. } = self.binding(node)? else {
            return None;
        };
        Some(Type::Parameter {
            name: node.bare_name()?.to_string(),
            at: *at,
        })
    }

    /// Whether two operands of a relation are one: sets member by member as
    /// written, categories, types and constants.
    fn same_term(&self, callee: &SourceUse, own: &SourceUse, given: &Given<'_>) -> bool {
        if callee.constraint_set() && own.constraint_set() {
            let (members, own): (Vec<_>, Vec<_>) =
                (callee.parts().collect(), own.parts().collect());
            return members.len() == own.len()
                && members
                    .iter()
                    .zip(&own)
                    .all(|(member, own)| self.same_term(member, own, given));
        }
        if callee.category_operand() && own.category_operand() {
            return super::Categories::written(callee) == super::Categories::written(own);
        }
        // GEN-13: `type(N)` of one value is one type.
        if let (Some(callee), Some(own)) = (callee.queried_name(), own.queried_name()) {
            return self.same_value(&callee, &own, given).unwrap_or(false);
        }
        self.same_written_type(callee, own, given)
            .or_else(|| self.same_value(callee, own, given))
            .unwrap_or(false)
    }

    /// `None` where either is no type the call supplies whole.
    fn same_written_type(
        &self,
        callee: &SourceUse,
        own: &SourceUse,
        given: &Given<'_>,
    ) -> Option<bool> {
        let program = self.env.program;
        let written = &program.written_of(callee.owner, callee.used)?.ty;
        let own = &program.written_of(own.owner, own.used)?.ty;
        if !identity::supplied(written, given.parameters, (given.generics, &[])) {
            return None;
        }
        let ty = substitute_within(written, &given.map());
        Some(whole(&ty) && whole(own) && same_type(&ty, own) == Some(true))
    }

    /// Whether two operands are one constant. A value the body passes on is
    /// the body's where both declare one type for it, so that no conversion
    /// comes between them (EXPR-5).
    fn same_value(&self, callee: &SourceUse, own: &SourceUse, given: &Given<'_>) -> Option<bool> {
        if let Some(at) = self.value_name(callee) {
            let slot = given.parameters.iter().position(|slot| slot.at == at)?;
            let passed = forwarded_parameter(&given.generics[slot])?;
            let mut generics = self.env.signature.generics.iter();
            let source = generics.find(|generic| generic.at == passed)?;
            let (GenericKind::Value(ty), GenericKind::Value(own_ty)) =
                (&given.parameters[slot].kind, &source.kind)
            else {
                return None;
            };
            let ty = substitute_within(ty, &given.map());
            let one = ty == Type::Unknown && *own_ty == Type::Unknown
                || whole(&ty) && whole(own_ty) && same_type(&ty, own_ty) == Some(true);
            return Some(one && self.value_name(own) == Some(passed));
        }
        // TYPE-7: `.a` is read against the option it stands beside.
        if callee.view().implied() && own.view().implied() {
            return Some(crate::values::written::same_operand(
                callee.view(),
                own.view(),
            ));
        }
        let read = |node| self.source_constant(node, None).ok();
        let (value, own) = (read(callee)?, read(own)?);
        let parameters: Vec<_> = given.parameters.iter().map(|slot| slot.at).collect();
        let settled = !matches!(value, ConstantValue::Type(_)) && !value.names_one_of(&parameters);
        Some(settled && value.same(&own) == Some(true))
    }

    /// The generic value parameter `node` names.
    fn value_name(&self, node: &SourceUse) -> Option<Location> {
        match self.binding(node)? {
            Binding::Local {
                at,
                kind: LocalKind::GenericParameter,
            } => Some(*at),
            _ => None,
        }
    }
}
