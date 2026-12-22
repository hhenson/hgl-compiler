//! Writes the header and the first source of a module's provider: the C++
//! a library's author supplies for the native value functions the module
//! declares (NATIVE-4, NATIVE-7). Part of the transpiler, the last stage.
//!
//! The author commits the header beside the provider, and a build compares
//! it byte for byte with what [`providers`] gives. So the text hangs on the
//! declarations alone: no compiler release, date, path or platform is in
//! it. `docs/hgraph-target.md`, "Providers", says what the format promises.
//!
//! A function is named by [`identifier`] and its types are those of any
//! value function (`types`). What is written so far is a `native const fn`
//! of scalars, a nullable of one or a growing list of one. Every other
//! native declaration is reported, and the rest of its module is written.

use std::collections::BTreeSet;

use hgl_analyser::{Declaration, DeclarationKind, Detail, Program, Role, Scalar, Signature, Type};
use hgl_diagnostics::{Diagnostics, Location};
use hgl_lexer::is_identifier;
use hgl_lower::types::fixed_list_size;

use super::names::{identifier, provider_namespace};
use super::reasons;
use super::types::cpp_type;
use super::values::parameter_type;

/// The number of the header's format, which its first line gives. What is
/// written for an unchanged declaration changes only with a new number,
/// and a later compiler still accepts a header of an earlier one.
pub const FORMAT: u32 = 1;

/// How the first line of every header starts, whatever its format.
const MARK: &str = "// Written by hgl prepare, format ";

/// What the first line has between the format's number and the module.
const OF: &str = ": the provider of module ";

/// The first line of a header, which every format has: it is how a file
/// this compiler may replace is told from the author's own.
fn first_line(format: u32, module: &str) -> String {
    format!(
        "{MARK}{format}{OF}{module} for {}. Do not edit.",
        crate::TARGET
    )
}

/// The format number of `text` where it is a header `hgl prepare` wrote for
/// this target, of any module and any format. The whole first line is
/// compared, so a comment of the author's that starts as it does is none.
pub fn marked(text: &[u8]) -> Option<u32> {
    let line = text.split(|byte| *byte == b'\n').next()?;
    // A checkout may have turned the line ends into the system's.
    let line = std::str::from_utf8(line.strip_suffix(b"\r").unwrap_or(line)).ok()?;
    let (format, rest) = line.strip_prefix(MARK)?.split_once(OF)?;
    let (module, _) = rest.split_once(' ')?;
    // No module has another path (LEX-1), so no header names one.
    let named = module.split('.').all(is_identifier);
    // Formats are counted from 1.
    let format = format.parse().ok().filter(|format| *format > 0)?;
    (named && line == first_line(format, module)).then_some(format)
}

/// The provider of one module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    /// The module's path.
    pub module: String,
    /// The header's path under the target's provider directory, with `/`
    /// between its parts: `std/socket.hpp` for `std.socket`.
    pub header: String,
    /// The header's text.
    pub text: String,
    /// The path of the source that defines the header's functions.
    pub source: String,
    /// The text a missing source is created with. It defines nothing, so a
    /// function not yet written cannot run and give a made-up result.
    pub stub: String,
    /// The functions the header declares, in source order.
    pub functions: Vec<Function>,
}

/// A native value function a provider's header declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    /// Its HGL name.
    pub name: String,
    /// Where the name is written.
    pub at: Location,
    /// Its prototype, a line of the header.
    pub prototype: String,
}

/// The provider of each module that declares a native value function this
/// target can write, in the order of the program's modules. Core's natives
/// are the runtime library's and have none. A native declaration that is
/// not written yet is reported to `diagnostics`.
pub fn providers(program: &Program, diagnostics: &mut Diagnostics) -> Vec<Provider> {
    let core = program.core();
    let mut found = Vec::new();
    for (index, module) in program.modules.iter().enumerate() {
        if Some(index) == core {
            continue;
        }
        let mut includes = BTreeSet::new();
        let mut functions = Vec::new();
        for (declaration, detail) in module.declarations.iter().zip(&module.details) {
            let Some(what) = native(declaration.kind) else {
                continue;
            };
            match prototype(program, declaration, detail, &mut includes) {
                Ok(prototype) => functions.push(Function {
                    name: declaration.name.clone(),
                    at: declaration.at,
                    prototype,
                }),
                Err(why) => {
                    let why = if why.is_empty() {
                        why
                    } else {
                        format!(" ({why})")
                    };
                    diagnostics.emit(super::unsupported(
                        declaration.at,
                        reasons::with(&reasons::NATIVE_PROVIDER, &[&what, &declaration.name, &why]),
                    ));
                }
            }
        }
        if !functions.is_empty() {
            found.push(provider(&module.path, &includes, functions));
        }
    }
    found
}

/// What a native declaration that needs a provider is called. An
/// implementation part completes a declaration and is not one (NATIVE-2).
fn native(kind: DeclarationKind) -> Option<&'static str> {
    Some(match kind {
        DeclarationKind::NativeFunction(_) => "function",
        DeclarationKind::NativeCandidate(..) => "candidate",
        DeclarationKind::NativeType => "type",
        _ => return None,
    })
}

/// The prototype of `declaration`, adding what its types need to
/// `includes`, or why it is not written yet.
fn prototype(
    program: &Program,
    declaration: &Declaration,
    detail: &Detail,
    includes: &mut BTreeSet<&'static str>,
) -> Result<String, String> {
    let signature = match (declaration.kind, detail) {
        (DeclarationKind::NativeFunction(Role::Value), Detail::Callable(signature)) => signature,
        (DeclarationKind::NativeFunction(Role::Temporal), _) => return Err("temporal".into()),
        // What is called says enough.
        _ => return Err(String::new()),
    };
    // A provider is one library's, and a test's own native has none.
    if declaration.test_only {
        return Err("declared for tests".into());
    }
    check_form(signature)?;
    let mut needed = BTreeSet::new();
    let result = signature.result.as_ref().ok_or("no result")?;
    let mut written = |ty: &Type| -> Result<String, String> {
        needed.extend(headers(ty).ok_or_else(|| format!("a value of `{ty}`"))?);
        cpp_type(program, ty).ok_or_else(|| format!("a value of `{ty}`"))
    };
    let result = written(result)?;
    let parameters = signature
        .parameters
        .iter()
        .map(|parameter| {
            let taken = parameter_type(program, &parameter.ty, false, &written(&parameter.ty)?);
            Ok(format!("{taken} {}", identifier(&parameter.name)))
        })
        .collect::<Result<Vec<_>, String>>()?;
    includes.extend(needed);
    Ok(format!(
        "{result} {}({});",
        identifier(&declaration.name),
        parameters.join(", ")
    ))
}

/// Refuses each form of parameter whose C++ is not settled yet.
fn check_form(signature: &Signature) -> Result<(), String> {
    if !signature.generics.is_empty() {
        return Err("generic".into());
    }
    if signature.reference {
        return Err("a `ref` result".into());
    }
    for parameter in &signature.parameters {
        let form = if parameter.configuration {
            "a configuration parameter"
        } else if parameter.var {
            "a `var` parameter"
        } else if parameter.reference {
            "a `ref` parameter"
        } else if parameter.pack.is_some() {
            "a pack"
        } else {
            continue;
        };
        return Err(format!("{form}, `{}`", parameter.name));
    }
    Ok(())
}

/// The headers that declare the C++ type of `ty`: a scalar, a nullable of
/// one or a growing list of one. `None` for a type a provider is not given
/// yet, whether or not generated code has a C++ type for it.
fn headers(ty: &Type) -> Option<Vec<&'static str>> {
    let (scalar, form) = match ty {
        Type::Nullable(inner) => (&**inner, Some("optional")),
        Type::List { element, size } if fixed_list_size(size.as_ref()).is_none() => {
            (&**element, Some("hglrt/values.h"))
        }
        scalar => (scalar, None),
    };
    let Type::Scalar(scalar) = scalar else {
        return None;
    };
    let declared = match scalar {
        Scalar::I64 | Scalar::F64 | Scalar::Bool | Scalar::Str | Scalar::Bytes => {
            "hgraph/types/primitive_types.h"
        }
        Scalar::Date | Scalar::Time | Scalar::Datetime | Scalar::Duration => {
            "hgraph/util/date_time.h"
        }
        _ => return None,
    };
    Some(form.into_iter().chain([declared]).collect())
}

/// The files of module `path`'s provider.
fn provider(path: &str, includes: &BTreeSet<&str>, functions: Vec<Function>) -> Provider {
    let target = crate::TARGET;
    let stem = path.replace('.', "/");
    let header = format!("{stem}.hpp");
    let name = header.rsplit('/').next().unwrap_or(&header);
    let namespace = provider_namespace(path);
    let mut text = format!("{}\n#pragma once\n\n", first_line(FORMAT, path));
    for include in includes {
        text.push_str(&format!("#include <{include}>\n"));
    }
    text.push_str(&format!("\nnamespace {namespace}\n{{\n"));
    for function in &functions {
        text.push_str(&function.prototype);
        text.push('\n');
    }
    text.push_str("}\n");
    let stub = format!(
        "// The provider of module {path} for {target}. hgl prepare wrote this file once and\n\
         // does not change it. Define here each function {name} declares.\n\
         #include \"{name}\"\n\nnamespace {namespace}\n{{\n}}\n"
    );
    Provider {
        module: path.to_string(),
        source: format!("{stem}.cpp"),
        header,
        text,
        stub,
        functions,
    }
}
