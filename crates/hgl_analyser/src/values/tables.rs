//! Temporary storage and joins for the lexical and projected typing
//! tables (#1442). Body readers ask the environment about an owner and
//! use. Only the table builders and unconverted readers need positions.

use std::cell::RefCell;
use std::collections::HashMap;

use hgl_diagnostics::Location;
use hgl_source::{FileId, Span};

use super::{PackTypes, ResolvedWritten, Selecting, dependent_packs::MemberFault};
use crate::body::OwnerId;
use crate::program::{Binding, Module, Program};
use crate::types::{Argument, CallArguments, Type};

/// What the earlier passes found of a module, each by the file and
/// offset it is written at. It holds references only, so it is copied
/// to each `Typer` (`Copy`).
#[derive(Clone, Copy)]
pub(super) struct Tables<'a> {
    /// What each name resolved to (UNIT-10).
    pub(super) bindings: &'a HashMap<(FileId, u32), &'a Binding>,
    /// What each written type means.
    pub(super) written: &'a HashMap<(FileId, u32), &'a Type>,
    /// The generic arguments each call writes (GEN-8).
    pub(super) calls: &'a HashMap<(FileId, u32), &'a CallArguments>,
    /// Where each call is put whose candidate a generic parameter of the
    /// declaration being read selects, for each instance to select
    /// ([`Selecting`]). A `RefCell` lets a reader that holds
    /// the tables by a shared reference add to it.
    pub(super) selecting: &'a RefCell<Vec<Selecting>>,
}

/// What the earlier passes found of `module`, by where each is written:
/// what each name resolved to, what each written type means, and the
/// generic arguments each call writes ([`Tables`]).
#[allow(clippy::type_complexity)]
pub(super) fn tables(
    module: &Module,
) -> (
    HashMap<(FileId, u32), &Binding>,
    HashMap<(FileId, u32), &Type>,
    HashMap<(FileId, u32), &CallArguments>,
) {
    let bindings = module
        .uses
        .iter()
        .map(|used| ((used.at.file, used.at.span.start), &used.binding))
        .collect();
    let written = module
        .written
        .iter()
        .map(|written| ((written.at.file, written.at.span.start), &written.ty))
        .collect();
    let calls = module
        .call_arguments
        .iter()
        .map(|call| ((call.at.file, call.at.span.start), call))
        .collect();
    (bindings, written, calls)
}

/// Applies body-level resolved `type(...)` annotations back to `module.written`
/// for non-generic declarations, tests, constants, and defaults so later passes
/// such as `sizes::applied_sizes` see concrete constant arguments (TYPE-18).
pub(super) fn apply_resolved_written(module: &mut Module, resolved: ResolvedWritten) {
    if resolved.is_empty() {
        return;
    }
    let mut latest: HashMap<Location, Type> = HashMap::new();
    for (key, ty) in resolved {
        latest.insert(key, ty);
    }
    for entry in &mut module.written {
        if let Some(ty) = latest.get(&entry.at) {
            entry.ty = ty.clone();
        }
    }
}

/// Positions of the lexical records an instance can revisit (GEN-7).
/// A reread uses the declaration's range instead of rebuilding the
/// enclosing module's lookup tables for every concrete configuration.
#[derive(Debug, Clone)]
pub(crate) struct InstanceSites {
    /// Positions in the module’s bindings table.
    pub(super) bindings: Vec<Site>,
    /// Positions in the module’s written table.
    pub(super) written: Vec<Site>,
    /// Positions in the module’s calls table.
    pub(super) calls: Vec<Site>,
}

type Site = ((FileId, u32), usize);
/// CTRL-16: faults held until the selected branch reads the type.
pub(super) type GuardedPackFaults = HashMap<(FileId, u32), (Location, MemberFault)>;

#[cfg(test)]
thread_local! {
    /// Number of full module indexes constructed on this test thread.
    pub(crate) static INDEX_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl InstanceSites {
    /// Index the lexical records of a module once.
    pub(super) fn new(module: &Module) -> Self {
        #[cfg(test)]
        INDEX_BUILDS.set(INDEX_BUILDS.get() + 1);
        Self {
            bindings: index_sites(module.uses.iter().map(|used| used.at)),
            written: index_sites(module.written.iter().map(|written| written.at)),
            calls: index_sites(module.call_arguments.iter().map(|call| call.at)),
        }
    }
}

fn index_sites(locations: impl Iterator<Item = Location>) -> Vec<Site> {
    let mut sites: Vec<_> = locations
        .enumerate()
        .map(|(index, at)| ((at.file, at.span.start), index))
        .collect();
    sites.sort_unstable();
    sites
}

/// The lexical records in the declaration or default at `at`.
pub(super) fn sites_in(sites: &[Site], at: Location) -> &[Site] {
    #[cfg(test)]
    crate::lookup::LEXICAL_LOOKUPS.set(crate::lookup::LEXICAL_LOOKUPS.get() + 1);
    let Location { file, span } = at;
    let start = sites.partition_point(|(position, _)| *position < (file, span.start));
    let end = sites.partition_point(|(position, _)| *position < (file, span.end));
    &sites[start..end]
}

/// FN-7, GEN-8: use the two existing sorted indexes to restrict
/// dependency evidence to this discarded lambda, even in a large module.
pub(super) fn lambda_sites<'a>(
    program: &'a Program,
    module: usize,
    lambda: super::Written<'_>,
) -> (
    impl Iterator<Item = &'a crate::types::WrittenType>,
    impl Iterator<Item = &'a CallArguments>,
) {
    let sites = &program.instance_sites[module];
    let unit = &program.modules[module];
    let at = lambda.at();
    (
        sites_in(&sites.written, at)
            .iter()
            .map(|&(_, i)| &unit.written[i]),
        sites_in(&sites.calls, at)
            .iter()
            .map(|&(_, i)| &unit.call_arguments[i]),
    )
}

/// The lexical records of a GEN-7 instance after substitution.
pub(super) struct Projected<'a> {
    /// The declaration's lexical bindings.
    bindings: HashMap<(FileId, u32), &'a Binding>,
    /// Projected annotations, owned for the lifetime of the read.
    annotations: Vec<((FileId, u32), Type)>,
    /// Projected explicit call arguments.
    arguments: Vec<((FileId, u32), CallArguments)>,
    /// GEN-1: a result used where an ordinary type is needed.
    pub(super) absent_type_uses: HashMap<(FileId, u32), Location>,
    /// CTRL-16: deferred faults in conditional branches.
    pub(super) guarded_pack_faults: GuardedPackFaults,
}

impl Projected<'_> {
    /// Borrow this instance's projected records for the shared typer.
    #[allow(clippy::type_complexity)]
    pub(super) fn tables(
        &self,
    ) -> (
        &HashMap<(FileId, u32), &Binding>,
        HashMap<(FileId, u32), &Type>,
        HashMap<(FileId, u32), &CallArguments>,
    ) {
        let written = self.annotations.iter().map(|(at, ty)| (*at, ty)).collect();
        let calls = self
            .arguments
            .iter()
            .map(|(at, call)| (*at, call))
            .collect();
        (&self.bindings, written, calls)
    }
}

/// UNIT-7: a default reads only its own annotations and applications,
/// with the enclosing owner's bindings.
pub(super) enum Projection<'a> {
    /// A full generic instance.
    Body(OwnerId),
    /// One omitted argument of a generic instance.
    Default(super::Written<'a>),
}

/// Project only this owner's lexical records, in the table's original order.
pub(super) fn project_instance<'a>(
    program: &'a Program,
    module: usize,
    scope: Projection<'_>,
    map: &[(Location, &Argument)],
    pack_types: &PackTypes,
    branches: &[Span],
    project: &dyn Fn(&Type) -> Type,
) -> Projected<'a> {
    let owner = &program.modules[module];
    let store = &program.typing_tree().store;
    let id = match scope {
        Projection::Body(id) => id,
        Projection::Default(value) => value.owner,
    };
    let body = store.owner(id);
    let file = store.files[body.key.file as usize].file;
    let at = Location::new(file, body.origin(body.at).span);
    let fallback;
    let sites = if let Some(sites) = program.instance_sites.get(module) {
        sites
    } else {
        fallback = InstanceSites::new(owner);
        &fallback
    };
    let bindings = sites_in(&sites.bindings, at)
        .iter()
        .map(|&(at, index)| (at, &owner.uses[index].binding))
        .collect();
    let region = match scope {
        Projection::Body(_) => at,
        Projection::Default(value) => value.at(),
    };
    let absent: Vec<_> = map
        .iter()
        .filter(|_| matches!(scope, Projection::Body(_)))
        .filter_map(|(at, argument)| matches!(argument, Argument::NoResult).then_some(*at))
        .collect();
    let needs_absent_type = |ty: &Type| {
        !absent.is_empty()
            && ty.any_part(
                &|part| matches!(part, Type::Parameter { at, .. } if absent.contains(at)),
                &|_| false,
            )
    };
    let mut guarded_pack_faults = HashMap::new();
    let mut project_written = |key, at: Location, ty: &Type| {
        if branches
            .iter()
            .any(|branch| branch.start <= at.span.start && at.span.end <= branch.end)
            && let Err(fault) = pack_types.project(ty, map)
        {
            guarded_pack_faults.entry(key).or_insert((at, fault));
            return Type::Unknown;
        }
        project(ty)
    };
    let mut absent_type_uses = HashMap::new();
    let projected: Vec<_> = sites_in(&sites.written, region)
        .iter()
        .map(|&(key, index)| {
            let written = &owner.written[index];
            if needs_absent_type(&written.ty) {
                absent_type_uses.insert(key, written.at);
            }
            (key, project_written(key, written.at, &written.ty))
        })
        .collect();
    let projected_calls: Vec<_> = sites_in(&sites.calls, region)
        .iter()
        .map(|&(at_key, index)| {
            let call = &owner.call_arguments[index];
            let arguments = call
                .arguments
                .iter()
                .map(|(at, argument)| {
                    let argument = match argument {
                        // GEN-1: a bare argument can forward the absence
                        // to another result-only parameter. The receiving
                        // signature checks which slots admit it.
                        Argument::Type(Type::Parameter { at, .. }) if absent.contains(at) => {
                            Argument::NoResult
                        }
                        Argument::Type(ty) => {
                            if needs_absent_type(ty) {
                                absent_type_uses.entry(at_key).or_insert(*at);
                            }
                            Argument::Type(project_written(at_key, *at, ty))
                        }
                        crate::Argument::Constant(_) => crate::instance::placed(argument, map),
                        crate::Argument::NoResult => crate::Argument::NoResult,
                    };
                    (*at, argument)
                })
                .collect();
            (
                at_key,
                CallArguments {
                    at: call.at,
                    arguments,
                },
            )
        })
        .collect();
    Projected {
        bindings,
        annotations: projected,
        arguments: projected_calls,
        absent_type_uses,
        guarded_pack_faults,
    }
}

/// TYPE-5: project only the field's own annotations and calls. A nested
/// default can still consult the enclosing module's other lexical entries.
pub(super) fn field_default<R>(
    owner: &Module,
    initialized: super::Written<'_>,
    map: &[(Location, &Argument)],
    read: impl FnOnce(Tables<'_>) -> R,
) -> R {
    project_operand(
        owner,
        initialized,
        map,
        |ty| crate::declared::substitute_within(ty, map),
        read,
    )
}

/// TYPE-18 and TYPE-5: a cold query specializes nested applications,
/// whereas a field default only substitutes generic parameters.
pub(super) fn project_operand<R>(
    owner: &Module,
    initialized: super::Written<'_>,
    map: &[(Location, &Argument)],
    project: impl Fn(&Type) -> Type,
    read: impl FnOnce(Tables<'_>) -> R,
) -> R {
    let (bindings, mut written, mut calls) = tables(owner);
    let span = initialized.span();
    let within = |(file, start)| {
        !map.is_empty() && file == initialized.at().file && (span.start..span.end).contains(&start)
    };
    // A written type or call argument in the expression can refer to
    // the struct's generic parameters, just as its local values can.
    let types: Vec<_> = written
        .iter()
        .filter(|&(&at, _)| within(at))
        .map(|(&at, ty)| (at, project(ty)))
        .collect();
    written.extend(types.iter().map(|(at, ty)| (*at, ty)));
    let applied_calls: Vec<_> = calls
        .iter()
        .filter(|&(&at, _)| within(at))
        .map(|(&at, call)| {
            (
                at,
                CallArguments {
                    at: call.at,
                    arguments: call
                        .arguments
                        .iter()
                        .map(|(at, argument)| (*at, crate::instance::placed(argument, map)))
                        .collect(),
                },
            )
        })
        .collect();
    calls.extend(applied_calls.iter().map(|(at, call)| (*at, call)));

    read(Tables {
        bindings: &bindings,
        written: &written,
        calls: &calls,
        selecting: &RefCell::new(Vec::new()),
    })
}

impl Module {
    /// All recorded annotations, in publication order, for whole-module checks.
    pub(super) fn annotations(&self) -> impl Iterator<Item = &crate::types::WrittenType> {
        self.written.iter()
    }
}

/// Finds the owning file index, `InstantiateDecl` parse handle and owner
/// for `at`.
pub(super) fn instantiation_syntax(
    program: &Program,
    module: &Module,
    at: Location,
) -> Option<(usize, crate::body::ParseHandle, OwnerId)> {
    module
        .instantiations
        .iter()
        .zip(&module.instantiation_owners)
        .find_map(|((file_index, handle), owner)| {
            let file = module.files.get(*file_index)?.file;
            let body = program.typing_tree().store.owner(*owner);
            let span = body.origin(body.at).span;
            (file == at.file && span.start <= at.span.start && at.span.end <= span.end)
                .then(|| (*file_index, handle.clone(), *owner))
        })
}

/// FMT-3: a late pattern read can belong to any statement of a
/// combined body. Its HIR still carries the call location (#1442).
pub(super) fn format_owner<'a>(
    program: &Program,
    owners: &'a [crate::Declaration],
    at: Location,
) -> &'a crate::Declaration {
    owners
        .iter()
        .find(|owner| {
            let span = owner.extent(program);
            owner.at.file == at.file && span.start <= at.span.start && at.span.end <= span.end
        })
        .unwrap_or(&owners[0])
}

impl Program {
    /// GEN-3, TST-1: the types published within a declaration or test.
    pub(super) fn owner_annotations(
        &self,
        owner: OwnerId,
    ) -> impl Iterator<Item = &crate::types::WrittenType> {
        let store = &self.typing_tree().store;
        let body = store.owner(owner);
        let header = body.key.file as usize;
        let module = super::required(self.module_by_header[header]);
        let at = Location::new(store.files[header].file, body.origin(body.at).span);
        let sites = self.instance_sites.get(module);
        published(
            &self.modules[module].written,
            sites.map(|sites| {
                let written = &sites.written;
                let start = written.partition_point(|(key, _)| *key < (at.file, at.span.start));
                // Include an empty recovery site at the end of the declaration.
                let end = written.partition_point(|(key, _)| *key <= (at.file, at.span.end));
                &written[start..end]
            }),
        )
        .filter(move |read| {
            read.at.file == at.file
                && at.span.start <= read.at.span.start
                && read.at.span.end <= at.span.end
        })
    }

    /// TST-1: a test checks its own statements. Each declaration inside
    /// the test checks its annotations separately, once per instance.
    pub(super) fn test_annotations<'a>(
        &'a self,
        module: &Module,
        test: usize,
    ) -> impl Iterator<Item = &'a crate::types::WrittenType> + use<'a> {
        let nested: Vec<_> = module
            .declarations
            .iter()
            .filter(|declaration| declaration.test_owner == Some(test))
            .map(|declaration| declaration.extent(self))
            .collect();
        self.owner_annotations(module.tests[test].owner)
            .filter(move |written| {
                let span = written.at.span;
                !nested
                    .iter()
                    .any(|inner| inner.start <= span.start && span.end <= inner.end)
            })
    }

    /// FN-4, FN-17: variable uses can connect different statements in
    /// one graph. Restore resolution order after the owner range join so
    /// capture trials take dependent statements in the same order.
    pub(super) fn variable_uses(
        &self,
        owner: OwnerId,
    ) -> impl Iterator<Item = (Location, Location)> {
        let store = &self.typing_tree().store;
        let body = store.owner(owner);
        let header = body.key.file as usize;
        let module = super::required(self.module_by_header[header]);
        let at = Location::new(store.files[header].file, body.origin(body.at).span);
        let unit = &self.modules[module];
        let mut uses: Vec<_> = sites_in(&self.instance_sites[module].bindings, at)
            .iter()
            .filter_map(|&(_, index)| {
                let usage = &unit.uses[index];
                if let Binding::Local {
                    at,
                    kind: crate::LocalKind::Var,
                } = usage.binding
                {
                    Some((index, at, usage.at))
                } else {
                    None
                }
            })
            .collect();
        uses.sort_unstable_by_key(|&(index, _, _)| index);
        uses.into_iter().map(|(_, target, usage)| (target, usage))
    }

    /// TYPE-18: recover the declaration use of a deferred table record
    /// which still stores only a location (#1442).
    pub(super) fn declaration_operand(
        &self,
        module: &Module,
        at: Location,
    ) -> Option<(usize, super::Written<'_>)> {
        let (index, declaration) =
            module
                .declarations
                .iter()
                .enumerate()
                .find(|(_, declaration)| {
                    let span = declaration.extent(self);
                    declaration.at.file == at.file
                        && span.start <= at.span.start
                        && at.span.end <= span.end
                })?;
        let body = self.typing_tree().store.owner(declaration.typing_owner());
        Some((index, self.at_site(body.sites.at(at)?)?))
    }

    /// GEN-7: annotations inside one body use, in publication order.
    /// The temporary index (#1442) orders by position, so restore the
    /// table order before the first size fault selects a report.
    pub(super) fn annotations_in(
        &self,
        owner: OwnerId,
        used: crate::body::Use,
    ) -> impl Iterator<Item = &crate::types::WrittenType> {
        let body = self.operand_use(owner, used);
        let module = super::required(self.module_by_header[body.body().key.file as usize]);
        let at = body.at();
        let sites = sites_in(&self.instance_sites[module].written, at);
        published(&self.modules[module].written, Some(sites))
            .filter(move |read| read.at.span.end <= at.span.end)
    }
}

/// A cold TYPE-18 query runs before the body pass builds its indexes.
/// Stream the table in publication order then. With an index, restore
/// that order among just the selected records.
fn published<'a, T>(
    records: &'a [T],
    selected: Option<&[Site]>,
) -> impl Iterator<Item = &'a T> + use<'a, T> {
    let mut indices = Vec::new();
    let mut scan = records;
    if let Some(sites) = selected {
        indices.extend(sites.iter().map(|&(_, index)| index));
        indices.sort_unstable();
        scan = &[];
    }
    scan.iter()
        .chain(indices.into_iter().map(|index| &records[index]))
}

impl Program {
    /// GEN-17: check one declaration in publication order, annotations
    /// before explicit type arguments (GEN-8). Keep the positional join
    /// here until #1442 keys both tables by use. Requirements read their
    /// own members and CTRL-16 leaves guarded branches to the instance.
    pub(super) fn pack_member_types(&self, owner: OwnerId) -> impl Iterator<Item = &Type> {
        let store = &self.typing_tree().store;
        let body = store.owner(owner);
        let header = body.key.file as usize;
        let module = super::required(self.module_by_header[header]);
        let unit = &self.modules[module];
        let span = body.origin(body.at).span;
        let at = Location::new(store.files[header].file, span);
        let requires = body
            .root(crate::body::Slot::Requires)
            .map(|used| body.origin(used.at).span);
        let branches = std::cell::OnceCell::new();
        let sites = self.instance_sites.get(module);
        let annotations = self.owner_annotations(owner);
        let calls = published(
            &unit.call_arguments,
            sites.map(|sites| sites_in(&sites.calls, at)),
        );
        let arguments = calls
            .flat_map(|call| &call.arguments)
            .filter_map(|(at, arg)| match arg {
                crate::types::Argument::Type(ty) => Some((*at, ty)),
                _ => None,
            });
        annotations
            .map(|read| (read.at, &read.ty))
            .chain(arguments)
            .filter_map(move |(site, ty)| {
                let within =
                    |outer: Span| outer.start <= site.span.start && site.span.end <= outer.end;
                if site.file != at.file
                    || !within(span)
                    || requires.is_some_and(within)
                    || !ty.any_part(&|part| matches!(part, Type::PackMember { .. }), &|_| false)
                    || branches
                        .get_or_init(|| super::pack_key_branches(store, body))
                        .iter()
                        .copied()
                        .any(within)
                {
                    return None;
                }
                Some(ty)
            })
    }
}

impl Module {
    /// TYPE-18: publish a resolved declaration annotation in its original slot.
    pub(super) fn resolve_annotation(&mut self, slot: usize, ty: Type) {
        self.written[slot].ty = ty;
    }
}
