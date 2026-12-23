//! Writes what a provider's header declares for a native adaptor (SVC-30,
//! core's CSVC-9): the class its author derives from, and the structs and
//! enums that class names. A child of `provider`, which writes the file.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `native adaptor wire{host: str} serves lines` | `struct wire_hgl`, abstract, with `start`, `stop` and the one function the author defines, `make` |
//! | Its options | `wire_hgl::options`, a field for each in declared order |
//! | The channel's result type R | `wire_hgl::connector`, `hglrt::connector<D>` with D the C++ type of `delta<R>`; `hglrt::link` where it has none |
//! | The channel's parameter of type S or `atomic<S>` | `on_input(const S&)` |
//! | A struct or an enum one of them names | A plain struct, or an `enum class`, of the header's own |
//!
//! The header cannot include generated code, which does not exist when the
//! author commits it. So it declares the types itself, and the generated
//! call converts at the boundary. Each is named in full: a field may have
//! the name of its own type, which C++ then no longer finds by it.

use std::collections::BTreeSet;

use hgl_analyser::{Detail, NamedKind, Program, Signature, Type, adaptor_channel};
use hgl_lower::types::{fixed_list_size, inherited};

use super::super::names::{identifier, provider_namespace};
use super::super::types::cpp_type;
use super::{Written, headers};

/// The class of native adaptor `position` of `module`, whose options are
/// those of `signature`, or why it is not written yet.
pub(super) fn adaptor(
    program: &Program,
    (module, position): (usize, usize),
    signature: &Signature,
) -> Result<Written, String> {
    if !signature.generics.is_empty() {
        return Err("generic".into());
    }
    // One that serves no channel is a rejected program's.
    let channel = adaptor_channel(program, module, position).ok_or("no channel")?;
    let mut types = Types {
        program,
        module,
        needed: BTreeSet::from(["hglrt/connector.h", "memory"]),
        declared: Vec::new(),
    };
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
            let delta = types.received(ty)?.ok_or_else(|| of(ty))?;
            format!("::hglrt::connector<{delta}>")
        }
        None => "::hglrt::link".to_string(),
    };
    let input = match &channel.sent {
        Some(ty) => {
            let taken = types.sent(ty)?.ok_or_else(|| of(ty))?;
            format!("    virtual void on_input(const {taken}& value) = 0;\n")
        }
        None => String::new(),
    };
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
        prototype,
        member: Some("make"),
        declared,
        needed: types.needed,
    })
}

/// What is said of a type no provider is given yet.
fn of(ty: &Type) -> String {
    format!("a value of `{ty}`")
}

/// The C++ of the types an adaptor's class names. Each method gives the C++
/// type, `None` for one not written yet, and an error where a part of the
/// type is what is not written.
struct Types<'a> {
    program: &'a Program,
    /// The module whose header is written.
    module: usize,
    /// The headers what is written needs.
    needed: BTreeSet<&'static str>,
    /// The declaration of each struct and enum named, each once and after
    /// those it names itself.
    declared: Vec<String>,
}

impl Types<'_> {
    /// The type of an option: a scalar or a nullable of one.
    fn option(&mut self, ty: &Type) -> Option<String> {
        let scalar = match ty {
            Type::Nullable(inner) => inner,
            other => other,
        };
        matches!(scalar, Type::Scalar(_)).then(|| self.known(ty))?
    }

    /// The type `on_input` is given for a parameter of type `ty`, an
    /// `atomic<V>` as its V.
    fn sent(&mut self, ty: &Type) -> Result<Option<String>, String> {
        match ty {
            Type::Atomic(value) => self.whole(value),
            other => self.whole(other),
        }
    }

    /// The C++ type of `delta<R>` for the result type R, `ty`, where that
    /// delta is a value of R (SVC-30 item 5). A nullable's is a type of its
    /// own (TYPE-16b), and so is a list's or a struct's that is not atomic.
    fn received(&mut self, ty: &Type) -> Result<Option<String>, String> {
        Ok(match ty {
            Type::Atomic(value) if !matches!(**value, Type::Nullable(_)) => self.whole(value)?,
            Type::Result { value, error } if **error == Type::Error => {
                let value = match &**value {
                    Type::Nullable(inner) => self.nullable(inner),
                    other => self.single(other),
                };
                value.map(|value| format!("::hglrt::result<{value}>"))
            }
            other => self.single(other),
        })
    }

    /// A value that crosses whole: one [`Self::field`] writes, or a struct
    /// of those.
    fn whole(&mut self, ty: &Type) -> Result<Option<String>, String> {
        match ty {
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } => self.structure(ty).map(Some),
            other => Ok(self.field(other)),
        }
    }

    /// A scalar or an enum, a nullable of one or a growing list of one.
    fn field(&mut self, ty: &Type) -> Option<String> {
        match ty {
            Type::Nullable(inner) => self.nullable(inner),
            Type::List { element, size } if fixed_list_size(size.as_ref()).is_none() => {
                let element = self.single(element)?;
                self.needed.insert("hglrt/values.h");
                Some(format!("::hglrt::list<{element}>"))
            }
            other => self.single(other),
        }
    }

    /// A nullable of `inner`, a scalar or an enum.
    fn nullable(&mut self, inner: &Type) -> Option<String> {
        let inner = self.single(inner)?;
        self.needed.insert("optional");
        Some(format!("::std::optional<{inner}>"))
    }

    /// A scalar or an enum.
    fn single(&mut self, ty: &Type) -> Option<String> {
        match ty {
            Type::Scalar(_) => self.known(ty),
            Type::Named {
                module,
                declaration,
                kind: NamedKind::Enum,
                ..
            } => self.enumeration((*module, *declaration)),
            _ => None,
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
    /// first, or why it is not written.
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
        let mut fields = String::new();
        for member in &read.members {
            let written = self
                .field(&member.ty)
                .ok_or_else(|| format!("{}, whose `{}` is `{}`", of(ty), member.name, member.ty))?;
            fields.push_str(&format!("    {written} {};\n", identifier(&member.name)));
        }
        Ok(self.declare((*module, *declaration), "struct", &fields))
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

/// The namespace inside the provider of `module` that has the types of the
/// module `owner`: `None` for its own.
fn inner_namespace(program: &Program, module: usize, owner: usize) -> Option<String> {
    let path = program.modules[owner].path.split('.');
    let path: Vec<String> = path.map(identifier).collect();
    (owner != module).then(|| format!("m_::{}::t_", path.join("::")))
}

/// The C++ name, qualified from the global namespace, of the struct or enum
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
