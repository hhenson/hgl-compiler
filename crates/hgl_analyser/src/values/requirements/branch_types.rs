//! The types written in a branch that a test of a type selects (GEN-7j,
//! condition 2): "The one selected is judged here alone". Part of [`super`].
//!
//! Two readers ask. The instance walk ([`crate::values::instance_walk`]) reaches every
//! instance, and reads the enclosing domains and conditions with its
//! arguments and the bindings of each pass ([`InstanceBranches`]).
//! The reading of an instance's body judges the branch where it reads it
//! ([`Typer::branch_types`]).

use crate::layout_queries::LayoutChecks;
use crate::values::operands::SourceOperands;
use crate::values::tables::BranchTables;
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
use crate::body::{OwnerId, Site, Slot, Term, TermId, TermKey, Use, walk};
use crate::hir::{ExprKind, Hook, Local, PackInput, PackKey, TypePackArgument, ValueCategory};
use crate::program::{Binding, LocalKind, Phase, Program};
use crate::types::{Argument, ConstantValue, Detail, GenericKind, Scalar, Type};
use crate::values::constants::{RangePasses, integer, is_range};
use crate::values::dependent_packs::PackTypes;
use crate::values::fit::whole;
use crate::values::held::held_type;
use crate::values::lifting::iteration_types;
use crate::values::modes::{Initializer, Modes};
use crate::values::operands::ungrouped;
use crate::values::pack_entries::{pack_key_argument, pack_operand};
use crate::values::read_state::BoundPack;
use crate::values::tables::{BranchTypes, Tables};
use crate::values::written::OperandUses;
use crate::values::{
    BOOL, Env, PackInputs, SourceUse, Typer, candidates, instance_types, sizes, tables,
};

use super::instances::{Given, Made, MakingCall, MakingPath, applied_in};

impl Typer<'_> {
    /// Reports what makes a type written in `branch` none in this
    /// instance: its deltas (TYPE-16), a `signal` in it and what a pack spread
    /// in it holds (GEN-7 I10, I11), and its keys (TYPE-1, TYPE-14). True
    /// where nothing does. `written` holds the annotations of this pass.
    /// `within` identifies terms owned by the branch before pass selection.
    pub(super) fn branch_types_stand(
        &mut self,
        branch: Site,
        written: &BranchTypes<'_>,
        within: impl Fn(TermKey) -> bool,
        map: &[(Location, &Argument)],
    ) -> bool {
        let program = self.env.program;
        let none = PackTypes::new(&[], &[]);
        let inputs = &self.env.inputs;
        // GEN-10c, UNIT-8: a default read again for a call has the call's packs
        // beside its pack inputs alone. Without them `...Ts` counts as one type.
        let read = || inputs.pack_inputs.as_ref().map(|given| given.types);
        let packs = inputs.type_packs.or_else(read).unwrap_or(&none);
        // CTRL-16: key and delta operands have their own term keys.
        let composed = |key| within(key) && self.composes_in_branch(branch, key);
        let reports = faults(
            program,
            branch.owner,
            written.each(),
            composed,
            (map, packs),
        );
        for report in reports.as_slice() {
            self.results.diagnostics.emit(report.clone());
        }
        !reports.has_errors()
    }

    /// CTRL-16, GEN-7j: whether this reading composes what is written at `key`
    /// inside `branch`, one that it selected: no arm between them is one that
    /// a pack's key or the current pass leaves out. An arm in a loop that is
    /// still to be read is not told here.
    pub(super) fn composes_in_branch(&mut self, branch: Site, key: TermKey) -> bool {
        let program = self.env.program;
        let term = key.term();
        let at = program.body_tree.owner(key.owner()).term_site(term);
        let written = program.operand_use(key.owner(), Use { term, at }).retain();
        let mut arms = Vec::new();
        let mut around = written.parent_edge();
        while let Some((node, edge)) = around
            && program.body_tree.contains_site(branch, node.site())
        {
            match edge {
                // CTRL-16: a nested pack loop has no current pass yet.
                // The instance walk checks its types in the passes it finds.
                Edge::Body if program.is_pack_key_loop(node.owner, node.used) => return false,
                Edge::Body if matches!(node.term(), Term::Iterate { .. }) => arms.clear(),
                Edge::ArmBody(index) => {
                    if let Some(guard) = node.guard().map(ungrouped) {
                        arms.push((guard, index == 0));
                    }
                }
                _ => {}
            }
            around = node.parent_edge();
        }
        let in_pass = !self.flow.field_passes().is_empty() || !self.flow.pack_passes().is_empty();
        arms.into_iter().all(|(guard, holds)| {
            if guard.predicate() != Some(Predicate::Membership)
                && (!in_pass || tables::selects_branch(program, guard.owner, guard.used))
            {
                return true;
            }
            let mut queries = Vec::new();
            crate::values::type_queries::outermost_type_queries(&guard, &mut queries);
            let selects = self.pass_selects(&guard, &queries);
            matches!(selects, Selects::Open) || selects.admits(holds)
        })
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
        if self.env.instance().is_empty() && self.modes.judges_for_instances() {
            let program = self.env.program;
            let site = tables::branch_site(program, branch.owner, branch.used);
            program.skip_branch(site);
        }
    }
}

/// The first kind of fault in the types that `written` holds, of a branch of
/// `owner`, with what an instance gives its generic parameters.
fn faults<'t>(
    program: &Program,
    owner: OwnerId,
    written: impl Iterator<Item = (Location, &'t Type)>,
    mut within: impl FnMut(TermKey) -> bool,
    (map, packs): (&[(Location, &Argument)], &PackTypes<'_>),
) -> Diagnostics {
    let project = |ty: &Type| packs.project(ty, map).ok();
    let mut reports = Diagnostics::new();
    crate::type_values::written_deltas(program, owner, &mut within, project, &mut reports);
    if !reports.has_errors() {
        instance_types::branch_types(program, written, (map, packs), project, &mut reports);
    }
    if !reports.has_errors() {
        crate::key_types::written_keys(program, owner, within, project, &mut reports);
    }
    reports
}

/// The generic declarations with a branch that only an instance selects by a
/// test of a type. Fed to the instance walk.
pub(in crate::values) fn instance_declarations(program: &Program) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for (declaration, declared) in unit.declarations.iter().enumerate() {
            let generic = matches!(unit.details.get(declaration),
                Some(Detail::Callable(signature)) if !signature.generics.is_empty());
            let owner = declared.typing_owner();
            if generic && !tables::unjudged_branches(program, owner).is_empty() {
                found.push((module, declaration));
            }
        }
    }
    found
}

/// CTRL-16, GEN-7j: check keys in each selected pass of an `instantiate`
/// request. Return the branches excluded from the ordinary body check.
pub(in crate::values) fn check_branch_keys(
    program: &Program,
    callee: (usize, usize),
    map: &[(Location, &Argument)],
    packs: &PackTypes<'_>,
    diagnostics: &mut Diagnostics,
) -> Vec<Site> {
    // GEN-8: only a single trailing positional pack can be given by
    // a request. Omission or a lone hole retains that slot. A call
    // supplying an empty pack goes directly to InstanceBranches::of.
    let none = PackTypes::new(&[], &[]);
    let packs = match packs.bindings() {
        [(_, pack)] if matches!(pack.types.as_slice(), [] | [Type::Unknown | Type::Hole]) => &none,
        _ => packs,
    };
    // GEN-8a, GEN-7e: after defaults and requires, an omitted type
    // has the same status as a hole. In particular it cannot select
    // an operator's generic fallback just because it still has a name.
    let unknown = Argument::Type(Type::Unknown);
    let unit = &program.modules[callee.0];
    let mut given = map.to_vec();
    let Some(Detail::Callable(signature)) = unit.details.get(callee.1) else {
        return Vec::new();
    };
    let mut supplied = Vec::new();
    let mut supplied_packs = Vec::new();
    // GEN-8, TYPE-18: a query anywhere in the request belongs to the
    // request owner, even inside a struct application or a pack entry.
    if let Some(at) = request_query(map, packs)
        && let Some(site) = program.retained_operand(at)
        && let Some(module) = program.module_of(site.owner)
        && let Some(file) = module
            .files
            .iter()
            .position(|source| source.file == at.file)
    {
        let item = crate::program::Declaration::stand_in(
            "instantiate",
            at,
            file,
            program.body_tree.owner(site.owner).span(),
            Some(site.owner),
            false,
        );
        let empty = crate::Signature {
            generics: vec![],
            parameters: vec![],
            result: None,
            reference: false,
        };
        tables::project_operand(module, &[], false, Clone::clone, Clone::clone, |tables| {
            let mut silent = Diagnostics::new();
            let mut typer = Typer::bare(program, module, &item, &empty, tables, &mut silent);
            for &(slot, argument) in map {
                let resolved = match argument {
                    Argument::Type(ty) => Argument::Type(typer.resolve_deferred_in_type(at, ty)),
                    Argument::Constant(value) => {
                        let expected =
                            signature
                                .generics
                                .iter()
                                .find(|p| p.at == slot)
                                .and_then(|p| match &p.kind {
                                    GenericKind::Value(ty) => {
                                        Some(crate::declared::substitute_within(ty, map))
                                    }
                                    _ => None,
                                });
                        let mut constant = value.clone();
                        constant.value =
                            typer.resolve_deferred_value(at, &value.value, expected.as_ref(), None);
                        Argument::Constant(constant)
                    }
                    Argument::NoResult => Argument::NoResult,
                };
                supplied.push((slot, resolved));
            }
            for &(_, pack) in packs.bindings() {
                let mut resolved = pack.clone();
                for ty in &mut resolved.types {
                    *ty = typer.resolve_deferred_in_type(at, ty);
                }
                supplied_packs.push(resolved);
            }
        });
        given = supplied.iter().map(|(at, arg)| (*at, arg)).collect();
    }
    let projected;
    let packs = if supplied_packs.is_empty() {
        packs
    } else {
        projected = PackTypes::new(&signature.generics, &supplied_packs);
        &projected
    };
    for parameter in &signature.generics {
        if parameter.kind == GenericKind::Type && !map.iter().any(|(at, _)| *at == parameter.at) {
            given.push((parameter.at, &unknown));
        }
    }
    // UNIT-8: a request makes no call, so it takes no default.
    let mut branches =
        InstanceBranches::of(program, callee, &given, packs, &[]).without_defaults(program, callee);
    for (branch, region, pass) in branches.annotation_passes(program) {
        let within = branches.written_in_pass(program, branch, region);
        let map = with_pass(&given, pass);
        crate::key_types::written_keys(
            program,
            branch.owner,
            within,
            |ty| packs.project(ty, &map).ok(),
            diagnostics,
        );
    }
    for (branch, _) in &branches.selected {
        if !branches.left_out.contains(branch) {
            branches.left_out.push(*branch);
        }
    }
    branches.left_out
}

/// TYPE-18: find a retained operand for the common request scope.
/// Generic defaults have their own readers and do not supply this scope.
fn request_query(map: &[(Location, &Argument)], packs: &PackTypes<'_>) -> Option<Location> {
    let site = std::cell::Cell::new(None);
    let query = |constant: &crate::types::Constant| {
        if let ConstantValue::DeferredTypeQuery(at) = constant.value {
            site.set(Some(at));
            return true;
        }
        false
    };
    let inside = |ty: &Type| ty.any_part(&|_| false, &query);
    if !map.iter().any(|(_, arg)| match arg {
        Argument::Constant(constant) => query(constant),
        Argument::Type(ty) => inside(ty),
        Argument::NoResult => false,
    }) {
        for (_, pack) in packs.bindings() {
            if pack.types.iter().any(inside) {
                break;
            }
        }
    }
    site.get()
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
    /// A number of a graph's range, one of so many (CTRL-16).
    Number(Location, Argument, usize),
}

impl PassBinding {
    fn at(&self) -> Location {
        match self {
            Self::FieldName(at, _)
            | Self::PackKey(at, ..)
            | Self::FieldValue(at, _)
            | Self::Item(at, _)
            | Self::Number(at, ..) => *at,
        }
    }

    fn is_number(&self) -> bool {
        matches!(self, Self::Number(..))
    }

    /// CTRL-16: only a field, pack or range pass selects by a constant guard.
    fn unrolled(&self) -> bool {
        matches!(
            self,
            Self::FieldName(..) | Self::PackKey(..) | Self::Number(..)
        )
    }
}

/// The branches that tests of a type select in one instance, as its arguments
/// alone tell (CTRL-16, GEN-7j condition 2).
pub(in crate::values) struct InstanceBranches {
    /// Those it judges, each with the pass that selects it.
    selected: Vec<(Site, Pass)>,
    /// The others: not selected, or left open by an `instantiate` request.
    left_out: Vec<Site>,
    /// Those of the others that a pass leaves open, each with that pass.
    undecided: Vec<(Site, Pass)>,
    /// The arms and loop bodies that a constant can leave out (CTRL-16).
    regions: Vec<Region>,
}

/// CTRL-16, GEN-7j: an arm of an `if` that a pack's key or the constant name of
/// a pass decides, or the body of a loop.
struct Region {
    at: Location,
    /// The passes that compose it.
    passes: Vec<Pass>,
    /// Those in which what decides it is not known.
    open: Vec<Pass>,
}

impl Region {
    fn new(at: Location) -> Self {
        Self {
            at,
            passes: Vec::new(),
            open: Vec::new(),
        }
    }
}

/// Whether `at` is written inside `outer`.
fn within(outer: Location, at: Location) -> bool {
    outer.file == at.file && outer.span.start <= at.span.start && at.span.end <= outer.span.end
}

/// Whether an instance reads a place in a pass, as the branches around it tell.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    Read,
    LeftOut,
    Open,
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
    /// decided, with the arguments `map` and the packs `packs`, and whether it
    /// composes what is written at `places`.
    pub(in crate::values) fn of(
        program: &Program,
        (module, declaration): (usize, usize),
        map: &[(Location, &Argument)],
        packs: &PackTypes<'_>,
        places: &[Location],
    ) -> Self {
        Self::read(program, (module, declaration), (map, packs), places, false)
    }

    /// [`Self::of`], or, with `at_declaration`, for the declaration itself.
    fn read(
        program: &Program,
        (module, declaration): (usize, usize),
        (map, packs): (&[(Location, &Argument)], &PackTypes<'_>),
        places: &[Location],
        at_declaration: bool,
    ) -> Self {
        let unit = &program.modules[module];
        let declared = &unit.declarations[declaration];
        let owner = declared.typing_owner();
        let mut branches = Self {
            selected: Vec::new(),
            left_out: tables::unjudged_branches(program, owner),
            undecided: Vec::new(),
            regions: Vec::new(),
        };
        let Some(Detail::Callable(declared_signature)) = unit.details.get(declaration) else {
            return branches;
        };
        let iterations = tables::iterations(program, owner);
        let (on_keys, bodies) = asked_regions(program, owner, &iterations, &branches, places);
        if branches.left_out.is_empty() && on_keys.is_empty() && bodies.is_empty() {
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
        let loops = iterations
            .into_iter()
            .map(|node| (node.used.term, node))
            .collect();
        let mut reader = BranchReader {
            env,
            module,
            locals,
            map,
            packs,
            loops,
            declared: at_declaration,
            live: HashSet::new(),
            answered: RefCell::default(),
        };
        // Outer conditionals come first, so what is around one is known.
        let tests = tables::type_test_conditionals(program, owner);
        if !reader.loops.is_empty() {
            reader.live = reader.pass_inputs(&tests);
            reader.live.extend(reader.pass_inputs(&on_keys));
            reader.live.extend(reader.pass_inputs(&bodies));
        }
        for conditional in tests {
            let site = tables::branch_site(program, owner, conditional.used);
            let Some(guard) = conditional.guard().map(ungrouped) else {
                continue;
            };
            let arms = [true, false].map(|holds| {
                let branch = conditional.branch(holds)?;
                Some((holds, tables::branch_site(program, owner, branch.used)))
            });
            let arms = arms.into_iter().flatten();
            let mut open = Vec::new();
            let stopped = reader.visit_passes(&conditional, &mut branches, |pass, branches| {
                match branches.reach(program, site, &pass) {
                    Reach::Read => {}
                    Reach::LeftOut => return,
                    Reach::Open => return open.push(pass),
                }
                // CTRL-16: a field or pack key is a constant in its pass.
                // Restore the guard's bindings before reading it in this pass.
                let in_pass = !pass.is_empty();
                let selects = reader.read(&pass, in_pass.then_some(&guard), |typer, given| {
                    if in_pass {
                        typer.remember_type_queries_in(&guard);
                    }
                    typer.selects(&guard, given, packs)
                });
                for (holds, branch) in arms.clone() {
                    if selects.admits(holds) {
                        branches.selected.push((branch, pass.clone()));
                    }
                }
                if matches!(selects, Selects::Open) {
                    open.push(pass);
                }
            });
            open.extend(stopped);
            for (_, branch) in arms {
                let open = open.iter().map(|pass| (branch, pass.clone()));
                branches.undecided.extend(open);
            }
        }
        for conditional in on_keys {
            reader.arm_regions(&conditional, &mut branches);
        }
        for node in bodies {
            reader.loop_region(&node, &mut branches);
        }
        // One that the declaration judged is not judged again.
        let unjudged = std::mem::take(&mut branches.left_out);
        let selected = &branches.selected;
        let known = |site: &Site| selected.iter().any(|(at, _)| at == site);
        branches.left_out = unjudged.iter().copied().filter(|at| !known(at)).collect();
        branches.selected.retain(|(at, _)| unjudged.contains(at));
        branches
    }

    /// UNIT-8: leaves out the branches in the parameters' defaults of
    /// `callee`. An instance does not tell which of them its call takes, so
    /// each is judged where a call leaves the argument out
    /// ([`Self::in_default`]).
    pub(in crate::values) fn without_defaults(
        mut self,
        program: &Program,
        callee: (usize, usize),
    ) -> Self {
        let owner = program.modules[callee.0].declarations[callee.1].typing_owner();
        let defaults: Vec<_> = (program.body_tree.owner(owner).roots.iter())
            .filter(|(slot, _)| matches!(slot, Slot::ParamDefault(_) | Slot::ConfigDefault(_)))
            .map(|(_, root)| {
                let origin = root.at;
                tables::place(program, Site { owner, origin })
            })
            .collect();
        let left_out = &mut self.left_out;
        self.selected.retain(|(branch, _)| {
            let at = tables::place(program, *branch);
            let in_default = defaults.iter().any(|default| within(*default, at));
            if in_default && !left_out.contains(branch) {
                left_out.push(*branch);
            }
            !in_default
        });
        self
    }

    /// UNIT-8: keeps, of the selected branches, those written in `default`,
    /// which a call takes.
    pub(in crate::values) fn in_default(mut self, program: &Program, default: Location) -> Self {
        self.selected
            .retain(|(branch, _)| within(default, tables::place(program, *branch)));
        self
    }

    /// Whether the instance reads what is written at `site` in `pass`: every
    /// branch around it is selected there.
    fn reach(&self, program: &Program, site: Site, pass: &Pass) -> Reach {
        // The loops around the outer branch are the first of these.
        let holds = |branches: &[(Site, Pass)], around: Site| {
            (branches.iter()).any(|(at, outer)| *at == around && pass.starts_with(outer))
        };
        let mut reach = Reach::Read;
        for &around in &self.left_out {
            if !program.body_tree.contains_site(around, site) || holds(&self.selected, around) {
                continue;
            }
            if !holds(&self.undecided, around) {
                return Reach::LeftOut;
            }
            reach = Reach::Open;
        }
        reach
    }

    /// CTRL-16, GEN-7a: what the declaration of `callee` itself composes, its
    /// generic parameters not known.
    pub(in crate::values) fn at_declaration(
        program: &Program,
        callee: (usize, usize),
        places: &[Location],
    ) -> Self {
        let unknown = Argument::Type(Type::Unknown);
        let map: Vec<_> = match program.modules[callee.0].details.get(callee.1) {
            Some(Detail::Callable(signature)) => (signature.generics.iter())
                .filter(|parameter| parameter.kind == GenericKind::Type)
                .map(|parameter| (parameter.at, &unknown))
                .collect(),
            _ => Vec::new(),
        };
        let packs = PackTypes::new(&[], &[]);
        Self::read(program, callee, (&map, &packs), places, true)
    }

    /// CTRL-16: whether what is written at `at` is composed: no arm or loop
    /// body around it is one that nothing selects or that has no pass.
    pub(in crate::values) fn composes(&self, at: Location) -> bool {
        (self.regions.iter())
            .filter(|region| within(region.at, at))
            .all(|region| !region.passes.is_empty() || !region.open.is_empty())
    }

    /// CTRL-16, GEN-7j: the innermost arm or loop holding an annotation
    /// supplies its full pass, including the keys of enclosing loops.
    /// Outside nested regions the selecting branch supplies the pass.
    fn annotation_passes<'a>(
        &'a self,
        program: &'a Program,
    ) -> impl Iterator<Item = (Site, Location, &'a Pass)> {
        self.selected.iter().flat_map(move |(branch, outer)| {
            let branch = *branch;
            let root = tables::place(program, branch);
            let nested = self
                .regions
                .iter()
                .filter(move |region| within(root, region.at))
                .flat_map(move |region| {
                    region
                        .passes
                        .iter()
                        .filter(move |pass| pass.starts_with(outer))
                        .map(move |pass| (branch, region.at, pass))
                });
            std::iter::once((branch, root, outer)).chain(nested)
        })
    }

    /// CTRL-16: a nested region owns its annotations even when it has
    /// zero passes. Nested type tests select their own branches separately.
    fn written_in_pass<'a>(
        &'a self,
        program: &'a Program,
        branch: Site,
        scope: Location,
    ) -> impl Fn(TermKey) -> bool + 'a {
        let written = program.written_in_branch(branch);
        move |key| {
            if !written(key) {
                return false;
            }
            let at = tables::place(program, program.body_tree.term_site(key));
            within(scope, at)
                && !self.regions.iter().any(|inner| {
                    inner.at != scope && within(scope, inner.at) && within(inner.at, at)
                })
        }
    }

    /// GEN-7a, condition 5: whether only an instance tells if what is written
    /// at `at` is composed.
    pub(in crate::values) fn awaits_instance(&self, at: Location) -> bool {
        (self.regions.iter()).any(|region| {
            !region.open.is_empty() && region.passes.is_empty() && within(region.at, at)
        })
    }

    /// Whether each instance judges the term with the rest of the body: it is in
    /// no branch that a test of a type selects.
    pub(in crate::values) fn leave_to_each_instance(
        &self,
        program: &Program,
        key: TermKey,
    ) -> bool {
        let holds = |branch: &Site| program.body_tree.contains_term(*branch, key);
        let mut selected = self.selected.iter().map(|(branch, _)| branch);
        !(selected.any(holds) || self.left_out.iter().any(holds))
    }

    /// The first fault in the types of a selected branch: its deltas, what
    /// makes a type none, its keys (as [`Typer::branch_types_stand`]) and its
    /// sizes (TYPE-10, TYPE-11). One rejects the instance (ERR-9).
    pub(in crate::values) fn reports(
        &self,
        program: &Program,
        (module, declaration): (usize, usize),
        map: &[(Location, &Argument)],
        packs: &PackTypes<'_>,
    ) -> Diagnostics {
        let unit = &program.modules[module];
        let name = &unit.declarations[declaration].name;
        for (branch, region, pass) in self.annotation_passes(program) {
            let within = self.written_in_pass(program, branch, region);
            let map = &with_pass(map, pass)[..];
            let written = program.types_in_branch(branch, &within);
            let mut reports = faults(program, branch.owner, written.each(), within, (map, packs));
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
    /// selected branch of `made`, or by one that a loop pass of `checked`, its
    /// reading, has, as the instance has it: the walk holds it to its
    /// `requires`, and what its own fields apply to theirs, at any depth.
    pub(in crate::values) fn applied(
        &self,
        program: &Program,
        made: &Made,
        (map, packs, checked): (
            &[(Location, &Argument)],
            &PackTypes<'_>,
            Option<&crate::instance::CheckedInstance>,
        ),
        discovered: &mut Vec<Made>,
    ) {
        let unit = &program.modules[made.callee.0];
        let test_only = unit.declarations[made.callee.1].test_only;
        let scope = crate::TestCandidateScope::of(program, unit, test_only);
        let scope = scope.or(made.test_candidates);
        for (at, ty) in checked.into_iter().flat_map(|read| &read.branch_types) {
            if self.composes(*at) {
                applied_in(program, ty, *at, scope, discovered);
            }
        }
        self.applied_in_branches(program, scope, (map, packs), discovered);
    }

    /// GEN-3: the part of [`Self::applied`] that the written types give, with
    /// the candidates of `scope` in view.
    pub(in crate::values) fn applied_in_branches(
        &self,
        program: &Program,
        scope: Option<crate::TestCandidateScope>,
        (map, packs): (&[(Location, &Argument)], &PackTypes<'_>),
        discovered: &mut Vec<Made>,
    ) {
        for (branch, region, pass) in self.annotation_passes(program) {
            let within = self.written_in_pass(program, branch, region);
            let map = with_pass(map, pass);
            for (at, ty) in program.types_in_branch(branch, within).each() {
                if let Ok(ty) = packs.project(ty, &map)
                    && followed(&ty)
                {
                    applied_in(program, &ty, at, scope, discovered);
                }
            }
        }
    }
}

/// The conditionals and the loops of `owner`, those among `iterations`, whose
/// regions are asked for: one that holds one of `places`, or that is in or
/// around a branch of `branches`.
fn asked_regions(
    program: &Program,
    owner: OwnerId,
    iterations: &[SourceUse],
    branches: &InstanceBranches,
    places: &[Location],
) -> (Vec<SourceUse>, Vec<SourceUse>) {
    let store = &program.body_tree;
    let asked = |used: Use| {
        let site = tables::branch_site(program, owner, used);
        let at = tables::place(program, site);
        places.iter().any(|&place| within(at, place))
            || branches.left_out.iter().any(|&branch| {
                store.contains_site(branch, site) || store.contains_site(site, branch)
            })
    };
    let mut on_keys = tables::pack_key_conditionals(program, owner);
    on_keys.retain(|node| {
        let arms = [true, false].into_iter().filter_map(|yes| node.branch(yes));
        arms.map(|arm| arm.used).any(asked)
    });
    let bodies = iterations.iter().filter(|node| {
        let body = node.iteration_body();
        body.is_some_and(|body| asked(body.used))
    });
    (on_keys, bodies.cloned().collect())
}

/// Whether `guard` holds names, literals and operators alone.
fn plain(guard: &SourceUse) -> bool {
    guard.operations().all(|part| {
        part.is_name()
            || matches!(
                part.term(),
                Term::Atom(_)
                    | Term::Apply {
                        head: Head::Identity(CoreName::Binary(_) | CoreName::Unary(_)),
                        ..
                    }
            )
    })
}

/// The arguments and loop bindings of this instance in `pass`.
fn with_pass<'a>(
    map: &[(Location, &'a Argument)],
    pass: &'a Pass,
) -> Vec<(Location, &'a Argument)> {
    let keys = pass.iter().filter_map(|binding| match binding {
        PassBinding::FieldName(at, argument)
        | PassBinding::PackKey(at, argument, _)
        | PassBinding::FieldValue(at, argument)
        | PassBinding::Number(at, argument, _) => Some((*at, argument)),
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
                ordinary: false,
                constant: None,
                function: None,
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
    /// Whether this reads the declaration itself, for no instance.
    declared: bool,
    /// Iteration bindings that can affect selection or a judged type.
    live: HashSet<Location>,
    /// Whether core has the operators of a guard that [`plain`] admits, as
    /// last read, with the bindings of that pass other than numbers.
    answered: RefCell<HashMap<TermId, (Pass, bool)>>,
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
        // TIME-1: a loop in a hook reads its held items. A nested
        // TYPE-18 operand still clears the hook while reading its type.
        let result = typer.with_position(Modes::HOOK, hook, |typer| read(typer, &given));
        typer.take_back(mark, false);
        result
    }

    /// CTRL-16: walk from outside in. A guard sees only loops that enclose
    /// that guard. An unselected arm never needs its inner loop's domain.
    /// Gives the passes in which a guard or a domain on the way is not known,
    /// each as far as it is.
    fn visit_passes(
        &self,
        test: &SourceUse,
        branches: &mut InstanceBranches,
        mut visit: impl FnMut(Pass, &mut InstanceBranches),
    ) -> Vec<Pass> {
        let mut open = Vec::new();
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
                        let selects = self.guard_selects(&pass, guard, queries);
                        if !selects.admits(*holds) {
                            if matches!(selects, Selects::Open) {
                                open.push(pass);
                            }
                            continue 'next;
                        }
                    }
                    Enclosing::Loop(node, used) => {
                        let mut children = Vec::new();
                        let known = match branches.reach(program, node.site(), &pass) {
                            Reach::Read => self.expand(node, &pass, *used, &mut children),
                            Reach::LeftOut => true,
                            Reach::Open => false,
                        };
                        if !known {
                            open.push(pass);
                        }
                        pending.extend(children.into_iter().rev().map(|child| (index + 1, child)));
                        continue 'next;
                    }
                }
            }
            visit(pass, branches);
        }
        open
    }

    /// CTRL-16, GEN-4a: what `guard`, with the type queries `queries`, selects
    /// in `pass`. In a range's pass an operator that the program adds is its
    /// own code, as the body reader has it, and leaves out neither arm.
    fn guard_selects(&self, pass: &Pass, guard: &SourceUse, queries: &[SourceUse]) -> Selects {
        if pass.iter().any(PassBinding::is_number)
            && !Typer::holds_pack_membership(guard)
            && !self.answered_by_core(pass, guard)
        {
            return Selects::Both;
        }
        let scope = (!queries.is_empty()).then_some(guard);
        self.read(pass, scope, |typer, _| typer.pass_selects(guard, queries))
    }

    /// Whether core has the operators of `guard` in `pass`. The number of a
    /// range has one type in every pass, so a plain guard is read once for all.
    fn answered_by_core(&self, pass: &Pass, guard: &SourceUse) -> bool {
        let read = || {
            self.read(pass, Some(guard), |typer, _| {
                let checked = typer.lexical_read(|typer| typer.condition(guard));
                typer.answered_by_core(&checked)
            })
        };
        if !plain(guard) {
            return read();
        }
        let others = pass.iter().filter(|binding| !binding.is_number());
        let others: Pass = others.cloned().collect();
        let term = guard.used.term;
        if let Some((known, core)) = self.answered.borrow().get(&term)
            && *known == others
        {
            return *core;
        }
        let core = read();
        self.answered.borrow_mut().insert(term, (others, core));
        core
    }

    /// CTRL-16: adds to `branches` the arms of `conditional`, an `if` on a
    /// pack's key or on the constant name of a pass.
    fn arm_regions(&self, conditional: &SourceUse, branches: &mut InstanceBranches) {
        let program = self.env.program;
        let Some(guard) = conditional.guard().map(ungrouped) else {
            return;
        };
        let site = tables::branch_site(program, conditional.owner, conditional.used);
        let on_key = guard.predicate() == Some(Predicate::Membership);
        let mut queries = Vec::new();
        crate::values::type_queries::outermost_type_queries(&guard, &mut queries);
        let mut arms: Vec<_> = ([true, false].into_iter())
            .filter_map(|holds| {
                let arm = conditional.branch(holds)?;
                let arm = tables::branch_site(program, arm.owner, arm.used);
                Some((holds, Region::new(tables::place(program, arm))))
            })
            .collect();
        let stopped = self.visit_passes(conditional, branches, |pass, branches| {
            // A name that is no constant leaves out neither arm (CTRL-16).
            let selects = match branches.reach(program, site, &pass) {
                Reach::LeftOut => return,
                Reach::Open => Selects::Open,
                Reach::Read if !on_key && !pass.iter().any(PassBinding::unrolled) => Selects::Both,
                Reach::Read => self.guard_selects(&pass, &guard, &queries),
            };
            for (holds, region) in &mut arms {
                if selects.admits(*holds) {
                    region.passes.push(pass.clone());
                } else if matches!(selects, Selects::Open) {
                    region.open.push(pass.clone());
                }
            }
        });
        for (_, mut region) in arms {
            region.open.extend(stopped.iter().cloned());
            branches.regions.push(region);
        }
    }

    /// CTRL-15/16, GEN-7j: adds to `branches` the body of the loop `node`,
    /// which composes nothing where it has no pass.
    fn loop_region(&self, node: &SourceUse, branches: &mut InstanceBranches) {
        let program = self.env.program;
        let Some(body) = node.iteration_body() else {
            return;
        };
        let body = tables::branch_site(program, body.owner, body.used);
        let mut region = Region::new(tables::place(program, body));
        let used = self.uses_binding(node);
        let stopped = self.visit_passes(node, branches, |pass, branches| {
            let known = match branches.reach(program, node.site(), &pass) {
                Reach::Read => self.expand(node, &pass, used, &mut region.passes),
                Reach::LeftOut => true,
                Reach::Open => false,
            };
            if !known {
                region.open.push(pass);
            }
        });
        region.open.extend(stopped);
        branches.regions.push(region);
    }

    /// CTRL-15/16, GEN-7j: trace the same dependencies as lexical
    /// replay. A let which merely copies a name and is never read cannot
    /// distinguish passes. Use one set for the whole owner so an inner
    /// pass has the same prefix as the outer branch which admitted it.
    fn pass_inputs(&self, tests: &[SourceUse]) -> HashSet<Location> {
        let program = self.env.program;
        let mut live = HashSet::new();
        for test in tests {
            let body = test.body();
            let mut needed = HashSet::new();
            let mut references = |used: Use, needed: &mut HashSet<Location>| {
                for reference in walk::references(body, used) {
                    if let Some(Binding::Local { at, .. }) =
                        program.binding_of(test.owner, reference)
                    {
                        // GEN-17: a pack key is a generic binding.
                        // Match all loop names by declaration location.
                        live.insert(*at);
                        needed.insert(*at);
                    }
                }
            };
            if let Some(guard) = test.guard() {
                references(guard.used, &mut needed);
            }
            if let Some(domain) = test.iteration_domain() {
                references(domain.used, &mut needed);
            }
            for (parent, edge) in
                std::iter::successors(test.parent_edge(), |(p, _)| p.parent_edge())
            {
                if edge == Edge::Body
                    && let Some(domain) = parent.iteration_domain()
                {
                    references(domain.used, &mut needed);
                }
            }
            // A pack member or size in a written type can depend on a
            // key even where no enclosing guard mentions it.
            for branch in [true, false]
                .into_iter()
                .filter_map(|side| test.branch(side))
            {
                let site = tables::branch_site(program, test.owner, branch.used);
                let written = program.types_in_branch(site, program.written_in_branch(site));
                for key in written
                    .types
                    .iter()
                    .map(|(key, _)| key)
                    .chain(written.given.iter().map(|(key, _)| key))
                {
                    let term = key.term();
                    references(
                        Use {
                            term,
                            at: body.term_site(term),
                        },
                        &mut needed,
                    );
                }
            }
            self.path(test, needed, references);
        }
        live
    }

    fn uses_binding(&self, node: &SourceUse) -> bool {
        let Term::Iterate { binders, .. } = node.term() else {
            return true;
        };
        binders
            .iter()
            .filter_map(|binder| binder.name.as_ref())
            .any(|name| self.live.contains(&Location::new(self.env.file, name.span)))
    }

    /// GEN-17, CTRL-12/15: give each pass its bindings, including the
    /// key or field name where known. An open domain supplies
    /// no passes, and gives false.
    fn expand(&self, node: &SourceUse, pass: &Pass, used: bool, next: &mut Vec<Pass>) -> bool {
        let Term::Iterate {
            kind: IterationKind::Each,
            binders,
            ..
        } = node.term()
        else {
            next.push(pass.clone());
            return true;
        };
        let Some(domain) = node.iteration_domain().map(ungrouped) else {
            return false;
        };
        let binding = |i: usize| {
            Some(Location::new(
                self.env.file,
                binders.get(i)?.name.as_ref()?.span,
            ))
        };
        let Some(name) = binding(0) else {
            return false;
        };
        // UNIT-10, GEN-17: the resolver distinguishes an ordinary
        // function called types from a pack view in a for statement.
        if self.env.program.is_pack_key_loop(node.owner, node.used)
            || (node.pack_comprehension() && pack_operand(&domain).is_some())
        {
            return self.read(pass, None, |typer, _| {
                let pack = typer.iterable_pack(&domain);
                if let Some(pack) = pack {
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
                pack.is_some()
            });
        }
        if is_range(&domain)
            && let Some(known) = self.expand_range(&domain, name, pass, used, next)
        {
            return known;
        }
        // CTRL-17, GEN-7e: even a single recorded sequence may come
        // from a provisional call. Read the domain in this instance.
        self.read(pass, Some(&domain), |typer, given| {
            let sequence = typer.lexical_read(|typer| typer.loop_iterable(&domain));
            let Ok(ty) = self.packs.project(&sequence.ty, given) else {
                return false;
            };
            // TIME-4: a hook can hold a child endpoint for a one-name loop.
            let ty = match ty {
                Type::Endpoint(payload) => *payload,
                ty => ty,
            };
            if matches!(
                ty,
                Type::Parameter { .. } | Type::PackMember { .. } | Type::Unknown | Type::Hole
            ) {
                return false;
            }
            // CTRL-15, GEN-7j: a list of no element has no pass. The
            // declaration leaves a size of its own parameters to instances.
            if let Type::List {
                size: Some(size), ..
            } = &ty
            {
                match size.value {
                    ConstantValue::Int(0) => return true,
                    ConstantValue::Int(_) => {}
                    _ if self.declared => return false,
                    _ => {}
                }
            }
            let program = self.env.program;
            let Some(types) = program.field_types(&ty) else {
                // CTRL-12/15: an ordinary loop needs only item types.
                // The body reader owns sequence and arity diagnostics.
                let mut inner = pass.clone();
                let items = iteration_types(&ty, binders.len()).unwrap_or_default();
                for i in 0..binders.len() {
                    if let Some(at) = binding(i) {
                        let item = items.get(i).copied().unwrap_or(&Type::Unknown);
                        let item = if typer.modes.hook().is_some() {
                            held_type(program, item)
                        } else {
                            item.clone()
                        };
                        inner.push(PassBinding::Item(at, item.without_key_parts()));
                    }
                }
                next.push(inner);
                return true;
            };
            // TYPE-4: field_types returns the layout in member order.
            let Type::Named {
                module,
                declaration,
                ..
            } = ty
            else {
                return false;
            };
            let Detail::Struct(layout) = &program.modules[module].details[declaration] else {
                return false;
            };
            for (field, ty) in layout.members.iter().zip(types) {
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
            true
        })
    }

    /// EXPR-16, GEN-8c: the passes of `domain`, a range that binds `name`, as
    /// [`Self::expand`] gives them. `None` where one reading stands for all.
    fn expand_range(
        &self,
        domain: &SourceUse,
        name: Location,
        pass: &Pass,
        used: bool,
        next: &mut Vec<Pass>,
    ) -> Option<bool> {
        let folded = self.read(pass, None, |typer, _| typer.range_bounds(domain));
        if folded.is_none() && !domain.has_value_operator() {
            return None;
        }
        // GEN-4a, GEN-8c: what the program's own code gives is not what the
        // constant reader folds, and is run.
        let bounds = self.read(pass, Some(domain), |typer, _| {
            let sequence = typer.lexical_read(|typer| typer.loop_iterable(domain));
            if folded.is_some() && typer.bounds_answered_by_core(&sequence) {
                folded
            } else {
                typer.passes_over(domain, &sequence)
            }
        })?;
        let numbers = match bounds {
            RangePasses::Known(numbers) => numbers,
            // GEN-7j: the declaration leaves its own parameters' to instances.
            RangePasses::InInstance if self.declared => return Some(false),
            RangePasses::InInstance | RangePasses::TooMany => return None,
        };
        if numbers.is_empty() {
            return Some(true);
        }
        // The body reader unrolls a graph's range alone, up to the same number
        // of passes in all.
        if self.env.declaration_phase() != Some(Phase::Graph) {
            return None;
        }
        let around = pass.iter().map(|binding| match binding {
            PassBinding::Number(_, _, count) => *count,
            _ => 1,
        });
        let around = around.fold(1, usize::saturating_mul);
        let count = usize::try_from(i128::from(numbers.end) - i128::from(numbers.start)).ok()?;
        if count.saturating_mul(around) > crate::INSTANCES {
            return None;
        }
        for number in numbers.take(if used { count } else { 1 }) {
            let mut inner = pass.clone();
            inner.push(PassBinding::Number(name, integer(number), count));
            next.push(inner);
        }
        Some(true)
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
            let local = typer.declare(&parameter.name, parameter.at, kind, ty, true);
            if self.env.declaration_phase() == Some(Phase::Graph)
                && !parameter.constant
                && !matches!(parameter.ty, Type::Function(_))
            {
                typer.flow.settle_category(local, ValueCategory::Connection);
            }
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
                            && let Some((call, Edge::Callee | Edge::Input(_))) =
                                parent.parent_edge()
                        {
                            for (_, arg) in crate::values::operands::arguments_of(&call) {
                                if arg.used.term != parent.used.term {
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
                    // the true side of && and the false side of ||. A
                    // configured link always evaluates it (EXPR-20).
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
                        let holds = *op == BinaryOperator::And;
                        if self.env.declaration_phase() == Some(Phase::Graph)
                            && let Some(right) = parent.operand(Operand::Right)
                        {
                            references(right.used, &mut needed);
                            replay.push(Replay::Link(left, right, holds));
                        } else {
                            replay.push(Replay::Guard(left, holds));
                        }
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
    Link(SourceUse, SourceUse, bool),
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
                    typer.lexical_read(|typer| {
                        if !typer.replay_pack(&local) && !typer.bind_let_input(&local) {
                            typer.statement(&local);
                        }
                    });
                }
            }
            Self::Preceding(statement) => {
                // ERR-3, ERR-12, EXPR-34, TIME-4: replay the same surviving
                // proofs as a block, without keeping the statement's locals.
                let mark = typer.mark();
                let frame = typer.flow.proof_frame();
                typer.lexical_read(|typer| typer.statement(&statement));
                let facts = typer.flow.take_proofs(frame);
                typer.take_back(mark, false);
                typer.flow.prove(facts);
            }
            Self::Link(left, right, holds) => {
                // EXPR-6/20: a connection makes both operands eager. Probe
                // without the proof, then check that narrowing stays scalar.
                let mark = typer.mark();
                let scalar = typer.with_position(Modes::GRAPH, true, |typer| {
                    typer.with_position(Modes::PROBING_LOGIC, true, |typer| {
                        [&left, &right].into_iter().all(|operand| {
                            let value = typer.read_source(operand, Some(&BOOL));
                            typer.category(&value) == ValueCategory::Value
                        })
                    })
                });
                typer.take_back(mark, false);
                if scalar {
                    let frame = typer.flow.present().len();
                    Self::Guard(left, holds).restore(typer, pass);
                    let mark = typer.mark();
                    let value = typer.with_position(Modes::GRAPH, true, |typer| {
                        typer.read_source(&right, Some(&BOOL))
                    });
                    let eager = typer.category(&value) == ValueCategory::Connection;
                    typer.take_back(mark, false);
                    if eager {
                        typer.flow.cut_facts(frame);
                    }
                }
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
                let mut parameters = typer.anonymous_parameters(&function);
                if parameters.iter().any(|(_, ty)| ty.is_none()) {
                    let mark = typer.mark();
                    typer.lexical_read(|typer| callback_context(typer, &function, &mut parameters));
                    typer.take_back(mark, false);
                }
                for (name, ty) in parameters {
                    let at = Location::new(typer.env.file, name.span);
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

/// FN-7/17, GEN-2b: use the call reader's binding order, result place
/// and sibling evidence. A direct call supplies values by parameter slot.
/// An argument lambda takes the template of its own argument.
fn callback_context(
    typer: &mut Typer<'_>,
    function: &SourceUse,
    parameters: &mut [(crate::body::TokenSite, Option<Type>)],
) {
    let Some((call, edge @ (Edge::Callee | Edge::Input(_)))) = function.parent_edge() else {
        return;
    };
    // GEN-14: an explicit application may own a constructor arm.
    let target = call
        .parent_edge()
        .map(|(node, _)| node)
        .filter(|node| node.construction().used.term == call.used.term)
        .unwrap_or(call);
    let expected = match target.parent_edge() {
        Some((parent, Edge::Initializer)) => match parent.term() {
            Term::Bind { binder } => binder
                .annotation
                .and_then(|used| typer.written_type_at(parent.owner, used))
                .map(|ty| ty.into_owned()),
            _ => None,
        },
        Some((_, Edge::Value)) => typer.env.signature.result.clone(),
        _ => None,
    };
    let value = typer.read_source(&target, expected.as_ref());
    let ExprKind::Call { arguments, .. } = value.kind else {
        return;
    };
    for argument in arguments {
        if edge == Edge::Callee {
            if let Some((_, ty)) = argument.parameter.and_then(|i| parameters.get_mut(i)) {
                ty.get_or_insert(argument.value.ty);
            }
        } else if argument.value.at == function.at()
            && let Type::Function(template) = argument.value.ty
        {
            for ((_, ty), input) in parameters.iter_mut().zip(&template.parameters) {
                ty.get_or_insert_with(|| input.ty().clone());
            }
            break;
        }
    }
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
            PassBinding::Number(_, arg, count) => {
                typer.flow.enter_range_pass(at, arg.clone(), *count);
                Type::Scalar(Scalar::I64)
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
    /// FN-19: retain only a pack binding and its entry types for the
    /// trial. No declarations or initializer statements go to lowering.
    fn replay_pack(&mut self, local: &SourceUse) -> bool {
        let Term::Bind { binder } = local.term() else {
            return false;
        };
        let (Policy::Let, Some(name), Some(value)) = (binder.policy, &binder.name, binder.default)
        else {
            return false;
        };
        let source = local.to(value).ungrouped();
        let binding = if source.pack_comprehension() {
            if self.computed_spread_ready(&source) {
                let mut entries = Vec::new();
                self.computed_arguments(&source, &mut entries);
                BoundPack::Entries(
                    entries
                        .into_iter()
                        .map(|entry| {
                            let id = self.flow.declare_unnamed(Local {
                                at: entry.value.at,
                                name: String::new(),
                                ty: entry.value.ty.clone(),
                                kind: LocalKind::Let,
                                category: ValueCategory::Value,
                                holds: None,
                            });
                            (entry.key, id, Rc::new(entry.value))
                        })
                        .collect(),
                )
            } else {
                BoundPack::Deferred(Some(source))
            }
        } else if source.is_name()
            && let Some(id) = self.source_local(&source)
            && (self.flow.bound_packs().contains_key(&id)
                || self
                    .env
                    .signature
                    .parameters
                    .get(id)
                    .is_some_and(|p| p.pack.is_some() && self.flow.locals()[id].at == p.at))
        {
            BoundPack::Alias(self.pack_origin(id))
        } else {
            return false;
        };
        let at = Location::new(self.env.file, name.span);
        let alias = self.declare(&name.text, at, LocalKind::Let, Type::Unknown, true);
        self.flow.record_pack(alias, binding);
        true
    }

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

/// One instance of a callable, set up to read the types that its branches write.
pub(in crate::values) struct BranchInstance<'a> {
    /// The branches and the loop passes that the instance selects (CTRL-16).
    pub(in crate::values) branches: InstanceBranches,
    /// What the instance gives each generic parameter, by its declaration.
    pub(in crate::values) map: Vec<(Location, &'a Argument)>,
    /// The types and the keys that the instance gives each type pack (GEN-10).
    pub(in crate::values) packs: PackTypes<'a>,
    /// The candidates in view of what it writes (TST-1).
    pub(in crate::values) scope: Option<crate::TestCandidateScope>,
}

impl<'a> BranchInstance<'a> {
    /// The instance of `callee` with the given arguments, and whether it
    /// composes what is written at `places`. A test's own declaration sees the
    /// test's candidates, and any other those of the call, `test_candidates`
    /// (TST-1). `None` for what is no callable.
    pub(in crate::values) fn of(
        program: &Program,
        (callee, test_candidates): ((usize, usize), Option<crate::TestCandidateScope>),
        (generics, type_packs): Given<'a>,
        places: &[Location],
    ) -> Option<Self> {
        let unit = &program.modules[callee.0];
        let Some(Detail::Callable(signature)) = unit.details.get(callee.1) else {
            return None;
        };
        let test_only = unit.declarations[callee.1].test_only;
        let map: Vec<_> = (signature.generics.iter().map(|generic| generic.at))
            .zip(generics)
            .collect();
        let packs = PackTypes::new(&signature.generics, type_packs);
        Some(Self {
            branches: InstanceBranches::of(program, callee, &map, &packs, places),
            map,
            packs,
            scope: crate::TestCandidateScope::of(program, unit, test_only).or(test_candidates),
        })
    }
}

/// GEN-3, GEN-7j: adds to `discovered` each struct that `types`, those of the
/// branches an instance of `callee` selects, applies. The instance walk
/// holds what a struct's own fields apply to its `requires`, at any depth, as
/// for one written outside a branch. `at` is the call written outside every
/// generic body, and `here` the calls from it to the instance (GEN-7p).
pub(in crate::values) fn made_in_branches(
    program: &Program,
    callee: ((usize, usize), Option<crate::TestCandidateScope>),
    given: Given<'_>,
    types: &[(Location, Type)],
    (at, here): (Location, &Rc<MakingPath>),
    discovered: &mut Vec<Made>,
) {
    if types.is_empty() {
        return;
    }
    let places: Vec<_> = types.iter().map(|(written, _)| *written).collect();
    let Some(instance) = BranchInstance::of(program, callee, given, &places) else {
        return;
    };
    for (written, ty) in types {
        if !instance.branches.composes(*written) {
            continue;
        }
        let first = discovered.len();
        applied_in(program, ty, at, instance.scope, discovered);
        for made in &mut discovered[first..] {
            let call = MakingCall::new(program, made.callee, &made.generics, &[], *written);
            made.via = Some(MakingPath::new(call, Some(Rc::clone(here))));
        }
    }
}
