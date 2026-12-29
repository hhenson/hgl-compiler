//! Finds declarations named by code spans in their source file (SDOC-8).
//! The analysed module and test declarations provide the bindings. An
//! unresolved span stays code and produces no diagnostic.

use hgl_analyser::{Declaration, Detail, ImportKind, Module, ModuleFile, Program};
use hgl_diagnostics::Location;

use crate::LinkContext;

/// SDOC-8: a comment sees the declaration's parameters.
pub(crate) fn resolve(program: &Program, context: LinkContext<'_>, name: &str) -> Option<Location> {
    lookup_site(program, context, name, true)
}

/// SDOC-4: the analyser already classified the name in its written scope.
pub(crate) fn signature(
    program: &Program,
    context: LinkContext<'_>,
    name: &str,
) -> Option<Location> {
    crate::probe::resolved();
    lookup_site(program, context, name, false)
}

fn lookup_site(
    program: &Program,
    context: LinkContext<'_>,
    name: &str,
    comment: bool,
) -> Option<Location> {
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
    // signature's types see the enclosing scope. Keep generic and
    // parameter shadowing for unqualified names.
    if (comment || !name.contains("::"))
        && enclosing
            .and_then(|(index, _)| module.details.get(index))
            .is_some_and(|detail| parameter_name(detail, head))
    {
        return None;
    }
    if let Some((alias, subject)) = name.split_once("::") {
        let import = file
            .imports
            .iter()
            .find(|import| import.kind == ImportKind::Alias && import.name == alias)?;
        let imported = &program.modules[import.module?];
        let (head, member) = subject_parts(subject);
        return location(imported, public(imported, head)?, member);
    }

    // SDOC-8, TST-1: the test header and declarations within it see
    // that test's own bindings. An unnamed context has no test owner.
    let test_owner = enclosing
        .and_then(|(_, declaration)| declaration.test_owner)
        .or_else(|| module.tests.iter().position(|test| test.at == context.at));
    let in_test =
        test_owner.is_some() || enclosing.is_some_and(|(_, declaration)| declaration.test_only);
    let (head, member) = subject_parts(name);
    if let Some((owner, declaration)) = lookup(program, module, file, head, test_owner, in_test)
        && let Some(location) = location(owner, declaration, member)
    {
        return Some(location);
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
        let visible = same
            || Some(target) == program.core()
            || file
                .imports
                .iter()
                .any(|import| import.module == Some(target));
        if !visible {
            continue;
        }
        let (head, member) = subject_parts(&name[dot + 1..]);
        let mut declarations = target_module
            .lookup(head)
            .filter(|item| {
                if same {
                    in_test || !item.test_only
                } else {
                    item.is_public()
                }
            })
            .peekable();
        if declarations.peek().is_none() {
            continue;
        }
        // SDOC-8, FN-4: a pair occupies this name. Do not fall through
        // to an unrelated member while dual links are pending (#2373).
        let declaration = unique(declarations)?;
        if let Some(location) = location(target_module, declaration, member) {
            return Some(location);
        }
    }
    None
}

fn parameter_name(detail: &Detail, name: &str) -> bool {
    match detail {
        Detail::Callable(signature) => {
            signature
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
) -> Option<(&'a Module, &'a Declaration)> {
    if let Some(import) = file.imports.iter().find(|import| import.name == name) {
        if import.kind != ImportKind::Selective {
            return None;
        }
        let target = &program.modules[import.module?];
        return public(target, name).map(|item| (target, item));
    }
    if let Some(owner) = test_owner {
        let mut declarations = module.lookup_in_test(owner, name).peekable();
        if declarations.peek().is_some() {
            return unique(declarations).map(|item| (module, item));
        }
    }
    if module.lookup(name).next().is_some() {
        return local(module, name, in_test).map(|item| (module, item));
    }
    let core = &program.modules[program.core()?];
    public(core, name).map(|item| (core, item))
}

fn local<'a>(module: &'a Module, name: &str, in_test: bool) -> Option<&'a Declaration> {
    unique(
        module
            .lookup(name)
            .filter(|declaration| in_test || !declaration.test_only),
    )
}

fn public<'a>(module: &'a Module, name: &str) -> Option<&'a Declaration> {
    unique(
        module
            .lookup(name)
            .filter(|declaration| declaration.is_public()),
    )
}

fn unique<'a>(mut declarations: impl Iterator<Item = &'a Declaration>) -> Option<&'a Declaration> {
    let declaration = declarations.next()?;
    // An unqualified code span gives no call form to choose between
    // the declarations of an FN-4 pair.
    declarations.next().is_none().then_some(declaration)
}

fn subject_parts(subject: &str) -> (&str, Option<&str>) {
    subject
        .split_once('.')
        .map_or((subject, None), |(head, member)| (head, Some(member)))
}

fn location(module: &Module, declaration: &Declaration, member: Option<&str>) -> Option<Location> {
    let Some(member) = member else {
        return Some(declaration.at);
    };
    let index = module
        .declarations
        .iter()
        .position(|item| std::ptr::eq(item, declaration))?;
    match module.details.get(index)? {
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
    }
}
