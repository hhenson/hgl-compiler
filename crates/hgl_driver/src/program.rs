//! Checks a build or run's source snapshot and applies application overrides.
//! Rejection owners are left out of the program, and each rejection case
//! is checked first (TST-13, [`crate::checked`]).

use crate::outln;
use std::process::ExitCode;

use hgl_analyser::denied::{self, Denied};
use hgl_analyser::{Kept, ParsedFile, Program};
use hgl_diagnostics::Diagnostics;
use hgl_parser::Limits;
use hgl_runner::{Analysis, surviving_program};
use hgl_source::SourceMap;

use crate::checked::{self, CheckedProgram};
use crate::replace::{self, Replacements};
use crate::report::{count, report};
use crate::source::{Parsed, ProgramSources, parse_sources, parse_sources_examples_apart};
use crate::{EXIT_FAILED, EXIT_REJECTED};

/// The application `hgl run` runs, by its path: the one `named`, or the
/// program's only one. On failure the reason has been printed, and the
/// exit status to end with is returned.
pub fn chosen_application(paths: &[&str], named: Option<&str>) -> Result<String, ExitCode> {
    match (named, paths) {
        (_, []) => {
            crate::progress::end();
            eprintln!("hgl: the program has no application to run");
            Err(ExitCode::from(EXIT_FAILED))
        }
        (None, [only]) => Ok(only.to_string()),
        (None, several) => {
            crate::progress::end();
            eprintln!(
                "hgl: the program has {}; name one with `--application`: {}",
                count(several.len(), "application"),
                paths.join(", ")
            );
            Err(ExitCode::from(EXIT_FAILED))
        }
        (Some(path), applications) => {
            if applications.contains(&path) {
                Ok(path.to_string())
            } else {
                crate::progress::end();
                eprintln!(
                    "hgl: the program has no application `{path}`; it has: {}",
                    paths.join(", ")
                );
                Err(ExitCode::from(EXIT_FAILED))
            }
        }
    }
}

/// The checked program and the source positions for the target to write.
pub struct PreparedProgram {
    /// Source text the analyser checked, with replacements applied.
    pub sources: SourceMap,
    /// The parsed files of that program.
    pub parsed: Vec<ParsedFile>,
    /// The resolved core its analyses shared (UNIT-11).
    pub kept: Kept,
    /// Lexer and parser diagnostics for the parsed files.
    pub front_end: Diagnostics,
    /// Diagnostics from the final successful check.
    pub diagnostics: Diagnostics,
    /// The analysed program for the target.
    pub program: Program,
    /// The application selected for the command, when one was needed.
    pub chosen: Option<String>,
    /// The original source and its edits for debugger source positions.
    pub original_source: Option<(hgl_source::SourceFile, replace::SourceEdits)>,
}

/// Checks a program and, for a run or a named application, applies
/// the requested overrides before writing the program (RUN-2, RUN-6).
/// The checks of `denied` reject it as its own errors do, with the
/// overrides too.
pub fn prepare_program(
    inputs: &ProgramSources,
    limits: Limits,
    denied: &[Denied],
    replacements: &Replacements<'_>,
    running: bool,
    debug: bool,
    documentation_examples: bool,
) -> Result<PreparedProgram, ExitCode> {
    // SDOC-9: the examples are read whatever is built, as a rejection
    // case is checked with them (TST-13). A production build analyses
    // its program without them, and is not rejected by them: what the
    // parser reports of them is kept apart (SDOC-6).
    let Parsed {
        mut sources,
        files: mut parsed,
        kept,
        diagnostics: mut front_end,
        example_diagnostics,
        ..
    } = if documentation_examples {
        parse_sources(inputs, limits, None, true)?
    } else {
        parse_sources_examples_apart(inputs, limits)?
    };
    let analysis = if documentation_examples {
        Analysis::Tests
    } else {
        Analysis::Production
    };
    // TST-13: rejection owners are left out of the program, and each
    // rejection case is checked; one whose annotations are met rejects
    // nothing (#1940).
    let CheckedProgram {
        mut program,
        mut diagnostics,
        ..
    } = checked::check(
        &sources,
        &parsed,
        &kept,
        &front_end,
        &example_diagnostics,
        analysis,
    );
    denied::check(&program, denied, &mut diagnostics);
    if diagnostics.has_errors() {
        if running && !debug {
            crate::progress::end();
            outln!("not run: the program is rejected");
        }
        return Err(report(&sources, diagnostics));
    }
    if !documentation_examples {
        for file in &mut parsed {
            file.examples.clear();
        }
    }
    let chosen = if running
        || replacements.application.is_some()
        || !replacements.arguments.is_empty()
        || !replacements.configuration.is_empty()
    {
        let paths: Vec<_> = program
            .modules
            .iter()
            .filter(|module| module.run_body.is_some())
            .map(|module| module.path.as_str())
            .collect();
        Some(chosen_application(&paths, replacements.application)?)
    } else {
        None
    };
    // RUN-2: what starts the application replaces an argument of its
    // entry, and supplies its run's configuration (RUN-6). The
    // application is read again with each written in it, and the
    // program checked again: each is held to what the application
    // writes is.
    let mut original_source = None;
    if (!replacements.arguments.is_empty() || !replacements.configuration.is_empty())
        && let Some(chosen) = chosen.as_deref()
    {
        let original = application_view(&program, chosen);
        let written = replace::EntryCall::of(original, chosen);
        let written_as = written
            .as_ref()
            .map_or("no entry".to_string(), |entry| entry.shown(original));
        // The entry's generic arguments, where the application left
        // them to be inferred from the arguments now replaced. They are
        // written out for the second read, so that a replacement is
        // read as the argument was expected: but only where the
        // application, with them written and nothing replaced, still
        // reads as it did. Its file may have no name for one of them.
        let inferred = replace::inferred_generics(&parsed, original, chosen);
        let explicit = inferred.as_deref().filter(|generics| {
            let Ok((file, text, _)) = replace::replaced(
                &sources,
                &parsed,
                original,
                chosen,
                &[],
                &[],
                Some(generics),
                limits,
            ) else {
                return false;
            };
            let name = sources.file(file).name().to_string();
            let Ok(Parsed {
                sources: read_sources,
                files,
                diagnostics: read_front_end,
                ..
            }) = parse_sources(inputs, limits, Some((&name, &text)), documentation_examples)
            else {
                return false;
            };
            let mut found = Diagnostics::new();
            let read = surviving_program(
                &read_sources,
                &files,
                &kept,
                &read_front_end,
                analysis,
                &mut found,
            );
            !found.has_errors()
                && replace::EntryCall::of(application_view(&read, chosen), chosen) == written
        });
        let (file, text, edits) = match replace::replaced(
            &sources,
            &parsed,
            original,
            chosen,
            replacements.arguments,
            replacements.configuration,
            explicit,
            limits,
        ) {
            Ok(replaced) => replaced,
            Err(message) => {
                crate::progress::end();
                eprintln!("hgl: {message}");
                return Err(ExitCode::from(EXIT_FAILED));
            }
        };
        let name = sources.file(file).name().to_string();
        let Parsed {
            sources: read_again,
            files: mut read_files,
            diagnostics: read_diagnostics,
            ..
        } = parse_sources(inputs, limits, Some((&name, &text)), documentation_examples)?;
        if let Some(read) = read_files
            .iter_mut()
            .find(|read| read_again.file(read.file).name() == name)
        {
            read.supplied_configuration = edits.supplied_configuration;
        }
        let mut found = Diagnostics::new();
        program = surviving_program(
            &read_again,
            &read_files,
            &kept,
            &read_diagnostics,
            analysis,
            &mut found,
        );
        // A replacement can write a call the application does not.
        denied::check(&program, denied, &mut found);
        parsed = read_files;
        front_end = read_diagnostics;
        if debug {
            original_source = Some((sources.file(file).clone(), edits));
        }
        sources = read_again;
        if found.has_errors() {
            if running && !debug {
                crate::progress::end();
                outln!("not run: the program is rejected with the replacements given");
            }
            return Err(report(&sources, found));
        }
        diagnostics = found;
        // "a constant checked against the type it replaces": the types
        // of the entry's parameters are those of the entry the
        // application calls, with the generic arguments its call comes
        // to. A replacement that makes the call another entry, or the
        // same one with other generic arguments, is of another type.
        let updated = application_view(&program, chosen);
        let replaced = replace::EntryCall::of(updated, chosen);
        if replaced != written {
            if running && !debug {
                crate::progress::end();
                outln!("not run: the program is rejected with the replacements given");
            }
            let replaced_as = replaced
                .as_ref()
                .map_or("no entry".to_string(), |entry| entry.shown(updated));
            // Two types of one name, each of its own module, are
            // written alike.
            let alike = if replaced_as == written_as {
                ", whose generic arguments are other types of the same names"
            } else {
                ""
            };
            crate::progress::end();
            eprintln!(
                "hgl: a replacement is of the type it replaces: `{chosen}` runs `{written_as}`, \
                 and with the replacements given it would run `{replaced_as}`{alike}"
            );
            return Err(ExitCode::from(EXIT_REJECTED));
        }
    }
    Ok(PreparedProgram {
        sources,
        parsed,
        kept,
        front_end,
        diagnostics,
        program,
        chosen,
        original_source,
    })
}

/// UNIT-14, RUN-2: compare entry arguments in the chosen application's
/// type environment, including sizes inferred from module constants.
fn application_view<'a>(program: &'a Program, path: &str) -> &'a Program {
    program
        .application_views
        .iter()
        .find(|view| view.module_index(path).is_some())
        .unwrap_or(program)
}
