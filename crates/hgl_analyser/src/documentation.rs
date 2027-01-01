//! Checks documentation keys (SDOC-3) after signatures are read.
//!
//! The parser attaches each `/** ... */` to the declaration after it
//! (SDOC-1): the comment is that declaration's first token. This pass
//! reads its text as SDOC-2 lays it out, finds the sections SDOC-3
//! names, and checks their keys against the signature, written requirement
//! and declared operator properties.
//!
//! SDOC-6: "Documentation-only changes do not affect execution,
//! overload resolution, or provider semantics." This pass records
//! nothing; the documentation stage (`hgl_doc`) makes the views it
//! publishes.
//!
//! The check reads the body store (`crate::body`): each owner's
//! descriptor and the comment the parser attached to it, its members,
//! each error code and each file's module line.

use hgl_diagnostics::{Category, Diagnostics, Location};
use hgl_parser::documentation::Comment;
use hgl_source::FileId;

use crate::body::{BodyStore, OriginId, OwnerBody, Policy, Slot, TokenSite, WrittenForm};
use crate::program::Program;
use crate::types::Detail;
use crate::{codes, error};

/// The names a declaration's documentation may key its sections by.
#[derive(Default)]
struct Keys<'a> {
    parameters: Vec<&'a str>,
    generics: Vec<&'a str>,
    requirement: Option<&'a str>,
    properties: Vec<&'a str>,
}

/// Checks the documentation of every declaration of the program.
pub(crate) fn check(program: &Program, diagnostics: &mut Diagnostics) {
    let store: &BodyStore = &program.body_tree;
    for module in &program.modules {
        // The `module` or `application` line of each file, which has neither
        // parameters nor generic parameters (UNIT-14).
        for file in &module.files {
            let header = &store.files[file.header];
            if let Some(line) = &header.module {
                documented(
                    header.comment(line.at),
                    file.file,
                    &Keys::default(),
                    diagnostics,
                );
            }
        }
        for (index, declaration) in module.declarations.iter().enumerate() {
            let file = module.files[declaration.file].file;
            // Only stand-ins for written queries lack an owner.
            let Some(id) = declaration.owner else {
                continue;
            };
            let owner = store.owner(id);
            if let Some(comment) = owner.comment(owner.at)
                && let Some(detail) = module.details.get(index)
            {
                let mut keys = Keys::default();
                let generics = match detail {
                    Detail::Callable(signature) => {
                        keys.parameters
                            .extend(signature.parameters.iter().map(|p| p.name.as_str()));
                        Some(&signature.generics)
                    }
                    // SDOC-3: fields have their own comments, never Args keys.
                    Detail::Struct(fields) => Some(&fields.generics),
                    Detail::Enum(_) | Detail::Native(_) | Detail::Constant(_) => None,
                    // ERR-9: the signature could not be read.
                    _ => continue,
                };
                if let Some(generics) = generics {
                    keys.generics
                        .extend(generics.iter().map(|g| g.name.as_str()));
                }
                // SDOC-3: keep the spelling before folding or substituting.
                keys.requirement = owner.root(Slot::Requires).map(|root| {
                    let header = &store.files[module.files[declaration.file].header];
                    header.spelling(id, owner.origin(root.at).span).trim()
                });
                keys.properties.extend(
                    owner
                        .declaration
                        .members
                        .iter()
                        .filter(|member| member.policy == Policy::OperatorProperty)
                        .filter_map(|member| member.name.as_ref().map(|name| name.text.as_ref())),
                );
                documented(Some(comment), file, &keys, diagnostics);
            }
            // A struct field, enum member or native property (SDOC-1).
            for member in members(owner) {
                documented(owner.comment(member), file, &Keys::default(), diagnostics);
            }
        }
        for &(file_index, owner) in &module.error_blocks {
            let file = module.files[file_index].file;
            let owner = store.owner(owner);
            // SDOC-1 attaches the comment to the individual error code;
            // SDOC-3 gives it no parameters or generic parameters to name.
            for (index, origin) in owner.origins.iter().enumerate() {
                if origin.form == WrittenForm::ErrorCode {
                    documented(
                        owner.comment(OriginId(index as u32)),
                        file,
                        &Keys::default(),
                        diagnostics,
                    );
                }
            }
        }
        for test in &module.tests {
            let file = module.files[test.file].file;
            let owner = store.owner(test.owner);
            documented(owner.comment(owner.at), file, &Keys::default(), diagnostics);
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
        let Some(heading) = section.heading() else {
            continue;
        };
        for entry in section.entries() {
            let key = entry.name;
            let (known, what) = match heading {
                "Args:" => (keys.parameters.contains(&key), "parameter"),
                "Type Args:" => (keys.generics.contains(&key), "generic parameter"),
                "Requires:" => (keys.requirement == Some(key), "requirement"),
                "Properties:" => (keys.properties.contains(&key), "operator property"),
                _ => continue,
            };
            if known {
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
                     operator property of the declaration",
                ),
            );
        }
    }
}
