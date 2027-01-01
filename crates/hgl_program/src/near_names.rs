//! The name that was probably meant, for each report of an unknown one.
//!
//! A pass that meets an unknown name says in its report what could stand
//! there ([`Diagnostic::seeking`]). That is all it does: many a report is made
//! in a reading that is taken back, and a program without an unknown name
//! must pay nothing. [`suggest`] runs once the reports are final. It gathers
//! the candidates, asks [`nearest`] for the one meant, and adds a note.
//!
//! [`Diagnostic::seeking`]: hgl_diagnostics::Diagnostic::seeking

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use hgl_diagnostics::nearest::{Allowance, nearest};
use hgl_diagnostics::{Among, Diagnostics, Location};

use crate::body::BodyStore;
use crate::types::{Detail, Type};
use crate::{Program, resolve};

/// Adds to each report of an unknown name the note that says which one was
/// probably meant, where one is near. `store` is what the names of `program`
/// were resolved in ([`resolve::resolve`]).
///
/// All the searches share one [`Allowance`], so their cost has a bound that
/// does not depend on the program.
pub fn suggest(program: &Program, store: &BodyStore, diagnostics: &mut Diagnostics) {
    let allowance = Allowance::default();
    let in_scope: HashSet<Location> = diagnostics
        .as_slice()
        .iter()
        .filter(|report| {
            report
                .sought()
                .is_some_and(|sought| sought.among == Among::Scope)
        })
        .map(|report| report.primary)
        .collect();
    let found = if in_scope.is_empty() {
        HashMap::new()
    } else {
        resolve::near_in_scope(program, store, &in_scope, &allowance)
    };
    diagnostics.settle_suggestions(|at, sought| {
        if sought.among == Among::Scope {
            return found.get(&at).cloned();
        }
        if allowance.spent() {
            return None;
        }
        let name = &*sought.name;
        match &sought.among {
            Among::Scope => None,
            Among::Modules => module(program, at, name, &allowance),
            &Among::Exports(target) => exported(program, target, name, &allowance, |_| true),
            &Among::Members(module, declaration) => {
                member(program, (module, declaration), name, &allowance)
            }
            Among::Names { of, noun, names } => {
                nearest(name, names.iter().map(String::as_str), &allowance, |_| true)
                    .map(|near| format!("{of} has {noun} `{near}`"))
            }
        }
    });
}

/// What to look among for a name that `of` has none of: `names`, each
/// `noun`, `a parameter`.
pub fn among_names<S: Into<String>>(
    of: impl Into<String>,
    noun: &'static str,
    names: impl IntoIterator<Item = S>,
) -> Among {
    let names: Vec<String> = names.into_iter().map(Into::into).collect();
    Among::Names {
        of: of.into(),
        noun,
        names: Arc::from(names),
    }
}

/// What to look among for a member that a value of `ty` has not: the members
/// of the struct, the enum or the native type it is, null or not, whole or
/// not. `None` for any other type.
pub fn among_members(ty: &Type) -> Option<Among> {
    match ty {
        Type::Named {
            module,
            declaration,
            ..
        } => Some(Among::Members(*module, *declaration)),
        Type::Nullable(inner) | Type::Atomic(inner) => among_members(inner),
        _ => None,
    }
}

/// UNIT-2, UNIT-14: the near one of the modules that the file of `at` can
/// name in a `use`: no application, and not its own.
fn module(program: &Program, at: Location, name: &str, allowance: &Allowance) -> Option<String> {
    let modules = program.modules.iter().filter(|module| {
        !module.application && !module.files.iter().any(|file| file.file == at.file)
    });
    nearest(
        name,
        modules.map(|module| module.path.as_str()),
        allowance,
        |_| true,
    )
    .map(|near| format!("a source file declares module `{near}`"))
}

/// UNIT-2, UNIT-3: the near one of the names that module `target` exports, of
/// a declaration that `takes` takes.
pub(crate) fn exported(
    program: &Program,
    target: usize,
    name: &str,
    allowance: &Allowance,
    takes: impl Fn(&crate::Declaration) -> bool,
) -> Option<String> {
    let module = &program.modules[target];
    nearest(
        name,
        module.scope.keys().map(String::as_str),
        allowance,
        |near| {
            module
                .lookup(near)
                .any(|declared| declared.is_public() && takes(declared))
        },
    )
    .map(|near| format!("module `{}` declares `{near}`", module.path))
}

/// The near one of the members of a declaration, those of a struct's parents
/// included (TYPE-5, TYPE-7, NATIVE-6).
fn member(
    program: &Program,
    (module, declaration): (usize, usize),
    name: &str,
    allowance: &Allowance,
) -> Option<String> {
    let module = &program.modules[module];
    let (noun, names): (&str, Vec<&str>) = match module.details.get(declaration)? {
        Detail::Struct(read) => (
            "a field",
            read.members.iter().map(|m| m.name.as_str()).collect(),
        ),
        Detail::Enum(read) => (
            "a member",
            read.members.iter().map(|m| m.name.as_str()).collect(),
        ),
        Detail::Native(native) => (
            "a property",
            native.properties.iter().map(|p| p.name.as_str()).collect(),
        ),
        _ => return None,
    };
    let of = &module.declarations[declaration].name;
    nearest(name, names, allowance, |_| true).map(|near| format!("`{of}` has {noun} `{near}`"))
}
