//! Writes a call of value code as C++: of a value function of the
//! program or an instance of one, of an HGL candidate of an operator,
//! and of a native candidate or a native function of core, which the
//! runtime library defines (NATIVE-7). Part of the transpiler, the last
//! stage.
//!
//! `hgl_lower::code::Call` says what a call calls, what each parameter is
//! given and how, in the order it is evaluated, and what one left out is
//! given (UNIT-7, UNIT-8). This module writes that. A `var` parameter is
//! given the place its argument names (FN-15), including in an expression.
//! Shared places, elements of a `list<bool>` and abstract fields read by
//! another argument use copies written back in parameter order.
//!
//! An inline computed spread supplies the arguments selected by the
//! analyser's passes (FN-19, CTRL-16). A skipped entry leaves the
//! ordinary argument-binding and default rules to apply.
//!
//! A native's generic arguments are its template's (`runtime`'s naming
//! scheme): each type, and each constant, an enum's member among them,
//! `div__f64_f64<::hglrt::ZeroPolicy::nan>`. A candidate of an operator
//! whose candidates are told apart by what they give (OPS-4: `convert`)
//! that takes the value alone is named by the type it is given, and is
//! a template whose first argument is the type it gives,
//! `convert_i64<::hgraph::Float>`, as the library names them.
//! The same binding serves a named, symbolic or lifted call (OPS-1,
//! NUM-8). The provider keeps zero policies (NUM-3, NUM-9, NUM-12),
//! tolerance (NUM-4, NUM-5, NUM-11), and full comparison (NUM-6).
//! The declared result type preserves ordinary checked-division data
//! and IEEE values (NUM-10, ERR-11). The conversion's result and
//! template arguments keep its selected policy (OPS-7, OPS-8).
//! Duration arithmetic (OPS-10, OPS-13) and tenor arithmetic, comparison,
//! movement primitives and text (TEN-1, TEN-2, TEN-3, TEN-4, TEN-9)
//! use the selected binding in the same way.
//! So does core's `compare_<S>` of two values typed as one abstract
//! struct (OPS-14): `compare__S_S<Leg>`, which compares at run time the
//! structs the two hold, given the `compare_` that the program declares for
//! each type it reaches (`equality`).
//! `len`, `has`, `in` and `keys` of a set or a dictionary input ask the
//! input, and make no value of it (COLL-1 to COLL-3, COLL-6, SET-1).
//! Core's `write` uses the ordinary native function binding, with its
//! stream and flush arguments (OUT-1, OUT-2).
//!
//! EXPR-2: C++ evaluates a call's arguments in no order it promises, so
//! where `Call::hold` says that an order shows each is a statement of its
//! own, in that order, in a lambda called where the call is written.

use hgl_analyser::PartEqualities;
use hgl_analyser::hir::{Argument, Body, Callee, Expr, ExprKind};
use hgl_analyser::{
    Argument as GenericArgument, ConstantValue, DeclarationKind, Detail, NamedKind, OperatorRef,
    Program, Role, Scalar, Signature, Type,
};
use hgl_diagnostics::Location;
use hgl_lower::calls::DefaultValue;
pub(super) use hgl_lower::calls::may_fail;
use hgl_lower::code::{
    Argument as Given, Call, Endpoint, Hold, Instance, Open, Pass, Scoped, Source, Stop, Target,
    Value as Code, entries_list,
};
use hgl_lower::instances::CallableLimit;
use hgl_lower::reasons::Reason;
use hgl_lower::types::{fixed_list_size, inherited, plain_arguments};

use crate::runtime;

use super::Emitter;
use super::anonymous::anonymous_signature;
use super::equality::{Written, from_entries};
use super::expressions::integer_literal;
use super::names;
use super::nodes::{Kind, Role as Place};
use super::reasons;
use super::statements::Scope;
use super::types::enum_member;
use super::values::in_one_block;

/// An argument as C++, as a call that holds its arguments declares it.
struct Held {
    /// Its value, or the place that a `var` parameter takes.
    text: String,
    /// The type it is held as: that of a place given as it is, `auto&`.
    ty: String,
    /// What holds the indices of a place, before the next argument.
    before: String,
}

impl Held {
    /// A value of the C++ type `ty`.
    fn new(text: String, ty: impl Into<String>) -> Self {
        Self {
            text,
            ty: ty.into(),
            before: String::new(),
        }
    }
}

impl Emitter<'_> {
    /// Reports the missing instance at the call that asks for it.
    pub(super) fn missing_instance(
        &mut self,
        at: Location,
        callee: &Callee,
        arguments: &[Argument],
        otherwise: &Reason,
    ) -> String {
        self.callable_refusal(at, callee, arguments)
            .unwrap_or_else(|| self.missing_reason(at, otherwise))
    }

    /// Reports a specialization limit if this call reached one.
    fn callable_refusal(
        &mut self,
        at: Location,
        callee: &Callee,
        arguments: &[Argument],
    ) -> Option<String> {
        let limit = self
            .instances
            .callable_limit(self.program, callee, arguments)?;
        Some(self.limited(at, callee.declaration()?, limit))
    }

    /// A handler's contextual input or output payload is a checked read,
    /// even when the HIR represents it as a local (TIME-7, EXPR-2).
    pub(super) fn may_fail_here(&self, value: &Expr) -> bool {
        hgl_lower::code::Reads::may_fail_here(self, value)
    }

    /// What reports that `limit` declined the instance of `declaration`.
    fn limited(
        &mut self,
        at: Location,
        (module, declaration): (usize, usize),
        limit: CallableLimit,
    ) -> String {
        let name = &self.program.modules[module].declarations[declaration].name;
        let limits = self.instances.callable_limits();
        let (reason, count) = match limit {
            CallableLimit::Total => (&reasons::CALLABLE_TOTAL_LIMIT, limits.total),
            CallableLimit::Size => (&reasons::CALLABLE_SIZE_LIMIT, limits.size),
            CallableLimit::Depth => (&reasons::CALLABLE_DEPTH_LIMIT, limits.depth),
            CallableLimit::Growth => (&reasons::CALLABLE_GROWTH_LIMIT, limits.growth),
        };
        self.missing_reason(at, reasons::with(reason, &[name, &count]))
    }

    /// The call `call`, written at `at`, as C++ (FN-5, NATIVE-7).
    /// EXPR-21, COLL-6: membership calls the selected `in_` implementation
    /// in entry, collection order, including for dictionary entries.
    pub(super) fn call(&mut self, scope: &mut Scope, call: &Call, at: Location) -> String {
        if let Some(refused) = self.refuses_own_window(scope, call, at) {
            return refused;
        }
        if !self.converts(call) {
            return "0".to_string();
        }
        let Some(called) = self.called_value(scope, call, at) else {
            return "0".to_string();
        };
        let Some(described) = self.given_descriptions(call, at) else {
            return "0".to_string();
        };
        let written = self.value_call(scope, call, (&called, described), at);
        self.lent(call, written)
    }

    /// TYPE-8, TYPE-14, UNIT-8: whether each argument can be converted from
    /// or to an `any` where its parameter asks. Each that cannot is reported.
    fn converts(&mut self, call: &Call) -> bool {
        let mut converts = true;
        for argument in &call.arguments {
            let given = &argument.value;
            converts &= argument
                .fits
                .as_ref()
                .is_none_or(|fits| self.check_any_type(fits, &given.ty, given.null_only, given.at));
        }
        converts
    }

    /// The C++ function that `call` calls. `None` for one not written, which
    /// is reported.
    fn called_value(&mut self, scope: &Scope, call: &Call, at: Location) -> Option<String> {
        let program = self.program;
        let target = match &call.target {
            Ok(target) => target,
            Err(open) => {
                let reason = match open {
                    Open::Required => &reasons::REQUIRED_CALL,
                    Open::Parameter => &reasons::UNRESOLVED_FUNCTION_ARGUMENT,
                    Open::Unread => &reasons::VALUE_CALL,
                };
                self.missing_reason(at, reason);
                return None;
            }
        };
        if let Target::Anonymous(function) = target {
            if !function.template.value {
                self.missing_reason(at, &reasons::TEMPORAL_CALL_IN_VALUE_CODE);
                return None;
            }
            let slots: Vec<_> = call
                .arguments
                .iter()
                .filter(|arg| arg.pass == Pass::Refer && scope.window_list(&arg.value))
                .map(|arg| arg.parameter)
                .collect();
            return self.anonymous_helper(function, &anonymous_signature(function), None, &slots);
        }
        let (module, declaration) = call.declaration?;
        let declared = &program.modules[module].declarations[declaration];
        let Some(Detail::Callable(signature)) = program.modules[module].details.get(declaration)
        else {
            self.missing_reason(at, &reasons::VALUE_CALL);
            return None;
        };
        let generics = &plain_arguments(signature, &call.generics)[..];
        match declared.kind {
            DeclarationKind::Function(Role::Value)
            | DeclarationKind::Implementation(Role::Value, _) => {
                let suffix = match call.instance {
                    Instance::Single => None,
                    Instance::Made(position) => Some(self.instances.at(position)?.suffix.clone()),
                    Instance::Missing(Some(limit)) => {
                        self.limited(at, (module, declaration), limit);
                        return None;
                    }
                    Instance::Missing(None) => {
                        self.missing_reason(at, &reasons::VALUE_CALL_INSTANCE);
                        return None;
                    }
                };
                let name = names::function(program, module, declaration, suffix.as_deref());
                self.piece.reach.uses.insert((module, declaration, suffix));
                Some(name)
            }
            DeclarationKind::NativeCandidate(Role::Value, operator) => {
                // OPS-2: core's structural `==` of a value a part of which
                // has an equality the program declares compares that part by
                // it (`equality`): a lambda is called in the native's place.
                if let [GenericArgument::Type(compared)] = generics
                    && program.structural_equality() == Some((module, declaration))
                {
                    match self.structural_equality(compared, call.tests, at) {
                        Written::Same => {}
                        Written::Lambda(lambda) => return Some(lambda),
                        Written::Refused => return None,
                    }
                }
                let name = self.native_candidate(
                    (module, declaration),
                    signature,
                    operator,
                    generics,
                    at,
                )?;
                // OPS-14: core's comparison of two values of an abstract
                // struct is given what the program declares for their parts.
                if Some(module) == program.core()
                    && declared.name == "compare_"
                    && let [GenericArgument::Type(parent)] = generics
                {
                    self.parent_order(name, parent, call.tests, at)
                } else {
                    Some(name)
                }
            }
            // NATIVE-7: a native of the program's own is called in its
            // module's provider.
            DeclarationKind::NativeFunction(Role::Value) if Some(module) != program.core() => {
                match self.natives.function(program, module, declaration) {
                    // A function of the declaring module's converts what
                    // crosses (`natives`).
                    Ok(_) if super::provider::crosses(signature) => {
                        self.piece.reach.uses.insert((module, declaration, None));
                        let name = names::function(program, module, declaration, None);
                        Some(once(&name))
                    }
                    Ok(name) => {
                        self.piece.natives.insert(module);
                        Some(once(&name))
                    }
                    Err(why) => {
                        self.missing_reason(
                            at,
                            reasons::with(&reasons::NATIVE_FUNCTION, &[&declared.name, &why]),
                        );
                        None
                    }
                }
            }
            DeclarationKind::NativeFunction(Role::Value) => {
                let Some((name, first)) = self.provided(module, declaration) else {
                    self.missing_reason(
                        at,
                        reasons::with(&reasons::NATIVE_FUNCTION, &[&declared.name, &""]),
                    );
                    return None;
                };
                let name = names::native(&name);
                // TIME-9: the adapter deduces its view types from the borrows.
                let mut parameters = signature.parameters.iter();
                if parameters.any(|p| matches!(p.ty, Type::Endpoint(_))) {
                    Some(name)
                } else {
                    self.templated(&name, &first, generics, at)
                }
            }
            _ => {
                self.missing_reason(at, &reasons::TEMPORAL_CALL_IN_VALUE_CODE);
                None
            }
        }
    }

    /// COLL-2, TIME-9a.3: only core's dictionary membership operation
    /// can use a checked dictionary view in place of its first argument.
    fn is_structural_book_call(&self, call: &Call) -> bool {
        let Some((module, index)) = call.declaration else {
            return false;
        };
        Some(module) == self.program.core()
            && names::provider(self.program, self.operations, module, index)
                .is_some_and(|(name, _)| name == "has_dict_K__V__K")
    }

    /// COLL-2, TIME-9a.3, EXPR-2: checked dictionary view for the `store`
    /// argument of core's `has`, evaluated at its turn in argument order.
    fn structural_book(&mut self, scope: &mut Scope, book: &Code) -> Option<String> {
        if !matches!(book.ty, Type::Dict { .. }) {
            return None;
        }
        if let Some(local) = book.local() {
            self.structure_read_view(scope, &super::given::local_leaf(book, local))
        } else {
            self.structure_read_view(scope, book.expression()?)
        }
    }

    /// TIME-1, COLL-1 to COLL-3, COLL-6, SET-1: a call of core's `len`, `has`,
    /// `in` or `keys` with a set or a dictionary input of the node needs no copy of
    /// it. Gives the parameter that takes the input, the input checked as a whole
    /// read is, and the library's function that asks it. A key other than a scalar
    /// or an enum is still looked up in a copy, whose `==` its type can declare
    /// (COLL-11).
    fn input_question(
        &mut self,
        scope: &Scope,
        call: &Call,
    ) -> Option<(usize, String, &'static str)> {
        if !matches!(self.kind(), Some(Kind::Hook(_) | Kind::Lifted)) || call.stop.is_some() {
            return None;
        }
        let program = self.program;
        let (module, index) = call.declaration?;
        if Some(module) != program.core() {
            return None;
        }
        let declared = &program.modules[module].declarations[index];
        let (parameter, asked, looks_up) = if matches!(
            declared.kind,
            DeclarationKind::Implementation(Role::Value, _)
        ) {
            let Some(Detail::Callable(signature)) = program.modules[module].details.get(index)
            else {
                return None;
            };
            // COLL-6: an entry of a dictionary, a key with its value, is
            // compared with the value held.
            if declared.name != "in_" || matches!(signature.parameters[0].ty, Type::Tuple(_)) {
                return None;
            }
            (1, "::hglrt::in_input", true)
        } else {
            let (name, _) = names::provider(program, self.operations, module, index)?;
            match name.as_str() {
                "len_set_T_" | "len_dict_K__V_" => (0, "::hglrt::len_input", false),
                "has_set_T__T" | "has_dict_K__V__K" => (0, "::hglrt::has_input", true),
                "keys_dict_K__V_" => (0, "::hglrt::keys_input", false),
                _ => return None,
            }
        };
        let mut arguments = call.arguments.iter();
        let argument = arguments.find(|argument| argument.parameter == parameter)?;
        if !matches!(argument.source, Source::Written)
            || !matches!(argument.pass, Pass::Value | Pass::Refer)
        {
            return None;
        }
        let local = argument.value.local()?;
        if self.role(local) != Place::Input || self.input_reader(local).is_some() {
            return None;
        }
        let ty = &scope.body.locals[local].ty;
        let (Type::Set(key) | Type::Dict { key, .. }) = ty else {
            return None;
        };
        let plain = match &**key {
            Type::Scalar(scalar) => *scalar != Scalar::Any,
            Type::Named {
                kind: NamedKind::Enum,
                ..
            } => true,
            _ => false,
        };
        // TIME-9a.3: one with no whole value has a reader of its own (`given`).
        if (looks_up && !plain) || self.keeps_given(ty) || self.temporal_schema_of(ty).is_none() {
            return None;
        }
        let view = self.view(&scope.body.locals, local)?;
        Some((parameter, format!("::hglrt::readable_input({view})"), asked))
    }

    /// The call of `called` with the arguments of `call`, in the order that
    /// lowering gives (EXPR-2), after the descriptions of types that a
    /// generic native function takes (`described`). FN-15: the lambda completes
    /// any writebacks before the surrounding expression receives the result.
    fn value_call(
        &mut self,
        scope: &mut Scope,
        call: &Call,
        (called, described): (&str, Vec<String>),
        at: Location,
    ) -> String {
        let mut borrowed = self.borrowed_arguments(scope, call);
        let mut called = called;
        if let Some((parameter, input, asked)) = self.input_question(scope, call) {
            borrowed.insert(parameter, input);
            called = asked;
        }
        let structural_book = call.stop.is_none() && self.is_structural_book_call(call);
        let mut copied = vec![false; call.arguments.len()];
        let mut written = Vec::new();
        let bound = call
            .stop
            .as_ref()
            .map_or(call.arguments.len(), |stop| stop.0);
        for (argument, copied) in call.arguments[..bound].iter().zip(&mut copied) {
            if let Some(view) = borrowed.remove(&argument.parameter) {
                scope.read = true;
                scope.acted = true;
                written.push(Held::new(view, "auto"));
                continue;
            }
            if structural_book
                && argument.parameter == 0
                && matches!(argument.source, Source::Written)
                && let Some(view) = self.structural_book(scope, &argument.value)
            {
                called = "::hglrt::structural_has";
                written.push(Held::new(view, "auto"));
                continue;
            }
            *copied = self.copies_place(argument);
            match self.argument(scope, argument, *copied, at) {
                Some(given) => written.push(given),
                None => return "0".to_string(),
            }
        }
        if let Some((_, at, stop)) = &call.stop {
            let reason = match stop {
                Stop::Capture => &reasons::ANONYMOUS_CALL_CAPTURE,
                Stop::Unplaced => &reasons::VALUE_PACK_ARGUMENT,
                Stop::Pack => &reasons::VALUE_CALL_PACK,
                Stop::Recursive => &reasons::RECURSIVE_DEFAULT,
                Stop::Missing(name) => {
                    return self.missing_reason(
                        *at,
                        reasons::with(&reasons::MISSING_CALL_ARGUMENT, &[name]),
                    );
                }
            };
            return self.missing_reason(*at, reason);
        }
        scope.acted = true;
        // ERR-17.3: finish even a single fallible argument before entering
        // the callee's location. Preserve lowering's copy and ordering rules.
        let placed = self.position.is_some() && call.arguments.iter().any(|arg| arg.fails());
        // FN-15: the view of a part is a temporary, which the `E&` of a native
        // that writes it does not take. The whole output is a variable.
        let lends_part = call.arguments.iter().any(|argument| {
            matches!(argument.pass, Pass::Endpoint(lent)
                if lent.native && lent.writes && !matches!(lent.of, Endpoint::Whole(_)))
        });
        let hold = match call.hold(copied.contains(&true)) {
            Hold::No if placed || lends_part => Hold::InTurn,
            hold => hold,
        };
        // FN-18: each argument stands in its parameter's slot, those of the
        // braces included, whatever the order they are written in.
        let joined = |given: Vec<String>| {
            let given = call.order.iter().map(|&index| {
                // The key, read or held, is checked where the operation is
                // called: after the arguments, before the operation runs.
                if call.arguments[index].key {
                    super::store::checked(&given[index])
                } else {
                    given[index].clone()
                }
            });
            (described.iter().cloned().chain(given))
                .collect::<Vec<_>>()
                .join(", ")
        };
        if hold == Hold::No {
            let given = written.into_iter().map(|given| given.text).collect();
            return self.located_call(call.site, format!("{called}({})", joined(given)));
        }
        // C++ evaluates a call's arguments in no order it promises, so each
        // is a statement of its own, before the call; a lambda called where
        // the call is gives them a block to be in.
        //
        // A place is held by a reference to it, and what something else
        // holds by a `const` reference; any other value as it is, so that
        // nothing it is part of is gone before the call: `[7][0]` is an
        // element of a list that ends with its statement. Each value is
        // held as its own type, never as `auto` of what was read: an
        // element of a `list<bool>` is read as the vector's reference to
        // its bit, which a later argument could change.
        //
        // FN-15: an endpoint that a native writes is held by `auto&&`, which is
        // not `const`: it refers to the result, or to the evaluation that holds
        // its writes, and keeps the view of a part, a temporary. One that the
        // native only reads has a `const` reference (TIME-9). Both stand in the
        // order written (EXPR-2).
        //
        // FN-15: every place is looked up after the last argument. A copied
        // one is a mutable local of its own, passed to the callee, and
        // written back in parameter order on both normal return and failure.
        let mut steps = String::new();
        let mut places = String::new();
        let mut writebacks: Vec<(usize, String, String)> = Vec::new();
        let mut given = Vec::new();
        for ((argument, copied), Held { text, ty, before }) in
            call.arguments.iter().zip(copied).zip(written)
        {
            steps.push_str(&before);
            let name = names::temporary("argument", self.temporary());
            if argument.pass.assigns() {
                places.push_str(&format!("{ty} {name} = {text}; "));
                if copied {
                    writebacks.push((argument.parameter, text, name.clone()));
                }
            } else if matches!(argument.pass, Pass::Endpoint(lent) if lent.native && lent.writes) {
                steps.push_str(&format!("{ty}&& {name} = {text}; "));
            } else if argument.last {
                places.push_str(&format!("const {ty}& {name} = {text}; "));
            } else if hold == Hold::AsValue
                && argument.pass == Pass::Refer
                && scope.window_list(&argument.value)
                && argument.held == argument.value.ty
            {
                let library = crate::runtime::NAMESPACE;
                steps.push_str(&format!(
                    "const auto& {name} = ::{library}::list_operand_snapshot({text}); "
                ));
            } else {
                let reference = match argument.pass {
                    Pass::Endpoint(lent) => lent.native,
                    Pass::Refer => hold == Hold::InTurn,
                    _ => false,
                };
                let reference = if reference { "&" } else { "" };
                steps.push_str(&format!("const {ty}{reference} {name} = {text}; "));
            }
            given.push(name);
        }
        steps.push_str(&places);
        let written = self.located_call(call.site, format!("{called}({})", joined(given)));
        if writebacks.is_empty() {
            return format!("[&] {{ {steps}return {written}; }}()");
        }
        // FN-15: "a call with several gives each place its value in the
        // order of the parameters", and a failure leaves each place holding
        // what its parameter held when it failed.
        writebacks.sort_by_key(|(parameter, ..)| *parameter);
        let writeback = names::temporary("writeback", self.temporary());
        let mut commit = String::new();
        for (_, place, name) in writebacks {
            commit.push_str(&format!("{place} = ::std::move({name}); "));
        }
        if call.gives {
            let run = names::temporary("call", self.temporary());
            let result = names::temporary("result", self.temporary());
            format!(
                "[&] {{ {steps}auto {writeback} = [&] {{ {commit}}}; auto {run} = [&] {{ try {{ return {written}; }} catch (...) {{ {writeback}(); throw; }} }}; auto {result} = {run}(); {writeback}(); return {result}; }}()"
            )
        } else {
            format!(
                "[&] {{ {steps}auto {writeback} = [&] {{ {commit}}}; try {{ {written}; }} catch (...) {{ {writeback}(); throw; }} {writeback}(); }}()"
            )
        }
    }

    /// FN-15: whether the callee changes a copy of the place `argument`,
    /// which is written back. Lowering asks it of two places under one local.
    /// The target needs it of an element of an unsized `list<bool>`, whose
    /// element is a bit proxy and no `bool&`, and of a field of an abstract
    /// struct beside an argument that reads its local. TYPE-5: such a field is
    /// a place in what the value holds alone, a copy it takes where another
    /// value shares it (`hglrt::owned`). C++ may take that place before the
    /// other argument copies the local, which would then share what the call
    /// changes.
    fn copies_place(&self, argument: &Given) -> bool {
        match argument.pass {
            Pass::CopyBack => true,
            Pass::Place { beside, .. } => argument.value.expression().is_some_and(|place| {
                bool_list_element(place) || (beside && abstract_field(self.program, place))
            }),
            _ => false,
        }
    }

    /// `argument` of a call at `at` as C++. `None` for one not written, which
    /// is reported.
    fn argument(
        &mut self,
        scope: &mut Scope,
        argument: &Given,
        copied: bool,
        at: Location,
    ) -> Option<Held> {
        let value = &argument.value;
        match argument.pass {
            Pass::Endpoint(lent) if lent.native => {
                return Some(Held::new(self.code_value(scope, value), "auto"));
            }
            Pass::Endpoint(lent) => return self.captured(scope, argument, lent.of),
            Pass::Place { .. } | Pass::CopyBack => {
                return self.given_place(scope, argument, copied);
            }
            _ => {}
        }
        let text = match &argument.source {
            Source::Written => self.code_value(scope, value),
            Source::Default(of) => self.default_value(of, value)?,
            Source::Null => "::std::nullopt".to_string(),
        };
        let at = match argument.source {
            Source::Default(_) => value.at,
            _ => at,
        };
        // TYPE-3, TYPE-6, TYPE-14: widen to the parameter's recursive
        // nullable before passing it through C++'s argument binding.
        let (text, adapted_ty) = if let Some(target) = &argument.fits {
            let is_null = matches!(argument.literal, Some(hgl_lower::simple::Simple::Null));
            self.adapt_recursive_nullable(target, &value.ty, is_null, at, text)?
        } else {
            (text, None)
        };
        // A copy names the type of what it reads first, and then its own.
        if argument.pass == Pass::Copy {
            self.held_type(&value.ty, at)?;
        }
        // FN-12: when sequencing a forwarded list, retain its actual
        // representation (owned list or immutable window view).
        let forwarded_list =
            argument.pass == Pass::Refer && scope.window_list(value) && argument.held == value.ty;
        let ty = match adapted_ty {
            Some(ty) => ty,
            None if forwarded_list => "auto".to_string(),
            None => self.held_type(&argument.held, at)?,
        };
        let text = match argument.pass {
            Pass::Entries => from_entries(&ty, &text, &value.ty),
            Pass::Copy => format!("{ty}({text})"),
            Pass::Constant => in_one_block(&ty, &text),
            _ => text,
        };
        Some(Held::new(text, ty))
    }

    /// The C++ name of `ty`, which an argument is held as.
    fn held_type(&mut self, ty: &Type, at: Location) -> Option<String> {
        let named = self.named_type(ty);
        if named.is_none() {
            self.missing_reason(at, reasons::with(&reasons::VALUE_TYPE, &[ty]));
        }
        named
    }

    /// A hidden FN-14 capture passes the selector itself, without checking
    /// its position or reading its payload (ERR-14).
    fn captured(&mut self, scope: &mut Scope, argument: &Given, of: Endpoint) -> Option<Held> {
        let at = argument.value.at;
        let (local, value) = match of {
            Endpoint::Held(local) => (local, Some(scope.local(local))),
            Endpoint::Whole(local) => (local, self.view(&scope.body.locals, local)),
            Endpoint::Part(_) | Endpoint::Other => (0, None),
        };
        let Some(value) = value else {
            self.missing_reason(at, &reasons::VALUE_CALL_ENDPOINT_CAPTURE);
            return None;
        };
        let ty = self.bound_child_type(&argument.held, at)?;
        // TIME-10, END-8: an observed list, or a row taken from one, is given
        // with the reader's standing to that list.
        let text = match self.taking_for(scope, local) {
            Some(taking) => format!("{ty}({value}, {taking})"),
            None => value,
        };
        Some(Held::new(text, ty))
    }

    /// A place given to a `var` parameter. FN-15: it is read "once every
    /// argument of the call is evaluated", one that replaces or grows its
    /// list included. An index that a later argument could change, or that
    /// may itself fail, is held in turn (`composites::held_place`).
    fn given_place(&mut self, scope: &mut Scope, argument: &Given, copied: bool) -> Option<Held> {
        let value = &argument.value;
        let place = value.expression().expect("a place stays typed");
        let ty = if copied {
            self.held_type(&value.ty, value.at)?
        } else {
            "auto&".to_string()
        };
        let written = if copied || matches!(argument.pass, Pass::Place { indexed: true, .. }) {
            self.held_place(scope, place, copied)
        } else {
            self.place(scope, place).map(|place| (String::new(), place))
        };
        let Some((before, text)) = written else {
            self.missing_reason(value.at, &reasons::VAR_ARGUMENT_PLACE);
            return None;
        };
        Some(Held { text, ty, before })
    }

    /// The default `value`, in the scope `of` (UNIT-7, UNIT-8).
    fn default_value(&mut self, of: &Scoped, value: &Code) -> Option<String> {
        self.pending.expanding.borrow_mut().push(of.of);
        let written = self.alone(&of.body, value.at, |emitter, scope| {
            emitter.code_value(scope, value)
        });
        self.pending.expanding.borrow_mut().pop();
        written
    }

    /// The runtime library's name for the native `declaration` of `module`
    /// with its leading template arguments, where it is core's and the library
    /// has it (NATIVE-7).
    fn provided(&self, module: usize, declaration: usize) -> Option<(String, Vec<String>)> {
        let (name, first) = names::provider(self.program, self.operations, module, declaration)?;
        let first = first.iter().map(ToString::to_string).collect();
        (self.provides)(&name).then_some((name, first))
    }

    /// The runtime library's function for the native candidate
    /// `declaration` of `module`, a candidate of `operator`, called with
    /// `generics` (NATIVE-7): its name, with the arguments of its
    /// template. `None` where the library has none, or one of the
    /// arguments is not written yet, which is reported at `at`.
    fn native_candidate(
        &mut self,
        (module, declaration): (usize, usize),
        signature: &Signature,
        operator: Option<OperatorRef>,
        generics: &[GenericArgument],
        at: Location,
    ) -> Option<String> {
        let program = self.program;
        let types: Vec<String> = signature
            .parameters
            .iter()
            .map(|parameter| parameter.ty.to_string())
            .collect();
        let declared = &program.modules[module].declarations[declaration].name;
        let shown = format!("{declared}({})", types.join(", "));
        let Some((name, mut first)) = self.provided(module, declaration) else {
            self.refuse(at, reasons::with(&reasons::NATIVE_CANDIDATE, &[&shown]));
            return None;
        };
        // OPS-4: candidates told apart by what they give take it first,
        // where they take the value alone.
        let told_apart = operator.is_some_and(|operator| told_apart_by_result(program, operator));
        if told_apart && signature.parameters.len() == 1 {
            let Some(gives) = given(signature) else {
                self.refuse(at, reasons::with(&reasons::NATIVE_CANDIDATE, &[&shown]));
                return None;
            };
            // OPS-4: the generic enum destination of `convert(i64)` is
            // already the first template argument. A fixed result is extra.
            if !matches!(gives, Type::Parameter { at, .. }
                if signature.generics.first().is_some_and(|generic| generic.at == *at))
            {
                let Some(gives) = self.named_type(gives) else {
                    self.refuse(at, reasons::with(&reasons::VALUE_TYPE, &[&gives]));
                    return None;
                };
                first.push(gives);
            }
        }
        self.templated(&names::native(&name), &first, generics, at)
    }

    /// `name` with the arguments of its template: `first`, and then each
    /// of `generics`, a type or a constant. `None` where one is not
    /// written yet, which is reported at `at`.
    fn templated(
        &mut self,
        name: &str,
        first: &[String],
        generics: &[GenericArgument],
        at: Location,
    ) -> Option<String> {
        let mut arguments: Vec<String> = first.to_vec();
        for argument in generics {
            let written = match argument {
                GenericArgument::Type(ty) => self.named_type(ty),
                GenericArgument::NoResult => None,
                GenericArgument::Constant(constant) => {
                    self.note_constant_enum(&constant.value);
                    constant_value(self.program, &constant.value)
                }
            };
            match written {
                Some(written) => arguments.push(written),
                None => {
                    match argument {
                        GenericArgument::Type(ty) => {
                            self.refuse(at, reasons::with(&reasons::VALUE_TYPE, &[ty]));
                        }
                        GenericArgument::NoResult => {
                            self.refuse(at, &reasons::NO_RESULT_TEMPLATE_ARGUMENT);
                        }
                        GenericArgument::Constant(constant) => {
                            self.refuse(
                                at,
                                reasons::with(
                                    &reasons::CONSTANT_TEMPLATE_ARGUMENT,
                                    &[&constant.text],
                                ),
                            );
                        }
                    }
                    return None;
                }
            }
        }
        if arguments.is_empty() {
            Some(name.to_string())
        } else {
            Some(format!("{name}<{}>", arguments.join(", ")))
        }
    }
}

impl Emitter<'_> {
    /// True where `value` is a call of a function that gives nothing:
    /// it stands as a statement as it is.
    pub(super) fn gives_nothing(&self, value: &Expr) -> bool {
        let ExprKind::Call { callee, .. } = &value.kind else {
            return false;
        };
        callee.has_result(self.program) == Some(false)
    }
}

/// True where `expr` names an element of an unsized `list<bool>`
/// (`std::vector<bool>`), whose element is a bit proxy rather than a
/// `bool&` (FN-15, TYPE-4). Fixed lists `list<bool, N>` use `std::array`
/// and already yield a `bool&`.
fn bool_list_element(expr: &Expr) -> bool {
    matches!(
        &expr.kind,
        ExprKind::Index { base, .. }
            if matches!(
                &base.ty,
                Type::List { element, size }
                    if fixed_list_size(size.as_ref()).is_none()
                        && **element == Type::Scalar(hgl_analyser::Scalar::Bool)
            )
    )
}

/// True where the place `place` is inside a field of an abstract struct,
/// at any depth (TYPE-3): the C++ class's `_place_` function gives it.
fn abstract_field(program: &Program, place: &Expr) -> bool {
    match &place.kind {
        ExprKind::Field { base, .. } => {
            matches!(&base.ty, Type::Named { module, declaration, kind: NamedKind::Struct, .. }
                if inherited(program, *module, *declaration))
                || abstract_field(program, base)
        }
        ExprKind::Index { base, .. } | ExprKind::NullRead { value: base, .. } => {
            abstract_field(program, base)
        }
        _ => false,
    }
}

/// A constant, a generic value argument (GEN-8), as a C++ constant
/// expression: an integer, a `bool`, or an enum's member. `None` for one
/// not written yet.
fn constant_value(program: &Program, value: &ConstantValue) -> Option<String> {
    match value {
        ConstantValue::Int(number) => Some(integer_literal(*number)),
        ConstantValue::Bool(flag) => Some(flag.to_string()),
        ConstantValue::Member(member) => {
            let (module, declaration) = member.of.as_ref()?.declared;
            Some(enum_member(program, module, declaration, &member.name))
        }
        _ => None,
    }
}

/// What a candidate of `signature` gives, a `result`'s success type for
/// one that gives a `result`.
fn given(signature: &Signature) -> Option<&Type> {
    match signature.result.as_ref()? {
        Type::Result { value, .. } => Some(value),
        other => Some(other),
    }
}

/// True where core's native candidates of `operator` are told apart by
/// what they give: two of them take the same types and give different
/// ones, as `convert(value: i64) -> f64` and `convert(value: i64) ->
/// bool` do (OPS-4).
fn told_apart_by_result(program: &Program, operator: OperatorRef) -> bool {
    let Some(core) = program.core() else {
        return false;
    };
    let module = &program.modules[core];
    let mut read: Vec<(Vec<&Type>, Option<&Type>)> = Vec::new();
    for (position, declared) in module.declarations.iter().enumerate() {
        let DeclarationKind::NativeCandidate(_, Some(found)) = declared.kind else {
            continue;
        };
        if found != operator {
            continue;
        }
        let Some(Detail::Callable(signature)) = module.details.get(position) else {
            continue;
        };
        let takes: Vec<&Type> = signature
            .parameters
            .iter()
            .map(|parameter| &parameter.ty)
            .collect();
        let gives = given(signature);
        if read
            .iter()
            .any(|(other, result)| *other == takes && *result != gives)
        {
            return true;
        }
        read.push((takes, gives));
    }
    false
}

impl Emitter<'_> {
    /// Write the omitted parameter's expression in its own lexical scope
    /// (UNIT-7, UNIT-8), including the locals of a statement block.
    pub(super) fn write_default(&mut self, default: &DefaultValue<'_>) -> Option<String> {
        self.alone(&default.body(), default.at, |emitter, scope| {
            emitter.expression(scope, default)
        })
    }

    /// What `write` writes of a default at `at` whose scope is `body`.
    pub(super) fn alone(
        &mut self,
        body: &Body,
        at: Location,
        write: impl FnOnce(&mut Self, &mut Scope) -> String,
    ) -> Option<String> {
        let mut scope = Scope::cold(self.program, body);
        // A default's local IDs do not index the caller's temporal readers.
        let temporal = self.temporal.take();
        let value = write(self, &mut scope);
        self.temporal = temporal;
        if !scope.before.is_empty() {
            self.refuse(at, &reasons::DEFAULT_FAILURE);
            return None;
        }
        Some(value)
    }
}

impl Emitter<'_> {
    /// The C++ type of the list of entries that `parameter` takes from
    /// `argument` ([`entries_list`]), or that list's type where the target
    /// does not name it.
    pub(super) fn entries_list(
        &mut self,
        parameter: &Type,
        argument: &Type,
    ) -> Option<Result<String, Type>> {
        let list = entries_list(parameter, argument)?;
        Some(self.named_type(&list).ok_or(list))
    }
}

/// The function `name` of a provider as it is called: in wiring, which can wire a
/// statement again, it is called once (FN-3, `hglrt/continuation.h`).
pub(super) fn once(name: &str) -> String {
    format!("::{}::provided<&{name}>", runtime::NAMESPACE)
}
