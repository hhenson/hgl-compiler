//! GEN-39c/d, GEN-40: choose at the program boundary, after typing. Calls
//! keep the public signature. The program carries the choices for later
//! passes. A mesh's key takes the selector's place.

mod rounds;

use super::InstanceRequests;
use super::fit::{is_or_inherits, known_same};
use super::forwarding_walk::ForwardingInstance;
use super::instantiations::dispatch_arguments;
use super::requirements::{abstract_struct, past_the_limit};
use super::selection::{Specific, selector_specificity};
use super::tables::{BareReaders, BranchTables};
use crate::const_inputs::{ConstInputReads, FIXED_STORE};
use crate::declared::{MemberTypes, parents_above};
use crate::hir::{
    Answer, Argument as CallArgument, Body, Callee, Expr, ExprKind, Stmt, TypePackArgument,
};
use crate::instance_set::{InstanceKey, Request, called_or_referenced, walk_nested_calls};
use crate::layout_queries::struct_applications;
use crate::pack_types::PackTypes;
use crate::program_tables::{Demand, ReadInputs};
use crate::services::signature_of;
use crate::{
    Argument, Binding, DeclarationKind, Detail, DispatchTable, DispatchTarget, Module, NamedKind,
    Program, Role, ServiceInstances, Signature, TestCandidateScope, Type, codes, error,
};
use hgl_diagnostics::{Category, Diagnostics, Location};
use petgraph::graph::NodeIndex;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

type Id = (usize, usize);
type View = (usize, Option<usize>);

/// The parts of a mesh's key do not change which struct chooses (GEN-40).
fn selector(signature: &Signature) -> Option<(usize, &Type)> {
    let (slot, parameter) = signature.positional_parameters().next()?;
    match &parameter.ty {
        Type::Atomic(inner) => match inner.as_ref() {
            Type::Keyed(value, _) => Some((slot, value)),
            value => Some((slot, value)),
        },
        _ => None,
    }
}

/// The parameter whose struct chooses. A mesh has none where its key is not
/// the `atomic` of an abstract struct: only its generic arguments choose
/// then (GEN-40).
fn chooser<'a>(
    program: &Program,
    kind: DeclarationKind,
    public: &'a Signature,
) -> Option<(usize, &'a Type)> {
    selector(public).filter(|(_, root)| {
        kind != DeclarationKind::Mesh || abstract_struct(program, root) == Some(true)
    })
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
        matches!(
            selector_specificity(
                (
                    self.pattern,
                    &self.signature.generics,
                    &self.target.type_packs
                ),
                (
                    other.pattern,
                    &other.signature.generics,
                    &other.target.type_packs
                ),
            ),
            Specific::More
        )
    }
}

/// The struct that a selector's argument is known to be or to inherit from.
/// A constructor wired as an atomic connection keeps its concrete value type
/// in the checked expression (GEN-39a.4).
fn whole_struct(ty: &Type) -> Option<&Type> {
    match ty {
        Type::Atomic(inner) => Some(inner.as_ref()),
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } => Some(ty),
        _ => None,
    }
}

/// GEN-39d.4: the canonical generic arguments and pack entries tell one
/// table from another. Callbacks and const inputs never do.
fn table_key(
    program: &Program,
    declaration: Id,
    generics: &[Argument],
    type_packs: &[TypePackArgument],
) -> InstanceKey {
    program.instance_key(
        declaration,
        generics,
        &[],
        crate::InstanceInputs {
            type_packs,
            ..Default::default()
        },
    )
}

/// GEN-39c, GEN-40: the candidate `target` as a call of the dispatch or mesh
/// `callee` names it, with the answers that `target` carries (GEN-16).
fn candidate_callee(callee: &Callee, target: &DispatchTarget) -> Callee {
    // GEN-6g: `generics` of the callee are those of the dispatch or mesh, and so
    // are the slots that it left to their defaults.
    let operator_defaulted = match callee {
        Callee::Function { defaulted, .. } | Callee::Candidate { defaulted, .. } => {
            defaulted.as_slice().into()
        }
        // Nothing else has a declaration, so none comes here.
        _ => Box::default(),
    };
    Callee::Candidate {
        operator: callee.declaration().unwrap_or(target.declaration),
        operator_generics: callee.generics().to_vec(),
        operator_type_packs: callee.type_packs().to_vec(),
        module: target.declaration.0,
        declaration: target.declaration.1,
        generics: target.generics.clone(),
        type_packs: target.type_packs.clone(),
        defaulted: Vec::new(),
        operator_defaulted,
        requirements: target.requirements.clone(),
        test_candidates: callee.test_candidates(),
    }
}

/// GEN-39e: one implementation that a call of a dispatch can take.
#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "test_hooks"), derive(PartialEq))]
pub struct DispatchArm {
    /// The candidate with its bindings, or the dispatch itself for its block.
    pub callee: Callee,
    /// GEN-39b.6, FN-18: the implementation's parameter for each parameter
    /// of the dispatch, since options can be declared in another order.
    pub parameters: Vec<Option<usize>>,
}

#[cfg(feature = "test_hooks")]
hgl_program::count_dispatch_comparisons!(DispatchArm, ARM_COMPARISONS, callee, parameters);

impl DispatchArm {
    fn of(program: &Program, callee: &Callee, target: &DispatchTarget) -> Option<Self> {
        let id = callee.declaration()?;
        let public = signature_of(program, id)?;
        if target.declaration == id {
            return Some(Self {
                callee: callee.clone(),
                parameters: (0..public.parameters.len()).map(Some).collect(),
            });
        }
        let candidate = signature_of(program, target.declaration)?;
        Some(Self {
            callee: candidate_callee(callee, target),
            parameters: public.candidate_parameters(candidate).collect(),
        })
    }

    /// The arguments of a call of the dispatch, each at the parameter of
    /// this implementation that takes it.
    pub fn arguments(&self, given: &[CallArgument]) -> Vec<CallArgument> {
        given
            .iter()
            .map(|argument| CallArgument {
                parameter: argument
                    .parameter
                    .and_then(|slot| self.parameters.get(slot).copied().flatten()),
                ..argument.clone()
            })
            .collect()
    }
}

/// GEN-39c.7, GEN-39e: what a call of a dispatch can choose, in the programs
/// that choose alike.
#[derive(Debug, Clone, PartialEq)]
pub struct DispatchChoice {
    /// The application or tested module of each program and, for a test's, its
    /// position ([`DispatchTable::program`]).
    pub programs: Vec<(usize, Option<usize>)>,
    /// The implementations, each once. A place here is the number of a choice.
    pub arms: Vec<DispatchArm>,
    /// The number that each concrete struct takes.
    pub structs: Vec<(Type, usize)>,
    /// GEN-39f: the number of the block, which a struct that the program does
    /// not know takes. `None` where the dispatch has no block, and where the
    /// argument's struct is a concrete one.
    pub otherwise: Option<usize>,
    /// Whether the argument is the `atomic` of an abstract struct, so that
    /// the value's struct chooses. Of a concrete one there is one arm.
    pub chooses: bool,
}

/// The selector's parameter in a call of a dispatch, and the struct S where
/// its argument is known to be an `atomic<S>`. `None` for any other callee.
///
/// A trace that an `eval` gives names no struct: its values come through a
/// connection of the declared type (TST-5).
pub fn dispatch_selector(
    program: &Program,
    callee: &Callee,
    arguments: &[CallArgument],
) -> Option<(usize, Option<Type>)> {
    let id = callee.declaration()?;
    if program.modules[id.0].declarations[id.1].kind != DeclarationKind::Dispatch {
        return None;
    }
    let (slot, _) = selector(signature_of(program, id)?)?;
    let given = arguments
        .iter()
        .find(|argument| argument.parameter == Some(slot))
        .and_then(|argument| whole_struct(&argument.value.ty));
    Some((slot, given.cloned()))
}

/// The tables of the programs that call the dispatch or mesh `callee` with its
/// generic arguments, each with its place among the program's. TST-1: a call sees the candidates of its own tests alone.
fn tables_of<'a>(
    program: &'a Program,
    callee: &'a Callee,
) -> impl Iterator<Item = (usize, &'a DispatchTable)> {
    let key = callee
        .declaration()
        .map(|id| table_key(program, id, callee.generics(), callee.type_packs()));
    let tables = program.dispatch_tables.iter().enumerate();
    tables.filter(move |(_, table)| {
        let DispatchTarget {
            declaration,
            generics,
            type_packs,
            ..
        } = &table.dispatch;
        let (module, test) = table.program;
        callee.declaration() == Some(*declaration)
            && TestCandidateScope::of(program, &program.modules[module], test.is_some())
                == callee.test_candidates()
            && key == Some(table_key(program, *declaration, generics, type_packs))
    })
}

/// A selector type, the implementation slot it takes and that slot's target.
type NumberedChoice<'a> = (&'a Type, usize, &'a DispatchTarget);

/// GEN-39c.7, GEN-39e: the part of `table` that a call can take whose selector
/// is known to be the struct `given`: the entries of the structs that are or
/// inherit from it, and the block unless it is a concrete one. All of it where
/// no struct is known.
fn within<'a>(
    program: &'a Program,
    table: &'a DispatchTable,
    given: Option<&'a Type>,
) -> (
    impl Iterator<Item = NumberedChoice<'a>>,
    Option<(usize, &'a DispatchTarget)>,
) {
    let choices =
        table
            .choices
            .iter()
            .zip(&table.slots)
            .filter_map(move |((ty, target), &slot)| {
                given
                    .is_none_or(|known| is_or_inherits(program, ty, known) == Some(true))
                    .then_some((ty, slot, target))
            });
    let open = given.is_none_or(|known| abstract_struct(program, known) != Some(false));
    (
        choices,
        table
            .default_slot()
            .zip(table.default.as_ref())
            .filter(|_| open),
    )
}

/// GEN-39c.7, GEN-39e: what the call of `callee` with `arguments` can choose.
/// Empty where `callee` is no dispatch, and where no program calls it.
pub fn dispatch_choices(
    program: &Program,
    callee: &Callee,
    arguments: &[CallArgument],
) -> Vec<DispatchChoice> {
    let mut found: Vec<DispatchChoice> = Vec::new();
    let Some((_, given)) = dispatch_selector(program, callee, arguments) else {
        return found;
    };
    let given = given.as_ref();
    let chooses = given.is_none_or(|ty| abstract_struct(program, ty) != Some(false));
    for (_, table) in tables_of(program, callee) {
        let mut arms: Vec<DispatchArm> = Vec::new();
        // GEN-39e.7: first use among the choices this call can actually take.
        let mut numbers = vec![None; table.slots.len()];
        let mut number = |(slot, target): (usize, &DispatchTarget)| {
            if let Some(known) = numbers[slot] {
                return Some(known);
            }
            let arm = DispatchArm::of(program, callee, target)?;
            let next = arms.len();
            arms.push(arm);
            numbers[slot] = Some(next);
            Some(next)
        };
        let mut structs = Vec::new();
        let (choices, block) = within(program, table, given);
        for (ty, slot, target) in choices {
            if let Some(arm) = number((slot, target)) {
                structs.push((ty.clone(), arm));
            }
        }
        let otherwise = block.and_then(number);
        // A program that has no such concrete struct makes no such call.
        if !chooses && structs.is_empty() {
            continue;
        }
        let alike = found.iter_mut().find(|choice| {
            choice.arms == arms && choice.structs == structs && choice.otherwise == otherwise
        });
        if let Some(choice) = alike {
            choice.programs.push(table.program);
            continue;
        }
        found.push(DispatchChoice {
            programs: vec![table.program],
            arms,
            structs,
            otherwise,
            chooses,
        });
    }
    found
}

/// GEN-39g: name a caller by the body lowering writes. TIME-12 store
/// proofs belong to the checked instance. Coverage supplies the request
/// for the body it followed. Lowering has already selected its const inputs
/// through `call_const_inputs` and supplies no request.
pub fn dispatch_caller(
    program: &Program,
    id: Id,
    instance: Option<&InstanceKey>,
    checked: Option<&Request<'_>>,
) -> InstanceKey {
    let Some(instance) = instance else {
        let inputs = crate::InstanceInputs {
            pack_inputs: Some(&[]),
            ..Default::default()
        };
        return program.instance_key(id, &[], &[], inputs);
    };
    debug_assert_eq!(instance.declaration, id);
    let mut caller = instance.clone();
    // TIME-12: coverage also gives a function a slot that only fixes a store
    // key, which lowering leaves to the graph's ordinary values.
    let demands = program.const_demands.get(&id);
    caller.constants.retain_mut(|entry| {
        let read = match demands.and_then(|slots| slots.get(&entry.slot)) {
            None | Some(Demand::StoreKey) => false,
            Some(Demand::IfSelected) => {
                checked.is_none_or(|request| reads_slot(program, request, entry.slot))
            }
            Some(Demand::Always) => true,
        };
        if !read {
            return false;
        }
        // FMT-3: a pattern still specializes the graph by its value, even
        // when only one reader also obtained a store proof for that value.
        if entry.store_fixed {
            entry.store_fixed = false;
            if entry.key.starts_with(FIXED_STORE) {
                entry.key.drain(..FIXED_STORE.len());
            }
        }
        true
    });
    // GEN-39b.6: remapped options can arrive in a different read order.
    caller.constants.sort_by_key(|entry| entry.slot);
    caller
}

/// GEN-7, FN-19: the public dispatch and its chosen body can select
/// different uses of the same option. Ask about the body with its own
/// answers and pack entries, including an empty pack when declared.
fn reads_slot(program: &Program, request: &Request<'_>, slot: usize) -> bool {
    let (module, declaration) = request.declaration;
    let callee = Callee::Function {
        module,
        declaration,
        generics: request.generics.to_vec(),
        type_packs: request.inputs.type_packs.to_vec(),
        defaulted: Vec::new(),
        requirements: request.requirements.to_vec(),
        defer_pack_members: false,
        contextual: Vec::new(),
        test_candidates: request.inputs.test_candidates,
        options: None,
    };
    let packs = request.inputs.pack_inputs.filter(|_| {
        signature_of(program, request.declaration)
            .is_some_and(|signature| signature.parameters.iter().any(|p| p.pack.is_some()))
    });
    program.instance_reads_const(&callee, packs.map(<[_]>::to_vec), slot)
}

/// GEN-39g: how one call of a dispatch stands to the rounds of a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchRound {
    /// It leads into a round from outside it (GEN-39g.6).
    Enters,
    /// It leads back to where it stands (GEN-39g.3).
    On,
}

/// GEN-39g: how the call of `callee` at `at` in the body of `caller` stands to
/// the rounds of the program `view`, as the program's checks found it. A run
/// makes a call with no `caller`. `None` where no round is near.
pub fn dispatch_round(
    program: &Program,
    view: (usize, Option<usize>),
    callee: &Callee,
    caller: Option<&InstanceKey>,
    at: Location,
) -> Option<DispatchRound> {
    let (_, table) = tables_of(program, callee).find(|(_, table)| table.program == view)?;
    let on = |sites: &[(InstanceKey, Location)]| {
        let mut sites = sites.iter();
        sites.any(|(key, site)| Some(key) == caller && *site == at)
    };
    if on(&table.rounds) || on(&table.given) {
        return Some(DispatchRound::On);
    }
    let mut entries = table.entries.iter();
    entries
        .any(|(key, site)| key.as_ref() == caller && *site == at)
        .then_some(DispatchRound::Enters)
}

struct Judged {
    table: DispatchTable,
    /// The structs that nothing takes. The list is empty where no type
    /// chooses and the generic arguments alone have no implementation.
    missing: Option<Vec<Type>>,
    /// The same for what several candidates take equally.
    ambiguous: Option<Vec<Type>>,
}

impl Judged {
    fn report(&self, program: &Program, at: Location, diagnostics: &mut Diagnostics) {
        let dispatch = &self.table.dispatch;
        let name = program.instance_text(
            dispatch.declaration,
            &dispatch.generics,
            &dispatch.type_packs,
        );
        let (module, index) = dispatch.declaration;
        let kind = program.modules[module].declarations[index].kind;
        let mesh = kind == DeclarationKind::Mesh;
        for (types, code, message, rule) in [
            (
                &self.missing,
                codes::IMPL_MISSING,
                "has no implementation",
                if mesh { "GEN-40" } else { "GEN-39d" },
            ),
            (
                &self.ambiguous,
                codes::OPERATOR_AMBIGUOUS,
                "has ambiguous implementations",
                if mesh { "GEN-40" } else { "GEN-39c" },
            ),
        ] {
            if let Some(types) = types {
                let mut names = types.iter().map(ToString::to_string).collect::<Vec<_>>();
                let mut seen = HashSet::new();
                let duplicates = names
                    .iter()
                    .filter(|name| !seen.insert(name.as_str()))
                    .cloned()
                    .collect::<HashSet<_>>();
                for (ty, short) in types.iter().zip(&mut names) {
                    if duplicates.contains(short)
                        && let Some(full) = crate::canonical::canonical(program, ty)
                    {
                        *short = full;
                    }
                }
                let mut message = format!("{} `{name}` {message}", kind.describe());
                if !names.is_empty() {
                    message = format!("{message} for {}", names.join(", "));
                }
                diagnostics.emit(error(Category::Operator, code, at, message, rule));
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
    seen_types: HashSet<String>,
    pending_instances: Vec<ForwardingInstance>,
    seen_instances: HashMap<Id, HashSet<InstanceKey>>,
    omitted: super::omitted_defaults::Defaults<'a>,
    expanding: bool,
    type_limit: Option<Id>,
    candidates: Vec<(Id, Id)>,
    tables: Vec<Judged>,
    by_instance: HashMap<InstanceKey, usize>,
    open_binds: Vec<(Location, Id)>,
    applied: Vec<(usize, DispatchTarget)>,
    recursive: Vec<Location>,
}

/// Binds a candidate to the generic arguments of one call, with its selector
/// taken as the struct that is given beside its slot.
type Bind<'b, 'a> =
    &'b mut dyn FnMut((Id, &'a Signature), Option<(usize, &Type)>) -> Option<DispatchTarget>;

impl ForwardingInstance {
    // GEN-13d, TST-1: both walks must bound the same scoped instance
    // before constructing its full key. Each reports at its own entry.
    fn coverage_key(
        &mut self,
        program: &Program,
        scope: Option<TestCandidateScope>,
    ) -> Option<InstanceKey> {
        self.test_candidates = scope;
        if self.constants.outgrown {
            return None;
        }
        crate::instance_set::bounded_instance_key(
            &program.limits,
            self.declaration,
            &self.generics,
            &self.type_packs,
            &self.requirements,
        )?;
        Some(program.instance_key(
            self.declaration,
            &self.generics,
            &self.requirements,
            self.inputs(),
        ))
    }
}

impl<'a> Cover<'a> {
    /// GEN-39c, GEN-40: read the candidates of `call` that this program sees,
    /// each bound under the requirements of the declaration.
    fn with_candidates<T>(
        &self,
        call: &DispatchTarget,
        public: &Signature,
        read: impl FnOnce(&[(Id, &'a Signature)], Bind<'_, 'a>) -> T,
    ) -> T {
        let program = self.program;
        let owner = &program.modules[call.declaration.0];
        let declared = &owner.declarations[call.declaration.1];
        let candidates: Vec<_> = self
            .candidates
            .iter()
            .filter(|(of, _)| *of == call.declaration)
            .filter_map(|&(_, id)| Some((id, signature_of(program, id)?)))
            .collect();
        let readers = BareReaders::new(program, owner);
        let mut silent = Diagnostics::new();
        let mut typer = readers.reader(declared, &mut silent);
        std::rc::Rc::make_mut(&mut typer.env).test_candidates = self.scope;
        typer.constants.see(self.scope);
        read(&candidates, &mut |(id, signature), selector| {
            let candidate = &program.modules[id.0].declarations[id.1];
            let implementation = ((candidate, signature), (declared, public));
            typer.with_requirement_root(declared.at, |typer| {
                dispatch_arguments(typer, implementation, id, call, selector)
            })
        })
    }

    fn judge(&self, dispatch: DispatchTarget) -> Option<Judged> {
        let program = self.program;
        let (module, index) = dispatch.declaration;
        let owner = &program.modules[module];
        let declared = &owner.declarations[index];
        let written = signature_of(program, dispatch.declaration)?.for_candidates();
        let public = &*written;
        let (slot, root) = match chooser(program, declared.kind, public) {
            None if declared.kind == DeclarationKind::Mesh => {
                return Some(self.judge_arguments(dispatch, public));
            }
            found => found?,
        };
        let map = public
            .generics
            .iter()
            .map(|p| p.at)
            .zip(&dispatch.generics)
            .collect::<Vec<_>>();
        let root = PackTypes::new(&public.generics, &dispatch.type_packs)
            .project(root, &map)
            .ok()?;
        let default = owner.bodies[index].as_ref().map(|_| dispatch.clone());
        let mut choices = Vec::new();
        let mut missing = Vec::new();
        let mut ambiguous = Vec::new();
        self.with_candidates(&dispatch, public, |candidates, bind| {
            for concrete in &self.structs {
                if is_or_inherits(program, concrete, &root) != Some(true) {
                    continue;
                }
                let mut lineage = vec![concrete.clone()];
                parents_above(program, concrete, &mut |parent| {
                    // TYPE-3: two incoming edges of a diamond can reach the
                    // same applied parent before the walk prunes its descent.
                    if let Some(parent) = parent
                        && !lineage
                            .iter()
                            .any(|ty| known_same(ty, parent) == Some(true))
                    {
                        lineage.push(parent.clone());
                    }
                    true
                });
                let mut admitted = Vec::new();
                for &(id, sig) in candidates {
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
                        let Some(target) = bind((id, sig), Some((slot, applied))) else {
                            continue;
                        };
                        admitted.push(Match {
                            target,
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
        });
        Some(Judged {
            table: DispatchTable {
                program: self.view,
                dispatch,
                choices,
                default,
                slots: Vec::new(),
                rounds: Vec::new(),
                given: Vec::new(),
                entries: Vec::new(),
            },
            missing: (!missing.is_empty()).then_some(missing),
            ambiguous: (!ambiguous.is_empty()).then_some(ambiguous),
        })
    }

    /// GEN-40.1–3: the key's type chooses nothing, so one candidate at most
    /// is for these generic arguments, and no candidate goes before another.
    fn judge_arguments(&self, mesh: DispatchTarget, public: &Signature) -> Judged {
        let program = self.program;
        let id = mesh.declaration;
        let mut admitted: Vec<_> = self.with_candidates(&mesh, public, |candidates, bind| {
            candidates
                .iter()
                .filter_map(|&candidate| bind(candidate, None))
                .collect()
        });
        let ambiguous = admitted.len() > 1;
        let block = program.modules[id.0].bodies[id.1]
            .as_ref()
            .map(|_| mesh.clone());
        let default = if ambiguous {
            None
        } else {
            admitted.pop().or(block)
        };
        Judged {
            missing: (!ambiguous && default.is_none()).then(Vec::new),
            ambiguous: ambiguous.then(Vec::new),
            table: DispatchTable {
                program: self.view,
                dispatch: mesh,
                choices: Vec::new(),
                default,
                slots: Vec::new(),
                rounds: Vec::new(),
                given: Vec::new(),
                entries: Vec::new(),
            },
        }
    }
}

/// GEN-13d: count distinct specializations of one declaration, while
/// GEN-39c.7 can require several visits to each of them.
#[derive(Default)]
struct Visits {
    instances: HashMap<InstanceKey, HashMap<Reach, NodeIndex>>,
}

/// What tells two visits to one specialization apart: the selector's struct,
/// whether it is the body, and the implementations that read options of the
/// call. The dispatch need not read those, so its own key can leave them out.
type Reach = (Option<String>, bool, Vec<InstanceKey>);

impl Visits {
    /// The node of this visit, and whether it is a new one. `None` for an
    /// instance past the `most` that are followed.
    fn enter(
        &mut self,
        (key, most): (InstanceKey, usize),
        reach: Reach,
        next: NodeIndex,
    ) -> Option<(NodeIndex, bool)> {
        let reached = self.instances.entry(key).or_default();
        let fresh = !reached.contains_key(&reach);
        let node = *reached.entry(reach).or_insert(next);
        (self.instances.len() <= most).then_some((node, fresh))
    }
}

/// A call of a dispatch or a mesh and a visit to its own default body are
/// distinct edges, even though they name the same declaration.
#[derive(Clone)]
struct Call {
    instance: ForwardingInstance,
    selector: Option<Type>,
    body: bool,
    caller: Option<NodeIndex>,
    site: Option<rounds::Site>,
    /// The expression of a call of a dispatch or a mesh, from which each
    /// implementation reads its own const inputs. `Rc` shares it between the
    /// copies of this call.
    call: Option<Rc<Asked>>,
}

/// A call of a dispatch or a mesh, or its name given as a function.
struct Asked {
    callee: Callee,
    arguments: Vec<CallArgument>,
    /// Whether it is a call. A name gives no arguments (FN-17).
    called: bool,
}

impl Asked {
    fn of(expr: &Expr) -> Option<Self> {
        let (callee, arguments, called) = match &expr.kind {
            ExprKind::Call {
                callee, arguments, ..
            } => (callee.clone(), arguments.clone(), true),
            ExprKind::StaticCallable(callee) => ((**callee).clone(), Vec::new(), false),
            _ => return None,
        };
        Some(Self {
            callee,
            arguments,
            called,
        })
    }
}

impl Call {
    fn body(target: DispatchTarget) -> Self {
        Self {
            instance: ForwardingInstance {
                declaration: target.declaration,
                generics: target.generics,
                type_packs: target.type_packs,
                requirements: target.requirements,
                functions: Vec::new(),
                pack_inputs: Vec::new(),
                constants: Default::default(),
                test_candidates: None,
            },
            selector: None,
            body: true,
            caller: None,
            site: None,
            call: None,
        }
    }

    fn read(program: &Program, expr: &Expr) -> Option<Self> {
        let instance = ForwardingInstance::resolved(program, expr)?;
        let id = instance.declaration;
        let kind = program.modules[id.0].declarations[id.1].kind;
        let body = !kind.chooses_per_program();
        let mut given = None;
        if !body
            && let ExprKind::Call { arguments, .. } = &expr.kind
            && let Some((slot, _)) = chooser(program, kind, signature_of(program, id)?)
            && let Some(arg) = arguments.iter().find(|a| a.parameter == Some(slot))
        {
            // TST-5: a trace reaches a dispatch through a connection of the
            // declared type, so its cells name no struct (`dispatch_selector`).
            let ty = match &arg.value.ty {
                Type::Trace { cell, .. } if kind == DeclarationKind::Mesh => cell.as_ref(),
                ty => ty,
            };
            given = whole_struct(ty).cloned();
        }
        Some(Self {
            instance,
            selector: given,
            body,
            caller: None,
            site: None,
            call: if body {
                None
            } else {
                Asked::of(expr).map(Rc::new)
            },
        })
    }

    /// GEN-39g: marks a call of a dispatch at `at` that owns no diagnostic.
    fn given(mut self, caller: Option<&InstanceKey>, at: Location) -> Self {
        if !self.body {
            self.site = Some(rounds::Site::new(caller, at, rounds::Shows::Given));
        }
        self
    }

    fn implementation(&self, program: &Program, target: &DispatchTarget) -> Self {
        let mut next = self.clone();
        next.body = true;
        next.site = None;
        next.selector = None;
        next.call = None;
        next.instance.constants = self.const_inputs(program, target);
        let instance = &mut next.instance;
        if instance.declaration != target.declaration {
            // GEN-39b.6, FN-18: options can be reordered. Remap the
            // functions and entries that specialize the implementation's body.
            if let Some(public) = signature_of(program, instance.declaration)
                && let Some(candidate) = signature_of(program, target.declaration)
            {
                let slots = public.candidate_parameters(candidate).collect::<Vec<_>>();
                // MESH-9: a mesh's unwritten path has no slot in a candidate.
                let remap = |slot: &mut usize| {
                    let position = slots.get(*slot).copied().flatten();
                    *slot = position.unwrap_or(*slot);
                    position.is_some()
                };
                instance
                    .pack_inputs
                    .retain_mut(|entry| remap(&mut entry.parameter));
                instance.functions.retain_mut(|(slot, _)| remap(slot));
            }
            instance.declaration = target.declaration;
            instance.generics.clone_from(&target.generics);
            instance.type_packs.clone_from(&target.type_packs);
            instance.requirements.clone_from(&target.requirements);
        }
        next
    }

    /// FN-1, FMT-3: the const inputs that the checks of `target` read, from
    /// this call or the dispatch's defaults. The dispatch itself can have no
    /// body, or not read them. TIME-12: the inputs that fix a store key are
    /// among them, since the check of the body reads them.
    fn const_inputs(&self, program: &Program, target: &DispatchTarget) -> ReadInputs {
        let (Some(asked), Some(public)) = (
            self.call.as_ref(),
            signature_of(program, self.instance.declaration),
        ) else {
            return ReadInputs::default();
        };
        let call = (&asked.callee, public);
        let (callee, arguments) = implementation_call(program, call, &asked.arguments, target);
        program.read_const_inputs(&callee, asked.called.then_some(&arguments[..]), true)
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
            seen_types: HashSet::new(),
            pending_instances: Vec::new(),
            seen_instances: HashMap::new(),
            omitted: super::omitted_defaults::Defaults::for_coverage(scope),
            expanding: false,
            type_limit: None,
            candidates: Vec::new(),
            tables: Vec::new(),
            by_instance: HashMap::new(),
            open_binds: Vec::new(),
            applied: Vec::new(),
            recursive: Vec::new(),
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
                    && program.modules[op.module].declarations[op.declaration]
                        .kind
                        .chooses_per_program()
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
                        widths: None,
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
                if let Some(Some(constant)) = module.constants.get(i) {
                    cover.initializer_types(constant);
                }
                // GEN-39d.1: defaults and FN-20 conditions live outside the body.
                if let Some(defaults) = module.defaults.get(i) {
                    for default in defaults.iter().flatten() {
                        cover.initializer_types(default);
                    }
                }
                if let Some(lines) = module.expectations.get(i) {
                    cover.expectation_types(lines);
                }
            }
            // GEN-8a, GEN-39d.1: a request awaiting a callback has written
            // types even though it cannot yet materialize a standalone body.
            for check in &module.instantiation_checks {
                cover.written_types(check.owner);
                cover.argument_types(&check.arguments, &[]);
            }
            for request in &module.instantiation_requests {
                cover.argument_types(&request.generics, &request.type_packs);
                cover.pending_instances.push(
                    Call::body(DispatchTarget {
                        declaration: request.target,
                        generics: request.generics.clone(),
                        type_packs: request.type_packs.clone(),
                        requirements: request.requirements.clone(),
                    })
                    .instance,
                );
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

    fn local_types(&mut self, locals: &[crate::hir::Local]) {
        for local in locals {
            self.record(&local.ty);
        }
    }

    fn applications(&mut self, body: &Body) {
        self.local_types(&body.locals);
        walk_nested_calls(&body.statements, &mut |expr| self.expression(expr));
    }

    fn initializer_types(&mut self, initializer: &crate::hir::DefaultExpr) {
        self.local_types(&initializer.locals);
        self.expression_tree(&initializer.value);
    }

    fn expectation_types(&mut self, lines: &crate::hir::Expectations) {
        self.local_types(&lines.locals);
        for line in &lines.lines {
            self.expression_tree(&line.condition);
        }
    }

    // FN-14: an expression walk alone stops at an anonymous function.
    fn expression_tree(&mut self, root: &Expr) {
        root.walk(&mut |expr| {
            crate::instance_set::visit_anonymous_bodies(expr, &mut |part| self.expression(part));
        });
    }

    fn expression(&mut self, expr: &Expr) {
        self.record(&expr.ty);
        // UNIT-8: two calls of the same instance may omit different slots.
        // Collect omissions before deduplicating the body by its key.
        if self.type_limit.is_none() {
            if !self.expanding {
                self.omitted.reset_budget();
            }
            self.type_limit = self.omitted.collect(self.program, expr);
        }
        if let Some(callee) = called_or_referenced(expr) {
            if (!callee.generics().is_empty() || !callee.type_packs().is_empty())
                && let Some(instance) = ForwardingInstance::resolved(self.program, expr)
                && !self.program.modules[instance.declaration.0].declarations
                    [instance.declaration.1]
                    .kind
                    .chooses_per_program()
            {
                self.pending_instances.push(instance);
            }
            self.argument_types(callee.generics(), callee.type_packs());
        }
    }

    fn argument_types(&mut self, generics: &[Argument], packs: &[TypePackArgument]) {
        for argument in generics {
            if let Argument::Type(ty) = argument {
                self.record(ty);
            }
        }
        for pack in packs {
            for ty in pack.types_with_prefix() {
                self.record(ty);
            }
        }
    }

    // GEN-39d.1, TST-1: follow type uses separately from dispatch calls.
    // Two named tests can share an instance cache and candidate scope.
    // Start only from the expressions and requests visible in this view.
    fn specialized_types(&mut self) {
        let defaults = self.omitted.take_initializers();
        let instances = std::mem::take(&mut self.pending_instances);
        for default in defaults {
            if self.type_limit.is_some() {
                return;
            }
            self.expand_type_root(Some(default), None);
        }
        for call in instances {
            if self.type_limit.is_some() {
                return;
            }
            self.expand_type_root(None, Some(call));
        }
    }

    // GEN-13d: each root expression or request has the program's own instance
    // limit to itself, while `seen_instances` avoids re-walking a body already
    // explored in this view.
    fn expand_type_root(
        &mut self,
        default: Option<super::omitted_defaults::CoverageInitializer>,
        call: Option<ForwardingInstance>,
    ) {
        if let Some(default) = &default {
            self.omitted.seed_budget(default);
        } else {
            self.omitted.reset_budget();
        }
        self.expanding = true;
        let mut expanded = HashMap::<Id, usize>::new();
        let mut pending = Vec::new();
        if let Some(default) = default {
            self.initializer_types(&default.default);
            pending.append(&mut self.pending_instances);
        }
        if let Some(call) = call {
            pending.push(call);
        }
        while self.type_limit.is_none() {
            if let Some(default) = self.omitted.next_initializer() {
                self.initializer_types(&default);
                pending.append(&mut self.pending_instances);
                continue;
            }
            let Some(mut call) = pending.pop() else {
                break;
            };
            let id = call.declaration;
            let Some(key) = call.coverage_key(self.program, self.scope) else {
                self.type_limit = Some(id);
                break;
            };
            let keys = self.seen_instances.entry(id).or_default();
            if !key.is_whole() || !keys.insert(key) {
                continue;
            }
            let count = expanded.entry(id).or_insert(0usize);
            *count += 1;
            if *count > self.program.most_instances() {
                self.type_limit = Some(id);
                break;
            }
            if let Some(made) =
                self.program
                    .make_instance(id, &call.generics, &call.requirements, call.inputs())
            {
                self.instance_types(&self.program.instance(made));
                pending.append(&mut self.pending_instances);
            }
        }
        self.expanding = false;
    }

    fn instance_types(&mut self, instance: &crate::instance_set::Instance) {
        for parameter in &instance.signature().parameters {
            self.record(&parameter.ty);
        }
        if let Some(result) = &instance.signature().result {
            self.record(result);
        }
        for (_, ty) in &instance.checked.branch_types {
            self.record(ty);
        }
        self.applications(instance.body());
        if let Some(lines) = instance.expectations() {
            self.expectation_types(lines);
        }
    }

    // GEN-39d.1: a closed application can introduce further applications
    // through its fields and parents, even without a constructor call.
    fn record(&mut self, ty: &Type) {
        if self.type_limit.is_some() {
            return;
        }
        // GEN-13d: even shallow fields can change a value argument on
        // every step. Bound the distinct applications from this one use.
        let mut expanded = HashMap::new();
        let mut pending = struct_applications(ty);
        while let Some(ty) = pending.pop() {
            let Type::Named {
                module,
                declaration,
                widths,
                arguments,
                ..
            } = &ty
            else {
                continue;
            };
            let owner = &self.program.modules[*module];
            let Some(Detail::Struct(read)) = owner.details.get(*declaration) else {
                continue;
            };
            if owner.declarations[*declaration]
                .test_owner
                .is_some_and(|test| (*module, Some(test)) != self.view)
            {
                continue;
            }
            let Some(key) = crate::canonical::canonical(self.program, &ty) else {
                continue;
            };
            if !self.seen_types.insert(key) {
                continue;
            }
            let id = (*module, *declaration);
            let count = expanded.entry(id).or_insert(0usize);
            *count += 1;
            if *count > self.program.most_instances()
                || !self.program.follows_arguments(id, arguments)
            {
                self.type_limit = Some(id);
                return;
            }
            for field in self
                .program
                .specialized_members(read, arguments, widths.as_deref())
                .into_iter()
                .flatten()
                .chain(
                    self.program
                        .specialized_parents(read, arguments, widths.as_deref())
                        .into_iter()
                        .flatten(),
                )
            {
                pending.extend(struct_applications(&field));
            }
            if !read.parents.is_empty() && abstract_struct(self.program, &ty) == Some(false) {
                self.structs.push(ty);
            }
        }
    }

    /// GEN-39c.7: coverage always judges the whole table, even when a
    /// concrete argument restricts which bodies can be reached here.
    fn choose(&mut self, call: &Call, pending: &mut Vec<Call>) -> Option<usize> {
        // GEN-39d.4: use the canonical generic arguments and pack
        // entries. Individual callbacks and const inputs affect the body
        // walk but never the choice table.
        let key = table_key(
            self.program,
            call.instance.declaration,
            &call.instance.generics,
            &call.instance.type_packs,
        );
        let index = match self.by_instance.get(&key) {
            Some(&index) => index,
            None => {
                let mut judged = self.judge(DispatchTarget {
                    declaration: call.instance.declaration,
                    generics: call.instance.generics.clone(),
                    type_packs: call.instance.type_packs.clone(),
                    requirements: Vec::new(),
                })?;
                // GEN-39e: this walk and the later passes ask for the same
                // instances. A mesh whose key chooses nothing has its one
                // candidate as `default`.
                let table = &mut judged.table;
                let choices = table.choices.iter_mut().map(|(_, target)| target);
                for target in choices.chain(&mut table.default) {
                    let given = (&target.generics[..], &target.type_packs[..]);
                    target.requirements =
                        candidate_answers(self.program, target.declaration, given, self.scope);
                }
                table.index_implementations(self.program);
                let index = self.tables.len();
                self.tables.push(judged);
                self.by_instance.insert(key, index);
                index
            }
        };
        let table = &self.tables[index].table;
        let given = call.selector.as_ref();
        let (choices, block) = within(self.program, table, given);
        for (_, target) in choices.map(|(_, slot, target)| (slot, target)).chain(block) {
            pending.push(call.implementation(self.program, target));
        }
        Some(index)
    }

    fn follow(&mut self, call: &Call, pending: &mut Vec<Call>) -> Result<(), (Location, Id)> {
        let program = self.program;
        let id = call.instance.declaration;
        let module = &program.modules[id.0];
        // SVC-3b: a binding with open arguments contributes the body
        // specialized for each interface use, reported at the binding.
        if matches!(
            module.declarations[id.1].kind,
            DeclarationKind::Interface(_)
        ) {
            for (at, &(_, adaptor)) in self.open_binds.iter().enumerate() {
                if let Some(generics) =
                    program.adaptor_arguments(adaptor, id, &call.instance.generics)
                {
                    let target = DispatchTarget {
                        declaration: adaptor,
                        generics,
                        type_packs: Vec::new(),
                        requirements: Vec::new(),
                    };
                    if !self
                        .applied
                        .iter()
                        .any(|(site, item)| *site == at && *item == target)
                    {
                        if self.applied.iter().filter(|(site, _)| *site == at).count()
                            >= program.most_instances()
                            || !program.follows_arguments(adaptor, &target.generics)
                        {
                            return Err((self.open_binds[at].0, adaptor));
                        }
                        self.applied.push((at, target));
                    }
                }
            }
        }
        let Some(Some(body)) = module.bodies.get(id.1) else {
            return Ok(());
        };
        let instance;
        let inputs = call.instance.inputs();
        let (body, caller, sites) = if call.instance.generics.is_empty()
            && call.instance.type_packs.is_empty()
            && self.scope.is_none()
            && call.instance.functions.is_empty()
            && call.instance.constants.values.is_empty()
            && !super::has_forwarded_calls(body)
        {
            (body, dispatch_caller(program, id, None, None), &[][..])
        } else {
            // CTRL-16: use the checked instance, whose type tests have
            // already discarded branches that do not compose.
            let answers;
            let requirements = if call.instance.requirements.is_empty() {
                let given = (&call.instance.generics[..], &call.instance.type_packs[..]);
                answers = candidate_answers(program, id, given, self.scope);
                &answers
            } else {
                &call.instance.requirements
            };
            let Some(made) =
                program.make_instance(id, &call.instance.generics, requirements, inputs)
            else {
                return Ok(());
            };
            instance = program.instance(made);
            self.instance_types(&instance);
            let sites = instance.checked.parameter_sites.as_slice();
            let request = Request {
                declaration: id,
                generics: &call.instance.generics,
                requirements,
                inputs,
            };
            let caller = dispatch_caller(program, id, Some(instance.key()), Some(&request));
            (instance.body(), caller, sites)
        };
        rounds::calls(program, &caller, &inputs, sites, body, pending);
        Ok(())
    }

    /// GEN-39g.6, TIME-12: the graph that lowering writes for the body of
    /// `call`, whose checked instance is `key`. Two instances that differ in
    /// a store proof alone are checked apart, and are one graph on a round.
    fn written_graph(&self, call: &Call, key: &InstanceKey) -> InstanceKey {
        let request = Request {
            declaration: call.instance.declaration,
            generics: &call.instance.generics,
            requirements: &call.instance.requirements,
            inputs: call.instance.inputs(),
        };
        dispatch_caller(self.program, key.declaration, Some(key), Some(&request))
    }

    fn walk(
        &mut self,
        roots: &[Call],
        at: Location,
        diagnostics: &mut Diagnostics,
    ) -> Option<BTreeSet<usize>> {
        let mut pending = roots.to_vec();
        let mut visits = HashMap::<Id, Visits>::new();
        let mut graph = rounds::Graph::default();
        let mut nodes = HashMap::<InstanceKey, NodeIndex>::new();
        let mut reached = BTreeSet::new();
        loop {
            if let Some(id) = self.type_limit {
                past_the_limit(&[at], id, self.program, diagnostics);
                return None;
            }
            let Some(mut call) = pending.pop() else { break };
            let id = call.instance.declaration;
            let Some(key) = call.instance.coverage_key(self.program, self.scope) else {
                past_the_limit(&[at], id, self.program, diagnostics);
                return None;
            };
            let selector = call
                .selector
                .as_ref()
                .and_then(|ty| crate::canonical::canonical(self.program, ty));
            let mut bodies = Vec::new();
            let table = if call.body {
                None
            } else {
                self.choose(&call, &mut bodies)
            };
            // GEN-13: an option that outgrew its budget has no value to tell
            // this call from one whose option is not known.
            if let Some(past) = bodies.iter().find(|next| next.instance.constants.outgrown) {
                past_the_limit(&[at], past.instance.declaration, self.program, diagnostics);
                return None;
            }
            // GEN-39g: two calls that give an option differently can choose
            // different instances, though the dispatch does not read it.
            let read = bodies
                .iter()
                .map(|next| &next.instance)
                .filter(|made| !made.constants.values.is_empty())
                .map(|made| {
                    let (generics, answers) = (&made.generics, &made.requirements);
                    self.program
                        .instance_key(made.declaration, generics, answers, made.inputs())
                })
                .collect();
            let next = if call.body {
                let written = self.written_graph(&call, &key);
                *nodes.entry(written).or_insert(graph.next())
            } else {
                graph.next()
            };
            let visit = visits.entry(id).or_default();
            let reach = (selector, call.body, read);
            let Some((node, fresh)) =
                visit.enter((key, self.program.most_instances()), reach, next)
            else {
                past_the_limit(&[at], id, self.program, diagnostics);
                return None;
            };
            graph.connect(&mut call, node);
            if !fresh {
                continue;
            }
            let start = pending.len();
            if call.body {
                if let Err((site, adaptor)) = self.follow(&call, &mut pending) {
                    past_the_limit(&[site], adaptor, self.program, diagnostics);
                    return None;
                }
            } else if let Some(index) = table {
                pending.extend(bodies);
                reached.insert(index);
                graph.table(node, index);
            }
            // GEN-40: an ask of a mesh ends the search for rounds. What its
            // members call is still called by the program (GEN-39d.5).
            let ask = !call.body
                && self.program.modules[id.0].declarations[id.1].kind == DeclarationKind::Mesh;
            for child in &mut pending[start..] {
                child.caller = (!ask).then_some(node);
            }
        }
        graph.finish(self);
        Some(reached)
    }
}

/// GEN-16: what answers each requirement of the candidate `id`, chosen with
/// these generic arguments and type packs, read in the view `scope`. The edge
/// to it has no ordinary call node to supply them. A dispatch or mesh itself
/// states none here: its call has the answers of the block.
fn candidate_answers(
    program: &Program,
    id: Id,
    (generics, type_packs): (&[Argument], &[TypePackArgument]),
    scope: Option<TestCandidateScope>,
) -> Vec<Answer> {
    let module = &program.modules[id.0];
    let declared = &module.declarations[id.1];
    if declared.kind.candidate().is_none() {
        return Vec::new();
    }
    let readers = BareReaders::new(program, module);
    let mut silent = Diagnostics::new();
    let mut typer = readers.reader(declared, &mut silent);
    std::rc::Rc::make_mut(&mut typer.env).test_candidates = scope;
    typer.constants.see(scope);
    typer.pack_answers(id, generics, type_packs)
}

/// A call as an implementation takes it: the callee and its arguments.
pub(crate) type ImplementationCall = (Callee, Vec<CallArgument>);

/// GEN-39c, GEN-40: for each table that can answer a call of a dispatch or a
/// mesh with these generic arguments, its place among the program's, and the
/// call that each of its implementations is, in the order of
/// [`DispatchTable::implementations`]. One that the struct of a dispatch's
/// argument rules out is no call (GEN-39e.7). A table answers a call in the view
/// that it was made for. Several tests can share one view.
///
/// A mesh given as a function has its options among the arguments here
/// (MESH-1, condition 5).
pub(crate) fn implementations(
    program: &Program,
    callee: &Callee,
    arguments: &[CallArgument],
) -> Vec<(usize, Vec<Option<ImplementationCall>>)> {
    let Some(id) = callee.declaration() else {
        return Vec::new();
    };
    let kind = program.modules[id.0].declarations[id.1].kind;
    let Some(public) = signature_of(program, id).filter(|_| kind.chooses_per_program()) else {
        return Vec::new();
    };
    let mut called = callee.clone();
    let mut given = called.take_service_options(public);
    given.extend_from_slice(arguments);
    let known = dispatch_selector(program, callee, arguments).and_then(|(_, known)| known);
    let mut found = Vec::new();
    for (place, table) in tables_of(program, callee) {
        let (choices, block) = within(program, table, known.as_ref());
        let mut taken = vec![false; table.slots.len()];
        for slot in choices
            .map(|(_, slot, _)| slot)
            .chain(block.map(|(slot, _)| slot))
        {
            taken[slot] = true;
        }
        let calls = table
            .implementations()
            .into_iter()
            .enumerate()
            .map(|(slot, target)| {
                let call = || implementation_call(program, (&called, public), &given, target);
                taken[slot].then(call)
            })
            .collect();
        found.push((place, calls));
    }
    found
}

/// The call of `target` that a call of the dispatch or mesh `callee`, of the
/// signature `public`, is.
fn implementation_call(
    program: &Program,
    (callee, public): (&Callee, &Signature),
    arguments: &[CallArgument],
    target: &DispatchTarget,
) -> ImplementationCall {
    // The default block has the public signature.
    let own = callee.declaration() == Some(target.declaration);
    let Some(candidate) = signature_of(program, target.declaration).filter(|_| !own) else {
        return (callee.clone(), arguments.to_vec());
    };
    // GEN-39b.6, FN-18: options are matched by name. MESH-9: the `path` of a
    // mesh has no slot in a candidate.
    let slots: Vec<_> = public.candidate_parameters(candidate).collect();
    let taken = arguments.iter().filter_map(|argument| {
        let slot = slots.get(argument.parameter?).copied().flatten()?;
        Some(CallArgument {
            parameter: Some(slot),
            ..argument.clone()
        })
    });
    (candidate_callee(callee, target), taken.collect())
}

/// MESH-10, GEN-42: the name of the function that the run statement of
/// `module` takes. `None` where it has none.
pub fn entry_name(program: &Program, module: usize) -> Option<Location> {
    let module = &program.modules[module];
    let call = &module.run_body.as_ref()?.call;
    let id = called_or_referenced(call)?.declaration()?;
    Some(name_at(module, call.at, id))
}

/// GEN-39d.5: keep a separate reporting site for each program entry.
/// A function supplied as an argument is a call even if never invoked.
fn root(program: &Program, module: &Module, expr: &Expr) -> Option<(Location, Vec<Call>)> {
    let id = called_or_referenced(expr)?.declaration()?;
    let mut calls = Vec::new();
    expr.walk(&mut |part| {
        crate::instance_set::visit_anonymous_bodies(part, &mut |value| {
            let call = Call::read(program, value);
            calls.extend(call.map(|call| call.given(None, value.at)));
        });
    });
    Some((name_at(module, expr.at, id), calls))
}

fn check_view(
    program: &Program,
    view: View,
    body: Option<&Body>,
    reported: &mut HashSet<Location>,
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
    if view.1.is_none() {
        if let Some(run) = &module.run {
            cover.written_types(run.owner);
        }
        for store in &module.store {
            cover.written_types(store.owner);
        }
        if let Some(store) = &module.store_body {
            cover.applications(store);
        }
        if let Some(run) = &module.run_body {
            cover.local_types(&run.locals);
            cover.expression_tree(&run.call);
        }
    }
    for (binding, typed) in module.binds.iter().zip(&module.bind_bodies) {
        if binding.test != view.1 {
            continue;
        }
        cover.written_types(binding.owner);
        let Some(typed) = typed else { continue };
        cover.applications(typed);
        if let Some(Stmt::Bind(bind)) = typed.statements.first() {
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
    cover.specialized_types();
    // A specialized body can introduce another application of a generic
    // struct. Only publish choices once every root has seen all of them.
    loop {
        let before = cover.structs.len();
        let Some(reached) = roots
            .iter()
            .map(|(at, calls)| cover.walk(calls, *at, diagnostics))
            .collect::<Option<Vec<_>>>()
        else {
            return Vec::new();
        };
        let mut applied = 0;
        let mut bound = vec![BTreeSet::new(); cover.open_binds.len()];
        while let Some((at, target)) = cover.applied.get(applied).cloned() {
            applied += 1;
            let site = cover.open_binds[at].0;
            let Some(tables) = cover.walk(&[Call::body(target)], site, diagnostics) else {
                return Vec::new();
            };
            bound[at].extend(tables);
        }
        // Selected implementations can themselves omit generic defaults.
        cover.specialized_types();
        if cover.type_limit.is_some() {
            // The next walk reports the bound at the program entry.
            continue;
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
            for site in std::mem::take(&mut cover.recursive) {
                // ERR-9: several program views can reach the same bad call.
                if !reported.insert(site) {
                    continue;
                }
                diagnostics.emit(error(
                    Category::Operator,
                    codes::DISPATCH_RECURSIVE,
                    site,
                    "a dispatch on a round must take a part of the enclosing selector".into(),
                    "GEN-39g",
                ));
            }
            let judged = std::mem::take(&mut cover.tables);
            return judged.into_iter().map(|item| item.table).collect();
        }
        cover.recursive.clear();
        cover.tables.clear();
        cover.by_instance.clear();
    }
}

/// GEN-39c/d, GEN-40: check every program and return its choices for publication.
pub(crate) fn check(program: &Program, diagnostics: &mut Diagnostics) -> Vec<DispatchTable> {
    if !program
        .modules
        .iter()
        .flat_map(|module| &module.declarations)
        .any(|decl| decl.kind.chooses_per_program())
    {
        return Vec::new();
    }
    let mut tables = Vec::new();
    let mut reported = HashSet::new();
    for (m, module) in program.modules.iter().enumerate() {
        if module.run_body.is_some() {
            tables.extend(check_view(
                program,
                (m, None),
                None,
                &mut reported,
                diagnostics,
            ));
        }
        for (test, body) in module.test_bodies.iter().enumerate() {
            if let Some(body) = body {
                tables.extend(check_view(
                    program,
                    (m, Some(test)),
                    Some(body),
                    &mut reported,
                    diagnostics,
                ));
            }
        }
    }
    tables
}

/// GEN-13d: at the bound, another selector and the default still count
/// as visits to an existing instance. Only a new argument exhausts it.
#[test]
fn selectors_do_not_consume_the_instance_budget() {
    let program = Program::default();
    let key = |n: usize| {
        program.instance_key(
            (0, 0),
            &[Argument::Constant(crate::Constant {
                text: n.to_string(),
                value: crate::ConstantValue::Int(n as i64),
            })],
            &[],
            Default::default(),
        )
    };
    let mut visits = Visits::default();
    let limit = 3;
    let mut enter = |key, selector, body, n| {
        visits
            .enter(
                (key, limit),
                (selector, body, Vec::new()),
                NodeIndex::new(n),
            )
            .map(|(_, fresh)| fresh)
    };
    for n in 0..limit {
        assert_eq!(enter(key(n), None, false, n), Some(true));
    }
    let concrete = Some("A".into());
    assert_eq!(enter(key(0), concrete, false, limit), Some(true));
    assert_eq!(enter(key(0), None, true, limit + 1), Some(true));
    assert_eq!(enter(key(0), None, false, limit + 2), Some(false));
    assert_eq!(enter(key(limit), None, false, limit + 2), None);
}

/// GEN-13, GEN-39d.1: one test's calls share the search for what it uses, and
/// each call has the whole of the program's limit to itself.
#[test]
fn each_root_of_a_view_has_its_own_instance_limit() {
    let limited = |calls: &str| {
        let source = format!(
            "abstract struct Item {{ id: str }}
struct One : Item {{}}
dispatch describe(x: atomic<Item>) -> str
impl fn describe(x: atomic<One>) -> str => x.id
fn show<T>(x: atomic<Item>, v: T) -> str => describe(x)
fn number(x: atomic<Item>) -> str => show(x, 1)
fn text(x: atomic<Item>) -> str => show(x, \"s\")
fn both(x: atomic<Item>) -> str => show(x, show(x, 1))
test views {{
{calls}}}
"
        );
        crate::tests::read_with_core(
            &source,
            || (),
            |program, found| {
                assert!(!found.has_errors(), "{found:?}");
                let mut program = program.clone();
                program.limits =
                    crate::limits::Limits::DEFAULT.with(crate::limits::Limit::Instances, 1);
                let mut diagnostics = Diagnostics::new();
                check(&program, &mut diagnostics);
                let codes = diagnostics
                    .as_slice()
                    .iter()
                    .map(|report| report.code.clone());
                codes.collect::<Vec<_>>()
            },
        )
    };
    let number = "    assert eval number(x: [One(id: \"a\")]) == [\"a\"]\n";
    let text = "    assert eval text(x: [One(id: \"a\")]) == [\"a\"]\n";
    assert!(limited(&format!("{number}{text}")).is_empty());
    let both = "    assert eval both(x: [One(id: \"a\")]) == [\"a\"]\n";
    let past = hgl_diagnostics::Code::Catalogued(codes::INSTANCE_LIMIT);
    assert_eq!(limited(both), [past]);
}

/// GEN-13, GEN-39d.1: independent calls in one view are not counted against a
/// single shared type-search bound, and each root respects the program's own
/// instance limit, including through omitted defaults.
#[test]
fn independent_calls_in_a_view_are_not_counted_together() {
    let source = "abstract struct Item { id: str }
struct One : Item {}
dispatch describe(x: atomic<Item>) -> str
impl fn describe(x: atomic<One>) -> str => x.id
native fn tag<const n: i64>() -> i64
fn show<const n: i64>(x: atomic<Item>, const opt: i64 = n) -> str => describe(x)
const fn ring<const n: i64>(k: i64) -> i64 => if k <= 0 { n } else { ring<((n + 1) % 3)>(k - 1) }
test views {
    assert eval show<0>(x: [One(id: \"a\")]) == [\"a\"]
    assert eval show<1>(x: [One(id: \"a\")]) == [\"a\"]
}
test ringed {
    assert ring<0>(1) == 1
    assert eval show<0>(x: [One(id: \"a\")]) == [\"a\"]
}
";
    crate::tests::read_with_core(
        source,
        || (),
        |program, found| {
            assert!(!found.has_errors(), "{found:?}");
            let (module, _) = program
                .modules
                .iter()
                .enumerate()
                .find(|(_, m)| m.declarations.iter().any(|d| d.name == "tag"))
                .expect("test module");
            let tag = program.modules[module]
                .declarations
                .iter()
                .position(|d| d.name == "tag")
                .expect("tag declaration");
            let ring = program.modules[module]
                .declarations
                .iter()
                .position(|d| d.name == "ring")
                .expect("ring declaration");
            // More than INSTANCES distinct independent roots in one view must
            // not exhaust the type search, even when the program limit is 1.
            let mut tight = program.clone();
            tight.limits = crate::limits::Limits::DEFAULT.with(crate::limits::Limit::Instances, 1);
            let mut cover = Cover::new(&tight, (module, Some(0)));
            for n in 0..=crate::INSTANCES {
                cover.pending_instances.push(
                    Call::body(DispatchTarget {
                        declaration: (module, tag),
                        generics: vec![Argument::Constant(crate::Constant {
                            text: n.to_string(),
                            value: crate::ConstantValue::Int(n as i64),
                        })],
                        type_packs: Vec::new(),
                        requirements: Vec::new(),
                    })
                    .instance,
                );
            }
            cover.specialized_types();
            assert_eq!(cover.type_limit, None);
            assert_eq!(
                cover.seen_instances[&(module, tag)].len(),
                crate::INSTANCES + 1
            );

            // Two independent `eval` roots omitting a default of `show<0>` and
            // `show<1>` pass even when the program limit is 1.
            let mut diagnostics = Diagnostics::new();
            check_view(
                &tight,
                (module, Some(0)),
                tight.modules[module].test_bodies[0].as_ref(),
                &mut HashSet::new(),
                &mut diagnostics,
            );
            assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");

            // One root expanding 3 instances of `ring` rejects at limit 2 and
            // passes at limit 3.
            let mut two = program.clone();
            two.limits = crate::limits::Limits::DEFAULT.with(crate::limits::Limit::Instances, 2);
            let mut cover = Cover::new(&two, (module, Some(1)));
            cover.applications(two.modules[module].test_bodies[1].as_ref().unwrap());
            cover.specialized_types();
            assert_eq!(cover.type_limit, Some((module, ring)));

            let mut three = program.clone();
            three.limits = crate::limits::Limits::DEFAULT.with(crate::limits::Limit::Instances, 3);
            let mut diagnostics = Diagnostics::new();
            check(&three, &mut diagnostics);
            assert!(diagnostics.as_slice().is_empty(), "{diagnostics:?}");
        },
    );
}
