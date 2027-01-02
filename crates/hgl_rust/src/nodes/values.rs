//! Rust for the expressions of lowered value functions, ordinary assertions and node
//! hooks. The statements they stand in are in `statements`.
//! Each translated expression evaluates its operands where the IR puts them,
//! including reads inside short-circuiting conditions and branch blocks.

use std::fmt::Write as _;
use std::rc::Rc;

use hgl_analyser::hir::{EndpointOperation, LocalId, Value as Literal};
use hgl_analyser::{Detail, PartEqualities, Scalar, Type};
use hgl_diagnostics::Location;
use hgl_lower::code::{
    Call, Collection, Constant, Flow, Function, Hold, Pass, Raises, Source, Taken, Target, Tested,
    Value, ValueKind,
};
use hgl_lower::nodes::Role;
use hgl_lower::reasons::Reason;

use crate::collections::PATH;
use crate::composites::{ERROR, OUTCOME, failure_type, together};
use crate::graphs::{MEMBER, STR};
use crate::natives::{self, Native};
use crate::program::place;
use crate::reasons;

use super::capabilities::Capability;
use super::repr::Repr;
use super::{Writer, indent};

/// The result type of a native that gives two numbers, which Rust has as a pair.
const PAIR: &str = "tuple<i64, i64>";

/// Why [`Writer::selected`] gives no call.
pub(super) enum Uncalled {
    /// The function is not lowered. The caller declines.
    Unlowered,
    /// It does not take what the call gives it. The caller declines.
    Unfit,
}

impl<'a> Writer<'a> {
    /// The form of an ordinary value of `ty`, where it has one. In a node, a composite and
    /// a dictionary of some have the engine's form instead where that is another: they hold
    /// a fixed list, which is a `Vec` in other value code. What holds such a value and has no
    /// form of the engine's, a list of them say, has none: a local and its element would be of
    /// two Rust types. A composite that [`converts`] has its ordinary form here too.
    pub(super) fn repr(&self, ty: &Type) -> Option<Repr> {
        let repr = Repr::of(self.lowered.program, ty)?;
        // ERR-2. A connection carries a result as an ordinary value has it.
        if let (Some(_), Type::Result { value, .. }) = (self.node, ty) {
            return self.repr(value).map(|_| repr);
        }
        if self.node.is_none()
            // ERR-4. So it does an error.
            || repr == Repr::Error
            || matches!(&repr, Repr::Members(of) if matches!(**of, Repr::Scalar(_)))
            || repr.is_leaf_list()
            || self.converts(ty)
        {
            return Some(repr);
        }
        let engines = match self.shape(ty) {
            Some(shape) => Some(shape.value()),
            None => self.entries(ty).map(|entries| entries.value()),
        };
        let formed = match engines {
            Some(engines) => engines == repr.text(),
            None => {
                let parts = self.lowered.program.equality_parts(ty);
                parts.iter().all(|part| self.repr(part).is_some())
            }
        };
        formed.then_some(repr)
    }

    /// What is expected of the value of a local of the type `ty`, and the Rust type of
    /// that. The engine's form of a composite, or of a dictionary of some, stands in a node
    /// alone, where lowering plans what is read of it. A dictionary has no other form to
    /// expect.
    pub(super) fn local_form(&self, ty: &Type) -> Option<(Option<Repr>, String)> {
        if let Some(repr) = self.repr(ty) {
            let text = repr.text();
            return Some((Some(repr), text));
        }
        self.node?;
        if let Some(shape) = self.shape(ty) {
            return Some((Some(Repr::Composite), shape.value()));
        }
        Some((None, self.entries(ty)?.value()))
    }

    /// A value using Rust's evaluation order and short-circuiting forms.
    pub(super) fn value(&mut self, value: &Value, depth: usize) -> String {
        self.fitted(value, None, depth)
    }

    /// TYPE-14, ERR-15. Propagate the expected representation into an
    /// untyped null or branch, and wrap a present scalar where required.
    pub(super) fn fitted(
        &mut self,
        value: &Value,
        expected: Option<&Repr>,
        depth: usize,
    ) -> String {
        use ValueKind as K;
        let at = value.at;
        let intrinsic = self.repr(&value.ty);
        let intrinsic = intrinsic.as_ref();
        let composite = matches!(expected, Some(Repr::Composite));
        if composite && let Some(made) = self.row_by_loop(value, depth) {
            return made;
        }
        if composite && !self.composes(value) {
            return self.missing_for(at, &reasons::VALUE_HERE, Some(&value.ty.to_string()));
        }
        // TYPE-10. One in its ordinary form is given that of the endpoint.
        if composite && self.converts(&value.ty) && !self.engines(value) {
            let given = self.fitted(value, None, depth);
            return self.to_engine(&value.ty, given);
        }
        let repr = if composite {
            expected
        } else {
            intrinsic.or(expected)
        };
        let rust = match &value.kind {
            // What a value does is asked first, whatever its kind: lowering can then
            // move it from beside the typed tree to a kind of its own.
            _ if let Some(made) = self.of_run(value, depth) => made,
            _ if let Some(op) = value.result_op() => self.result_op(op, value, depth),
            _ if self.updates(value) => self.updated_part(),
            _ if let Some(of) = value.part()
                && (value.member().is_none() || self.through_engine(of)) =>
            {
                self.part(of, value, composite, depth)
            }
            _ if let Some(of) = value.collection() => self.collection(of, value, depth),
            _ if let Some(from) = value.enum_from() => self.member_from(from, value, depth),
            _ if let Some(of) = value.member() => self.member(of, value, depth),
            _ if let Some(of) = value.compare() => self.compare(of, value, depth),
            _ if let Some(make) = value.make() => {
                if composite {
                    self.make(make, value, depth)
                } else {
                    self.make_value(make, value, depth)
                }
            }
            K::Literal(Constant::PlacedNull) => self.literal(&Literal::Null, repr, at),
            K::Literal(Constant::Written(literal)) => {
                let written = self.literal(literal, repr, at);
                // GEN-8, TYPE-14. The literal already carries its optional place.
                match intrinsic {
                    Some(repr) if !matches!(literal, Literal::Null) => repr.present(written),
                    _ => written,
                }
            }
            K::Literal(Constant::Member(module, declaration, index))
                if Some(*module) == self.names.core
                    && self.lowered.program.modules[*module].declarations[*declaration].name
                        == "CmpResult" =>
            {
                crate::graphs::comparison_member(*index)
            }
            K::Literal(Constant::Member(module, declaration, member)) => {
                let of = (*module, *declaration);
                crate::graphs::enum_member(self.lowered.program, of, *member)
            }
            K::Literal(Constant::Named(module, declaration)) => {
                match Constant::literal(self.lowered.program, *module, *declaration) {
                    None => self.constant((*module, *declaration), at, false),
                    Some(literal) => {
                        let written = self.literal(literal, repr, at);
                        match repr {
                            Some(repr) if !matches!(literal, Literal::Null) => {
                                repr.present(written)
                            }
                            _ => written,
                        }
                    }
                }
            }
            K::Read(local) if composite => self.whole(*local, at),
            K::Read(local) => {
                let read = self.read(*local, at);
                // ERR-12. A read that a test proved present has the payload's type.
                let declared = &self.bindings[*local].ty;
                if matches!(declared, Type::Nullable(_))
                    && intrinsic.is_some_and(|read| !matches!(read, Repr::Optional(_)))
                {
                    self.take(read, "value.null", at)
                } else {
                    read
                }
            }
            K::Proved(local) => {
                // ERR-12. Lowering records which read uses the refined binding.
                let read = self.read(*local, at);
                self.take(read, "value.null", at)
            }
            K::Ask(operation, inputs) => self.ask(*operation, inputs.as_deref(), at),
            K::Convert(_) if matches!(value.ty, Type::Result { .. }) => {
                self.missing_for(at, &reasons::RESULT_PAYLOAD, None)
            }
            // TYPE-8. A boxed nullable has no scalar representation here.
            K::Convert(_) if value.ty == Type::Scalar(Scalar::Any) => {
                self.missing_for(at, &reasons::BOXED_NULLABLE, None)
            }
            K::Convert(_) if matches!(value.ty, Type::Nullable(_)) && intrinsic.is_none() => {
                self.missing_for(at, &reasons::NULLABLE_PAYLOAD, None)
            }
            K::Convert(of) => self.converted(of, value, depth),
            K::Take(Taken::Nullable, of) => {
                // ERR-12. The operand carries the optional type, even if it folded to null.
                let read = self.value(of, depth);
                self.take_present(read, at)
            }
            K::TestNull(of, equal, tested) => self.test_null(of, *equal, *tested, depth),
            K::Not(of) => format!("!({})", self.value(of, depth)),
            K::And(a, b) => {
                // EXPR-6. Keep the right operand under Rust's short circuit.
                format!("({} && {})", self.value(a, depth), self.value(b, depth))
            }
            K::Or(a, b) => {
                // EXPR-6. Parentheses keep a disjunction together inside a guard.
                format!("({} || {})", self.value(a, depth), self.value(b, depth))
            }
            K::If(arms, _) => {
                // CTRL-10. Only the selected arm is evaluated.
                let cond = self.value(&arms.cond, depth);
                let then = self.fitted(&arms.then, repr, depth);
                let other = match &arms.otherwise {
                    Some(arm) => self.fitted(arm, repr, depth),
                    None => self.literal(&Literal::Null, repr, at),
                };
                format!("(if {cond} {{ {then} }} else {{ {other} }})")
            }
            K::Do(block, tail, flow) => {
                let statements = self.block(block, depth + 1);
                let tab = indent(depth + 1);
                let tail = tail
                    .as_ref()
                    .map(|tail| {
                        if matches!(flow, Flow::Returning(_)) && block.leaves() {
                            let tail = self.value(tail, depth + 1);
                            format!("{tab}let _ = {tail};\n")
                        } else {
                            let tail = self.fitted(tail, repr, depth + 1);
                            format!("{tab}{tail}\n")
                        }
                    })
                    .unwrap_or_default();
                format!("{{\n{statements}{tail}{}}}", indent(depth))
            }
            K::Call(call) => self.call(call, value, depth),
            K::Format(Ok(plan)) => self.format(plan, at, depth),
            K::Take(taken, of) if matches!(self.repr(&of.ty), Some(Repr::Checked(_))) => {
                self.take_result(*taken, of, at, depth)
            }
            K::OrNull(of)
                if let Some(Collection::Received(input)) = of.collection()
                    && !self.publishes_itself(*input, of) =>
            {
                self.received_or_null(*input, at)
            }
            K::OrNull(of) if matches!(self.repr(&of.ty), Some(Repr::Checked(_))) => {
                // TYPE-14. A null that is a success is the null of the place. One that was
                // published is a change, which the place holds (TYPE-16g).
                let flat = match self.repr(&of.ty) {
                    Some(Repr::Checked(of)) if matches!(*of, Repr::Optional(_)) => ".flatten()",
                    _ => "",
                };
                format!("({}).or_null(){flat}", self.value(of, depth))
            }
            K::Element(of) => self.element(of, value, depth),
            K::Format(Err(_)) => self.missing_for(at, &reasons::FORMATTER_TEXT, None),
            K::Take(..) | K::OrNull(_) => self.missing_for(at, &reasons::RESULT_PAYLOAD, None),
            _ => self.missing_for(at, &reasons::TYPED_VALUE, None),
        };
        let (Some(expected), Some(given)) = (expected, intrinsic) else {
            return rust;
        };
        if composite {
            return rust;
        }
        expected.takes(given, rust).unwrap_or_else(|| {
            self.missing_for(at, &reasons::VALUE_MISMATCH, Some(&value.ty.to_string()))
        })
    }

    /// GEN-6d, EXPR-5, NUM-1, TYPE-14. The value `of` as one of the type of `value`: an
    /// i64 as an f64, and a T as a `T?`.
    fn converted(&mut self, of: &Value, value: &Value, depth: usize) -> String {
        let Some(to) = self.repr(&value.ty) else {
            let ty = value.ty.to_string();
            return self.missing_for(value.at, &reasons::CONVERSION, Some(&ty));
        };
        // An untyped null takes the type of its place.
        self.fitted(of, Some(&to), depth)
    }

    /// UNIT-13. The value of the computed constant `id`, which its function works out
    /// where it is first read and keeps.
    pub(super) fn constant(&mut self, id: (usize, usize), at: Location, borrow: bool) -> String {
        let constants = &self.lowered.constants;
        let written = constants.get(id, None).and_then(|of| of.result.as_ref());
        if written.is_none_or(|ty| self.repr(ty).is_none()) {
            return self.missing_for(at, &reasons::COMPUTED_CONSTANT, None);
        }
        self.piece.uses((id.0, id.1, None), at);
        let path = self.names.path(self.module, id, None);
        if !borrow && matches!(written, Some(Type::List { .. })) {
            format!("{path}()?.clone()")
        } else {
            format!("{path}()?")
        }
    }

    /// NATIVE-7, ERR-17.3. Choose the same operation body as a lifted call
    /// and attach an escaping failure to this operation's source location.
    fn call(&mut self, call: &Call, value: &Value, depth: usize) -> String {
        let at = call.site;
        let program = self.lowered.program;
        let (module, declaration) = match &call.target {
            Ok(Target::Anonymous(_)) => return self.anonymous(call, depth),
            Err(open) => {
                let open = format!("{open:?}");
                return self.missing_for(at, &reasons::UNRESOLVED_CALL, Some(&open));
            }
            _ => call.declaration.expect("a resolved named call"),
        };
        let declared = &program.modules[module].declarations[declaration];
        let name = &declared.name;
        let Detail::Callable(signature) = &program.modules[module].details[declaration] else {
            unreachable!("a resolved call has a signature");
        };
        if call.stop.is_none()
            && let Ok(Target::Operation(id)) = call.target
            && let Some(mutation) = natives::mutation(id)
        {
            return self.change_place(call, mutation, name, depth);
        }
        if let Some(reason) = self.ungiven(call) {
            return self.missing_for(at, reason, Some(name));
        }
        if let Some((_, _, stop)) = &call.stop {
            let called = format!("`{name}` ({stop:?})");
            return self.missing_for(at, &reasons::STOPPED_CALL, Some(&called));
        }
        if let Ok(Target::Operation(id)) = call.target
            && let [hgl_analyser::Argument::Type(ty)] = call.generics.as_slice()
            && natives::is_structural(program, id, ty)
        {
            return self.structural(call, ty, depth);
        }
        // OPS-12, OPS-14: a program's compare_ is still called.
        if self.names.core == Some(module)
            && name == "eq_"
            && let [hgl_analyser::Argument::Type(ty)] = call.generics.as_slice()
            && let Some(plan) = self.collection_plan(call, ty)
        {
            return self.compared(call, ty, Some(&plan), depth);
        }
        if matches!(&call.target, Ok(Target::Operation(id)) if natives::is_length(*id)) {
            return self.length(call, depth);
        }
        if matches!(&call.target, Ok(Target::Operation(id)) if natives::is_membership(*id)) {
            return self.membership(call, depth);
        }
        if matches!(&call.target, Ok(Target::Operation(id)) if natives::is_dictionary_get(*id)) {
            return self.dictionary_get(call, depth);
        }
        if matches!(&call.target, Ok(Target::Operation(id)) if natives::is_keys(*id)) {
            return self.key_set(call, value, depth);
        }
        if let Some(text) = self.text_of(call, value, depth) {
            return text;
        }
        if matches!(&call.target, Ok(Target::Operation(id)) if natives::is_write(*id)) {
            return self.write_text(call, depth);
        }
        if matches!(call.target, Ok(Target::Function(..)))
            && !natives::native_boolean_equality(
                self.lowered,
                self.names.core == Some(module),
                declared,
                &call.generics,
                match call.instance {
                    hgl_lower::code::Instance::Made(position) => Some(position),
                    _ => None,
                },
            )
        {
            return self.invoke(call, (module, declaration), depth);
        }
        let native = match call.target {
            Ok(Target::Operation(id)) => {
                match natives::resolve(program, id, signature, &call.generics) {
                    Ok((_, native)) => native,
                    Err(option) => {
                        let suffix =
                            option.map_or_else(String::new, |option| format!(" with {option}"));
                        let operation = format!("`{name}`{suffix}");
                        return self.missing_for(at, &reasons::OPERATION, Some(&operation));
                    }
                }
            }
            _ => &natives::BOOL_EQUAL,
        };
        // ERR-15. A failure that is the value of the call stays in the result.
        let held = match self.repr(&value.ty) {
            Some(Repr::Scalar(_)) => true,
            Some(Repr::Checked(_)) => native.gives_result(),
            Some(Repr::Optional(_)) => native.result.ends_with('?'),
            Some(Repr::Parts(_)) => native.result == PAIR,
            _ => false,
        };
        if !held {
            let result = format!("`{}` of `{name}`", value.ty);
            return self.missing_for(at, &reasons::RESULT_TYPE, Some(&result));
        }
        self.operation(call, signature, native, at, depth)
    }

    /// The refusal of how the callee takes the first argument of `call` that is not written,
    /// if one is not. Its text has a place for the callee.
    fn ungiven(&self, call: &Call) -> Option<&'static Reason> {
        call.arguments.iter().find_map(|argument| {
            Some(match argument.pass {
                Pass::Place { .. } => &reasons::PASS_PLACE,
                Pass::CopyBack => &reasons::PASS_COPY_BACK,
                Pass::Endpoint(_) => &reasons::PASS_ENDPOINT,
                // TYPE-10. In a local a fixed list has the form of any other.
                Pass::Entries if !self.entries_of_local(&argument.value) => &reasons::PASS_ENTRIES,
                _ => return None,
            })
        })
    }

    /// An argument of a call, as one of the form `repr`.
    pub(super) fn argument(
        &mut self,
        argument: &hgl_lower::code::Argument,
        repr: &Repr,
        depth: usize,
    ) -> String {
        self.sourced((&argument.value, &argument.source), repr, depth)
    }

    /// UNIT-7, TYPE-5. The value of an argument or of a field, which comes from `source`. A
    /// default has its own local IDs and can call other functions.
    pub(super) fn sourced(
        &mut self,
        (value, source): (&Value, &Source),
        repr: &Repr,
        depth: usize,
    ) -> String {
        if let Source::Default(scope) = source {
            let mut nested = Writer::ordinary(self.lowered, self.names, self.module, &scope.locals);
            nested.testing = self.testing;
            nested.defaults = Rc::clone(&self.defaults);
            nested.gives_result = self.gives_result;
            // ERR-5. hgraph has no catch in the caller for such a failure, so the two
            // targets would disagree.
            if let Some(read) = scope
                .raises
                .filter(|read| read.unsettled(self.gives_result))
            {
                return self.missing_for(read.at, &reasons::RAISING_DEFAULT, None);
            }
            let ordinary = matches!(repr, Repr::Composite)
                .then(|| nested.repr(&value.ty))
                .flatten();
            nested.piece.text = if let Some(ordinary) = ordinary {
                // TYPE-10. A default is ordinary value code. Convert its fixed list after
                // the call or other expression gives its ordinary form.
                let written = nested.fitted(value, Some(&ordinary), depth);
                self.default_to_engine(&value.ty, written)
            } else {
                nested.fitted(value, Some(repr), depth)
            };
            self.piece.expression(nested.finish())
        } else {
            self.fitted(value, Some(repr), depth)
        }
    }

    /// The function that lowering selected for a part of a value (OPS-2, OPS-4), for a
    /// call of it at `at`: its path, and the function as lowered. `instance` is its position in the instances, and
    /// `fits` says whether the function takes what the call gives it. The use is noted
    /// only where there is a call.
    pub(super) fn selected(
        &mut self,
        id: (usize, usize),
        instance: Option<usize>,
        at: Location,
        fits: impl FnOnce(&Self, &Function) -> bool,
    ) -> Result<(String, &'a Function), Uncalled> {
        let lowered = self.lowered;
        let instance = instance.and_then(|made| lowered.instances.at(made));
        let suffix = instance.map(|made| made.suffix.as_str());
        let Some(function) = lowered.functions.get(id, suffix) else {
            return Err(Uncalled::Unlowered);
        };
        if !fits(self, function) {
            return Err(Uncalled::Unfit);
        }
        self.piece
            .uses((id.0, id.1, function.of.instance.clone()), at);
        let path = self.names.path(self.module, id, instance);
        Ok((path, function))
    }

    /// EXPR-2. Bind in evaluation order and invoke in parameter order.
    fn invoke(&mut self, call: &Call, id: (usize, usize), depth: usize) -> String {
        use hgl_lower::code::Instance;
        let instance = match call.instance {
            Instance::Single => None,
            Instance::Made(position) => self.lowered.instances.at(position),
            Instance::Missing(_) => {
                return self.missing_for(call.site, &reasons::MISSING_INSTANCE, None);
            }
        };
        let suffix = instance.map(|i| i.suffix.as_str());
        let Some(function) = self.lowered.functions.get(id, suffix) else {
            let name = &self.lowered.program.modules[id.0].declarations[id.1].name;
            return self.missing_for(call.site, &reasons::UNLOWERED_CALL, Some(name));
        };
        let get = self.gets(id) && call.order.len() == 3;
        let taken = (&*function.locals, function.parameters);
        let Some((before, args)) = self.bound(call, taken, function.result.as_ref(), get, depth)
        else {
            return String::new();
        };
        if natives::boolean_equality(
            self.names.core == Some(id.0),
            &self.lowered.program.modules[id.0].declarations[id.1],
            &call.generics,
        ) {
            let body =
                super::boolean_equality(self.lowered, self.names, self.module, function, &args);
            let result = self.piece.expression(body);
            return format!("{{ {before}{result} }}");
        }
        if get {
            return format!("{{ {before}{PATH}::get({args}) }}");
        }
        let path = self.names.path(self.module, id, instance);
        self.piece
            .uses((id.0, id.1, function.of.instance.clone()), call.site);
        let placed = self.placed_call(function, call.site);
        format!("{{ {before}{path}({args}){placed}? }}")
    }

    /// FN-14, FN-17, EXPR-2. The call of a value function written in place, which stands
    /// there as a Rust closure. What it captures is given to it with its arguments, so the
    /// closure names nothing of the function around it.
    fn anonymous(&mut self, call: &Call, depth: usize) -> String {
        let at = call.site;
        let Some(function) = call.anonymous(self.lowered) else {
            return self.missing_for(at, &reasons::ANONYMOUS_WIRES, None);
        };
        if let Some((_, _, stop)) = &call.stop {
            let called = format!("an anonymous function ({stop:?})");
            return self.missing_for(at, &reasons::STOPPED_CALL, Some(&called));
        }
        if let Some(reason) = self.ungiven(call) {
            return self.missing_for(at, reason, Some("fn(..)"));
        }
        let taken = (&*function.locals, function.parameters);
        let Some((before, args)) = self.bound(call, taken, function.result.as_ref(), false, depth)
        else {
            return String::new();
        };
        let closure = super::functions::anonymous(
            self.lowered,
            self.names,
            self.module,
            &function,
            &self.defaults,
            depth,
        );
        let closure = self.piece.expression(closure);
        format!("{{ {before}({closure})({args})? }}")
    }

    /// EXPR-2. What `call` gives a function that takes the first of `locals`, as many as
    /// the number beside them, and that gives a `result`: the statements that evaluate the
    /// arguments in the order written, and then the arguments in the order of the
    /// parameters. `get` is true for the `get` of a dictionary. `None` where a part is not
    /// written, which is declined.
    fn bound(
        &mut self,
        call: &Call,
        (locals, parameters): (&[hgl_lower::nodes::Local], usize),
        result: Option<&Type>,
        get: bool,
        depth: usize,
    ) -> Option<(String, String)> {
        // A `Vec` that the function gives, where this node has the engine's row.
        if let Some(ty) = result
            && self.repr(ty).is_none()
            && Repr::of(self.lowered.program, ty).is_some()
        {
            let ty = ty.to_string();
            self.decline_for(call.site, &reasons::FUNCTION_RESULT, Some(&ty));
            return None;
        }
        if parameters != call.order.len() {
            self.decline_for(call.site, &reasons::INCOMPLETE_CALL, None);
            return None;
        }
        let mut before = String::new();
        let mut lent = Vec::new();
        let mut lends_timer = false;
        for (index, argument) in evaluation(call) {
            let Some(parameter) = locals.get(argument.parameter) else {
                self.decline_for(call.site, &reasons::INCOMPLETE_CALL, None);
                return None;
            };
            // TIME-8. Naming a capability evaluates nothing, and the call borrows it.
            if let Some(kind) = Capability::of(self.lowered.program, &parameter.ty) {
                // A node has one timer, and Rust lends it once at a time.
                if kind.is_timer() && std::mem::replace(&mut lends_timer, true) {
                    self.decline_for(argument.value.at, &reasons::TIMER_TWICE, None);
                    return None;
                }
                lent.push((index, self.lent(kind, &argument.value)));
                continue;
            }
            let Some(ty) = self.repr(&parameter.ty) else {
                let ty = parameter.ty.to_string();
                self.decline_for(call.site, &reasons::FUNCTION_ARGUMENT, Some(&ty));
                return None;
            };
            // IDX-4, EXPR-2. Borrow unless another argument can change the dictionary.
            if get && argument.parameter == 0 {
                let operand = if let ValueKind::Read(local) = argument.value.kind
                    && !matches!(argument.source, Source::Default(_))
                    && self.plain(local)
                    && self.bindings[local].ty == parameter.ty
                    && !call.arguments.iter().any(|arg| arg.value.changes)
                {
                    self.name(local)
                } else {
                    self.argument(argument, &ty, depth)
                };
                let _ = write!(
                    before,
                    "let temp{}: &{} = &{operand}; ",
                    index + 3,
                    ty.text()
                );
                continue;
            }
            let operand = self.argument(argument, &ty, depth);
            let _ = write!(before, "let temp{}: {} = {operand}; ", index + 3, ty.text());
        }
        let args = call
            .order
            .iter()
            .map(|index| {
                let lent = lent.iter().find(|(place, _)| place == index);
                lent.map_or_else(|| format!("temp{}", index + 3), |(_, text)| text.clone())
            })
            .collect::<Vec<_>>()
            .join(", ");
        Some((before, args))
    }

    /// ERR-17.3. What follows a call at `at` of `function`, for the place of an `expect`
    /// of it that is false.
    pub(super) fn placed_call(&self, function: &Function, at: Location) -> String {
        called_at(function, &place(self.lowered, self.module, at))
    }

    /// EXPR-2, EXPR-13. Lowering chooses when to hold operands.
    fn operation(
        &mut self,
        call: &Call,
        signature: &hgl_analyser::Signature,
        native: &Native,
        at: Location,
        depth: usize,
    ) -> String {
        if matches!(native.name, "all_" | "any_") {
            self.piece.rules = true;
            let args = evaluation(call)
                .map(|(_, arg)| self.argument(arg, &Repr::Scalar("bool"), depth))
                .collect::<Vec<_>>()
                .join(", ");
            return format!("{{ let values = &[{args}]; {} }}", native.rust);
        }
        let hold = call.hold(false) != Hold::No || call.arguments.iter().any(|a| a.last);
        let tolerance = native.name == "eq_"
            && call.arguments.iter().any(|a| {
                signature
                    .parameters
                    .get(a.parameter)
                    .is_some_and(|p| p.configuration && natives::is_tolerance(&p.name))
                    && !natives::zero_tolerance(a.literal)
            });
        let mut before = String::new();
        let mut values = vec![String::new(); call.arguments.len()];
        let mut parameters = vec![String::new(); call.arguments.len()];
        for (index, argument) in evaluation(call) {
            let Some(parameter) = signature.parameters.get(argument.parameter) else {
                return self.missing_for(at, &reasons::EXPANDED_ARGUMENT, None);
            };
            if !tolerance
                && native.name == "eq_"
                && parameter.configuration
                && natives::is_tolerance(&parameter.name)
            {
                continue;
            }
            let Some((rust_ty, mut operand)) =
                self.native_operand(argument, (native, &parameter.ty), at, depth)
            else {
                return String::new();
            };
            if hold {
                let temporary = format!("temp{}", index + 3);
                let _ = write!(before, "let {temporary}: {rust_ty} = {operand}; ");
                operand = temporary;
            }
            let name = native.operand(argument.parameter, &parameter.name);
            parameters[index] = format!("{name}: {rust_ty}");
            values[index] = operand;
        }
        let ordered = |parts: &[String]| {
            call.order
                .iter()
                .map(|&index| parts[index].as_str())
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        };
        self.piece.rules |= native.uses_rules();
        self.piece.fails |= native.fails;
        let body = if tolerance {
            self.piece.rules = true;
            format!("{}(lhs, rhs, abs, rel)", native.tolerance_body())
        } else {
            native.rust.to_string()
        };
        let params = ordered(&parameters);
        let values = ordered(&values);
        // Call arguments evaluate outside the closure, so a return or
        // failure from an operand still exits the surrounding node.
        let mut result = format!("(|{params}| {{ {body} }})({values})");
        if tolerance {
            let at = place(self.lowered, self.module, at);
            result =
                format!("{result}.map_err(|fault| ::hgl_engine::Fault::new(fault.code(), {at}))?");
        }
        if native.fails {
            let at = place(self.lowered, self.module, at);
            result = format!("{result}.map_err(|fault| crate::failed(fault, {at}))?");
        }
        // OPS-7. The rules say in words why one of these two fails.
        if matches!(native.name, "int_in_bytes" | "bytes_of_int") {
            return format!(
                "{{ {before}match {result} {{ Ok(temp3) => {OUTCOME}::Ok(temp3), \
                 Err(temp3) => {OUTCOME}::Err({ERROR}::made({STR}::from(temp3.message()), \
                 Some({STR}::from(temp3.code())))) }} }}"
            );
        }
        if native.gives_result() {
            // OPS-7, NUM-10. The failure that is a value keeps the place of its operation.
            self.piece.fails = true;
            let at = place(self.lowered, self.module, at);
            result = format!("{result}.map_err(|fault| crate::failed(fault, {at}))");
        }
        match native.result {
            "str" => result = format!("::hgl_engine::types::Str::from({result})"),
            "result<str, error>" => result.push_str(".map(::hgl_engine::types::Str::from)"),
            PAIR => {
                let both = together(["temp1", "temp2"].map(str::to_owned).into_iter());
                result = format!("{{ let (temp1, temp2) = {result}; {both} }}");
            }
            _ => {}
        }
        if native.gives_result() {
            result = format!("{OUTCOME}::from({result})");
        }
        format!("{{ {before}{result} }}")
    }

    /// The type of the parameter `declared` of `native`, and the Rust of its `argument`: a
    /// scalar, the null or the value of a `T?`, a member of one of core's enums, or of a
    /// list its length. `None` where it is declined, at `at`.
    fn native_operand(
        &mut self,
        argument: &hgl_lower::code::Argument,
        (native, declared): (&Native, &Type),
        at: Location,
        depth: usize,
    ) -> Option<(String, String)> {
        let ty = match declared {
            Type::Nullable(_) => declared,
            _ => argument.fits.as_ref().unwrap_or(&argument.held),
        };
        match (self.repr(ty), declared) {
            (Some(member @ Repr::Scalar(MEMBER)), _) => {
                let member = self.argument(argument, &member, depth);
                let ruled = self.ruled_member(declared, &member);
                if ruled.is_none() {
                    self.decline_for(at, &reasons::ENUM_ARGUMENT, None);
                }
                ruled
            }
            (Some(scalar @ Repr::Scalar(_)), _) => {
                Some((scalar.text(), self.argument(argument, &scalar, depth)))
            }
            (Some(optional @ Repr::Optional(_)), Type::Nullable(_)) if optional.copied() => {
                Some((optional.text(), self.argument(argument, &optional, depth)))
            }
            // IDX-10. The walk of a slice reads no entry.
            (Some(Repr::Elements(_)), Type::List { .. }) if native.name == "slice_walk" => {
                let list = self.list(&argument.value, false, depth);
                Some(("usize".to_owned(), format!("({list}).len()")))
            }
            _ => {
                let argument = format!("`{ty}` of `{}`", native.name);
                self.decline_for(at, &reasons::ARGUMENT_TYPE, Some(&argument));
                None
            }
        }
    }

    /// LEX-7, TYPE-1, TYPE-14. Write decoded literals with their Rust types.
    fn literal(&mut self, literal: &Literal, repr: Option<&Repr>, at: Location) -> String {
        let mut held = repr;
        while let Some(Repr::Optional(of) | Repr::Published(of)) = held {
            held = Some(of);
        }
        match literal {
            // EXPR-5. An integer written where an f64 is expected.
            Literal::Int(value) if matches!(held, Some(Repr::Scalar("f64"))) => {
                format!("({value}_i64 as f64)")
            }
            Literal::Int(value) => format!("{value}_i64"),
            // GEN-8, GEN-13. A computed argument can be non-finite. Only
            // finite floats have a Debug spelling usable as a Rust literal.
            Literal::Float(value) if value.is_nan() => "f64::NAN".into(),
            Literal::Float(value) if *value == f64::INFINITY => "f64::INFINITY".into(),
            Literal::Float(value) if *value == f64::NEG_INFINITY => "f64::NEG_INFINITY".into(),
            Literal::Float(value) => format!("{value:?}_f64"),
            Literal::Bool(value) => value.to_string(),
            Literal::Null => {
                let ty = match repr {
                    Some(Repr::Optional(of) | Repr::Published(of)) => of.text(),
                    _ => "()".to_owned(),
                };
                format!("None::<{ty}>")
            }
            _ => crate::graphs::scalar_literal(literal)
                .unwrap_or_else(|| self.missing_for(at, &reasons::LITERAL, None)),
        }
    }

    /// TIME-1, TIME-7. Read the endpoint at the point the value is needed.
    pub(super) fn read(&mut self, local: LocalId, at: Location) -> String {
        match self.bindings[local].role {
            Role::Input | Role::Out => {
                if let Some(list) = self.window_list(local, at) {
                    return list;
                }
                if let Some(read) = self.read_keyed(local, at) {
                    return read;
                }
                if let Some(read) = self.whole_entries(local, at) {
                    return format!("{PATH}::dict({read})");
                }
                if let Some(read) = self.read_nullable(local, at) {
                    return read;
                }
                let binding = &self.bindings[local];
                if let Some(read) = self.read_composite(local, at) {
                    return read;
                }
                let view = self.view(local);
                let owns = crate::graphs::text_payload(self.lowered.program, &binding.ty)
                    || failure_type(self.lowered.program, &binding.ty).is_some();
                let how = if owns { "cloned" } else { "copied" };
                self.take(format!("{view}.value().{how}()"), "value.unset_read", at)
            }
            Role::Setting | Role::Plain | Role::Cell => {
                let name = self.name(local);
                if self.buffers.contains(&local) {
                    return format!("::hgl_engine::types::Str::from({name}.as_str())");
                }
                match self.repr(&self.bindings[local].ty) {
                    Some(repr) if repr.copied() => name,
                    // `None` where a node has the engine's form of it.
                    _ => format!("{name}.clone()"),
                }
            }
            _ => self.missing_for(at, &reasons::CAPABILITY_READ, None),
        }
    }

    /// TIME-3, TIME-9. These are queries in the body, independent of
    /// subscription. For modified([]) the IR already supplies true in the
    /// body of the handler that selects it.
    fn ask(
        &mut self,
        operation: EndpointOperation,
        locals: Option<&[LocalId]>,
        at: Location,
    ) -> String {
        let Some(node) = self.node else {
            return self.missing_for(at, &reasons::QUESTION_OUTSIDE, None);
        };
        let all: Vec<_> = node.inputs.iter().map(|input| input.local).collect();
        let selected = locals.unwrap_or(&all);
        match operation {
            EndpointOperation::Valid => format!("({})", self.valid(selected)),
            EndpointOperation::AllValid => self.all_valid(selected, at),
            EndpointOperation::Modified if locals == Some(&[]) => {
                format!("!({})", self.modified(&all))
            }
            EndpointOperation::Modified => self.modified(selected),
            EndpointOperation::IsActive if let [local] = selected => node
                .inputs
                .iter()
                .any(|input| input.local == *local && input.active)
                .to_string(),
            _ => self.missing_for(at, &reasons::ENDPOINT_QUESTION, Some(operation.name())),
        }
    }

    /// ERR-12. A test reads the declared nullable even after narrowing
    /// and still evaluates an operand whose presence is already known.
    fn test_null(&mut self, value: &Value, equal: bool, tested: Tested, depth: usize) -> String {
        let test = if equal { "is_none" } else { "is_some" };
        match tested {
            // TIME-9. No need to read the whole of a composite.
            Tested::Binding(local) if let Some(null) = self.tested_null(local, value.at) => {
                if equal { null } else { format!("(!{null})") }
            }
            Tested::Binding(local) => format!("({}).{test}()", self.read(local, value.at)),
            Tested::Optional => format!("({}).{test}()", self.value(value, depth)),
            Tested::Null | Tested::Present => {
                let operand = self.value(value, depth);
                let result = (tested == Tested::Null) == equal;
                format!("{{ let _ = {operand}; {result} }}")
            }
        }
    }

    /// Declines with a refusal of the catalogue, and gives the empty text of what is not
    /// written.
    pub(super) fn missing_for(
        &mut self,
        at: Location,
        reason: &'static Reason,
        detail: Option<&str>,
    ) -> String {
        self.decline_for(at, reason, detail);
        String::new()
    }

    /// The same in free text, for the files whose refusals have no name yet.
    pub(super) fn missing(&mut self, at: Location, what: impl std::fmt::Display) -> String {
        self.decline(at, what);
        String::new()
    }
}

/// ERR-17.3. What follows a call at the place `at` of `function`: a false `expect` of it
/// fails at the call, and the report names its own line too.
pub(crate) fn called_at(function: &Function, at: &str) -> String {
    if function.checks.is_empty() || function.raises != Raises::Fails {
        return String::new();
    }
    format!(".map_err(|fault| fault.called_at({at}))")
}

/// EXPR-18. Read the compound assignment receiver after the right operand.
pub(super) fn evaluation(call: &Call) -> impl Iterator<Item = (usize, &hgl_lower::code::Argument)> {
    let args = call.arguments.iter().enumerate();
    args.clone()
        .filter(|(_, a)| !a.last)
        .chain(args.filter(|(_, a)| a.last))
}
