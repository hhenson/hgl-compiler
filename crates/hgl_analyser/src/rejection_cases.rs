//! Which bodies a rejection case need not read (TST-13): layer 17, beside
//! the entry points of `pipeline`.
//!
//! ```text
//! names and signatures of a case --[Surviving::left_out]--> the bodies to leave unread
//! ```
//!
//! A case is the surviving source with one item put back, and the surviving
//! source alone has no error. So an error of the case is in what the item
//! makes the analyser read, or in what it changes. Every pass still runs over
//! the whole case, in its one order, and reads every signature, constant,
//! default and candidate. Only the body of a surviving function or test is
//! left unread, and only where all of these hold:
//!
//! * The item does not reach it by name, nor does anything else that is read
//!   (UNIT-10). A candidate is reached without its name, by a symbol or a
//!   requirement (GEN-5, GEN-16), so the bodies of candidates are read.
//! * It does not reach what the item changes: a name that the item binds
//!   (UNIT-12), or an operator that the item has a candidate for (GEN-5).
//!
//! What a body means to another is not in names alone in two places. The uses
//! of a store key have one type in a program (TIME-12): see
//! [`Surviving::agrees`]. And a dispatch or a mesh is covered for each struct
//! that the program writes (GEN-39d): see [`meets_dispatch`]. An import adds
//! the structs of every module it leads to, named or not (GEN-39d.1). A case
//! that this page does not answer for is read whole.
//!
//! The names of a program answer one more question of `pipeline`: what the
//! modules' own tests reach ([`ModuleTests`], UNIT-14).

use std::collections::{HashMap, HashSet};

use hgl_diagnostics::{Diagnostic, Location};
use hgl_source::FileId;

use crate::body::{OwnerId, Slot};
use crate::cycles::Needed;
use crate::program::{Binding, Declaration, DeclarationKind, Module, Program};
use crate::store_keys::ReadKeys;
use crate::types::Detail;

/// The uses of the store keys in each program of an analysis: one for each
/// application, by its file, where they are read apart (UNIT-14), after one for
/// the modules alone where their tests need it, or else the one program of all
/// the files. Where the modules' tests use a key, each has their uses.
pub(crate) type ProgramKeys = Vec<(Option<FileId>, ReadKeys)>;

/// What the analysis of the surviving source leaves for its cases.
///
/// A case that is a whole file has a body store of its own (TST-18), where an
/// [`OwnerId`] means something else. So an owner is known here by where it is
/// written.
pub(crate) struct Surviving {
    /// Whether the surviving source has no error: one in a body that a case
    /// leaves unread would be missed.
    without_errors: bool,
    files: HashSet<FileId>,
    imports: HashSet<Location>,
    owners: HashSet<Location>,
    /// The types that each store key has (TIME-12).
    keys: ProgramKeys,
}

impl Surviving {
    /// The surviving source, as `program` has it once it is analysed.
    pub(crate) fn of(program: &Program, keys: ProgramKeys, without_errors: bool) -> Self {
        let files = || program.modules.iter().flat_map(|module| &module.files);
        Self {
            without_errors,
            files: files().map(|file| file.file).collect(),
            imports: files()
                .flat_map(|file| &file.imports)
                .map(|import| import.at)
                .collect(),
            owners: (program.modules.iter().flat_map(owners))
                .map(|owner| written_at(program, owner))
                .collect(),
            keys,
        }
    }

    /// The types of each store key, without the rest.
    pub(crate) fn into_program_keys(self) -> ProgramKeys {
        self.keys
    }

    /// The functions and tests of the case `program` whose bodies are left
    /// unread: none where the whole case is to be read. Asked once the names
    /// are bound and the signatures read.
    pub(crate) fn left_out(&self, program: &Program) -> HashSet<OwnerId> {
        self.unread(program).unwrap_or_default()
    }

    /// TIME-12: whether the key uses of a case that left bodies unread say
    /// all that the whole case would: in each program, each key that the
    /// surviving source uses too has the type it has there. Two applications
    /// can give one key two types (UNIT-14), so none answers for another.
    pub(crate) fn agrees(&self, case: &[(Option<FileId>, ReadKeys)]) -> bool {
        self.keys.len() == case.len()
            && (self.keys.iter().zip(case)).all(|((of, known), (at, keys))| {
                of == at
                    && (keys.types.iter()).all(|(key, types)| {
                        (known.types.get(key)).is_none_or(|known| known == types)
                    })
            })
    }

    /// [`Self::left_out`], or `None` where the whole case is to be read.
    fn unread(&self, program: &Program) -> Option<HashSet<OwnerId>> {
        if !self.without_errors {
            return None;
        }
        let Restored { owners, changed } = self.restored(program)?;
        let names = Names::of(program);
        // What reads a changed thing is changed by it, at any depth: a call
        // is judged by its callee's signature, requirements and constants.
        let affected = reach(changed, &names.readers());
        if changes_core(program, &affected) {
            return None;
        }
        let met = reach(owners.iter().chain(&affected).copied(), &names.reads);
        if meets_dispatch(program, &met) {
            return None;
        }

        let mut unread = may_stay_unread(program);
        let others = names
            .reads
            .iter()
            .filter(|(owner, _)| !unread.contains(owner));
        // A signature, a default and an `expect` line are read all the same.
        let headers = (names.outside_bodies.iter()).filter(|(owner, _)| unread.contains(owner));
        let read: HashSet<OwnerId> = (others.chain(headers))
            .flat_map(|(_, named)| named)
            .copied()
            .collect();
        let reached = reach(read.into_iter().chain(met), &names.reads);
        unread.retain(|owner| !reached.contains(owner));
        Some(unread)
    }

    /// What the case puts back, and what that changes for the rest. `None`
    /// for an item whose effect is not in names and candidates alone.
    fn restored(&self, program: &Program) -> Option<Restored> {
        let mut restored = Restored {
            owners: HashSet::new(),
            changed: HashSet::new(),
        };
        for index in 0..program.modules.len() {
            self.restored_in(program, index, &mut restored)?;
        }
        // A name of another module is bound to the item by an import.
        for (reader, binding) in bindings(program) {
            if !restored.owners.contains(&reader)
                && declared(program, binding).any(|owner| restored.owners.contains(&owner))
            {
                restored.changed.insert(reader);
            }
        }
        Some(restored)
    }

    /// Adds what the case puts back in the module at `index` to `restored`.
    fn restored_in(&self, program: &Program, index: usize, restored: &mut Restored) -> Option<()> {
        let module = &program.modules[index];
        let is_new = |owner: OwnerId| !self.owners.contains(&written_at(program, owner));
        let mut new: HashSet<OwnerId> = owners(module).filter(|&owner| is_new(owner)).collect();
        // TST-1: a test's own declarations come with it.
        for declaration in &module.declarations {
            if let Some(test) = declaration.test_owner
                && new.contains(&module.tests[test].owner)
            {
                new.extend(declaration.owner);
            }
        }
        // UNIT-14: another application is another view of the whole program.
        let new_file = module
            .files
            .iter()
            .any(|file| !self.files.contains(&file.file));
        if module.application && new_file {
            return None;
        }
        // UNIT-14, RUN-1: the run statement an application has is its first.
        if module
            .run
            .as_ref()
            .is_some_and(|run| new.contains(&run.owner))
        {
            return None;
        }
        // ERR-16: of two blocks the first one is the module's.
        let blocks = &module.error_blocks;
        if blocks.len() > 1 && blocks.iter().any(|(_, owner)| new.contains(owner)) {
            return None;
        }

        let imports = || module.files.iter().flat_map(|file| &file.imports);
        let (kept_imports, new_imports): (Vec<_>, Vec<_>) =
            imports().partition(|import| self.imports.contains(&import.at));
        // GEN-39d.1: a surviving test of this module, or of one that imports
        // it, now covers the structs of all the modules the import leads to.
        if !new_imports.is_empty() && has_dispatch(program) {
            return None;
        }
        let mut names: HashSet<&str> = new_imports
            .iter()
            .map(|import| import.name.as_str())
            .collect();
        // UNIT-11: every module reads core without naming it.
        if Some(index) == program.core() && !(new.is_empty() && names.is_empty()) {
            return None;
        }
        for (position, declaration) in module.declarations.iter().enumerate() {
            if !declaration.owner.is_some_and(|owner| new.contains(&owner)) {
                continue;
            }
            match declaration.test_owner {
                // TST-1: the name is the test's own, and the test is new.
                Some(test) if new.contains(&module.tests[test].owner) => {}
                Some(_) => return None,
                None => {
                    names.insert(&declaration.name);
                }
            }
            restored
                .changed
                .extend(changed_by(program, (index, position), declaration)?);
        }

        // UNIT-2, UNIT-12: a name that the surviving source binds or reads in
        // this module may be the item's now. A candidate names its operator
        // where no name use is recorded (GEN-4).
        let names_operator = module.declarations.iter().any(|declaration| {
            declaration.kind.candidate().is_some()
                && declaration.owner.is_some_and(|owner| !new.contains(&owner))
                && names.contains(declaration.name.as_str())
        });
        let imported = kept_imports
            .iter()
            .any(|import| names.contains(import.name.as_str()));
        let unbound = (module.prelude_names.iter()).any(|name| names.contains(name.name.as_str()));
        if names_operator || imported || unbound {
            return None;
        }
        let readers = module
            .resolved_names()
            .filter(|(owner, _, used)| !new.contains(owner) && names.contains(used.name.as_str()));
        restored.changed.extend(readers.map(|(owner, _, _)| owner));
        restored.owners.extend(new);
        Some(())
    }
}

/// What the tests of a program's modules reach by name (UNIT-10). An
/// application's declarations are private to it (UNIT-14), so none is here.
///
/// An [`OwnerId`] means the same in each program made from one body store.
pub(crate) struct ModuleTests {
    /// The tests, and what is declared for testing alone (TST-1).
    tests: HashSet<OwnerId>,
    /// Those, and all that they may reach by name or by a symbol. What they
    /// do evaluate, [`Needed`] says of the typed program.
    pub(crate) reached: HashSet<OwnerId>,
    /// The owners that name each owner.
    readers: HashMap<OwnerId, Vec<OwnerId>>,
    /// Where each owner of the modules is written.
    places: Vec<(OwnerId, Location)>,
}

impl ModuleTests {
    /// `None` for a program without an application, or whose modules have no
    /// test.
    pub(crate) fn of(program: &Program) -> Option<Self> {
        if !program.modules.iter().any(|module| module.application) {
            return None;
        }
        let core = program.core();
        let modules = || {
            (program.modules.iter().enumerate())
                .filter(move |&(index, module)| !module.application && Some(index) != core)
                .map(|(_, module)| module)
        };
        let tests: HashSet<OwnerId> = modules()
            .flat_map(|module| {
                let helpers = (module.declarations.iter())
                    .filter(|declaration| declaration.test_only)
                    .filter_map(|declaration| declaration.owner);
                module.tests.iter().map(|test| test.owner).chain(helpers)
            })
            .collect();
        if tests.is_empty() {
            return None;
        }
        // GEN-5, OPS-2: a symbol selects a candidate of core's operator
        // without naming it.
        let by_symbol = modules()
            .flat_map(|module| &module.declarations)
            .filter(|declaration| {
                matches!(declaration.kind.candidate(), Some((_, Some(operator)))
                    if Some(operator.module) == core)
            })
            .filter_map(|declaration| declaration.owner);
        let mut names = Names::of(program);
        let mut readers = names.readers();
        // GEN-4: an operator is there without a candidate, and no candidate
        // without its operator.
        for declaration in modules().flat_map(|module| &module.declarations) {
            if let Some((_, Some(operator))) = declaration.kind.candidate()
                && let Some(candidate) = declaration.owner
                && let Some(operator) =
                    program.modules[operator.module].declarations[operator.declaration].owner
            {
                if let Some(readers) = readers.get_mut(&candidate) {
                    readers.retain(|&reader| reader != operator);
                }
                readers.entry(operator).or_default().push(candidate);
            }
        }
        let private: HashSet<OwnerId> = (program.modules.iter())
            .filter(|module| module.application)
            .flat_map(owners)
            .collect();
        for named in names.reads.values_mut() {
            named.retain(|owner| !private.contains(owner));
        }
        Some(Self {
            reached: reach(tests.iter().copied().chain(by_symbol), &names.reads),
            readers,
            places: modules()
                .flat_map(owners)
                .map(|owner| (owner, written_at(program, owner)))
                .collect(),
            tests,
        })
    }

    /// The tests, and what is declared for testing alone.
    pub(crate) fn owners(&self) -> impl Iterator<Item = OwnerId> + '_ {
        self.tests.iter().copied()
    }

    /// Whether `at` is in a test, or in what is declared for testing alone.
    pub(crate) fn are_at(&self, at: Location) -> bool {
        self.around(at).any(|owner| self.tests.contains(&owner))
    }

    /// The declarations that `report` is in, where the tests need none of
    /// them, and what names those. Empty for a report in one they need.
    pub(crate) fn unneeded(&self, report: &Diagnostic, needed: &Needed) -> HashSet<OwnerId> {
        let needs = |owner: &OwnerId| self.tests.contains(owner) || needed.has(*owner);
        let around: Vec<_> = self.around(report.primary).collect();
        if around.iter().any(needs) {
            return HashSet::new();
        }
        let mut found = reach(around, &self.readers);
        found.retain(|owner| !needs(owner));
        found
    }

    /// Whether `report` is in something that the tests evaluate. A declaration
    /// they need can have a value that they do not.
    pub(crate) fn holds(&self, report: &Diagnostic, needed: &Needed) -> bool {
        !needed.in_unread_value(report.primary)
            && (self.around(report.primary))
                .any(|owner| self.tests.contains(&owner) || needed.has(owner))
    }

    /// Whether `report` is in a file of the modules and in nothing declared.
    pub(crate) fn in_no_declaration(&self, report: &Diagnostic) -> bool {
        self.around(report.primary).next().is_none()
    }

    /// The owners that `at` is written in.
    fn around(&self, at: Location) -> impl Iterator<Item = OwnerId> + '_ {
        (self.places.iter())
            .filter(move |(_, place)| {
                place.file == at.file
                    && place.span.start <= at.span.start
                    && at.span.end <= place.span.end
            })
            .map(|&(owner, _)| owner)
    }
}

/// What a case puts back.
struct Restored {
    /// The owners it puts back: the item, what is written in it, and the
    /// documentation examples that come with it (SDOC-9).
    owners: HashSet<OwnerId>,
    /// Surviving owners for which a name or an operator is not what it was.
    changed: HashSet<OwnerId>,
}

/// The operator for which the restored `declaration` is a new candidate.
/// `None` where what it changes cannot be told by names.
fn changed_by(
    program: &Program,
    (module, position): (usize, usize),
    declaration: &Declaration,
) -> Option<Option<OwnerId>> {
    match declaration.kind {
        DeclarationKind::Function(_)
        | DeclarationKind::NativeFunction(_)
        | DeclarationKind::Operator
        | DeclarationKind::Enum
        | DeclarationKind::NativeType
        | DeclarationKind::Constant => Some(None),
        // TYPE-6: a value of a parent can hold one.
        DeclarationKind::Struct => match program.modules[module].details.get(position) {
            Some(Detail::Struct(read)) if read.parents.is_empty() => Some(None),
            _ => None,
        },
        // GEN-5, TST-1: a test's candidate is seen by the module's other
        // tests too. One of core's operators can be selected by a symbol, and
        // one of a dispatch or a mesh covers it for the whole program.
        DeclarationKind::Implementation(_, Some(operator))
        | DeclarationKind::NativeCandidate(_, Some(operator)) => {
            let public = &program.modules[operator.module].declarations[operator.declaration];
            let by_name =
                Some(operator.module) != program.core() && !public.kind.chooses_per_program();
            (by_name && public.owner.is_some()).then_some(public.owner)
        }
        _ => None,
    }
}

/// The functions and tests whose bodies nothing reads but by name. Core is
/// read whole: the compiler itself selects some of its functions.
fn may_stay_unread(program: &Program) -> HashSet<OwnerId> {
    let core = program.core();
    let mut found = HashSet::new();
    for (index, module) in program.modules.iter().enumerate() {
        found.extend(module.tests.iter().map(|test| test.owner));
        if Some(index) != core {
            let functions = (module.declarations.iter())
                .filter(|declaration| matches!(declaration.kind, DeclarationKind::Function(_)));
            found.extend(functions.filter_map(|declaration| declaration.owner));
        }
    }
    found
}

/// What the owners of a program name, outside core.
struct Names {
    /// The declarations each owner names, and the candidates of each operator.
    reads: HashMap<OwnerId, Vec<OwnerId>>,
    /// Of those of `reads`, the ones an owner names outside its body.
    outside_bodies: HashMap<OwnerId, Vec<OwnerId>>,
}

impl Names {
    fn of(program: &Program) -> Self {
        let mut names = Self {
            reads: HashMap::new(),
            outside_bodies: HashMap::new(),
        };
        let core = program.core();
        for (index, module) in program.modules.iter().enumerate() {
            if Some(index) == core {
                continue;
            }
            for (owner, term, used) in module.resolved_names() {
                let parents = &program.body_tree.owner(owner).parents;
                let in_body = term.is_some_and(|term| parents.root(term) == Some(Slot::Body));
                for named in declared(program, &used.binding) {
                    names.reads.entry(owner).or_default().push(named);
                    if !in_body {
                        names.outside_bodies.entry(owner).or_default().push(named);
                    }
                }
            }
            for declaration in &module.declarations {
                if let Some((_, Some(operator))) = declaration.kind.candidate()
                    && let Some(candidate) = declaration.owner
                    && let Some(operator) =
                        program.modules[operator.module].declarations[operator.declaration].owner
                {
                    names.reads.entry(operator).or_default().push(candidate);
                }
            }
        }
        names
    }

    /// The owners that name each owner.
    fn readers(&self) -> HashMap<OwnerId, Vec<OwnerId>> {
        let mut readers = HashMap::<_, Vec<_>>::new();
        for (&reader, named) in &self.reads {
            for &named in named {
                readers.entry(named).or_default().push(reader);
            }
        }
        readers
    }
}

/// Whether `affected` holds a candidate of an operator of core, which any
/// body can select by a symbol (GEN-5, OPS-2).
fn changes_core(program: &Program, affected: &HashSet<OwnerId>) -> bool {
    let core = program.core();
    let mut declarations = program.modules.iter().flat_map(|unit| &unit.declarations);
    declarations.any(|declaration| {
        matches!(declaration.kind.candidate(), Some((_, Some(operator)))
            if Some(operator.module) == core)
            && declaration
                .owner
                .is_some_and(|owner| affected.contains(&owner))
    })
}

/// Whether the program has a dispatch or a mesh (GEN-39, GEN-40).
fn has_dispatch(program: &Program) -> bool {
    let mut declarations = program.modules.iter().flat_map(|unit| &unit.declarations);
    declarations.any(|declaration| declaration.kind.chooses_per_program())
}

/// GEN-39d, GEN-40: whether `met`, what the item reaches, has a dispatch
/// or a mesh, or a struct that one can be asked for. Each is covered for
/// every struct that any body of the program writes.
fn meets_dispatch(program: &Program, met: &HashSet<OwnerId>) -> bool {
    if !has_dispatch(program) {
        return false;
    }
    program.modules.iter().any(|module| {
        (module.declarations.iter().enumerate()).any(|(position, declaration)| {
            let Some(owner) = declaration.owner.filter(|owner| met.contains(owner)) else {
                return false;
            };
            let parent = program.body_tree.owner(owner).declaration.abstract_struct;
            let child = matches!(module.details.get(position),
                Some(Detail::Struct(read)) if !read.parents.is_empty());
            declaration.kind.chooses_per_program() || parent || child
        })
    })
}

/// Every owner that is `from` or is reached from it over `edges`.
fn reach(
    from: impl IntoIterator<Item = OwnerId>,
    edges: &HashMap<OwnerId, Vec<OwnerId>>,
) -> HashSet<OwnerId> {
    let mut reached = HashSet::new();
    let mut pending: Vec<OwnerId> = from.into_iter().collect();
    while let Some(owner) = pending.pop() {
        if reached.insert(owner) {
            pending.extend(edges.get(&owner).into_iter().flatten());
        }
    }
    reached
}

/// Every name that is bound in the program, with the owner that reads it.
fn bindings(program: &Program) -> impl Iterator<Item = (OwnerId, &Binding)> {
    let modules = program.modules.iter();
    modules
        .flat_map(|module| (module.resolved_names()).map(|(owner, _, used)| (owner, &used.binding)))
}

/// The owners of the declarations that `binding` names: none for a local.
fn declared<'a>(program: &'a Program, binding: &'a Binding) -> impl Iterator<Item = OwnerId> + 'a {
    let (module, declarations) = match binding {
        Binding::Declarations {
            module,
            declarations,
        } => (*module, declarations.as_slice()),
        Binding::Local { .. } => (0, &[][..]),
    };
    (declarations.iter())
        .filter_map(move |&position| program.modules[module].declarations[position].owner)
}

/// The owners of what `module` declares and states.
fn owners(module: &Module) -> impl Iterator<Item = OwnerId> + '_ {
    let listed = |list: &'_ [(usize, OwnerId)]| -> Vec<OwnerId> {
        list.iter().map(|&(_, owner)| owner).collect()
    };
    (module.declarations.iter())
        .filter_map(|declaration| declaration.owner)
        .chain(module.tests.iter().map(|test| test.owner))
        .chain(listed(&module.instantiations))
        .chain(listed(&module.error_blocks))
        .chain(module.store.iter().map(|statement| statement.owner))
        .chain(module.binds.iter().map(|bind| bind.owner))
        .chain(module.run.iter().map(|run| run.owner))
}

/// Where `owner` is written.
fn written_at(program: &Program, owner: OwnerId) -> Location {
    let store = &program.body_tree;
    let body = store.owner(owner);
    Location::new(store.files[body.key.file as usize].file, body.span())
}

#[cfg(test)]
mod tests {
    use hgl_diagnostics::{Diagnostic, Diagnostics, Location, Severity};
    use hgl_driver::source::{CoreBase, ProgramSources, parse_sources_with_core};

    use crate::values::BODY_READS;

    const ITEMS: &str = "module items\n\
        export const fn used() -> i64 => 1\n\
        const fn unused() -> i64 => used()\n\
        const fn bad() -> i64 => used() == 1\n\
        test kept { assert unused() == 1 }\n";

    /// What is reported of `files`, whose first has the item `bad`.
    struct Reported {
        /// Of the surviving source, with `bad` left out.
        surviving: Diagnostics,
        /// Of `bad`'s case, by `RejectionChecks::check`.
        whole: Diagnostics,
        /// Of the same case, by `RejectionChecks::check_errors`.
        errors: Diagnostics,
        /// The bodies that the last of these checks read, in order.
        read: Vec<String>,
    }

    /// Analyses `files` without the item `bad`, and then its case both ways.
    fn check_bad(files: Vec<(String, Vec<u8>)>) -> Reported {
        let inputs = ProgramSources {
            files,
            trees: Default::default(),
        };
        let parsed =
            parse_sources_with_core(&inputs, Default::default(), None, false, CoreBase::shared);
        let mut files = parsed.unwrap().files;
        let built = crate::body::build(&files[..1]);
        let bad = (built.owners.iter())
            .find(|owner| {
                (owner.declaration.name.as_ref()).is_some_and(|name| &*name.text == "bad")
            })
            .expect("the item");
        let owner = Location::new(files[0].file, bad.span());
        files[0].omit.push(owner.span);

        let mut surviving = Diagnostics::new();
        let kept = crate::Kept::new();
        let (_, checks) = crate::analyse_for_rejections(&files, &kept, &mut surviving);
        let mut whole = Diagnostics::new();
        checks.check(owner, &mut whole);
        BODY_READS.take();
        let mut errors = Diagnostics::new();
        checks.check_errors(owner, &mut errors);
        Reported {
            surviving,
            whole,
            errors,
            read: BODY_READS.take(),
        }
    }

    /// The user's bodies that the check of `bad`'s case reads, in order, with
    /// `others` modules beside its own, and the errors of both checks.
    fn bodies_read(others: usize) -> Vec<String> {
        let mut files = vec![("items.hgl".to_string(), ITEMS.as_bytes().to_vec())];
        files.extend((0..others).map(|index| {
            let text = format!(
                "module other{index}\n\
                 use items::{{used}}\n\
                 const fn twice() -> i64 => used() + used()\n\
                 fn live(x: i64) -> i64 => x + twice()\n\
                 test kept {{ assert twice() == 2 }}\n"
            );
            (format!("other{index}.hgl"), text.into_bytes())
        }));
        let Reported {
            surviving,
            whole,
            errors: found,
            read,
        } = check_bad(files);
        assert!(!surviving.has_errors(), "{surviving:?}");

        let errors = |reported: &Diagnostics| -> Vec<Diagnostic> {
            let all = reported.as_slice().iter();
            all.filter(|report| report.severity == Severity::Error)
                .cloned()
                .collect()
        };
        assert_eq!(errors(&found), errors(&whole));
        assert_eq!(errors(&found).len(), 1, "{found:?}");
        read.into_iter()
            .filter(|body| !body.starts_with("core::"))
            .collect()
    }

    /// TST-13: a case reads the bodies of its item and of what the item
    /// names, however many others the program has.
    #[test]
    fn a_case_reads_the_bodies_its_item_reaches() {
        for others in [0, 3] {
            assert_eq!(bodies_read(others), ["items::used", "items::bad"]);
        }
    }

    /// TST-13, CTRL-6: a case is judged by its errors, so its check does not
    /// build the warnings of each `return` before a label again.
    #[test]
    fn a_case_builds_no_warning_of_a_return() {
        let text = "module items\n\
            const fn named(x: i64) -> i64 {\n    \
            switch x { case 1: return x default: return 0 }\n}\n\
            const fn bad() -> i64 => named(1) == 1\n";
        let reported = check_bad(vec![("items.hgl".into(), text.into())]);
        let count = |reported: &Diagnostics| {
            let all = reported.as_slice().iter();
            all.filter(|report| report.code.as_str() == crate::codes::SWITCH_RETURN_VALUE)
                .count()
        };
        assert_eq!(count(&reported.surviving), 1);
        assert_eq!(count(&reported.whole), 1);
        let found = &reported.errors;
        assert!(found.has_errors());
        assert_eq!(count(found), 0, "{found:?}");
    }
}
