//! Writes HGL types as C++ types, and the declarations of a module's
//! types: its enums here, its structs in `composites`, and its native
//! types in `natives`. Part of the transpiler, the last stage.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `i64`, `f64`, `bool`, `str` | hgraph's `Int`, `Float`, `Bool`, `Str` (`primitive_types.h`) |
//! | `bytes` | the library's `hglrt::bytes`, whose copies share its blocks |
//! | `date`, `time`, `datetime`, `duration` | hgraph's `Date`, `Time`, `DateTime`, `TimeDelta` (`util/date_time.h`) |
//! | `civil_datetime`, `zoned_datetime`, `tenor` | hgraph's `CivilDateTime`, `ZonedDateTime`, `Tenor` (`types/temporal.h`) |
//! | `timezone`, `zoned_time` | hgraph's `ZoneId` and `ZonedTime` (`types/temporal.h`) |
//! | `enum Side { buy, sell }` | `enum class Side { buy, sell }` of the module's namespace; an enum of core's the runtime library declares, `ZeroPolicy`, is the library's |
//! | `T?` | `std::optional<T>` |
//! | `tuple<A, B>` | `std::tuple<A, B>` |
//! | `list<T>`, `list<T, unbounded>`, `list<T, N>` | growing lists use `hglrt::list<T>`, a `std::vector<T>` hgraph can hash; fixed lists use `std::array<T, N>` |
//! | `error`, `result<T, error>` | the library's `hglrt::error`, the SDK error fields plus private source locations; `hglrt::result<T>`, a `std::expected<T, error>` (ERR-2, ERR-4) |
//! | `any` | the library's `hglrt::any`, a deep-copied box holding its exact HGL type (TYPE-8) |
//! | An error's `.context` (ERR-4) | hgraph's `ErrorContext` |
//! | A native type of a module's (NATIVE-6) | Its provider's own, `::hgl_native::demo_hgl::wires_hgl::n_::Wire_hgl` (`natives`) |
//! | A struct, a set, a dictionary, a delta | `composites`' |
//! | `Option with key {.id}`, in a set or as a dictionary's key (TYPE-25) | `hglrt::keyed<Option, By>`, the whole value, `By` the parts it is compared by |
//!
//! Test-local trace choices are written by [`Emitter::storage_type`].
//! Other temporal types have no ordinary value type here.

use hgl_analyser::{ConstantValue, DeclarationKind, Detail, Program, Scalar, Type};
use hgl_diagnostics::Location;
use hgl_lower::runs::{TestPlan, TraceKind, TraceOrigin};
use hgl_lower::types::{
    KeyBy, fixed_list_size, has_key_parts, is_optional_trace, key_by, visit_applied_structs,
};

use super::Emitter;
use super::composites;
use super::expressions::integer_literal;
use super::names::{self, identifier};
use super::reasons;
use crate::runtime;

/// The C++ type of `ty`, qualified from the global namespace, or `None`
/// for a type the target does not write yet.
pub(super) fn cpp_type(program: &Program, ty: &Type) -> Option<String> {
    cpp_type_in(program, ty, None)
}

/// Where a type is written inside the declaration of a generic struct
/// (`composites`).
#[derive(Clone, Copy)]
pub(super) struct Declaring<'a> {
    /// The reflected type identities the layout forwards (TYPE-18).
    pub(super) queries: &'a [ConstantValue],
    /// True where the template can be given an argument whose C++ type is
    /// no type of a value, and so names the value of a parameter as
    /// `hglrt::held_t` of it (`composites::layouts`): in the struct's
    /// delta, `hglrt::applied` for one that holds an atomic, and in either
    /// layout of a struct with a parameter under `delta<...>`,
    /// `hglrt::windowed` for one that holds a window. Any other struct's
    /// value is given the C++ type of the value alone.
    pub(super) held: bool,
}

/// A generic struct's type parameter `T`, or one member `Ts[0]` or `Ts[k]` of
/// its type pack (GEN-17), as its C++ template names the argument it is given:
/// `T_`, or `hglrt::member_t<0, Ts_...>` / `hglrt::member_t<k_, Ts_...>`.
/// `None` for any other type, and for a member whose key is no integer
/// constant expression of the struct's parameters.
pub(super) fn template_argument(program: &Program, ty: &Type) -> Option<String> {
    match ty {
        Type::Parameter { name, .. } => Some(names::template_parameter(name)),
        Type::PackMember {
            name,
            key,
            sequence: None,
            ..
        } => {
            let index = match &key.value {
                ConstantValue::Int(position) => position.to_string(),
                value => composites::integer_expression(program, value)?,
            };
            Some(format!(
                "::{}::member_t<{index}, {}...>",
                runtime::NAMESPACE,
                names::template_parameter(name)
            ))
        }
        _ => None,
    }
}

/// [`cpp_type`], where `within` is present when `ty` is written inside the
/// declaration of a generic struct, where a generic parameter of it is
/// the C++ template's parameter of its name (`composites`). Anywhere else
/// a generic parameter is not written: a generic function is written for
/// each instance, its parameters given.
pub(super) fn cpp_type_in(
    program: &Program,
    ty: &Type,
    within: Option<Declaring>,
) -> Option<String> {
    cpp_type_in_with(program, ty, within, &mut composites::Keeps::default())
}

/// [`cpp_type_in`], sharing [`composites::Keeps`] across recursive type
/// checks and delta probes so each generic struct application is checked
/// once and cycles through delta probes terminate.
pub(super) fn cpp_type_in_with(
    program: &Program,
    ty: &Type,
    within: Option<Declaring>,
    keeps: &mut composites::Keeps,
) -> Option<String> {
    if has_key_parts(ty) {
        return key_type(program, ty, within, keeps);
    }
    // TYPE-14, TYPE-15: the value of an `atomic<W?>?` is a `W?`, with one null.
    // Whether a field of it was left out is its endpoint's to say.
    if let Some(held) = super::structs::doubly_nullable(ty) {
        return cpp_type_in_with(program, held, within, keeps);
    }
    Some(match ty {
        Type::TypeValue => "::hglrt::type_value".to_string(),
        Type::Scalar(scalar) => scalar_type(*scalar)?.to_string(),
        Type::Named {
            module,
            declaration,
            arguments,
            ..
        } => match program.modules[*module].declarations[*declaration].kind {
            DeclarationKind::Enum => enum_name(program, *module, *declaration),
            DeclarationKind::Struct => {
                composites::struct_type(program, (*module, *declaration), arguments, within, keeps)?
            }
            // CAP-1: a capability is the runtime library's (`endpoints`).
            // NATIVE-6: a type of any other module is its provider's.
            DeclarationKind::NativeType if Some(*module) == program.core() => {
                super::endpoints::capability_type(program, *module, *declaration)?
            }
            DeclarationKind::NativeType => {
                super::provider::declared_type(program, *module, (*module, *declaration))
            }
            _ => return None,
        },
        // TYPE-16: "`delta<f64>` is `f64`": a scalar publishes whole, and
        // its delta is itself.
        Type::Delta(inner) if matches!(**inner, Type::Scalar(_)) => {
            cpp_type_in_with(program, inner, None, keeps)?
        }
        Type::Nullable(inner) => {
            let payload = cpp_type_in_with(program, inner, within, keeps)?;
            // TYPE-6: the payload of a nullable that holds itself is
            // written indirectly, so that the struct's definition
            // names it without needing it complete.
            if super::composites::indirect_payload(program, inner) {
                format!("::{}::recursive<{payload}>", runtime::NAMESPACE)
            } else {
                format!("::std::optional<{payload}>")
            }
        }
        Type::Tuple(positions) => {
            // GEN-10: a position that names a struct's type pack stands
            // for each type of the pack, `Ts_...`, and so does its delta's
            // (`delta_t<Ts_>`, optional) in the struct's delta.
            let positions: Option<Vec<String>> = positions
                .iter()
                .map(|position| {
                    let written = cpp_type_in_with(program, position, within, keeps)?;
                    Some(
                        if within.is_some() && composites::names_pack(program, position) {
                            format!("{written}...")
                        } else {
                            written
                        },
                    )
                })
                .collect();
            format!("::std::tuple<{}>", positions?.join(", "))
        }
        // TYPE-11: a window held in a composite is read as its samples.
        // Its endpoint schema and single-arrival delta are written separately.
        Type::RollingWindow { value, .. } => format!(
            "::{}::list<{}>",
            runtime::NAMESPACE,
            cpp_type_in_with(program, value, within, keeps)?
        ),
        Type::List { element, size } => {
            match fixed_list_size(size.as_ref()).map(|size| &size.value) {
                None => format!(
                    "::{}::list<{}>",
                    runtime::NAMESPACE,
                    cpp_type_in_with(program, element, within, keeps)?
                ),
                // TYPE-4: a fixed list holds exactly its size.
                Some(ConstantValue::Int(count)) if *count >= 0 => {
                    format!(
                        "::std::array<{}, {count}>",
                        cpp_type_in_with(program, element, within, keeps)?
                    )
                }
                // A size of a generic struct's own (GEN-13), or one worked
                // out from it, `N + 1` (TYPE-10).
                Some(size) if within.is_some() => format!(
                    "::std::array<{}, {}>",
                    cpp_type_in_with(program, element, within, keeps)?,
                    composites::integer_expression(program, size)?
                ),
                _ => return None,
            }
        }
        Type::Error => format!("::{}::error", runtime::NAMESPACE),
        // ERR-4: an error's `.context`, "a read-only nullable record of
        // `.node: str`, `.phase: str` ... and `.evaluation_time`", is
        // hgraph's `ErrorContext`, which `CanonicalError` holds.
        Type::ErrorContext => "::hgraph::ErrorContext".to_string(),
        Type::Result { value, error } if **error == Type::Error => format!(
            "::{}::result<{}>",
            runtime::NAMESPACE,
            cpp_type_in_with(program, value, within, keeps)?
        ),
        Type::Result { value, error } => format!(
            "::std::expected<{}, {}>",
            cpp_type_in_with(program, value, within, keeps)?,
            cpp_type_in_with(program, error, within, keeps)?
        ),
        Type::Set(_) | Type::Dict { .. } | Type::Delta(_) | Type::Atomic(_) => {
            composites::composite_type(program, ty, within, keeps)?
        }
        Type::Parameter { .. } | Type::PackMember { .. } => {
            let held = within?.held;
            let parameter = template_argument(program, ty)?;
            if held {
                format!("::{}::held_t<{parameter}>", runtime::NAMESPACE)
            } else {
                parameter
            }
        }
        _ => return None,
    })
}

/// The C++ type of a key that goes by parts of its value (TYPE-25): the plain
/// value's, and what of it is compared (`hglrt/key_parts.h`). The parts stand in
/// a key alone, so a type that has them outside a collection of its own is one.
/// `None` where a generic struct's parameter is to give the parts (#4433).
fn key_type(
    program: &Program,
    ty: &Type,
    within: Option<Declaring>,
    keeps: &mut composites::Keeps,
) -> Option<String> {
    let by = key_by(program, ty)?;
    let plain = cpp_type_in_with(program, &ty.without_key_parts(), within, keeps)?;
    Some(format!(
        "::{}::keyed<{plain}, {}>",
        runtime::NAMESPACE,
        compared(&by)
    ))
}

/// `by` as the library writes it (`hglrt::key_by`).
fn compared(by: &KeyBy) -> String {
    let library = format!("::{}::key_by", runtime::NAMESPACE);
    match by {
        KeyBy::Whole => format!("{library}::whole"),
        KeyBy::Parts { actual, paths } => {
            let mut arguments = vec![actual.to_string()];
            arguments.extend(paths.iter().map(|path| {
                let fields: Vec<String> = path.iter().map(usize::to_string).collect();
                format!("{library}::path<{}>", fields.join(", "))
            }));
            format!("{library}::parts<{}>", arguments.join(", "))
        }
        KeyBy::Positions(positions) => {
            let positions: Vec<String> = positions.iter().map(compared).collect();
            format!("{library}::each<{}>", positions.join(", "))
        }
        KeyBy::Inside(inner) => format!("{library}::inside<{}>", compared(inner)),
        KeyBy::Entries(value) => format!("{library}::entries<{}>", compared(value)),
        KeyBy::Outcome(value, error) => {
            format!(
                "{library}::outcome<{}, {}>",
                compared(value),
                compared(error)
            )
        }
    }
}

/// The C++ type of `bytes` (TYPE-1), the runtime library's own.
pub(super) const BYTES: &str = "::hglrt::bytes";

/// The distinct C++ value types of HGL scalars (TYPE-1), or `None`
/// for one not written yet.
fn scalar_type(scalar: Scalar) -> Option<&'static str> {
    Some(match scalar {
        Scalar::I64 => "::hgraph::Int",
        Scalar::F64 => "::hgraph::Float",
        Scalar::Bool => "::hgraph::Bool",
        Scalar::Str => "::hgraph::Str",
        Scalar::Bytes => BYTES,
        Scalar::Date => "::hgraph::Date",
        Scalar::Time => "::hgraph::Time",
        Scalar::Datetime => "::hgraph::DateTime",
        Scalar::Duration => "::hgraph::TimeDelta",
        Scalar::CivilDatetime => "::hgraph::CivilDateTime",
        Scalar::ZonedDatetime => "::hgraph::ZonedDateTime",
        // TYPE-17: hgraph's tenor, of its two forms.
        Scalar::Tenor => "::hgraph::Tenor",
        // TYPE-2: "named `timezone`" and "date-independent `zoned_time`",
        // a zone's name and a time of day in it.
        Scalar::Timezone => "::hgraph::ZoneId",
        Scalar::ZonedTime => "::hgraph::ZonedTime",
        // TYPE-8: boxed value holding its exact contained HGL type.
        Scalar::Any => "::hglrt::any",
    })
}

pub(super) use hgl_lower::code::by_value;

/// True where enum `declaration` of `module` is one that core exports and the
/// runtime library declares. An enum private to core, or of its test scope or
/// of one test or example (TST-1), is its declarer's own, whatever its name.
fn of_library(program: &Program, module: usize, declaration: usize) -> bool {
    let declared = &program.modules[module].declarations[declaration];
    Some(module) == program.core()
        && declared.is_public()
        && !declared.test_only
        && runtime::declares_enum(&declared.name)
}

/// The C++ name of enum `declaration` of `module`, qualified from the
/// global namespace. An enum of core's that the runtime library
/// declares, `ZeroPolicy` among them, is the library's: its natives take
/// it, and it has core's members in core's order.
pub(super) fn enum_name(program: &Program, module: usize, declaration: usize) -> String {
    let name = &program.modules[module].declarations[declaration].name;
    if of_library(program, module, declaration) {
        return format!("::{}::{name}", runtime::NAMESPACE);
    }
    format!(
        "{}::{}",
        names::module_namespace(&program.modules[module].path),
        names::declared_type(
            &program.modules[module].declarations[declaration],
            declaration
        )
    )
}

/// The C++ enumerator expression for member `member` of enum `declaration`
/// in `module`, qualified from the global namespace: the runtime library's
/// own enumerator name where the library declares the enum (such as
/// `::hglrt::ZeroPolicy::nan`), and [`identifier`] for every emitted enum.
pub(super) fn enum_member(
    program: &Program,
    module: usize,
    declaration: usize,
    member: &str,
) -> String {
    let name = &program.modules[module].declarations[declaration].name;
    if of_library(program, module, declaration) {
        return format!("::{}::{name}::{member}", runtime::NAMESPACE);
    }
    format!(
        "{}::{}",
        enum_name(program, module, declaration),
        identifier(member)
    )
}

impl Emitter<'_> {
    /// CTRL-10, TST-4, TST-16: a trace choice keeps the C++ type of its
    /// sources, including the result type before TYPE-16 took its delta.
    pub(super) fn storage_type(
        &mut self,
        ty: &Type,
        at: Location,
        origins: impl FnOnce(&TestPlan) -> Vec<TraceOrigin<'_>>,
    ) -> Option<String> {
        let optional = is_optional_trace(ty);
        if (optional || matches!(ty, Type::Trace { .. }))
            && let Some(plan) = self.test.and_then(|test| self.runs.test(self.module, test))
            && let [source, others @ ..] = origins(plan).as_slice()
        {
            let mut storage = Vec::new();
            for origin in std::iter::once(source).chain(others) {
                let (_, types) = self.trace_types(origin.ty, origin.at)?;
                let trace = names::testing(match origin.kind {
                    TraceKind::Recording => "Recording",
                    TraceKind::Dense => "Dense",
                    TraceKind::Timed => "Timed",
                });
                let written = format!("{trace}<{types}>");
                if !storage.contains(&written) {
                    storage.push(written);
                }
            }
            let trace = if storage.len() == 1 {
                storage.pop().unwrap()
            } else if !optional
                && source.kind == TraceKind::Recording
                && others
                    .iter()
                    .all(|origin| origin.kind == TraceKind::Recording)
            {
                format!("{}<{}>", names::testing("TraceChoice"), storage.join(", "))
            } else {
                return self.written_type(ty, at);
            };
            return Some(if optional {
                format!("::std::optional<{trace}>")
            } else {
                trace
            });
        }
        self.written_type(ty, at)
    }

    /// The C++ type of `ty`, or, for one not written yet, the reason
    /// reported at `at` and `None`.
    pub(super) fn written_type(&mut self, ty: &Type, at: Location) -> Option<String> {
        if self.refuses_native(ty, at) {
            return None;
        }
        let written = self.named_type(ty);
        if written.is_none() {
            self.refuse(at, reasons::with(&reasons::VALUE_TYPE, &[&ty]));
        }
        written
    }

    /// The C++ type of `ty`, as [`cpp_type`] gives it, noting each type
    /// of the program it names ([`Emitter::note_types`]).
    pub(super) fn named_type(&mut self, ty: &Type) -> Option<String> {
        let written = cpp_type(self.program, ty)?;
        self.note_types(ty);
        Some(written)
    }

    /// Notes each enum of a module other than this one that `ty` names,
    /// at any depth, and that the runtime library does not declare, and
    /// each struct it names (`composites::note_struct`).
    pub(super) fn note_types(&mut self, ty: &Type) {
        match ty {
            Type::Named {
                module,
                declaration,
                arguments,
                ..
            } => {
                if self.program.modules[*module].declarations[*declaration].kind
                    == DeclarationKind::Struct
                {
                    self.note_struct(*module, *declaration);
                    if !self.abstract_structs.is_empty() {
                        self.note_applied_parents(ty);
                    }
                } else {
                    self.note_enum(*module, *declaration);
                    self.note_native_type(*module, *declaration);
                }
                for argument in arguments {
                    match argument {
                        hgl_analyser::Argument::Type(argument) => self.note_types(argument),
                        // GEN-13: an inferred value parameter has no enum
                        // in the template declaration, only in its argument.
                        hgl_analyser::Argument::Constant(constant) => {
                            self.note_constant_enum(&constant.value);
                        }
                        hgl_analyser::Argument::NoResult => {}
                    }
                }
            }
            Type::Nullable(inner)
            | Type::List { element: inner, .. }
            | Type::Set(inner)
            | Type::Delta(inner)
            | Type::RollingWindow { value: inner, .. }
            | Type::Keyed(inner, _)
            | Type::Atomic(inner) => self.note_types(inner),
            Type::Dict { key, value } => {
                self.note_types(key);
                self.note_types(value);
            }
            Type::Tuple(positions) => {
                for position in positions {
                    self.note_types(position);
                }
            }
            Type::Result { value, error } => {
                self.note_types(value);
                self.note_types(error);
            }
            _ => {}
        }
    }

    /// TYPE-4, TYPE-14: a null outer field can be the only use of a
    /// concrete parent inside a generic struct. Record it without adding
    /// dependencies to the declaration's types header.
    fn note_applied_parents(&mut self, ty: &Type) {
        visit_applied_structs(self.program, ty, &mut |owner, key, applied| {
            if self.abstract_structs.contains(&owner) {
                self.piece
                    .applied_parents
                    .entry(key.to_owned())
                    .or_insert_with(|| applied.clone());
            }
        });
    }

    /// GEN-13, TYPE-7: the template argument spells the enumerator in C++.
    pub(super) fn note_constant_enum(&mut self, value: &ConstantValue) {
        if let ConstantValue::Member(member) = value
            && let Some(of) = &member.of
        {
            self.note_enum(of.declared.0, of.declared.1);
        }
    }

    /// TYPE-7: even a local enum must survive when only its user is reached.
    pub(super) fn note_enum(&mut self, module: usize, declaration: usize) {
        let declared = &self.program.modules[module].declarations[declaration];
        // A capability, core's native type, is the library's, and no enum
        // to declare (`endpoints::capability_type`).
        if declared.kind != DeclarationKind::Enum {
            return;
        }
        if of_library(self.program, module, declaration) {
            return;
        }
        self.piece.reach.uses.insert((module, declaration, None));
        if module != self.module {
            self.piece.types.insert((module, declaration));
        }
    }

    /// Writes the declaration of a struct, an enum or a native type
    /// (TYPE-3, TYPE-7). An enum is an `enum class` of its members, in
    /// the order declared: its members are its values, and nothing else
    /// is (TYPE-7). One of core's that the runtime library declares is
    /// the library's, and is not written again.
    pub(super) fn type_declaration(&mut self, index: usize) {
        let declared = &self.program.modules[self.module];
        let declaration = &declared.declarations[index];
        let at = declaration.at;
        match declaration.kind {
            DeclarationKind::Enum => {
                let Some(Detail::Enum(read)) = declared.details.get(index) else {
                    self.refuse(at, &reasons::ENUM_DECLARATION);
                    return;
                };
                if of_library(self.program, self.module, index) {
                    return;
                }
                let members: Vec<String> = read
                    .members
                    .iter()
                    .map(|member| identifier(&member.name))
                    .collect();
                let name = names::declared_type(declaration, index);
                self.piece.is_type = true;
                let enumerators = if members.is_empty() {
                    String::new()
                } else {
                    format!("    {},\n", members.join(",\n    "))
                };
                self.piece.declaration = format!(
                    "// enum {} (TYPE-7)\nenum class {name}\n{{\n{enumerators}}};\n",
                    declaration.name,
                );
                let qualified = match declaration.test_owner {
                    Some(owner) => format!(
                        "{}::{}::{}",
                        declared.path, declared.tests[owner].name, declaration.name
                    ),
                    None => format!("{}::{}", declared.path, declaration.name),
                };
                let qualified = names::string(&qualified);
                // TYPE-7: the enum's name also identifies its port and
                // result types when there are no members to publish.
                let named: Vec<String> = read
                    .members
                    .iter()
                    .zip(&members)
                    .map(|(member, written)| {
                        format!("{{{name}::{written}, {}}}", names::string(&member.name))
                    })
                    .collect();
                let Some(numbers) = read
                    .members
                    .iter()
                    .map(|member| member.value)
                    .collect::<Option<Vec<_>>>()
                else {
                    self.refuse(at, &reasons::ENUM_MEMBER_NUMBERS);
                    return;
                };
                // TYPE-7: an enum's C++ ordinal stays separate from
                // the signed number an HGL conversion uses.
                let numbers = if numbers.iter().copied().eq((0..).take(numbers.len())) {
                    String::new()
                } else {
                    format!(
                        ", {{{}}}",
                        numbers
                            .into_iter()
                            .map(integer_literal)
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                };
                self.piece.declaration.push_str(&format!(
                    "constexpr ::{}::EnumNames<{name}, {}> hgl_enum({name}) noexcept\n{{\n    return {{{qualified}, {{{}}}{numbers}}};\n}}\n",
                    runtime::NAMESPACE,
                    members.len(),
                    named.join(", ")
                ));
            }
            DeclarationKind::Struct => self.struct_declaration(index),
            _ => self.native_type_declaration(index),
        }
    }
}
