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
    held_value,
};
use hgl_diagnostics::Location;
use hgl_lower::code::Call;
use hgl_lower::types::{fields_of, fixed_list_size, inherited};

use super::Emitter;
use super::expressions::integer_literal;
use super::names::{self, identifier};
use super::reasons;
use crate::runtime;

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

/// Counts `Type::Atomic` wrappers in `ty` (including inside `Type::Named`
/// type arguments) so normalization terminates strictly by decreasing count.
fn atomic_count(ty: &Type) -> usize {
    match ty {
        Type::Atomic(inner) => 1 + atomic_count(inner),
        Type::Nullable(inner)
        | Type::List { element: inner, .. }
        | Type::Set(inner)
        | Type::Delta(inner)
        | Type::Endpoint(inner)
        | Type::Keyed(inner, _)
        | Type::RollingWindow { value: inner, .. } => atomic_count(inner),
        Type::Dict { key, value } => atomic_count(key) + atomic_count(value),
        Type::Result { value, error } => atomic_count(value) + atomic_count(error),
        Type::Tuple(positions) => positions.iter().map(atomic_count).sum(),
        Type::Named { arguments, .. } => arguments
            .iter()
            .map(|argument| match argument {
                Argument::Type(given) => atomic_count(given),
                _ => 0,
            })
            .sum(),
        _ => 0,
    }
}

/// `ty` as an ordinary value holds it: with no `atomic` except where a struct
/// uses the parameter inside a `delta` (TYPE-9, TYPE-16), one null where that
/// leaves two (TYPE-14), and no size of a list of any length (TYPE-10).
/// Windows stay unexpanded so [`undescribed`] still refuses them.
fn held(program: &Program, ty: &Type) -> Type {
    let mut current = held_value(program, ty, true, &Type::clone);
    let mut remaining = atomic_count(&current);
    // `held_value` returns an `atomic<V>` payload as-is; repeat only while
    // another pass strictly removes `atomic` wrappers (e.g. `atomic<Box<atomic<Leg>>>`).
    // Never compare `Type` for equality here: unresolved list sizes are not equal
    // to themselves (ERR-9).
    while remaining > 0 {
        let next = held_value(program, &current, true, &Type::clone);
        let next_count = atomic_count(&next);
        if next_count >= remaining {
            break;
        }
        current = next;
        remaining = next_count;
    }
    strip_unbounded_sizes(&mut current);
    current
}

/// Drops explicit `unbounded` list sizes in place so growing lists share one
/// description regardless of spelling (TYPE-10).
fn strip_unbounded_sizes(ty: &mut Type) {
    match ty {
        Type::Atomic(inner) | Type::Nullable(inner) => strip_unbounded_sizes(inner),
        Type::List { element, size } => {
            strip_unbounded_sizes(element);
            *size = fixed_list_size(size.as_ref()).cloned();
        }
        Type::Dict { key, value } => {
            strip_unbounded_sizes(key);
            strip_unbounded_sizes(value);
        }
        Type::Tuple(positions) => {
            for position in positions {
                strip_unbounded_sizes(position);
            }
        }
        Type::Named { arguments, .. } => {
            for argument in arguments {
                if let Argument::Type(given) = argument {
                    strip_unbounded_sizes(given);
                }
            }
        }
        _ => {}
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
/// to it, which starts with `root`. A field's type comes before what follows
/// the field. The types are finite, as a struct that holds itself passes its
/// arguments on unchanged (TYPE-6), and a list of what is left takes no stack
/// for each level.
fn undescribed(program: &Program, ty: &Type, root: &str) -> Option<(String, Type)> {
    // The structs met: none is looked into again.
    let mut seen: Vec<Type> = Vec::new();
    let mut left = vec![(root.to_string(), ty.clone())];
    while let Some((path, ty)) = left.pop() {
        let ty = held(program, &ty);
        // What `ty` holds, in order. `None` where it has no description.
        let parts = match &ty {
            Type::Scalar(scalar) => scalar_kind(*scalar).map(|_| Vec::new()),
            Type::Nullable(payload) => Some(vec![(path.clone(), (**payload).clone())]),
            Type::List { element, size } => {
                let known = (size.as_ref()).is_none_or(|size| length(&size.value).is_some());
                known.then(|| vec![(format!("{path}[]"), (**element).clone())])
            }
            Type::Tuple(positions) => {
                let positions = positions.iter().enumerate();
                let parts = positions.map(|(at, ty)| (format!("{path}[{at}]"), ty.clone()));
                Some(parts.collect())
            }
            // A key is a scalar or an enum: any other makes the whole one that
            // has no description.
            Type::Dict { key, value } => matches!(
                **key,
                Type::Scalar(_)
                    | Type::Named {
                        kind: NamedKind::Enum,
                        ..
                    }
            )
            .then(|| {
                vec![
                    (format!("keys({path})[]"), (**key).clone()),
                    (format!("{path}[]"), (**value).clone()),
                ]
            }),
            Type::Named {
                kind: NamedKind::Enum,
                ..
            } => enum_members(program, &ty).map(|_| Vec::new()),
            Type::Named {
                kind: NamedKind::Struct,
                module,
                declaration,
                ..
            } if !inherited(program, *module, *declaration) => {
                if seen.contains(&ty) {
                    continue;
                }
                seen.push(ty.clone());
                fields_of(program, &ty).map(|fields| {
                    let fields = fields.into_iter();
                    fields
                        .map(|(field, ty)| (format!("{path}.{}", field.name), ty))
                        .collect()
                })
            }
            _ => None,
        };
        let Some(parts) = parts else {
            return Some((path, ty));
        };
        // The last is taken first.
        left.extend(parts.into_iter().rev());
    }
    None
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
            // TYPE-25.6: reflected key parts follow declaration order.
            let whole = held(program, ty).reflected_spelling(program);
            if let Some((path, ty)) = undescribed(program, ty, &whole) {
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
    /// ([`undescribed`]). The first call for a type writes it, and each that it
    /// names, in the order of their numbers.
    fn description_of(&mut self, ty: &Type) -> usize {
        let mut next = self.descriptions.len();
        let index = self.description_number(ty);
        while let Some(description) = self.descriptions.get(next) {
            let ty = description.ty.clone();
            let (definition, parts) = self.definition(next, &ty);
            let description = &mut self.descriptions[next];
            description.definition = definition.into();
            description.parts = parts;
            next += 1;
        }
        index
    }

    /// The number of the description of `ty`. A type with none yet takes the
    /// next, and [`Emitter::description_of`] then writes it.
    fn description_number(&mut self, ty: &Type) -> usize {
        let ty = held(self.program, ty);
        if let Some(index) = self.descriptions.iter().position(|known| known.ty == ty) {
            return index;
        }
        self.descriptions.push(Description {
            ty,
            definition: "".into(),
            parts: Vec::new(),
        });
        self.descriptions.len() - 1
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
                parts.push(self.description_number(payload));
                ("nullable", format!(", .inner = &{}", constant(parts[0])))
            }
            Type::List { element, size } => {
                parts.push(self.description_number(element));
                let inner = constant(parts[0]);
                match size.as_ref().and_then(|size| length(&size.value)) {
                    Some(size) => ("fixed_list", format!(", .inner = &{inner}, .size = {size}")),
                    None => ("list", format!(", .inner = &{inner}")),
                }
            }
            Type::Dict { key, value } => {
                parts.push(self.description_number(value));
                parts.push(self.description_number(key));
                let [value, key] = [constant(parts[0]), constant(parts[1])];
                ("dictionary", format!(", .inner = &{value}, .key = &{key}"))
            }
            Type::Tuple(positions) => {
                parts.extend(positions.iter().map(|ty| self.description_number(ty)));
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
                    let part = self.description_number(&ty);
                    parts.push(part);
                    // TYPE-5: an optional field with no written default
                    // defaults to null when omitted at construction.
                    let has_default = field.has_default
                        || matches!(self.descriptions[part].ty, Type::Nullable(_));
                    fields.push_str(&format!(
                        "    {{{}, {}, {}}},\n",
                        names::string(&field.name),
                        constant(part),
                        has_default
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
            names::string(&ty.reflected_spelling(program))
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

#[cfg(test)]
mod tests {
    use super::*;
    use hgl_analyser::Constant;

    /// ERR-9, TYPE-10: normalizing a list with an unresolved size terminates
    /// and leaves `undescribed` to refuse it.
    #[test]
    fn unresolved_list_size_terminates_and_is_refused() {
        let program = Program::default();
        for value in [ConstantValue::Unknown, ConstantValue::Unevaluated] {
            let list = Type::List {
                element: Box::new(Type::Scalar(Scalar::I64)),
                size: Some(Constant {
                    text: "N".to_string(),
                    value,
                }),
            };
            let wrapped = Type::Atomic(Box::new(list.clone()));
            for ty in [&list, &wrapped] {
                let normalized = held(&program, ty);
                assert!(matches!(normalized, Type::List { size: Some(_), .. }));
                let refused = undescribed(&program, ty, "list<i64, N>");
                assert!(refused.is_some());
            }
        }
    }
}
