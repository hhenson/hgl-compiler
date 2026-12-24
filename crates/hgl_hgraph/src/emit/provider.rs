//! Writes the header and the first source of a module's provider: the C++
//! a library's author supplies for the native value functions and the native
//! adaptors the module declares (NATIVE-4, NATIVE-7, SVC-30). Part of the
//! transpiler, the last stage.
//!
//! The author commits the header beside the provider, and a build compares
//! it byte for byte with what [`providers`] gives. So the text hangs on the
//! declarations alone: no compiler release, date, path or platform is in
//! it. `docs/hgraph-target.md`, "Providers", says what the format promises.
//!
//! A function is named by [`identifier`] and its types are those of any
//! value function (`types`). What is written so far is a `native const fn`
//! of scalars, a nullable of one or a growing list of one, and a native
//! adaptor of the types `adaptors` takes. Every other native declaration is
//! reported, and the rest of its module is written.

mod adaptors;

pub(super) use adaptors::declared_type;

use std::collections::{BTreeMap, BTreeSet};

use hgl_analyser::{Declaration, DeclarationKind, Detail, Program, Role, Scalar, Signature, Type};
use hgl_diagnostics::{Diagnostics, Location};
use hgl_lexer::is_identifier;
use hgl_lower::types::fixed_list_size;

use super::names::{identifier, provider_namespace};
use super::reasons;
use super::types::cpp_type;
use super::values::parameter_type;

/// The number of the latest format of a header, which its first line gives.
/// What is written for an unchanged declaration changes only with a new
/// number, and a later compiler still accepts a header of an earlier one.
///
/// A header has the first format that writes all it declares. Format 2 is of a
/// module with a native adaptor whose types format 1 has no C++ for: each
/// release that wrote format 1 left such an adaptor out of the header.
pub const FORMAT: u32 = 2;

/// The first format. Native adaptors are of it too: every release that wrote
/// it without them rejects a module that declares one, so no header there
/// changes.
const FIRST_FORMAT: u32 = 1;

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
    /// The C++ namespace its functions are in.
    pub namespace: String,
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
    /// The functions the author defines, one for each native declaration
    /// the header is written for, in source order.
    pub functions: Vec<Function>,
}

/// The function a provider's author defines for one native declaration: a
/// native value function's own, or a native adaptor's `make`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    /// What the declaration is called: `function` or `adaptor`.
    pub kind: &'static str,
    /// The declaration's HGL name.
    pub name: String,
    /// Where the name is written.
    pub at: Location,
    /// The function's prototype, a line of the header.
    pub prototype: String,
    /// All the header declares for it, each part the whole of its lines:
    /// the prototype alone, or the types an adaptor names and its class. Two
    /// adaptors that name one type each have its part.
    pub declared: Vec<String>,
    /// The declaration's C++ name in the provider's namespace.
    pub identifier: String,
    /// The function's C++ name there: `trim_hgl`, or `wire_hgl::make`.
    pub defined: String,
    /// How its name in an object file starts, by the C++ ABI Linux and
    /// macOS share: `_ZN10hgl_native8demo_hgl2n_8trim_hgl`. What follows
    /// is an `E`, or a `B` and a tag before it, and then its parameters.
    pub symbol: String,
}

/// What the header has for one native declaration.
struct Written {
    /// As [`Function::prototype`].
    prototype: String,
    /// The function the author defines, where it is a member of the class
    /// the declaration names.
    member: Option<&'static str>,
    /// As [`Function::declared`].
    declared: Vec<String>,
    /// The headers its types need.
    needed: BTreeSet<&'static str>,
    /// The first format that has it.
    format: u32,
    /// The structs that the header has to declare with their deltas for it.
    deltas: BTreeSet<(usize, usize)>,
}

/// Where the provider of a native function declared at a place is kept: the
/// directory its header's path starts from, or why there is none.
pub type ProviderRoot<'a> = &'a dyn Fn(Location) -> Result<String, &'static str>;

/// The [`ProviderRoot`] of a program whose roots were given with no
/// manifest to keep a provider beside (LIB-12).
pub fn no_provider(_: Location) -> Result<String, &'static str> {
    Err("a source root given has no hgl.toml to keep its provider beside")
}

/// What stands where a provider's header is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Committed {
    /// Nothing.
    Missing,
    /// A header of this format ([`marked`]).
    Format(u32),
    /// Anything else, which a build then refuses.
    Other,
}

/// The files of a program's providers, as the driver finds them: this stage
/// opens none.
#[derive(Clone, Copy)]
pub struct ProviderFiles<'a> {
    /// Where each provider is kept.
    pub root: ProviderRoot<'a>,
    /// What stands at the path of a header.
    pub header: &'a dyn Fn(&str) -> Committed,
}

/// The native declarations of one module.
struct Found {
    /// The module's position in the program.
    module: usize,
    /// The directory its provider's paths start from.
    root: String,
    /// The provider, where it declares a function.
    provider: Option<Provider>,
    /// The first format that writes all of the provider.
    format: u32,
    /// Each declaration by its position: whether the provider declares it,
    /// or why it does not.
    declared: Vec<(usize, Result<(), String>)>,
}

/// The native declarations of each module but core, whose natives are the
/// runtime library's.
///
/// A committed header of format 1 is held to that format: a library released
/// with one is not its user's to repair. What only a later format declares is
/// then refused where it is used. So it is where there is no header, and format
/// 1 would have none for the module.
fn find(program: &Program, files: ProviderFiles) -> Vec<Found> {
    let core = program.core();
    let modules = (0..program.modules.len()).filter(|index| Some(*index) != core);
    modules
        .filter_map(|index| {
            let latest = found(program, index, files.root, FORMAT)?;
            if latest.format == FIRST_FORMAT {
                return Some(latest);
            }
            let committed = latest
                .provider
                .as_ref()
                .map(|provider| (files.header)(&format!("{}/{}", latest.root, provider.header)));
            let first = found(program, index, files.root, FIRST_FORMAT)?;
            let why = match committed {
                Some(Committed::Format(FIRST_FORMAT)) => {
                    "its header has format 1, which leaves it out: `hgl prepare` writes it again"
                }
                Some(Committed::Missing) if first.provider.is_none() => {
                    "it has no header: `hgl prepare` writes one"
                }
                _ => return Some(latest),
            };
            let declared = first.declared.into_iter().zip(&latest.declared);
            let declared = declared.map(|((position, first), (_, latest))| {
                let later = first.is_err() && latest.is_ok();
                (position, if later { Err(why.into()) } else { first })
            });
            Some(Found {
                declared: declared.collect(),
                ..first
            })
        })
        .collect()
}

/// The native declarations of module `index`, as formats up to `format` write
/// them, where it has any.
fn found(program: &Program, index: usize, root: ProviderRoot, format: u32) -> Option<Found> {
    let module = &program.modules[index];
    // A header declares a struct once, so first what each adaptor needs of the
    // structs it may share with another.
    let mut deltas = BTreeSet::new();
    for (position, (declaration, detail)) in
        module.declarations.iter().zip(&module.details).enumerate()
    {
        if native(declaration.kind).is_some()
            && let Ok(written) = written(
                program,
                (index, position),
                declaration,
                detail,
                &BTreeSet::new(),
            )
            && written.format <= format
        {
            deltas.extend(written.deltas);
        }
    }
    let mut includes = BTreeSet::new();
    let mut functions = Vec::new();
    let mut declared = Vec::new();
    let mut kept: Option<String> = None;
    let mut needed = FIRST_FORMAT;
    for (position, (declaration, detail)) in
        module.declarations.iter().zip(&module.details).enumerate()
    {
        let Some(kind) = native(declaration.kind) else {
            continue;
        };
        let place = (index, position);
        let written = written(program, place, declaration, detail, &deltas).and_then(|written| {
            if written.format > format {
                return Err(format!("of format {}", written.format));
            }
            let root = root(declaration.at)?;
            // A provider is one tree's: `hgl prepare` refuses the rest.
            if *kept.get_or_insert_with(|| root.clone()) != root {
                return Err("declared in another tree than the module's first one".into());
            }
            needed = needed.max(written.format);
            includes.extend(written.needed);
            let identifier = identifier(&declaration.name);
            let parts: Vec<&str> = [&*identifier].into_iter().chain(written.member).collect();
            functions.push(Function {
                kind,
                name: declaration.name.clone(),
                at: declaration.at,
                prototype: written.prototype,
                declared: written.declared,
                symbol: symbol(&module.path, &parts),
                defined: parts.join("::"),
                identifier,
            });
            Ok(())
        });
        declared.push((position, written));
    }
    (!declared.is_empty()).then(|| Found {
        module: index,
        root: kept.unwrap_or_default(),
        provider: (!functions.is_empty())
            .then(|| provider(&module.path, needed, &includes, functions)),
        format: needed,
        declared,
    })
}

/// The start of the object-file name of the function `name`, by its parts,
/// of module `path`'s provider: a nested name, each part after its length.
fn symbol(path: &str, name: &[&str]) -> String {
    let namespace = provider_namespace(path);
    let parts = namespace.split("::").chain(name.iter().copied());
    parts.fold("_ZN".to_string(), |symbol, part| {
        format!("{symbol}{}{part}", part.len())
    })
}

/// The provider of each module that declares a native value function or a
/// native adaptor this target can write, in the order of the program's
/// modules. Core's natives are the runtime library's and have none. A native
/// declaration that is not written yet is reported to `diagnostics`.
pub fn providers(program: &Program, diagnostics: &mut Diagnostics) -> Vec<Provider> {
    let mut providers = Vec::new();
    // What is committed is replaced, so all is written, in the latest format.
    let files = ProviderFiles {
        root: &|_| Ok(String::new()),
        header: &|_| Committed::Format(FORMAT),
    };
    for found in find(program, files) {
        for (position, written) in &found.declared {
            let declaration = &program.modules[found.module].declarations[*position];
            if let (Err(why), Some(what)) = (written, native(declaration.kind)) {
                diagnostics.emit(super::unsupported(
                    declaration.at,
                    reasons::with(
                        &reasons::NATIVE_PROVIDER,
                        &[&what, &declaration.name, &bracketed(why)],
                    ),
                ));
            }
        }
        providers.extend(found.provider);
    }
    providers
}

/// `why` after what it is said of, where there is anything to say.
fn bracketed(why: &str) -> String {
    if why.is_empty() {
        String::new()
    } else {
        format!(" ({why})")
    }
}

/// A provider the program's own native functions are called in.
pub(crate) struct Placed {
    /// The directory its paths start from.
    pub(crate) root: String,
    /// The provider.
    pub(crate) provider: Provider,
}

/// What a call of a native function of the program's own is written as.
#[derive(Default)]
pub(crate) struct Natives {
    /// The provider of each module that has one, by the module's position.
    pub(crate) providers: BTreeMap<usize, Placed>,
    /// Why a native declaration has none, by its module and position.
    refused: BTreeMap<(usize, usize), String>,
}

impl Natives {
    /// The native functions of `program`, whose providers are `files`.
    pub(crate) fn of(program: &Program, files: ProviderFiles) -> Self {
        let mut natives = Self::default();
        for found in find(program, files) {
            for (position, written) in found.declared {
                if let Err(why) = written {
                    natives
                        .refused
                        .insert((found.module, position), bracketed(&why));
                }
            }
            if let Some(provider) = found.provider {
                let root = found.root;
                natives
                    .providers
                    .insert(found.module, Placed { root, provider });
            }
        }
        natives
    }

    /// The function a call of declaration `position` of `module` calls,
    /// qualified from the global namespace, or why there is none, as it
    /// follows the function's name.
    pub(crate) fn function(
        &self,
        program: &Program,
        module: usize,
        position: usize,
    ) -> Result<String, &str> {
        if let Some(why) = self.refused.get(&(module, position)) {
            return Err(why);
        }
        if !self.providers.contains_key(&module) {
            return Err("");
        }
        let owner = &program.modules[module];
        Ok(format!(
            "::{}::{}",
            provider_namespace(&owner.path),
            identifier(&owner.declarations[position].name)
        ))
    }
}

/// What a native declaration that needs a provider is called. An
/// implementation part completes a declaration and is not one (NATIVE-2).
fn native(kind: DeclarationKind) -> Option<&'static str> {
    Some(match kind {
        DeclarationKind::NativeFunction(_) => "function",
        DeclarationKind::NativeCandidate(..) => "candidate",
        DeclarationKind::NativeType => "type",
        DeclarationKind::NativeAdaptor => "adaptor",
        _ => return None,
    })
}

/// What the header has for `declaration`, which `place` finds, or why it is
/// not written yet. `deltas` has the structs the header declares with their
/// deltas.
fn written(
    program: &Program,
    place: (usize, usize),
    declaration: &Declaration,
    detail: &Detail,
    deltas: &BTreeSet<(usize, usize)>,
) -> Result<Written, String> {
    let signature = match (declaration.kind, detail) {
        (
            DeclarationKind::NativeFunction(Role::Value) | DeclarationKind::NativeAdaptor,
            Detail::Callable(signature),
        ) => signature,
        (DeclarationKind::NativeFunction(Role::Temporal), _) => return Err("temporal".into()),
        // What is called says enough.
        _ => return Err(String::new()),
    };
    // A provider is one library's, and a test's own native has none.
    if declaration.test_only {
        return Err("declared for tests".into());
    }
    if declaration.kind == DeclarationKind::NativeAdaptor {
        return adaptors::adaptor(program, place, signature, deltas);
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
    let prototype = format!(
        "{result} {}({});",
        identifier(&declaration.name),
        parameters.join(", ")
    );
    Ok(Written {
        declared: vec![format!("{prototype}\n")],
        prototype,
        member: None,
        needed,
        format: FIRST_FORMAT,
        deltas: BTreeSet::new(),
    })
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

/// What the header declares, in the provider's namespace: the value
/// functions, a line each, and then the adaptors' classes, each after the
/// types it is the first to name.
fn declarations(functions: &[Function]) -> String {
    let (values, adaptors): (Vec<_>, Vec<_>) = functions
        .iter()
        .partition(|function| function.identifier == function.defined);
    let mut text: String = values.iter().flat_map(|it| &it.declared).cloned().collect();
    let mut seen = BTreeSet::new();
    for part in adaptors.iter().flat_map(|adaptor| &adaptor.declared) {
        if seen.insert(part) {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(part);
        }
    }
    text
}

/// The files of module `path`'s provider, whose header has the format `format`.
fn provider(
    path: &str,
    format: u32,
    includes: &BTreeSet<&str>,
    functions: Vec<Function>,
) -> Provider {
    let target = crate::TARGET;
    let stem = path.replace('.', "/");
    let header = format!("{stem}.hpp");
    let name = header.rsplit('/').next().unwrap_or(&header);
    let namespace = provider_namespace(path);
    let mut text = format!("{}\n#pragma once\n\n", first_line(format, path));
    for include in includes {
        text.push_str(&format!("#include <{include}>\n"));
    }
    text.push_str(&format!("\nnamespace {namespace}\n{{\n"));
    text.push_str(&declarations(&functions));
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
        namespace,
        functions,
    }
}
