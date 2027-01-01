//! GEN-39 (GEN-39a, GEN-39b), GEN-40: the signature checks specific to a dispatch
//! and to a mesh, whose key takes the selector's place. The surrounding GEN-6 pass
//! checks the shared candidate contract before bodies are read.

use super::in_scope;
use crate::body::Slot;
use crate::body::terms::{Literal, Operand, Predicate, Term};
use crate::constant::{self, Constants, Scope};
use crate::declared::{
    mentions, names_parameter, parents_above, result_types_differ, same_type, substitute_within,
};
use crate::program::{Binding, Declaration, DeclarationKind, OperatorRef, Program, Role};
use crate::substitution::infer_type_occurrences;
use crate::types::{
    Argument, Constant, ConstantValue, Detail, GenericKind, GenericParameter, NamedKind, Parameter,
    Scalar, Signature, Type,
};
use crate::values::candidates::ParameterTypes;
use crate::values::dependent_packs::covers_widths;
use crate::values::fit::{known_same, whole};
use crate::values::inference::{pack_bounds, unsaid};
use crate::values::operands::{DeclarationOperands, SourceOperands};
use crate::values::requirements::{
    abstract_struct, asks_as_graph, conjoined_terms, declared_condition, matching_condition,
    matching_requirement,
};
use crate::values::unification::{infer, infer_candidate_result};
use crate::values::written::same_operand;
use crate::values::{SourceUse, law_calls};
use crate::{codes, error, laws, warning};
use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location};
use std::collections::BTreeMap;

/// FN-18: configuration slots precede the parameters in parentheses.
fn selector(signature: &Signature) -> Option<&Parameter> {
    signature.parameters.iter().find(|p| !p.configuration)
}

/// What a candidate of this pass implements, in the words of its reports.
#[derive(Clone, Copy)]
pub(super) struct Choice {
    mesh: bool,
    /// `dispatch` or `mesh`.
    noun: &'static str,
    /// The parameter that chooses: a dispatch's selector or a mesh's key.
    by: &'static str,
    /// The rule of the candidates: GEN-40 takes GEN-39b over for a mesh.
    rule: &'static str,
}

impl Choice {
    /// `None` for an operator, whose candidates only GEN-6 judges.
    pub(super) fn of(kind: DeclarationKind) -> Option<Self> {
        match kind {
            DeclarationKind::Dispatch => Some(Self {
                mesh: false,
                noun: "dispatch",
                by: "selector",
                rule: "GEN-39b",
            }),
            DeclarationKind::Mesh => Some(Self {
                mesh: true,
                noun: "mesh",
                by: "key",
                rule: "GEN-40",
            }),
            _ => None,
        }
    }

    /// MESH-1: a mesh with another number of keys, or a key with a mode, a
    /// pack or a function, rejects by itself. Its candidates have nothing
    /// to be compared with. GEN-39a has judged a dispatch before.
    pub(super) fn is_formed(self, public: &Signature) -> bool {
        let mut keys = public.parameters.iter().filter(|p| !p.configuration);
        !self.mesh
            || matches!((keys.next(), keys.next()), (Some(key), None)
                if !key.constant
                    && !key.var
                    && !key.reference
                    && key.pack.is_none()
                    && !matches!(key.ty, Type::Function(_)))
    }

    /// The abstract struct whose descendants choose. A mesh has none where
    /// its key is of another type: that type chooses nothing (GEN-40).
    fn root(self, program: &Program, public: &Signature) -> Option<Type> {
        match selector(public).map(|p| &p.ty) {
            Some(Type::Atomic(root))
                if !self.mesh || abstract_struct(program, root) == Some(true) =>
            {
                Some((**root).clone())
            }
            _ => None,
        }
    }

    pub(super) fn parameter_error(self, at: Location, message: &str) -> Diagnostic {
        error(
            Category::Operator,
            codes::IMPL_PARAMETER,
            at,
            message.to_string(),
            self.rule,
        )
    }
}

/// GEN-39a, GEN-42: diagnose the declaration even without a call or candidate.
pub(super) fn selectors(program: &Program, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        for (declared, detail) in module.declarations.iter().zip(&module.details) {
            let (DeclarationKind::Dispatch, Detail::Callable(signature)) = (declared.kind, detail)
            else {
                continue;
            };
            let first = selector(signature);
            if let Some(p) = first
                && !p.constant
                && !p.var
                && !p.reference
                && p.pack.is_none()
                && let Type::Atomic(inner) = &p.ty
                && abstract_struct(program, inner) == Some(true)
            {
                continue;
            }
            let message = match first {
                Some(p) if abstract_struct(program, &p.ty) == Some(true) =>
                    format!("use `atomic<{}>` for the selector so the whole value carries its struct", p.ty),
                _ => "a dispatch needs a first parameter of type `atomic<S>` for an abstract struct S, without a modifier or pack".into(),
            };
            diagnostics.emit(error(
                Category::Operator,
                codes::DISPATCH_SELECTOR,
                first.map_or(declared.at, |p| p.at),
                message,
                "GEN-39a",
            ));
        }
    }
}

/// GEN-40: the meshes whose key names parts without `type`, each with its
/// candidates for a struct below the key's. One member serves every struct
/// that shares the parts, and the first to ask chooses for all.
#[derive(Default)]
pub(super) struct KeyStructs(BTreeMap<(usize, usize), Vec<Location>>);

impl KeyStructs {
    /// Takes a `candidate` whose struct is known to be below the key's.
    pub(super) fn record(&mut self, program: &Program, mesh: OperatorRef, candidate: Location) {
        let id = (mesh.module, mesh.declaration);
        if let Some(Type::Atomic(value)) = mesh_key(program, id).map(|key| &key.ty)
            && let Type::Keyed(_, parts) = value.as_ref()
            && !parts.iter().any(|part| part == "type")
        {
            self.0.entry(id).or_default().push(candidate);
        }
    }

    pub(super) fn warn(self, program: &Program, diagnostics: &mut Diagnostics) {
        for (id, candidates) in self.0 {
            let mesh = &program.modules[id.0].declarations[id.1];
            let Some(key) = mesh_key(program, id) else {
                continue;
            };
            let mut report = warning(
                Category::Operator,
                codes::MESH_KEY_STRUCT,
                key.at,
                format!(
                    "the key of `{}` has no `type`, so structs with equal parts share one \
                     member, and the first to ask chooses its implementation",
                    mesh.name
                ),
                "GEN-40",
            );
            for at in candidates {
                report = report.with_related(at, "a candidate for a struct below the key's");
            }
            diagnostics.emit(report);
        }
    }
}

/// The key as the mesh `id` declares it, with its parts.
fn mesh_key(program: &Program, id: (usize, usize)) -> Option<&Parameter> {
    match program.modules[id.0].details.get(id.1)? {
        Detail::Callable(signature)
            if program.modules[id.0].declarations[id.1].kind == DeclarationKind::Mesh =>
        {
            selector(signature)
        }
        _ => None,
    }
}

/// GEN-39b: a strict descendant, through any number of generic parents.
/// A parent whose arguments depend on an instance can still match.
fn applied_parent(program: &Program, child: &Type, root: &Type) -> Option<Type> {
    let mut found = None;
    parents_above(program, child, &mut |parent| {
        found = parent
            .filter(|parent| same_type(parent, root) != Some(false))
            .cloned();
        found.is_none()
    });
    found
}

/// GEN-39b.2: only a positive conjunct can supply the bound. An equality,
/// an alternative, or the exclusion of the root does not supply one.
fn bounded(
    program: &Program,
    candidate: &Declaration,
    parameter: Location,
    root: &Type,
) -> Option<Vec<Type>> {
    let condition = candidate.written_condition(program)?;
    let mut bounds = Vec::new();
    conjoined_terms(
        &condition,
        &|term| {
            matches!(
                term.predicate(),
                Some(Predicate::Is | Predicate::Membership)
            )
        },
        &mut bounds,
    );
    let child = |node: SourceUse| {
        let node = node.ungrouped();
        program
            .written_of(node.owner, node.used)
            .and_then(|ty| applied_parent(program, &ty.ty, root))
    };
    bounds.iter().find_map(|bound| {
        let (left, right) = bound.predicate_pair()?;
        if !matches!(program.binding_of(left.owner, left.used), Some(Binding::Local { at, .. }) if *at == parameter) {
            return None;
        }
        let right = right.ungrouped();
        if bound.predicate() == Some(Predicate::Is) {
            return child(right).map(|parent| vec![parent]);
        }
        if !right.constraint_set() {
            return None;
        }
        // GEN-39b.2: all alternatives must be descendants. GEN-6 will
        // infer each binding shared by their applied parents.
        let parents = right.parts().map(child).collect::<Option<Vec<_>>>()?;
        (!parents.is_empty()).then_some(parents)
    })
}

/// GEN-39b.1–5: the selector can narrow the root, but never replace the default.
fn selector_parents(
    choice: Choice,
    program: &Program,
    candidate: &Declaration,
    given: &Parameter,
    root: &Type,
) -> Result<Vec<Type>, Box<Diagnostic>> {
    let invalid = || {
        Box::new(choice.parameter_error(
            given.at,
            &format!(
                "the {} must be the atomic of a struct inheriting from `{root}`",
                choice.by
            ),
        ))
    };
    let Type::Atomic(inner) = &given.ty else {
        return Err(invalid());
    };
    if given.pack.is_some() || given.constant || given.reference || given.var {
        return Err(invalid());
    }
    match inner.as_ref() {
        Type::Parameter { at, .. } => {
            if let Some(parent) = bounded(program, candidate, *at, root) {
                return Ok(parent);
            }
        }
        ty => {
            if let Some(parent) = applied_parent(program, ty, root) {
                return Ok(vec![parent]);
            }
            if same_type(ty, root) == Some(false) {
                return Err(invalid());
            }
        }
    }
    Err(Box::new(error(
        Category::Operator,
        codes::IMPL_DEFAULT,
        given.at,
        format!(
            "only the {} block can take all of `{root}`; use a descendant or bound the {} type with `is` or `in`",
            choice.noun, choice.by
        ),
        choice.rule,
    )))
}

/// GEN-39b.6–7: a call only knows the public signature. Compare parameters
/// by slot, since a candidate may rename them (GEN-4c). The result has the
/// selector's applied parents, or nothing where no struct chooses (GEN-40).
pub(super) fn candidate(
    choice: Choice,
    program: &Program,
    declared: &Declaration,
    signature: &Signature,
    public: &Signature,
) -> Result<Option<(Location, Vec<Type>)>, Box<Diagnostic>> {
    let Choice { noun, by, .. } = choice;
    if declared.kind.role() == Some(Role::Value) {
        return Err(Box::new(error(
            Category::Operator,
            codes::IMPL_ROLE,
            declared.at,
            format!("a {noun} candidate must be an `impl fn`"),
            choice.rule,
        )));
    }
    let first = selector(signature).ok_or_else(|| {
        choice.parameter_error(declared.at, &format!("a {noun} candidate needs a {by}"))
    })?;
    // The caller skips dispatches with a selector diagnostic, so only a
    // mesh is left without a root here.
    let parents = match choice.root(program, public) {
        Some(root) => Some(selector_parents(choice, program, declared, first, &root)?),
        None => None,
    };
    for (index, option) in signature.generics.iter().enumerate() {
        if matches!(option.kind, GenericKind::Value(_))
            && declared
                .source_root(program, Slot::GenericDefault(index as u32))
                .is_some()
        {
            return Err(Box::new(choice.parameter_error(
                option.at,
                &format!("only the {noun} can give a generic option its default"),
            )));
        }
    }
    let slots: Vec<_> = public.candidate_parameters(signature).collect();
    if let Some((_, extra)) = signature
        .parameters
        .iter()
        .enumerate()
        .find(|(i, _)| !slots.contains(&Some(*i)))
    {
        return Err(Box::new(choice.parameter_error(
            extra.at,
            &format!("a candidate cannot declare an extra {noun} option"),
        )));
    }
    if slots.contains(&None) {
        return Err(Box::new(choice.parameter_error(
            declared.at,
            &format!("a candidate must take every {noun} parameter"),
        )));
    }
    Ok(parents.map(|parents| {
        let parents = parents
            .into_iter()
            .map(|ty| Type::Atomic(Box::new(ty)))
            .collect();
        (first.at, parents)
    }))
}

/// The law that `call` asks of a function parameter, with its slot.
fn law_at(
    program: &Program,
    call: &SourceUse,
    module: usize,
    signature: &Signature,
) -> Option<(laws::Law, usize)> {
    let (law, name) = laws::requirement(
        &program.modules[module],
        (call.owner, call.body()),
        call.used,
    )?;
    Some((law, laws::parameter(signature, &name)?))
}

/// GEN-39b.6–7: once the selector and inputs have fixed the bindings,
/// check the types and the callback laws in the same scope.
pub(super) fn bound_inputs(
    choice: Choice,
    program: &Program,
    candidate: (usize, &Declaration, &Signature),
    dispatch: OperatorRef,
    public: &Signature,
    bindings: &[(Location, &Argument)],
    parameters: &ParameterTypes<'_>,
) -> Option<Diagnostic> {
    let (module, _, signature) = candidate;
    let by_struct = choice.root(program, public).is_some();
    if let Some(problem) =
        parameter_types(choice, by_struct, public, signature, bindings, parameters)
    {
        return Some(problem);
    }
    let slots: Vec<_> = public.candidate_parameters(signature).collect();
    let owner = &program.modules[dispatch.module];
    let id = owner.declarations[dispatch.declaration].typing_owner();
    for part in added_conditions(program, candidate, dispatch, public, bindings, parameters) {
        for (call, wanted) in law_calls::wanted(&part) {
            let Some((law, slot)) = law_at(program, &call, module, signature) else {
                continue;
            };
            let position = slots
                .iter()
                .position(|s| *s == Some(slot))
                .expect("all slots matched");
            if laws::stated(
                owner,
                (id, program.body_tree.owner(id)),
                public,
                position,
                law,
            ) != Some(wanted)
            {
                return Some(choice.parameter_error(
                    signature.parameters[slot].at,
                    &format!(
                        "a candidate may only require a function law stated by the {}",
                        choice.noun
                    ),
                ));
            }
        }
    }
    None
}

/// GEN-40.3: where the key's type chooses nothing, a candidate that is for
/// every set of generic arguments takes what is the block's.
pub(super) fn replaces_block(
    choice: Choice,
    program: &Program,
    candidate: (usize, &Declaration, &Signature),
    mesh: OperatorRef,
    public: &Signature,
    parameters: &ParameterTypes<'_>,
    constants: &Constants,
) -> Option<Diagnostic> {
    let (module, declared, signature) = candidate;
    let target = &program.modules[mesh.module].declarations[mesh.declaration];
    if !choice.mesh
        || choice.root(program, public).is_some()
        || target.source_root(program, Slot::Body).is_none()
    {
        return None;
    }
    let mut given: Vec<Option<Argument>> = vec![None; public.generics.len()];
    let mut readings = Vec::new();
    for (parameter, slot) in public
        .parameters
        .iter()
        .zip(public.candidate_parameters(signature))
    {
        let mut reading = vec![None; public.generics.len()];
        let own = &signature.parameters[slot?].ty;
        infer(&parameter.ty, own, &public.generics, &mut reading);
        readings.push(reading);
    }
    if let (Some(pattern), Some(own)) = (&public.result, &signature.result) {
        let mut reading = vec![None; public.generics.len()];
        infer_candidate_result(pattern, own, public, &mut reading);
        readings.push(reading);
    }
    for (slot, next) in readings
        .into_iter()
        .flat_map(|reading| reading.into_iter().enumerate())
        .filter_map(|(slot, next)| Some((slot, next?)))
    {
        // A key and a result that differ here agree for some sets alone.
        if given[slot].as_ref().is_some_and(|known| *known != next) {
            return None;
        }
        given[slot] = Some(next);
    }
    // One parameter of the candidate for each of the mesh restricts
    // nothing. A written type, or one parameter for two, does.
    let mut taken = Vec::new();
    for argument in given.iter().flatten() {
        let at = match argument {
            Argument::Type(Type::Parameter { at, .. }) => *at,
            Argument::Constant(constant) => match &constant.value {
                ConstantValue::Parameter { at, .. } => *at,
                _ => return None,
            },
            _ => return None,
        };
        if taken.contains(&at) {
            return None;
        }
        taken.push(at);
    }
    let bindings: Vec<_> = public
        .generics
        .iter()
        .zip(&given)
        .filter_map(|(generic, argument)| Some((generic.at, argument.as_ref()?)))
        .collect();
    // `infer` keeps the first type that it reads for a parameter. Where the
    // mesh writes that parameter again, the candidate must have the same.
    let repeats = public
        .parameters
        .iter()
        .zip(public.candidate_parameters(signature))
        .all(|(parameter, slot)| {
            slot.is_some_and(|slot| {
                let own = &signature.parameters[slot].ty;
                parameters
                    .dispatch_input(public, signature, &bindings, &parameter.ty, own)
                    .is_some_and(|ty| takes_whole(&ty, own))
            })
        })
        && match (&public.result, &signature.result) {
            (Some(pattern), Some(own)) => takes_whole(&substitute_within(pattern, &bindings), own),
            _ => true,
        };
    if !repeats {
        return None;
    }
    // To state what the mesh itself requires restricts nothing either, nor
    // does a condition that no argument fails.
    let added = added_conditions(program, candidate, mesh, public, &bindings, parameters);
    let own = (module, position(program, module, declared)?);
    let sets = Sets::new(program, (mesh, public), (own, signature), &given, constants);
    if !sets.all_meet(&added) {
        return None;
    }
    Some(error(
        Category::Operator,
        codes::IMPL_DEFAULT,
        declared.at,
        format!(
            "this candidate is for every key and every generic argument that `{}` takes, as its block is; write a generic argument or restrict one with `requires`",
            target.name
        ),
        choice.rule,
    ))
}

/// Whether `own` is `expected` with the candidate's parameters in place, or
/// a type that GEN-6 lets it write there for each of them: `any`, the plain
/// value of a fallible or nullable result, or a list of a fixed size.
fn takes_whole(expected: &Type, own: &Type) -> bool {
    match (expected, own) {
        (_, Type::Scalar(Scalar::Any)) => true,
        (
            Type::Result { value, error },
            Type::Result {
                value: given,
                error: failure,
            },
        ) => takes_whole(value, given) && known_same(error, failure) == Some(true),
        (Type::Nullable(inner), Type::Nullable(given)) => takes_whole(inner, given),
        (Type::Result { value: inner, .. } | Type::Nullable(inner), _) => takes_whole(inner, own),
        (
            Type::List {
                element,
                size: None,
            },
            Type::List {
                element: given,
                size: Some(_),
            },
        ) => known_same(element, given) == Some(true),
        _ => known_same(expected, own) == Some(true),
    }
}

/// The position of `declared` among the declarations of its module.
fn position(program: &Program, module: usize, declared: &Declaration) -> Option<usize> {
    let mut own = program.modules[module].declarations.iter();
    own.position(|other| std::ptr::eq(other, declared))
}

/// A condition that is said to hold, or not to, for every set. That of the
/// mesh is read with the mesh's arguments, any other with the candidate's.
#[derive(Clone)]
struct Claim {
    node: SourceUse,
    holds: bool,
    mesh: bool,
}

impl Claim {
    /// The claims that this one comes to, and whether all of them are needed
    /// or any one will do. `None` for a claim that is not made of others.
    fn parts(&self) -> Option<(bool, Vec<Claim>)> {
        let claim = |slot, holds| {
            Some(Claim {
                node: self.node.operand(slot)?.condition_term(),
                holds,
                mesh: self.mesh,
            })
        };
        match self.node.predicate()? {
            Predicate::Not => Some((false, vec![claim(Operand::Sole, !self.holds)?])),
            both @ (Predicate::And | Predicate::Or) => {
                let sides = vec![
                    claim(Operand::Left, self.holds)?,
                    claim(Operand::Right, self.holds)?,
                ];
                Some(((both == Predicate::And) == self.holds, sides))
            }
            _ => None,
        }
    }

    /// Whether one of the two is true whatever the arguments are.
    fn opposes(&self, other: &Claim) -> bool {
        self.mesh == other.mesh
            && self.holds != other.holds
            && same_operand(self.node.view(), other.node.view())
    }
}

/// GEN-40.3: the sets of generic arguments that a mesh can be asked with, to
/// tell whether a candidate leaves one of them to the block.
struct Sets<'a> {
    program: &'a Program,
    constants: &'a Constants,
    mesh: (usize, usize),
    public: &'a Signature,
    /// The conditions that the `requires` of the mesh joins.
    terms: Vec<SourceUse>,
    own: (usize, usize),
    signature: &'a Signature,
    /// The candidate's parameter for each of the mesh, where it has one.
    pairs: Vec<Option<usize>>,
}

impl<'a> Sets<'a> {
    fn new(
        program: &'a Program,
        (mesh, public): (OperatorRef, &'a Signature),
        (own, signature): ((usize, usize), &'a Signature),
        given: &[Option<Argument>],
        constants: &'a Constants,
    ) -> Self {
        let value = |generic: &GenericParameter| matches!(generic.kind, GenericKind::Value(_));
        let pair = |(generic, given): (&GenericParameter, &Option<Argument>)| {
            signature.generics.iter().position(|own| match given {
                // GEN-8: a size inferred from the key or result has a
                // declaration just as an inferred type does.
                Some(
                    Argument::Type(Type::Parameter { at, .. })
                    | Argument::Constant(Constant {
                        value: ConstantValue::Parameter { at, .. },
                        ..
                    }),
                ) => own.at == *at,
                _ => own.name == generic.name && value(own) && value(generic),
            })
        };
        let mesh = (mesh.module, mesh.declaration);
        let mut terms = Vec::new();
        let target = &program.modules[mesh.0].declarations[mesh.1];
        if let Some(condition) = target.written_condition(program) {
            let conjunct = |node: &SourceUse| node.predicate() != Some(Predicate::And);
            conjoined_terms(&condition, &conjunct, &mut terms);
        }
        Self {
            program,
            constants,
            mesh,
            public,
            terms,
            own,
            signature,
            pairs: public.generics.iter().zip(given).map(pair).collect(),
        }
    }

    /// Whether each set meets every one of `parts`, conditions that the
    /// candidate joins. A set meets one where that holds or a condition of
    /// the mesh that bears on it does not.
    fn all_meet(&self, parts: &[SourceUse]) -> bool {
        let (public, own) = (unknown(self.public), unknown(self.signature));
        let slots: Vec<_> = (0..self.pairs.len()).collect();
        parts.iter().all(|part| {
            let claim = |node: &SourceUse, mesh: bool| Claim {
                node: node.condition_term(),
                holds: !mesh,
                mesh,
            };
            let mut claims = vec![claim(part, false)];
            claims.extend(self.terms.iter().map(|term| claim(term, true)));
            self.apart(claims, &slots)
                .into_iter()
                .filter(|(claims, _)| claims.iter().any(|claim| !claim.mesh))
                .all(|(claims, slots)| self.proved(claims, &slots, (&public, &own)))
        })
    }

    /// Whether at least one of `claims` is true for each set that has the
    /// arguments given, `slots` being still open. This is exact for finite
    /// domains. Only what the claims share is tried together.
    fn proved(
        &self,
        claims: Vec<Claim>,
        slots: &[usize],
        given: (&[Argument], &[Argument]),
    ) -> bool {
        let Some(claims) = self.undecided(claims, given) else {
            return true;
        };
        // Claims with no open parameter in common are true together for
        // every set only where those of one group are.
        self.apart(claims, slots)
            .into_iter()
            .any(|(claims, slots)| self.group_proved(&claims, &slots, given))
    }

    /// `claims` without those that the arguments given refute, each split
    /// where any one part will do. `None` where one is true.
    fn undecided(
        &self,
        mut claims: Vec<Claim>,
        (public, own): (&[Argument], &[Argument]),
    ) -> Option<Vec<Claim>> {
        let mut left: Vec<Claim> = Vec::new();
        while let Some(claim) = claims.pop() {
            let arguments = if claim.mesh { public } else { own };
            match self.answer(arguments, &claim) {
                Some(held) if held == claim.holds => return None,
                Some(_) => continue,
                None => {}
            }
            if let Some((false, parts)) = claim.parts() {
                claims.extend(parts);
            } else if left.iter().any(|other| claim.opposes(other)) {
                return None;
            } else {
                left.push(claim);
            }
        }
        Some(left)
    }

    /// `claims` in groups that have none of `slots` in common, each with the
    /// slots that it names.
    fn apart(&self, claims: Vec<Claim>, slots: &[usize]) -> Vec<(Vec<Claim>, Vec<usize>)> {
        let mut groups: Vec<(Vec<Claim>, Vec<usize>)> = Vec::new();
        for claim in claims {
            let named = self.open_in(&claim, slots);
            let (tied, apart): (Vec<_>, Vec<_>) = groups
                .into_iter()
                .partition(|(_, slots)| slots.iter().any(|slot| named.contains(slot)));
            groups = apart;
            let mut group = (vec![claim], named);
            for (claims, slots) in tied {
                group.0.extend(claims);
                group.1.extend(slots);
            }
            group.1.sort_unstable();
            group.1.dedup();
            groups.push(group);
        }
        groups
    }

    /// Those of `slots` that `claim` names, and that their types name.
    fn open_in(&self, claim: &Claim, slots: &[usize]) -> Vec<usize> {
        let mut named = if claim.mesh {
            named_in(self.program, self.public, &claim.node)
        } else {
            let own = named_in(self.program, self.signature, &claim.node);
            (0..self.pairs.len())
                .filter(|&slot| self.pairs[slot].is_some_and(|pair| own.contains(&pair)))
                .collect()
        };
        named.retain(|slot| slots.contains(slot));
        let mut next = 0;
        while let Some(&slot) = named.get(next) {
            next += 1;
            if let GenericKind::Value(ty) = &self.public.generics[slot].kind {
                for slot in named_by(self.public, ty) {
                    if slots.contains(&slot) && !named.contains(&slot) {
                        named.push(slot);
                    }
                }
            }
        }
        named
    }

    /// [`Sets::proved`] of claims that `slots` tie together.
    fn group_proved(
        &self,
        claims: &[Claim],
        slots: &[usize],
        given: (&[Argument], &[Argument]),
    ) -> bool {
        let mut joined = claims
            .iter()
            .enumerate()
            .filter_map(|(at, claim)| Some((at, claim.parts()?.1)));
        let (first, second) = (joined.next(), joined.next());
        // A claim that needs all its parts is one proof for each of them.
        let each = |(at, parts): (usize, Vec<Claim>)| {
            parts.into_iter().all(|part| {
                let mut claims = claims.to_vec();
                claims[at] = part;
                self.proved(claims, slots, given)
            })
        };
        if let (Some(_), None) = (&first, &second) {
            return first.is_some_and(each);
        }
        let (public, own) = given;
        // Claims come apart once what they share is known. An option of one
        // claim alone is tried only where no claim can be taken apart.
        let named: Vec<_> = (claims.iter())
            .map(|claim| self.open_in(claim, slots))
            .collect();
        let uses = |slot: &usize| named.iter().filter(|named| named.contains(slot)).count();
        let mut order = slots.to_vec();
        order.sort_by_key(|slot| std::cmp::Reverse(uses(slot)));
        if first.is_some() {
            order.retain(|slot| uses(slot) > 1);
        }
        let next = order.into_iter().find_map(|slot| {
            let choices = self.in_mesh(public, |scope| self.choices(scope, slot))?;
            Some((slot, choices))
        });
        let Some((slot, choices)) = next else {
            return first.is_some_and(each);
        };
        let rest: Vec<_> = slots.iter().copied().filter(|&at| at != slot).collect();
        let (mut public, mut own) = (public.to_vec(), own.to_vec());
        choices.into_iter().all(|choice| {
            if let Some(pair) = self.pairs[slot] {
                own[pair] = choice.clone();
            }
            public[slot] = choice;
            self.proved(claims.to_vec(), &rest, (&public, &own))
        })
    }

    /// The arguments to try for the parameter at `slot`: what a condition of
    /// the mesh lists, or each value of its type. `None` where neither ends.
    fn choices(&self, scope: &Scope<'_>, slot: usize) -> Option<Vec<Argument>> {
        let generic = &self.public.generics[slot];
        let listed = (self.terms.iter()).find_map(|term| listed_choices(scope, generic, term));
        listed.or_else(|| match &generic.kind {
            GenericKind::Value(ty) => {
                every_value(self.program, &substitute_within(ty, scope.arguments))
            }
            _ => None,
        })
    }

    /// What the condition of `claim` comes to with `arguments`.
    fn answer(&self, arguments: &[Argument], claim: &Claim) -> Option<bool> {
        let (owner, signature) = if claim.mesh {
            (self.mesh, self.public)
        } else {
            (self.own, self.signature)
        };
        let (program, constants) = (self.program, self.constants);
        in_scope(
            program,
            owner,
            signature,
            (arguments, &[]),
            constants,
            |scope| {
                let told =
                    |node: &SourceUse| declared_condition(scope, owner, (arguments, &[]), node);
                fixed_answer(program, signature, &told, &claim.node)
            },
        )
    }

    fn in_mesh<T>(&self, arguments: &[Argument], read: impl FnOnce(&Scope<'_>) -> T) -> T {
        in_scope(
            self.program,
            self.mesh,
            self.public,
            (arguments, &[]),
            self.constants,
            read,
        )
    }
}

/// An argument that says nothing for each parameter of `signature`.
fn unknown(signature: &Signature) -> Vec<Argument> {
    let open = |generic: &GenericParameter| match generic.kind {
        GenericKind::Value(_) => Argument::Constant(unsaid()),
        _ => Argument::Type(Type::Unknown),
    };
    signature.generics.iter().map(open).collect()
}

/// The generic parameters of `signature` that `node` names, by position.
fn named_in(program: &Program, signature: &Signature, node: &SourceUse) -> Vec<usize> {
    let mut named = Vec::new();
    for part in node.operations() {
        if let Some(Binding::Local { at, .. }) = program.binding_of(part.owner, part.used) {
            named.extend(signature.generics.iter().position(|own| own.at == *at));
        }
        if let Some(written) = program.written_of(part.owner, part.used) {
            named.extend(named_by(signature, &written.ty));
        }
    }
    named.sort_unstable();
    named.dedup();
    named
}

/// The same for what a type names.
fn named_by(signature: &Signature, ty: &Type) -> Vec<usize> {
    let names = |at: Location| {
        ty.any_part(
            &|part| matches!(part, Type::Parameter { at: other, .. } if *other == at),
            &|constant| constant.value.names_one_of(&[at]),
        )
    };
    let generics = signature.generics.iter().enumerate();
    generics
        .filter(|(_, generic)| names(generic.at))
        .map(|(slot, _)| slot)
        .collect()
}

/// Each type or constant that `node`, a condition of the mesh, leaves for its
/// parameter `generic`. `None` where it lists none.
fn listed_choices(
    scope: &Scope<'_>,
    generic: &GenericParameter,
    node: &SourceUse,
) -> Option<Vec<Argument>> {
    let program = scope.program;
    let node = node.condition_term();
    let side = |slot| listed_choices(scope, generic, &node.operand(slot)?);
    let named = |node: &SourceUse| {
        let node = node.ungrouped();
        matches!(program.binding_of(node.owner, node.used),
            Some(Binding::Local { at, .. }) if *at == generic.at)
    };
    let choice = |node: &SourceUse| {
        let node = node.ungrouped();
        if let GenericKind::Value(ty) = &generic.kind {
            let ty = substitute_within(ty, scope.arguments);
            let value = constant::read((node.owner, node.used), Some(&ty), scope).ok()?;
            // NUM-5: `0.0` in a set lists two constants.
            let settled = matches!(
                value,
                ConstantValue::Int(_)
                    | ConstantValue::Bool(_)
                    | ConstantValue::Str(_)
                    | ConstantValue::Member(_)
            );
            let text = node.text().to_string();
            return settled.then_some(Argument::Constant(Constant { text, value }));
        }
        let ty = &program.written_of(node.owner, node.used)?.ty;
        let ty = substitute_within(ty, scope.arguments);
        (whole(&ty) && !names_parameter(&ty)).then_some(Argument::Type(ty))
    };
    match node.predicate()? {
        Predicate::And => side(Operand::Left).or_else(|| side(Operand::Right)),
        Predicate::Or => Some([side(Operand::Left)?, side(Operand::Right)?].concat()),
        Predicate::Equal => {
            let (left, right) = node.predicate_pair()?;
            let other = if named(&left) {
                right
            } else if named(&right) {
                left
            } else {
                return None;
            };
            Some(vec![choice(&other)?])
        }
        // GEN-3e.3: only an abstract struct can have descendants.
        Predicate::Is => {
            let (left, right) = node.predicate_pair()?;
            let Argument::Type(ty) = choice(&right)? else {
                return None;
            };
            let ty = crate::substitution::strip_null_where_resolved(ty);
            (named(&left) && abstract_struct(program, &ty) == Some(false))
                .then_some(vec![Argument::Type(ty)])
        }
        Predicate::Membership => {
            let (element, domain) = node.predicate_pair()?;
            let domain = domain.ungrouped();
            (named(&element) && domain.constraint_set())
                .then(|| domain.parts().map(|part| choice(&part)).collect())?
        }
        _ => None,
    }
}

/// Every value of a type that has few: a `bool`, an enum, and either with
/// `null`.
fn every_value(program: &Program, ty: &Type) -> Option<Vec<Argument>> {
    let values = match ty {
        Type::Scalar(Scalar::Bool) => vec![ConstantValue::Bool(false), ConstantValue::Bool(true)],
        Type::Named {
            module,
            declaration,
            kind: NamedKind::Enum,
            ..
        } => constant::enum_values(program, (*module, *declaration))?,
        Type::Nullable(inner) => {
            let mut values = every_value(program, inner)?;
            values.push(Argument::Constant(Constant {
                text: "null".to_string(),
                value: ConstantValue::Null,
            }));
            return Some(values);
        }
        _ => return None,
    };
    let argument = |value: ConstantValue| {
        Argument::Constant(Constant {
            text: match &value {
                ConstantValue::Bool(held) => held.to_string(),
                ConstantValue::Member(member) => member.name.clone(),
                _ => String::new(),
            },
            value,
        })
    };
    Some(values.into_iter().map(argument).collect())
}

/// GEN-40.3: the answer of a condition that is one for all arguments, as
/// that of `N == N` is, or that `told` has for those of one trial. `None`
/// where the arguments that are left can decide it.
fn fixed_answer(
    program: &Program,
    signature: &Signature,
    told: &dyn Fn(&SourceUse) -> Option<bool>,
    node: &SourceUse,
) -> Option<bool> {
    let node = node.condition_term();
    let answer = |side: &SourceUse| fixed_answer(program, signature, told, side);
    let equal = |a: &SourceUse, b: &SourceUse| equals_itself(program, signature, a, b);
    match node.predicate() {
        Some(Predicate::Not) => answer(&node.operand(Operand::Sole)?).map(|held| !held),
        Some(both @ (Predicate::And | Predicate::Or)) => {
            let (left, right) = (node.operand(Operand::Left)?, node.operand(Operand::Right)?);
            // One side with this answer settles the whole.
            let settles = both == Predicate::Or;
            let (a, b) = (answer(&left), answer(&right));
            if [a, b].contains(&Some(settles)) || negates(&left, &right) || negates(&right, &left) {
                return Some(settles);
            }
            if a.is_some() && b.is_some() {
                return Some(!settles);
            }
            told(&node)
        }
        Some(relation @ (Predicate::Equal | Predicate::NotEqual)) => {
            let (left, right) = node.predicate_pair()?;
            if equal(&left, &right) {
                return Some(relation == Predicate::Equal);
            }
            told(&node)
        }
        Some(Predicate::Membership) => {
            let (element, domain) = node.predicate_pair()?;
            let domain = domain.ungrouped();
            let listed = domain.constraint_set() && domain.parts().any(|one| equal(&element, &one));
            if listed { Some(true) } else { told(&node) }
        }
        _ => match node.term() {
            Term::Atom(Literal::Bool(held)) => Some(*held),
            _ => told(&node),
        },
    }
}

/// Whether `left` is written as the `!` of `right`.
fn negates(left: &SourceUse, right: &SourceUse) -> bool {
    let left = left.condition_term();
    left.predicate() == Some(Predicate::Not)
        && left
            .operand(Operand::Sole)
            .is_some_and(|inner| same_operand(inner.ungrouped().view(), right.ungrouped().view()))
}

/// Whether two operands of one `requires` are one type or one value that
/// equals itself. A NaN does not, so no `f64` is said to.
fn equals_itself(
    program: &Program,
    signature: &Signature,
    left: &SourceUse,
    right: &SourceUse,
) -> bool {
    let (left, right) = (left.ungrouped(), right.ungrouped());
    if !same_operand(left.view(), right.view()) {
        return false;
    }
    if let Some(Binding::Local { at, .. }) = program.binding_of(left.owner, left.used)
        && let Some(generic) = signature.generics.iter().find(|generic| generic.at == *at)
        && let GenericKind::Value(ty) = &generic.kind
    {
        return match ty {
            Type::Scalar(scalar) => !matches!(scalar, Scalar::F64 | Scalar::Any),
            Type::Named { kind, .. } => *kind == NamedKind::Enum,
            _ => false,
        };
    }
    if let Some(written) = program.written_of(left.owner, left.used) {
        return known_same(&written.ty, &written.ty) == Some(true);
    }
    left.literal() && !matches!(left.term(), Term::Atom(Literal::Float(_)))
}

/// The parts of the candidate's `requires` that the public declaration does
/// not state itself, read with one set of generic bindings.
fn added_conditions(
    program: &Program,
    (module, declared, signature): (usize, &Declaration, &Signature),
    dispatch: OperatorRef,
    public: &Signature,
    bindings: &[(Location, &Argument)],
    parameters: &ParameterTypes<'_>,
) -> Vec<SourceUse> {
    let Some(condition) = declared.written_condition(program) else {
        return Vec::new();
    };
    let slots: Vec<_> = public.candidate_parameters(signature).collect();
    let target = &program.modules[dispatch.module].declarations[dispatch.declaration];
    let mut stated = Vec::new();
    let conjunct = |node: &SourceUse| node.predicate() != Some(Predicate::And);
    if let Some(public_condition) = target.written_condition(program) {
        conjoined_terms(&public_condition, &conjunct, &mut stated);
    }
    let mut asked = Vec::new();
    conjoined_terms(&condition, &conjunct, &mut asked);
    let same_term = |a: &SourceUse, b: &SourceUse| {
        let a = a.ungrouped();
        let b = b.ungrouped();
        if let (Some(given), Some(expected)) = (
            program.written_of(a.owner, a.used),
            program.written_of(b.owner, b.used),
        ) {
            // GEN-39b.7: a law alternative must be the same in both
            // scopes. An undecided selector binding proves no equality.
            return parameters
                .dispatch_input(public, signature, bindings, &expected.ty, &given.ty)
                .is_some_and(|bound| known_same(&given.ty, &bound) == Some(true));
        }
        if let (Some(Binding::Local { at, .. }), Some(Binding::Local { at: other, .. })) = (
            program.binding_of(a.owner, a.used),
            program.binding_of(b.owner, b.used),
        ) {
            // GEN-39b.6: value options are shared by name, even when they
            // have no value yet from which to infer a binding.
            return signature.generics.iter().any(|p| {
                p.at == *at
                    && matches!(p.kind, GenericKind::Value(_))
                    && public.generics.iter().any(|q| {
                        q.at == *other
                            && q.name == p.name
                            && matches!(q.kind, GenericKind::Value(_))
                    })
            });
        }
        // UNIT-13: a constant of a module is one in both scopes.
        let bound = program.binding_of(a.owner, a.used);
        if matches!(bound, Some(Binding::Declarations { .. }))
            && a.bare_name().is_some()
            && b.bare_name().is_some()
        {
            return bound == program.binding_of(b.owner, b.used);
        }
        (a.literal() && b.literal() || a.implied() && b.implied())
            && same_operand(a.view(), b.view())
    };
    // GEN-16b: a graph asks temporal candidates too, and a node only value
    // candidates. What the one is told says nothing of the other.
    let one_phase = position(program, module, declared).is_some_and(|own| {
        asks_as_graph(program, (module, own))
            == asks_as_graph(program, (dispatch.module, dispatch.declaration))
    });
    let corresponding = |a: &SourceUse, b: &SourceUse| {
        if a.predicate() != Some(Predicate::Call) {
            return same_term(a, b);
        }
        match (
            law_at(program, a, module, signature),
            law_at(program, b, dispatch.module, public),
        ) {
            (Some((law, slot)), Some((other, position))) => {
                law == other && slots[position] == Some(slot)
            }
            (None, None) => one_phase && matching_requirement(program, a, b, &same_term),
            _ => false,
        }
    };
    // A disjunction may be repeated as a whole. Neither disjunct is
    // a guarantee on its own (GEN-18).
    asked.retain(|part| {
        !stated
            .iter()
            .any(|other| matching_condition(part, other, &corresponding, &same_term))
    });
    asked
}

/// GEN-39b.6–7: even an open type cannot lose its nullable wrapper.
fn accepts(expected: &Type, given: &Type) -> bool {
    same_type(expected, given) != Some(false)
        && (!matches!(expected, Type::Nullable(_)) || matches!(given, Type::Nullable(_)))
}

/// What the inputs and options of a dispatch need of a candidate's own type
/// parameters.
struct OwnTypes<'a> {
    generics: &'a [GenericParameter],
    /// Each of the type parameters.
    own: Vec<Location>,
    needed: Vec<Needed>,
}

/// One type that the candidate writes, and the dispatch's for the same place.
struct Needed {
    written: Type,
    expected: Type,
    /// What each type parameter stands for where the two are read together.
    readings: Vec<(Location, Type)>,
}

impl<'a> OwnTypes<'a> {
    fn new(generics: &'a [GenericParameter]) -> Self {
        let types = generics
            .iter()
            .filter(|generic| matches!(generic.kind, GenericKind::Type));
        Self {
            generics,
            own: types.map(|generic| generic.at).collect(),
            needed: Vec::new(),
        }
    }

    /// GEN-39b.7: one call gives each type parameter of the candidate one
    /// type. False where `written`, which has to take every `expected`, and
    /// what was read before it leave no type for one of them.
    fn agree(&mut self, written: &Type, expected: &Type) -> bool {
        let first = self.needed.len();
        self.read(written, expected);
        let (_, new) = self.needed.split_at(first);
        self.own
            .iter()
            .filter(|own| new.iter().any(|needed| needed.names(**own)))
            .all(|own| self.one_type(*own))
    }

    /// Reads each part of a callback and of a tuple by itself. The name of
    /// a callback's input is no part of its type (FN-17).
    fn read(&mut self, written: &Type, expected: &Type) {
        match (written, expected) {
            (Type::Function(written), Type::Function(expected)) => {
                let inputs = written.ordinary_parameters();
                for (written, expected) in inputs.zip(expected.ordinary_parameters()) {
                    self.read(written.ty(), expected.ty());
                }
                if let (Some(written), Some(expected)) = (&written.result, &expected.result) {
                    self.read(written, expected);
                }
            }
            (Type::Tuple(written), Type::Tuple(expected))
                if written.len() == expected.len()
                    && !written.iter().any(|ty| self.spreads(ty)) =>
            {
                for (written, expected) in written.iter().zip(expected) {
                    self.read(written, expected);
                }
            }
            _ => {
                let (written, expected) =
                    (written.without_key_parts(), expected.without_key_parts());
                // A part that is settled only in an instance tells nothing.
                let waits = |ty: &Type| {
                    ty.any_part(
                        &|part| {
                            matches!(
                                part,
                                Type::PackMember { .. }
                                    | Type::StripNull(_)
                                    | Type::Expansion { .. }
                            )
                        },
                        &|_| false,
                    )
                };
                // Another check owns two types that differ whatever the type
                // parameters are.
                if waits(&written)
                    || waits(&expected)
                    || result_types_differ(&expected, &self.placed(&written, None), &self.own)
                {
                    return;
                }
                let mut readings = Vec::new();
                infer_type_occurrences(
                    &written,
                    &expected,
                    self.generics,
                    &mut vec![None; self.generics.len()],
                    &mut |at, ty| readings.push((at, ty.clone())),
                );
                self.needed.push(Needed {
                    written,
                    expected,
                    readings,
                });
            }
        }
    }

    /// Whether `ty`, in a tuple, stands for any number of types.
    fn spreads(&self, ty: &Type) -> bool {
        match ty {
            Type::Expansion { .. } => true,
            Type::Parameter { at, .. } => self.generics.iter().any(|generic| {
                generic.at == *at && matches!(generic.kind, GenericKind::Pack { .. })
            }),
            _ => false,
        }
    }

    /// Whether the parameter `own` can be one type everywhere. TYPE-9,
    /// TYPE-14: a `U?` takes an `i64?` and an `atomic<U>` an `atomic<C>` with U
    /// either of the two, so each reading is put in every place it has to
    /// serve, where the wrappers fold. A single reading has no rival.
    fn one_type(&self, own: Location) -> bool {
        let mut readings: Vec<&Type> = Vec::new();
        for (at, ty) in self.needed.iter().flat_map(|needed| &needed.readings) {
            if *at == own && !readings.contains(&ty) {
                readings.push(ty);
            }
        }
        readings.len() < 2
            || readings.iter().any(|ty| {
                let mut places = self.needed.iter().filter(|needed| needed.names(own));
                places.all(|needed| {
                    let placed = self.placed(&needed.written, Some((own, *ty)));
                    !result_types_differ(&needed.expected, &placed, &self.own)
                })
            })
    }

    /// `written` with `chosen` for one type parameter, and every other open.
    fn placed(&self, written: &Type, chosen: Option<(Location, &Type)>) -> Type {
        let arguments: Vec<(Location, Argument)> = self
            .own
            .iter()
            .map(|own| match chosen {
                Some((at, ty)) if at == *own => (*own, Argument::Type(ty.clone())),
                _ => (*own, Argument::Type(Type::Unknown)),
            })
            .collect();
        let map: Vec<_> = arguments.iter().map(|(at, ty)| (*at, ty)).collect();
        substitute_within(written, &map)
    }
}

impl Needed {
    fn names(&self, own: Location) -> bool {
        mentions(&self.written, &[own])
    }
}

/// GEN-6b, GEN-39b.7: use the same generic bindings as the result check.
fn parameter_types(
    choice: Choice,
    by_struct: bool,
    public: &Signature,
    signature: &Signature,
    bindings: &[(Location, &Argument)],
    parameters: &ParameterTypes<'_>,
) -> Option<Diagnostic> {
    // GEN-40: a size can be determined solely by the result.
    let mut result = vec![None; public.generics.len()];
    if choice.mesh
        && let (Some(pattern), Some(own)) = (&public.result, &signature.result)
    {
        infer_candidate_result(pattern, own, public, &mut result);
    }
    let mut own = OwnTypes::new(&signature.generics);
    for option in &signature.generics {
        let GenericKind::Value(ty) = &option.kind else {
            continue;
        };
        let matched = public.generics.iter().zip(bindings).zip(&result).find_map(
            |((parameter, (_, input)), output)| {
                let GenericKind::Value(expected) = &parameter.kind else {
                    return None;
                };
                // GEN-40: the mesh key can bind a size under a new name.
                // An independent option still needs its declared name (GEN-39b).
                let inferred = match input {
                    Argument::Type(Type::Unknown) => output.as_ref(),
                    argument => Some(*argument),
                };
                let paired = match inferred {
                    Some(Argument::Constant(Constant {
                        value: ConstantValue::Parameter { at, .. },
                        ..
                    })) if choice.mesh => *at == option.at,
                    _ => parameter.name == option.name,
                };
                let expected = substitute_within(expected, bindings);
                (paired && accepts(&expected, ty)).then_some(expected)
            },
        );
        // GEN-39b.6-8: an option's type is one more use of a type parameter.
        if !matched.is_some_and(|expected| own.agree(ty, &expected)) {
            return Some(choice.parameter_error(
                option.at,
                &format!(
                    "the {} must declare this generic option with the same type",
                    choice.noun
                ),
            ));
        }
    }
    let first = selector(public)?;
    for (parameter, slot) in public
        .parameters
        .iter()
        .zip(public.candidate_parameters(signature))
    {
        let chooses = parameter.at == first.at;
        if chooses && by_struct {
            continue;
        }
        let given = &signature.parameters[slot?];
        // FN-8, GEN-10: every element of a homogeneous pack has the type
        // written. A type pack has one for each, and an empty pack has none.
        let single = parameter.pack.is_none()
            || parameter.type_pack(&public.generics).is_none()
                && given.type_pack(&signature.generics).is_none()
                && pack_bounds(parameter, &public.generics, None).1 != Some(0);
        // GEN-40: a candidate takes the key as the mesh declares it.
        let widens = !chooses && matches!(given.ty, Type::Scalar(Scalar::Any));
        let expected =
            parameters.dispatch_input(public, signature, bindings, &parameter.ty, &given.ty);
        let Some(expected) = expected.filter(|_| {
            parameter.pack.is_none()
                || covers_widths(
                    pack_bounds(given, &signature.generics, None),
                    pack_bounds(parameter, &public.generics, None),
                )
        }) else {
            return Some(choice.parameter_error(
                given.at,
                &format!("a candidate must accept every {} pack length", choice.noun),
            ));
        };
        if given.constant && !parameter.constant
            || matches!((&expected, &given.ty), (Type::Function(a), Type::Function(b)) if !a.value && b.value)
            || (!widens && !accepts(&expected, &given.ty))
            || (!widens && single && !own.agree(&given.ty, &expected))
        {
            return Some(choice.parameter_error(
                given.at,
                &format!(
                    "this candidate must accept the {} parameter `{}: {expected}`",
                    choice.noun, parameter.name
                ),
            ));
        }
    }
    None
}
