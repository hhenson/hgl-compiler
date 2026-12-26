//! What a declaration's `requires` says its generic value parameters are
//! the same constant as (GEN-3, GEN-7), for the body's reading. Part of the
//! `requires` checks ([`super`]).

use hgl_diagnostics::Location;

use super::conjoined_relations;
use crate::body::terms::Predicate;
use crate::program::{Binding, Declaration};
use crate::types::{
    Argument, Constant, ConstantValue, GenericKind, GenericParameter, Scalar, Type,
};
use crate::values::{SourceUse, Typer};

impl Typer<'_> {
    /// The generic value parameter of the declaration being read that
    /// `operand`, a lone name, is.
    pub(super) fn own_value_parameter(&self, operand: &SourceUse) -> Option<&GenericParameter> {
        let Binding::Local { at, .. } = operand
            .named_type()
            .then(|| self.binding(operand))
            .flatten()?
        else {
            return None;
        };
        self.env
            .signature
            .generics
            .iter()
            .find(|generic| generic.at == *at && matches!(generic.kind, GenericKind::Value(_)))
    }

    /// GEN-3: what each positive equality of the `requires` of `declaration`,
    /// whose parameters are `generics`, lets settle: a lone value parameter
    /// or one inferred inside a type pattern, with all the inputs it needs.
    pub(in crate::values) fn equated_parameters(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
    ) -> Vec<(usize, Vec<usize>)> {
        let mut conjuncts = Vec::new();
        if let Some(condition) = declaration.written_condition(self.env.program) {
            super::super::quantifiers::positive(&condition, &mut conjuncts);
        }
        let parameter = |operand: &SourceUse| match self.binding(operand)? {
            Binding::Local { at, .. } => generics.iter().position(|generic| generic.at == *at),
            Binding::Declarations { .. } => None,
        };
        let mut equated = Vec::new();
        for relation in conjuncts {
            if relation.predicate() != Some(Predicate::Equal) {
                continue;
            }
            let Some((left, right)) = relation.predicate_pair() else {
                continue;
            };
            for (follows, other) in [(&left, &right), (&right, &left)] {
                if let Some(index) = follows.named_type().then(|| parameter(follows)).flatten() {
                    let mut sources = Vec::new();
                    other.visit(|part| {
                        sources.extend(parameter(part));
                        true
                    });
                    equated.push((index, sources));
                    continue;
                }
                // GEN-3c: S == Box<flag> can give flag once S is known.
                // Match the pattern with itself to identify just the slots
                // unification can infer, excluding computed expressions.
                let written = |term: &SourceUse| self.env.program.written_of(term.owner, term.used);
                let (Some(pattern), Some(actual)) = (written(follows), written(other)) else {
                    continue;
                };
                let mut inferred = vec![None; generics.len()];
                super::super::unification::infer(&pattern.ty, &pattern.ty, generics, &mut inferred);
                let mentions = super::super::inference::mentions;
                for (index, value) in inferred.into_iter().enumerate() {
                    if value.is_none() {
                        continue;
                    }
                    // The opposite side must be known, and the pattern may
                    // have just one missing slot (quantifiers::equality).
                    let inputs = (0..generics.len()).filter(|&i| {
                        let at = [generics[i].at];
                        mentions(&actual.ty, &at) || i != index && mentions(&pattern.ty, &at)
                    });
                    equated.push((index, inputs.collect()));
                }
            }
        }
        equated
    }

    /// Gives the parameters of the declaration being read what its
    /// `requires` says of them, before its body is.
    pub(in crate::values) fn bind_required(&mut self) {
        let bound = self.bindings();
        let equated = self.equated(&bound);
        self.bind_generics(bound, equated);
        // Judged with what is bound in place.
        let structs = self.structs_stated();
        self.flow.state_structs(structs);
    }

    /// What the `requires` says each generic value parameter is the same
    /// constant as: what it binds one to ([`Typer::bindings`]), the one
    /// choice a membership leaves, and for two it equates, the one for the
    /// other. No chain of them comes back to
    /// where it starts.
    fn equated(&self, bound: &[(Location, Argument)]) -> Vec<(Location, Argument)> {
        // GEN-3, condition 4: an equality is the `==` a program evaluates.
        // It holds of the two zeros of an `f64`, which are two constants.
        fn zero(value: &ConstantValue) -> bool {
            match value {
                ConstantValue::Float(value) => *value == 0.0,
                ConstantValue::List(values) | ConstantValue::Tuple(values) => {
                    values.iter().any(zero)
                }
                _ => false,
            }
        }
        let one = |argument: &Argument| matches!(argument, Argument::Constant(constant) if !zero(&constant.value));
        let mut stated: Vec<(Location, Argument)> = bound
            .iter()
            .filter(|(_, argument)| one(argument))
            .cloned()
            .collect();
        let Some(condition) = self.env.declaration.written_condition(self.env.program) else {
            return stated;
        };
        // A membership binds nothing (GEN-3), and one that leaves a single
        // choice still says what the parameter is: `n in {3}`.
        for (at, choices) in self.finite_domains().memberships() {
            if let [choice] = choices.as_slice()
                && one(choice)
                && stated.iter().all(|(own, _)| *own != at)
            {
                stated.push((at, choice.clone()));
            }
        }
        let mut relations = Vec::new();
        conjoined_relations(&condition, &mut relations);
        for relation in relations {
            if relation.predicate() != Some(Predicate::Equal) {
                continue;
            }
            let Some((ref left, ref right)) = relation.predicate_pair() else {
                continue;
            };
            let (Some(left), Some(right)) = (
                self.own_value_parameter(left),
                self.own_value_parameter(right),
            ) else {
                continue;
            };
            // `==` of these types holds of one constant alone.
            if left.kind != right.kind
                || !matches!(
                    left.kind,
                    GenericKind::Value(Type::Scalar(
                        Scalar::I64 | Scalar::Bool | Scalar::Str | Scalar::Duration
                    ))
                )
            {
                continue;
            }
            // What each comes to by the equalities before this one.
            let end = |generic: &GenericParameter| {
                let mut end = Constant {
                    text: generic.name.clone(),
                    value: ConstantValue::Parameter {
                        name: generic.name.clone(),
                        at: generic.at,
                    },
                };
                while let ConstantValue::Parameter { at, .. } = &end.value
                    && let Some((_, Argument::Constant(next))) =
                        stated.iter().find(|(own, _)| own == at)
                {
                    end = next.clone();
                }
                end
            };
            let (left, right) = (end(left), end(right));
            match (&left.value, &right.value) {
                (ConstantValue::Parameter { at, .. }, _) if left != right => {
                    stated.push((*at, Argument::Constant(right)));
                }
                (_, ConstantValue::Parameter { at, .. }) if left != right => {
                    stated.push((*at, Argument::Constant(left)));
                }
                _ => {}
            }
        }
        stated
    }
}
