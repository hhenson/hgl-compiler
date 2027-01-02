//! Rust for a nullable set, dictionary, list that grows or struct in a node (TYPE-9,
//! TYPE-14): what it reads of one, tests of it and publishes to one.
//!
//! The engine has a collection's nullable as the collection with a mark, and that of a
//! struct as its parts with a leaf for the null before them:
//!
//! ```text
//! row == null             row.null()                       quote: is_null(&quote)
//! row read whole          an Option of the ordinary value
//! row["a"], quote.bid     the null fails the read, and then it is one of the V
//! return null             temp0.publish_null(..)           temp0.publish(null::<P>(), ..)
//! return {1, 2}           temp0.publish_present(..)        temp0.publish(given_or_null::<P>(..), ..)
//! ```

use hgl_analyser::Type;
use hgl_analyser::hir::LocalId;
use hgl_diagnostics::Location;
use hgl_lower::code::{Part, Place as To, Value, ValueKind};
use hgl_lower::nodes::Role;

use super::repr::Repr;
use super::{Writer, indent};
use crate::collections::Keyed;
use crate::composites::{PATH, Shape, nullable_keyed, nullable_shape};
use crate::program::place;

impl Writer<'_> {
    /// Whether `local` is an input or the result.
    pub(super) fn endpoint(&self, local: LocalId) -> bool {
        matches!(self.bindings[local].role, Role::Input | Role::Out)
    }

    /// The collection of which the input or the result `local` is the nullable.
    pub(super) fn null_keyed(&self, local: LocalId) -> Option<Keyed> {
        let keyed = || nullable_keyed(self.lowered.program, &self.bindings[local].ty);
        self.endpoint(local).then(keyed).flatten()
    }

    /// The struct of which it is.
    pub(super) fn null_shape(&self, local: LocalId) -> Option<Shape> {
        let shape = || nullable_shape(self.lowered.program, &self.bindings[local].ty);
        self.endpoint(local).then(shape).flatten()
    }

    /// The same of what the node gives.
    pub(super) fn gives_null_keyed(&self) -> Option<Keyed> {
        nullable_keyed(self.lowered.program, &self.node?.output.as_ref()?.ty)
    }

    /// The same of what the node gives.
    pub(super) fn gives_null_shape(&self) -> Option<Shape> {
        nullable_shape(self.lowered.program, &self.node?.output.as_ref()?.ty)
    }

    /// The views of the parts of `local`, a nullable struct: its null, and then the V's.
    fn null_views(&self, local: LocalId) -> String {
        let view = self.view(local);
        if self.bindings[local].role == Role::Out {
            format!("{view}.parts()")
        } else {
            view.to_owned()
        }
    }

    /// What [`tests`](Self::tests) asks of `local`, where that is a nullable struct.
    pub(super) fn null_test(&self, local: LocalId, method: &str) -> Option<String> {
        self.null_shape(local)?;
        Some(format!("{PATH}::{method}(&{})", self.null_views(local)))
    }

    /// ERR-12. An `Option` that says whether `local`, a nullable composite, holds a null.
    /// It has nothing where `local` has no value.
    fn holds_null(&self, local: LocalId) -> Option<String> {
        if self.null_keyed(local).is_some() {
            let view = self.view(local);
            return Some(if self.bindings[local].role == Role::Out {
                format!(
                    "{view}.value().map(|temp3| ::hgl_engine::collections::Nullable::is_null(temp3))"
                )
            } else {
                format!("{view}.null()")
            });
        }
        self.null_test(local, "is_null")
    }

    /// ERR-12. Whether it does, for a test of it against null, which reads it.
    pub(super) fn tested_null(&self, local: LocalId, at: Location) -> Option<String> {
        let test = self.holds_null(local)?;
        Some(self.take(test, "value.unset_read", at))
    }

    /// TIME-1, TIME-9. The whole of `local`, an `Option` of the ordinary value. `None`
    /// where it is no nullable composite.
    pub(super) fn read_nullable(&self, local: LocalId, at: Location) -> Option<String> {
        let read = if let Some(keyed) = self.null_keyed(local) {
            let held = keyed.whole("temp3");
            format!(
                "{}.value().and_then(|temp3| \
                 if ::hgl_engine::collections::Nullable::is_null(temp3) {{ Some(None) }} \
                 else {{ {held}.map(Some) }})",
                self.view(local)
            )
        } else {
            let places = self.null_shape(local)?.places();
            format!(
                "{PATH}::read_or_null::<{places}>(&{})",
                self.null_views(local)
            )
        };
        let read = self.take(read, "value.unset_read", at);
        // TYPE-10. A list in a struct has another form in value code.
        Some(self.to_ordinary(&self.bindings[local].ty, read))
    }

    /// TIME-9. The statement that fails a read of the part `of` of a nullable where that
    /// holds a null. Nothing for a question, and for a part of anything else.
    pub(super) fn null_guard(&mut self, of: &Part, at: Location) -> String {
        if !of.nullable || of.asks.is_some() {
            return String::new();
        }
        let Some(test) = self.holds_null(of.root) else {
            return self.missing(at, "a part of this nullable");
        };
        let present = format!("({test} != Some(true)).then_some(())");
        format!("{}; ", self.take(present, "value.null", at))
    }

    /// The type in which the path of `of` starts.
    pub(super) fn part_root(&self, of: &Part) -> Type {
        match &self.bindings[of.root].ty {
            Type::Nullable(held) if of.nullable => (**held).clone(),
            ty => ty.clone(),
        }
    }

    /// TIME-7. The statements that publish `value` to the result, a nullable collection
    /// whose V is `keyed`.
    pub(super) fn publish_null_keyed(
        &mut self,
        keyed: Keyed,
        (to, value): (&To, &Value),
        at: Location,
        depth: usize,
    ) -> String {
        if !to.path.is_empty() {
            return self.missing(at, "a write of this part of the result");
        }
        let tab = indent(depth);
        let site = place(self.lowered, self.module, at);
        let [replace, apply] = keyed.publishes();
        let present = |method: &str, made: &str| {
            format!("temp0.publish_present(|temp0| temp0.{method}(temp2{made}, {site}))?;")
        };
        let null = format!("temp0.publish_null({site})?;");
        if let Some(local) = self.given_on(value)
            && (self.null_keyed(local) == Some(keyed) || self.keyed(local) == Some(keyed))
        {
            let (view, received) = (self.view(local), keyed.received());
            let change = present(apply, "");
            return format!(
                "{tab}if let Some(temp2) = {view}.{received}() {{\n{tab}    \
                 if {view}.null() == Some(true) {{ {null} }} else {{ {change} }}\n{tab}}}\n"
            );
        }
        if matches!(value.ty, Type::Delta(_)) {
            let repr = Repr::Delta(keyed);
            let from = self.fitted(value, Some(&repr), depth);
            let (ty, change) = (repr.text(), present(apply, ""));
            return format!("{tab}let temp2: {ty} = {from};\n{tab}{change}\n");
        }
        let repr = Repr::Optional(Box::new(Repr::whole(keyed)));
        let from = self.fitted(value, Some(&repr), depth);
        let (ty, whole) = (repr.text(), present(replace, keyed.sequence()));
        format!(
            "{tab}let temp2: {ty} = {from};\n{tab}match temp2 {{\n{tab}    \
             Some(temp2) => {{ {whole} }}\n{tab}    None => {{ {null} }}\n{tab}}}\n"
        )
    }

    /// TIME-7. The same for a nullable struct whose V has the parts `shape`.
    pub(super) fn publish_null_shape(
        &mut self,
        shape: &Shape,
        (to, value): (&To, &Value),
        at: Location,
        depth: usize,
    ) -> String {
        if !to.path.is_empty() {
            return self.missing(at, "a write of this part of the result");
        }
        let places = shape.places();
        let held = self.without_widening(value);
        let given = self.given_on(value);
        let change = if let Some(local) = given
            && self.null_shape(local).as_ref() == Some(shape)
        {
            format!(
                "{PATH}::forwarded_or_null::<{places}>(&{})",
                self.view(local)
            )
        } else if let Some(local) = given
            && self.composite(local).as_ref() == Some(shape)
        {
            format!(
                "{PATH}::present_forwarded::<{places}>(&{})",
                self.view(local)
            )
        } else if let Some(of) = self.passed_part(held)
            && self.shape(&held.ty).as_ref() == Some(shape)
        {
            match self.part_views(of, held.at, depth) {
                Some(views) => format!("{PATH}::present_forwarded::<{places}>(&{views})"),
                None => return String::new(),
            }
        } else if matches!(held.ty, Type::Delta(_)) {
            let change = self.entry_change(shape, held, true, depth);
            format!("{PATH}::present::<{places}>({change})")
        } else {
            let output = self.node.and_then(|node| node.output.as_ref());
            let form = output.and_then(|output| Some((&output.ty, self.repr(&output.ty)?)));
            let Some((ty, repr)) = form else {
                let what = format!("a value of the type `{}` as the result", value.ty);
                return self.missing(value.at, what);
            };
            let from = self.fitted(value, Some(&repr), depth);
            let from = self.to_engine(ty, from);
            format!("{PATH}::given_or_null::<{places}>({from})")
        };
        let (tab, site) = (indent(depth), place(self.lowered, self.module, at));
        format!("{tab}let temp2 = {change};\n{tab}temp0.publish(temp2, {site})?;\n")
    }

    /// `value` without the step that makes a `V?` of a V (TYPE-14).
    fn without_widening<'v>(&self, value: &'v Value) -> &'v Value {
        match &value.kind {
            ValueKind::Convert(of) if matches!(&value.ty, Type::Nullable(held) if **held == of.ty) => {
                of
            }
            _ => value,
        }
    }

    /// TIME-7. The input that `value` passes on whole, also where a V is given for a `V?`.
    fn given_on(&self, value: &Value) -> Option<LocalId> {
        let local = match self.without_widening(value).kind {
            ValueKind::Read(local) | ValueKind::Proved(local) => local,
            _ => return None,
        };
        (self.bindings[local].role == Role::Input).then_some(local)
    }
}
