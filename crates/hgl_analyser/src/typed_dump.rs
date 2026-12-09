//! Test instrumentation: the analyser's typed output as deterministic text.
//!
//! The body-tree migration (#1254, #1437) changes how the analyser reads
//! source and must not change what it gives the stages after it. Its
//! acceptance compares the parent revision with the candidate: both print
//! this dump for one program, and `diff -u` of the two must be empty. It
//! is reached through the hidden `hgl dump-typed-bodies` command and is no
//! part of the compiler's pipeline.
//!
//! Each owner of typed output is headed by one line naming its module,
//! kind, identity, name and location, in a fixed order: modules in
//! program order; per module its records, its declarations in index
//! order, its tests, its store and run statements, directly invoked
//! anonymous functions and its `instantiate` instances. A location is
//! written `@file:start..end`, the file's [`hgl_source::FileId`] and the
//! byte span. A payload is its derived `Debug` text, broken over lines
//! where it is wider than [`WIDTH`]. Nothing printed is a pointer or the
//! iteration order of a hash table: the one hash map printed is sorted
//! first, and every other record holds vectors, B-tree sets and plain
//! values only.
//!
//! The concrete instances printed here are those `instantiate` asks for.
//! The instances calls ask for are found by lowering
//! (`hgl_lower::instances`), not kept by the analyser: the command prints
//! them after this dump with [`dump_owner`] and [`dump_payload`].

use std::fmt::{Debug, Write};

use hgl_diagnostics::Location;

use crate::instance::InstanceInputs;
use crate::program::{Module, Program};

/// The widest a payload line is before it is broken at its outer brackets.
const WIDTH: usize = 100;
/// The spaces each nesting level adds.
const INDENT: usize = 2;

/// The typed bodies of `program`, as deterministic text for `diff -u`.
#[doc(hidden)]
pub fn dump_typed_bodies(program: &Program) -> String {
    let mut out = String::new();
    for (index, module) in program.modules.iter().enumerate() {
        dump_module(&mut out, program, index, module);
    }
    out
}

/// One module's owners, in the order the module documentation gives.
fn dump_module(out: &mut String, program: &Program, index: usize, module: &Module) {
    let kind = if module.application {
        "application"
    } else {
        "module"
    };
    let _ = writeln!(out, "=== {kind} {index} {}", module.path);
    let files: Vec<_> = module
        .files
        .iter()
        .map(|file| (file.file.index(), file.part.as_deref()))
        .collect();
    field(out, "files", &files);
    field(out, "prelude_names", &module.prelude_names);
    field(out, "decisions", &module.decisions);
    field(out, "call_arguments", &module.call_arguments);
    field(out, "written", &module.written);
    field(out, "uses", &module.uses);
    // A hash map: printed in the order of where each pack is declared.
    let mut packs: Vec<_> = module.dependent_packs.iter().collect();
    packs.sort_by_key(|(at, _)| key(**at));
    field(out, "dependent_packs", &packs);

    for (number, declaration) in module.declarations.iter().enumerate() {
        header(
            out,
            program,
            module,
            &format!("declaration {number}"),
            &declaration.name,
            declaration.at,
        );
        let flags = (
            declaration.kind,
            declaration.exported,
            declaration.test_only,
            declaration.test_owner,
            declaration.file,
        );
        field(out, "kind/exported/test_only/test_owner/file", &flags);
        if let Some(detail) = module.details.get(number) {
            field(out, "detail", detail);
        }
        if let Some(Some(phase)) = module.phases.get(number) {
            field(out, "phase", phase);
        }
        if let Some(Some(body)) = module.bodies.get(number) {
            field(out, "body", body);
        }
        if let Some(Some(constant)) = module.constants.get(number) {
            field(out, "constant", constant);
        }
        for (slot, default) in module
            .defaults
            .get(number)
            .into_iter()
            .flatten()
            .enumerate()
        {
            if let Some(default) = default {
                field(out, &format!("default {slot}"), default);
            }
        }
    }

    for (number, test) in module.tests.iter().enumerate() {
        header(
            out,
            program,
            module,
            &format!("test {number}"),
            &test.name,
            test.at,
        );
        let flags = (
            test.documentation_example,
            test.integration,
            test.timeout,
            test.file,
        );
        field(
            out,
            "documentation_example/integration/timeout/file",
            &flags,
        );
        if let Some(Some(body)) = module.test_bodies.get(number) {
            field(out, "body", body);
        }
    }

    if let Some(first) = module.store.first() {
        header(out, program, module, "store", "", first.at);
        let written: Vec<_> = module
            .store
            .iter()
            .map(|statement| (short(statement.at), statement.file))
            .collect();
        field(out, "statements", &written);
        if let Some(body) = &module.store_body {
            field(out, "body", body);
        }
    }
    if let Some(run) = &module.run {
        header(out, program, module, "run", "", run.at);
        if let Some(body) = &module.run_body {
            field(out, "body", body);
        }
    }

    // Ordered by where each is written, not by when analysis met it.
    let mut anonymous: Vec<_> = module.direct_anonymous.iter().collect();
    anonymous.sort_by_key(|function| key(function.at));
    for (number, function) in anonymous.into_iter().enumerate() {
        header(
            out,
            program,
            module,
            &format!("direct-anonymous {number}"),
            "",
            function.at,
        );
        field(out, "statements", &function.statements);
    }

    // GEN-8: the concrete instances `instantiate` asks for, made as
    // lowering makes them.
    let mut requests: Vec<_> = module.instantiation_requests.iter().collect();
    requests.sort_by_key(|request| key(request.at));
    for (number, request) in requests.into_iter().enumerate() {
        let (target_module, target) = request.target;
        let name = program
            .modules
            .get(target_module)
            .and_then(|module| module.declarations.get(target))
            .map_or("", |declaration| declaration.name.as_str());
        header(
            out,
            program,
            module,
            &format!("instance {number}"),
            name,
            request.at,
        );
        field(out, "request", request);
        let instance = program.instance_with_inputs(
            request.target,
            &request.generics,
            &request.requirements,
            InstanceInputs {
                type_packs: &request.type_packs,
                pack_inputs: Some(&[]),
                ..InstanceInputs::default()
            },
        );
        match instance {
            Some((signature, body)) => {
                field(out, "signature", &signature);
                field(out, "body", &body);
            }
            None => out.push_str("  (no instance)\n"),
        }
    }
}

/// The line that heads one owner.
fn header(
    out: &mut String,
    program: &Program,
    module: &Module,
    owner: &str,
    name: &str,
    at: Location,
) {
    let line = program
        .line_of(at)
        .map_or_else(String::new, |line| format!(" line {line}"));
    let _ = writeln!(
        out,
        "--- {} {owner} `{name}` {}{line}",
        module.path,
        short(at)
    );
}

/// The line that heads one owner of `module`, as [`dump_typed_bodies`]
/// writes it: for a caller that prints owners the analyser does not keep,
/// such as lowering's concrete instances.
#[doc(hidden)]
pub fn dump_owner(
    program: &Program,
    module: usize,
    owner: &str,
    name: &str,
    at: Location,
) -> String {
    let mut out = String::new();
    if let Some(module) = program.modules.get(module) {
        header(&mut out, program, module, owner, name, at);
    }
    out
}

/// One labelled payload, laid out as [`dump_typed_bodies`] lays out its own.
#[doc(hidden)]
pub fn dump_payload(label: &str, value: &dyn Debug) -> String {
    let mut out = String::new();
    field(&mut out, label, value);
    out
}

/// One labelled payload of an owner, laid out under its label.
fn field(out: &mut String, label: &str, value: &dyn Debug) {
    let text = shorten_locations(&format!("{value:?}"));
    let _ = writeln!(out, "  {label}:");
    layout(out, 2 * INDENT, &text);
    out.push('\n');
}

/// A location as `@file:start..end`.
fn short(at: Location) -> String {
    format!("@{}:{}..{}", at.file.index(), at.span.start, at.span.end)
}

/// A sort key for a location: file, then start, then end.
fn key(at: Location) -> (usize, u32, u32) {
    (at.file.index(), at.span.start, at.span.end)
}

/// Rewrites each derived `Debug` of a `Location`, and then of a bare
/// `Span`, in the short form [`short`] writes.
fn shorten_locations(text: &str) -> String {
    let located = replace_numbers(
        text,
        &[
            "Location { file: FileId(",
            "), span: Span { start: ",
            ", end: ",
            " } }",
        ],
        |numbers| format!("@{}:{}..{}", numbers[0], numbers[1], numbers[2]),
    );
    replace_numbers(&located, &["Span { start: ", ", end: ", " }"], |numbers| {
        format!("{}..{}", numbers[0], numbers[1])
    })
}

/// Replaces each occurrence of `parts` with decimal numbers between
/// them by what `write` makes of those numbers. Text that starts like
/// the pattern and does not finish it is kept as it is.
fn replace_numbers(text: &str, parts: &[&str], write: impl Fn(&[&str]) -> String) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(parts[0]) {
        out.push_str(&rest[..start]);
        let mut cursor = &rest[start + parts[0].len()..];
        let mut numbers = Vec::new();
        let mut whole = true;
        for part in &parts[1..] {
            let digits = cursor.bytes().take_while(u8::is_ascii_digit).count();
            if digits == 0 || !cursor[digits..].starts_with(part) {
                whole = false;
                break;
            }
            numbers.push(&cursor[..digits]);
            cursor = &cursor[digits + part.len()..];
        }
        if whole {
            out.push_str(&write(&numbers));
            rest = cursor;
        } else {
            out.push_str(parts[0]);
            rest = &rest[start + parts[0].len()..];
        }
    }
    out.push_str(rest);
    out
}

/// Writes one compact `Debug` text at `indent`, broken at its outer
/// brackets, item per line, where it is wider than [`WIDTH`].
fn layout(out: &mut String, indent: usize, text: &str) {
    out.extend(std::iter::repeat_n(' ', indent));
    let Some((open, close)) = outer_group(text).filter(|_| indent + text.len() > WIDTH) else {
        out.push_str(text);
        return;
    };
    out.push_str(&text[..=open]);
    out.push('\n');
    for item in split_items(text[open + 1..close].trim()) {
        layout(out, indent + INDENT, item);
        out.push_str(",\n");
    }
    out.extend(std::iter::repeat_n(' ', indent));
    out.push_str(&text[close..]);
}

/// The first bracket of `text` and the one that closes it, where that
/// closing bracket ends `text`.
fn outer_group(text: &str) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut open = None;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            quote @ (b'"' | b'\'') => index = skip_quoted(bytes, index, quote),
            b'(' | b'[' | b'{' => {
                open.get_or_insert(index);
                depth += 1;
            }
            b')' | b']' | b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return open
                        .filter(|_| index + 1 == bytes.len())
                        .map(|open| (open, index));
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}

/// The items of a bracket's contents: split at each `, ` outside any
/// nested bracket and any quoted text.
fn split_items(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut items = Vec::new();
    let (mut depth, mut start, mut index) = (0usize, 0, 0);
    while index < bytes.len() {
        match bytes[index] {
            quote @ (b'"' | b'\'') => index = skip_quoted(bytes, index, quote),
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b',' if depth == 0 && bytes.get(index + 1) == Some(&b' ') => {
                items.push(&text[start..index]);
                start = index + 2;
            }
            _ => {}
        }
        index += 1;
    }
    if start < text.len() {
        items.push(&text[start..]);
    }
    items
}

/// The position of the quote that closes the string or character
/// literal opened at `open`, past its backslash escapes.
fn skip_quoted(bytes: &[u8], open: usize, quote: u8) -> usize {
    let mut index = open + 1;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index += 1,
            byte if byte == quote => return index,
            _ => {}
        }
        index += 1;
    }
    bytes.len()
}

#[cfg(test)]
mod tests {
    use super::{layout, shorten_locations};

    /// A location and a span are written short, and a wide payload is
    /// broken at its brackets but not inside quoted text.
    #[test]
    fn locations_are_short_and_wide_text_is_broken() {
        let text = "Location { file: FileId(2), span: Span { start: 3, end: 9 } } Span { start: 1, end: 4 }";
        assert_eq!(shorten_locations(text), "@2:3..9 1..4");
        let mut out = String::new();
        let wide = format!("A {{ x: \"{}, (\", y: [1, 2] }}", "q".repeat(100));
        layout(&mut out, 0, &wide);
        assert_eq!(
            out,
            format!("A {{\n  x: \"{}, (\",\n  y: [1, 2],\n}}", "q".repeat(100))
        );
    }
}
