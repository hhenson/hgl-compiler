//! Writes what a provider's header declares for a native value function and
//! for a native type (NATIVE-4, NATIVE-6, NATIVE-7). A child of `provider`,
//! which writes the file.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `native const fn number_of(one: Wire) -> i64` | A function of the same types |
//! | `native const fn outline<R>() -> str` | One function for every `R`, which takes the description of it first (`hglrt/described.h`) |
//! | `native type Wire { peer: Address }` | `struct Wire_hgl`, a shared pointer to `Wire_hgl::data`, which the author defines in the source |
//! | What the target needs of a value | The static functions `same`, `hash` and `text` |
//! | Its property `peer` | The static function `peer_hgl` |
//! | A struct one of them names | A plain struct of the header's own, as for an adaptor (`adaptors`) |
//!
//! `data` is declared here and defined in the source, so generated code never
//! needs a header of the author's. A copy is cheap, and nothing can change a
//! value once it is made.

use std::collections::BTreeSet;

use hgl_analyser::{GenericKind, NamedKind, NativeType, Program, Signature, Type};

use super::super::described;
use super::super::names::identifier;
use super::super::types::cpp_type;
use super::super::values::parameter_type;
use super::adaptors::{Types, declared_type, of};
use super::{DESCRIPTIONS, FIRST_FORMAT, Prototype, Shared, THIRD_FORMAT, Written, headers};

/// Whether a call of a native value function of `signature` goes through a
/// function of the generated code's: a struct is converted, and a native
/// value given is looked at.
pub(in crate::emit) fn crosses(signature: &Signature) -> bool {
    let named = |ty: &Type, native: bool| match ty {
        Type::Named { kind, .. } => {
            *kind == NamedKind::Struct || (native && *kind == NamedKind::Native)
        }
        _ => false,
    };
    signature.result.iter().any(|ty| named(ty, true))
        || signature.parameters.iter().any(|it| named(&it.ty, false))
}

/// The native value function `place`, of `signature`, or why it is not
/// written yet.
pub(super) fn function(
    program: &Program,
    (module, position): (usize, usize),
    signature: &Signature,
    shared: &Shared,
) -> Result<Written, String> {
    check_form(signature)?;
    let mut types = Types::new(program, module, &shared.deltas, BTreeSet::new());
    let mut format = FIRST_FORMAT;
    let mut natives = BTreeSet::new();
    let mut written = |ty: &Type| -> Result<String, String> {
        if let Some(needed) = headers(ty) {
            types.needed.extend(needed);
            return cpp_type(program, ty).ok_or_else(|| of(ty));
        }
        let Type::Named {
            module: owner,
            declaration,
            kind,
            ..
        } = ty
        else {
            return Err(of(ty));
        };
        format = THIRD_FORMAT;
        match kind {
            NamedKind::Struct => types.whole(ty),
            NamedKind::Native if *owner != module => {
                Err(format!("{}, a native type of another module", of(ty)))
            }
            NamedKind::Native => {
                let kept = shared.types.get(declaration);
                if kept.is_none() || kept != shared.root.as_ref() {
                    return Err(format!("{}, which has no provider", of(ty)));
                }
                natives.insert(*declaration);
                Ok(declared_type(program, module, (module, *declaration)))
            }
            NamedKind::Enum => Err(of(ty)),
        }
    };
    let result = written(signature.result.as_ref().ok_or("no result")?)?;
    let descriptions = signature.generics.iter();
    let descriptions = descriptions.map(|generic| Ok(described::parameter(&generic.name)));
    let parameters = descriptions
        .chain(signature.parameters.iter().map(|parameter| {
            let ty = written(&parameter.ty)?;
            // The generated code makes a struct for the call, however small.
            let taken = match &parameter.ty {
                Type::Named { .. } => format!("const {ty}&"),
                other => parameter_type(program, other, false, &ty),
            };
            Ok(format!("{taken} {}", identifier(&parameter.name)))
        }))
        .collect::<Result<Vec<_>, String>>()?;
    let name = identifier(&program.modules[module].declarations[position].name);
    let prototype = format!("{result} {name}({});", parameters.join(", "));
    if !signature.generics.is_empty() {
        types.needed.insert("hglrt/described.h");
    }
    let needed = headers_of(&mut types);
    let mut declared = types.declared;
    declared.push(format!("{prototype}\n"));
    Ok(Written {
        defined: vec![Prototype {
            member: None,
            part: None,
            prototype,
        }],
        declared,
        needed,
        format: if !signature.generics.is_empty() {
            DESCRIPTIONS
        } else if types.delta_values {
            super::DELTA_VALUES
        } else {
            format
        },
        natives,
        deltas: types.changed,
    })
}

/// The native type `place`, which declares `read`, or why it is not written
/// yet.
pub(super) fn native_type(
    program: &Program,
    (module, position): (usize, usize),
    read: &NativeType,
    shared: &Shared,
) -> Result<Written, String> {
    let needed = BTreeSet::from(["cstddef", "hgraph/types/primitive_types.h", "memory"]);
    let mut types = Types::new(program, module, &shared.deltas, needed);
    let own = &program.modules[module].declarations[position].name;
    let name = identifier(own);
    let mut defined: Vec<Prototype> = [
        ("same", "bool", "const data& lhs, const data& rhs"),
        ("hash", "::std::size_t", "const data& value"),
        ("text", "::hgraph::Str", "const data& value"),
    ]
    .into_iter()
    .map(|(member, result, parameters)| Prototype {
        member: Some(member.into()),
        part: Some(member.into()),
        prototype: format!("static {result} {member}({parameters});"),
    })
    .collect();
    for property in &read.properties {
        // C++ takes a member function of its class's name for a constructor.
        if property.name == *own {
            return Err(format!("whose property `{own}` has its own name"));
        }
        let ty = types
            .whole(&property.ty)
            .map_err(|why| format!("whose `{}` is {why}", property.name))?;
        let member = identifier(&property.name);
        defined.push(Prototype {
            prototype: format!("static {ty} {member}(const data& value);"),
            member: Some(member),
            part: Some(property.name.clone()),
        });
    }
    let functions: String = defined
        .iter()
        .map(|function| format!("    {}\n", function.prototype))
        .collect();
    let needed = headers_of(&mut types);
    let mut declared = types.declared;
    declared.push(format!(
        "struct {name}\n{{\n    \
         /// What a value holds. The author defines it, and the functions below.\n    \
         struct data;\n\n{functions}\n    \
         ::std::shared_ptr<const data> held;\n\n    \
         friend bool operator==(const {name}& lhs, const {name}& rhs)\n    {{\n        \
         return lhs.held == rhs.held || (lhs.held && rhs.held && same(*lhs.held, *rhs.held));\n    \
         }}\n}};\n"
    ));
    Ok(Written {
        defined,
        declared,
        needed,
        format: if types.delta_values {
            super::DELTA_VALUES
        } else {
            THIRD_FORMAT
        },
        natives: BTreeSet::new(),
        deltas: types.changed,
    })
}

/// The headers that `types` needs where the module has no adaptor, whose
/// `hglrt/connector.h` would define a `result`.
fn headers_of(types: &mut Types) -> BTreeSet<&'static str> {
    if types.results {
        types.needed.insert("hglrt/failure.h");
    }
    std::mem::take(&mut types.needed)
}

/// Refuses each form of parameter whose C++ is not settled yet.
fn check_form(signature: &Signature) -> Result<(), String> {
    for generic in &signature.generics {
        match generic.kind {
            // One that only a `requires` names, or nothing, is plain.
            GenericKind::Plain | GenericKind::Type => {}
            GenericKind::Pack { .. } => return Err(format!("a pack, `{}`", generic.name)),
            GenericKind::Value(_) => {
                let name = &generic.name;
                return Err(format!("a `const` generic parameter, `{name}`"));
            }
        }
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
        } else if names_generic(&parameter.ty) {
            "a parameter of a generic type"
        } else {
            continue;
        };
        return Err(format!("{form}, `{}`", parameter.name));
    }
    match &signature.result {
        Some(result) if names_generic(result) => Err(format!("a generic result, `{result}`")),
        _ => Ok(()),
    }
}

/// Whether `ty` names a generic type parameter: a value of one has no C++ type
/// of its own in a provider.
fn names_generic(ty: &Type) -> bool {
    ty.any_part(
        &|part| matches!(part, Type::Parameter { .. } | Type::PackMember { .. }),
        &|_| false,
    )
}
