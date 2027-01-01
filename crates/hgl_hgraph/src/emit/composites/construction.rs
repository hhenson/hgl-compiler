//! Writes constructors, field and delta properties, and access to their places.

use hgl_analyser::LayoutChecks;
use hgl_analyser::hir::{Argument, Expr, ExprKind, Value};
use hgl_analyser::{Detail, NamedKind, Program, Scalar, Type};
use hgl_diagnostics::Location;
use hgl_lower::calls::{DefaultValue, applied_field_default, field_default};
use hgl_lower::types::{
    DeltaOmission, DeltaProperty, DeltaSlot, DeltaValue, delta_properties, inherited,
};

use crate::emit::Emitter;
use crate::emit::calls::may_fail;
use crate::emit::expressions::null_only;
use crate::emit::names::{self, identifier};
use crate::emit::reasons;
use crate::emit::statements::Scope;
use crate::emit::types::cpp_type;
use crate::runtime;

use super::collection_of;
use super::layouts::REMOVED_FIELDS;

/// Unwraps outer `atomic<...>` layers: as a value, a struct field of
/// `atomic<T>` has the same C++ type as `T` (TYPE-9).
fn value_type(ty: &Type) -> &Type {
    match ty {
        Type::Atomic(inner) => value_type(inner),
        other => other,
    }
}

/// Returns the payload HGL type `P` when `field_type` is represented in C++
/// as `::hglrt::recursive<P>` (TYPE-6).
fn recursive_payload<'a>(program: &Program, field_type: &'a Type) -> Option<&'a Type> {
    let Type::Nullable(payload) = value_type(field_type) else {
        return None;
    };
    super::indirect_payload(program, payload).then_some(payload.as_ref())
}

/// One value a constructor of a struct or a delta is given, in the
/// order HGL evaluates it (TYPE-5, EXPR-2).
struct Given {
    /// The position it fills among what the C++ is made of.
    slot: usize,
    /// The C++ that makes it.
    text: String,
    /// True where it may fail or do anything ([`may_fail`]).
    fails: bool,
    /// True where it runs statements or calls with a var parameter (EXPR-2, FN-15).
    changes: bool,
    /// True where it reads what a local or a constant holds ([`refers`]).
    refers: bool,
    /// The C++ type it is held as where it is held: its own, never `auto`
    /// of what was read, which for an element of a `list<bool>` is the
    /// vector's reference to its bit.
    ty: String,
    /// True where moving an owned temporary avoids cloning a recursive field.
    recursive: bool,
}

impl Emitter<'_> {
    /// `Struct(field: value, ...)` (TYPE-5): "Its arguments are named,
    /// each for a field the struct has ... A field with a default ... may
    /// be left out, and then has that default. An optional field with no
    /// default may be left out too, and is then null ... Written arguments
    /// evaluate once in source order; failure prevents later arguments.
    /// Defaults are evaluated only when omitted."
    pub(in crate::emit) fn construct(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        arguments: &[Argument],
    ) -> String {
        let program = self.program;
        let Type::Named {
            module,
            declaration,
            kind: NamedKind::Struct,
            ..
        } = &value.ty
        else {
            return self.missing_reason(value.at, &reasons::STRUCT_CONSTRUCTION);
        };
        let Some(Detail::Struct(read)) = program.modules[*module].details.get(*declaration) else {
            return self.missing_reason(value.at, &reasons::STRUCT_CONSTRUCTION);
        };
        let Some(ty) = self.written_type(&value.ty, value.at) else {
            return "0".to_string();
        };
        let Some(field_types) = program.field_types(&value.ty) else {
            return self.missing_reason(value.at, &reasons::STRUCT_CONSTRUCTION);
        };
        self.note_constructed_leaf(&value.ty, true);
        let one_field = read.members.len() == 1;
        let mut given = Vec::new();
        for argument in arguments {
            let Some(slot) = argument.parameter.filter(|&slot| slot < read.members.len()) else {
                return self.missing_reason(argument.value.at, &reasons::UNKNOWN_STRUCT_ARGUMENT);
            };
            if !self.check_any_conversion(&field_types[slot], &argument.value) {
                return "0".to_string();
            }
            let Some(mut written) = self.given(scope, slot, &argument.value) else {
                return "0".to_string();
            };
            let is_null = matches!(argument.value.kind, ExprKind::Literal(Value::Null));
            let Some((text, wrapped_ty)) = self.adapt_struct_field(
                one_field && written.ty == ty,
                &field_types[slot],
                &argument.value.ty,
                is_null,
                argument.value.at,
                written.text,
            ) else {
                return "0".to_string();
            };
            written.text = text;
            if let Some(ty) = wrapped_ty {
                written.ty = ty;
                written.refers = false;
            }
            written.recursive = recursive_payload(program, &field_types[slot]).is_some();
            given.push(written);
        }
        // Each field left out, in the order of the fields: its default, or
        // null.
        for (slot, member) in read.members.iter().enumerate() {
            if given.iter().any(|written| written.slot == slot) {
                continue;
            }
            let field_type = &field_types[slot];
            let Some(slot_type) = self.written_type(field_type, value.at) else {
                return "0".to_string();
            };
            let default = member
                .default
                .and_then(|field| field_default(program, field).map(|default| (field, default)));
            let text = match default {
                Some((field, declared)) => {
                    let key = (*module, *declaration, usize::MAX - slot);
                    if self.pending.expanding.borrow().contains(&key) {
                        return self.missing_reason(declared.value.at, &reasons::RECURSIVE_DEFAULT);
                    }
                    let Some(default) =
                        applied_field_default(program, field, &value.ty, field_type)
                    else {
                        self.refuse(declared.value.at, &reasons::GENERIC_FIELD_DEFAULT);
                        return "0".to_string();
                    };
                    self.pending.expanding.borrow_mut().push(key);
                    let made =
                        self.field_default(one_field.then_some(ty.as_str()), &default, field_type);
                    self.pending.expanding.borrow_mut().pop();
                    let Some(made) = made else {
                        return "0".to_string();
                    };
                    Given {
                        slot,
                        text: made,
                        fails: may_fail(&default),
                        changes: hgl_lower::calls::changes_in_scope(
                            program,
                            &default.body().locals,
                            &default,
                        ),
                        refers: false,
                        ty: slot_type,
                        recursive: recursive_payload(program, field_type).is_some(),
                    }
                }
                None if hgl_lower::types::is_nullable(field_type)
                    || matches!(field_type, Type::Atomic(payload) if hgl_lower::types::is_nullable(payload)) =>
                {
                    Given {
                        slot,
                        text: "::std::nullopt".to_string(),
                        fails: false,
                        changes: false,
                        refers: false,
                        ty: slot_type,
                        recursive: recursive_payload(program, field_type).is_some(),
                    }
                }
                None => {
                    return self.missing_reason(
                        value.at,
                        reasons::with(&reasons::MISSING_STRUCT_ARGUMENT, &[&member.name]),
                    );
                }
            };
            given.push(text);
        }
        self.made_in_order(scope, (&ty, &ty), read.members.len(), given, ("{", "}"))
    }

    /// What `argument`, given to `slot`, is written as; `None` where its
    /// type is not written yet, which is reported.
    fn given(&mut self, scope: &mut Scope, slot: usize, argument: &Expr) -> Option<Given> {
        let text = self.expression(scope, argument);
        let ty = self.written_type(&argument.ty, argument.at)?;
        Some(Given {
            slot,
            text,
            fails: self.may_fail_here(argument),
            changes: self.changes(scope, argument),
            refers: self.refers(scope, argument),
            ty,
            recursive: false,
        })
    }

    /// TYPE-5: write the applied default in its own scope (UNIT-7).
    /// Empty collections and null also have the field type available here.
    fn field_default(
        &mut self,
        one_field_cpp: Option<&str>,
        value: &DefaultValue<'_>,
        field_type: &Type,
    ) -> Option<String> {
        if !self.check_any_type(field_type, &value.ty, null_only(value), value.at) {
            return None;
        }
        let empty = matches!(&value.kind, ExprKind::Sequence(entries) if entries.is_empty())
            || matches!(&value.kind, ExprKind::Pairs(entries) if entries.is_empty());
        if empty {
            // TYPE-4: "optional fields may have non-null defaults": the
            // empty collection, which an optional field then holds, made
            // as the collection and not as the optional.
            let ty = self.written_type(collection_of(field_type), value.at)?;
            return Some(format!("{ty}{{}}"));
        }
        if matches!(value.kind, ExprKind::Literal(Value::Null)) {
            return Some("::std::nullopt".to_string());
        }
        let written = self.write_default(value)?;
        let same_cpp = one_field_cpp
            .is_some_and(|outer| cpp_type(self.program, &value.ty).as_deref() == Some(outer));
        let (written, _) =
            self.adapt_struct_field(same_cpp, field_type, &value.ty, false, value.at, written)?;
        Some(written)
    }

    /// Adapts the expression `text` of HGL type `arg_ty` for `field_type`.
    ///
    /// - TYPE-6, TYPE-4, TYPE-3: delegates `::hglrt::recursive<P>` fields to
    ///   [`Emitter::adapt_recursive_nullable`].
    /// - TYPE-4, TYPE-5, TYPE-8 (#3172): for a non-recursive one-field
    ///   aggregate (such as `struct BoxAny { item: any }` or
    ///   `struct OptAny { item: any? = null }`), wraps an argument of the
    ///   same C++ type as the struct (`same_cpp`) in the field's type so C++
    ///   `[dcl.init.list]/3.2` aggregate-initialises the field instead of
    ///   invoking the struct's copy/move constructor.
    ///   TYPE-9 can erase an atomic inside a generic argument when spelling
    ///   the C++ type, even when the HGL types differ (#3293).
    ///
    /// Returns `(text, Some(cpp_ty))` when wrapped so [`Emitter::made_in_order`]
    /// holds the temporary by value as `cpp_ty`.
    fn adapt_struct_field(
        &mut self,
        same_cpp: bool,
        field_type: &Type,
        arg_ty: &Type,
        is_null_literal: bool,
        at: Location,
        text: String,
    ) -> Option<(String, Option<String>)> {
        if recursive_payload(self.program, field_type).is_some() {
            return self.adapt_recursive_nullable(field_type, arg_ty, is_null_literal, at, text);
        }
        if same_cpp && !is_null_literal {
            let field_cpp = self.written_type(field_type, at)?;
            return Some((format!("{field_cpp}{{{text}}}"), Some(field_cpp)));
        }
        Some((text, None))
    }

    /// Adapts a C++ expression of HGL type `arg_ty` for a field or value
    /// parameter of HGL type `target_ty`.
    ///
    /// TYPE-6, TYPE-4, TYPE-3: a nullable field whose payload holds itself is
    /// written as `::hglrt::recursive<P>`. Constructing it explicitly:
    /// - keeps a one-field self-holding aggregate (`Link{Link{...}}` or
    ///   `Link{inner}`) from invoking C++'s copy/move constructor instead of
    ///   aggregate-initialising its field (#2974);
    /// - avoids chained implicit C++ user-defined conversions when a concrete
    ///   or sub-abstract struct `S` is given for a self-holding abstract
    ///   parent field `P?` (`S -> P -> recursive<P>`, #3013);
    /// - converts a nullable subtype `S?` (`recursive<S>` or `std::optional<S>`)
    ///   to `recursive<P>`, evaluating `text` once (EXPR-2).
    ///
    /// Returns `(text, Some(cpp_ty))` when wrapped so [`Emitter::made_in_order`]
    /// holds the temporary by value as `cpp_ty`.
    pub(in crate::emit) fn adapt_recursive_nullable(
        &mut self,
        target_ty: &Type,
        arg_ty: &Type,
        is_null_literal: bool,
        at: Location,
        text: String,
    ) -> Option<(String, Option<String>)> {
        let Some(payload_ty) = recursive_payload(self.program, target_ty) else {
            return Some((text, None));
        };
        // `null` is `::std::nullopt`, which calls `recursive(std::nullopt_t)`
        // directly and cannot be mistaken for the struct's own type.
        if is_null_literal {
            return Some((text, None));
        }
        let arg_value_ty = value_type(arg_ty);
        if *arg_value_ty == Type::Unknown {
            return Some((text, None));
        }
        // An exact nullable already has the wrapper. Keep the explicit
        // wrapper for an exact payload to disambiguate one-field aggregates.
        if matches!(arg_value_ty, Type::Nullable(arg_payload) if **arg_payload == *payload_ty) {
            return Some((text, None));
        }
        // For subtypes, the runtime constructors preserve null and choose
        // the copy or move path from the argument's value category. Widening
        // a sub-abstract payload still copies its dynamic leaf through the
        // generated const parent conversion.
        let target_cpp = self.written_type(target_ty, at)?;
        Some((format!("{target_cpp}{{{text}}}"), Some(target_cpp)))
    }

    /// A value of the C++ type `ty`, made by `made` (the type itself for
    /// an aggregate, or a function that gives one) of `slots` values,
    /// `open` and `close` around them, each given by one of `given`, which
    /// are in the order HGL evaluates them. Where more than one of them
    /// may fail or one may assign, hold each in written order (EXPR-2).
    /// Copy the values if one may assign, since C++ uses slot order.
    #[allow(clippy::too_many_arguments)]
    fn made_in_order(
        &mut self,
        scope: &mut Scope,
        (ty, made): (&str, &str),
        slots: usize,
        given: Vec<Given>,
        (open, close): (&str, &str),
    ) -> String {
        let changing = given.iter().any(|value| value.changes);
        let failing = given.iter().filter(|value| value.fails).count();
        let mut filled = vec![String::new(); slots];
        if !changing && failing <= 1 {
            for value in given {
                filled[value.slot] = value.text;
            }
            return format!("{made}{open}{}{close}", filled.join(", "));
        }
        let mut steps = String::new();
        for value in given {
            let name = names::temporary("field", self.temporary());
            let borrowed = value.refers && !changing;
            let (held, supplied) = if borrowed {
                (format!("const {}&", value.ty), name.clone())
            } else if value.recursive {
                (value.ty, format!("::std::move({name})"))
            } else {
                (format!("const {}", value.ty), name.clone())
            };
            steps.push_str(&format!("{held} {name} = {}; ", value.text));
            filled[value.slot] = supplied;
        }
        scope.acted = true;
        format!(
            "[&]() -> {ty} {{ {steps}return {made}{open}{}{close}; }}()",
            filled.join(", ")
        )
    }

    /// `base.member`: a field of a struct (TYPE-3) or of an atomic one
    /// (TYPE-9), of an abstract one through the function of its name, or
    /// a property of a delta that is a type of its own (TYPE-16): a set's
    /// `added` and `removed`, a dictionary's `updated` and `removed`, a
    /// list's `updated`, `removed` and `size_modified`, a nullable's
    /// `value`, which is the optional itself, and a struct's of the
    /// field's name, and after its fields' `removed` (TYPE-16i).
    pub(in crate::emit) fn field(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        base: &Expr,
        member: usize,
    ) -> String {
        let program = self.program;
        // TYPE-9: an atomic struct's value is the struct it holds, whose
        // C++ value is the struct's own: a field of it is the struct's.
        let held = match &base.ty {
            Type::Atomic(payload) => &**payload,
            other => other,
        };
        match held {
            Type::Named {
                module,
                declaration,
                kind: NamedKind::Struct,
                ..
            } => {
                let Some(field) = hgl_lower::types::field_of(program, held, member) else {
                    return self.missing_reason(value.at, &reasons::STRUCT_FIELD);
                };
                let name = identifier(&field.name);
                let abstract_ = inherited(program, *module, *declaration);
                let base = self.expression(scope, base);
                if abstract_ {
                    format!("({base}).{name}()")
                } else {
                    format!("({base}).{name}")
                }
            }
            Type::Delta(of) => {
                let ns = runtime::NAMESPACE;
                let property = delta_properties(program, of)
                    .and_then(|slots| slots.get(member).map(|slot| slot.property));
                let written = self.expression(scope, base);
                match property {
                    Some(DeltaProperty::Added) => format!("({written}).added"),
                    // Hgraph stores list changes by position. Make the
                    // dictionary and set where the properties are read.
                    Some(DeltaProperty::Updated) if matches!(**of, Type::List { .. }) => {
                        format!("::{ns}::updated_of({written})")
                    }
                    Some(DeltaProperty::Removed)
                        if matches!(**of, Type::List { .. } | Type::Tuple(_)) =>
                    {
                        format!("::{ns}::removed_of({written})")
                    }
                    Some(DeltaProperty::Updated) => format!("({written}).updated"),
                    Some(DeltaProperty::Removed) => format!("({written}).removed"),
                    Some(DeltaProperty::SizeModified) => format!("({written}).size_modified"),
                    Some(DeltaProperty::Value) => format!("({written}).value"),
                    Some(DeltaProperty::Field(name)) => format!("({written}).{}", identifier(name)),
                    Some(DeltaProperty::RemovedFields) => format!("({written}).{REMOVED_FIELDS}"),
                    None => self.missing_reason(value.at, &reasons::DELTA_PROPERTY),
                }
            }
            // TYPE-2, TYPE-24: a property of a scalar.
            ty @ Type::Scalar(_) if !ty.scalar_properties().is_empty() => {
                let read = self.expression(scope, base);
                super::scalar_property(ty, member, &read)
                    .unwrap_or_else(|| self.missing_reason(value.at, &reasons::VALUE_PROPERTY))
            }
            _ => self.missing_reason(value.at, &reasons::VALUE_PROPERTY),
        }
    }

    /// `delta<T>(property: value, ...)` (TYPE-16): "A property left out is
    /// empty, or null for a struct's field, a nullable's `value`, and a
    /// list's `size_modified`." The properties are evaluated once, in the
    /// order written (EXPR-2).
    pub(in crate::emit) fn delta(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        arguments: &[Argument],
    ) -> String {
        let program = self.program;
        let Type::Delta(of) = &value.ty else {
            return self.missing_reason(value.at, &reasons::DELTA_CONSTRUCTION);
        };
        let Some(ty) = self.written_type(&value.ty, value.at) else {
            return "0".to_string();
        };
        let Some(properties) = delta_properties(program, of) else {
            return self.missing_reason(value.at, &reasons::DELTA_CONSTRUCTION);
        };
        let nullable = properties
            .first()
            .filter(|slot| slot.property == DeltaProperty::Value);
        let nullable_any = nullable.is_some_and(|slot| {
            matches!(&slot.ty, Type::Nullable(inner) if **inner == Type::Scalar(Scalar::Any))
        });
        let Some(empty) = self.delta_defaults(&properties, value.at) else {
            return "0".to_string();
        };
        let mut supplied = DeltaValue::Omitted;
        let mut given = Vec::new();
        for argument in arguments {
            let Some(slot) = argument.parameter.filter(|&slot| slot < properties.len()) else {
                return self.missing_reason(argument.value.at, &reasons::UNKNOWN_DELTA_ARGUMENT);
            };
            if !self.check_any_conversion(&properties[slot].ty, &argument.value) {
                return "0".to_string();
            }
            if nullable.is_some() {
                supplied = DeltaValue::of(Some(&argument.value));
                if nullable_any && supplied == DeltaValue::Null {
                    continue;
                }
            }
            let Some(written) = self.given(scope, slot, &argument.value) else {
                return "0".to_string();
            };
            given.push(written);
        }
        if nullable.is_some() {
            // TYPE-16g: a nullable argument publishes even its null.
            // Materialize `any` to disambiguate the two C++ constructors.
            let text = given.pop().map(|arg| arg.text).unwrap_or_default();
            let text = match (nullable_any, supplied) {
                (true, DeltaValue::Null) => "::std::optional<::hglrt::any>{}".to_string(),
                (true, DeltaValue::Nullable) => format!("::std::optional<::hglrt::any>({text})"),
                (true, DeltaValue::Present) => format!("::{}::any({text})", runtime::NAMESPACE),
                _ => text,
            };
            return match supplied {
                DeltaValue::Null | DeltaValue::Nullable => format!("{ty}::of({text})"),
                DeltaValue::Omitted | DeltaValue::Present => format!("{ty}{{{text}}}"),
            };
        }
        let slots = empty.len();
        for (slot, (property, left_out)) in empty.into_iter().enumerate() {
            if !given.iter().any(|written| written.slot == slot) {
                given.push(Given {
                    slot,
                    text: left_out,
                    fails: false,
                    changes: false,
                    refers: false,
                    ty: property,
                    recursive: false,
                });
            }
        }
        match &**of {
            Type::List { element, .. } => {
                // A position's delta, where the library's default is not
                // it: an atomic element's (TYPE-16).
                let (Some(list), Some(member)) = (
                    self.written_type(of, value.at),
                    super::member_delta(program, element, None, &mut super::Keeps::default()),
                ) else {
                    return "0".to_string();
                };
                let made = format!("::{}::list_delta_of<{list}{member}>", runtime::NAMESPACE);
                self.made_in_order(scope, (&ty, &made), slots, given, ("(", ")"))
            }
            Type::Tuple(_) => {
                let made = format!("::{}::tuple_delta_of<{ty}>", runtime::NAMESPACE);
                self.made_in_order(scope, (&ty, &made), slots, given, ("(", ")"))
            }
            _ => self.made_in_order(scope, (&ty, &ty), slots, given, ("{", "}")),
        }
    }

    /// TYPE-16d: spell omitted properties before visiting any argument.
    fn delta_defaults(
        &mut self,
        properties: &[DeltaSlot<'_>],
        at: Location,
    ) -> Option<Vec<(String, String)>> {
        let default = |slot: &DeltaSlot<'_>, ty: String| {
            let text = match slot.omitted {
                DeltaOmission::Null => "::std::nullopt".to_string(),
                DeltaOmission::Empty if slot.property == DeltaProperty::RemovedFields => {
                    "{}".to_string()
                }
                DeltaOmission::Empty | DeltaOmission::NullPositions => format!("{ty}{{}}"),
            };
            (ty, text)
        };
        let mut empty = Vec::with_capacity(properties.len());
        match properties {
            // A nullable uses its own constructor, with no aggregate members.
            [slot] if slot.property == DeltaProperty::Value => return Some(empty),
            [added, removed] if added.property == DeltaProperty::Added => {
                let set = self.written_type(&added.ty, at)?;
                empty.extend([default(added, set.clone()), default(removed, set)]);
            }
            // Check both types even when the first is refused. Struct
            // fields instead stop at the first refusal.
            [updated, removed, ..] if updated.property == DeltaProperty::Updated => {
                let (updates, removals) = (
                    self.written_type(&updated.ty, at),
                    self.written_type(&removed.ty, at),
                );
                empty.extend([default(updated, updates?), default(removed, removals?)]);
            }
            _ => {}
        }
        for slot in &properties[empty.len()..] {
            empty.push(default(slot, self.written_type(&slot.ty, at)?));
        }
        // TYPE-16i: the aggregate still has its last member when HGL
        // reserves the name for a field. No argument can fill that member.
        if properties
            .iter()
            .any(|slot| slot.property == DeltaProperty::Field("removed"))
        {
            empty.push((
                format!("::{}::set<::hgraph::Str>", runtime::NAMESPACE),
                "{}".to_string(),
            ));
        }
        Some(empty)
    }

    /// The C++ place a field of the struct `base` is (EXPR-3), `base`
    /// being its place written: `point.x`, and `shape.id_place_()` for a
    /// field of an abstract struct.
    pub(in crate::emit) fn field_place(
        &self,
        base_type: &Type,
        base: String,
        member: usize,
    ) -> Option<String> {
        let Type::Named {
            module,
            declaration,
            kind: NamedKind::Struct,
            ..
        } = base_type
        else {
            return None;
        };
        let field = hgl_lower::types::field_of(self.program, base_type, member)?;
        let name = identifier(&field.name);
        // A field of an abstract struct is a place through the function
        // its class gives it (`layouts::abstract_class`).
        if inherited(self.program, *module, *declaration) {
            return Some(format!("{base}.{name}_place_()"));
        }
        Some(format!("{base}.{name}"))
    }

    /// `convert<list<B>>(values)` (core's OPS-6): a list of structs taken
    /// as a list of an abstract struct `B` they inherit from, "the same
    /// elements".
    pub(in crate::emit) fn parent_list(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        inner: &Expr,
    ) -> String {
        let Type::List { element, .. } = &value.ty else {
            return self.missing_reason(value.at, &reasons::LIST_CONVERSION);
        };
        let Some(element) = self.written_type(element, value.at) else {
            return "0".to_string();
        };
        let written = self.expression(scope, inner);
        format!(
            "::{}::parent_list<{element}>({written})",
            runtime::NAMESPACE
        )
    }

    /// The place `place` given to a `var` parameter, as the steps that
    /// hold each list index it has, in order, and the place written with
    /// the indices held (FN-15, EXPR-2): a call takes the place where it
    /// is called, once every argument is evaluated, the list it names
    /// as it is then, and each index as it was when its argument was
    /// evaluated, and each key of a dictionary's entry alike: the entry
    /// must be there at the call (FN-15). `None` for a place not written
    /// yet this way.
    pub(in crate::emit) fn held_place(
        &mut self,
        scope: &mut Scope,
        place: &Expr,
        copied: bool,
    ) -> Option<(String, String)> {
        match &place.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) => {
                scope.read = true;
                Some((String::new(), scope.local(*local)))
            }
            ExprKind::NullRead { value, raise, .. } => {
                let (steps, written) = self.held_place(scope, value, copied)?;
                Some((steps, self.nullable_place(*raise, &written, place.at)))
            }
            ExprKind::Field { base, member } => {
                let (steps, written) = self.held_place(scope, base, copied)?;
                Some((steps, self.field_place(&base.ty, written, *member)?))
            }
            ExprKind::Index { base, index } => match &base.ty {
                Type::Tuple(_) => {
                    let ExprKind::Literal(Value::Int(position)) = index.kind else {
                        return None;
                    };
                    let (steps, written) = self.held_place(scope, base, copied)?;
                    Some((steps, format!("::std::get<{position}>({written})")))
                }
                Type::List { .. } => {
                    if !self.check_any_conversion(&Type::Scalar(hgl_analyser::Scalar::I64), index) {
                        return None;
                    }
                    let (mut steps, written) = self.held_place(scope, base, copied)?;
                    let site = self.index_location(index);
                    let at = self.expression(scope, index);
                    let held = names::temporary("index", self.temporary());
                    // FN-15: freeze a negative position at the first lookup,
                    // after all arguments, before any parameter writes back.
                    if copied && !matches!(index.kind, ExprKind::Literal(Value::Int(i)) if i >= 0) {
                        steps.push_str(&format!(
                            "::{}::PlaceIndex {held}{{{at}}}; ",
                            runtime::NAMESPACE
                        ));
                    } else {
                        steps.push_str(&format!("const ::hgraph::Int {held} = {at}; "));
                    }
                    Some((
                        steps,
                        format!("::{}::item({written}, {held}{site})", runtime::NAMESPACE),
                    ))
                }
                Type::Dict { key, .. } => {
                    if !self.check_any_conversion(key, index) {
                        return None;
                    }
                    let (mut steps, written) = self.held_place(scope, base, copied)?;
                    let site = self.index_location(index);
                    let key = self.expression(scope, index);
                    let key_type = self.named_type(&index.ty)?;
                    let held = names::temporary("key", self.temporary());
                    steps.push_str(&format!("const {key_type} {held} = {key}; "));
                    Some((
                        steps,
                        format!(
                            "::{}::entry_at({written}, {held}{site})",
                            runtime::NAMESPACE
                        ),
                    ))
                }
                _ => None,
            },
            _ => None,
        }
    }
}
