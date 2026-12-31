//! The checks a project can switch on with `--deny NAME`.
//!
//! ```text
//! analysed program --[check]--> an error at each place a check asked for denies
//! ```
//!
//! They are the compiler's and no rule of the language: the specification
//! says nothing of them, and no entry point of the analyser runs one. A
//! command that was asked for one runs it over the analysed program.
//!
//! `debug-print` finds a call by what its name is bound to (UNIT-10) and not by its
//! spelling: through an alias of the module, by a selective import or by the
//! prelude. The written body is read, so a call in a generic function is
//! found once, whether or not anything makes an instance of it, and whichever
//! candidate it selects. No `let` holds a function (FN-17), and no function
//! type has the `const` parameter of `debug_print`, so no other name calls it.
//!
//! `missing-docs` reads the comment the parser attached (SDOC-1) to each
//! declaration of a module's documented interface (SDOC-10) and to its members.

use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location};

use crate::body::terms::{Head, Primitive, Term, Use};
use crate::body::{OwnerBody, OwnerId, Policy, Slot, walk};
use crate::program::{Binding, Program};

/// The local code of a call of core's `debug_print` under
/// [`Denied::DebugPrint`].
pub const DEBUG_PRINT: &str = "denied.debug_print";

/// The local code of an exported declaration, or a member of one, that has no
/// documentation comment under [`Denied::MissingDocs`].
pub const MISSING_DOCS: &str = "denied.missing_docs";

/// The note of each error here: where the check comes from.
const ASKED_FOR: &str =
    "the check was asked for on the command line; it is no rule of the language";

/// A check that is off unless it is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denied {
    /// Core's `debug_print` is not called.
    DebugPrint,
    /// Each exported declaration has a documentation comment, and so has each
    /// of its fields, enum members and native properties.
    MissingDocs,
}

impl Denied {
    /// Every check there is, in the order they run.
    pub const ALL: [Denied; 2] = [Denied::DebugPrint, Denied::MissingDocs];

    /// The name `--deny` takes for it.
    pub fn option_name(self) -> &'static str {
        match self {
            Denied::DebugPrint => "debug-print",
            Denied::MissingDocs => "missing-docs",
        }
    }
}

/// Runs the checks of `denied` over an analysed program, each once however
/// often it is named. The files the compiler supplied are not asked: they
/// are not the user's to change.
pub fn check(program: &Program, denied: &[Denied], diagnostics: &mut Diagnostics) {
    for check in Denied::ALL {
        if denied.contains(&check) {
            match check {
                Denied::DebugPrint => debug_print(program, diagnostics),
                Denied::MissingDocs => missing_docs(program, diagnostics),
            }
        }
    }
}

/// Reports each call of core's `debug_print`.
fn debug_print(program: &Program, diagnostics: &mut Diagnostics) {
    for at in calls(program, "debug_print") {
        diagnostics.emit(
            Diagnostic::error(
                Category::Constraint,
                Code::Local(DEBUG_PRINT),
                at,
                "this calls core's `debug_print`, which `--deny debug-print` rejects",
            )
            .with_note(ASKED_FOR),
        );
    }
}

/// Reports each exported declaration (SDOC-10), and each member of one, that
/// has no documentation comment (SDOC-1), at its name.
fn missing_docs(program: &Program, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        for declaration in &module.declarations {
            // SDOC-4: the operator's comment is the interface's, so a
            // candidate needs none, nor does a part that completes a native
            // declaration. Those are the declarations that bind no name.
            if !declaration.is_public()
                || !declaration.kind.binds_name()
                || declaration.at.file.supplied_index().is_some()
            {
                continue;
            }
            let Some(owner) = declaration.owner else {
                continue;
            };
            let body = program.body_tree.owner(owner);
            if body.comment(body.at).is_none() {
                undocumented(
                    declaration.at,
                    &format!("{} `{}`", declaration.kind.describe(), declaration.name),
                    diagnostics,
                );
            }
            for member in &body.declaration.members {
                let what = match member.policy {
                    Policy::Field => "field",
                    Policy::Member => "enum member",
                    Policy::Property => "native property",
                    // An override gives an inherited field a new default
                    // (TYPE-4): the struct that declares the field documents
                    // it. SDOC-1 lists no operator property.
                    _ => continue,
                };
                if let Some(name) = &member.name
                    && body.comment(member.at).is_none()
                {
                    undocumented(
                        Location::new(declaration.at.file, name.span),
                        &format!("{what} `{}.{}`", declaration.name, name.text),
                        diagnostics,
                    );
                }
            }
        }
    }
}

/// Reports that `what`, whose name is at `at`, has no documentation comment.
fn undocumented(at: Location, what: &str, diagnostics: &mut Diagnostics) {
    diagnostics.emit(
        Diagnostic::error(
            Category::Constraint,
            Code::Local(MISSING_DOCS),
            at,
            format!(
                "exported {what} has no documentation comment, which `--deny missing-docs` rejects"
            ),
        )
        .with_note(ASKED_FOR),
    );
}

/// Each call of core's function `name`.
fn calls(program: &Program, name: &str) -> Vec<Location> {
    let store = &program.body_tree;
    let mut found = Vec::new();
    for (index, body) in store.owners.iter().enumerate() {
        let owner = OwnerId(index as u32);
        let file = store.files[body.key.file as usize].file;
        if file.supplied_index().is_some() {
            continue;
        }
        // GEN-16: a `requires` states that a call may be made, and makes none.
        let roots = body
            .roots
            .iter()
            .filter(|(slot, _)| *slot != Slot::Requires)
            .map(|(_, root)| *root);
        for reached in walk::reached(body, roots) {
            if let Term::Apply {
                head: Head::Callable(callee),
                ..
            } = body.term(reached.term)
                && names_core(program, owner, body, *callee, name)
            {
                let site = body.term_site(reached.term);
                found.push(Location::new(file, body.origin(site).span));
            }
        }
    }
    found
}

/// Whether `used` is a name bound to core's function `name`.
fn names_core(program: &Program, owner: OwnerId, body: &OwnerBody, used: Use, name: &str) -> bool {
    let used = walk::ungrouped(body, used);
    // A name, or a name with its generic arguments.
    if !matches!(
        body.term(used.term),
        Term::Ref(_)
            | Term::Apply {
                head: Head::Primitive(Primitive::Specialize),
                ..
            }
    ) {
        return false;
    }
    let Some(Binding::Declarations {
        module,
        declarations,
    }) = program.binding_of(owner, used)
    else {
        return false;
    };
    let module = &program.modules[*module];
    module.path == Program::CORE
        && declarations
            .iter()
            .any(|&index| module.declarations[index].name == name)
}
