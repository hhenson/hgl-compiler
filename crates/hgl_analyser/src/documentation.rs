//! Checks documentation keys (SDOC-3) after signatures are read and
//! projects the checked interface for documentation (SDOC-4, SDOC-9).
//!
//! The parser attaches each `/** ... */` to the declaration after it
//! (SDOC-1): the comment is that declaration's first token. This pass
//! reads its text as SDOC-2 lays it out, finds the sections SDOC-3
//! names, and checks that each key of an `Args:` or a `Type Args:`
//! section names a parameter or a generic parameter of the declaration.
//!
//! SDOC-6: "Documentation-only changes do not affect execution,
//! overload resolution, or provider semantics." The documentation views
//! are built on demand by the documentation stage.

//!
//! The check reads the body store (`crate::body`): each owner's
//! descriptor and the comment the parser attached to it, its members,
//! each error code and each file's module line. The views the
//! documentation stage publishes are in `view`, outside analysis.

mod comment;
mod signature;
mod view;

use hgl_diagnostics::{Category, Diagnostics, Location};
use hgl_parser::documentation::Comment;
use hgl_source::FileId;

use crate::body::{BodyStore, OriginId, OwnerBody, Policy, TokenSite, WrittenForm};
use crate::program::Program;
use crate::types::Detail;
use crate::{codes, error};

pub use comment::{CommentDocumentation, Entry, Example, Fence, Markdown, Section};
pub use signature::{SignaturePart, WrittenSignature};
pub use view::{DeclarationDocumentation, ItemDocumentation, WrittenParameter};

/// The names a declaration's documentation may key its sections by.
/// `None` where this pass does not check that section.
struct Keys<'a> {
    /// Its parameters, for `Args:`.
    parameters: Option<Vec<&'a str>>,
    /// Its generic parameters, for `Type Args:`.
    generics: Option<Vec<&'a str>>,
}

impl Keys<'_> {
    /// A declaration that has neither parameters nor generic
    /// parameters: a module, an enum and its members, a struct field,
    /// a native type and its properties, a constant, an error code,
    /// a test.
    fn none() -> Keys<'static> {
        Keys {
            parameters: Some(Vec::new()),
            generics: Some(Vec::new()),
        }
    }
}

/// Checks the documentation of every declaration of the program.
pub(crate) fn check(program: &Program, store: &BodyStore, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        // The `module` line of each file.
        for file in &module.files {
            let header = &store.files[file.header];
            if let Some(line) = header.module.as_ref().filter(|line| !line.application) {
                documented(
                    header.comment(line.at),
                    file.file,
                    &Keys::none(),
                    diagnostics,
                );
            }
        }
        for (index, declaration) in module.declarations.iter().enumerate() {
            let file = module.files[declaration.file].file;
            let keys = match module.details.get(index) {
                Some(Detail::Callable(signature)) => Keys {
                    parameters: Some(
                        signature
                            .parameters
                            .iter()
                            .map(|parameter| parameter.name.as_str())
                            .collect(),
                    ),
                    generics: Some(
                        signature
                            .generics
                            .iter()
                            .map(|generic| generic.name.as_str())
                            .collect(),
                    ),
                },
                // A struct has fields and no parameters, and SDOC-3
                // does not say whether `Args:` may key its fields,
                // which its construction is given by name (TYPE-5):
                // that section is not checked.
                Some(Detail::Struct(fields)) => Keys {
                    parameters: None,
                    generics: Some(
                        fields
                            .generics
                            .iter()
                            .map(|generic| generic.name.as_str())
                            .collect(),
                    ),
                },
                Some(Detail::Enum(_) | Detail::Native(_) | Detail::Constant(_)) => Keys::none(),
                // A signature that could not be read says nothing of
                // what its documentation names (ERR-9).
                _ => Keys {
                    parameters: None,
                    generics: None,
                },
            };
            // Each declaration a module lists has an owner; only a
            // stand-in for a written query has none.
            let Some(owner) = declaration.owner else {
                continue;
            };
            let owner = store.owner(owner);
            documented(owner.comment(owner.at), file, &keys, diagnostics);
            // A struct field, enum member or native property (SDOC-1).
            for member in members(owner) {
                documented(owner.comment(member), file, &Keys::none(), diagnostics);
            }
        }
        for (&(file_index, _), &owner) in module.error_blocks.iter().zip(&module.error_block_owners)
        {
            let file = module.files[file_index].file;
            let owner = store.owner(owner);
            // SDOC-1 attaches the comment to the individual error code;
            // SDOC-3 gives it no parameters or generic parameters to name.
            for (index, origin) in owner.origins.iter().enumerate() {
                if origin.form == WrittenForm::ErrorCode {
                    documented(
                        owner.comment(OriginId(index as u32)),
                        file,
                        &Keys::none(),
                        diagnostics,
                    );
                }
            }
        }
        for test in &module.tests {
            let file = module.files[test.file].file;
            let owner = store.owner(test.owner);
            documented(owner.comment(owner.at), file, &Keys::none(), diagnostics);
        }
    }
}

/// Where each struct field, enum member and native property of a
/// declaration is written, in order.
fn members(owner: &OwnerBody) -> impl Iterator<Item = crate::body::OriginId> + '_ {
    owner
        .declaration
        .members
        .iter()
        .filter(|member| {
            matches!(
                member.policy,
                Policy::Field | Policy::Override | Policy::Member | Policy::Property
            )
        })
        .map(|member| member.at)
}

/// Checks a documentation comment, when there is one, against what
/// `keys` says the declaration it documents has.
fn documented(
    comment: Option<&TokenSite>,
    file: FileId,
    keys: &Keys,
    diagnostics: &mut Diagnostics,
) {
    let Some(comment) = comment else {
        return;
    };
    for section in Comment::of_text(&comment.text, comment.span.start).sections() {
        let (heading, names, what) = match section.heading() {
            Some(heading @ "Args:") => (heading, &keys.parameters, "parameter"),
            Some(heading @ "Type Args:") => (heading, &keys.generics, "generic parameter"),
            // The spelling of requirement and property keys is unspecified.
            _ => continue,
        };
        let Some(names) = names else {
            continue;
        };
        for entry in section.entries() {
            let key = entry.name;
            if names.contains(&key) {
                continue;
            }
            diagnostics.emit(
                error(
                    Category::Name,
                    codes::DOC_UNKNOWN_KEY,
                    Location::new(file, entry.span),
                    format!(
                        "`{heading}` names `{key}`, and what it documents has no {what} `{key}`"
                    ),
                    "SDOC-3",
                )
                .with_note(
                    "a structured key names a real parameter, generic parameter, requirement or \
                     property domain of the declaration",
                ),
            );
        }
    }
}
