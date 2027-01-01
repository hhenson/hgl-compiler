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
//! byte span. A supplied file is written `sK`, where K is its zero-based
//! position in the bundle, both in locations and in the module's file list.
//! A payload is its derived `Debug` text, with a hole written as `Unknown`,
//! broken over lines where it is wider than [`WIDTH`]. Nothing printed is a pointer or the
//! iteration order of a hash table: the one hash map printed is sorted
//! first, and every other record holds vectors, B-tree sets and plain
//! values only.
//!
//! The concrete instances are the analyser's instance table (#1040 P2):
//! after the modules, every instance analysis made, sorted by
//! declaration and key, with its state, signature, body and reports.
//! Each `instantiate` request also names the instance its key finds. The
//! instances lowering asks for are printed after this dump by the
//! command, with [`dump_owner`] and [`dump_payload`].

use std::fmt::{Debug, Write};

use hgl_diagnostics::Location;
use hgl_source::FileId;

use crate::instance::InstanceInputs;
use crate::program::{Module, Program};

/// In the module's list of files, print just the id as in a location.
struct DumpFile(FileId);

impl Debug for DumpFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The widest a payload line is before it is broken at its outer brackets.
const WIDTH: usize = 100;
/// The spaces each nesting level adds.
const INDENT: usize = 2;
/// The deepest indentation [`layout`] breaks brackets at; past this,
/// payloads stay on one line so deeply nested types do not grow output
/// quadratically.
const MAX_INDENT: usize = 512;

/// The typed bodies of `program`, as deterministic text for `diff -u`.
#[doc(hidden)]
pub fn dump_typed_bodies(program: &Program) -> String {
    let mut out = String::new();
    for (index, module) in program.modules.iter().enumerate() {
        dump_module(&mut out, program, index, module);
    }
    dump_instances(&mut out, program);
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
        .map(|file| (DumpFile(file.file), file.part.as_deref()))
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
    for (number, bind) in module.binds.iter().enumerate() {
        let what = format!("bind {number}");
        header(out, program, module, &what, "", bind.at);
        field(out, "test/file", &(bind.test, bind.file));
        if let Some(Some(body)) = module.bind_bodies.get(number) {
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
    dump_requests(out, program, module);
}

/// GEN-8: the concrete instances that the `instantiate`s of `module` ask for.
fn dump_requests(out: &mut String, program: &Program, module: &Module) {
    // Made as lowering makes them.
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
        // The instance analysis made for the request, looked up by its
        // key: the dump makes none (GEN-2).
        let key = program.instance_key(
            request.target,
            &request.generics,
            &request.requirements,
            InstanceInputs {
                type_packs: &request.type_packs,
                pack_inputs: Some(&[]),
                ..InstanceInputs::default()
            },
        );
        let found = program.instances().find(&key);
        match found {
            Some(id) => {
                let instance = program.instance(id);
                field(out, "signature", instance.signature());
                field(out, "body", instance.body());
            }
            None => out.push_str("  (no instance)\n"),
        }
    }
}

/// GEN-2, GEN-7: every instance analysis made, with its key, state,
/// signature, body and the reports reading it gave. Sorted by
/// declaration and key, not by the order first asked for, so a reader
/// that asks in another order changes nothing here.
fn dump_instances(out: &mut String, program: &Program) {
    let set = program.instances();
    let mut made: Vec<_> = set
        .instances()
        .iter()
        // Those a target made after analysis are no analyser output.
        .filter(|instance| set.find(instance.key()).is_some_and(|id| set.analysed(id)))
        .map(|instance| (holes_as_unknown(&format!("{:?}", instance.key())), instance))
        .collect();
    made.sort_by(|left, right| {
        (left.1.key().declaration, &left.0).cmp(&(right.1.key().declaration, &right.0))
    });
    let _ = writeln!(out, "=== instances {}", made.len());
    for (number, (key, instance)) in made.into_iter().enumerate() {
        let (module, declaration) = instance.key().declaration;
        let name = program
            .modules
            .get(module)
            .and_then(|unit| unit.declarations.get(declaration))
            .map_or("", |declared| declared.name.as_str());
        let _ = writeln!(
            out,
            "--- instance {number} `{name}` ({module}, {declaration})"
        );
        let _ = writeln!(out, "  key: {key}");
        field(out, "state", &instance.state());
        field(out, "signature", instance.signature());
        field(out, "body", instance.body());
        let reports: Vec<_> = instance.reports().collect();
        if !reports.is_empty() {
            field(out, "reports", &reports);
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
    // Keep ordinary named types in their existing dump form. The opening
    // quote of the name would be escaped inside a string literal.
    let text = holes_as_unknown(&shorten_locations(&format!("{value:?}")))
        .replace(r#"Named { widths: None, name: ""#, r#"Named { name: ""#);
    let _ = writeln!(out, "  {label}:");
    layout(out, 2 * INDENT, &text);
    out.push('\n');
}

/// A location as `@file:start..end`.
fn short(at: Location) -> String {
    format!("@{}:{}..{}", at.file, at.span.start, at.span.end)
}

/// A sort key for a location: file, then start, then end.
fn key(at: Location) -> (FileId, u32, u32) {
    (at.file, at.span.start, at.span.end)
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

/// Writes each `Type::Hole` as the `Unknown` that stood in its place before
/// the two were told apart, so that the dumps of two revisions compare
/// (#5676). Only the variant's own name is changed: a longer name that holds
/// the word is kept, and so is quoted text.
fn holes_as_unknown(text: &str) -> String {
    const HOLE: &str = "Hole";
    let bytes = text.as_bytes();
    let in_name = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    let mut out = String::with_capacity(text.len());
    let (mut kept, mut index) = (0, 0);
    while index < bytes.len() {
        match bytes[index] {
            quote @ (b'"' | b'\'') => index = skip_quoted(bytes, index, quote),
            b'H' if bytes[index..].starts_with(HOLE.as_bytes())
                && !bytes[..index].last().is_some_and(in_name)
                && !bytes.get(index + HOLE.len()).is_some_and(in_name) =>
            {
                out.push_str(&text[kept..index]);
                out.push_str("Unknown");
                kept = index + HOLE.len();
                index = kept - 1;
            }
            _ => {}
        }
        index += 1;
    }
    out.push_str(&text[kept..]);
    out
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
            // A supplied FileId has an s before its digits.
            let prefix = usize::from(
                numbers.is_empty() && parts[0].ends_with("FileId(") && cursor.starts_with('s'),
            );
            let digits = prefix
                + cursor[prefix..]
                    .bytes()
                    .take_while(u8::is_ascii_digit)
                    .count();
            if digits == prefix || !cursor[digits..].starts_with(part) {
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
    let Some((open, close)) =
        outer_group(text).filter(|_| indent < MAX_INDENT && indent + text.len() > WIDTH)
    else {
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
    use super::{dump_payload, holes_as_unknown, layout, shorten_locations};
    use crate::Type;

    /// #5676: a hole is dumped as an unknown, and no other text changes.
    #[test]
    fn a_hole_is_dumped_as_an_unknown() {
        let held = |ty| Type::Set(Box::new(ty));
        assert_ne!(held(Type::Hole), held(Type::Unknown));
        assert_eq!(
            dump_payload("type", &held(Type::Hole)),
            dump_payload("type", &held(Type::Unknown))
        );
        let kept = r#"Hole2 { name: "a \" Hole", by: 'H', KeyHole, Hole_s }"#;
        assert_eq!(holes_as_unknown(kept), kept);
        assert_eq!(holes_as_unknown("(Hole, [Hole])"), "(Unknown, [Unknown])");
    }

    /// A location and a span are written short, and a wide payload is
    /// broken at its brackets but not inside quoted text.
    #[test]
    fn locations_are_short_and_wide_text_is_broken() {
        let text = "Location { file: FileId(2), span: Span { start: 3, end: 9 } } Span { start: 1, end: 4 }";
        assert_eq!(shorten_locations(text), "@2:3..9 1..4");
        assert_eq!(
            shorten_locations(&text.replace("FileId(2)", "FileId(s3)")),
            "@s3:3..9 1..4"
        );
        let mut out = String::new();
        let wide = format!("A {{ x: \"{}, (\", y: [1, 2] }}", "q".repeat(100));
        layout(&mut out, 0, &wide);
        assert_eq!(
            out,
            format!("A {{\n  x: \"{}, (\",\n  y: [1, 2],\n}}", "q".repeat(100))
        );
    }

    #[test]
    fn deeply_nested_brackets_stop_indenting_at_max_indent() {
        let depth = 400;
        let text = format!("{}i64{}", "List(".repeat(depth), ")".repeat(depth));
        let mut out = String::new();
        layout(&mut out, 0, &text);
        assert!(out.len() < 150_000, "unexpected layout size: {}", out.len());
    }
}
