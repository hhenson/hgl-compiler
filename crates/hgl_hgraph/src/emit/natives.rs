//! Writes the native types of the program's modules, and the calls of a
//! provider's functions that take or give one or a struct (NATIVE-6,
//! NATIVE-7). Part of the transpiler, the last stage. What a provider's
//! header has is `provider`'s; this is the generated code on its other side.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `native type Wire`, a type | The provider's own, `::hgl_native::demo_hgl::wires_hgl::n_::Wire_hgl`, which nothing converts |
//! | The same, in the types header of its module | The provider's header, and what hgraph and the library ask of a value: `hglrt::value_form`, `std::hash` and `hgraph::scalar_descriptor` |
//! | `wire.peer` (NATIVE-6) | `p_::Wire_hgl::peer_hgl(wire)` in the module's namespace, which calls the provider's function of the property and converts the struct it gives |
//! | `native const fn wire(...) -> Wire`, or one that takes or gives a struct | `wire_hgl(...)` in the module's namespace, which calls the provider's, converts each struct, and fails where a native value given is empty |
//!
//! Any other native value function is called in its provider (`calls`).

use hgl_analyser::{Argument, DeclarationKind, Detail, NamedKind, Program, Type};
use hgl_diagnostics::Location;

use super::Emitter;
use super::channels::{Converters, Way, applied};
use super::names::{self, identifier};
use super::provider::{crosses, declared_type};
use super::reasons;
use super::values::{INDENT, parameter_type};
use crate::runtime;

/// True where `ty` is a native type that a module of the program declares,
/// and no capability or id of core's (CAP-1, CSVC-23).
pub(super) fn is_native_value(program: &Program, ty: &Type) -> bool {
    matches!(
        ty,
        Type::Named { module, kind: NamedKind::Native, .. } if Some(*module) != program.core()
    )
}

impl Emitter<'_> {
    /// Reports at `at` the first native type `ty` names that has no provider,
    /// and gives whether there is one (NATIVE-7).
    pub(super) fn refuses_native(&mut self, ty: &Type, at: Location) -> bool {
        let Some((module, declaration)) = self.unprovided(ty) else {
            return false;
        };
        let why = self.natives.refusal(module, declaration).unwrap_or("");
        let name = &self.program.modules[module].declarations[declaration].name;
        self.refuse(at, reasons::with(&reasons::NATIVE_TYPE, &[name, &why]));
        true
    }

    /// The first native type `ty` names, at any depth, that has no provider.
    fn unprovided(&self, ty: &Type) -> Option<(usize, usize)> {
        match ty {
            Type::Named {
                module,
                declaration,
                arguments,
                ..
            } => {
                if is_native_value(self.program, ty)
                    && self.natives.refusal(*module, *declaration).is_some()
                {
                    return Some((*module, *declaration));
                }
                arguments.iter().find_map(|argument| match argument {
                    Argument::Type(ty) => self.unprovided(ty),
                    _ => None,
                })
            }
            Type::Nullable(inner)
            | Type::List { element: inner, .. }
            | Type::Set(inner)
            | Type::Delta(inner)
            | Type::RollingWindow { value: inner, .. }
            | Type::Keyed(inner, _)
            | Type::Atomic(inner) => self.unprovided(inner),
            Type::Dict { key, value }
            | Type::Result {
                value: key,
                error: value,
            } => self.unprovided(key).or_else(|| self.unprovided(value)),
            Type::Tuple(positions) => positions.iter().find_map(|ty| self.unprovided(ty)),
            _ => None,
        }
    }

    /// Notes the native type `declaration` of `module` where the program
    /// declares it: what names it needs its module's types header, and is
    /// left out where it has no provider.
    pub(super) fn note_native_type(&mut self, module: usize, declaration: usize) {
        let kind = self.program.modules[module].declarations[declaration].kind;
        if kind != DeclarationKind::NativeType || Some(module) == self.program.core() {
            return;
        }
        self.piece.reach.uses.insert((module, declaration, None));
        if module != self.module {
            self.piece.types.insert((module, declaration));
        }
    }

    /// The read of property `member` of `value`, one of the native type `ty`
    /// (NATIVE-6). One of a type that has no provider is reported at `at`.
    pub(super) fn native_property_read(
        &mut self,
        ty: &Type,
        member: usize,
        value: &str,
        at: Location,
    ) -> String {
        if self.refuses_native(ty, at) {
            return "0".to_string();
        }
        let program = self.program;
        let Type::Named {
            module,
            declaration,
            ..
        } = ty
        else {
            return self.missing_reason(at, &reasons::STRUCT_FIELD);
        };
        let declared = &program.modules[*module];
        let Some(Detail::Native(read)) = declared.details.get(*declaration) else {
            return self.missing_reason(at, &reasons::STRUCT_FIELD);
        };
        self.note_native_type(*module, *declaration);
        let site = self.source_location(at);
        let read = format!(
            "{}::p_::{}::{}",
            names::module_namespace(&declared.path),
            identifier(&declared.declarations[*declaration].name),
            identifier(&read.properties[member].name)
        );
        format!("{}({value}, {site})", super::calls::once(&read))
    }

    /// Writes native type `index` of the module: what the module's types
    /// header says of it, and the functions that read its properties. One with
    /// no provider is reported where it is used, as a function without one is.
    pub(super) fn native_type_declaration(&mut self, index: usize) {
        let program = self.program;
        let declared = &program.modules[self.module];
        let declaration = &declared.declarations[index];
        let at = declaration.at;
        let why = match self.natives.refusal(self.module, index) {
            // Core's are the runtime library's, and named by it alone.
            _ if Some(self.module) == program.core() => Some(""),
            why => why,
        };
        if let Some(why) = why {
            self.piece.reach.broken =
                Some(reasons::with(&reasons::NATIVE_TYPE, &[&declaration.name, &why]).report(at));
            return;
        }
        let Some(Detail::Native(read)) = declared.details.get(index) else {
            return;
        };
        let ty = declared_type(program, self.module, (self.module, index));
        let library = runtime::NAMESPACE;
        let name = names::string(&format!("{}::{}", declared.path, declaration.name));
        // An empty value is only what hgraph has before one is written.
        self.piece.native_traits = format!(
            "template <>\nstruct {library}::value_form<{ty}>\n{{\n    \
             static ::std::string name() {{ return {name}; }}\n    \
             static ::std::size_t hash(const {ty}& value) {{ return value.held ? {ty}::hash(*value.held) : 0; }}\n    \
             static ::std::string text(const {ty}& value) {{ return value.held ? {ty}::text(*value.held) : \"none\"; }}\n}};\n\
             template <>\nstruct std::hash<{ty}>\n{{\n    \
             ::std::size_t operator()(const {ty}& value) const {{ return ::{library}::hash_of(value); }}\n}};\n\
             template <>\nstruct hgraph::scalar_descriptor<{ty}>\n{{\n    \
             [[nodiscard]] static constexpr bool is_concrete() noexcept {{ return true; }}\n    \
             [[nodiscard]] static const ::hgraph::ValueTypeMetaData* value_meta() {{ return ::{library}::detail::named_scalar_meta<{ty}>(); }}\n}};\n"
        );
        self.piece.natives.insert(self.module);
        let own = identifier(&declaration.name);
        let place = self.place_of(index);
        let mut prototypes = String::new();
        let mut bodies = String::new();
        for property in &read.properties {
            let mut made = Converters::new(self.module, at);
            let (Some(result), Some(crossing)) = (
                self.written_type(&property.ty, at),
                self.crossed(&mut made, &property.ty, 0, Way::In),
            ) else {
                return;
            };
            let name = identifier(&property.name);
            let given = applied(crossing, format!("{ty}::{name}(*value_.held)"));
            // ERR-17.3: enter the read only after evaluating its base.
            let head = format!("{result} {name}(const {ty}& value_, ::std::source_location site_)");
            prototypes.push_str(&format!("{head};\n"));
            bodies.push_str(&format!(
                "{head}\n{{\n{INDENT}const ::hglrt::CallSite property_site_{{site_}};\n{}{INDENT}return {given};\n}}\n",
                crossings(&made)
            ));
        }
        if !prototypes.is_empty() {
            let comment = format!("// native type {} (NATIVE-6), {place}\n", declaration.name);
            let within = |text: &str| {
                format!("{comment}namespace p_::{own}\n{{\n{text}}}  // namespace p_::{own}\n")
            };
            self.piece.declaration = within(&prototypes);
            self.piece.text = within(&bodies);
        }
    }

    /// Writes the function of the module that calls native value function
    /// `index` of its provider, where the call converts what crosses
    /// ([`crosses`]). One with no provider is reported where it is called.
    pub(super) fn native_function_declaration(&mut self, index: usize) {
        let program = self.program;
        let declared = &program.modules[self.module];
        let declaration = &declared.declarations[index];
        let at = declaration.at;
        let Some(Detail::Callable(signature)) = declared.details.get(index) else {
            return;
        };
        if Some(self.module) == program.core() || !crosses(signature) {
            return;
        }
        let Ok(provided) = self.natives.function(program, self.module, index) else {
            return;
        };
        let Some(ty) = &signature.result else {
            return;
        };
        let mut made = Converters::new(self.module, at);
        let Some(result) = self.written_type(ty, at) else {
            return;
        };
        // The caller gives the description of each generic type (`described`).
        let generics = signature.generics.iter();
        let mut parameters: Vec<_> = (generics.clone())
            .map(|generic| super::described::parameter(&generic.name))
            .collect();
        let mut arguments: Vec<_> = generics.map(|generic| identifier(&generic.name)).collect();
        for parameter in &signature.parameters {
            let (Some(written), Some(crossing)) = (
                self.written_type(&parameter.ty, parameter.at),
                self.crossed(&mut made, &parameter.ty, 0, Way::Out),
            ) else {
                return;
            };
            let name = identifier(&parameter.name);
            let taken = parameter_type(program, &parameter.ty, false, &written);
            parameters.push(format!("{taken} {name}"));
            arguments.push(applied(crossing, name));
        }
        let Some(crossing) = self.crossed(&mut made, ty, 0, Way::In) else {
            return;
        };
        let call = format!("{provided}({})", arguments.join(", "));
        let mut body = crossings(&made);
        if is_native_value(program, ty) {
            // NATIVE-7: so no function of a provider is given an empty value.
            let why = names::string(&format!(
                "the native function `{}::{}` gives no value",
                declared.path, declaration.name
            ));
            body.push_str(&format!(
                "{INDENT}auto given_ = {call};\n{INDENT}if (!given_.held)\n{INDENT}{{\n\
                 {INDENT}{INDENT}::{}::fail_uncoded({why});\n{INDENT}}}\n\
                 {INDENT}return given_;\n",
                runtime::NAMESPACE
            ));
        } else {
            body.push_str(&format!("{INDENT}return {};\n", applied(crossing, call)));
        }
        self.piece.natives.insert(self.module);
        let head = format!(
            "{result} {}({})",
            identifier(&declaration.name),
            parameters.join(", ")
        );
        let comment = format!(
            "// {}{signature} (`native const fn`), {}\n",
            declaration.name,
            self.place_of(index)
        );
        self.piece.declaration = format!("{comment}{head};\n");
        self.piece.text = format!("{comment}{head}\n{{\n{body}}}\n");
    }
}

/// The lines that declare the functions of `made`.
fn crossings(made: &Converters) -> String {
    let lines = made.declared.iter().map(|line| format!("{INDENT}{line}\n"));
    lines.collect()
}
