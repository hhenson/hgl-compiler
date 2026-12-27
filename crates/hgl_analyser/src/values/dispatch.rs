//! GEN-39c/d: choose at the program boundary, after typing. Calls keep
//! the public signature. The program carries the choices for later passes.

use super::fit::{is_or_inherits, known_same, parents_above};
use super::instantiations::dispatch_arguments;
use super::requirements::abstract_struct;
use super::selection::{Specific, alternative_specificity};
use super::tables::{BareReaders, BranchTables};
use super::{CallPackInputs, InstanceRequests};
use crate::declared::substitute_within;
use crate::hir::{Body, Expr, ExprKind, Stmt};
use crate::instance_set::{InstanceInputs, called_or_referenced, walk_nested_calls};
use crate::{
    Argument, Binding, DeclarationKind, Detail, DispatchTable, DispatchTarget, Module, NamedKind,
    Program, Role, ServiceInstances, Signature, TestCandidateScope, Type, codes, error,
};
use hgl_diagnostics::{Category, Diagnostics, Location};
use std::collections::BTreeSet;

type Id = (usize, usize);
type View = (usize, Option<usize>);

fn signature(program: &Program, (module, index): Id) -> Option<&Signature> {
    match program.modules[module].details.get(index)? {
        Detail::Callable(signature) => Some(signature),
        _ => None,
    }
}

fn selector(signature: &Signature) -> Option<(usize, &Type)> {
    let (slot, parameter) = signature.positional_parameters().next()?;
    match &parameter.ty {
        Type::Atomic(inner) => Some((slot, inner)),
        _ => None,
    }
}

/// The applied parent determines inheritance order. Its written form
/// breaks ties between applications of the same generic struct.
struct Match<'a> {
    target: DispatchTarget,
    pattern: &'a Type,
    signature: &'a Signature,
    applied: Type,
    rank: u8,
}

impl Match<'_> {
    fn before(&self, other: &Self, program: &Program) -> bool {
        if self.rank != other.rank {
            return self.rank > other.rank;
        }
        if known_same(&self.applied, &other.applied) != Some(true) {
            return is_or_inherits(program, &self.applied, &other.applied) == Some(true);
        }
        let bindings = |item: &Self| {
            item.target
                .generics
                .iter()
                .cloned()
                .map(Some)
                .collect::<Vec<_>>()
        };
        matches!(
            alternative_specificity(
                (self.pattern, &self.signature.generics, &bindings(self)),
                (other.pattern, &other.signature.generics, &bindings(other)),
            ),
            Specific::More
        )
    }
}

struct Judged {
    table: DispatchTable,
    missing: Vec<Type>,
    ambiguous: Vec<Type>,
}

impl Judged {
    fn report(&self, program: &Program, at: Location, diagnostics: &mut Diagnostics) {
        let dispatch = &self.table.dispatch;
        let (module, index) = dispatch.declaration;
        let mut name = program.modules[module].declarations[index].name.clone();
        if !dispatch.generics.is_empty() {
            let args = dispatch
                .generics
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>();
            name.push_str(&format!("<{}>", args.join(", ")));
        }
        for (types, code, message, rule) in [
            (
                &self.missing,
                codes::IMPL_MISSING,
                "has no implementation",
                "GEN-39d",
            ),
            (
                &self.ambiguous,
                codes::OPERATOR_AMBIGUOUS,
                "has ambiguous implementations",
                "GEN-39c",
            ),
        ] {
            if !types.is_empty() {
                let names = types.iter().map(ToString::to_string).collect::<Vec<_>>();
                diagnostics.emit(error(
                    Category::Operator,
                    code,
                    at,
                    format!("dispatch `{name}` {message} for {}", names.join(", ")),
                    rule,
                ));
            }
        }
    }
}

/// All roots of one test share its struct universe. Candidates declared
/// by its sibling tests are visible here too (TST-1).
struct Cover<'a> {
    program: &'a Program,
    view: View,
    scope: Option<TestCandidateScope>,
    structs: Vec<Type>,
    candidates: Vec<(Id, Id)>,
    tables: Vec<Judged>,
    open_binds: Vec<(Location, Id)>,
    applied: Vec<(usize, DispatchTarget)>,
}

impl Cover<'_> {
    fn judge(&self, dispatch: DispatchTarget) -> Option<Judged> {
        let program = self.program;
        let (module, index) = dispatch.declaration;
        let owner = &program.modules[module];
        let declared = &owner.declarations[index];
        let public = signature(program, dispatch.declaration)?;
        let (slot, root) = selector(public)?;
        let map = public
            .generics
            .iter()
            .map(|p| p.at)
            .zip(&dispatch.generics)
            .collect::<Vec<_>>();
        let root = substitute_within(root, &map);
        let default = owner.bodies[index].as_ref().map(|_| dispatch.clone());
        let mut choices = Vec::new();
        let mut missing = Vec::new();
        let mut ambiguous = Vec::new();
        let readers = BareReaders::new(program, owner);
        let mut silent = Diagnostics::new();
        let mut typer = readers.reader(declared, &mut silent);
        std::rc::Rc::make_mut(&mut typer.env).test_candidates = self.scope;
        for concrete in &self.structs {
            if is_or_inherits(program, concrete, &root) != Some(true) {
                continue;
            }
            let mut lineage = vec![concrete.clone()];
            parents_above(program, concrete, &mut |parent| {
                lineage.extend(parent.cloned());
                true
            });
            let mut admitted = Vec::new();
            for &(operator, id) in &self.candidates {
                if operator != dispatch.declaration {
                    continue;
                }
                let candidate = &program.modules[id.0].declarations[id.1];
                let Some(sig) = signature(program, id) else {
                    continue;
                };
                let Some((_, pattern)) = selector(sig) else {
                    continue;
                };
                for (depth, applied) in lineage.iter().enumerate() {
                    // GEN-39c.2: T binds C itself, never one of its parents.
                    let rank = match (pattern, applied) {
                        (Type::Parameter { .. }, _) if depth == 0 => 1,
                        (
                            Type::Named {
                                module,
                                declaration,
                                ..
                            },
                            Type::Named {
                                module: m,
                                declaration: d,
                                ..
                            },
                        ) if (module, declaration) == (m, d) => {
                            if depth == 0 {
                                2
                            } else {
                                0
                            }
                        }
                        _ => continue,
                    };
                    let implementation = ((candidate, sig), (declared, public));
                    let Some(generics) = typer.with_requirement_root(declared.at, |typer| {
                        dispatch_arguments(
                            typer,
                            implementation,
                            id,
                            &dispatch.generics,
                            slot,
                            applied,
                        )
                    }) else {
                        continue;
                    };
                    admitted.push(Match {
                        target: DispatchTarget {
                            declaration: id,
                            generics,
                        },
                        pattern,
                        signature: sig,
                        applied: applied.clone(),
                        rank,
                    });
                }
            }
            let mut best = admitted
                .iter()
                .filter(|item| !admitted.iter().any(|other| other.before(item, program)));
            let chosen = match (best.next(), best.next()) {
                (Some(_), Some(_)) => {
                    ambiguous.push(concrete.clone());
                    continue;
                }
                (Some(item), None) => &item.target,
                _ => match &default {
                    Some(block) => block,
                    None => {
                        missing.push(concrete.clone());
                        continue;
                    }
                },
            };
            choices.push((concrete.clone(), chosen.clone()));
        }
        Some(Judged {
            table: DispatchTable {
                program: self.view,
                dispatch,
                choices,
                default,
            },
            missing,
            ambiguous,
        })
    }
}

/// A call of a dispatch and a visit to its own default body are distinct
/// edges, even though they name the same declaration.
#[derive(Clone)]
struct Call {
    target: DispatchTarget,
    selector: Option<Type>,
    body: bool,
    answers: Vec<crate::hir::Answer>,
    packs: Vec<crate::hir::TypePackArgument>,
    entries: Vec<crate::hir::PackInput>,
}

impl Call {
    fn body(target: DispatchTarget) -> Self {
        Self {
            target,
            selector: None,
            body: true,
            answers: Vec::new(),
            packs: Vec::new(),
            entries: Vec::new(),
        }
    }

    /// CTRL-16, GEN-7j: even an empty shape tells the instance reader
    /// to select deferred type tests. None leaves their arms unread.
    fn inputs(&self, scope: Option<TestCandidateScope>) -> InstanceInputs<'_> {
        InstanceInputs {
            test_candidates: scope,
            type_packs: &self.packs,
            pack_inputs: Some(&self.entries),
            ..InstanceInputs::default()
        }
    }

    fn read(program: &Program, expr: &Expr) -> Option<Self> {
        let callee = called_or_referenced(expr)?;
        let id = callee.declaration()?;
        let target = DispatchTarget {
            declaration: id,
            generics: callee.generics().to_vec(),
        };
        let mut call = Self::body(target);
        call.packs = callee.type_packs().to_vec();
        if let ExprKind::Call { arguments, .. } = &expr.kind
            && arguments.iter().any(|argument| argument.pack.is_some())
            && let Some(sig) = signature(program, id)
        {
            call.entries = program.call_pack_inputs(callee, sig, arguments);
        }
        if let crate::hir::Callee::Function { requirements, .. }
        | crate::hir::Callee::Candidate { requirements, .. } = callee
        {
            call.answers.clone_from(requirements);
        }
        if program.modules[id.0].declarations[id.1].kind == DeclarationKind::Dispatch {
            call.body = false;
            if let ExprKind::Call { arguments, .. } = &expr.kind {
                let (slot, _) = selector(signature(program, id)?)?;
                if let Some(arg) = arguments.iter().find(|a| a.parameter == Some(slot)) {
                    let ty = match &arg.value.ty {
                        Type::Trace { cell, .. } => cell.as_ref(),
                        ty => ty,
                    };
                    if let Type::Atomic(inner) = ty {
                        call.selector = Some((**inner).clone());
                    }
                }
            }
        }
        Some(call)
    }
}

/// GEN-42: an eval expression includes its arguments and configuration.
/// Use the resolved reference so a qualified or aliased name works too.
fn name_at(module: &Module, at: Location, id: Id) -> Location {
    module
        .resolved_names()
        .map(|(_, _, used)| used)
        .filter(|used| {
            used.at.file == at.file
                && used.at.span.start >= at.span.start
                && used.at.span.end <= at.span.end
                && matches!(&used.binding, Binding::Declarations { module, declarations }
            if *module == id.0 && declarations.contains(&id.1))
        })
        .map(|used| used.at)
        .min_by_key(|at| at.span.start)
        .unwrap_or(at)
}

impl<'a> Cover<'a> {
    fn new(program: &'a Program, view: View) -> Self {
        let scope = TestCandidateScope::of(program, &program.modules[view.0], view.1.is_some());
        let mut cover = Self {
            program,
            view,
            scope,
            structs: Vec::new(),
            candidates: Vec::new(),
            tables: Vec::new(),
            open_binds: Vec::new(),
            applied: Vec::new(),
        };
        // GEN-39d.1: imports are transitive and exports are irrelevant.
        let mut pending = vec![view.0];
        let mut seen = BTreeSet::new();
        while let Some(m) = pending.pop() {
            if !seen.insert(m) {
                continue;
            }
            let module = &program.modules[m];
            pending.extend(
                module
                    .files
                    .iter()
                    .flat_map(|file| &file.imports)
                    .filter_map(|import| import.module),
            );
            for (i, decl) in module.declarations.iter().enumerate() {
                if let DeclarationKind::Implementation(Role::Temporal, Some(op)) = decl.kind
                    && program.modules[op.module].declarations[op.declaration].kind
                        == DeclarationKind::Dispatch
                    && TestCandidateScope::sees(program, scope, m, decl)
                {
                    cover.candidates.push(((op.module, op.declaration), (m, i)));
                }
                if decl.test_only && (view.1.is_none() || m != view.0)
                    || decl.test_owner.is_some() && (m, decl.test_owner) != view
                {
                    continue;
                }
                if let Some(owner) = decl.owner {
                    cover.written_types(owner);
                }
                if let Some(Detail::Struct(s)) = module.details.get(i)
                    && s.generics.is_empty()
                    && !s.parents.is_empty()
                {
                    cover.record(&Type::Named {
                        module: m,
                        declaration: i,
                        name: decl.name.clone(),
                        arguments: Vec::new(),
                        kind: NamedKind::Struct,
                    });
                }
                if let Some(Some(body)) = module.bodies.get(i) {
                    cover.applications(body);
                }
            }
            if view.0 == m
                && let Some(test) = view.1
            {
                cover.written_types(module.tests[test].owner);
            }
        }
        cover
    }

    fn written_types(&mut self, owner: crate::body::OwnerId) {
        let program = self.program;
        for (_, ty) in program.owner_types(owner, super::tables::unjudged_branches(program, owner))
        {
            self.record(ty);
        }
    }

    fn applications(&mut self, body: &Body) {
        for local in &body.locals {
            self.record(&local.ty);
        }
        walk_nested_calls(&body.statements, &mut |expr| {
            self.record(&expr.ty);
            if let Some(callee) = called_or_referenced(expr) {
                for argument in callee.generics() {
                    if let Argument::Type(ty) = argument {
                        self.record(ty);
                    }
                }
            }
        });
    }

    fn record(&mut self, ty: &Type) {
        // any_part takes a shared visitor. Collect before updating the set.
        let found = std::cell::RefCell::new(Vec::new());
        ty.any_part(
            &|part| {
                if let Type::Named {
                    module,
                    declaration,
                    kind: NamedKind::Struct,
                    ..
                } = part
                    && let Some(Detail::Struct(s)) =
                        self.program.modules[*module].details.get(*declaration)
                    && !s.parents.is_empty()
                    && self.program.modules[*module].declarations[*declaration]
                        .test_owner
                        .is_none_or(|owner| (*module, Some(owner)) == self.view)
                    && crate::canonical::canonical(self.program, part).is_some()
                    && abstract_struct(self.program, part) == Some(false)
                {
                    found.borrow_mut().push(part.clone());
                }
                false
            },
            &|_| false,
        );
        for ty in found.into_inner() {
            if !self.structs.contains(&ty) {
                self.structs.push(ty);
            }
        }
    }

    /// GEN-39c.7: coverage always judges the whole table, even when a
    /// concrete argument restricts which bodies can be reached here.
    fn choose(&mut self, call: &Call, pending: &mut Vec<Call>) -> Option<usize> {
        let index = match self
            .tables
            .iter()
            .position(|t| t.table.dispatch == call.target)
        {
            Some(index) => index,
            None => {
                let judged = self.judge(call.target.clone())?;
                self.tables.push(judged);
                self.tables.len() - 1
            }
        };
        let table = &self.tables[index].table;
        let given = call.selector.as_ref();
        let implementation = |target: &DispatchTarget| {
            let mut next = Call::body(target.clone());
            if target == &call.target {
                next.packs.clone_from(&call.packs);
                next.answers.clone_from(&call.answers);
                next.entries.clone_from(&call.entries);
            } else if !call.entries.is_empty()
                && let Some(public) = signature(self.program, call.target.declaration)
                && let Some(candidate) = signature(self.program, target.declaration)
            {
                // FN-18: option order can differ in the implementation.
                for entry in &call.entries {
                    if let Some(Some(slot)) =
                        public.candidate_parameters(candidate).nth(entry.parameter)
                    {
                        next.entries.push(crate::hir::PackInput {
                            parameter: slot,
                            ..entry.clone()
                        });
                    }
                }
            }
            next
        };
        for (ty, target) in &table.choices {
            if given.is_none_or(|s| is_or_inherits(self.program, ty, s) == Some(true)) {
                pending.push(implementation(target));
            }
        }
        if let Some(block) = &table.default
            && given.is_none_or(|s| abstract_struct(self.program, s) != Some(false))
        {
            pending.push(implementation(block));
        }
        Some(index)
    }

    fn follow(&mut self, call: &Call, pending: &mut Vec<Call>) {
        let program = self.program;
        let id = call.target.declaration;
        let module = &program.modules[id.0];
        // SVC-3b: a binding with open arguments contributes the body
        // specialized for each interface use, reported at the binding.
        if matches!(
            module.declarations[id.1].kind,
            DeclarationKind::Interface(_)
        ) {
            for (at, &(_, adaptor)) in self.open_binds.iter().enumerate() {
                if let Some(generics) =
                    program.adaptor_arguments(adaptor, id, &call.target.generics)
                {
                    let target = DispatchTarget {
                        declaration: adaptor,
                        generics,
                    };
                    if self.applied.iter().filter(|(site, _)| *site == at).count()
                        < crate::INSTANCES
                        && !self
                            .applied
                            .iter()
                            .any(|(site, item)| *site == at && *item == target)
                    {
                        self.applied.push((at, target));
                    }
                }
            }
        }
        let Some(Some(body)) = module.bodies.get(id.1) else {
            return;
        };
        let instance;
        let body = if call.target.generics.is_empty()
            && call.packs.is_empty()
            && !super::has_forwarded_calls(body)
        {
            body
        } else {
            // CTRL-16: use the checked instance, whose type tests have
            // already discarded branches that do not compose.
            let inputs = call.inputs(self.scope);
            // A dispatch edge has no ordinary call node to supply the
            // candidate's GEN-16 answers. Read them with its own bindings.
            let declared = &module.declarations[id.1];
            let answers;
            let requirements = if call.answers.is_empty() && declared.kind.candidate().is_some() {
                let readers = BareReaders::new(program, module);
                let mut silent = Diagnostics::new();
                let mut typer = readers.reader(declared, &mut silent);
                std::rc::Rc::make_mut(&mut typer.env).test_candidates = self.scope;
                answers = typer.answers(id.0, id.1, &call.target.generics);
                &answers
            } else {
                &call.answers
            };
            let Some(made) = program.make_instance(id, &call.target.generics, requirements, inputs)
            else {
                return;
            };
            instance = program.instance(made);
            self.applications(instance.body());
            instance.body()
        };
        walk_nested_calls(&body.statements, &mut |expr| {
            if let Some(next) = Call::read(program, expr) {
                pending.push(next);
            }
        });
    }

    fn walk(&mut self, roots: &[Call]) -> BTreeSet<usize> {
        let mut pending = roots.to_vec();
        let mut visited = std::collections::HashSet::new();
        let mut counts = std::collections::BTreeMap::new();
        let mut reached = BTreeSet::new();
        while let Some(call) = pending.pop() {
            let id = call.target.declaration;
            if crate::instance_set::bounded_instance_key(
                id,
                &call.target.generics,
                &call.packs,
                &call.answers,
            )
            .is_none()
            {
                continue;
            }
            let key = self.program.instance_key(
                id,
                &call.target.generics,
                &call.answers,
                call.inputs(self.scope),
            );
            let selector = call
                .selector
                .as_ref()
                .and_then(|ty| crate::canonical::canonical(self.program, ty));
            if !visited.insert((key, selector, call.body)) {
                continue;
            }
            let count = counts.entry(id).or_insert(0usize);
            if *count >= crate::INSTANCES {
                continue;
            }
            *count += 1;
            if call.body {
                self.follow(&call, &mut pending);
            } else if let Some(index) = self.choose(&call, &mut pending) {
                reached.insert(index);
            }
        }
        reached
    }
}

/// GEN-39d.5: keep a separate reporting site for each program entry.
/// A function supplied as an argument is a call even if never invoked.
fn root(program: &Program, module: &Module, expr: &Expr) -> Option<(Location, Vec<Call>)> {
    let id = called_or_referenced(expr)?.declaration()?;
    let mut calls = Vec::new();
    expr.walk(&mut |part| {
        crate::instance_set::visit_anonymous_bodies(part, &mut |value| {
            calls.extend(Call::read(program, value));
        });
    });
    Some((name_at(module, expr.at, id), calls))
}

fn check_view(
    program: &Program,
    view: View,
    body: Option<&Body>,
    diagnostics: &mut Diagnostics,
) -> Vec<DispatchTable> {
    let module = &program.modules[view.0];
    let mut roots = Vec::new();
    if let Some(body) = body {
        walk_nested_calls(&body.statements, &mut |value| {
            if let ExprKind::Eval { call, .. } = &value.kind {
                roots.extend(root(program, module, call));
            }
        });
    } else if let Some(run) = &module.run_body {
        roots.extend(root(program, module, &run.call));
    }
    if roots.is_empty() {
        return Vec::new();
    }
    let mut cover = Cover::new(program, view);
    for (binding, typed) in module.binds.iter().zip(&module.bind_bodies) {
        if binding.test == view.1
            && let Some(Stmt::Bind(bind)) = typed.as_ref().and_then(|b| b.statements.first())
        {
            if bind.generic {
                cover
                    .open_binds
                    .push((name_at(module, bind.call.at, bind.adaptor), bind.adaptor));
            } else {
                roots.extend(root(program, module, &bind.call));
            }
        }
    }
    if let Some(body) = body {
        cover.applications(body);
    }
    // A specialized body can introduce another application of a generic
    // struct. Only publish choices once every root has seen all of them.
    loop {
        let before = cover.structs.len();
        let reached = roots
            .iter()
            .map(|(_, calls)| cover.walk(calls))
            .collect::<Vec<_>>();
        let mut applied = 0;
        let mut bound = vec![BTreeSet::new(); cover.open_binds.len()];
        while let Some((at, target)) = cover.applied.get(applied).cloned() {
            applied += 1;
            bound[at].extend(cover.walk(&[Call::body(target)]));
        }
        if cover.structs.len() == before {
            for (at, tables) in roots
                .iter()
                .map(|(at, _)| *at)
                .zip(reached)
                .chain(cover.open_binds.iter().map(|(at, _)| *at).zip(bound))
            {
                for index in tables {
                    cover.tables[index].report(program, at, diagnostics);
                }
            }
            return cover.tables.into_iter().map(|item| item.table).collect();
        }
        cover.tables.clear();
    }
}

/// GEN-39c/d: check every program and return its choices for publication.
pub(crate) fn check(program: &Program, diagnostics: &mut Diagnostics) -> Vec<DispatchTable> {
    if !program
        .modules
        .iter()
        .flat_map(|module| &module.declarations)
        .any(|decl| decl.kind == DeclarationKind::Dispatch)
    {
        return Vec::new();
    }
    let mut tables = Vec::new();
    for (m, module) in program.modules.iter().enumerate() {
        if module.run_body.is_some() {
            tables.extend(check_view(program, (m, None), None, diagnostics));
        }
        for (test, body) in module.test_bodies.iter().enumerate() {
            if let Some(body) = body {
                tables.extend(check_view(
                    program,
                    (m, Some(test)),
                    Some(body),
                    diagnostics,
                ));
            }
        }
    }
    tables
}
