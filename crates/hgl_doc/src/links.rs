//! Finds declarations named by code spans in their source file (SDOC-8).
//! The analysed module and test declarations provide the bindings. An
//! unresolved span stays code and produces no diagnostic.

use hgl_analyser::{Declaration, Detail, ImportKind, Module, ModuleFile, Program};
use hgl_diagnostics::Location;

use crate::LinkContext;

type Binding<'a> = (&'a Module, Vec<&'a Declaration>);

/// Returns the locations named by a documentation span, including both
/// functions when the name resolves to an FN-4 pair (SDOC-8).
pub(crate) fn resolve(
    program: &Program,
    context: LinkContext<'_>,
    name: &str,
) -> Option<Vec<Location>> {
    lookup_site(program, context, name, Site::Comment)
}

/// Where a name is written, which decides what of its own declaration can
/// hide an outer name (UNIT-10).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Site {
    /// The documentation comment: a parameter hides a name and an alias.
    Comment,
    /// A `requires` or `expect` of the signature, whose names can be
    /// parameters (FN-20), or a default. A default that names a parameter
    /// rejects (UNIT-7), except where a predicate reads the declared law of a
    /// function parameter (GEN-18).
    Clause,
    /// The rest of the signature, its types among it. Only a generic
    /// parameter is in scope there.
    Header,
}

/// SDOC-4: the analyser already classified the name in its written scope.
pub(crate) fn signature(
    program: &Program,
    context: LinkContext<'_>,
    name: &str,
    site: Site,
) -> Option<Location> {
    crate::probe::resolved();
    let targets = lookup_site(program, context, name, site)?;
    let [target] = targets.as_slice() else {
        return None;
    };
    Some(*target)
}

fn lookup_site(
    program: &Program,
    context: LinkContext<'_>,
    name: &str,
    site: Site,
) -> Option<Vec<Location>> {
    let module = program
        .modules
        .iter()
        .find(|module| module.path == context.module)?;
    let origin = module
        .files
        .iter()
        .position(|file| file.file == context.at.file)?;
    let file = &module.files[origin];

    let enclosing = module
        .declarations
        .iter()
        .enumerate()
        .find(|(_, declaration)| {
            declaration.file == origin
                && declaration.span().start <= context.at.span.start
                && context.at.span.end <= declaration.span().end
        });
    let head = name.split(['.', ':']).next()?;
    // UNIT-10: a formal can hide an alias in the comment, but the
    // signature's types see the enclosing scope and the generic parameters.
    if (site == Site::Comment || !name.contains("::"))
        && enclosing
            .and_then(|(index, _)| module.details.get(index))
            .is_some_and(|detail| hides(detail, head, site))
    {
        return None;
    }
    if let Some((alias, subject)) = name.split_once("::") {
        let import = file
            .imports
            .iter()
            .find(|import| import.kind == ImportKind::Alias && import.name == alias)?;
        let imported = &program.modules[import.module?];
        return subject_locations(subject, |head| Some((imported, public(imported, head))));
    }

    // SDOC-8, TST-1: the test header and declarations within it see
    // that test's own bindings. An unnamed context has no test owner.
    let test_owner = enclosing
        .and_then(|(_, declaration)| declaration.test_owner)
        .or_else(|| module.tests.iter().position(|test| test.at == context.at));
    let in_test =
        test_owner.is_some() || enclosing.is_some_and(|(_, declaration)| declaration.test_only);
    if let Some(locations) = subject_locations(name, |name| {
        lookup(program, module, file, name, test_owner, in_test)
    }) {
        return Some(locations);
    }

    // SDOC-8 also accepts spelling a module path directly with dots.
    // Try the longest visible module path before looking up its subject.
    for (dot, _) in name.rmatch_indices('.') {
        let prefix = &name[..dot];
        let Some(target) = program
            .modules
            .iter()
            .position(|module| module.path == prefix)
        else {
            continue;
        };
        let target_module = &program.modules[target];
        let same = target_module.path == module.path;
        if same
            || Some(target) == program.core()
            || file
                .imports
                .iter()
                .any(|import| import.module == Some(target))
        {
            let subject = &name[dot + 1..];
            // SDOC-8: a pair supplies both targets. Try a shorter
            // path only when this prefix has no matching subject.
            if let Some(locations) = subject_locations(subject, |name| {
                if same {
                    Some((module, local(module, name, in_test)))
                } else {
                    Some((target_module, public(target_module, name)))
                }
            }) {
                return Some(locations);
            }
        }
    }
    None
}

/// Whether a parameter in scope at `site` has this name (UNIT-10).
fn hides(detail: &Detail, name: &str, site: Site) -> bool {
    match detail {
        Detail::Callable(signature) => {
            site != Site::Header
                && signature
                    .parameters
                    .iter()
                    .any(|parameter| parameter.name == name)
                || signature
                    .generics
                    .iter()
                    .any(|generic| generic.name == name)
        }
        Detail::Struct(shape) => shape.generics.iter().any(|generic| generic.name == name),
        _ => false,
    }
}

fn lookup<'a>(
    program: &'a Program,
    module: &'a Module,
    file: &ModuleFile,
    name: &str,
    test_owner: Option<usize>,
    in_test: bool,
) -> Option<Binding<'a>> {
    if let Some(import) = file.imports.iter().find(|import| import.name == name) {
        if import.kind != ImportKind::Selective {
            return None;
        }
        let target = &program.modules[import.module?];
        return Some((target, public(target, name)));
    }
    if let Some(owner) = test_owner {
        let mut declarations = module.lookup_in_test(owner, name).peekable();
        if declarations.peek().is_some() {
            return Some((module, declarations.collect()));
        }
    }
    if module.lookup(name).next().is_some() {
        return Some((module, local(module, name, in_test)));
    }
    let core = &program.modules[program.core()?];
    Some((core, public(core, name)))
}

fn local<'a>(module: &'a Module, name: &str, in_test: bool) -> Vec<&'a Declaration> {
    module
        .lookup(name)
        .filter(|declaration| in_test || !declaration.test_only)
        .collect()
}

fn public<'a>(module: &'a Module, name: &str) -> Vec<&'a Declaration> {
    module
        .lookup(name)
        .filter(|declaration| declaration.is_public())
        .collect()
}

fn subject_locations<'a>(
    subject: &str,
    find: impl FnOnce(&str) -> Option<Binding<'a>>,
) -> Option<Vec<Location>> {
    let (head, member) = subject
        .split_once('.')
        .map_or((subject, None), |(head, member)| (head, Some(member)));
    let (module, declarations) = find(head)?;
    let Some(member) = member else {
        if declarations.is_empty() {
            return None;
        }
        return Some(
            declarations
                .iter()
                .map(|declaration| declaration.at)
                .collect(),
        );
    };
    // Member lookup needs a single owner. Both functions of a pair
    // are destinations only when the span names the functions themselves.
    let [declaration] = declarations.as_slice() else {
        return None;
    };
    let index = module
        .declarations
        .iter()
        .position(|item| std::ptr::eq(item, *declaration))?;
    let location = match module.details.get(index)? {
        Detail::Struct(shape) => shape
            .members
            .iter()
            .find(|candidate| candidate.name == member)
            .map(|candidate| candidate.at),
        Detail::Enum(shape) => shape
            .members
            .iter()
            .find(|candidate| candidate.name == member)
            .map(|candidate| candidate.at),
        Detail::Native(shape) => shape
            .properties
            .iter()
            .find(|candidate| candidate.name == member)
            .map(|candidate| candidate.at),
        _ => None,
    }?;
    Some(vec![location])
}
