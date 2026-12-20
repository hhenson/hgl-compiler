//! The documentation stage. It writes a versioned JSON model and static
//! HTML site from analysed interfaces and the documentation views it
//! reads from the body store (`view`; SDOC-2, SDOC-3, SDOC-4,
//! SDOC-6, SDOC-9).

mod extract;
mod links;
mod markdown;
mod model;
mod signatures;
mod site;
mod view;

use std::io::{self, Write};

use hgl_analyser::Program;
use hgl_diagnostics::Location;
use hgl_source::{FileId, SourceMap};
use view::Signatures;

pub use site::SiteFile;

/// The analysed module and source position of a comment (SDOC-8).
#[derive(Clone, Copy)]
struct LinkContext<'a> {
    module: &'a str,
    at: Location,
}

/// Builds the static HTML reference for a checked program. The returned
/// paths are relative to the site root and use forward slashes.
pub fn build_site(
    program: &Program,
    sources: &SourceMap,
    path: impl Fn(FileId) -> String,
    private: bool,
) -> Vec<SiteFile> {
    site::build(
        program,
        extract::build(program, sources, &path, private, Signatures::Project),
    )
}

/// Writes the API documentation of a checked program as UTF-8 JSON with LF
/// line endings. `path` supplies a portable display path for each file.
/// With `private`, includes declarations outside the module interfaces.
pub fn write_json(
    output: impl Write,
    program: &Program,
    sources: &SourceMap,
    path: impl Fn(FileId) -> String,
    private: bool,
) -> io::Result<()> {
    // The JSON model has no signature field (it is `serde(skip)`), so skip
    // the HTML-only projection of each header (#1521).
    write_model(output, program, sources, path, private, Signatures::Skip).map(|_| ())
}

/// For the tests of the JSON path only: the JSON that `write_json`
/// writes, or the same model built with the HTML signature projection,
/// and how many signature parts that model carried. Both give the same
/// JSON; only the projection differs (#1521).
#[doc(hidden)]
pub fn json_with_signatures(
    program: &Program,
    sources: &SourceMap,
    path: impl Fn(FileId) -> String,
    private: bool,
    project: bool,
) -> io::Result<(Vec<u8>, usize)> {
    let mut output = Vec::new();
    let signatures = if project {
        Signatures::Project
    } else {
        Signatures::Skip
    };
    let parts = write_model(&mut output, program, sources, path, private, signatures)?;
    Ok((output, parts))
}

/// Serializes the model built with `signatures`; gives its signature part count.
fn write_model(
    mut output: impl Write,
    program: &Program,
    sources: &SourceMap,
    path: impl Fn(FileId) -> String,
    private: bool,
    signatures: Signatures,
) -> io::Result<usize> {
    let model = extract::build(program, sources, &path, private, signatures);
    serde_json::to_writer_pretty(&mut output, &model)?;
    output.write_all(b"\n")?;
    Ok(extract::signature_parts(&model))
}
