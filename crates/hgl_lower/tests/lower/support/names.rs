//! Names for core's declarations in lowering's printed form, for the goldens.

use std::fmt::Write;

use hgl_analyser::written::{WrittenSlice, WrittenUnclassified};
use hgl_analyser::{Detail, Module, Program, Role};

/// Names core references in the printer's debug payloads for snapshot comparison.
pub(crate) fn name_core_declarations(program: &Program, printed: &str) -> String {
    let Some(module) = program.core() else {
        return printed.to_string();
    };
    let core = &program.modules[module];
    let mut out = String::with_capacity(printed.len());
    let mut rest = printed;
    let mut quoted = false;
    let mut escaped = false;
    let mut field_start = true;
    while let Some(ch) = rest.chars().next() {
        if !quoted
            && field_start
            && let Some((field, index, after)) = core_reference(rest, module)
        {
            let name = core_declaration_name(program, core, index);
            write!(out, "{field}: `{name}`").expect("writing to a String");
            rest = after;
            field_start = false;
            continue;
        }
        // Debug strings escape embedded quotes and line breaks.
        match ch {
            '\n' => {
                quoted = false;
                escaped = false;
            }
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ => {}
        }
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
        field_start = ch.is_whitespace();
    }
    out
}

/// Reads both debug layouts: a declaration ID tuple, or adjacent module and
/// declaration fields. Payload layout can put the fields on separate lines.
fn core_reference(text: &str, core: usize) -> Option<(&'static str, usize, &str)> {
    if let Some(text) = text.strip_prefix("module: ") {
        let (module, text) = text.split_once(',')?;
        if module.parse::<usize>().ok()? != core {
            return None;
        }
        let text = text.trim_start().strip_prefix("declaration: ")?;
        let digits = text.bytes().take_while(u8::is_ascii_digit).count();
        let (index, after) = text.split_at(digits);
        if after.starts_with([',', ' ']) {
            return Some(("declaration", index.parse().ok()?, after));
        }
        return None;
    }
    for (prefix, field) in [
        ("declaration: (", "declaration"),
        ("declared: (", "declared"),
        ("operator: (", "operator"),
    ] {
        if let Some(text) = text.strip_prefix(prefix) {
            let (tuple, after) = text.split_once(')')?;
            let (module, index) = tuple.trim().trim_end_matches(',').split_once(',')?;
            if module.trim().parse::<usize>().ok()? != core {
                return None;
            }
            return Some((field, index.trim().parse().ok()?, after));
        }
    }
    None
}

/// A core name with the declared head of each callable, including open types.
fn core_declaration_name(program: &Program, core: &Module, index: usize) -> String {
    let declaration = &core.declarations[index];
    let mut name = String::new();
    if !declaration.kind.binds_name() {
        name.push_str("impl ");
    }
    if declaration.kind.role() == Some(Role::Value) {
        name.push_str("const ");
    }
    write!(name, "{}::{}", core.path, declaration.name).expect("writing to a String");
    if let Detail::Callable(signature) = &core.details[index] {
        write!(name, "{signature}").expect("writing to a String");
        for parameter in &signature.parameters {
            if parameter.unwritten() || parameter.pack.is_none() {
                continue;
            }
            // GEN-10: Parameter's display omits the value pack's bounds.
            let (minimum, maximum) = parameter.pack_bounds;
            let bounds = match maximum {
                None if minimum == 0 => continue,
                None => format!("{minimum}:*"),
                Some(maximum) if minimum == maximum => minimum.to_string(),
                Some(maximum) => format!("{minimum}:{maximum}"),
            };
            write!(name, " [{}{{{bounds}}}]", parameter.name).expect("writing to a String");
        }
        // GEN-3, GEN-5: candidates with the same signature can differ in
        // their requirements.
        if let Some(span) = declaration.written_unclassified(program).requires
            && let Some(clause) = declaration.written_slice(program, span)
        {
            // Debug escapes keep a multiline clause on the label's line.
            write!(name, " {clause:?}").expect("writing to a String");
        }
    }
    name
}
