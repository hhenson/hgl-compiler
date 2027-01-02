//! GEN-6 declaration warnings for candidates with a demonstrably tied call.
//! Construct typed positional and configuration inputs, then use the normal call matcher
//! so a more specific candidate or an unsettled requirement can prevent a warning.

use crate::body::{
    Term,
    terms::{Aggregate, Literal, Operand, Predicate},
};
use crate::values::SourceUse;
use crate::values::call_terms::{CallKeys, GivenTerms};
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use std::collections::{BTreeMap, BTreeSet};

use hgl_diagnostics::{Category, Diagnostics, Location};

use super::declaration_has_error;
use crate::declared::{mentions, names_parameter, same_type, substitute_within, symbolic_argument};
use crate::hir::{Expr, ExprKind, Local, TypePackArgument, ValueCategory};
use crate::program::{
    Binding, Declaration, DeclarationKind, ImportKind, LocalKind, OperatorRef, Program, Role,
};
use crate::test_candidates::declares_test_candidates;
use crate::types::{
    Argument, Constant, ConstantValue, Detail, GenericKind, GenericParameter, NamedKind, Parameter,
    Scalar, Signature, Type,
};
use crate::values::call_terms::Wanted;
use crate::values::candidates::{Chosen, Given, Key, in_instance, named_alone, taken_by_name_with};
use crate::values::fit::{open, whole};
use crate::values::operands::written_null;
use crate::values::operands::{default_at, generic_default};
use crate::values::requests::{from_place, ordinary_arguments, public_inputs};
use crate::values::requirements::{
    ArmTerm, intersect_results, named_operator, proposal_arms, trial_arguments,
};
use crate::values::tables::BareReaders;
use crate::values::unification::infer;
use crate::values::{Candidate, Typer};
use crate::{TestCandidateScope, codes, warning};

type Operators<'a> = BTreeMap<(usize, usize), Vec<Candidate<'a>>>;

fn grouped(program: &Program, tests: bool) -> Operators<'_> {
    let mut operators = Operators::new();
    for (index, module) in program.modules.iter().enumerate() {
        for (position, (declaration, detail)) in
            module.declarations.iter().zip(&module.details).enumerate()
        {
            if let (Some((_, Some(operator))), Detail::Callable(signature)) =
                (declaration.kind.candidate(), detail)
                && (tests || declaration.test_owner.is_none())
            {
                operators
                    .entry((operator.module, operator.declaration))
                    .or_default()
                    .push((index, position, signature));
            }
        }
    }
    operators
}

/// A GEN-6h search whose declarations passed the common diagnostic checks.
struct Search<'a> {
    program: &'a Program,
    operator: OperatorRef,
    public: &'a Signature,
    candidates: Vec<Candidate<'a>>,
}

impl<'a> Search<'a> {
    fn eligible(
        program: &'a Program,
        diagnostics: &Diagnostics,
        (module, declaration): (usize, usize),
        candidates: Vec<Candidate<'a>>,
    ) -> Option<Self> {
        let unit = &program.modules[module];
        let operator = &unit.declarations[declaration];
        // GEN-39c: only the program's struct choices determine dispatch ties.
        let dispatch = matches!(
            operator.kind,
            DeclarationKind::Dispatch | DeclarationKind::Mesh
        );
        if dispatch
            || candidates.len() < 2
            || declaration_has_error(program, operator, diagnostics)
            || candidates.iter().any(|&(m, i, _)| {
                declaration_has_error(program, &program.modules[m].declarations[i], diagnostics)
            })
        {
            return None;
        }
        let Detail::Callable(public) = &unit.details[declaration] else {
            return None;
        };
        Some(Self {
            program,
            operator: OperatorRef {
                module,
                declaration,
            },
            public,
            candidates,
        })
    }

    fn run(&self, scope: Option<TestCandidateScope>, ties: &mut Ties) {
        let visible: Vec<_> = self
            .candidates
            .iter()
            .copied()
            .filter(|&candidate| candidate_visible(self.program, scope, candidate))
            .collect();
        if visible.len() < 2 {
            return;
        }
        witness_ties(
            self.program,
            self.operator,
            self.public,
            &visible,
            scope,
            ties,
        )
    }
}

fn candidate_visible(
    program: &Program,
    scope: Option<TestCandidateScope>,
    (module, index, _): Candidate<'_>,
) -> bool {
    let item = &program.modules[module].declarations[index];
    TestCandidateScope::sees(program, scope, module, item)
}

/// GEN-16 dependencies of the pinned UNIT-11 bundle. Its declaration
/// indices stay fixed when user modules sort before core.
#[derive(Default)]
pub(crate) struct CoreTies {
    dependents: BTreeMap<usize, BTreeSet<usize>>,
    named_witnesses: BTreeSet<usize>,
}

/// GEN-6h: the pinned schedule and convert requirements only test
/// membership in written sets. The bundle proof checks that resolving
/// these sets never falls back to enumerating the program's named types.
fn only_set_bounds(condition: &SourceUse) -> bool {
    let term = condition.condition_term();
    match term.predicate() {
        Some(Predicate::And) => term.parts().all(|part| only_set_bounds(&part)),
        Some(Predicate::Membership) => term
            .predicate_pair()
            .is_some_and(|(_, domain)| domain.constraint_set()),
        _ => false,
    }
}

impl CoreTies {
    /// Resolution has bound the constraint calls and candidate owners.
    /// Even an operator with one candidate can carry a dependency.
    pub(crate) fn build(program: &Program) -> Self {
        let mut cache = Self::default();
        for (index, item) in program.modules[0].declarations.iter().enumerate() {
            let declaration = match item.kind {
                DeclarationKind::Operator => index,
                kind => match kind.candidate() {
                    Some((_, Some(operator))) => operator.declaration,
                    _ => continue,
                },
            };
            let Some(condition) = item.written_condition(program) else {
                continue;
            };
            // Only public requirements reach public_requirement_holds.
            if item.kind == DeclarationKind::Operator && !only_set_bounds(&condition) {
                cache.named_witnesses.insert(index);
            }
            // Include negated and alternative conditions.
            for node in condition.operations() {
                if let Some(required) = named_operator(program, &node) {
                    cache
                        .dependents
                        .entry(required.declaration)
                        .or_default()
                        .insert(declaration);
                }
            }
        }
        cache
    }

    /// GEN-6h: prove the empty answer before warning suppression. A new
    /// tie in the pinned bundle must identify both declarations.
    #[cfg(test)]
    pub(crate) fn assert_no_ties(&self, program: &Program, diagnostics: &Diagnostics) {
        assert!(!diagnostics.has_errors(), "{:?}", diagnostics.as_slice());
        let unit = &program.modules[0];
        let mut searched = 0;
        for (key, candidates) in grouped(program, false) {
            let Some(search) = Search::eligible(program, diagnostics, key, candidates) else {
                continue;
            };
            searched += 1;
            let mut pairs = Ties::new();
            NAMED_LOOKUP.set(false);
            search.run(None, &mut pairs);
            for ((_, left), others) in pairs {
                if let Some(&(_, right)) = others.first() {
                    let location = |i: usize| {
                        let at = unit.declarations[i].at;
                        let file = program.source(at.file).unwrap();
                        format!("{}:{}", file.name(), file.line_number(at.span.start))
                    };
                    let name = &unit.declarations[left].name;
                    let first = location(left);
                    let second = location(right);
                    panic!("core candidates of {name} tie at {first} and {second}");
                }
            }
            assert!(
                !NAMED_LOOKUP.get() || self.named_witnesses.contains(&key.1),
                "core operator {} consulted visible named types",
                unit.declarations[key.1].name
            );
        }
        assert!(searched > 0);
    }

    // GEN-19, GEN-19d through GEN-19f reserve specific reads for core.
    // Keep the normal matcher for extensions, including generic
    // candidates and the private views of TST-1 and UNIT-14.
    fn affected(
        &self,
        program: &Program,
        operators: &Operators<'_>,
        core: usize,
        scope: Option<TestCandidateScope>,
    ) -> BTreeSet<usize> {
        let mut pending: Vec<_> = operators
            .iter()
            .filter(|&(&(module, _), candidates)| {
                module == core
                    && candidates
                        .iter()
                        .any(|&c| c.0 != core && candidate_visible(program, scope, c))
            })
            .map(|(&(_, declaration), _)| declaration)
            .collect();
        let mut affected = BTreeSet::new();
        while let Some(operator) = pending.pop() {
            if affected.insert(operator)
                && let Some(others) = self.dependents.get(&operator)
            {
                pending.extend(others);
            }
        }
        affected
    }
}

/// Look for a concrete call that leaves multiple candidates equally preferred.
/// It reports only warnings, so an analysis for errors alone leaves it out
/// (`pipeline::View`). No error may come to depend on it: the tests of
/// `hgl_runner` compare the errors with and without it.
pub(crate) fn warn_ties(
    program: &Program,
    diagnostics: &mut Diagnostics,
    tests: bool,
    cache: Option<&CoreTies>,
) {
    let operators = grouped(program, tests);
    // TST-1: a test-only candidate can prove another operator's
    // requirement even when the operator being checked is all production.
    let test_scopes = program
        .modules
        .iter()
        .filter(|module| tests && declares_test_candidates(module))
        .filter_map(|module| TestCandidateScope::of(program, module, true))
        .map(|scope| (Some(scope), Some(test_body_uses(program, scope.module()))));
    // UNIT-14: a tie can need a type that only one application declares.
    let applications = TestCandidateScope::applications(program).map(|scope| (Some(scope), None));
    let core = program.core();
    let views: Vec<_> = std::iter::once((None, None))
        .chain(test_scopes)
        .chain(applications)
        .map(|(scope, uses)| {
            let affected = cache
                .zip(core)
                .map(|(cache, core)| cache.affected(program, &operators, core, scope))
                .unwrap_or_default();
            (scope, uses, affected)
        })
        .collect();

    for (key @ (module, declaration), candidates) in operators {
        let Some(search) = Search::eligible(program, diagnostics, key, candidates) else {
            continue;
        };
        let operator = &program.modules[module].declarations[declaration];
        let embedded = cache.filter(|_| Some(module) == core);
        let mut ties = Ties::new();
        for &(scope, ref uses, ref affected) in &views {
            if let (Some(test), Some(uses)) = (scope, uses)
                && !test_sees_operator(program, test.module(), module, core, operator)
                && !uses.contains(&key)
            {
                continue;
            }
            // UNIT-14: an application adds only its types to what the
            // ordinary view has. Without one to try, the answer is the same.
            if let (Some(view), None) = (scope, uses)
                && !visible_named_declarations(program, search.operator, scope)
                    .any(|(module, _, _)| module == view.module())
            {
                continue;
            }
            // embedded_core_has_no_ties proves the GEN-6h answer for
            // unchanged views, including the named witness dependencies.
            if let Some(bundle) = embedded
                && !affected.contains(&declaration)
                && (!bundle.named_witnesses.contains(&declaration)
                    || !extra_named_types(program, search.operator, scope))
            {
                continue;
            }
            search.run(scope, &mut ties);
        }

        for (candidate, others) in ties {
            let declaration = &program.modules[candidate.0].declarations[candidate.1];
            if crate::resolve::suppresses_warning(
                program.body_tree.owner(declaration.typing_owner()),
                codes::OPERATOR_CANDIDATES_TIE,
            ) {
                continue;
            }
            let mut report = warning(
                Category::Operator,
                codes::OPERATOR_CANDIDATES_TIE,
                declaration.at,
                format!(
                    "a call of `{}` matches this candidate and another equally",
                    operator.name
                ),
                "GEN-6",
            );
            for (module, candidate) in others {
                report = report.with_related(
                    program.modules[module].declarations[candidate].at,
                    "a candidate that ties with this one",
                );
            }
            diagnostics.emit(report);
        }
    }
}

fn witness_kind(item: &Declaration, detail: &Detail) -> Option<NamedKind> {
    match (item.kind, detail) {
        (DeclarationKind::Enum, _) => Some(NamedKind::Enum),
        (DeclarationKind::Struct, Detail::Struct(s)) if s.generics.is_empty() => {
            Some(NamedKind::Struct)
        }
        _ => None,
    }
}

/// GEN-6h: the solver and cache invalidation must see the same named
/// declarations, in module and declaration order.
fn visible_named_declarations(
    program: &Program,
    operator: OperatorRef,
    scope: Option<TestCandidateScope>,
) -> impl Iterator<Item = (usize, usize, NamedKind)> + '_ {
    let core = program.core();
    let owner = operator.module;
    let declared = &program.modules[owner].declarations[operator.declaration];
    program
        .modules
        .iter()
        .enumerate()
        .flat_map(move |(m, unit)| {
            let sees = test_sees_operator(program, m, owner, core, declared);
            unit.declarations
                .iter()
                .zip(&unit.details)
                .enumerate()
                .filter_map(move |(i, (item, detail))| {
                    let kind = witness_kind(item, detail)?;
                    ((item.exported || sees) && TestCandidateScope::sees(program, scope, m, item))
                        .then_some((m, i, kind))
                })
        })
}

/// A public generic parameter may gain a witness from another module.
fn extra_named_types(
    program: &Program,
    operator: OperatorRef,
    scope: Option<TestCandidateScope>,
) -> bool {
    visible_named_declarations(program, operator, scope)
        .any(|(module, _, _)| module != operator.module)
}

/// A declaration witness can name the operator in its own module, through
/// an import or through the prelude (UNIT-2, UNIT-11, TST-1).
fn test_sees_operator(
    program: &Program,
    test: usize,
    owner: usize,
    core: Option<usize>,
    operator: &Declaration,
) -> bool {
    test == owner
        || (operator.exported
            && (core == Some(owner)
                || program.modules[test]
                    .files
                    .iter()
                    .flat_map(|file| &file.imports)
                    .any(|import| {
                        import.module == Some(owner)
                            && (import.kind == ImportKind::Alias || import.name == operator.name)
                    })))
}

/// TST-1: a test's candidate view also reaches operators in functions
/// called by that test, including private operators behind public wrappers.
fn test_body_uses(program: &Program, test_module: usize) -> BTreeSet<(usize, usize)> {
    let unit = &program.modules[test_module];
    let mut pending = Vec::new();
    for test in &unit.tests {
        let body = program.body_tree.owner(test.owner);
        if let Some(root) = body.root(crate::body::Slot::Body) {
            pending.extend(declarations_used(program, test.owner, root));
        }
    }

    let mut reached = BTreeSet::new();
    while let Some((module, declaration)) = pending.pop() {
        if !reached.insert((module, declaration)) {
            continue;
        }
        let unit = &program.modules[module];
        let declaration = &unit.declarations[declaration];
        if declaration.kind.binding_role().is_some() {
            let owner = declaration.typing_owner();
            let body = program.body_tree.owner(owner);
            for root in crate::body::walk::roots(body) {
                pending.extend(declarations_used(program, owner, root));
            }
        }
    }
    reached
}

fn declarations_used(
    program: &Program,
    owner: crate::body::OwnerId,
    root: crate::body::Use,
) -> impl Iterator<Item = (usize, usize)> + '_ {
    let body = program.body_tree.owner(owner);
    crate::body::walk::references(body, root)
        .filter_map(move |used| match program.binding_of(owner, used)? {
            Binding::Declarations {
                module,
                declarations,
            } => Some((*module, declarations)),
            Binding::Local { .. } => None,
        })
        .flat_map(|(module, declarations)| declarations.iter().map(move |&index| (module, index)))
}

type Ties = BTreeMap<(usize, usize), BTreeSet<(usize, usize)>>;

/// Maximum number of configuration subsets tested per candidate pair, arity and fallback.
const MAX_CONFIG_TRIALS: usize = 256;
/// Maximum number of DPLL branching steps per subset search query.
const MAX_DPLL_STEPS: usize = 4096;

/// Maximum number of lists of written types tried for one witness (GEN-8d),
/// the one with the operator's own parameters among them, and the one that
/// writes nothing where the defaults have to be told ([`Told::probes`]).
const MAX_WRITINGS: usize = 64;

#[derive(PartialEq)]
struct Witness<'a> {
    positional: Vec<Type>,
    configuration: Vec<(&'a str, Type)>,
    output: Option<&'a Type>,
}

/// Shared configuration parameters between two candidates, split into slots
/// that must be supplied and slots that may be either supplied or omitted.
#[derive(PartialEq)]
struct SharedConfiguration<'a> {
    required: Vec<(&'a str, Type)>,
    optional: Vec<(&'a str, Type)>,
}

/// Cached outcome of evaluating one concrete [`Witness`] through the real matcher.
enum CachedOutcome {
    MissingPublicConfiguration,
    PublicUnfit,
    Unknown,
    Evaluated {
        /// Candidates selected by `typer.admitted` before public `requires` filtering.
        admitted: Vec<(usize, usize)>,
        /// Candidates surviving public `requires` (recorded in `ties` when at least two).
        valid: Vec<(usize, usize)>,
    },
}

/// A Boolean literal over an index in [`SharedConfiguration::optional`].
#[derive(Clone, Copy, PartialEq, Eq)]
struct Lit {
    var: usize,
    value: bool,
}

fn pair_tied(ties: &Ties, left: (usize, usize), right: (usize, usize)) -> bool {
    ties.get(&left)
        .is_some_and(|others| others.contains(&right))
}

#[cfg(test)]
thread_local! {
    static ADMISSIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static SEARCHES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    static NAMED_LOOKUP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
/// Take the GEN-6h searches performed on this test thread in order.
pub(crate) fn take_core_searches() -> Vec<String> {
    SEARCHES.take()
}

#[cfg(test)]
/// Take the admissions the tie search asked of the matcher on this test thread.
pub(crate) fn take_admissions() -> usize {
    ADMISSIONS.take()
}

/// Check typed witnesses in an ordinary value function and in composition.
fn witness_ties<'a>(
    program: &'a Program,
    operator: OperatorRef,
    public: &Signature,
    visible: &[Candidate<'a>],
    test_scope: Option<TestCandidateScope>,
    ties: &mut Ties,
) {
    let module = &program.modules[operator.module];
    let declaration = &module.declarations[operator.declaration];
    #[cfg(test)]
    if program.core() == Some(operator.module) {
        SEARCHES.with_borrow_mut(|searches| searches.push(declaration.name.clone()));
    }
    let readers = BareReaders::new(program, module);
    let mut trial_diagnostics = Diagnostics::default();
    let mut typer = readers.scoped_reader(declaration, test_scope, &mut trial_diagnostics);
    let declared_role = |(module, candidate, _): Candidate<'_>| {
        program.modules[module].declarations[candidate].kind.role()
    };

    for role in [Role::Value, Role::Temporal] {
        typer.modes.select_in_composition(role == Role::Temporal);
        let matching: Vec<_> = visible
            .iter()
            .copied()
            .filter(|&candidate| {
                typer.modes.graph() || declared_role(candidate) == Some(Role::Value)
            })
            .collect();
        // GEN-5: in composition a value candidate is lifted, so it can
        // tie with a temporal one whose parameter types differ; two
        // value candidates are tried only in value code.
        let witnesses: Vec<_> = matching
            .iter()
            .copied()
            .filter(|&candidate| {
                (declared_role(candidate) == Some(role)
                    || typer.modes.graph() && declared_role(candidate) == Some(Role::Value))
                    && !(typer.modes.graph() && candidate.2.parameters.iter().any(|p| p.var))
            })
            .collect();
        let mut tried: Vec<(Witness<'a>, CachedOutcome)> = Vec::new();
        for (index, left) in witnesses.iter().enumerate() {
            for right in &witnesses[index + 1..] {
                if typer.modes.graph()
                    && declared_role(*left) == Some(Role::Value)
                    && declared_role(*right) == Some(Role::Value)
                {
                    continue;
                }
                let left_id = (left.0, left.1);
                let right_id = (right.0, right.1);
                if pair_tied(ties, left_id, right_id) {
                    continue;
                }
                let Some(expected) = common_output(left.2, right.2) else {
                    continue;
                };
                let generics: Vec<_> = left
                    .2
                    .generics
                    .iter()
                    .chain(&right.2.generics)
                    .map(|generic| generic.at)
                    .collect();
                // Admission checks whether omitted slots can take
                // defaults declared on either the candidate or its operator.
                let mut seen_inputs: Vec<(Vec<Type>, SharedConfiguration<'_>)> = Vec::new();
                for fallback in &witness_types(program, [*left, *right]) {
                    if pair_tied(ties, left_id, right_id) {
                        break;
                    }
                    let positional: Vec<_> = left
                        .2
                        .positional_parameters()
                        .zip(right.2.positional_parameters())
                        .map_while(|((_, left), (_, right))| {
                            witness_type(&left.ty, &right.ty, fallback, &generics)
                        })
                        .collect();
                    for arity in 0..=positional.len() {
                        if pair_tied(ties, left_id, right_id) {
                            break;
                        }
                        let prefix = &positional[..arity];
                        let shared = shared_configuration(
                            public,
                            (program, declaration),
                            left.2,
                            right.2,
                            prefix,
                            expected,
                            fallback,
                            &generics,
                        );
                        if seen_inputs
                            .iter()
                            .any(|(pos, cfg)| pos.as_slice() == prefix && *cfg == shared)
                        {
                            continue;
                        }
                        search_configuration_ties(
                            &mut typer,
                            operator,
                            public,
                            (program, declaration),
                            &matching,
                            *left,
                            *right,
                            prefix,
                            &shared,
                            expected,
                            &mut tried,
                            ties,
                        );
                        seen_inputs.push((prefix.to_vec(), shared));
                    }
                }
            }
        }
    }
}

/// The scalars that stand for a type that no condition names.
const WITNESS_SCALARS: [Scalar; 4] = [Scalar::I64, Scalar::F64, Scalar::Bool, Scalar::Str];

/// Adds to `types` those of `more` that it does not hold.
fn add_types(types: &mut Vec<Type>, more: impl IntoIterator<Item = Type>) {
    for ty in more {
        if !types.contains(&ty) {
            types.push(ty);
        }
    }
}

/// The whole types that the `requires` of `declaration` names, with `given` in
/// place of its generic parameters and without those that name another, in
/// written order.
fn guard_types(
    program: &Program,
    declaration: &Declaration,
    given: &[(Location, &Argument)],
) -> Vec<Type> {
    let mut types = Vec::new();
    if let Some(condition) = declaration.written_condition(program) {
        for node in condition.operations() {
            if let Some(read) = program.written_of(node.owner, node.used)
                && let ty = substitute_within(&read.ty, given)
                && whole(&ty)
                && !names_parameter(&ty)
            {
                add_types(&mut types, [ty]);
            }
        }
    }
    types
}

/// GEN-6h: named members of a finite set can witness an overlap
/// just as a scalar can. The call matcher judges the actual conditions.
fn witness_types(program: &Program, pair: [Candidate<'_>; 2]) -> Vec<Type> {
    let mut types = WITNESS_SCALARS.map(Type::Scalar).to_vec();
    for (module, index, _) in pair {
        let named = guard_types(program, &program.modules[module].declarations[index], &[])
            .into_iter()
            .filter(|ty| matches!(ty, Type::Named { .. }));
        add_types(&mut types, named);
    }
    types
}

/// A witness asks for a result both declarations can be seen to provide.
/// A call that leaves its output unresolved is not such a witness.
fn common_output<'a>(left: &'a Signature, right: &'a Signature) -> Option<Option<&'a Type>> {
    match (&left.result, &right.result) {
        (None, None) => Some(None),
        (Some(a), Some(b)) if a == b && whole(a) && !open(a) && !names_parameter(a) => {
            Some(Some(a))
        }
        _ => None,
    }
}

/// Take a concrete input from the two declarations or use a common scalar
/// for two bare parameters. Admission checks the remaining constraints.
fn witness_type(left: &Type, right: &Type, fallback: &Type, generics: &[Location]) -> Option<Type> {
    let concrete = |ty: &Type| {
        matches!(
            ty,
            Type::Scalar(_)
                | Type::Named { .. }
                | Type::List { .. }
                | Type::Set(_)
                | Type::Dict { .. }
                | Type::Tuple(_)
        ) && !ty.any_part(
            &|part| {
                open(part)
                    || matches!(
                        part,
                        Type::Parameter { .. } | Type::PackMember { .. } | Type::Function(_)
                    )
            },
            &|constant| {
                matches!(constant.value, ConstantValue::Unknown)
                    || !crate::constant::worked_out(&constant.value)
                    || constant.value.names_one_of(generics)
            },
        )
    };
    match (left, right) {
        (Type::Parameter { .. }, Type::Parameter { .. }) => Some(fallback.clone()),
        (Type::Parameter { .. }, ty) | (ty, Type::Parameter { .. }) if concrete(ty) => {
            Some(ty.clone())
        }
        (left, right) if left == right && concrete(left) => Some(left.clone()),
        _ => None,
    }
}

/// True when `parameter` may be omitted at a call (FN-18, GEN-6, UNIT-8).
/// `nullable` states whether the parameter's instantiated type is nullable.
fn parameter_allows_omission(
    parameter: &Parameter,
    nullable: bool,
    public_option: Option<&Parameter>,
    syntax: (&Program, &crate::program::Declaration),
) -> bool {
    // FN-18: a non-nullable public configuration parameter without a default
    // is always required by the operator itself (`missing_configuration`).
    if let Some(public) = public_option
        && !public.has_default
        && !matches!(public.ty, Type::Nullable(_))
    {
        return false;
    }
    parameter.has_default
        || nullable
        || public_option.is_some_and(|public| {
            public.has_default
                // GEN-6: a written public null cannot fill a narrowed required slot.
                && (!matches!(public.ty, Type::Nullable(_))
                    || default_at(syntax.0, syntax.1, public)
                        .is_none_or(|default| !written_null(&default)))
        })
}

/// Infer generic bindings for `signature` from the witness's positional types,
/// expected output, and shared configuration witness types so bare generic
/// configuration slots know whether they instantiate to a nullable type (GEN-6).
fn infer_candidate_generics(
    signature: &Signature,
    positional: &[Type],
    output: Option<&Type>,
    shared_types: &[(&Parameter, &Type)],
) -> Vec<Option<Argument>> {
    let mut found = vec![None; signature.generics.len()];
    if let (Some(result), Some(expected)) = (&signature.result, output) {
        infer(result, expected, &signature.generics, &mut found);
    }
    for ((_, param), arg_ty) in signature.positional_parameters().zip(positional) {
        infer(&param.ty, arg_ty, &signature.generics, &mut found);
    }
    for &(param, witness_ty) in shared_types {
        infer(&param.ty, witness_ty, &signature.generics, &mut found);
    }
    found
}

/// True when `parameter`'s instantiated type under `found` is nullable.
fn parameter_is_nullable(
    signature: &Signature,
    found: &[Option<Argument>],
    parameter: &Parameter,
) -> bool {
    match &parameter.ty {
        Type::Nullable(_) => true,
        Type::Parameter { at, .. } => {
            signature
                .generics
                .iter()
                .zip(found)
                .any(|(generic, bound)| {
                    generic.at == *at && matches!(bound, Some(Argument::Type(Type::Nullable(_))))
                })
        }
        _ => false,
    }
}

/// Configuration uses names, even where a candidate's declaration changes
/// their order. Partition compatible shared configuration names into required
/// slots and optional slots that a tie witness may supply in any subset (GEN-6).
#[allow(clippy::too_many_arguments)]
fn shared_configuration<'a>(
    public: &Signature,
    syntax: (&Program, &crate::program::Declaration),
    left: &'a Signature,
    right: &Signature,
    positional: &[Type],
    output: Option<&Type>,
    fallback: &Type,
    generics: &[Location],
) -> SharedConfiguration<'a> {
    let mut entries = Vec::new();
    for left_param in left
        .parameters
        .iter()
        .filter(|parameter| parameter.configuration)
    {
        let Some(right_param) = right
            .parameters
            .iter()
            .find(|parameter| parameter.configuration && parameter.name == left_param.name)
        else {
            continue;
        };
        let Some(ty) = witness_type(&left_param.ty, &right_param.ty, fallback, generics) else {
            continue;
        };
        entries.push((left_param, right_param, ty));
    }
    let left_types: Vec<_> = entries.iter().map(|(l, _, ty)| (*l, ty)).collect();
    let right_types: Vec<_> = entries.iter().map(|(_, r, ty)| (*r, ty)).collect();
    let left_found = infer_candidate_generics(left, positional, output, &left_types);
    let right_found = infer_candidate_generics(right, positional, output, &right_types);

    let mut required = Vec::new();
    let mut optional = Vec::new();
    for (left_param, right_param, ty) in entries {
        let public_option = public
            .parameters
            .iter()
            .find(|parameter| parameter.configuration && parameter.name == left_param.name);
        let left_nullable = parameter_is_nullable(left, &left_found, left_param);
        let right_nullable = parameter_is_nullable(right, &right_found, right_param);
        let needs_argument =
            !parameter_allows_omission(left_param, left_nullable, public_option, syntax)
                || !parameter_allows_omission(right_param, right_nullable, public_option, syntax);
        let name = left_param.name.as_str();
        if needs_argument {
            required.push((name, ty));
        } else {
            optional.push((name, ty));
        }
    }
    required.sort_unstable_by_key(|&(name, _)| name);
    optional.sort_unstable_by_key(|&(name, _)| name);
    SharedConfiguration { required, optional }
}

/// Result of testing one optional-configuration assignment during tie search.
enum SearchStep {
    /// Pair tied or proven unreachable across all remaining subsets.
    Done,
    /// Assignment was blocked; add the learned clause and continue.
    Learn(Vec<Lit>),
}

fn satisfies_clauses(assignment: &[bool], clauses: &[Vec<Lit>]) -> bool {
    clauses
        .iter()
        .all(|clause| clause.iter().any(|&lit| assignment[lit.var] == lit.value))
}

/// Evaluate one optional-configuration `assignment` and derive the blocking
/// clause if `(left, right)` did not both survive (GEN-6).
#[allow(clippy::too_many_arguments)]
fn test_configuration_assignment<'a, 't>(
    typer: &mut Typer<'t>,
    operator: OperatorRef,
    public: &Signature,
    syntax: (&Program, &crate::program::Declaration),
    matching: &[Candidate<'t>],
    left: Candidate<'a>,
    right: Candidate<'a>,
    positional: &[Type],
    shared: &SharedConfiguration<'a>,
    output: Option<&'a Type>,
    assignment: &[bool],
    tried: &mut Vec<(Witness<'a>, CachedOutcome)>,
    ties: &mut Ties,
) -> SearchStep {
    let left_id = (left.0, left.1);
    let right_id = (right.0, right.1);
    let option_count = shared.optional.len();
    let mut configuration = shared.required.clone();
    for (index, &supplied) in assignment.iter().enumerate() {
        if supplied {
            configuration.push(shared.optional[index].clone());
        }
    }
    configuration.sort_unstable_by_key(|&(name, _)| name);
    let witness = Witness {
        positional: positional.to_vec(),
        configuration,
        output,
    };
    let outcome = evaluate_witness(typer, operator, public, matching, witness, tried, ties);
    match outcome {
        CachedOutcome::MissingPublicConfiguration => SearchStep::Done,
        CachedOutcome::PublicUnfit => {
            // Only non-inert public configuration parameters can change
            // `argument_output_requested`.
            let clause: Vec<Lit> = shared
                .optional
                .iter()
                .enumerate()
                .filter(|(_, (name, ty))| !option_inert_for_public(public, name, ty))
                .map(|(var, _)| Lit {
                    var,
                    value: !assignment[var],
                })
                .collect();
            if clause.is_empty() {
                SearchStep::Done
            } else {
                SearchStep::Learn(clause)
            }
        }
        CachedOutcome::Unknown => {
            // Conservatively exclude only this exact assignment.
            SearchStep::Learn(
                (0..option_count)
                    .map(|var| Lit {
                        var,
                        value: !assignment[var],
                    })
                    .collect(),
            )
        }
        CachedOutcome::Evaluated { admitted, valid } => {
            if valid.len() >= 2 && valid.contains(&left_id) && valid.contains(&right_id) {
                return SearchStep::Done;
            }
            // GEN-5: in composition with zero positional and zero required
            // configuration arguments, the empty subset is all-scalar while any
            // non-empty subset carries a connection, changing role preference.
            if typer.modes.graph()
                && positional.is_empty()
                && shared.required.is_empty()
                && assignment.iter().all(|&supplied| !supplied)
            {
                return SearchStep::Learn(
                    (0..option_count)
                        .map(|var| Lit { var, value: true })
                        .collect(),
                );
            }
            let blockers: Vec<&Signature> = admitted
                .iter()
                .filter(|&&id| id != left_id && id != right_id)
                .filter_map(|&(module, decl)| {
                    matching
                        .iter()
                        .find(|&&(m, d, _)| m == module && d == decl)
                        .map(|&(_, _, sig)| sig)
                })
                .collect();
            let clause = blocking_clause(
                public,
                syntax,
                left.2,
                right.2,
                &blockers,
                positional,
                &shared.required,
                output,
                &shared.optional,
                assignment,
            );
            if clause.is_empty() {
                SearchStep::Done
            } else {
                SearchStep::Learn(clause)
            }
        }
    }
}

/// Search optional configuration subsets between `shared.required` and all
/// shared names using counterexample-guided clause learning (GEN-6).
///
/// First tests the boundary subsets (required-only, full, required-plus-one,
/// and full-minus-one) so none can be dropped by the search budget even when
/// generic options prevent blocker clause generalization, then continues with
/// a bounded DPLL search seeded by the clauses learned from blocked trials.
#[allow(clippy::too_many_arguments)]
fn search_configuration_ties<'a, 't>(
    typer: &mut Typer<'t>,
    operator: OperatorRef,
    public: &Signature,
    syntax: (&Program, &crate::program::Declaration),
    matching: &[Candidate<'t>],
    left: Candidate<'a>,
    right: Candidate<'a>,
    positional: &[Type],
    shared: &SharedConfiguration<'a>,
    output: Option<&'a Type>,
    tried: &mut Vec<(Witness<'a>, CachedOutcome)>,
    ties: &mut Ties,
) {
    let option_count = shared.optional.len();
    if option_count == 0 {
        let witness = Witness {
            positional: positional.to_vec(),
            configuration: shared.required.clone(),
            output,
        };
        let _ = evaluate_witness(typer, operator, public, matching, witness, tried, ties);
        return;
    }

    let mut clauses: Vec<Vec<Lit>> = Vec::new();
    let mut boundary = Vec::with_capacity(option_count.saturating_mul(2).saturating_add(2));
    boundary.push(vec![false; option_count]);
    boundary.push(vec![true; option_count]);
    for index in 0..option_count {
        let mut plus_one = vec![false; option_count];
        plus_one[index] = true;
        boundary.push(plus_one);
        let mut minus_one = vec![true; option_count];
        minus_one[index] = false;
        boundary.push(minus_one);
    }
    for assignment in boundary {
        if !satisfies_clauses(&assignment, &clauses) {
            continue;
        }
        match test_configuration_assignment(
            typer,
            operator,
            public,
            syntax,
            matching,
            left,
            right,
            positional,
            shared,
            output,
            &assignment,
            tried,
            ties,
        ) {
            SearchStep::Done => return,
            SearchStep::Learn(clause) => clauses.push(clause),
        }
    }

    let mut trial_budget = MAX_CONFIG_TRIALS;
    while trial_budget > 0 {
        trial_budget -= 1;
        let mut dpll_budget = MAX_DPLL_STEPS;
        let Some(assignment) = solve_cnf(option_count, &clauses, &mut dpll_budget) else {
            break;
        };
        match test_configuration_assignment(
            typer,
            operator,
            public,
            syntax,
            matching,
            left,
            right,
            positional,
            shared,
            output,
            &assignment,
            tried,
            ties,
        ) {
            SearchStep::Done => break,
            SearchStep::Learn(clause) => clauses.push(clause),
        }
    }
}

/// True when flipping `name` with `witness_ty` cannot affect public request
/// inference or public requirement checking.
fn option_inert_for_public(public: &Signature, name: &str, witness_ty: &Type) -> bool {
    let Some(param) = public
        .parameters
        .iter()
        .find(|parameter| parameter.configuration && parameter.name == name)
    else {
        return true;
    };
    !param.constant
        && (param.ty == *witness_ty
            || matches!(&param.ty, Type::Nullable(inner) if **inner == *witness_ty))
}

/// True when flipping `name` from `supplied` to `!supplied` cannot change
/// whether `signature` is admitted, how its generics/requirements resolve,
/// or how it ranks relative to other candidates.
fn option_inert_for_candidate(
    signature: &Signature,
    public: &Signature,
    syntax: (&Program, &crate::program::Declaration),
    name: &str,
    witness_ty: &Type,
    supplied: bool,
) -> bool {
    // Nullable or Result witness arguments can toggle `has_forms` / `has_results`
    // in `admit_reading`, which affects admission across the whole call.
    if matches!(witness_ty, Type::Nullable(_) | Type::Result { .. }) {
        return false;
    }
    let Some(param) = signature
        .parameters
        .iter()
        .find(|parameter| parameter.configuration && parameter.name == name)
    else {
        // `signature` declares no configuration parameter of this name: supplying
        // it rejects `signature` (or falls back to an ordinary parameter).
        return false;
    };
    if param.constant
        || param.var
        || param.reference
        || param.pack.is_some()
        || param.ty != *witness_ty
        || names_parameter(&param.ty)
    {
        return false;
    }
    if supplied {
        // Currently supplied: omitting it is inert only if `signature` still
        // admits the call when `name` is omitted.
        let public_option = public
            .parameters
            .iter()
            .find(|parameter| parameter.configuration && parameter.name == name);
        parameter_allows_omission(
            param,
            matches!(param.ty, Type::Nullable(_)),
            public_option,
            syntax,
        )
    } else {
        // Currently omitted: supplying it is inert because `param` is a
        // concrete matching configuration parameter of `signature`.
        true
    }
}

/// Infer generic bindings for `signature` from inputs that stay fixed across
/// every optional-configuration subset (`positional`, `required`, and `output`).
fn infer_fixed_generics(
    signature: &Signature,
    positional: &[Type],
    required: &[(&str, Type)],
    output: Option<&Type>,
) -> Vec<Option<Argument>> {
    let mut found = vec![None; signature.generics.len()];
    if let (Some(result), Some(expected)) = (&signature.result, output) {
        infer(result, expected, &signature.generics, &mut found);
    }
    for ((_, param), arg_ty) in signature.positional_parameters().zip(positional) {
        infer(&param.ty, arg_ty, &signature.generics, &mut found);
    }
    for (name, witness_ty) in required {
        if let Some(param) = signature
            .parameters
            .iter()
            .find(|parameter| parameter.configuration && parameter.name == *name)
        {
            infer(&param.ty, witness_ty, &signature.generics, &mut found);
        }
    }
    found
}

/// True when omitting an already-supplied optional parameter of `left` or
/// `right` cannot help it become admitted or improve its ranking, because its
/// bare generic parameter is already fixed to `witness_ty` by fixed inputs.
fn fixed_generic_omission_inert(
    signature: &Signature,
    fixed: &[Option<Argument>],
    name: &str,
    witness_ty: &Type,
    supplied: bool,
) -> bool {
    if !supplied || matches!(witness_ty, Type::Nullable(_) | Type::Result { .. }) {
        return false;
    }
    let Some(param) = signature
        .parameters
        .iter()
        .find(|parameter| parameter.configuration && parameter.name == name)
    else {
        return false;
    };
    if param.constant || param.var || param.reference || param.pack.is_some() {
        return false;
    }
    let Type::Parameter { at, .. } = &param.ty else {
        return false;
    };
    signature
        .generics
        .iter()
        .zip(fixed)
        .any(|(generic, bound)| {
            generic.at == *at && matches!(bound, Some(Argument::Type(ty)) if ty == witness_ty)
        })
}

/// Build a clause that any subset tying `(left, right)` must satisfy after
/// `assignment` was blocked by `blockers`.
#[allow(clippy::too_many_arguments)]
fn blocking_clause(
    public: &Signature,
    syntax: (&Program, &crate::program::Declaration),
    left: &Signature,
    right: &Signature,
    blockers: &[&Signature],
    positional: &[Type],
    required: &[(&str, Type)],
    output: Option<&Type>,
    optional: &[(&str, Type)],
    assignment: &[bool],
) -> Vec<Lit> {
    let left_fixed = infer_fixed_generics(left, positional, required, output);
    let right_fixed = infer_fixed_generics(right, positional, required, output);
    let mut clause = Vec::new();
    for (var, (&(name, ref ty), &supplied)) in optional.iter().zip(assignment).enumerate() {
        let left_inert = option_inert_for_candidate(left, public, syntax, name, ty, supplied)
            || fixed_generic_omission_inert(left, &left_fixed, name, ty, supplied);
        let right_inert = option_inert_for_candidate(right, public, syntax, name, ty, supplied)
            || fixed_generic_omission_inert(right, &right_fixed, name, ty, supplied);
        let inert = option_inert_for_public(public, name, ty)
            && left_inert
            && right_inert
            && blockers.iter().all(|blocker| {
                option_inert_for_candidate(blocker, public, syntax, name, ty, supplied)
            });
        if !inert {
            clause.push(Lit {
                var,
                value: !supplied,
            });
        }
    }
    clause
}

/// Find a Boolean assignment satisfying every clause in `clauses`, or `None` if
/// unsatisfiable or if the step budget is exhausted.
fn solve_cnf(vars: usize, clauses: &[Vec<Lit>], budget: &mut usize) -> Option<Vec<bool>> {
    let mut values = vec![None; vars];
    dpll(clauses, &mut values, budget)
        .then(|| values.into_iter().map(|v| v.unwrap_or(false)).collect())
}

fn dpll(clauses: &[Vec<Lit>], values: &mut [Option<bool>], budget: &mut usize) -> bool {
    let mut trail = Vec::new();
    // Unit propagation: repeatedly force any clause with one unassigned literal left.
    loop {
        let mut propagated = false;
        for clause in clauses {
            let mut satisfied = false;
            let mut unassigned = None;
            let mut unassigned_count = 0usize;
            for &lit in clause {
                match values[lit.var] {
                    Some(current) if current == lit.value => {
                        satisfied = true;
                        break;
                    }
                    Some(_) => {}
                    None => {
                        unassigned = Some(lit);
                        unassigned_count += 1;
                    }
                }
            }
            if satisfied {
                continue;
            }
            if unassigned_count == 0 {
                for var in trail {
                    values[var] = None;
                }
                return false;
            }
            if unassigned_count == 1
                && let Some(lit) = unassigned
            {
                values[lit.var] = Some(lit.value);
                trail.push(lit.var);
                propagated = true;
            }
        }
        if !propagated {
            break;
        }
    }

    // Pick an unassigned literal from the shortest remaining unsatisfied clause.
    let mut best: Option<(usize, Lit)> = None;
    for clause in clauses {
        let mut satisfied = false;
        let mut first_unassigned = None;
        let mut unassigned_count = 0usize;
        for &lit in clause {
            match values[lit.var] {
                Some(current) if current == lit.value => {
                    satisfied = true;
                    break;
                }
                Some(_) => {}
                None => {
                    if first_unassigned.is_none() {
                        first_unassigned = Some(lit);
                    }
                    unassigned_count += 1;
                }
            }
        }
        if satisfied {
            continue;
        }
        if let Some(lit) = first_unassigned
            && best.is_none_or(|(len, _)| unassigned_count < len)
        {
            best = Some((unassigned_count, lit));
        }
    }

    let Some((_, pivot)) = best else {
        return true;
    };
    if *budget == 0 {
        for var in trail {
            values[var] = None;
        }
        return false;
    }
    *budget -= 1;

    for choice in [pivot.value, !pivot.value] {
        values[pivot.var] = Some(choice);
        if dpll(clauses, values, budget) {
            return true;
        }
        values[pivot.var] = None;
    }
    for var in trail {
        values[var] = None;
    }
    false
}

/// Evaluate `witness` through the real call matcher, caching the outcome so
/// later candidate pairs can reuse blocker information without re-running admission.
fn evaluate_witness<'a, 'b, 't>(
    typer: &mut Typer<'t>,
    operator: OperatorRef,
    public: &Signature,
    candidates: &[Candidate<'t>],
    witness: Witness<'a>,
    tried: &'b mut Vec<(Witness<'a>, CachedOutcome)>,
    ties: &mut Ties,
) -> &'b CachedOutcome {
    if let Some(position) = tried.iter().position(|(existing, _)| *existing == witness) {
        return &tried[position].1;
    }
    let outcome = record_tied_call(typer, operator, public, candidates, &witness, ties);
    tried.push((witness, outcome));
    &tried.last().expect("witness outcome just pushed").1
}

/// GEN-6h, FN-15: install the witness locals and return their call operands.
fn witness_inputs(
    typer: &mut Typer<'_>,
    candidates: &[Candidate<'_>],
    witness: &Witness<'_>,
) -> Vec<Given> {
    let declaration = typer.env.declaration;
    let graph = typer.modes.graph();
    let inputs = witness
        .positional
        .iter()
        .enumerate()
        .map(|(position, ty)| (Key::Position(position), ty))
        .chain(
            witness
                .configuration
                .iter()
                .map(|(name, ty)| (Key::Configuration((*name).to_owned()), ty)),
        );
    // GEN-6h, FN-15: a mutable local supplies a place. A const input
    // needs a construction-time value, also in a temporal call.
    let (locals, given): (Vec<_>, Vec<_>) = inputs
        .enumerate()
        .map(|(position, (key, ty))| {
            let constant = candidates.iter().any(|(_, _, signature)| {
                key.public_parameter(signature)
                    .is_some_and(|slot| signature.parameters[slot].constant)
            });
            let category = if graph && !constant {
                ValueCategory::Connection
            } else {
                ValueCategory::Value
            };
            let local = Local {
                name: format!("arg_{position}"),
                ty: ty.clone(),
                at: declaration.at,
                kind: if graph || constant {
                    LocalKind::Parameter
                } else {
                    LocalKind::Var
                },
                category,
                holds: None,
            };
            let mut input = Given::witness(
                key,
                Expr {
                    kind: ExprKind::Local(position),
                    ty: ty.clone(),
                    at: declaration.at,
                    category,
                    widened: false,
                },
            );
            if constant && let Some(seed) = scalar_seed(ty) {
                supply_constant(&mut input, seed);
            }
            (local, input)
        })
        .unzip();
    typer.use_instance_locals(locals);
    given
}

/// Ask the same request, admission and ranking used by a named operator call.
fn record_tied_call<'t>(
    typer: &mut Typer<'t>,
    operator: OperatorRef,
    public: &Signature,
    candidates: &[Candidate<'t>],
    witness: &Witness<'_>,
    ties: &mut Ties,
) -> CachedOutcome {
    let declaration = typer.env.declaration;
    let mut given = witness_inputs(typer, candidates, witness);
    let outcome = judge_witness(typer, operator, public, candidates, witness, &given, ties);
    // GEN-6e: only a generic value option can be read by a guard.
    // Keep the omitted call's outcome for the configuration search.
    let mut readings = Vec::new();
    let mut seen = BTreeSet::new();
    let base = given.len();
    let mut judge = |typer: &mut Typer<'t>, extras: &[Given]| {
        if seen.len() == MAX_CONFIG_TRIALS {
            return false;
        }
        // GEN-6h.2: charge a named call once across all schedules.
        // Give each typed option a small ID and sort only the cache key.
        let mut call = Vec::with_capacity(extras.len());
        for input in extras {
            let id = readings
                .iter()
                .position(|known| known == input)
                .unwrap_or_else(|| {
                    readings.push(input.clone());
                    readings.len() - 1
                });
            call.push(id);
        }
        call.sort_unstable();
        if !seen.insert(call) {
            return true;
        }
        given.extend_from_slice(extras);
        judge_witness(typer, operator, public, candidates, witness, &given, ties);
        given.truncate(base);
        true
    };
    let mut fallbacks = Vec::new();
    let mut overrides = Vec::new();
    let mut guards = Vec::new();
    let mut individual = Vec::new();
    let mut proposals = Vec::new();
    let mut try_guard =
        |typer: &mut Typer<'t>,
         owner: usize,
         required: &[OptionDomain<'_>],
         optional: &[OptionDomain<'_>],
         guard: (&SourceUse, Option<&[ArmTerm]>),
         judge: &mut dyn FnMut(&mut Typer<'t>, &[Given]) -> bool| {
            if let Some(probes) = guarded_options(
                typer,
                operator,
                candidates[owner],
                candidates,
                required,
                optional,
                guard,
            ) {
                for inputs in probes {
                    if !judge(typer, &inputs) {
                        return false;
                    }
                    let proposal = (owner, inputs);
                    if !proposals.contains(&proposal) {
                        proposals.push(proposal);
                    }
                }
            }
            true
        };
    let mut equality_seeds: Vec<EqualitySeed<'_>> = Vec::new();
    let mut joint_products = Vec::new();
    let mut products: Vec<Vec<OptionDomain<'_>>> = Vec::new();
    let mut tried = Vec::new();
    for (owner, &(module, index, signature)) in candidates.iter().enumerate() {
        let program = typer.env.program;
        let candidate = &program.modules[module].declarations[index];
        // GEN-6e, GEN-6h.2: seed the shared required options together.
        // Keep sets separate so another overload's keys cannot spoil a call.
        let mut optional = Vec::new();
        let mut required = Vec::new();
        let mut fixed = Vec::new();
        // GEN-3c, GEN-6h.2: omitting an equality-bound option lets
        // each candidate infer its own value. Seed only the remaining
        // inputs, keeping the inferred ones available as overrides.
        let inferred = std::cell::LazyCell::new(|| {
            let mut found = vec![None; signature.generics.len()];
            typer.close_equalities(
                candidate,
                &signature.generics,
                &[],
                &[],
                &mut found,
                &mut |_, _| {},
            );
            found
        });
        for (slot, generic) in signature.generics.iter().enumerate() {
            let GenericKind::Value(ty) = &generic.kind else {
                continue;
            };
            let key = Key::Generic(generic.name.clone());
            if !whole(ty)
                || names_parameter(ty)
                || candidates
                    .iter()
                    .filter(|(_, _, s)| key.generic_parameter(s).is_some())
                    .take(2)
                    .count()
                    < 2
            {
                continue;
            }
            let values = witness_constants(typer, candidates, &key, ty);
            if !values.is_empty() && generic_default(program, candidate, generic).is_none() {
                match &inferred[slot] {
                    None => {
                        required.push((key, ty, values));
                        continue;
                    }
                    Some(Argument::Constant(value)) => {
                        fixed.push((key.clone(), ty, vec![value.clone()]));
                    }
                    Some(_) => {}
                }
            }
            optional.push((key, ty, values));
        }
        if (!optional.is_empty() || !required.is_empty())
            && let Some(condition) = candidate.written_condition(program)
        {
            // GEN-6h.2: give the whole guard its turn before single
            // changes, even if one key has many possible values.
            if !try_guard(
                typer,
                owner,
                &required,
                &optional,
                (&condition, None),
                &mut judge,
            ) {
                return outcome;
            }
            let arms = proposal_arms(&condition);
            if arms.len() > 1 {
                guards.push((
                    owner,
                    condition,
                    required.clone(),
                    optional.clone(),
                    arms.into_iter(),
                ));
            }
        }
        let seeds = option_seed(declaration.at, &required);
        // GEN-3c, GEN-6h.2: each candidate may require a key the
        // other infers. Try their union before either product exhausts
        // the budget. Keys inferred by both stay omitted.
        if !fixed.is_empty() && !required.is_empty() {
            let seed = EqualitySeed {
                required: required.clone(),
                fixed,
            };
            for prior in &equality_seeds {
                if let Some(product) = prior.joint_product(&seed)
                    && !joint_products.contains(&product)
                {
                    if !judge(typer, &option_seed(declaration.at, &product)) {
                        return outcome;
                    }
                    joint_products.push(product);
                }
            }
            equality_seeds.push(seed);
        }
        // GEN-6e: compare options by name, type and values without
        // changing which option varies first in the bounded traversal.
        let new_product = required.len() > 1
            && !products.iter().any(|prior| {
                prior.len() == required.len()
                    && required.iter().all(|option| prior.contains(option))
            });
        if new_product && !judge(typer, &seeds) {
            return outcome;
        }
        // A guard or an input may already supply the siblings. Keep
        // those single-option probes for after the complete calls.
        let mut singles = Vec::new();
        for option @ (key, ty, values) in required.iter().chain(&optional) {
            if tried.contains(&(key.clone(), *ty)) {
                continue;
            }
            tried.push((key.clone(), *ty));
            if required.len() <= 1 {
                if !values.is_empty() {
                    individual.push(vec![option.clone()]);
                }
                continue;
            }
            for value in values {
                if singles.len() == MAX_CONFIG_TRIALS {
                    break;
                }
                singles.push(generic_input(
                    declaration.at,
                    key.clone(),
                    ty,
                    value.clone(),
                ));
            }
        }
        // GEN-6h.2: different guards can require different overrides
        // in the same call. Keep small products for the remaining budget
        // after calls that let each candidate use its own defaults.
        if !optional.is_empty() {
            let product = required.iter().chain(&optional);
            // GEN-6f.3: omitting an option lets the candidates use
            // different defaults. Keep the explicit product if adding
            // omissions would take it beyond the trial limit.
            let explicit = required.len() + optional.len();
            if let Some(count) = [required.len(), explicit]
                .into_iter()
                .find(|&count| product_fits(product.clone(), count))
            {
                let schedule = (product.cloned().collect::<Vec<_>>(), count);
                if !overrides.contains(&schedule) {
                    overrides.push(schedule);
                }
            }
        }
        if !singles.is_empty() || (!seeds.is_empty() && !optional.is_empty()) {
            fallbacks.push((singles, seeds, optional));
        }
        if new_product {
            products.push(required);
        }
    }
    // GEN-6h.2: give each guard and each set of single-key changes
    // one turn per round. Neither a large domain nor a long disjunction
    // should consume every trial before the other gets a turn.
    let mut changes = products
        .iter()
        .chain(&individual)
        .map(|product| {
            // Multi-key seeds were already judged with their siblings supplied.
            let skip = usize::from(product.len() > 1);
            let values = product
                .iter()
                .enumerate()
                .flat_map(move |(slot, (_, _, values))| {
                    values.iter().skip(skip).map(move |value| (slot, value))
                });
            (option_seed(declaration.at, product), values)
        })
        .collect::<Vec<_>>();
    loop {
        let mut active = false;
        for (owner, condition, required, optional, arms) in &mut guards {
            if let Some(arm) = arms.next() {
                active = true;
                if !try_guard(
                    typer,
                    *owner,
                    required,
                    optional,
                    (condition, Some(&arm)),
                    &mut judge,
                ) {
                    return outcome;
                }
            }
        }
        for (seed, values) in &mut changes {
            if let Some((slot, value)) = values.next() {
                active = true;
                let previous = seed[slot].constant.take();
                supply_constant(&mut seed[slot], value.clone());
                if !judge(typer, seed) {
                    return outcome;
                }
                seed[slot].constant = previous;
            }
        }
        if !active {
            break;
        }
    }
    // GEN-6h.2: finish products that fit before spending trials on
    // incomplete calls. Large products still get the remaining budget.
    let (mut complete, large): (Vec<_>, Vec<_>) = joint_products
        .into_iter()
        .chain(products)
        .partition(|product| product_fits(product.iter(), product.len()));
    // A joint product can spend the entire budget. Try smaller products
    // first, counting fixed keys as one choice. These sizes already fit.
    complete.sort_by_cached_key(|product| {
        product
            .iter()
            .map(|(_, _, values)| values.len())
            .product::<usize>()
    });
    for product in complete {
        if !option_combinations(declaration.at, &product, product.len(), |inputs| {
            judge(typer, inputs)
        }) {
            return outcome;
        }
    }
    for (singles, mut seeds, optional) in fallbacks {
        for input in singles {
            if !judge(typer, &[input]) {
                return outcome;
            }
        }
        for (key, ty, values) in optional {
            for value in values {
                seeds.push(generic_input(declaration.at, key.clone(), ty, value));
                if !judge(typer, &seeds) {
                    return outcome;
                }
                seeds.pop();
            }
        }
    }
    for product in large {
        if !option_combinations(declaration.at, &product, product.len(), |inputs| {
            judge(typer, inputs)
        }) {
            return outcome;
        }
    }
    // GEN-6h.2: one candidate pair's omission combinations can consume
    // nearly every trial. Give pairs with complementary guards a turn
    // before enumerating those combinations.
    for (index, (right, extras)) in proposals.iter().enumerate() {
        for (left, inputs) in &proposals[..index] {
            if left != right
                && let Some(call) = joint_options(
                    (candidates[*left].2, inputs),
                    (candidates[*right].2, extras),
                )
                && !judge(typer, &call)
            {
                return outcome;
            }
        }
    }
    for (product, required_count) in overrides {
        if !option_combinations(declaration.at, &product, required_count, |inputs| {
            judge(typer, inputs)
        }) {
            return outcome;
        }
    }
    outcome
}

/// GEN-6e: an option key, its declared type and the values to try.
type OptionDomain<'a> = (Key, &'a Type, Vec<Constant>);

fn option_seed(at: Location, product: &[OptionDomain<'_>]) -> Vec<Given> {
    product
        .iter()
        .map(|(key, ty, values)| generic_input(at, key.clone(), ty, values[0].clone()))
        .collect()
}

/// GEN-3c, GEN-6h.2: a candidate can supply some options by equality.
struct EqualitySeed<'a> {
    required: Vec<OptionDomain<'a>>,
    fixed: Vec<OptionDomain<'a>>,
}

impl<'a> EqualitySeed<'a> {
    /// Vary shared keys together. A key required on just one side
    /// must take the value inferred by the other side.
    fn joint_product(&self, other: &Self) -> Option<Vec<OptionDomain<'a>>> {
        let mut product = Vec::new();
        for (owner, peer) in [(self, other), (other, self)] {
            let mut complementary = false;
            for option in &owner.required {
                if peer.required.contains(option) {
                    if !product.contains(option) {
                        product.push(option.clone());
                    }
                } else {
                    let fixed = peer
                        .fixed
                        .iter()
                        .find(|(key, ty, _)| *key == option.0 && *ty == option.1)?;
                    product.push(fixed.clone());
                    complementary = true;
                }
            }
            // If one required set contains the other, its product
            // already supplies all the keys.
            if !complementary {
                return None;
            }
        }
        Some(product)
    }
}

/// GEN-6f.3: the last choice for each optional key is omission.
fn choices(values: &[Constant], index: usize, required: usize) -> usize {
    values.len() + usize::from(index >= required)
}

/// Whether the entire product fits the GEN-6h trial budget.
fn product_fits<'a, 't: 'a>(
    product: impl Iterator<Item = &'a OptionDomain<'t>>,
    required: usize,
) -> bool {
    let mut size = 1usize;
    for (index, (_, _, values)) in product.enumerate() {
        size = size.saturating_mul(choices(values, index, required));
        if size == 0 || size > MAX_CONFIG_TRIALS {
            return false;
        }
    }
    true
}

/// GEN-6e.4, GEN-6h.2: the guard suggests complete calls. The normal
/// matcher still checks the whole guard and ranks every candidate.
/// `use<>` keeps the iterator independent of the reader it must call again.
fn guarded_options(
    typer: &Typer<'_>,
    operator: OperatorRef,
    (module, index, signature): Candidate<'_>,
    candidates: &[Candidate<'_>],
    required: &[OptionDomain<'_>],
    optional: &[OptionDomain<'_>],
    (condition, arm): (&SourceUse, Option<&[ArmTerm]>),
) -> Option<impl Iterator<Item = Vec<Given>> + use<>> {
    let program = typer.env.program;
    let candidate = &program.modules[module].declarations[index];
    let arguments = trial_arguments(&signature.generics, &vec![None; signature.generics.len()]);
    let mut proposal = arguments.clone();
    let context = DomainContext::new(typer, operator, signature, &arguments)?;
    let domains = if let Some(terms) = arm {
        terms
            .iter()
            .try_fold(context.all_any(), |domains, (term, positive)| {
                combine_domains(
                    Some(domains),
                    extract_domains(term, *positive, &context),
                    true,
                )
            })?
    } else {
        extract_domains(condition, true, &context)?
    };
    let mut inputs = Vec::new();
    let mut explicit = Vec::new();
    for (index, (key, ty, values)) in required.iter().chain(optional).enumerate() {
        let slot = key.generic_parameter(signature)?;
        let domain = &domains[slot];
        let fits = |value: &Constant| domain.matches(&Argument::Constant(value.clone()));
        let defaulted = index >= required.len();
        let default = if defaulted {
            generic_default(typer.env.program, candidate, &signature.generics[slot])
                .and_then(|node| context.constant_value(&node, Some(ty)))
        } else {
            None
        };
        let input = |value: &Constant| {
            generic_input(typer.env.declaration.at, key.clone(), ty, value.clone())
        };
        // GEN-6f.3, GEN-6h.2: omission uses each candidate's own default.
        // Also try the joint override unless all share the fitting value.
        let unrestricted = defaulted && values.iter().all(fits);
        if !unrestricted
            && let Some(value) = default.as_ref().filter(|v| fits(v))
            && !candidates.iter().all(|&(module, index, peer)| {
                let program = typer.env.program;
                let declaration = &program.modules[module].declarations[index];
                key.generic_parameter(peer)
                    .map(|slot| &peer.generics[slot])
                    .filter(|g| matches!(&g.kind, GenericKind::Value(other) if other == *ty))
                    .and_then(|g| generic_default(program, declaration, g))
                    .and_then(|node| context.constant_value(&node, Some(ty)))
                    .as_ref()
                    == Some(value)
            })
        {
            explicit.push(input(value));
        }
        let omitted = unrestricted || default.as_ref().is_some_and(fits);
        let chosen = if omitted {
            default.as_ref()
        } else {
            let value = values.iter().find(|value| fits(value))?;
            inputs.push(input(value));
            Some(value)
        };
        if let Some(value) = chosen {
            proposal[slot] = Argument::Constant(value.clone());
        }
    }
    // GEN-6h.2: only reject a proposal after all its overrides are
    // present. The matcher decides unknown guards and actual ties.
    let owner = (module, index);
    if arm.is_some()
        && super::in_scope(
            program,
            owner,
            signature,
            (&proposal, &[]),
            &typer.constants,
            |scope| super::declared_condition(scope, owner, (&proposal, &[]), condition, &[]),
        ) == Some(false)
    {
        return None;
    }
    let joint = (!explicit.is_empty()).then(|| {
        let mut trial = inputs.clone();
        trial.extend(explicit);
        trial
    });
    // GEN-6f.3, GEN-6h.2: a tie may require different defaults.
    // Try omission before overrides can displace it from the product.
    // The empty call was already judged, and the cache covers repeats.
    let base = (!inputs.is_empty()).then_some(inputs);
    Some(base.into_iter().chain(joint))
}

/// GEN-6f.3, GEN-6h.2: combine only options accepted by both
/// signatures. Keys absent from both proposals keep their own defaults.
fn joint_options(
    (left, inputs): (&Signature, &[Given]),
    (right, extras): (&Signature, &[Given]),
) -> Option<Vec<Given>> {
    for input in inputs {
        input.key.generic_parameter(right)?;
    }
    let mut call = inputs.to_vec();
    for extra in extras {
        extra.key.generic_parameter(left)?;
        if let Some(input) = inputs.iter().find(|input| input.key == extra.key) {
            if input != extra {
                return None;
            }
        } else {
            call.push(extra.clone());
        }
    }
    // Each original proposal was already judged.
    (call.len() > inputs.len() && call.len() > extras.len()).then_some(call)
}

/// GEN-6e.4: enumerate combinations without allocating the product.
/// The shared cache skips previously judged seeds and single changes.
fn option_combinations(
    at: Location,
    product: &[OptionDomain<'_>],
    required: usize,
    mut judge: impl FnMut(&[Given]) -> bool,
) -> bool {
    for mut trial in 0..MAX_CONFIG_TRIALS {
        let mut inputs = Vec::new();
        for (index, (key, ty, values)) in product.iter().enumerate() {
            let count = choices(values, index, required);
            if let Some(value) = values.get(trial % count) {
                inputs.push(generic_input(at, key.clone(), ty, value.clone()));
            }
            trial /= count;
        }
        if trial != 0 {
            break;
        }
        if !inputs.is_empty() && !judge(&inputs) {
            return false;
        }
    }
    true
}

/// GEN-6e: a synthetic generic option has a single constant reading.
fn generic_input(at: Location, key: Key, ty: &Type, value: Constant) -> Given {
    let mut input = Given::witness(
        key,
        Expr {
            kind: ExprKind::Unread,
            ty: ty.clone(),
            at,
            category: ValueCategory::Value,
            widened: false,
        },
    );
    supply_constant(&mut input, value);
    input
}

fn supply_constant(input: &mut Given, value: Constant) {
    let pair = (input.value.ty.clone(), value);
    input.constant = Some(std::sync::Arc::new(crate::program_tables::OptionReadings {
        fits: vec![pair.clone()],
        failed: Vec::new(),
        original: Some(pair),
        scope: None,
    }));
}

fn scalar_seed(ty: &Type) -> Option<Constant> {
    let seed = match ty {
        Type::Scalar(Scalar::I64) => Some(ConstantValue::Int(0)),
        Type::Scalar(Scalar::F64) => Some(ConstantValue::Float(0.0)),
        Type::Scalar(Scalar::Bool) => Some(ConstantValue::Bool(false)),
        Type::Scalar(Scalar::Str) => Some(ConstantValue::Str(String::new())),
        _ => None,
    };
    seed.map(|value| Constant {
        text: String::new(),
        value,
    })
}

/// GEN-6h: try constants from guards, including the shared member of
/// overlapping sets. A plain scalar also witnesses an unguarded option.
fn witness_constants(
    typer: &Typer,
    candidates: &[Candidate<'_>],
    key: &Key,
    ty: &Type,
) -> Vec<Constant> {
    let mut choices: Vec<_> = scalar_seed(ty).into_iter().collect();
    // GEN-6e.4: a bare Boolean guard has no literal to collect below.
    if matches!(ty, Type::Scalar(Scalar::Bool)) {
        choices.push(Constant {
            text: "true".into(),
            value: ConstantValue::Bool(true),
        });
    }
    let program = typer.env.program;
    for &(module, index, signature) in candidates {
        if key.generic_parameter(signature).is_none() {
            continue;
        }
        let Some(condition) =
            program.modules[module].declarations[index].written_condition(program)
        else {
            continue;
        };
        for node in condition.operations() {
            if let Ok(value) = typer.read_value(node.view(), Some(ty))
                && crate::constant::worked_out(&value)
                && !choices
                    .iter()
                    .any(|choice| choice.value.same(&value) == Some(true))
            {
                choices.push(Constant {
                    text: node.text().to_string(),
                    value,
                });
            }
        }
    }
    choices
}

fn admit_for_tie<'t>(
    typer: &mut Typer<'t>,
    operator: OperatorRef,
    candidates: &[Candidate<'t>],
    given: &[Given],
    wanted: &Wanted<'_>,
) -> (Vec<Chosen<'t>>, bool) {
    #[cfg(test)]
    ADMISSIONS.with(|admissions| admissions.set(admissions.get() + 1));
    typer.admitted(operator, candidates, given, wanted, None)
}

fn judge_witness<'t>(
    typer: &mut Typer<'t>,
    operator: OperatorRef,
    public: &Signature,
    candidates: &[Candidate<'t>],
    witness: &Witness<'_>,
    given: &[Given],
    ties: &mut Ties,
) -> CachedOutcome {
    let declaration = typer.env.declaration;
    let mark = typer.mark();
    if typer.missing_configuration(public, given, &declaration.name, declaration.at) {
        typer.take_back(mark, false);
        return CachedOutcome::MissingPublicConfiguration;
    }
    let mut found = vec![None; public.generics.len()];
    let supplied = public_inputs(public, given);
    from_place(public, witness.output, &supplied, &mut found);
    // What the witness says of the operator's parameters. The request below
    // keeps it only for an operator with an option or a default.
    let mut known = found.clone();
    typer.infer_operator_inputs(public, &mut known, &supplied);
    let request = typer.argument_output_requested(operator, public, found, given, false);
    if request.unfit.is_some() {
        typer.take_back(mark, false);
        return CachedOutcome::PublicUnfit;
    }
    let among = intersect_results(request.result_sets.into_iter());
    let place = request.place.as_ref().or(witness.output);
    let told = told_by_candidate(
        typer,
        (operator, public),
        candidates,
        (given, &supplied),
        &trial_request(&[], place, among.clone()),
        known,
    );
    let writings = witness_writings(typer.env.program, declaration, (public, &told), candidates);
    debug_assert!(
        told.probes + writings.len() <= MAX_WRITINGS,
        "GEN-6h.2: a witness asks the matcher for at most {MAX_WRITINGS} lists"
    );
    let mut first = None;
    let mut probed = told.selection;
    let mut mark = Some(mark);
    for said in &writings {
        let repeated = told.probes == 1 && said.iter().all(Option::is_none) && probed.is_some();
        let (selected, unknown, clean) = if repeated {
            let probe = probed.take().expect("the preliminary admission is present");
            // Still roll back the outer mark around `argument_output_requested`.
            let outer_clean = mark.take().is_none_or(|mark| typer.take_back(mark, false));
            (probe.selected, probe.unknown, probe.clean && outer_clean)
        } else {
            let wanted = trial_request(said, place, among.clone());
            let mark = mark.take().unwrap_or_else(|| typer.mark());
            let (selected, unknown) = admit_for_tie(typer, operator, candidates, given, &wanted);
            let clean = typer.take_back(mark, false);
            (selected, unknown, clean)
        };
        let outcome = if !clean || unknown {
            CachedOutcome::Unknown
        } else {
            surviving(typer, operator, public, witness, (given, said), selected)
        };
        if let CachedOutcome::Evaluated { valid, .. } = &outcome
            && valid.len() >= 2
        {
            for &at in valid {
                ties.entry(at)
                    .or_default()
                    .extend(valid.iter().copied().filter(|&other| other != at));
            }
            // Where every candidate ties, no other writing tells more.
            if valid.len() == candidates.len() {
                return outcome;
            }
        }
        let _ = first.get_or_insert(outcome);
    }
    // What blocks a pair under one writing says nothing of another, so the
    // search for options learns from a call with a single writing alone.
    first
        .filter(|_| writings.len() == 1)
        .unwrap_or(CachedOutcome::Unknown)
}

/// What a trial call for a tie that writes `said` asks of a candidate.
fn trial_request<'w>(
    said: &'w [Option<Argument>],
    place: Option<&'w Type>,
    among: Option<Vec<Type>>,
) -> Wanted<'w> {
    Wanted {
        named_spread: None,
        said: said.iter().any(Option::is_some).then_some(said),
        place,
        among,
        explicit_result: false,
        lifted: None,
        callback: None,
    }
}

/// The preliminary admission that learns omitted defaults, for a writing that
/// asks the same call again.
struct Probed<'t> {
    selected: Vec<Chosen<'t>>,
    unknown: bool,
    clean: bool,
}

/// What a witness says of the operator's parameters.
struct Told<'t> {
    /// One list of arguments for each way that the candidates take the call.
    arguments: Vec<Vec<Option<Argument>>>,
    /// The types of the inputs that the call leaves out.
    omitted: Vec<Type>,
    /// How many calls the matcher judged to tell this. They count toward
    /// [`MAX_WRITINGS`].
    probes: usize,
    /// The admission made to learn the defaults, for a writing that asks it again.
    selection: Option<Probed<'t>>,
}

/// GEN-6, GEN-8d: what the witness with the inputs `supplied` says of the
/// operator's parameters. `known` is what those inputs say. An input that the
/// call leaves out has the type of the default that the candidate takes, so
/// each candidate can say something else. `wanted` is the call that writes no
/// type argument.
fn told_by_candidate<'t>(
    typer: &mut Typer<'t>,
    (operator, public): (OperatorRef, &Signature),
    candidates: &[Candidate<'t>],
    (given, supplied): (&[Given], &[Option<&Type>]),
    wanted: &Wanted<'_>,
    known: Vec<Option<Argument>>,
) -> Told<'t> {
    let left_out: Vec<_> = (public.parameters.iter().zip(supplied))
        .map(|(parameter, supplied)| supplied.is_none() && parameter.pack.is_none())
        .collect();
    let by_name = (public.generics.iter()).any(|generic| named_alone(public, generic));
    let mut told = Told {
        arguments: Vec::new(),
        omitted: Vec::new(),
        probes: 0,
        selection: None,
    };
    if by_name && left_out.contains(&true) {
        // The matcher knows the types that a default or a `requires` settles.
        let mark = typer.mark();
        let (selected, unknown) = admit_for_tie(typer, operator, candidates, given, wanted);
        told.probes += 1;
        let clean = typer.take_back(mark, false);
        for &(module, index, signature) in candidates {
            let chosen = (selected.iter())
                .find(|chosen| (chosen.module, chosen.declaration) == (module, index));
            let taken = match chosen {
                Some(chosen) => chosen.signature().clone(),
                None => at_inputs(public, signature, supplied, wanted.place),
            };
            let mut inputs = supplied.to_vec();
            let mut applies = true;
            for (position, slot) in public.candidate_parameters(&taken).enumerate() {
                let Some(own) = slot.map(|slot| &taken.parameters[slot]) else {
                    continue;
                };
                if !left_out[position] {
                    continue;
                }
                applies &= own.has_default
                    || public.parameters[position].has_default
                    || matches!(own.ty, Type::Nullable(_));
                if whole(&own.ty) && !names_parameter(&own.ty) {
                    inputs[position] = Some(&own.ty);
                }
            }
            if !applies {
                continue;
            }
            let omitted = (inputs.iter().zip(&left_out))
                .filter_map(|(input, left_out)| input.filter(|_| *left_out).cloned());
            add_types(&mut told.omitted, omitted);
            let mut arguments = known.clone();
            typer.infer_operator_inputs(public, &mut arguments, &inputs);
            if !told.arguments.contains(&arguments) {
                told.arguments.push(arguments);
            }
        }
        told.selection = Some(Probed {
            selected,
            unknown,
            clean,
        });
    }
    if told.arguments.is_empty() {
        told.arguments.push(known);
    }
    told
}

/// The candidate `signature` with what the inputs `supplied` to the operator
/// `public`, and the type `output` of the result, say of its parameters.
fn at_inputs(
    public: &Signature,
    signature: &Signature,
    supplied: &[Option<&Type>],
    output: Option<&Type>,
) -> Signature {
    let mut found = vec![None; signature.generics.len()];
    if let (Some(result), Some(output)) = (&signature.result, output) {
        infer(result, output, &signature.generics, &mut found);
    }
    for (slot, supplied) in public.candidate_parameters(signature).zip(supplied) {
        if let (Some(slot), Some(supplied)) = (slot, supplied) {
            let pattern = &signature.parameters[slot].ty;
            infer(pattern, supplied, &signature.generics, &mut found);
        }
    }
    let arguments = trial_arguments(&signature.generics, &found);
    in_instance(
        signature,
        &ordinary_arguments(&signature.generics, &arguments),
    )
}

/// Each type and the types inside it that name no parameter, outer ones first.
fn parts_of(types: &[Type]) -> Vec<Type> {
    // `any_part` takes a closure that changes nothing, so a cell holds the list.
    let parts = std::cell::RefCell::new(Vec::new());
    for ty in types {
        ty.any_part(
            &|part| {
                if whole(part) && !names_parameter(part) {
                    add_types(&mut parts.borrow_mut(), [part.clone()]);
                }
                false
            },
            &|_| false,
        );
    }
    parts.into_inner()
}

/// The type arguments that a witness writes, each list one call. Most
/// operators have one, which writes nothing. `told` is what the witness says
/// of the operator's parameters.
///
/// GEN-6, GEN-8d: only what a call writes says a type parameter that the
/// candidates take by its name. The first list has the operator's own, as a
/// generic caller writes it, which admits the candidates that take every type.
/// The others have the types that the conditions of the candidates and of the
/// operator name, parts of supplied types when the operator's condition reads
/// a parameter, and the common scalars: two candidates with
/// `requires U == F<true>` tie for `pick<F<true>>(1)`, and two candidates with
/// `requires L in {tuple<T, i64>, tuple<str, T>}` tie for `T = str` and `T = i64`.
/// Only a parameter read by a candidate's or the operator's condition, or left
/// open by some defaults and settled by others, takes concrete types. Another
/// keeps the operator's own, so it uses up none of the [`MAX_WRITINGS`] lists.
/// `told` also completes a type that the operator's condition names: the
/// `list<T>` of `U in {T, list<T>}` is a `list<i64>` for an `i64`.
///
/// A default can leave a parameter to its name for one candidate, and give it
/// for another: `U` of `T in {i64, list<U>}`, with an `i64` and a `list<bool>`.
/// The operator's own keeps out the second, so the parameter takes types too,
/// and those inside the defaults' types are among them.
fn witness_writings(
    program: &Program,
    declaration: &Declaration,
    (public, told): (&Signature, &Told<'_>),
    candidates: &[Candidate<'_>],
) -> Vec<Vec<Option<Argument>>> {
    // How many of the lists in `told` leave each parameter to its name.
    let mut left = vec![0; public.generics.len()];
    for known in &told.arguments {
        for (index, _) in taken_by_name_with(program, declaration, public, known) {
            left[index] += 1;
        }
    }
    let by_name: Vec<_> = (public.generics.iter().enumerate())
        .filter(|(index, _)| left[*index] > 0)
        .collect();
    let for_some = |index: usize| left[index] < told.arguments.len();
    let mut symbolic = vec![None; public.generics.len()];
    for (index, generic) in &by_name {
        symbolic[*index] = Some(symbolic_argument(generic));
    }
    if by_name.is_empty() || candidates.len() < 2 {
        return vec![symbolic];
    }
    let mut read = BTreeSet::new();
    let mut types = Vec::new();
    for &(module, index, signature) in candidates {
        let candidate = &program.modules[module].declarations[index];
        if let Some(condition) = candidate.written_condition(program) {
            let reads: Vec<_> = condition.generic_reads(program).collect();
            let named = (signature.generics.iter())
                .filter(|generic| reads.contains(&generic.at))
                .map(|generic| generic.name.as_str());
            read.extend(named);
        }
        add_types(&mut types, guard_types(program, candidate, &[]));
    }
    let operator_reads: Vec<_> = declaration
        .written_condition(program)
        .map(|condition| condition.generic_reads(program).collect())
        .unwrap_or_default();
    // Without a condition on it, the operator's own parameter tells all there is.
    let constrained: Vec<_> = (by_name.iter())
        .filter(|(index, generic)| {
            read.contains(generic.name.as_str())
                || operator_reads.contains(&generic.at)
                || for_some(*index)
        })
        .map(|(index, _)| *index)
        .collect();
    if constrained.is_empty() {
        return vec![symbolic];
    }
    let reads_operator = constrained
        .iter()
        .any(|index| operator_reads.contains(&public.generics[*index].at));
    for known in &told.arguments {
        let given: Vec<_> = (public.generics.iter().zip(known))
            .filter_map(|(generic, input)| Some((generic.at, input.as_ref()?)))
            .collect();
        add_types(&mut types, guard_types(program, declaration, &given));
        if reads_operator {
            let input_types: Vec<_> = known
                .iter()
                .filter_map(|argument| match argument.as_ref()? {
                    Argument::Type(ty) => Some(ty.clone()),
                    _ => None,
                })
                .collect();
            add_types(&mut types, parts_of(&input_types));
        }
    }
    if constrained.iter().any(|index| for_some(*index)) {
        add_types(&mut types, parts_of(&told.omitted));
    }
    add_types(&mut types, WITNESS_SCALARS.map(Type::Scalar));
    bounded_writings(symbolic, &constrained, &types, MAX_WRITINGS - told.probes)
}

/// The list `symbolic`, and then it with each combination of `types` at the
/// positions `constrained`: at most `limit` lists in all.
fn bounded_writings(
    symbolic: Vec<Option<Argument>>,
    constrained: &[usize],
    types: &[Type],
    limit: usize,
) -> Vec<Vec<Option<Argument>>> {
    let mut lists = vec![symbolic.clone()];
    for &index in constrained {
        lists = (lists.iter())
            .flat_map(|list| {
                types.iter().map(move |ty| {
                    let mut list = list.clone();
                    list[index] = Some(Argument::Type(ty.clone()));
                    list
                })
            })
            .take(limit - 1)
            .collect();
    }
    let mut writings = vec![symbolic];
    writings.extend(lists);
    writings
}

/// The candidates of `selected` that the operator's own `requires` leaves for
/// a witness that writes `said`.
fn surviving<'t>(
    typer: &mut Typer<'t>,
    operator: OperatorRef,
    public: &Signature,
    witness: &Witness<'_>,
    (given, said): (&[Given], &[Option<Argument>]),
    mut selected: Vec<Chosen<'t>>,
) -> CachedOutcome {
    let ids = |selected: &[Chosen<'_>]| {
        (selected.iter())
            .map(|chosen| (chosen.module, chosen.declaration))
            .collect::<Vec<_>>()
    };
    let admitted = ids(&selected);
    let required = typer.env.declaration.requirement(typer.env.program);
    if selected.len() >= 2 && required.is_some() {
        let supplied = public_inputs(public, given);
        selected.retain(|candidate| {
            let asked = (&supplied[..], witness.output, said);
            public_requirement_holds(typer, operator, public, asked, candidate)
        });
    }
    let valid = if selected.len() < 2 {
        Vec::new()
    } else {
        ids(&selected)
    };
    CachedOutcome::Evaluated { admitted, valid }
}

/// An omitted argument takes the instantiated type of the admitted
/// candidate's default, which can differ across the same call (GEN-6).
fn public_requirement_holds(
    typer: &mut Typer<'_>,
    operator: OperatorRef,
    public: &Signature,
    (supplied, expected, said): (&[Option<&Type>], Option<&Type>, &[Option<Argument>]),
    candidate: &Chosen<'_>,
) -> bool {
    let signature = candidate.signature();
    let supplied: Vec<_> = public
        .candidate_parameters(signature)
        .zip(supplied)
        .map(|(slot, supplied)| {
            supplied.or_else(|| slot.map(|slot| &signature.parameters[slot].ty))
        })
        .collect();
    // A type that the witness writes is the operator's. Its own parameter,
    // written by a generic caller, leaves the type to the choices below.
    let own: Vec<_> = public.generics.iter().map(|generic| generic.at).collect();
    let mut found: Vec<_> = (said.iter().cloned())
        .map(|said| said.filter(|said| !argument_mentions(said, &own)))
        .collect();
    from_place(public, expected, &supplied, &mut found);
    let Some(arguments) = typer.public_witness_arguments(operator, public, found, &supplied) else {
        return false;
    };
    // GEN-10: a tuple-captured pack is a sequence, as at a call.
    let (mut arguments, packs) = typer.public_packs(public, arguments);
    let mut budget = 256;
    let public = (public, &packs[..]);
    public_witness_requires_holds(typer, operator, public, &mut arguments, &mut budget)
}

/// Evaluate the operator's `requires` for a declaration witness, resolving any
/// public generic parameters constrained only by that `requires` clause.
/// `packs` are the operator's tuple-captured type packs (GEN-10).
fn public_witness_requires_holds(
    typer: &mut Typer<'_>,
    operator: OperatorRef,
    (public, packs): (&Signature, &[TypePackArgument]),
    arguments: &mut [Argument],
    budget: &mut usize,
) -> bool {
    let mark = typer.mark();
    let outcome = typer.requires_told_with_options(
        (operator.module, operator.declaration),
        (arguments, packs),
        (&[], &[]),
        &[],
        None,
        None,
    );
    let kept = typer.take_back(mark, false);
    if !kept {
        return false;
    }
    let Some((_, held, unvalued)) = outcome else {
        return true;
    };
    match held {
        Some(true) => return true,
        Some(false) => return false,
        None => {}
    }
    // GEN-6: an unresolved generic `bool` parameter sets `unvalued` on bare
    // `B` or `!B`. Only stop when no unresolved generic can be supplied.
    let condition = typer.env.program.modules[operator.module].declarations[operator.declaration]
        .requirement(typer.env.program)
        .expect("the tested requirement");
    let Some((index, choices)) =
        next_witness_generic_choices(typer, operator, public, &condition, arguments)
    else {
        let _ = unvalued;
        return false;
    };
    for choice in choices {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let previous = std::mem::replace(&mut arguments[index], choice);
        if public_witness_requires_holds(typer, operator, (public, packs), arguments, budget) {
            return true;
        }
        arguments[index] = previous;
    }
    false
}

fn is_unresolved_generic(generic: &GenericParameter, argument: &Argument) -> bool {
    match (&generic.kind, argument) {
        (GenericKind::Plain | GenericKind::Type, Argument::Type(Type::Unknown | Type::Hole)) => {
            true
        }
        (GenericKind::Value(_), Argument::Constant(constant)) => {
            matches!(constant.value, ConstantValue::Unknown)
        }
        _ => false,
    }
}

fn argument_mentions(argument: &Argument, targets: &[Location]) -> bool {
    match argument {
        Argument::Type(ty) => mentions(ty, targets),
        Argument::Constant(constant) => constant.value.names_one_of(targets),
        Argument::NoResult => false,
    }
}

#[derive(Clone)]
enum DomainValues {
    /// Unconstrained except for excluded values, optional category filter,
    /// and explicit candidate hints preserved across disjunctions.
    Any {
        category: Option<NamedKind>,
        excluded_categories: Vec<NamedKind>,
        excluded: Vec<Argument>,
        hints: Vec<Argument>,
    },
    /// Finite set of admitted bindings, independent of member declaration order.
    Only(Vec<Argument>),
}

impl DomainValues {
    fn any() -> Self {
        Self::Any {
            category: None,
            excluded_categories: Vec::new(),
            excluded: Vec::new(),
            hints: Vec::new(),
        }
    }

    fn only(values: Vec<Argument>) -> Self {
        let mut unique = Vec::new();
        for value in values {
            if !unique.contains(&value) {
                unique.push(value);
            }
        }
        Self::Only(unique)
    }

    fn with_category(kind: NamedKind) -> Self {
        Self::Any {
            category: Some(kind),
            excluded_categories: Vec::new(),
            excluded: Vec::new(),
            hints: Vec::new(),
        }
    }

    fn exclude_category(kind: NamedKind) -> Self {
        Self::Any {
            category: None,
            excluded_categories: vec![kind],
            excluded: Vec::new(),
            hints: Vec::new(),
        }
    }

    fn exclude(value: Argument) -> Self {
        Self::Any {
            category: None,
            excluded_categories: Vec::new(),
            excluded: vec![value],
            hints: Vec::new(),
        }
    }

    fn is_empty(&self) -> bool {
        matches!(self, Self::Only(values) if values.is_empty())
    }

    fn matches(&self, argument: &Argument) -> bool {
        match self {
            Self::Only(values) => values.contains(argument),
            Self::Any {
                category,
                excluded_categories,
                excluded,
                ..
            } => {
                if excluded.contains(argument) {
                    return false;
                }
                if let Some(want) = category
                    && !matches!(argument, Argument::Type(Type::Named { kind, .. }) if kind == want)
                {
                    return false;
                }
                if !excluded_categories.is_empty()
                    && let Argument::Type(Type::Named { kind, .. }) = argument
                    && excluded_categories.contains(kind)
                {
                    return false;
                }
                true
            }
        }
    }

    fn merge_unique(into: &mut Vec<Argument>, from: impl IntoIterator<Item = Argument>) {
        for item in from {
            if !into.contains(&item) {
                into.push(item);
            }
        }
    }

    fn intersect(self, other: Self) -> Self {
        match (self, other) {
            (Self::Only(left), Self::Only(right)) => Self::only(
                left.into_iter()
                    .filter(|item| right.contains(item))
                    .collect(),
            ),
            (Self::Only(values), filter @ Self::Any { .. })
            | (filter @ Self::Any { .. }, Self::Only(values)) => Self::only(
                values
                    .into_iter()
                    .filter(|item| filter.matches(item))
                    .collect(),
            ),
            (
                Self::Any {
                    category: c1,
                    excluded_categories: mut ec1,
                    excluded: mut ex1,
                    hints: h1,
                },
                Self::Any {
                    category: c2,
                    excluded_categories: ec2,
                    excluded: ex2,
                    hints: h2,
                },
            ) => {
                let category = match (c1, c2) {
                    (Some(a), Some(b)) if a != b => return Self::Only(Vec::new()),
                    (Some(a), _) | (_, Some(a)) => Some(a),
                    (None, None) => None,
                };
                for kind in ec2 {
                    if !ec1.contains(&kind) {
                        ec1.push(kind);
                    }
                }
                if category.is_some_and(|want| ec1.contains(&want)) {
                    return Self::Only(Vec::new());
                }
                Self::merge_unique(&mut ex1, ex2);
                let mut combined_hints = Vec::new();
                Self::merge_unique(&mut combined_hints, h1.into_iter().chain(h2));
                let mut result = Self::Any {
                    category,
                    excluded_categories: ec1,
                    excluded: ex1,
                    hints: Vec::new(),
                };
                let filtered_hints: Vec<_> = combined_hints
                    .into_iter()
                    .filter(|hint| result.matches(hint))
                    .collect();
                if let Self::Any { hints, .. } = &mut result {
                    *hints = filtered_hints;
                }
                result
            }
        }
    }

    fn union(self, other: Self) -> Self {
        match (self, other) {
            (Self::Only(mut left), Self::Only(right)) => {
                Self::merge_unique(&mut left, right);
                Self::Only(left)
            }
            (
                Self::Any {
                    category: c1,
                    excluded_categories: ec1,
                    excluded: ex1,
                    hints: mut h1,
                },
                Self::Any {
                    category: c2,
                    excluded_categories: ec2,
                    excluded: ex2,
                    hints: h2,
                },
            ) => {
                Self::merge_unique(&mut h1, h2);
                let mut result = Self::Any {
                    category: (c1 == c2).then_some(c1).flatten(),
                    excluded_categories: ec1.into_iter().filter(|k| ec2.contains(k)).collect(),
                    excluded: ex1.into_iter().filter(|x| ex2.contains(x)).collect(),
                    hints: Vec::new(),
                };
                let filtered_hints: Vec<_> =
                    h1.into_iter().filter(|hint| result.matches(hint)).collect();
                if let Self::Any { hints, .. } = &mut result {
                    *hints = filtered_hints;
                }
                result
            }
            (
                Self::Only(values),
                Self::Any {
                    category,
                    excluded_categories,
                    excluded,
                    mut hints,
                },
            )
            | (
                Self::Any {
                    category,
                    excluded_categories,
                    excluded,
                    mut hints,
                },
                Self::Only(values),
            ) => {
                let category = category.filter(|want| {
                    values.iter().all(|item| {
                        matches!(item, Argument::Type(Type::Named { kind, .. }) if kind == want)
                    })
                });
                let excluded_categories: Vec<_> = excluded_categories
                    .into_iter()
                    .filter(|excluded_kind| {
                        !values.iter().any(|item| {
                            matches!(item, Argument::Type(Type::Named { kind, .. }) if kind == excluded_kind)
                        })
                    })
                    .collect();
                let excluded: Vec<_> = excluded
                    .into_iter()
                    .filter(|item| !values.contains(item))
                    .collect();
                Self::merge_unique(&mut hints, values);
                let mut result = Self::Any {
                    category,
                    excluded_categories,
                    excluded,
                    hints: Vec::new(),
                };
                let filtered_hints: Vec<_> = hints
                    .into_iter()
                    .filter(|hint| result.matches(hint))
                    .collect();
                if let Self::Any { hints, .. } = &mut result {
                    *hints = filtered_hints;
                }
                result
            }
        }
    }
}

struct DomainContext<'a> {
    typer: &'a Typer<'a>,
    operator: OperatorRef,
    public: &'a Signature,
    arguments: &'a [Argument],
    resolved_map: Vec<(Location, &'a Argument)>,
    unresolved_locs: Vec<Location>,
}

impl<'a> DomainContext<'a> {
    fn new(
        typer: &'a Typer<'a>,
        operator: OperatorRef,
        public: &'a Signature,
        arguments: &'a [Argument],
    ) -> Option<Self> {
        let unresolved_locs: Vec<Location> = public
            .generics
            .iter()
            .zip(arguments)
            .filter(|(generic, argument)| is_unresolved_generic(generic, argument))
            .map(|(generic, _)| generic.at)
            .collect();
        if unresolved_locs.is_empty() {
            return None;
        }
        let resolved_map: Vec<(Location, &Argument)> = public
            .generics
            .iter()
            .zip(arguments)
            .filter(|(generic, argument)| {
                !matches!(generic.kind, GenericKind::Pack { .. })
                    && !is_unresolved_generic(generic, argument)
            })
            .map(|(generic, argument)| (generic.at, argument))
            .collect();
        Some(Self {
            typer,
            operator,
            public,
            arguments,
            resolved_map,
            unresolved_locs,
        })
    }

    fn generic_index(&self, node: &SourceUse) -> Option<usize> {
        let Binding::Local { at, .. } =
            node.direct().then(|| self.typer.binding(node)).flatten()?
        else {
            return None;
        };
        self.public
            .generics
            .iter()
            .position(|generic| generic.at == *at)
    }

    fn unresolved_type_at(&self, at: Location) -> Option<usize> {
        self.public
            .generics
            .iter()
            .enumerate()
            .find_map(|(index, generic)| {
                (generic.at == at
                    && matches!(generic.kind, GenericKind::Plain | GenericKind::Type)
                    && is_unresolved_generic(generic, &self.arguments[index]))
                .then_some(index)
            })
    }

    fn unresolved_type_node(&self, node: &SourceUse) -> Option<usize> {
        self.generic_index(node).filter(|&index| {
            matches!(
                self.public.generics[index].kind,
                GenericKind::Plain | GenericKind::Type
            ) && is_unresolved_generic(&self.public.generics[index], &self.arguments[index])
        })
    }

    fn unresolved_value_node(&self, node: &SourceUse) -> Option<usize> {
        self.generic_index(node).filter(|&index| {
            matches!(self.public.generics[index].kind, GenericKind::Value(_))
                && is_unresolved_generic(&self.public.generics[index], &self.arguments[index])
        })
    }

    fn written_type(&self, node: &SourceUse) -> Option<Type> {
        if let Some(index) = self.generic_index(node) {
            return match &self.arguments[index] {
                Argument::Type(ty) if !matches!(ty, Type::Unknown | Type::Hole) => Some(ty.clone()),
                Argument::Type(Type::Unknown | Type::Hole) => Some(Type::Parameter {
                    name: self.public.generics[index].name.clone(),
                    at: self.public.generics[index].at,
                }),
                _ => None,
            };
        }
        let read = self.typer.env.program.written_of(node.owner, node.used)?;
        let ty = substitute_within(&read.ty, &self.resolved_map);
        (!matches!(ty, Type::Unknown | Type::Hole)).then_some(ty)
    }

    fn constant_value(&self, node: &SourceUse, expected: Option<&Type>) -> Option<Constant> {
        let constant = if let Some(other) = self.generic_index(node)
            && !is_unresolved_generic(&self.public.generics[other], &self.arguments[other])
            && let Argument::Constant(constant) = &self.arguments[other]
        {
            constant.clone()
        } else if let Ok(value) = self.typer.read_value(node.view(), expected) {
            Constant {
                text: node.text().trim().to_string(),
                value,
            }
        } else {
            return None;
        };
        (!matches!(constant.value, ConstantValue::Unknown)
            && !constant.value.names_one_of(&self.unresolved_locs))
        .then_some(constant)
    }

    fn constant_choice(&self, index: usize, node: &SourceUse) -> Option<Argument> {
        let GenericKind::Value(value_ty) = &self.public.generics[index].kind else {
            return None;
        };
        let expected_ty = substitute_within(value_ty, &self.resolved_map);
        if mentions(&expected_ty, &self.unresolved_locs) {
            return None;
        }
        self.constant_value(node, Some(&expected_ty))
            .map(Argument::Constant)
    }

    fn all_any(&self) -> Vec<DomainValues> {
        vec![DomainValues::any(); self.public.generics.len()]
    }

    fn visible_named_types(&self, want: Option<NamedKind>) -> Vec<Argument> {
        #[cfg(test)]
        NAMED_LOOKUP.set(true);
        let mut results = Vec::new();
        let mut push_type = |ty: Type| {
            let arg = Argument::Type(ty);
            if !argument_mentions(&arg, &self.unresolved_locs) && !results.contains(&arg) {
                results.push(arg);
            }
        };
        for argument in self.arguments {
            if let Argument::Type(ty @ Type::Named { kind, .. }) = argument
                && want.is_none_or(|want| *kind == want)
            {
                push_type(ty.clone());
            }
        }
        let program = self.typer.env.program;
        let scope = self.typer.env.test_candidates;
        let named = visible_named_declarations(program, self.operator, scope);
        for (module, declaration, kind) in named {
            if want.is_none_or(|want| want == kind) {
                push_type(Type::Named {
                    widths: None,
                    name: program.modules[module].declarations[declaration]
                        .name
                        .clone(),
                    module,
                    declaration,
                    arguments: Vec::new(),
                    kind,
                });
            }
        }
        results
    }
}

/// Extract per-generic witness domains from `condition` under De Morgan polarity.
/// Returns `None` if a branch is contradictory (an empty finite domain).
fn extract_domains(
    node: &SourceUse,
    positive: bool,
    ctx: &DomainContext<'_>,
) -> Option<Vec<DomainValues>> {
    let node = &node.ungrouped();
    match node.predicate() {
        Some(Predicate::Not) => node.operand(Operand::Sole).map_or_else(
            || Some(ctx.all_any()),
            |inner| extract_domains(&inner, !positive, ctx),
        ),
        Some(Predicate::And | Predicate::Or) => {
            let Some((left, right)) = node.predicate_pair() else {
                return Some(ctx.all_any());
            };
            let is_conjunction = (node.predicate() == Some(Predicate::And)) == positive;
            let left_domains = extract_domains(&left, positive, ctx);
            let right_domains = extract_domains(&right, positive, ctx);
            combine_domains(left_domains, right_domains, is_conjunction)
        }
        None if matches!(node.term(), Term::Ref(_)) => {
            let mut domains = ctx.all_any();
            if let Some(index) = ctx.unresolved_value_node(node)
                && matches!(
                    ctx.public.generics[index].kind,
                    GenericKind::Value(Type::Scalar(Scalar::Bool))
                )
            {
                domains[index] = DomainValues::only(vec![Argument::Constant(Constant {
                    text: positive.to_string(),
                    value: ConstantValue::Bool(positive),
                })]);
            }
            Some(domains)
        }
        Some(Predicate::Equal | Predicate::NotEqual | Predicate::Membership | Predicate::Is) => {
            extract_relation_domains(node, positive, ctx)
        }
        _ => Some(ctx.all_any()),
    }
}

fn combine_domains(
    left: Option<Vec<DomainValues>>,
    right: Option<Vec<DomainValues>>,
    is_conjunction: bool,
) -> Option<Vec<DomainValues>> {
    match (left, right, is_conjunction) {
        (None, _, true) | (_, None, true) => None,
        (Some(left), Some(right), true) => {
            let combined: Vec<_> = left
                .into_iter()
                .zip(right)
                .map(|(a, b)| a.intersect(b))
                .collect();
            combined.iter().all(|d| !d.is_empty()).then_some(combined)
        }
        (None, other, false) | (other, None, false) => other,
        (Some(left), Some(right), false) => Some(
            left.into_iter()
                .zip(right)
                .map(|(a, b)| a.union(b))
                .collect(),
        ),
    }
}

fn extract_relation_domains(
    relation: &SourceUse,
    positive: bool,
    ctx: &DomainContext<'_>,
) -> Option<Vec<DomainValues>> {
    let Some((ref left, ref right)) = relation.predicate_pair() else {
        return Some(ctx.all_any());
    };
    let mut domains = ctx.all_any();

    if matches!(
        relation.predicate(),
        Some(Predicate::Equal | Predicate::NotEqual)
    ) {
        let eq = positive == (relation.predicate() == Some(Predicate::Equal));
        if let (Some(left_ty), Some(right_ty)) = (ctx.written_type(left), ctx.written_type(right)) {
            return extract_type_equality_domains(&left_ty, &right_ty, eq, ctx);
        }
        let mut resolved_constant = false;
        for (param_node, value_node) in [(left, right), (right, left)] {
            if let Some(index) = ctx.unresolved_value_node(param_node)
                && let Some(constant) = ctx.constant_choice(index, value_node)
            {
                let next = if eq {
                    DomainValues::only(vec![constant])
                } else {
                    DomainValues::exclude(constant)
                };
                domains[index] = domains[index].clone().intersect(next);
                resolved_constant = true;
            }
        }
        if !resolved_constant
            && ctx.unresolved_value_node(left).is_none()
            && ctx.unresolved_value_node(right).is_none()
            && let (Some(left_val), Some(right_val)) = (
                ctx.constant_value(left, None),
                ctx.constant_value(right, None),
            )
            // OPS-12: the call matcher asks the candidate that decides these.
            && !crate::constant::compares_in_scope(ctx.typer.env.program, &left_val.value)
            && let Some(same) = left_val.value.equals(&right_val.value)
            && same != eq
        {
            return None;
        }
    } else if relation.predicate() == Some(Predicate::Membership) {
        if right.view().aggregate() == Some(Aggregate::Braces) {
            if let Some(left_ty) = ctx.written_type(left) {
                return extract_type_set_domains(&left_ty, right, positive, ctx);
            }
            if let Some(index) = ctx.unresolved_value_node(left) {
                let mut members = Vec::new();
                let mut complete = true;
                for member in right.parts() {
                    if let Some(constant) = ctx.constant_choice(index, &member) {
                        members.push(constant);
                    } else {
                        complete = false;
                    }
                }
                if positive && complete {
                    domains[index] = domains[index]
                        .clone()
                        .intersect(DomainValues::only(members));
                } else if !positive {
                    for constant in members {
                        domains[index] = domains[index]
                            .clone()
                            .intersect(DomainValues::exclude(constant));
                    }
                }
            }
        } else if let Term::Atom(Literal::Category(category)) = right.term()
            && let Some(index) = ctx.unresolved_type_node(left)
        {
            // GEN-3: these domains only choose witnesses, which the call
            // matcher then checks. `NamedKind::Struct` holds both struct
            // categories, so either stands for all structs when it must
            // hold, and excludes none when it must not.
            let next = match (category.as_ref() == "enum", positive) {
                (true, true) => Some(DomainValues::with_category(NamedKind::Enum)),
                (true, false) => Some(DomainValues::exclude_category(NamedKind::Enum)),
                (false, true) => Some(DomainValues::with_category(NamedKind::Struct)),
                (false, false) => None,
            };
            if let Some(next) = next {
                domains[index] = domains[index].clone().intersect(next);
            }
        }
    }

    domains.iter().all(|d| !d.is_empty()).then_some(domains)
}

fn extract_type_equality_domains(
    left_ty: &Type,
    right_ty: &Type,
    eq: bool,
    ctx: &DomainContext<'_>,
) -> Option<Vec<DomainValues>> {
    if let Some(same) = same_type(left_ty, right_ty) {
        return (same == eq).then(|| ctx.all_any());
    }
    let mut domains = ctx.all_any();
    if eq {
        for (pattern, concrete) in [(left_ty, right_ty), (right_ty, left_ty)] {
            if mentions(pattern, &ctx.unresolved_locs) && !mentions(concrete, &ctx.unresolved_locs)
            {
                let mut trial = vec![None; ctx.public.generics.len()];
                infer(pattern, concrete, &ctx.public.generics, &mut trial);
                for (index, found) in trial.into_iter().enumerate() {
                    if is_unresolved_generic(&ctx.public.generics[index], &ctx.arguments[index])
                        && let Some(arg) = found
                        && !argument_mentions(&arg, &ctx.unresolved_locs)
                    {
                        domains[index] = domains[index]
                            .clone()
                            .intersect(DomainValues::only(vec![arg]));
                    }
                }
            }
        }
    } else {
        for (param_ty, concrete) in [(left_ty, right_ty), (right_ty, left_ty)] {
            if let Type::Parameter { at, .. } = param_ty
                && let Some(index) = ctx.unresolved_type_at(*at)
                && !mentions(concrete, &ctx.unresolved_locs)
            {
                domains[index] = domains[index]
                    .clone()
                    .intersect(DomainValues::exclude(Argument::Type(concrete.clone())));
            }
        }
    }
    domains.iter().all(|d| !d.is_empty()).then_some(domains)
}

fn extract_type_set_domains(
    left_ty: &Type,
    set: &SourceUse,
    positive: bool,
    ctx: &DomainContext<'_>,
) -> Option<Vec<DomainValues>> {
    let mut acc: Option<Vec<DomainValues>> = if positive { None } else { Some(ctx.all_any()) };
    for member in set.parts() {
        let branch = match ctx.written_type(&member) {
            Some(member_ty) => extract_type_equality_domains(left_ty, &member_ty, positive, ctx),
            None => Some(ctx.all_any()),
        };
        acc = combine_domains(acc, branch, !positive);
    }
    acc
}

/// Collect candidate bindings for one unresolved public generic parameter from
/// the operator's `requires` clause, intersecting finite bounds independently of order.
fn next_witness_generic_choices(
    typer: &Typer<'_>,
    operator: OperatorRef,
    public: &Signature,
    condition: &SourceUse,
    arguments: &[Argument],
) -> Option<(usize, Vec<Argument>)> {
    let ctx = DomainContext::new(typer, operator, public, arguments)?;
    let domains = extract_domains(condition, true, &ctx)?;

    // Prefer unresolved generics with the smallest non-empty finite or category domain
    // before falling back to unconstrained type/value guesses.
    let mut best_finite: Option<(usize, Vec<Argument>)> = None;
    for (index, (generic, domain)) in public.generics.iter().zip(&domains).enumerate() {
        if !is_unresolved_generic(generic, &arguments[index]) {
            continue;
        }
        let choices = match domain {
            DomainValues::Only(values) => values.clone(),
            DomainValues::Any {
                category: Some(want),
                hints,
                ..
            } => {
                let mut combined: Vec<_> = hints
                    .iter()
                    .filter(|arg| domain.matches(arg))
                    .cloned()
                    .collect();
                for arg in ctx.visible_named_types(Some(*want)) {
                    if domain.matches(&arg) && !combined.contains(&arg) {
                        combined.push(arg);
                    }
                }
                combined
            }
            DomainValues::Any { category: None, .. } => continue,
        };
        if choices.is_empty() {
            return None;
        }
        if best_finite
            .as_ref()
            .is_none_or(|(_, current)| choices.len() < current.len())
        {
            best_finite = Some((index, choices));
        }
    }
    if best_finite.is_some() {
        return best_finite;
    }

    let mut fallback: Option<(usize, Vec<Argument>, bool)> = None;
    for (index, (generic, domain)) in public.generics.iter().zip(&domains).enumerate() {
        if !is_unresolved_generic(generic, &arguments[index]) {
            continue;
        }
        let mut pool = Vec::new();
        let has_hints = match domain {
            DomainValues::Any { hints, .. } => {
                pool.extend(hints.iter().cloned());
                !hints.is_empty()
            }
            DomainValues::Only(_) => false,
        };
        match &generic.kind {
            GenericKind::Plain | GenericKind::Type => {
                for scalar in WITNESS_SCALARS {
                    DomainValues::merge_unique(&mut pool, [Argument::Type(Type::Scalar(scalar))]);
                }
                for arg in arguments {
                    if let Argument::Type(ty) = arg
                        && !matches!(ty, Type::Unknown | Type::Hole)
                        && !argument_mentions(arg, &ctx.unresolved_locs)
                    {
                        DomainValues::merge_unique(&mut pool, [Argument::Type(ty.clone())]);
                    }
                }
                DomainValues::merge_unique(&mut pool, ctx.visible_named_types(None));
            }
            GenericKind::Value(Type::Scalar(Scalar::Bool)) => {
                DomainValues::merge_unique(
                    &mut pool,
                    [true, false].into_iter().map(|value| {
                        Argument::Constant(Constant {
                            text: value.to_string(),
                            value: ConstantValue::Bool(value),
                        })
                    }),
                );
            }
            GenericKind::Value(Type::Scalar(Scalar::I64)) => {
                let ints = (0_i64..)
                    .map(|value| {
                        Argument::Constant(Constant {
                            text: value.to_string(),
                            value: ConstantValue::Int(value),
                        })
                    })
                    .filter(|arg| domain.matches(arg))
                    .take(4);
                DomainValues::merge_unique(&mut pool, ints);
            }
            _ => {}
        }
        let choices: Vec<_> = pool.into_iter().filter(|arg| domain.matches(arg)).collect();
        if !choices.is_empty() {
            if has_hints {
                return Some((index, choices));
            }
            if fallback.is_none() {
                fallback = Some((index, choices, false));
            }
        }
    }

    fallback.map(|(index, choices, _)| (index, choices))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lists for `parameters` type parameters that a condition reads, each
    /// of which takes `types`.
    fn writings(parameters: usize, types: &[Type]) -> Vec<Vec<Option<Argument>>> {
        let constrained: Vec<_> = (0..parameters).collect();
        bounded_writings(vec![None; parameters], &constrained, types, MAX_WRITINGS)
    }

    /// GEN-6, GEN-6h.2 (#5940): the list with the operator's own parameters
    /// counts toward the 64. Three parameters with four types each make 64
    /// combinations, of which the last is not tried.
    #[test]
    fn the_symbolic_list_counts_toward_the_limit() {
        let scalars = WITNESS_SCALARS.map(Type::Scalar);
        let [first, second, third, last] = scalars.clone().map(|ty| Some(Argument::Type(ty)));
        let bounded = writings(3, &scalars);
        assert_eq!(bounded.len(), 64);
        assert_eq!(bounded[0], [None, None, None]);
        assert_eq!(bounded[1], [first.clone(), first.clone(), first]);
        assert_eq!(bounded[63], [last.clone(), last, third]);
        // Below the limit each combination is there.
        let all = writings(2, &scalars);
        assert_eq!(all.len(), 17);
        assert_eq!(all[2][1], second);
    }

    /// GEN-6h.2 (#5940): 63 types and the operator's own are 64 lists, and one
    /// type more adds none.
    #[test]
    fn exactly_sixty_four_lists_are_tried() {
        let mut nested = vec![Type::Scalar(Scalar::I64)];
        while nested.len() < 64 {
            let inner = nested[nested.len() - 1].clone();
            nested.push(Type::Set(Box::new(inner)));
        }
        for count in [63, 64] {
            let bounded = writings(1, &nested[..count]);
            assert_eq!(bounded.len(), 64, "{count}");
            let last = Argument::Type(nested[62].clone());
            assert_eq!(bounded[63], [Some(last)], "{count}");
        }
    }
}
