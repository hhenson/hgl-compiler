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
//! of scalars, a nullable of one or a growing list of one, a struct and a
//! native type of its module, which can have generic type parameters that none
//! of these name (`described`); a native type (`natives`); and a native
//! adaptor of the types `adaptors` takes. Every other native declaration is
//! reported, and the rest of its module is written.

mod adaptors;
mod natives;

pub(super) use adaptors::{declared_type, provider_delta};
pub(super) use natives::crosses;

use std::collections::{BTreeMap, BTreeSet};

use hgl_analyser::{Declaration, DeclarationKind, Detail, Program, Role, Scalar, Type};
use hgl_diagnostics::{Diagnostics, Location};
use hgl_lexer::is_identifier;
use hgl_lower::types::fixed_list_size;

use super::names::{identifier, provider_namespace};
use super::reasons;
use super::types::BYTES;

/// The number of the latest format of a header, which its first line gives.
/// What is written for an unchanged declaration changes only with a new
/// number, and a later compiler still accepts a header of an earlier one.
///
/// A header has the first format that writes all it declares. Format 2 is of a
/// module with a native adaptor whose types format 1 has no C++ for, and
/// format 3 of one with a native type, with a native value function that takes
/// or gives a struct, or with an adaptor whose channel carries an id of a
/// client or of a request. Each release that wrote an earlier format left
/// such a declaration out of the header.
///
/// Format 4 is of a module that names `bytes`, which the earlier formats wrote
/// as hgraph's `Bytes`. A header of theirs is still written so, to the byte.
/// Generated code no longer has that type, so what names it there is refused
/// where it is used.
///
/// Format 5 is of a module with a native adaptor that has a buffer pool for an
/// option (TIME-13), which no release before it had a type for.
///
/// Format 6 admits a delta as a value (CSVC-20.7). Earlier headers
/// omitted declarations that needed one.
///
/// Format 7 is of a module with a generic native value function, which is given
/// the description of each type (`described`). Each earlier release left one out.
pub const FORMAT: u32 = 7;

/// The format that gives a native function the descriptions of types.
const DESCRIPTIONS: u32 = 7;

/// The first format that carries a distinct delta as a value.
const DELTA_VALUES: u32 = 6;

/// The format that has an adaptor's option that is a buffer pool.
const BUFFER_POOLS: u32 = 5;

/// The format that has `bytes` as the library's own type.
const LIBRARY_BYTES: u32 = 4;

/// The library's header of `bytes`, and the C++ type and its header that the
/// formats before [`LIBRARY_BYTES`] have for it.
const BYTES_HEADER: &str = "hglrt/bytes.h";
const EARLIER_BYTES: &str = "::hgraph::Bytes";
const EARLIER_BYTES_HEADER: &str = "hgraph/types/primitive_types.h";

/// The format that has native types, structs in a value function, and the ids of
/// a client and of a request in a channel.
const THIRD_FORMAT: u32 = 3;

/// The format that has an adaptor's structured types.
const STRUCTURED: u32 = 2;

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

/// What a provider's author defines for one native declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    /// What the declaration is called: `function`, `type` or `adaptor`.
    pub kind: &'static str,
    /// The declaration's HGL name.
    pub name: String,
    /// Where the name is written.
    pub at: Location,
    /// All the header declares for it, each part the whole of its lines:
    /// the types it names, and then its own prototype, struct or class. Two
    /// declarations that name one type each have its part.
    pub declared: Vec<String>,
    /// The declaration's C++ name in the provider's namespace.
    pub identifier: String,
    /// The C++ functions the author defines for it, in the header's order: a
    /// native value function's own, an adaptor's `make`, or each of a native
    /// type's.
    pub defined: Vec<Defined>,
}

/// One C++ function that a provider's author defines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Defined {
    /// What it is called in the declaration, where that has several: `same`,
    /// or the name of a property.
    pub part: Option<String>,
    /// Its prototype, a line of the header.
    pub prototype: String,
    /// Its C++ name in the provider's namespace: `trim_hgl`, or
    /// `wire_hgl::make`.
    pub name: String,
    /// How its name in an object file starts, by the C++ ABI Linux and
    /// macOS share: `_ZN10hgl_native8demo_hgl2n_8trim_hgl`. What follows
    /// is an `E`, or a `B` and a tag before it, and then its parameters.
    pub symbol: String,
}

/// What the header has for one native declaration.
struct Written {
    /// The functions the author defines for it.
    defined: Vec<Prototype>,
    /// As [`Function::declared`].
    declared: Vec<String>,
    /// The headers its types need.
    needed: BTreeSet<&'static str>,
    /// The first format that has it, whatever that one has for `bytes`.
    format: u32,
    /// The native types of its module that it names, by position.
    natives: BTreeSet<usize>,
    /// The structs that the header has to declare with their deltas for it.
    deltas: BTreeSet<(usize, usize)>,
}

impl Written {
    /// Whether what is declared for it names `bytes`, wherever it stands.
    fn names_bytes(&self) -> bool {
        self.declared.iter().any(|part| part.contains(BYTES))
    }

    /// The same as the formats before [`LIBRARY_BYTES`] have it.
    fn with_earlier_bytes(mut self) -> Self {
        let prototypes = self.defined.iter_mut().map(|it| &mut it.prototype);
        for text in self.declared.iter_mut().chain(prototypes) {
            *text = text.replace(BYTES, EARLIER_BYTES);
        }
        if self.needed.remove(BYTES_HEADER) {
            self.needed.insert(EARLIER_BYTES_HEADER);
        }
        self
    }
}

/// One function of a [`Written`].
struct Prototype {
    /// Its C++ name, where it is a member of the class the declaration names.
    member: Option<String>,
    /// As [`Defined::part`].
    part: Option<String>,
    /// As [`Defined::prototype`].
    prototype: String,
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
    /// The declarations, by position, that the provider declares with hgraph's
    /// `Bytes`, in a format before [`LIBRARY_BYTES`], or that name a native type
    /// it declares so.
    earlier_bytes: BTreeSet<usize>,
}

/// The native declarations of each module but core, whose natives are the
/// runtime library's.
///
/// A committed header of an earlier format is held to that format: a library
/// released with one is not its user's to repair. What only a later format
/// declares is then refused where it is used, and so is what it declares with
/// hgraph's `Bytes`. So it is where there is no header, and format 1 would have
/// none for the module.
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
            let held = match committed {
                Some(Committed::Format(format)) if format < latest.format => format,
                Some(Committed::Missing) => FIRST_FORMAT,
                _ => return Some(latest),
            };
            let first = found(program, index, files.root, held)?;
            let why = match committed {
                Some(Committed::Missing) if first.provider.is_some() => return Some(latest),
                Some(Committed::Missing) => "it has no header: `hgl prepare` writes one".into(),
                _ => format!(
                    "its header has format {held}, which leaves it out: `hgl prepare` writes it \
                     again"
                ),
            };
            let declared = first.declared.into_iter().zip(&latest.declared);
            let declared = declared.map(|((position, declared), (_, latest))| {
                let declared = if declared.is_err() && latest.is_ok() {
                    Err(why.clone())
                } else if first.earlier_bytes.contains(&position) {
                    Err(format!(
                        "its header has format {held}, whose `bytes` is hgraph's: `hgl prepare` \
                         writes it again, and its C++ then has `{BYTES}`"
                    ))
                } else {
                    declared
                };
                (position, declared)
            });
            let declared = declared.collect();
            Some(Found { declared, ..first })
        })
        .collect()
}

/// The native declarations of module `index`, as formats up to `format` write
/// them, where it has any.
fn found(program: &Program, index: usize, root: ProviderRoot, format: u32) -> Option<Found> {
    let module = &program.modules[index];
    // A function names the native types of its module that the header has.
    let types: BTreeMap<usize, String> = module
        .declarations
        .iter()
        .zip(&module.details)
        .enumerate()
        .filter(|(_, (declaration, _))| declaration.kind == DeclarationKind::NativeType)
        .filter_map(|(position, (declaration, detail))| {
            let shared = Shared::default();
            let written = written(program, (index, position), declaration, detail, &shared).ok()?;
            // Nothing in a header names a type that its format leaves out.
            (written.format <= format).then_some(())?;
            Some((position, root(declaration.at).ok()?))
        })
        .collect();
    let mut shared = Shared {
        types,
        root: None,
        deltas: BTreeSet::new(),
    };
    // NATIVE-7: collect shared struct deltas before declaring any struct.
    // A function naming a native type needs its provider root in both passes.
    let mut deltas = BTreeSet::new();
    for (position, (declaration, detail)) in
        module.declarations.iter().zip(&module.details).enumerate()
    {
        if native(declaration.kind).is_none() {
            continue;
        }
        let Ok(directory) = root(declaration.at) else {
            continue;
        };
        shared.root = Some(directory);
        if let Ok(written) = written(program, (index, position), declaration, detail, &shared)
            && written.format <= format
        {
            deltas.extend(written.deltas);
        }
    }
    shared.deltas = deltas;
    let mut includes = BTreeSet::new();
    let mut functions = Vec::new();
    let mut declared = Vec::new();
    let mut kept: Option<String> = None;
    let mut needed = FIRST_FORMAT;
    // Those written with hgraph's `Bytes`, and the native types each one names.
    let mut earlier_bytes = BTreeSet::new();
    let mut natives = Vec::new();
    for (position, (declaration, detail)) in
        module.declarations.iter().zip(&module.details).enumerate()
    {
        let Some(kind) = native(declaration.kind) else {
            continue;
        };
        let place = (index, position);
        // Why a tree has no provider at all comes before what this one lacks.
        // A provider is one tree's, and so is what a function of it names.
        let written = root(declaration.at).map_err(String::from).and_then(|root| {
            shared.root = Some(root.clone());
            let written = written(program, place, declaration, detail, &shared)?;
            if written.format > format {
                return Err(format!("of format {}", written.format));
            }
            // A provider is one tree's: `hgl prepare` refuses the rest.
            if *kept.get_or_insert_with(|| root.clone()) != root {
                return Err("declared in another tree than the module's first one".into());
            }
            needed = needed.max(written.format);
            natives.push((position, written.natives.clone()));
            let written = if !written.names_bytes() {
                written
            } else if format < LIBRARY_BYTES {
                earlier_bytes.insert(position);
                written.with_earlier_bytes()
            } else {
                needed = needed.max(LIBRARY_BYTES);
                written
            };
            includes.extend(written.needed);
            let identifier = identifier(&declaration.name);
            let defined = written.defined.into_iter().map(|function| {
                let member = function.member.as_deref();
                let parts: Vec<&str> = [&*identifier].into_iter().chain(member).collect();
                Defined {
                    symbol: symbol(&module.path, &parts),
                    name: parts.join("::"),
                    part: function.part,
                    prototype: function.prototype,
                }
            });
            functions.push(Function {
                kind,
                name: declaration.name.clone(),
                at: declaration.at,
                declared: written.declared,
                defined: defined.collect(),
                identifier,
            });
            Ok(())
        });
        declared.push((position, written));
    }
    // Generated code reads each property of a native type, `bytes` or not.
    let of_a_type = natives
        .into_iter()
        .filter(|(_, named)| !named.is_disjoint(&earlier_bytes))
        .map(|(position, _)| position)
        .collect::<Vec<_>>();
    earlier_bytes.extend(of_a_type);
    (!declared.is_empty()).then(|| Found {
        module: index,
        root: kept.unwrap_or_default(),
        provider: (!functions.is_empty())
            .then(|| provider(&module.path, needed, &includes, functions)),
        format: needed,
        declared,
        earlier_bytes,
    })
}

/// What the declarations of one module's header share.
#[derive(Default)]
struct Shared {
    /// The module's native types that can be written, by position, with the
    /// directory each one's provider is kept in.
    types: BTreeMap<usize, String>,
    /// The directory of the declaration being written.
    root: Option<String>,
    /// The structs the header declares with their deltas.
    deltas: BTreeSet<(usize, usize)>,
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

/// The provider of each module that declares a native value function, type or
/// adaptor this target can write, in the order of the program's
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
                diagnostics.emit(
                    reasons::with(
                        &reasons::NATIVE_PROVIDER,
                        &[&what, &declaration.name, &bracketed(why)],
                    )
                    .report(declaration.at),
                );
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
        match self.refusal(module, position) {
            Some(why) => Err(why),
            None => Ok(declared_type(program, module, (module, position))),
        }
    }

    /// Why the native declaration `position` of `module` has no provider,
    /// where it has none, as it follows the declaration's name.
    pub(crate) fn refusal(&self, module: usize, position: usize) -> Option<&str> {
        let refused = self.refused.get(&(module, position));
        refused
            .map(String::as_str)
            .or_else(|| (!self.providers.contains_key(&module)).then_some(""))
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
/// not written yet.
fn written(
    program: &Program,
    place: (usize, usize),
    declaration: &Declaration,
    detail: &Detail,
    shared: &Shared,
) -> Result<Written, String> {
    match (declaration.kind, detail) {
        // A provider is one library's, and a test's own native has none.
        (
            DeclarationKind::NativeFunction(Role::Value)
            | DeclarationKind::NativeType
            | DeclarationKind::NativeAdaptor,
            _,
        ) if declaration.test_only => Err("declared for tests".into()),
        (DeclarationKind::NativeFunction(Role::Value), Detail::Callable(signature)) => {
            natives::function(program, place, signature, shared)
        }
        (DeclarationKind::NativeType, Detail::Native(read)) => {
            natives::native_type(program, place, read, shared)
        }
        (DeclarationKind::NativeAdaptor, Detail::Callable(signature)) => {
            adaptors::adaptor(program, place, signature, &shared.deltas)
        }
        (DeclarationKind::NativeFunction(Role::Temporal), _) => Err("temporal".into()),
        // What is called says enough.
        _ => Err(String::new()),
    }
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
        Scalar::I64 | Scalar::F64 | Scalar::Bool | Scalar::Str => "hgraph/types/primitive_types.h",
        Scalar::Bytes => BYTES_HEADER,
        Scalar::Date | Scalar::Time | Scalar::Datetime | Scalar::Duration => {
            "hgraph/util/date_time.h"
        }
        _ => return None,
    };
    Some(form.into_iter().chain([declared]).collect())
}

/// What the header declares, in the provider's namespace: the native types
/// and what the value functions name, the value functions, a line each, and
/// then the adaptors' classes, each after the types it is the first to name.
fn declarations(functions: &[Function]) -> String {
    let of = |kind: &'static str| functions.iter().filter(move |it| it.kind == kind);
    let mut text = String::new();
    let mut seen = BTreeSet::new();
    let mut part = |text: &mut String, part: &String| {
        if seen.insert(part.clone()) {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(part);
        }
    };
    let types = of("type").flat_map(|it| &it.declared);
    // The last part of a function is its own line.
    let named = of("function").flat_map(|it| it.declared.iter().rev().skip(1).rev());
    for declared in types.chain(named) {
        part(&mut text, declared);
    }
    let values: String = of("function")
        .filter_map(|it| it.declared.last())
        .map(String::as_str)
        .collect();
    if !text.is_empty() && !values.is_empty() {
        text.push('\n');
    }
    text.push_str(&values);
    for declared in of("adaptor").flat_map(|it| &it.declared) {
        part(&mut text, declared);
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
