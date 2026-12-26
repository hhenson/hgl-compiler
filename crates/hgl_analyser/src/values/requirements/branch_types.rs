//! The types written in a branch that a test of a type selects (GEN-7j,
//! condition 2): "The one selected is judged here alone". Part of [`super`].
//!
//! Two readers ask. The instance walk ([`super::instances`]) reaches every
//! instance, and reads the enclosing domains and conditions with its
//! arguments and the bindings of each pass ([`InstanceBranches`]).
//! The reading of an instance's body judges the branch where it reads it
//! ([`Typer::branch_types`]). Neither judges a branch whose condition names
//! what a loop binds ([`tables::loop_named_branches`], hgl-compiler#3166).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use hgl_diagnostics::{Diagnostics, Location};

use crate::body::operators::BinaryOperator;
use crate::body::terms::{
    CoreName, Head, Hook as BodyHook, IterationKind, Match, Operand, Policy, Predicate, Primitive,
    Role,
};
use crate::body::walk::Edge;
use crate::body::{OwnerId, Site, Term, TermId, TermKey, Use, walk};
use crate::hir::{Hook, Local, PackInput, PackKey, TypePackArgument};
use crate::program::{Binding, LocalKind, Program};
use crate::types::{Argument, ConstantValue, Detail, GenericKind, Scalar, Type};
use crate::values::dependent_packs::PackTypes;
use crate::values::fit::whole;
use crate::values::held::held_type;
use crate::values::modes::{Initializer, Modes};
use crate::values::operands::ungrouped;
use crate::values::pack_entries::{pack_key_argument, pack_operand};
use crate::values::tables::{BranchTypes, Tables};
use crate::values::{
    BOOL, Env, Fact, PackInputs, SourceUse, Typer, candidates, instance_types, sizes, tables,
};

use super::instances::{Made, MakingCall, MakingPath, applied_in};

impl Typer<'_> {
    /// Reports what makes a type written in a branch of `owner` none in this
    /// instance: its deltas (TYPE-16), a `signal` in it and what a pack spread
    /// in it holds (GEN-7 I10, I11), and its keys (TYPE-1, TYPE-14). True
    /// where nothing does. `written` is what the branch writes, which holds the
    /// terms that `within` admits.
    pub(super) fn branch_types_stand(
        &mut self,
        owner: OwnerId,
        written: &BranchTypes<'_>,
        within: impl Fn(TermKey) -> bool,
    ) -> bool {
        let program = self.env.program;
        let given: Vec<(Location, Argument)> = self
            .env
            .instance()
            .iter()
            .chain(self.flow.bound())
            .cloned()
            .collect();
        let map: Vec<_> = given.iter().map(|(at, argument)| (*at, argument)).collect();
        let none = PackTypes::new(&[], &[]);
        let packs = self.env.inputs.type_packs.unwrap_or(&none);
        let reports = faults(program, owner, written, within, (&map, packs));
        for report in reports.as_slice() {
            self.results.diagnostics.emit(report.clone());
        }
        !reports.has_errors()
    }

    /// GEN-3: leaves the structs that `ty` applies, a type written at `at` in
    /// a selected branch, to the instance walk, which holds what their own
    /// fields apply to its `requires`, at any depth.
    pub(super) fn follow_branch_type(&mut self, at: Location, ty: &Type) {
        if followed(ty) {
            self.results.record_branch_type(at, ty);
        }
    }

    /// CTRL-16: notes that the declaration's own reading does not select
    /// `branch`, so that what is written there is no dependency (UNIT-13).
    pub(in crate::values) fn skip_branch(&mut self, branch: &SourceUse) {
        if self.env.instance().is_empty() && !self.modes.naming_tests() {
            let program = self.env.program;
            let site = tables::branch_site(program, branch.owner, branch.used);
            if !tables::in_loop_named_branch(program, site) {
                program.skipped_branches.borrow_mut().insert(site);
            }
        }
    }
}

/// The first kind of fault in the types that `written` holds, of a branch of
/// `owner`, with what an instance gives its generic parameters.
fn faults(
    program: &Program,
    owner: OwnerId,
    written: &BranchTypes<'_>,
    within: impl Fn(TermKey) -> bool,
    (map, packs): (&[(Location, &Argument)], &PackTypes<'_>),
) -> Diagnostics {
    let project = |ty: &Type| packs.project(ty, map).ok();
    let mut reports = Diagnostics::new();
    crate::type_values::written_deltas(program, owner, &within, project, &mut reports);
    if !reports.has_errors() {
        instance_types::branch_types(program, written.each(), (map, packs), project, &mut reports);
    }
    if !reports.has_errors() {
        crate::key_types::written_keys(program, owner, &within, project, &mut reports);
    }
    reports
}

/// The generic declarations with a branch that only an instance selects by a
/// test of a type, and by no name of a loop. Fed to the instance walk.
pub(super) fn instance_declarations(program: &Program) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for (declaration, declared) in unit.declarations.iter().enumerate() {
            let generic = matches!(unit.details.get(declaration),
                Some(Detail::Callable(signature)) if !signature.generics.is_empty());
            let owner = declared.typing_owner();
            if generic
                && (tables::unjudged_branches(program, owner).into_iter())
                    .any(|branch| !tables::in_loop_named_branch(program, branch))
            {
                found.push((module, declaration));
            }
        }
    }
    found
}

/// CTRL-16, GEN-7j: the branches of `callee` that an `instantiate` request
/// does not select, or leaves open, of those that a test of a type selects.
/// `map` and `packs` are what the request gives the generic parameters.
pub(in crate::values) fn branches_left_out(
    program: &Program,
    callee: (usize, usize),
    map: &[(Location, &Argument)],
    packs: &PackTypes<'_>,
) -> Vec<Site> {
    // GEN-8: only a single trailing positional pack can be given by
    // a request. Omission or a lone hole retains that slot. A call
    // supplying an empty pack goes directly to InstanceBranches::of.
    let none = PackTypes::new(&[], &[]);
    let packs = match packs.bindings() {
        [(_, pack)] if matches!(pack.types.as_slice(), [] | [Type::Unknown]) => &none,
        _ => packs,
    };
    // GEN-8a, GEN-7e: after defaults and requires, an omitted type
    // has the same status as a hole. In particular it cannot select
    // an operator's generic fallback just because it still has a name.
    let unknown = Argument::Type(Type::Unknown);
    let unit = &program.modules[callee.0];
    let mut given = map.to_vec();
    let resolved;
    if let Some(Detail::Callable(signature)) = unit.details.get(callee.1) {
        // GEN-8, TYPE-18: key checking precedes materialization. A
        // request's own query is read in its owner, outside the callee.
        resolved = map
            .iter()
            .enumerate()
            .filter_map(|(index, (at, arg))| {
                let Argument::Constant(constant) = arg else {
                    return None;
                };
                let ConstantValue::DeferredTypeQuery(site) = constant.value else {
                    return None;
                };
                let operand = program.at_site(program.retained_operand(site)?)?;
                let parameter = signature.generics.iter().find(|param| param.at == *at)?;
                let expected = match &parameter.kind {
                    GenericKind::Value(ty) => Some(crate::declared::substitute_within(ty, map)),
                    _ => None,
                };
                let scope = crate::constant::Scope {
                    program,
                    file: site.file,
                    parameter: &|_| None,
                    arguments: &[],
                    type_packs: &[],
                    constants: &Default::default(),
                };
                let mut result = constant.clone();
                result.value =
                    crate::constant::read((operand.owner, operand.used), expected.as_ref(), &scope)
                        .ok()?;
                Some((index, Argument::Constant(result)))
            })
            .collect::<Vec<_>>();
        for (index, value) in &resolved {
            given[*index].1 = value;
        }
        for parameter in &signature.generics {
            if parameter.kind == GenericKind::Type && !map.iter().any(|(at, _)| *at == parameter.at)
            {
                given.push((parameter.at, &unknown));
            }
        }
    }
    InstanceBranches::of(program, callee, &given, packs).left_out
}

/// Loop bindings in one pass, outermost first, each with where the
/// loop declares it (CTRL-12/15/16, GEN-17).
type Pass = Vec<PassBinding>;

/// CTRL-12/15, GEN-17: keys and field names also enter the constant
/// reader. Ordinary iteration variables have types but no constant value.
#[derive(Clone, PartialEq)]
enum PassBinding {
    FieldName(Location, Argument),
    PackKey(Location, Argument, PackKey),
    FieldValue(Location, Argument),
    Item(Location, Type),
}

impl PassBinding {
    fn at(&self) -> Location {
        match self {
            Self::FieldName(at, _)
            | Self::PackKey(at, ..)
            | Self::FieldValue(at, _)
            | Self::Item(at, _) => *at,
        }
    }

    /// CTRL-16: only a field or pack pass selects by a constant guard.
    fn unrolled(&self) -> bool {
        matches!(self, Self::FieldName(..) | Self::PackKey(..))
    }
}

/// The branches that tests of a type select in one instance, as its arguments
/// alone tell (CTRL-16, GEN-7j condition 2).
pub(super) struct InstanceBranches {
    /// Those it judges, each with the pass that selects it.
    selected: Vec<(Site, Pass)>,
    /// Those whose condition names what a loop binds, where the branches around
    /// them are selected: each instance judges both, with the rest of the body.
    loop_named: Vec<Site>,
    /// The others: not selected, or left open by an `instantiate` request.
    left_out: Vec<Site>,
}

/// What an enclosing condition or a test of a type selects (CTRL-16).
enum Selects {
    /// The branch where it holds, or the one where it does not.
    One(bool),
    /// It is no constant expression: each instance judges both branches.
    Both,
    /// It names an argument that is left open.
    Open,
}

impl Selects {
    fn admits(&self, holds: bool) -> bool {
        match self {
            Self::One(selected) => *selected == holds,
            Self::Both => true,
            Self::Open => false,
        }
    }
}

/// The loops and ordinary guards on the way to a type test (CTRL-16).
enum Enclosing {
    Loop(SourceUse, bool),
    Guard(SourceUse, bool, Vec<SourceUse>),
}

impl InstanceBranches {
    /// Reads the conditions of `callee` that no reading of the declaration has
    /// decided, with the arguments `map` and the packs `packs`.
    pub(super) fn of(
        program: &Program,
        (module, declaration): (usize, usize),
        map: &[(Location, &Argument)],
        packs: &PackTypes<'_>,
    ) -> Self {
        let unit = &program.modules[module];
        let declared = &unit.declarations[declaration];
        let owner = declared.typing_owner();
        let mut branches = Self {
            selected: Vec::new(),
            loop_named: Vec::new(),
            left_out: tables::unjudged_branches(program, owner),
        };
        let Some(Detail::Callable(declared_signature)) = unit.details.get(declaration) else {
            return branches;
        };
        if branches.left_out.is_empty() {
            return branches;
        }
        let mut signature = candidates::in_instance(declared_signature, map);
        // FN-19, GEN-17: a homogeneous element may itself be a pack
        // member. Resolve it before TYPE-18 remembers the operand type.
        for parameter in &mut signature.parameters {
            if parameter.pack.is_some() {
                parameter.ty = packs.project(&parameter.ty, map).unwrap_or(Type::Unknown);
            }
        }
        let projected = projected_body(program, module, owner, map, packs);
        let (written, calls) = projected.tables();
        let selecting = RefCell::new(Vec::new());
        let found = Tables {
            annotations: &written,
            applications: &calls,
            selecting: &selecting,
        };
        let mut env = Env::new(program, unit, declared, &signature, found);
        env.inputs.type_packs = Some(packs);
        env.inputs.partial_pack_entries = true;
        // GEN-8, GEN-17: the constant reader needs an entry even for a
        // pack left open by a request. Its membership is then symbolic
        // inside a larger condition, while a runtime operand still fails
        // the constant read. Keep the actual packs for type projection.
        let mut open = Vec::new();
        for (slot, parameter) in signature.generics.iter().enumerate() {
            if matches!(parameter.kind, GenericKind::Pack { .. })
                && !packs.bindings().iter().any(|(at, _)| *at == parameter.at)
            {
                let mut pack = TypePackArgument::positional(slot, Vec::new());
                pack.infer_from_arguments = true;
                open.push(pack);
            }
        }
        let supplied;
        let inputs = if open.is_empty() {
            packs
        } else {
            open.extend(packs.bindings().iter().map(|(_, pack)| (*pack).clone()));
            supplied = PackTypes::new(&signature.generics, &open);
            &supplied
        };
        let values = pack_values(declared_signature, packs);
        env.inputs.pack_inputs = Some(PackInputs {
            values: &values,
            types: inputs,
        });
        let body = unit.bodies.get(declaration).and_then(Option::as_ref);
        let locals = body.map_or(&[][..], |body| body.locals.as_slice());
        let loops = tables::iterations(program, owner)
            .into_iter()
            .map(|node| (node.used.term, node))
            .collect();
        let reader = BranchReader {
            env,
            module,
            locals,
            map,
            packs,
            loops,
        };
        let loop_named = tables::loop_named_branches(program, owner);
        let in_loop_named = |site: Site| {
            (loop_named.iter()).any(|&branch| program.body_tree.contains_site(branch, site))
        };
        // Outer conditionals come first, so what is around one is known.
        for conditional in tables::type_test_conditionals(program, owner) {
            let site = tables::branch_site(program, owner, conditional.used);
            // Its outermost branch is left to each instance with all it holds.
            if in_loop_named(site) {
                continue;
            }
            let Some(guard) = conditional.guard().map(ungrouped) else {
                continue;
            };
            let arms = [true, false].map(|holds| {
                let branch = conditional.branch(holds)?;
                Some((holds, tables::branch_site(program, owner, branch.used)))
            });
            let arms = arms.into_iter().flatten();
            let loop_named = arms.clone().any(|(_, branch)| in_loop_named(branch));
            reader.visit_passes(&conditional, &mut branches, |pass, branches| {
                if !branches.reaches(program, site, &pass) {
                    return true;
                }
                if loop_named {
                    branches
                        .loop_named
                        .extend(arms.clone().map(|(_, branch)| branch));
                    return false;
                }
                let selects = reader.read(&pass, None, |typer, given| {
                    typer.selects(&guard, given, packs)
                });
                for (holds, branch) in arms.clone() {
                    if selects.admits(holds) {
                        branches.selected.push((branch, pass.clone()));
                    }
                }
                true
            });
        }
        // One that the declaration judged is not judged again.
        let unjudged = std::mem::take(&mut branches.left_out);
        let selected = &branches.selected;
        let known = |site: &Site| selected.iter().any(|(at, _)| at == site);
        branches.left_out = unjudged.iter().copied().filter(|at| !known(at)).collect();
        // One that an instance judges is left out with the branch around it.
        let judged = |site: Site| {
            (branches.loop_named.iter())
                .any(|&branch| program.body_tree.contains_site(branch, site))
        };
        branches.left_out.retain(|&at| !judged(at));
        branches.selected.retain(|(at, _)| unjudged.contains(at));
        branches
    }

    /// Whether the instance reads what is written at `site` in `pass`: every
    /// branch around it is selected there.
    fn reaches(&self, program: &Program, site: Site, pass: &Pass) -> bool {
        (self.left_out.iter())
            .filter(|&&around| program.body_tree.contains_site(around, site))
            // The loops around the outer branch are the first of these.
            .all(|around| {
                (self.selected.iter()).any(|(at, outer)| at == around && pass.starts_with(outer))
            })
    }

    /// Whether each instance judges the term with the rest of the body: it is in
    /// no branch that a test of a type selects, or in one that names a loop.
    pub(super) fn leave_to_each_instance(&self, program: &Program, key: TermKey) -> bool {
        let holds = |branch: &Site| program.body_tree.contains_term(*branch, key);
        let mut selected = self.selected.iter().map(|(branch, _)| branch);
        self.loop_named.iter().any(holds)
            || !(selected.any(holds) || self.left_out.iter().any(holds))
    }

    /// The first fault in the types of a selected branch: its deltas, what
    /// makes a type none, its keys (as [`Typer::branch_types_stand`]) and its
    /// sizes (TYPE-10, TYPE-11). One rejects the instance (ERR-9).
    pub(super) fn reports(
        &self,
        program: &Program,
        (module, declaration): (usize, usize),
        map: &[(Location, &Argument)],
        packs: &PackTypes<'_>,
    ) -> Diagnostics {
        let unit = &program.modules[module];
        let name = &unit.declarations[declaration].name;
        for (branch, pass) in &self.selected {
            let map = &with_pass(map, pass)[..];
            let within = program.written_in_branch(*branch);
            let written = program.types_in_branch(*branch, &within);
            let mut reports = faults(program, branch.owner, &written, &within, (map, packs));
            if !reports.has_errors()
                && let Some(report) = (written.types.iter())
                    .find_map(|(_, written)| sizes::branch_size(program, written, map, name))
            {
                reports.emit(report);
            }
            if reports.has_errors() {
                return reports;
            }
        }
        Diagnostics::new()
    }

    /// GEN-3: adds to `discovered` each struct applied by a type written in a
    /// selected branch of `made`, as the instance has it: the walk holds it to
    /// its `requires`, and what its own fields apply to theirs, at any depth.
    pub(super) fn applied(
        &self,
        program: &Program,
        made: &Made,
        (map, packs): (&[(Location, &Argument)], &PackTypes<'_>),
        discovered: &mut Vec<Made>,
    ) {
        let unit = &program.modules[made.callee.0];
        let test_only = unit.declarations[made.callee.1].test_only;
        let scope = crate::TestCandidateScope::of(program, unit, test_only);
        let scope = scope.or(made.test_candidates);
        for (branch, pass) in &self.selected {
            let map = with_pass(map, pass);
            let within = program.written_in_branch(*branch);
            for (at, ty) in program.types_in_branch(*branch, &within).each() {
                if let Ok(ty) = packs.project(ty, &map)
                    && followed(&ty)
                {
                    applied_in(program, &ty, at, scope, discovered);
                }
            }
        }
    }
}

/// The arguments and loop bindings of this instance in `pass`.
fn with_pass<'a>(
    map: &[(Location, &'a Argument)],
    pass: &'a Pass,
) -> Vec<(Location, &'a Argument)> {
    let keys = pass.iter().filter_map(|binding| match binding {
        PassBinding::FieldName(at, argument)
        | PassBinding::PackKey(at, argument, _)
        | PassBinding::FieldValue(at, argument) => Some((*at, argument)),
        PassBinding::Item(..) => None,
    });
    map.iter().copied().chain(keys).collect()
}

/// GEN-17: an explicit request has no call expressions. The type pack
/// gives each captured parameter its keys and entry types. Look up the
/// parameter's slot before substitution erases the pack name.
fn pack_values(signature: &crate::Signature, packs: &PackTypes<'_>) -> Vec<PackInput> {
    let mut values = Vec::new();
    for (parameter, declared) in signature.parameters.iter().enumerate() {
        let Some(slot) = declared.type_pack(&signature.generics) else {
            continue;
        };
        let Some((_, pack)) = packs
            .bindings()
            .iter()
            .find(|(_, pack)| pack.parameter == slot)
        else {
            continue;
        };
        for (key, ty) in pack.keys.iter().zip(&pack.types) {
            values.push(PackInput {
                parameter,
                key: key.clone(),
                ty: ty.clone(),
            });
        }
    }
    values
}

/// GEN-7j, TYPE-18: a cold operand or deferred initializer reads the
/// annotations and explicit constructor arguments of this instance or pass.
/// This trial only needs types. The selected branch reports any faults.
fn projected_body(
    program: &Program,
    module: usize,
    owner: OwnerId,
    given: &[(Location, &Argument)],
    packs: &PackTypes<'_>,
) -> tables::Projected {
    tables::project_instance(
        program,
        module,
        tables::Projection::Body(owner),
        given,
        packs,
        &[],
        &|ty| packs.project(ty, given).unwrap_or(Type::Unknown),
    )
}

/// The inputs for reading only the domains and conditions that lead to a
/// type test. Each pass has its own scope for TYPE-18 queries (GEN-7j).
struct BranchReader<'a> {
    env: Env<'a>,
    module: usize,
    locals: &'a [Local],
    map: &'a [(Location, &'a Argument)],
    packs: &'a PackTypes<'a>,
    loops: HashMap<TermId, SourceUse>,
}

impl BranchReader<'_> {
    /// No diagnostics or changes to the surrounding read escape a trial.
    fn read<R>(
        &self,
        pass: &Pass,
        scope: Option<&SourceUse>,
        read: impl FnOnce(&mut Typer<'_>, &[(Location, &Argument)]) -> R,
    ) -> R {
        let given = with_pass(self.map, pass);
        let arguments = given.iter().map(|(at, given)| (*at, (*given).clone()));
        let mut env = self.env.clone().with_arguments(arguments.collect());
        // GEN-17: a member written as Ts[k] only acquires its type
        // inside the pass. Only lexical reads need the updated tables.
        let projected;
        let tables;
        if scope.is_some() && !pass.is_empty() && !self.packs.bindings().is_empty() {
            projected = projected_body(
                env.program,
                self.module,
                env.declaration.typing_owner(),
                &given,
                self.packs,
            );
            tables = projected.tables();
            env.annotations = &tables.0;
            env.applications = &tables.1;
        }
        let selecting = RefCell::new(Vec::new());
        let mut silent = Diagnostics::new();
        let mut typer = Typer::from_env(env, &selecting, &mut silent);
        let mark = typer.mark();
        let hook = scope.and_then(|node| self.scope(&mut typer, node, &given, pass));
        // TIME-1: loop_bindings reads a hook's held items. A nested
        // TYPE-18 operand still clears the hook while reading its type.
        let result = typer.with_position(Modes::HOOK, hook, |typer| read(typer, &given));
        typer.take_back(mark, false);
        result
    }

    /// CTRL-16: walk from outside in. A guard sees only loops that enclose
    /// that guard. An unselected arm never needs its inner loop's domain.
    /// Stop when the visitor has all it needs, as for a loop-named test.
    fn visit_passes(
        &self,
        test: &SourceUse,
        branches: &mut InstanceBranches,
        mut visit: impl FnMut(Pass, &mut InstanceBranches) -> bool,
    ) {
        let program = self.env.program;
        let parents = std::iter::successors(test.parent_edge(), |(node, _)| node.parent_edge());
        let mut path = Vec::new();
        for (parent, edge) in parents {
            match edge {
                Edge::Body => {
                    if let Some(node) = self.loops.get(&parent.used.term) {
                        // CTRL-15/16: an unused binding still puts us in a
                        // pass, but all its entries give the same reading.
                        let used = self.uses_binding(node);
                        path.push(Enclosing::Loop(node.clone(), used));
                    }
                }
                Edge::ArmBody(index) => {
                    let Some(guard) = parent.guard().map(ungrouped) else {
                        continue;
                    };
                    if guard.predicate() == Some(Predicate::Membership)
                        || !tables::selects_branch(program, guard.owner, guard.used)
                    {
                        // The true arm comes first, followed by the default.
                        let mut queries = Vec::new();
                        crate::values::type_queries::outermost_type_queries(&guard, &mut queries);
                        path.push(Enclosing::Guard(guard, index == 0, queries));
                    }
                }
                _ => {}
            }
        }
        // Depth first: keep only the siblings still to visit at each
        // enclosing loop, never the product of all their domains.
        path.reverse();
        let mut pending = vec![(0, Pass::new())];
        'next: while let Some((start, pass)) = pending.pop() {
            for (index, step) in path.iter().enumerate().skip(start) {
                match step {
                    Enclosing::Guard(guard, holds, queries) => {
                        if guard.predicate() != Some(Predicate::Membership)
                            && !pass.iter().any(PassBinding::unrolled)
                        {
                            continue;
                        }
                        if !self.read(&pass, (!queries.is_empty()).then_some(guard), |typer, _| {
                            typer.pass_selects(guard, queries).admits(*holds)
                        }) {
                            continue 'next;
                        }
                    }
                    Enclosing::Loop(node, used) => {
                        if branches.reaches(program, node.site(), &pass) {
                            let mut children = Vec::new();
                            self.expand(node, pass, *used, &mut children);
                            pending
                                .extend(children.into_iter().rev().map(|child| (index + 1, child)));
                        }
                        continue 'next;
                    }
                }
            }
            if !visit(pass, branches) {
                break;
            }
        }
    }

    /// A use in a nested initializer, guard, domain or written type can
    /// distinguish two passes. Look up the binding, not just the spelling.
    fn uses_binding(&self, node: &SourceUse) -> bool {
        let Term::Iterate { binders, body, .. } = node.term() else {
            return true;
        };
        walk::references(node.body(), *body).any(|reference| {
            let Some(Binding::Local { at, .. }) =
                self.env.program.binding_of(node.owner, reference)
            else {
                return false;
            };
            binders
                .iter()
                .filter_map(|binder| binder.name.as_ref())
                .any(|name| Location::new(self.env.file, name.span) == *at)
        })
    }

    /// GEN-17, CTRL-12/15: give each pass its bindings, including the
    /// key or field name where known. An open domain supplies no passes.
    fn expand(&self, node: &SourceUse, pass: Pass, used: bool, next: &mut Vec<Pass>) {
        let Term::Iterate {
            kind: IterationKind::Each,
            binders,
            ..
        } = node.term()
        else {
            next.push(pass);
            return;
        };
        let Some(domain) = node.iteration_domain().map(ungrouped) else {
            return;
        };
        let binding = |i: usize| {
            Some(Location::new(
                self.env.file,
                binders.get(i)?.name.as_ref()?.span,
            ))
        };
        let Some(name) = binding(0) else { return };
        // UNIT-10, GEN-17: the resolver distinguishes an ordinary
        // function called types from a pack view in a for statement.
        if self.env.program.is_pack_key_loop(node.owner, node.used)
            || (node.pack_comprehension() && pack_operand(&domain).is_some())
        {
            self.read(&pass, None, |typer, _| {
                if let Some(pack) = typer.iterable_pack(&domain) {
                    for key in &pack.keys {
                        let Some(argument) = pack_key_argument(key) else {
                            continue;
                        };
                        let mut inner = pass.clone();
                        inner.push(PassBinding::PackKey(name, argument, key.clone()));
                        next.push(inner);
                        if !used {
                            break;
                        }
                    }
                }
            });
            return;
        }
        // CTRL-17, GEN-7e: even a single recorded sequence may come
        // from a provisional call. Read the domain in this instance.
        self.read(&pass, Some(&domain), |typer, given| {
            let mut sequence = typer.lexical_read(|typer| typer.loop_iterable(&domain));
            let Ok(ty) = self.packs.project(&sequence.ty, given) else {
                return;
            };
            // TIME-4: a hook can hold a child endpoint for a one-name loop.
            sequence.ty = match ty {
                Type::Endpoint(payload) => *payload,
                ty => ty,
            };
            if matches!(
                sequence.ty,
                Type::Parameter { .. } | Type::PackMember { .. } | Type::Unknown
            ) {
                return;
            }
            let Some(fields) = crate::call_inputs::fields_of(self.env.program, &sequence.ty) else {
                // CTRL-12/15: an ordinary loop introduces typed locals,
                // but does not itself select constant branches.
                let mut inner = pass.clone();
                for (i, ty) in typer
                    .loop_bindings(&sequence, binders.len())
                    .into_iter()
                    .enumerate()
                {
                    if let Some(at) = binding(i) {
                        inner.push(PassBinding::Item(at, ty));
                    }
                }
                next.push(inner);
                return;
            };
            for (field, ty) in fields {
                let Some(key) = pack_key_argument(&PackKey::Name(field.name.clone())) else {
                    continue;
                };
                let mut inner = pass.clone();
                inner.push(PassBinding::FieldName(name, key));
                if let Some(value) = binding(1) {
                    // TYPE-9/12: an ordinary field read holds the payload.
                    let ty = held_type(self.env.program, &ty);
                    inner.push(PassBinding::FieldValue(value, Argument::Type(ty)));
                }
                next.push(inner);
                if !used {
                    break;
                }
            }
        });
    }

    /// CTRL-15: the declaration may record several different types at
    /// one source location. Only a unique record can stand for this read.
    fn recorded(&self, at: Location) -> Option<&Local> {
        let mut found = self.locals.iter().filter(|local| local.at == at);
        let first = found.next()?;
        found.next().is_none().then_some(first)
    }

    /// Restore the bindings and facts for a deferred domain or cold guard.
    /// Return the hook where the domain supplies its items (TIME-1).
    fn scope(
        &self,
        typer: &mut Typer<'_>,
        node: &SourceUse,
        given: &[(Location, &Argument)],
        pass: &Pass,
    ) -> Option<Hook> {
        let program = self.env.program;
        // FN-19: parameter_pack uses the local index as a signature slot.
        // Install every parameter before declaring any pass bindings.
        for parameter in &self.env.signature.parameters {
            let kind = if parameter.var {
                LocalKind::Var
            } else {
                LocalKind::Parameter
            };
            let ty = if parameter.pack.is_some() {
                Type::Unknown
            } else {
                self.packs
                    .project(&parameter.ty, given)
                    .unwrap_or(Type::Unknown)
            };
            typer.declare(&parameter.name, parameter.at, kind, ty, true);
        }
        let body = node.body();
        let mut needed = HashSet::new();
        let mut references = |used: Use, needed: &mut HashSet<Location>| {
            for reference in walk::references(body, used) {
                let Some(Binding::Local { at, kind }) = program.binding_of(node.owner, reference)
                else {
                    continue;
                };
                if *kind == LocalKind::GenericParameter {
                    continue;
                }
                // A parameter or iteration binding can need a proof too.
                needed.insert(*at);
                if typer.flow.declared().contains_key(at) {
                    continue;
                }
                // GEN-7e: a unique inferred local may still hold the
                // declaration's provisional result. Replay its binding.
                if !matches!(
                    kind,
                    LocalKind::Let
                        | LocalKind::Var
                        | LocalKind::State
                        | LocalKind::Cache
                        | LocalKind::Iteration
                ) && let Some(local) = self.recorded(*at)
                    && let Ok(ty) = self.packs.project(&local.ty, given)
                {
                    typer.declare(&local.name, *at, *kind, ty, true);
                }
            }
        };
        references(node.used, &mut needed);
        let (path, hook) = self.path(node, needed, references);
        typer.with_position(Modes::HOOK, hook, |typer| {
            for step in path.into_iter().rev() {
                step.restore(typer, pass);
            }
        });
        hook
    }

    /// Follow the lexical path backwards for dependencies. Playing it
    /// forwards keeps a proof or pass from refining an earlier initializer.
    fn path(
        &self,
        node: &SourceUse,
        mut needed: HashSet<Location>,
        mut references: impl FnMut(Use, &mut HashSet<Location>),
    ) -> (Vec<Replay>, Option<Hook>) {
        let mut replay = Vec::new();
        let mut hook = None;
        for (parent, edge) in std::iter::successors(node.parent_edge(), |(p, _)| p.parent_edge()) {
            match edge {
                Edge::Step(_) | Edge::Tail => {
                    let Term::Region { steps, .. } = parent.term() else {
                        continue;
                    };
                    let end = if let Edge::Step(i) = edge {
                        i
                    } else {
                        steps.len()
                    };
                    for &step in steps[..end].iter().rev() {
                        if needed.is_empty() {
                            break;
                        }
                        if let Some(read) = self.earlier(node.to(step), &mut needed) {
                            references(step, &mut needed);
                            replay.push(read);
                        }
                    }
                }
                Edge::ArmBody(index) => {
                    if let Some(guard) = parent.guard() {
                        references(guard.used, &mut needed);
                        replay.push(Replay::Guard(guard, index == 0));
                    } else if let Term::Select {
                        subject: Some(subject),
                        arms,
                    } = parent.term()
                    {
                        references(*subject, &mut needed);
                        for arm in arms {
                            if let Match::Label(label) = arm.test {
                                references(label, &mut needed);
                            }
                        }
                        replay.push(Replay::Case(parent, index));
                    }
                }
                Edge::Body => match parent.term() {
                    Term::Iterate {
                        kind: IterationKind::While,
                        ..
                    } => {
                        if let Some(guard) = parent.iteration_domain() {
                            references(guard.used, &mut needed);
                            replay.push(Replay::Guard(guard, true));
                        }
                    }
                    Term::Iterate { .. } => replay.push(Replay::Loop(parent)),
                    Term::Lambda { params, .. } => {
                        // GEN-2, FN-17: another argument may supply the
                        // callback's input through a generic parameter.
                        if params.iter().any(|p| p.annotation.is_none())
                            && let Some((call, Edge::Input(_))) = parent.parent_edge()
                        {
                            for (_, arg) in crate::values::operands::arguments_of(&call) {
                                if !arg.lambda() {
                                    references(arg.used, &mut needed);
                                }
                            }
                        }
                        replay.push(Replay::Lambda(parent));
                    }
                    _ => {}
                },
                Edge::Input(index) => {
                    // EXPR-6, ERR-12: the right operand is reached on
                    // the true side of && and the false side of ||.
                    if let Term::Apply {
                        head: Head::Identity(CoreName::Binary(op)),
                        inputs,
                    } = parent.term()
                        && matches!(op, BinaryOperator::And | BinaryOperator::Or)
                        && !parent.configured()
                        && matches!(inputs[index].role, Role::Operand(Operand::Right))
                        && let Some(left) = parent.operand(Operand::Left)
                    {
                        references(left.used, &mut needed);
                        replay.push(Replay::Guard(left, *op == BinaryOperator::And));
                        continue;
                    }
                    let Term::Apply {
                        head: Head::Primitive(Primitive::Hook(kind)),
                        ..
                    } = parent.term()
                    else {
                        continue;
                    };
                    hook = Some(match kind {
                        BodyHook::Start => Hook::Start,
                        BodyHook::When => Hook::When,
                        BodyHook::Stop => Hook::Stop,
                    });
                    if let Some(guard) = parent.operand(Operand::Guard) {
                        references(guard.used, &mut needed);
                        replay.push(Replay::Guard(guard, true));
                    }
                }
                _ => {}
            }
        }
        (replay, hook)
    }

    /// ERR-12: a preceding statement can matter for its binding or for
    /// what the paths through it prove. An unused initializer can return too.
    fn earlier(&self, step: SourceUse, needed: &mut HashSet<Location>) -> Option<Replay> {
        if let Term::Bind { binder } = step.term()
            && let Some(name) = &binder.name
            && needed.remove(&Location::new(self.env.file, name.span))
        {
            return Some(Replay::Local(step));
        }
        // An ordinary loop or another hook cannot establish a fact here.
        match step.term() {
            Term::Bind { .. }
            | Term::Region { .. }
            | Term::Select { .. }
            | Term::Iterate {
                kind: IterationKind::While,
                ..
            } => {}
            _ => return None,
        }
        let body = step.body();
        let reads_needed = walk::references(body, step.used).any(|reference| {
            matches!(self.env.program.binding_of(step.owner, reference),
                Some(Binding::Local { at, .. }) if needed.contains(at))
        });
        if reads_needed
            && step.operations().any(|part| {
                matches!(
                    part.term(),
                    Term::Select { .. }
                        | Term::Iterate {
                            kind: IterationKind::While,
                            ..
                        }
                )
            })
        {
            Some(Replay::Preceding(step))
        } else {
            None
        }
    }
}

/// The parts of the lexical path that supply a binding or a proof.
enum Replay {
    Local(SourceUse),
    Preceding(SourceUse),
    Guard(SourceUse, bool),
    Case(SourceUse, usize),
    Lambda(SourceUse),
    Loop(SourceUse),
}

impl Replay {
    fn restore(self, typer: &mut Typer<'_>, pass: &Pass) {
        match self {
            Self::Local(local) => {
                // TIME-5/6: node declarations use the initializer position
                // and do not go through ordinary statement dispatch.
                let Term::Bind { binder } = local.term() else {
                    return;
                };
                let initializer = match binder.policy {
                    Policy::State => Some(Initializer::State),
                    Policy::Cache => Some(Initializer::Cache),
                    _ => None,
                };
                if initializer.is_some() {
                    typer.with_position(Modes::HOOK, None, |typer| {
                        typer.with_position(Modes::INITIALIZER, initializer, |typer| {
                            typer.local(&local)
                        })
                    });
                } else {
                    // FN-19: a let can alias a pack through another alias.
                    typer.lexical_read(|typer| typer.append_statement(&local, &mut Vec::new()));
                }
            }
            Self::Preceding(statement) => {
                // ERR-12, EXPR-34: let normal flow join the surviving
                // paths. Only facts about enclosing locals escape this read.
                let mark = typer.mark();
                let frame = typer.flow.present().len();
                let locals = typer.flow.locals().len();
                typer.lexical_read(|typer| typer.statement(&statement));
                let facts = typer.flow.proved_since(frame);
                typer.take_back(mark, false);
                typer.flow.prove(facts.into_iter().filter(
                    |fact| matches!(fact, Fact::Present(id) | Fact::Struct(id, _) if *id < locals),
                ));
            }
            Self::Guard(guard, holds) => {
                let mark = typer.mark();
                let condition = typer.lexical_read(|typer| typer.condition(&guard));
                let (yes, no) = typer.null_tests(&condition);
                typer.take_back(mark, false);
                typer.flow.prove(if holds { yes } else { no });
            }
            Self::Case(node, index) => {
                if let Some((guard, holds)) = case_guard(typer, &node, index) {
                    Self::Guard(guard, holds).restore(typer, pass);
                }
            }
            Self::Lambda(function) => {
                // FN-14/17: a deferred callback has no declaration locals.
                // Bind its own names before replaying aliases in the body.
                let parameters = typer.anonymous_parameters(&function);
                let context = parameters
                    .iter()
                    .any(|(_, ty)| ty.is_none())
                    .then(|| callback_context(typer, &function))
                    .flatten();
                for (index, (name, written)) in parameters.into_iter().enumerate() {
                    let at = Location::new(typer.env.file, name.span);
                    let ty = written.or_else(|| {
                        context
                            .as_ref()?
                            .parameters
                            .get(index)
                            .map(|p| p.ty().clone())
                    });
                    // Keep a recorded binding if the contextual input
                    // cannot be recovered from this call.
                    if ty.is_some() || !typer.flow.declared().contains_key(&at) {
                        typer.declare(
                            &name.text,
                            at,
                            LocalKind::Parameter,
                            ty.unwrap_or(Type::Unknown),
                            true,
                        );
                    }
                }
            }
            Self::Loop(node) => enter_pass(typer, &node, pass),
        }
    }
}

/// FN-17: the fixed callback slot of a positional or named argument
/// supplies the types the anonymous function leaves unwritten.
fn callback_context(
    typer: &mut Typer<'_>,
    function: &SourceUse,
) -> Option<Box<crate::types::FunctionType>> {
    let (call, Edge::Input(_)) = function.parent_edge()? else {
        return None;
    };
    // GEN-8/14: an explicit application owns the name and arguments.
    // Its constructor arm can be the immediate parent of the lambda.
    let target = call
        .parent_edge()
        .map(|(node, _)| node)
        .filter(|node| node.construction().used.term == call.used.term)
        .unwrap_or_else(|| call.clone());
    let explicit = typer.env.call_of(target.owner, target.used);
    let (module, declaration) = if explicit.is_some() {
        let (module, declarations) = typer.named_declarations(&target)?;
        (module, *declarations.first()?)
    } else {
        typer.function_name(&call.callee()?)?
    };
    let program = typer.env.program;
    let Detail::Callable(signature) = program.modules[module].details.get(declaration)? else {
        return None;
    };
    let args = typer.call_arguments(&call);
    let slot = |index: usize| match &args[index].0 {
        Some(label) => signature
            .parameters
            .iter()
            .find(|p| p.name == label.text.as_ref()),
        None => Some(signature.positional_parameters().nth(index)?.1),
    };
    let index = args
        .iter()
        .position(|(_, arg)| arg.used.term == function.used.term)?;
    let parameter = slot(index)?;
    let generics = &signature.generics;
    let mut found = vec![None; generics.len()];
    if !generics.is_empty() {
        if let Some(explicit) = explicit {
            for (i, (_, arg)) in signature
                .written_generics()
                .into_iter()
                .zip(&explicit.arguments)
            {
                found[i] = Some(arg.clone());
            }
        }
        for (i, (_, arg)) in args.iter().enumerate() {
            if found.iter().all(Option::is_some) {
                break;
            }
            if i == index || arg.lambda() {
                continue;
            }
            if let Some(other) = slot(i) {
                let mark = typer.mark();
                let value = typer.lexical_read(|t| t.read_offer(arg, (&other.ty, generics), None));
                typer.take_back(mark, false);
                crate::values::inference::infer_complete(
                    &other.ty, &value.ty, generics, &mut found,
                );
            }
        }
    }
    let map: Vec<_> = generics
        .iter()
        .zip(&found)
        .filter_map(|(p, arg)| Some((p.at, arg.as_ref()?)))
        .collect();
    let Type::Function(template) = crate::declared::substitute_within(&parameter.ty, &map) else {
        return None;
    };
    Some(template)
}

/// CTRL-6, ERR-3: a Boolean case proves the corresponding side of the
/// selector. A default can prove only the one side the labels leave out.
fn case_guard(typer: &mut Typer<'_>, node: &SourceUse, index: usize) -> Option<(SourceUse, bool)> {
    let Term::Select {
        subject: Some(subject),
        arms,
    } = node.term()
    else {
        return None;
    };
    let mut label = |used| {
        let value = node.child(used)?;
        typer.remember_type_queries_in(&value);
        match typer.source_constant(&value, Some(&BOOL)) {
            Ok(ConstantValue::Bool(value)) => Some(value),
            _ => None,
        }
    };
    let holds = match arms.get(index)?.test {
        Match::Label(used) => label(used)?,
        Match::Default => {
            let mut remaining = None;
            for arm in arms {
                if let Match::Label(used) = arm.test {
                    let side = !label(used)?;
                    if remaining.is_some_and(|prior| prior != side) {
                        return None;
                    }
                    remaining = Some(side);
                }
            }
            remaining?
        }
        _ => return None,
    };
    Some((node.child(*subject)?, holds))
}

/// CTRL-16, GEN-17: restore both the lexical names and the active
/// passes used by conditionals inside initializers. The trial rolls back both.
fn enter_pass(typer: &mut Typer<'_>, node: &SourceUse, pass: &Pass) {
    let Term::Iterate { binders, .. } = node.term() else {
        return;
    };
    for name in binders.iter().filter_map(|binder| binder.name.as_ref()) {
        let at = Location::new(typer.env.file, name.span);
        let Some(binding) = pass.iter().find(|binding| binding.at() == at) else {
            continue;
        };
        let ty = match binding {
            PassBinding::PackKey(_, arg, key) => {
                typer
                    .flow
                    .enter_pack_pass((at, arg.clone()), name.text.to_string(), key.clone());
                Type::Scalar(match key {
                    PackKey::Position(_) => Scalar::I64,
                    PackKey::Name(_) => Scalar::Str,
                })
            }
            PassBinding::FieldName(_, arg) => {
                typer.flow.enter_field_pass(at, arg.clone());
                Type::Scalar(Scalar::Str)
            }
            PassBinding::FieldValue(_, Argument::Type(ty)) | PassBinding::Item(_, ty) => ty.clone(),
            PassBinding::FieldValue(..) => continue,
        };
        typer.declare(&name.text, at, LocalKind::Iteration, ty, true);
    }
}

/// Whether the structs that `ty` applies are known, for the instance walk.
fn followed(ty: &Type) -> bool {
    whole(ty) && !crate::constant::type_has_deferred_query(ty)
}

impl Typer<'_> {
    /// TIME-1, TYPE-9: domains and initializers in a hook read payloads.
    /// Only the operand of a nested type query leaves that hook (TYPE-18).
    fn lexical_read<R>(&mut self, read: impl FnOnce(&mut Self) -> R) -> R {
        if self.modes.hook().is_some() {
            read(self)
        } else {
            self.in_type_query(read)
        }
    }

    /// GEN-8, CTRL-16: an initializer in a partial instance may depend
    /// on a retained constant. Joining its arms as for a runtime condition
    /// would give a cold query a result before the instance can select it.
    pub(in crate::values) fn open_pass_condition(&mut self, guard: &SourceUse) -> bool {
        if !self.env.inputs.partial_pack_entries
            || (self.flow.field_passes().is_empty() && self.flow.pack_passes().is_empty())
        {
            return false;
        }
        let mut queries = Vec::new();
        crate::values::type_queries::outermost_type_queries(guard, &mut queries);
        matches!(self.pass_selects(guard, &queries), Selects::Open)
    }

    /// CTRL-16, GEN-7j: a symbolic constant waits for an instance. An
    /// ordinary runtime value requires both branches even beside an open pack.
    fn pass_selects(&mut self, guard: &SourceUse, queries: &[SourceUse]) -> Selects {
        // TYPE-18: cache every operand before reading the condition, even
        // when another operand already depends on a retained parameter.
        let mut open_query = false;
        for query in queries {
            let (ty, _) = self.type_query_operand(query);
            open_query |= !super::type_tests::closed(&ty);
        }
        match self.pack_pass_constant(guard, &Type::Scalar(Scalar::Bool), None) {
            Ok(ConstantValue::Bool(value)) => Selects::One(value),
            Ok(value)
                if open_query
                    || value.names_one_of(&self.env.generic_locations())
                    || guard.operations().any(|part| {
                        part.predicate() == Some(Predicate::Membership)
                            && self.read_pack_condition(&part, None).is_err()
                    }) =>
            {
                Selects::Open
            }
            _ if guard.predicate() == Some(Predicate::Membership) => Selects::Open,
            _ => Selects::Both,
        }
    }

    /// EXPR-34, CTRL-16: what `guard` selects with the arguments `map` and the
    /// packs `packs`.
    fn selects(
        &mut self,
        guard: &SourceUse,
        map: &[(Location, &Argument)],
        packs: &PackTypes<'_>,
    ) -> Selects {
        let program = self.env.program;
        for test in guard
            .operations()
            .filter(|test| self.tests_type(test))
            .collect::<Vec<_>>()
        {
            for side in test.predicate_pair().into_iter().flat_map(<[_; 2]>::from) {
                let Some(written) = program.written_of(side.owner, side.used) else {
                    continue;
                };
                // One that is not known decides nothing, though a part of the
                // condition beside it may still be no constant.
                let ty = packs.project(&written.ty, map).ok().filter(followed);
                let key = self.env.tree().annotation_key(side.owner, side.used);
                self.tested_types.insert(key, ty.unwrap_or(Type::Unknown));
            }
        }
        match self.type_condition(guard) {
            Some(Some(holds)) => Selects::One(holds),
            Some(None) => Selects::Open,
            None => Selects::Both,
        }
    }
}

/// GEN-3, GEN-7j: adds to `discovered` each struct that `types`, those of the
/// branches an instance of `declaration` selects, applies. The instance walk
/// holds what a struct's own fields apply to its `requires`, at any depth, as
/// for one written outside a branch. `at` is the call written outside every
/// generic body, and `here` the calls from it to the instance (GEN-7p).
pub(in crate::values) fn made_in_branches(
    program: &Program,
    ((module, declaration), test_candidates): ((usize, usize), Option<crate::TestCandidateScope>),
    types: &[(Location, Type)],
    (at, here): (Location, &Rc<MakingPath>),
    discovered: &mut Vec<Made>,
) {
    let unit = &program.modules[module];
    let test_only = unit.declarations[declaration].test_only;
    let scope = crate::TestCandidateScope::of(program, unit, test_only).or(test_candidates);
    for (written, ty) in types {
        let first = discovered.len();
        applied_in(program, ty, at, scope, discovered);
        for made in &mut discovered[first..] {
            let call = MakingCall::new(program, made.callee, &made.generics, &[], *written);
            made.via = Some(MakingPath::new(call, Some(Rc::clone(here))));
        }
    }
}
