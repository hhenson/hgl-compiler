//! Writes what a provider's header declares for a native adaptor (SVC-30,
//! core's CSVC-9): the class its author derives from, and the structs and
//! enums that class names. A child of `provider`, which writes the file.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `native adaptor wire{host: str} serves lines` | `struct wire_hgl`, abstract, with `start`, `stop` and the one function the author defines, `make` |
//! | Its options | `wire_hgl::options`, a field for each in declared order |
//! | An option of the type `BufferPool` or `BufferPool?` (TIME-13) | `::hglrt::BufferPool`: the pool given, or the run's own |
//! | The channel's result type R | `wire_hgl::connector`, `hglrt::connector<D>` with D the C++ type of `delta<R>`; `hglrt::link` where it has none |
//! | The channel's parameter of type S or `atomic<S>` | `on_input(const S&)` |
//! | A struct or an enum one of them names | A plain struct, or an `enum class`, of the header's own |
//! | `delta<S>` of such a struct (TYPE-16) | `S_hgl::delta`, declared in the struct: an optional of each field's delta, and `removed`, the names of the fields that lost their value |
//!
//! The header cannot include generated code, which does not exist when the
//! author commits it. So it declares the types itself, and the generated
//! call converts at the boundary. Each is named in full: a field may have
//! the name of its own type, which C++ then no longer finds by it.
//!
//! `requestor_id` and `request_id`, the parts of a request's key (CSVC-6), are
//! the library's own types on both sides, so nothing converts them.
//!
//! The types [`first_sent`] and [`first_received`] admit are of format 1. A
//! class carrying a delta value needs format 6. Otherwise one with a pool
//! for an option makes its header one of format 5. Another
//! that names an id makes its header one of format 3, and one that names
//! any other type one of format 2.

use std::collections::BTreeSet;

use hgl_analyser::written::WrittenView;
use hgl_analyser::{ConstantValue, Detail, NamedKind, Program, Signature, Type, adaptor_channel};
use hgl_lower::types::{fixed_list_size, inherited};

use super::super::composites::indirect_payload;
use super::super::endpoints::pool;
use super::super::keyed::id;
use super::super::names::{identifier, provider_namespace};
use super::super::types::cpp_type;
use super::{BUFFER_POOLS, FIRST_FORMAT, Prototype, STRUCTURED, THIRD_FORMAT, Written, headers};

/// The library's header of sets, dictionaries and deltas.
const COLLECTIONS: &str = "hglrt/collections.h";

/// The library's header of a buffer pool (TIME-13).
const BUFFER_POOL: &str = "hglrt/buffer_pool.h";

/// The library's header of the ids of a client and of a request (CSVC-23).
const SERVICE_IDS: &str = "hglrt/service_ids.h";

/// The class of native adaptor `position` of `module`, whose options are
/// those of `signature`, or why it is not written yet. `deltas` has each
/// struct that is declared with its delta: a header declares a struct once,
/// for every adaptor that names it.
pub(super) fn adaptor(
    program: &Program,
    (module, position): (usize, usize),
    signature: &Signature,
    deltas: &BTreeSet<(usize, usize)>,
) -> Result<Written, String> {
    if !signature.generics.is_empty() {
        return Err("generic".into());
    }
    // One that serves no channel is a rejected program's.
    let channel = adaptor_channel(program, module, position).ok_or("no channel")?;
    let needed = BTreeSet::from(["hglrt/connector.h", "memory"]);
    let mut types = Types::new(program, module, deltas, needed);
    let mut options = String::new();
    // The rest, `path` among them, are the connector's (SVC-20, SVC-44).
    for option in signature.parameters.iter().filter(|it| !it.unwritten()) {
        if option.pack.is_some() {
            return Err(format!("a pack, `{}`", option.name));
        }
        let ty = types.option(&option.ty).ok_or_else(|| of(&option.ty))?;
        options.push_str(&format!("        {ty} {};\n", identifier(&option.name)));
    }
    let connector = match &channel.result {
        Some(ty) => {
            let delta = types.change(ty)?;
            format!("::hglrt::connector<{delta}>")
        }
        None => "::hglrt::link".to_string(),
    };
    let input = match &channel.sent {
        Some(ty) => {
            let taken = types.whole(ty)?;
            format!("    virtual void on_input(const {taken}& value) = 0;\n")
        }
        None => String::new(),
    };
    let first = channel.result.iter().all(|ty| first_received(program, ty))
        && channel.sent.iter().all(|ty| first_sent(program, ty));
    let name = identifier(&program.modules[module].declarations[position].name);
    let prototype =
        format!("static ::std::unique_ptr<{name}> make(const options& given, connector& out);");
    let mut declared = types.declared;
    declared.push(format!(
        "struct {name}\n{{\n    struct options\n    {{\n{options}    }};\n    \
         using connector = {connector};\n\n    \
         /// The one function the author defines.\n    {prototype}\n\n    \
         virtual ~{name}() = default;\n    \
         virtual void start() = 0;\n    virtual void stop() = 0;\n{input}}};\n"
    ));
    Ok(Written {
        defined: vec![Prototype {
            member: Some("make".into()),
            part: None,
            prototype,
        }],
        declared,
        format: if types.delta_values {
            super::DELTA_VALUES
        } else if types.needed.contains(BUFFER_POOL) {
            BUFFER_POOLS
        } else if types.needed.contains(SERVICE_IDS) {
            THIRD_FORMAT
        } else if first {
            FIRST_FORMAT
        } else {
            STRUCTURED
        },
        needed: types.needed,
        natives: BTreeSet::new(),
        deltas: types.changed,
    })
}

/// Whether a parameter of type `ty` is one of format 1: a scalar or an enum, a
/// nullable of one or a growing list of one, a struct of those, and an
/// `atomic` of any. This never changes: a header of format 1 is held to it.
fn first_sent(program: &Program, ty: &Type) -> bool {
    match ty {
        Type::Atomic(value) => first_whole(program, value),
        other => first_whole(program, other),
    }
}

/// Whether a result of type `ty` is one of format 1: a scalar, an enum, a
/// `result<T, error>` of either or of a nullable of either, and an `atomic<V>`
/// of what a parameter may be, V not nullable. This never changes either.
fn first_received(program: &Program, ty: &Type) -> bool {
    match ty {
        Type::Atomic(value) => !matches!(**value, Type::Nullable(_)) && first_whole(program, value),
        Type::Result { value, .. } => match &**value {
            Type::Nullable(inner) => single(inner),
            other => single(other),
        },
        other => single(other),
    }
}

/// Whether a value of `ty` is one [`first_field`] admits, or a struct of those.
fn first_whole(program: &Program, ty: &Type) -> bool {
    match ty {
        Type::Named {
            module,
            declaration,
            kind: NamedKind::Struct,
            ..
        } => match &program.modules[*module].details[*declaration] {
            Detail::Struct(read) => read.members.iter().all(|member| first_field(&member.ty)),
            _ => false,
        },
        other => first_field(other),
    }
}

/// Whether `ty` is a scalar or an enum, a nullable of one or a growing list
/// of one.
fn first_field(ty: &Type) -> bool {
    match ty {
        Type::Nullable(inner) => single(inner),
        Type::List { element, size } => fixed_list_size(size.as_ref()).is_none() && single(element),
        other => single(other),
    }
}

/// Whether `ty` is a scalar or an enum.
fn single(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Scalar(_)
            | Type::Named {
                kind: NamedKind::Enum,
                ..
            }
    )
}

/// What is said of a type no provider is given yet.
pub(super) fn of(ty: &Type) -> String {
    format!("a value of `{ty}`")
}

/// What is said of a type whose delta no provider offers yet.
fn delta_of(ty: &Type) -> String {
    format!("the delta of `{ty}`")
}

/// `why` as it is said of the struct that `whose` names, where it is of the
/// whole of its field `name`, of type `ty`. Any other names what it is of.
fn in_field(whose: &str, name: &str, ty: &Type, why: String) -> String {
    if why == of(ty) || why == delta_of(ty) {
        format!("{whose}, whose `{name}` is `{ty}`")
    } else {
        why
    }
}

/// Whether a value of `ty` is published whole and the library takes its C++
/// type for one that is (`hglrt::delta_t`). It does not for an atomic of a
/// collection, which C++ holds as the collection, and it takes a plain struct
/// of the header's own for one, though that has a delta.
fn published_whole(program: &Program, ty: &Type) -> bool {
    match ty {
        Type::Atomic(value) => {
            published_whole(program, value)
                || matches!(
                    &**value,
                    Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    }
                )
        }
        other => single(other) || id(program, other) || matches!(other, Type::Result { .. }),
    }
}

/// The C++ of the types a provider's declaration names. Each method gives the C++
/// type, or says what part of it is not written yet.
pub(super) struct Types<'a> {
    program: &'a Program,
    /// The module whose header is written.
    module: usize,
    /// The structs that are declared with their deltas.
    deltas: &'a BTreeSet<(usize, usize)>,
    /// The headers what is written needs.
    pub(super) needed: BTreeSet<&'static str>,
    /// The declaration of each struct and enum named, each once and after
    /// those it names itself.
    pub(super) declared: Vec<String>,
    /// Whether a `result` is named. `hglrt/connector.h` has its definition for
    /// an adaptor, whose includes stay as its format has them.
    pub(super) results: bool,
    /// Whether the declaration carries a delta as a value (format 6).
    pub(super) delta_values: bool,
    /// The structs among them. One is named by each field of its type, and is
    /// read once.
    complete: BTreeSet<(usize, usize)>,
    /// The structs whose deltas the adaptor offers, at any depth.
    pub(super) changed: BTreeSet<(usize, usize)>,
}

impl<'a> Types<'a> {
    /// The types of a declaration of `module`, which needs `needed` whatever
    /// it names. `deltas` has the structs that are declared with their deltas.
    pub(super) fn new(
        program: &'a Program,
        module: usize,
        deltas: &'a BTreeSet<(usize, usize)>,
        needed: BTreeSet<&'static str>,
    ) -> Self {
        Self {
            program,
            module,
            deltas,
            needed,
            declared: Vec::new(),
            results: false,
            delta_values: false,
            complete: BTreeSet::new(),
            changed: BTreeSet::new(),
        }
    }

    /// The type of an option: a scalar, a nullable of one, or a buffer pool.
    /// One of the type `BufferPool?` is a pool too: the generated code gives
    /// the run's own for a null (TIME-13).
    fn option(&mut self, ty: &Type) -> Option<String> {
        let scalar = match ty {
            Type::Nullable(inner) => inner,
            other => other,
        };
        if pool(self.program, scalar) {
            self.needed.insert(BUFFER_POOL);
            return cpp_type(self.program, scalar);
        }
        matches!(scalar, Type::Scalar(_)).then(|| self.known(ty))?
    }

    /// The C++ type of a whole value of `ty`: what `on_input` is given for a
    /// parameter of that type. An `atomic<V>` is given as its V.
    pub(super) fn whole(&mut self, ty: &Type) -> Result<String, String> {
        Ok(match ty {
            Type::Scalar(_) => self.known(ty).ok_or_else(|| of(ty))?,
            Type::Named {
                module,
                declaration,
                kind: NamedKind::Enum,
                ..
            } => self
                .enumeration((*module, *declaration))
                .ok_or_else(|| of(ty))?,
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } => self.structure(ty)?,
            // CSVC-6, CSVC-23: the library's own type, which nothing converts.
            Type::Named { .. } if id(self.program, ty) => {
                self.needed.insert(SERVICE_IDS);
                cpp_type(self.program, ty).ok_or_else(|| of(ty))?
            }
            Type::Atomic(value) => self.whole(value)?,
            // CSVC-20.7, TYPE-16a: the value is already a change.
            Type::Delta(inner) => {
                self.delta_values = true;
                self.change(inner)?
            }
            // SVC-41, TYPE-11: a window inside a delta argument has a
            // list of samples as its value type and publishes one sample.
            Type::RollingWindow { value, .. } => {
                self.needed.insert("hglrt/values.h");
                format!("::hglrt::list<{}>", self.whole(value)?)
            }
            Type::Nullable(inner) => {
                let inner = self.whole(inner)?;
                self.needed.insert("optional");
                format!("::std::optional<{inner}>")
            }
            Type::Result { value, error } if **error == Type::Error => {
                self.results = true;
                format!("::hglrt::result<{}>", self.whole(value)?)
            }
            Type::List { element, size } => {
                let size = fixed_list_size(size.as_ref()).map(|size| &size.value);
                let element = self.whole(element)?;
                match size {
                    None => {
                        self.needed.insert("hglrt/values.h");
                        format!("::hglrt::list<{element}>")
                    }
                    Some(ConstantValue::Int(count)) if *count >= 0 => {
                        self.needed.insert("array");
                        format!("::std::array<{element}, {count}>")
                    }
                    Some(_) => return Err(of(ty)),
                }
            }
            Type::Set(element) => format!("::hglrt::set<{}>", self.key(ty, element)?),
            Type::Dict { key, value } => {
                let key = self.key(ty, key)?;
                format!("::hglrt::dict<{key}, {}>", self.whole(value)?)
            }
            Type::Tuple(positions) => {
                self.needed.insert("tuple");
                let positions: Result<Vec<_>, _> = positions
                    .iter()
                    .map(|position| self.whole(position))
                    .collect();
                format!("::std::tuple<{}>", positions?.join(", "))
            }
            _ => return Err(of(ty)),
        })
    }

    /// The C++ type of a key of type `key` of `ty`, a set or a dictionary.
    fn key(&mut self, ty: &Type, key: &Type) -> Result<String, String> {
        if !single(key) {
            return Err(format!("{}, whose key is `{key}`", of(ty)));
        }
        self.needed.insert(COLLECTIONS);
        self.whole(key)
    }

    /// The C++ type of `delta<R>` for the result type R, `ty` (SVC-30 item 5,
    /// TYPE-16), or for a part of one.
    fn change(&mut self, ty: &Type) -> Result<String, String> {
        Ok(match ty {
            Type::RollingWindow { .. } => self.whole(&Type::delta(ty.clone()))?,
            // TYPE-16b: the one atomic whose delta is not its value.
            Type::Atomic(value) if let Type::Nullable(payload) = &**value => {
                let whole = self.whole(payload)?;
                let member = Type::Atomic(payload.clone());
                self.library("nullable_delta", &whole, &member, &whole)
            }
            // The `?` marks a field that may be left out, and is no part of
            // what an atomic publishes.
            Type::Nullable(value)
                if matches!(**value, Type::Atomic(_) | Type::RollingWindow { .. }) =>
            {
                self.change(value)?
            }
            Type::Nullable(payload) => {
                let (whole, delta) = (self.whole(payload)?, self.change(payload)?);
                self.library("nullable_delta", &whole, payload, &delta)
            }
            Type::Set(element) => format!("::hglrt::set_delta<{}>", self.key(ty, element)?),
            Type::Dict { key, value } => {
                let key = self.key(ty, key)?;
                let (whole, delta) = (self.whole(value)?, self.change(value)?);
                self.library("dict_delta", &format!("{key}, {whole}"), value, &delta)
            }
            Type::List { element, .. } => {
                let (whole, delta) = (self.whole(ty)?, self.change(element)?);
                self.library("list_delta", &whole, element, &delta)
            }
            Type::Named {
                module,
                declaration,
                kind: NamedKind::Struct,
                ..
            } => {
                let name = self.structure(ty)?;
                if self.changed.insert((*module, *declaration)) {
                    self.properties(ty)?;
                }
                format!("{name}::delta")
            }
            Type::Tuple(_) => return Err(delta_of(ty)),
            other => self.whole(other)?,
        })
    }

    /// The library's delta `name` of `of`, whose member is of type `member`
    /// and has the delta `delta`, which is written where it is not the one the
    /// library takes for the member's C++ type.
    fn library(&mut self, name: &str, of: &str, member: &Type, delta: &str) -> String {
        self.needed.insert(COLLECTIONS);
        if published_whole(self.program, member) {
            format!("::hglrt::{name}<{of}>")
        } else {
            format!("::hglrt::{name}<{of}, {delta}>")
        }
    }

    /// A type a native value function is given too.
    fn known(&mut self, ty: &Type) -> Option<String> {
        self.needed.extend(headers(ty)?);
        cpp_type(self.program, ty)
    }

    /// Enum `of`, declared with its members in order. Their numbers (TYPE-7)
    /// are no part of a value, and stay the generated code's.
    fn enumeration(&mut self, of: (usize, usize)) -> Option<String> {
        let Detail::Enum(read) = &self.program.modules[of.0].details[of.1] else {
            return None;
        };
        let members: String = read
            .members
            .iter()
            .map(|member| format!("    {},\n", identifier(&member.name)))
            .collect();
        Some(self.declare(of, "enum class", &members))
    }

    /// The struct `ty`, declared with every field it has, its parents'
    /// first, and its delta where one is offered, or why it is not written.
    fn structure(&mut self, ty: &Type) -> Result<String, String> {
        let program = self.program;
        let Type::Named {
            module,
            declaration,
            arguments,
            ..
        } = ty
        else {
            return Err(of(ty));
        };
        let id = (*module, *declaration);
        if arguments.is_empty() && self.complete.contains(&id) {
            return Ok(declared_type(program, self.module, id));
        }
        let owner = &program.modules[*module];
        let Detail::Struct(read) = &owner.details[*declaration] else {
            return Err(of(ty));
        };
        if !arguments.is_empty() || !read.generics.is_empty() {
            return Err(format!("{}, which is generic", of(ty)));
        }
        // TYPE-3: a value of one may have fields it does not declare.
        if owner.declarations[*declaration]
            .written(program)
            .abstract_struct
            || inherited(program, *module, *declaration)
        {
            return Err(format!("{}, which is abstract", of(ty)));
        }
        if indirect_payload(program, ty) {
            return Err(format!("{}, which holds itself", of(ty)));
        }
        let mut fields = String::new();
        for member in &read.members {
            let written = self
                .whole(&member.ty)
                .map_err(|why| in_field(&of(ty), &member.name, &member.ty, why))?;
            fields.push_str(&format!("    {written} {};\n", identifier(&member.name)));
        }
        if self.deltas.contains(&id) {
            let properties = self.properties(ty)?;
            fields.push_str(&format!(
                "\n    struct delta\n    {{\n{properties}    }};\n"
            ));
        }
        self.complete.insert(id);
        Ok(self.declare(id, "struct", &fields))
    }

    /// The members of the delta of the struct `ty` (TYPE-16, TYPE-16i): for
    /// each field its delta, or nothing where it did not change, and the names
    /// of the fields that lost their value. Each is empty unless it is given,
    /// so an author names only what changes.
    fn properties(&mut self, ty: &Type) -> Result<String, String> {
        let program = self.program;
        let Type::Named {
            module,
            declaration,
            ..
        } = ty
        else {
            return Err(of(ty));
        };
        let Detail::Struct(read) = &program.modules[*module].details[*declaration] else {
            return Err(of(ty));
        };
        let mut properties = String::new();
        for member in &read.members {
            let delta = self
                .change(&member.ty)
                .map_err(|why| in_field(&delta_of(ty), &member.name, &member.ty, why))?;
            properties.push_str(&format!(
                "        ::std::optional<{delta}> {}{{}};\n",
                identifier(&member.name)
            ));
        }
        self.needed
            .extend([COLLECTIONS, "hgraph/types/primitive_types.h", "optional"]);
        // Every HGL name ends in `_hgl`, so a field `removed` is another.
        properties.push_str("        ::hglrt::set<::hgraph::Str> removed{};\n");
        Ok(properties)
    }

    /// Declares type `of`, whose C++ has `body` between its braces, where it
    /// is not yet, and gives its name.
    ///
    /// One of another module is in a namespace of that module's inside the
    /// provider's: two modules may each have an `Order`, and a function of
    /// this one be called so. The target's own `m_` and `t_` keep it from
    /// every HGL name.
    fn declare(&mut self, of: (usize, usize), what: &str, body: &str) -> String {
        let owner = &self.program.modules[of.0];
        let name = identifier(&owner.declarations[of.1].name);
        let mut text = format!("{what} {name}\n{{\n{body}}};\n");
        if let Some(inner) = inner_namespace(self.program, self.module, of.0) {
            text = format!("namespace {inner}\n{{\n{text}}}\n");
        }
        if !self.declared.contains(&text) {
            self.declared.push(text);
        }
        declared_type(self.program, self.module, of)
    }
}

/// The target of a delta conversion on the way to the provider (CSVC-20.7).
/// Reuse the header's spelling, including any explicit member delta types.
pub(in crate::emit) fn provider_delta(
    program: &Program,
    module: usize,
    ty: &Type,
) -> Option<String> {
    Types::new(program, module, &BTreeSet::new(), BTreeSet::new())
        .change(ty)
        .ok()
}

/// The namespace inside the provider of `module` that has the types of the
/// module `owner`: `None` for its own.
fn inner_namespace(program: &Program, module: usize, owner: usize) -> Option<String> {
    let path = program.modules[owner].path.split('.');
    let path: Vec<String> = path.map(identifier).collect();
    (owner != module).then(|| format!("m_::{}::t_", path.join("::")))
}

/// The C++ name, qualified from the global namespace, of the declaration
/// `of` as the header of the provider of `module` declares it.
pub(in crate::emit) fn declared_type(
    program: &Program,
    module: usize,
    of: (usize, usize),
) -> String {
    let name = identifier(&program.modules[of.0].declarations[of.1].name);
    let provider = provider_namespace(&program.modules[module].path);
    match inner_namespace(program, module, of.0) {
        Some(inner) => format!("::{provider}::{inner}::{name}"),
        None => format!("::{provider}::{name}"),
    }
}
