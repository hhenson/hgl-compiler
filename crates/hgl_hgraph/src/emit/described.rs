//! Writes the description of each type that a call gives a generic native
//! function of a provider (NATIVE-7, `docs/design/described-types.md`). Part
//! of the transpiler, the last stage. `provider/natives` writes the function
//! that takes it, and `hglrt/described.h` says what it holds.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `outline<Fill>()` | `outline_hgl(::hgl_described_2_)` |
//! | The description of `Fill`, and of each type inside it | A constant of the unit that has the call, in its unnamed namespace |
//!
//! A module has one number for each type it describes, so a struct that holds
//! itself (TYPE-6) names its own. An ordinary value of an `atomic<V>` field is a
//! `V` (TYPE-9), and is described as one. A type with no description is refused
//! at the call, with the path of the field that has it.

use std::sync::Arc;

use hgl_analyser::{
    Argument, ConstantValue, DeclarationKind, Detail, NamedKind, Program, Role, Scalar, Type,
};
use hgl_diagnostics::Location;
use hgl_lower::code::Call;
use hgl_lower::types::{fields_of, fixed_list_size, inherited};

use super::Emitter;
use super::expressions::integer_literal;
use super::names::{self, identifier};
use super::reasons;
use crate::runtime;

/// How many structs can stand one inside another in a description: a generic
/// struct can hold itself with arguments that grow for ever. How many there
/// are side by side has no limit.
const MOST_NESTED: usize = 200;

/// The structs that a search for a type with no description has met.
#[derive(Default)]
struct Seen {
    /// Each once, whether or not it is done with: none is looked into again.
    structs: Vec<Type>,
    /// How many are open, one inside another.
    open: usize,
}

/// One type that the module being written describes.
pub(super) struct Description {
    /// The type, as [`held`] gives it.
    ty: Type,
    /// The C++ that defines its constant.
    definition: Arc<str>,
    /// The numbers of the descriptions that it names.
    parts: Vec<usize>,
}

/// The name of the constant that describes type `index` of its module. It is
/// in the unnamed namespace of a unit, outside every other.
pub(crate) fn constant(index: usize) -> String {
    format!("hgl_described_{index}_")
}

/// The parameter that takes the description of the generic type parameter
/// `name`, in a provider's function and in one that calls it.
pub(super) fn parameter(name: &str) -> String {
    format!(
        "const ::{}::description& {}",
        runtime::NAMESPACE,
        identifier(name)
    )
}

/// `ty` as an ordinary value holds it: with no `atomic` (TYPE-9), one null
/// where that leaves two (TYPE-14), and no size of a list of any length.
fn held(ty: &Type) -> Type {
    let inner = |ty: &Type| Box::new(held(ty));
    match ty {
        Type::Atomic(value) => held(value),
        Type::Nullable(payload) => match held(payload) {
            nullable @ Type::Nullable(_) => nullable,
            payload => Type::Nullable(Box::new(payload)),
        },
        Type::List { element, size } => Type::List {
            element: inner(element),
            size: fixed_list_size(size.as_ref()).cloned(),
        },
        Type::Dict { key, value } => Type::Dict {
            key: inner(key),
            value: inner(value),
        },
        Type::Tuple(positions) => Type::Tuple(positions.iter().map(held).collect()),
        other => other.clone(),
    }
}

/// The enumerator of `hglrt::kind` for a scalar. `None` for one that has no
/// description.
fn scalar_kind(scalar: Scalar) -> Option<&'static str> {
    Some(match scalar {
        Scalar::I64 => "i64",
        Scalar::F64 => "f64",
        Scalar::Bool => "boolean",
        Scalar::Str => "str",
        Scalar::Bytes => "bytes",
        Scalar::Date => "date",
        Scalar::Time => "time",
        Scalar::Datetime => "datetime",
        Scalar::Duration => "duration",
        _ => return None,
    })
}

/// The length of a fixed list, where it is known.
fn length(size: &ConstantValue) -> Option<usize> {
    match size {
        ConstantValue::Int(size) => usize::try_from(*size).ok(),
        _ => None,
    }
}

/// The name and the number of each member of the enum `ty`. `None` where a
/// number is not known.
fn enum_members<'p>(program: &'p Program, ty: &Type) -> Option<Vec<(&'p str, i64)>> {
    let Type::Named {
        module,
        declaration,
        ..
    } = ty
    else {
        return None;
    };
    let Some(Detail::Enum(read)) = program.modules[*module].details.get(*declaration) else {
        return None;
    };
    let members = read.members.iter();
    members
        .map(|member| Some((member.name.as_str(), member.value?)))
        .collect()
}

/// The first type in `ty`, at any depth, that has no description, and the path
/// to it from `path`.
fn undescribed(
    program: &Program,
    ty: &Type,
    path: &str,
    seen: &mut Seen,
) -> Option<(String, Type)> {
    let ty = held(ty);
    let refused = || Some((path.to_string(), ty.clone()));
    match &ty {
        Type::Scalar(scalar) if scalar_kind(*scalar).is_some() => None,
        Type::Nullable(payload) => undescribed(program, payload, path, seen),
        Type::List { element, size } => {
            if size
                .as_ref()
                .is_some_and(|size| length(&size.value).is_none())
            {
                return refused();
            }
            undescribed(program, element, &format!("{path}[]"), seen)
        }
        Type::Tuple(positions) => positions
            .iter()
            .enumerate()
            .find_map(|(at, ty)| undescribed(program, ty, &format!("{path}[{at}]"), seen)),
        Type::Dict { key, value } => {
            // A key is a scalar or an enum: any other makes the whole one that
            // has no description.
            let plain = matches!(
                **key,
                Type::Scalar(_)
                    | Type::Named {
                        kind: NamedKind::Enum,
                        ..
                    }
            );
            if !plain {
                return refused();
            }
            undescribed(program, key, &format!("keys({path})[]"), seen)
                .or_else(|| undescribed(program, value, &format!("{path}[]"), seen))
        }
        Type::Named {
            kind: NamedKind::Enum,
            ..
        } if enum_members(program, &ty).is_some() => None,
        Type::Named {
            kind: NamedKind::Struct,
            module,
            declaration,
            ..
        } if !inherited(program, *module, *declaration) => {
            if seen.structs.contains(&ty) {
                return None;
            }
            if seen.open == MOST_NESTED {
                return refused();
            }
            seen.structs.push(ty.clone());
            let Some(fields) = fields_of(program, &ty) else {
                return refused();
            };
            seen.open += 1;
            let found = fields.iter().find_map(|(field, ty)| {
                undescribed(program, ty, &format!("{path}.{}", field.name), seen)
            });
            seen.open -= 1;
            found
        }
        _ => refused(),
    }
}

impl Emitter<'_> {
    /// The descriptions that `call`, written at `at`, gives a native function
    /// of a provider before its own arguments: one for each generic type
    /// parameter, in order. None for a call of anything else. `None` where a
    /// type has no description, which is reported.
    pub(super) fn given_descriptions(&mut self, call: &Call, at: Location) -> Option<Vec<String>> {
        let program = self.program;
        let Some((module, declaration)) = call.declaration else {
            return Some(Vec::new());
        };
        let declared = &program.modules[module].declarations[declaration];
        if Some(module) == program.core()
            || declared.kind != DeclarationKind::NativeFunction(Role::Value)
        {
            return Some(Vec::new());
        }
        let mut given = Vec::new();
        for generic in &call.generics {
            // A provider's header has no function with any other parameter.
            let Argument::Type(ty) = generic else {
                self.missing_reason(at, &reasons::VALUE_CALL);
                return None;
            };
            let whole = held(ty).to_string();
            if let Some((path, ty)) = undescribed(program, ty, &whole, &mut Seen::default()) {
                let subject = if path == whole {
                    format!("`{whole}`")
                } else {
                    format!("`{path}` is {}, which", ty.with_article())
                };
                self.refuse(
                    at,
                    reasons::with(&reasons::UNDESCRIBED_TYPE, &[&declared.name, &subject]),
                );
                return None;
            }
            let index = self.description_of(ty);
            self.note_description(index);
            given.push(format!("::{}", constant(index)));
        }
        Some(given)
    }

    /// The number in this module of the description of `ty`, which has one
    /// ([`undescribed`]). The first call for a type writes it.
    fn description_of(&mut self, ty: &Type) -> usize {
        let ty = held(ty);
        if let Some(index) = self.descriptions.iter().position(|known| known.ty == ty) {
            return index;
        }
        // Its number is taken before its parts are, as one of them can be it.
        let index = self.descriptions.len();
        self.descriptions.push(Description {
            ty: ty.clone(),
            definition: "".into(),
            parts: Vec::new(),
        });
        let (definition, parts) = self.definition(index, &ty);
        let description = &mut self.descriptions[index];
        description.definition = definition.into();
        description.parts = parts;
        index
    }

    /// The C++ that defines description `index`, of `ty`, and the numbers of
    /// the descriptions it names.
    fn definition(&mut self, index: usize, ty: &Type) -> (String, Vec<usize>) {
        let program = self.program;
        let own = constant(index);
        let library = runtime::NAMESPACE;
        let mut parts = Vec::new();
        // The tables that the description points to come before it.
        let mut tables = String::new();
        let (kind, rest) = match ty {
            Type::Scalar(scalar) => (scalar_kind(*scalar).unwrap_or_default(), String::new()),
            Type::Nullable(payload) => {
                parts.push(self.description_of(payload));
                ("nullable", format!(", .inner = &{}", constant(parts[0])))
            }
            Type::List { element, size } => {
                parts.push(self.description_of(element));
                let inner = constant(parts[0]);
                match size.as_ref().and_then(|size| length(&size.value)) {
                    Some(size) => ("fixed_list", format!(", .inner = &{inner}, .size = {size}")),
                    None => ("list", format!(", .inner = &{inner}")),
                }
            }
            Type::Dict { key, value } => {
                parts.push(self.description_of(value));
                parts.push(self.description_of(key));
                let [value, key] = [constant(parts[0]), constant(parts[1])];
                ("dictionary", format!(", .inner = &{value}, .key = &{key}"))
            }
            Type::Tuple(positions) => {
                parts.extend(positions.iter().map(|ty| self.description_of(ty)));
                let named = parts.iter().map(|part| format!("&{}", constant(*part)));
                let named = named.collect::<Vec<_>>().join(", ");
                // C++ has no array of no element.
                if named.is_empty() {
                    ("tuple", String::new())
                } else {
                    tables = format!(
                        "const ::{library}::description* const {own}parts_[] = {{{named}}};\n"
                    );
                    ("tuple", format!(", .parts = {own}parts_"))
                }
            }
            Type::Named {
                kind: NamedKind::Enum,
                ..
            } => {
                let members = enum_members(program, ty).unwrap_or_default();
                let members: String = members
                    .into_iter()
                    .map(|(name, number)| {
                        format!(
                            "    {{{}, {}}},\n",
                            names::string(name),
                            integer_literal(number)
                        )
                    })
                    .collect();
                if members.is_empty() {
                    ("enumeration", String::new())
                } else {
                    tables = format!(
                        "const ::{library}::description::member {own}members_[] = {{\n{members}}};\n"
                    );
                    ("enumeration", format!(", .members = {own}members_"))
                }
            }
            _ => {
                let mut fields = String::new();
                for (field, ty) in fields_of(program, ty).unwrap_or_default() {
                    let part = self.description_of(&ty);
                    parts.push(part);
                    fields.push_str(&format!(
                        "    {{{}, {}, {}}},\n",
                        names::string(&field.name),
                        constant(part),
                        field.has_default
                    ));
                }
                if fields.is_empty() {
                    ("structure", String::new())
                } else {
                    tables = format!(
                        "const ::{library}::description::field {own}fields_[] = {{\n{fields}}};\n"
                    );
                    ("structure", format!(", .fields = {own}fields_"))
                }
            }
        };
        let definition = format!(
            "{tables}constinit const ::{library}::description {own}{{.kind = \
             ::{library}::kind::{kind}, .text = {}{rest}}};\n",
            names::string(&ty.to_string())
        );
        (definition, parts)
    }

    /// Has the piece being written hold description `index` and each that it
    /// names, at any depth.
    fn note_description(&mut self, index: usize) {
        let mut pending = vec![index];
        while let Some(index) = pending.pop() {
            let description = &self.descriptions[index];
            let definition = Arc::clone(&description.definition);
            if self.piece.descriptions.insert(index, definition).is_none() {
                pending.extend(&description.parts);
            }
        }
    }
}
