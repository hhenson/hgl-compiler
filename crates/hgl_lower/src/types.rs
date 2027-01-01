//! What a type of the program holds, as the language says it: a
//! struct's fields and its descendants, and whether a value of it is
//! read whole only where it is all valid. Part of lowering: a transpiler
//! asks it what a type is before it writes the type's form.

use hgl_analyser::{
    Argument, Constant, ConstantValue, Detail, LayoutChecks, Member, NamedKind, Program,
    StructType, Type, omission_removed,
};

mod deltas;
mod keys;
mod structs;

pub use deltas::{DeltaOmission, DeltaProperty, DeltaSlot, DeltaValue, delta_properties};
pub use keys::{KeyBy, has_key_parts, key_by, plain_arguments};
pub use structs::{
    ancestors, applied_ancestors, holds_itself, inherited, inherits, parent_structs,
    recursive_struct, structs_in, visit_applied_structs, visit_structs,
};

/// The field at `member` among those a struct has, for a value of the
/// type `ty`. `None` where the type is no struct: a native type has
/// properties, and a delta its own.
pub fn field_of<'p>(program: &'p Program, ty: &Type, member: usize) -> Option<&'p Member> {
    let Type::Named {
        module,
        declaration,
        kind: NamedKind::Struct,
        ..
    } = ty
    else {
        return None;
    };
    match program.modules[*module].details.get(*declaration) {
        Some(Detail::Struct(read)) => read.members.get(member),
        _ => None,
    }
}

/// True for a type written `T?` (TYPE-14).
pub fn is_nullable(ty: &Type) -> bool {
    matches!(ty, Type::Nullable(_))
}

/// TYPE-8, TYPE-14: only an optional box can represent absence
/// separately from a present box holding a typed null.
pub fn is_nullable_any(ty: &Type) -> bool {
    matches!(ty, Type::Nullable(inner) if **inner == Type::Scalar(hgl_analyser::Scalar::Any))
}

/// CTRL-10, TST-16: a conditional recording with a missing path.
pub fn is_optional_trace(ty: &Type) -> bool {
    matches!(ty, Type::Nullable(inner) if matches!(**inner, Type::Trace { .. }))
}

/// TYPE-14, GEN-5d: the type a `T` given to a parameter of `ty` is taken as
/// before it is widened: `ty`, or the `T` of a `T?`.
pub fn unwidened(ty: &Type) -> &Type {
    match ty.omission_removed() {
        Type::Nullable(payload) => payload,
        ty => ty,
    }
}

/// The size a fixed list supplies to lowering, possibly still unresolved.
/// An omitted size and TYPE-10's `unbounded` sentinel both grow.
pub fn fixed_list_size(size: Option<&Constant>) -> Option<&Constant> {
    size.filter(|size| !matches!(size.value, ConstantValue::Unbounded))
}

/// The parts of the struct, the tuple or the fixed list `ty`, each with its type and its
/// step in a path: a field by its name, a position by its number (TYPE-5). `None` for any
/// other type. A list has one for each element, so a caller that takes one of any length
/// asks for that first.
pub fn parts_of(program: &Program, ty: &Type) -> Option<Vec<(String, Type)>> {
    Some(match ty {
        Type::Tuple(positions) => {
            let positions = positions.iter().enumerate();
            positions
                .map(|(place, ty)| (place.to_string(), ty.clone()))
                .collect()
        }
        Type::List { element, size } => {
            let ConstantValue::Int(length) = fixed_list_size(size.as_ref())?.value else {
                return None;
            };
            (0..length)
                .map(|place| (place.to_string(), (**element).clone()))
                .collect()
        }
        _ => {
            let fields = fields_of(program, ty)?.into_iter();
            fields.map(|(field, ty)| (field.name.clone(), ty)).collect()
        }
    })
}

/// True for a temporal value of `ty` that is read whole only where it is
/// all valid (TIME-1: "A read of a struct, a tuple or a fixed list whole
/// ... requires `all_valid` of it"): a struct with a field, a tuple and a
/// fixed list. A struct with no fields publishes its one value whole
/// (`empty_struct`).
pub fn read_whole_all_valid(program: &Program, ty: &Type) -> bool {
    match ty {
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } => !empty_struct(program, ty),
        Type::Tuple(_) => true,
        Type::List { size, .. } => fixed_list_size(size.as_ref()).is_some(),
        _ => false,
    }
}

/// TYPE-9: a nullable keeps its payload's parts or members.
pub fn has_members(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Tuple(_)
            | Type::List { .. }
            | Type::Set(_)
            | Type::Dict { .. }
            | Type::Named {
                kind: NamedKind::Struct,
                ..
            }
    )
}

/// True for an input of `ty` that can keep a lifted function from being
/// called while it is valid (FN-11, core's LIFT-11): it is a struct, a
/// tuple, a fixed list or a window, which FN-12 requires `all_valid` of,
/// or an unsized list or a dictionary that holds one at some depth,
/// optional or not.
pub fn may_hold_back(program: &Program, ty: &Type) -> bool {
    match ty.omission_removed() {
        Type::List {
            element: child,
            size,
        } if fixed_list_size(size.as_ref()).is_none() => may_hold_back(program, child),
        Type::Dict { value: child, .. } | Type::Nullable(child) => may_hold_back(program, child),
        Type::RollingWindow { .. } => true,
        ty => read_whole_all_valid(program, ty),
    }
}

/// True for an input of `ty` with children: a struct with a field, a
/// tuple, a list, a window, a set or a dictionary. An `expect` line reads
/// one as a lifted function's argument is read (FN-12, FN-20, core's
/// LIFT-11): a struct, a tuple, a fixed list or a window in it, however
/// deep, that is valid and not all valid holds the line back.
pub fn read_with_children(program: &Program, ty: &Type) -> bool {
    match ty {
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } => !empty_struct(program, ty),
        Type::Tuple(_)
        | Type::List { .. }
        | Type::RollingWindow { .. }
        | Type::Set(_)
        | Type::Dict { .. } => true,
        // TYPE-9: a `V?` has V's children.
        Type::Nullable(payload) => has_members(payload) && read_with_children(program, payload),
        _ => false,
    }
}

/// True for a concrete struct with no field, `struct Empty {}`, that no
/// struct inherits from: a temporal value of it has no child, and
/// publishes its one value whole (TIME-1, TYPE-9).
pub fn empty_struct(program: &Program, ty: &Type) -> bool {
    let Type::Named {
        module,
        declaration,
        kind: NamedKind::Struct,
        ..
    } = ty
    else {
        return false;
    };
    matches!(program.modules[*module].details.get(*declaration),
        Some(Detail::Struct(read)) if read.members.is_empty())
        && !inherited(program, *module, *declaration)
}

/// The type of the property of a struct's delta for a field of type
/// `field` (TYPE-16): "of type `delta<F>?`: null where the field did not
/// change", one `?` where the delta is a nullable already, as the
/// analyser types the property. The `?` of an optional field that is no
/// ordinary value type is no part of its delta (TYPE-14, TYPE-16a).
pub fn property_type(program: &Program, field: &Type) -> Type {
    match Type::delta(omission_removed(program, field).clone()) {
        nullable @ Type::Nullable(_) => nullable,
        delta => Type::Nullable(Box::new(delta)),
    }
}

/// TYPE-14, TYPE-16a: whether `arguments` make the `?` of `field`, of the
/// struct `read`, a mark of omission that its delta leaves out, where the
/// template, which does not know them, keeps it.
pub fn argument_marks_omission(
    program: &Program,
    read: &StructType,
    arguments: &[Argument],
    field: &Type,
) -> bool {
    let left_out =
        |ty: &Type| Type::delta(omission_removed(program, ty).clone()) != Type::delta(ty.clone());
    matches!(field, Type::Nullable(_))
        && !left_out(field)
        && program
            .checked_struct_type(read, arguments, field)
            .is_some_and(|given| left_out(&given))
}

/// TYPE-9: whether `ty` names an atomic at the root or in a component type.
pub fn holds_atomic(ty: &Type) -> bool {
    any_type(ty, &mut |part| matches!(part, Type::Atomic(_)))
}

/// TYPE-11: whether `ty` names a window at the root or in a component type.
pub fn holds_window(ty: &Type) -> bool {
    any_type(ty, &mut |part| matches!(part, Type::RollingWindow { .. }))
}

/// Visit a field type, then its components and type arguments in order.
/// Named declarations are leaves apart from their arguments. A window
/// is a leaf here too (TYPE-6, TYPE-11).
pub fn walk_types(ty: &Type, visit: &mut dyn FnMut(&Type)) {
    // Returning false keeps the search going after every visit.
    any_type(ty, &mut |part| {
        visit(part);
        false
    });
}

/// Stop at the first type that satisfies `test`.
fn any_type(ty: &Type, test: &mut dyn FnMut(&Type) -> bool) -> bool {
    if test(ty) {
        return true;
    }
    match ty {
        Type::Named { arguments, .. } => arguments
            .iter()
            .any(|argument| matches!(argument, Argument::Type(inner) if any_type(inner, test))),
        Type::Nullable(inner)
        | Type::List { element: inner, .. }
        | Type::Set(inner)
        | Type::Delta(inner)
        // TYPE-25: the struct of a key is a part, and its named parts are not.
        | Type::Keyed(inner, _)
        | Type::Atomic(inner) => any_type(inner, test),
        Type::Dict { key, value }
        | Type::Result {
            value: key,
            error: value,
        } => any_type(key, test) || any_type(value, test),
        Type::Tuple(positions) => positions.iter().any(|part| any_type(part, test)),
        _ => false,
    }
}

/// The fields of the struct `ty` ([`hgl_analyser::call_inputs::fields_of`]).
pub use hgl_analyser::call_inputs::fields_of;
