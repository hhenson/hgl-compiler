//! Rust for ordinary values that hold others (`repr`): one put together (EXPR-8,
//! EXPR-9), a part of one (EXPR-7) and the `==` of two (OPS-2, TYPE-14).
//!
//! Two values are compared by Rust's own `==` where that is the language's: a scalar, a
//! nullable, a list, and a struct or a tuple of those. A set and a dictionary promise no
//! order, so the engine compares them. A part whose type has an `==` of the program's is
//! given to that function, which can fail (`hgl_lower::equality`):
//!
//! ```text
//! struct { a: i64, b: list<f64> }    left == right
//! set<str>                           same_members(&left, &right)
//! tuple<Grade, i64>                  eq_(left.first.clone(), ..)? && left.rest.first == ..
//! list<set<i64>>                     a loop in a closure
//! ```

use std::fmt::Write as _;

use hgl_analyser::{Scalar, TestCandidateScope, Type};
use hgl_diagnostics::Location;
use hgl_lower::code::{Call, Compare, Instance, Make, Member, Step, Value, ValueKind};
use hgl_lower::equality::{self, Declared, Equality};
use hgl_lower::nodes::Role;
use hgl_lower::types::unwidened;

use super::Writer;
use super::repr::Repr;
use super::values::Uncalled;
use crate::collections::PATH as COLLECTIONS;
use crate::composites::{Shape, member, together};
use crate::graphs::CMP;
use crate::natives;

impl Writer<'_> {
    /// EXPR-8, EXPR-9. A struct, a tuple or a list put together as an ordinary value.
    /// Each part is evaluated once, in the order written (EXPR-2).
    pub(super) fn make_value(&mut self, make: &Make, value: &Value, depth: usize) -> String {
        match self.repr(&value.ty) {
            // The entries of a list are written in the order of its positions.
            Some(Repr::Elements(element)) => {
                let ty = element.text();
                if make.parts.is_empty() {
                    return format!("::std::vec::Vec::<{ty}>::new()");
                }
                let entries: Vec<_> = make
                    .parts
                    .iter()
                    .map(|(_, part)| self.fitted(part, Some(&*element), depth))
                    .collect();
                format!("::std::vec::Vec::<{ty}>::from([{}])", entries.join(", "))
            }
            Some(Repr::Parts(parts)) => {
                let forms: Vec<_> = parts
                    .iter()
                    .map(|part| (part.clone(), part.text()))
                    .collect();
                let assemble = |parts: Vec<String>| together(parts.into_iter());
                self.assembled(make, &forms, assemble, depth)
            }
            Some(Repr::Moved(shape)) => self.make_change(make, &shape, depth),
            _ => {
                let what = format!("a value of the type `{}` outside a result", value.ty);
                self.missing(value.at, what)
            }
        }
    }

    /// EXPR-7. A field, a position or the value of a key, as a value of its own.
    pub(super) fn member(&mut self, of: &Member, value: &Value, depth: usize) -> String {
        if let Step::Property(property) = of.step {
            return self.property(&of.of, property, value.at, depth);
        }
        let (key, held) = match (&of.step, self.repr(&of.of.ty)) {
            (Step::Member(place), Some(Repr::Parts(parts))) if *place < parts.len() => {
                return format!(
                    "{}{}.clone()",
                    self.held_value(&of.of, depth),
                    member(*place)
                );
            }
            (Step::Member(place), Some(Repr::Scalar(_)))
                if let Some(read) = natives::property(&of.of.ty, *place, "temp3") =>
            {
                // IDX-8, TYPE-24. `is_contiguous` needs no look at the octets, but what gives
                // them is evaluated.
                let held = self.held_value(&of.of, depth);
                let name = if of.of.ty == Type::Scalar(Scalar::Bytes) {
                    "_"
                } else {
                    "temp3"
                };
                return format!("{{ let {name} = &{held}; {read} }}");
            }
            (Step::Member(place), Some(Repr::Moved(Shape::Members(_)))) => {
                return self.moved_field(&of.of, *place, depth);
            }
            (Step::Key(key), Some(Repr::Entries(held, _))) => (key, held),
            _ => {
                let what = format!("a part of a value of the type `{}`", of.of.ty);
                return self.missing(value.at, what);
            }
        };
        // EXPR-2, ERR-6. The dictionary, and then the key.
        let from = self.list(&of.of, key.changes, depth);
        let lookup = if self.property_place(&of.of).is_some() && !key.changes {
            format!("{COLLECTIONS}::delta_entry(temp3, &temp4).cloned()")
        } else {
            format!("{COLLECTIONS}::entry(temp3, &temp4).cloned()")
        };
        let key = self.fitted(key, Some(&*held), depth);
        let found = self.take(lookup, "value.missing_key", value.at);
        format!(
            "{{ let temp3 = &{from}; let temp4: {} = {key}; {found} }}",
            held.text()
        )
    }

    /// The Rust place of a value whose part is read: a local by its name, and a part of
    /// one by the way to it, so that nothing else is copied.
    pub(super) fn held_value(&mut self, value: &Value, depth: usize) -> String {
        if let Some(of) = value.member()
            && let Step::Member(place) = of.step
            && matches!(self.repr(&of.of.ty), Some(Repr::Parts(parts)) if place < parts.len())
        {
            return format!("{}{}", self.held_value(&of.of, depth), member(place));
        }
        match value.kind {
            ValueKind::Read(local) if self.bindings[local].ty == value.ty => {
                let text = self.list(value, false, depth);
                if text == self.locals[local] {
                    text
                } else {
                    format!("({text})")
                }
            }
            _ => format!("({})", self.value(value, depth)),
        }
    }

    /// Whether `value` is a list that is no endpoint of the node, which has the form of
    /// a list in a local.
    pub(super) fn entries_of_local(&self, value: &Value) -> bool {
        let endpoint = value
            .local()
            .is_some_and(|local| !self.plain(local) && self.bindings[local].role != Role::Setting);
        !endpoint && matches!(self.repr(&value.ty), Some(Repr::Elements(_)))
    }

    /// OPS-2. A call of core's structural `==` for two values of `ty`.
    pub(super) fn structural(&mut self, call: &Call, ty: &Type, depth: usize) -> String {
        self.compared(call, ty, None, depth)
    }

    /// OPS-12, OPS-14, COLL-11. The plan of a call of core's default `==` for two
    /// collections `ty`: what it reads of their `<=>` is found without that, whose body
    /// looks keys up as results. `None` for any other call, and where a `compare_` of the
    /// program's decides.
    pub(super) fn collection_plan(&self, call: &Call, ty: &Type) -> Option<Equality> {
        if !matches!(
            ty,
            Type::List { .. } | Type::Tuple(_) | Type::Set(_) | Type::Dict { .. }
        ) {
            return None;
        }
        let Instance::Made(position) = call.instance else {
            return None;
        };
        let lowered = self.lowered;
        let instance = lowered.instances.at(position)?;
        let [order] = instance.key().answers.as_slice() else {
            return None;
        };
        let scope = (call.tests, call.site);
        let plan = equality::ordered(lowered.program, &lowered.instances, (ty, order), scope)?;
        // The call of `<=>` is declined where it stands.
        (!self.unhashed(ty, &plan)).then_some(plan)
    }

    /// COLL-11. Whether `plan` finds a member or a key that is an `f64`, also in a field
    /// of a struct. The engine finds them by their hash, and an `f64` has none.
    fn unhashed(&self, ty: &Type, plan: &Equality) -> bool {
        let float = |ty: &Type| *ty == Type::Scalar(Scalar::F64);
        equality::finds_by(self.lowered.program, ty, plan, &float)
    }

    /// A call of an `==` of core's for two values of `ty`, by `plan` or else by what the
    /// parts of the type select.
    pub(super) fn compared(
        &mut self,
        call: &Call,
        ty: &Type,
        plan: Option<&Equality>,
        depth: usize,
    ) -> String {
        let at = call.site;
        let [first, second] = call.arguments.as_slice() else {
            return self.missing(at, "this call of `eq_`");
        };
        let Some(repr) = self.repr(ty) else {
            return self.missing(at, format!("the `==` of the type `{ty}`"));
        };
        // EXPR-2. They stand as they are evaluated, and `==` is given them by place.
        let mut text = String::from("{ ");
        for argument in [first, second] {
            let from = self.argument(argument, &repr, depth);
            let _ = write!(
                text,
                "let temp{}: {} = {from}; ",
                argument.parameter + 3,
                repr.text()
            );
        }
        let equal = match plan {
            Some(plan) => self.equal(plan, ("temp3", "temp4"), at),
            None => self.equal_values(ty, (call.tests, at)),
        };
        format!("{text}{equal} }}")
    }

    /// TYPE-14, OPS-2. `==` or `!=` where one operand is a `T?` and the other a `T` or a
    /// `T?`. Beside a `delta<T?>?` each of these is taken as one: a null is no change, and
    /// not the change that publishes a null (TYPE-16g).
    pub(super) fn compare(&mut self, of: &Compare, value: &Value, depth: usize) -> String {
        let nullable = |ty: &Type| matches!(ty, Type::Nullable(_));
        let change = |ty: &Type| matches!(ty, Type::Nullable(of) if matches!(**of, Type::Delta(_)));
        let (left, right) = (&of.left.ty, &of.right.ty);
        let ty = if change(left) || (nullable(left) && !change(right)) {
            left
        } else {
            right
        };
        let payload = self.repr(unwidened(ty));
        let alike = [&of.left, &of.right].iter().all(|side| {
            let held = self.repr(unwidened(&side.ty));
            side.null_only
                || held == payload
                || matches!((&payload, &held), (Some(Repr::Published(of)), Some(held)) if **of == *held)
        });
        let repr = self.repr(ty).filter(|_| nullable(ty) && alike);
        let Some(repr) = repr else {
            let what = format!(
                "the `==` of the types `{}` and `{}`",
                of.left.ty, of.right.ty
            );
            return self.missing(value.at, what);
        };
        let left = self.fitted(&of.left, Some(&repr), depth);
        let right = self.fitted(&of.right, Some(&repr), depth);
        let equal = self.equal_values(ty, (of.tests, value.at));
        let not = if of.equal { "" } else { "!" };
        let ty = repr.text();
        format!("{{ let temp3: {ty} = {left}; let temp4: {ty} = {right}; {not}({equal}) }}")
    }

    /// Whether `temp3` and `temp4`, two values of `ty`, are equal.
    fn equal_values(
        &mut self,
        ty: &Type,
        (tests, at): (Option<TestCandidateScope>, Location),
    ) -> String {
        let lowered = self.lowered;
        match equality::structural(lowered.program, &lowered.instances, ty, (tests, at)) {
            Ok(plan) if self.unhashed(ty, &plan) => {
                self.missing(at, format!("the `==` of an `f64` key or member in `{ty}`"))
            }
            Ok(plan) => self.equal(&plan, ("temp3", "temp4"), at),
            Err(part) => self.missing(at, format!("the `==` of a part of the type `{part}`")),
        }
    }

    /// Whether the Rust places `left` and `right` hold equal values. What a loop binds
    /// hides an outer binding only where that is not named again.
    fn equal(&mut self, plan: &Equality, (left, right): (&str, &str), at: Location) -> String {
        if by_rust(plan) {
            return format!("({left} == {right})");
        }
        match plan {
            Equality::Plain => format!("({left} == {right})"),
            Equality::Parts(parts) => {
                let each: Vec<_> = parts
                    .iter()
                    .enumerate()
                    .map(|(place, part)| {
                        let way = member(place);
                        let sides = (format!("{left}{way}"), format!("{right}{way}"));
                        self.equal(part, (&sides.0, &sides.1), at)
                    })
                    .collect();
                format!("({})", each.join(" && "))
            }
            Equality::Nullable(payload) => {
                let equal = self.equal(payload, ("(*temp5)", "(*temp6)"), at);
                format!(
                    "(match (&{left}, &{right}) {{ (None, None) => true, \
                     (Some(temp5), Some(temp6)) => {equal}, _ => false }})"
                )
            }
            Equality::List(element) => {
                let equal = self.equal(element, ("(*temp5)", "(*temp6)"), at);
                each_pair(
                    &format!("if {left}.len() != {right}.len() {{ return Ok(false); }}"),
                    &format!("{left}.iter().zip({right}.iter())"),
                    &equal,
                )
            }
            Equality::Set => format!("{COLLECTIONS}::same_members(&{left}, &{right})"),
            Equality::Dict(value) if by_rust(value) => {
                format!("{COLLECTIONS}::same_entries(&{left}, &{right})")
            }
            Equality::Dict(value) => {
                let equal = self.equal(value, ("(*temp5)", "(*temp6)"), at);
                // OPS-14. A key is looked up after the values of the key before it are
                // compared, as in core: a failure of theirs is not passed over.
                format!(
                    "(|| -> ::std::result::Result<bool, ::hgl_engine::Fault> {{ \
                     if {left}.len() != {right}.len() {{ return Ok(false); }} \
                     for pair in {COLLECTIONS}::by_key(&{left}, &{right}) {{ \
                     let Some((temp5, temp6)) = pair else {{ return Ok(false); }}; \
                     if !{equal} {{ return Ok(false); }} }} Ok(true) }})()?"
                )
            }
            Equality::Declared(declared) => self.declared(declared, (left, right), at),
        }
    }

    /// OPS-2, OPS-12. A call of the function that the program declares for the type of a
    /// part.
    fn declared(&mut self, of: &Declared, (left, right): (&str, &str), at: Location) -> String {
        let (module, declaration) = of.declaration;
        let name = &self.lowered.program.modules[module].declarations[declaration].name;
        // It takes the two parts as they are, and no option (OPS-2).
        let selected = self.selected(of.declaration, of.instance, at, |writer, function| {
            let part = writer.repr(&of.ty);
            let mut parameters = function.locals.iter().take(function.parameters);
            function.parameters == 2 && parameters.all(|given| writer.repr(&given.ty) == part)
        });
        let (path, function) = match selected {
            Ok(selected) => selected,
            Err(Uncalled::Unlowered) => {
                return self.missing(at, format!("the `{name}` of a part"));
            }
            Err(Uncalled::Unfit) => {
                return self.missing(
                    at,
                    format!("the `{name}` of a part of the type `{}`", of.ty),
                );
            }
        };
        let placed = self.placed_call(function, at);
        let called = format!("{path}({left}.clone(), {right}.clone()){placed}?");
        if of.outcome {
            format!("({called} == {CMP}::Equivalent)")
        } else {
            called
        }
    }
}

/// Whether Rust's `==` of the two values is the language's.
fn by_rust(plan: &Equality) -> bool {
    match plan {
        Equality::Plain => true,
        Equality::Parts(parts) => parts.iter().all(by_rust),
        Equality::Nullable(of) | Equality::List(of) => by_rust(of),
        Equality::Set | Equality::Dict(_) | Equality::Declared(_) => false,
    }
}

/// Whether `equal` holds of each pair `temp5` and `temp6` that `pairs` gives, after
/// `before`. A closure of its own gives a failure of `equal` to the operation around it.
fn each_pair(before: &str, pairs: &str, equal: &str) -> String {
    format!(
        "(|| -> ::std::result::Result<bool, ::hgl_engine::Fault> {{ {before} \
         for (temp5, temp6) in {pairs} {{ if !{equal} {{ return Ok(false); }} }} Ok(true) }})()?"
    )
}
