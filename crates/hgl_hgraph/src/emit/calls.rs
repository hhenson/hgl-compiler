//! Writes a call of value code as C++: of a value function of the
//! program or an instance of one, of an HGL candidate of an operator,
//! and of a native candidate or a native function of core, which the
//! runtime library defines (NATIVE-7). Part of the transpiler, the last
//! stage.
//!
//! Each parameter is given its argument, or what `hgl_lower` says one
//! left out is given (UNIT-8): a default, read with nothing in scope
//! (UNIT-7), or `null`. A `var` parameter is given the place its argument
//! names (FN-15), and a call that assigns places stands as a statement of
//! its own. An argument read from a place that the same call gives a
//! `var` parameter is a copy: "The call changes the place and no value"
//! (FN-15, the copy rule).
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
//! structs the two hold.
//! Core's `write` uses the ordinary native function binding, with its
//! stream and flush arguments (OUT-1, OUT-2).
//!
//! EXPR-2: the arguments are evaluated in the order written, and then
//! the defaults of those left out. C++ evaluates a call's arguments in
//! no order it promises, so where more than one of them may fail each
//! is a statement of its own, in that order, in a lambda called where
//! the call is written.

use hgl_analyser::hir::{Argument, Callee, Expr, ExprKind, Value};
use hgl_analyser::{
    Argument as GenericArgument, ConstantValue, DeclarationKind, Detail, NamedKind, OperatorRef,
    Program, Role, Signature, Type,
};
use hgl_diagnostics::Location;
use hgl_lower::calls::{DefaultValue, LeftOut, left_out, runtime_arguments};
pub(super) use hgl_lower::calls::{changes, may_fail};
use hgl_lower::copies::place_of;
use hgl_lower::instances::CallableLimit;
use hgl_lower::optimise::{constant_with_bytes, reads_no_parameter};
use hgl_lower::types::{fixed_list_size, inherited, unwidened};

use super::Emitter;
use super::anonymous::{anonymous_arguments, anonymous_signature};
use super::equality::Written;
use super::expressions::integer_literal;
use super::names;
use super::reasons;
use super::statements::Scope;
use super::types::enum_member;
use super::values::in_one_block;

/// The concrete signature and C++ name at a value call site.
struct ValueTarget<'a> {
    name: String,
    signature: &'a Signature,
    instance: Option<&'a hgl_lower::instances::Instance>,
    /// The declaration that owns any defaults (UNIT-8).
    callee: &'a Callee,
}

impl Emitter<'_> {
    /// Reports the missing instance at the call that asks for it.
    pub(super) fn missing_instance(
        &mut self,
        at: Location,
        callee: &Callee,
        arguments: &[Argument],
        otherwise: &str,
    ) -> String {
        self.callable_refusal(at, callee, arguments)
            .unwrap_or_else(|| self.missing(at, otherwise))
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
        let (module, declaration) = callee.declaration()?;
        let name = &self.program.modules[module].declarations[declaration].name;
        let (reason, count) = match limit {
            CallableLimit::Size => (&reasons::CALLABLE_SIZE_LIMIT, crate::CALLABLE_LIMITS.size),
            CallableLimit::Depth => (&reasons::CALLABLE_DEPTH_LIMIT, crate::CALLABLE_LIMITS.depth),
            CallableLimit::Growth => (
                &reasons::CALLABLE_GROWTH_LIMIT,
                crate::CALLABLE_LIMITS.growth,
            ),
        };
        Some(self.missing_reason(at, reasons::with(reason, &[name, &count])))
    }

    /// A handler's contextual input or output payload is a checked read,
    /// even when the HIR represents it as a local (TIME-7, EXPR-2).
    pub(super) fn may_fail_here(&self, value: &Expr) -> bool {
        if may_fail(value) {
            return true;
        }
        let mut checked_read = false;
        if self.temporal.is_some() {
            value.walk(&mut |expression| {
                if let ExprKind::Local(local) | ExprKind::Narrowed(local) = expression.kind {
                    checked_read |= self.role(local) == super::nodes::Role::Out
                        || self.input_reader(local).is_some();
                }
            });
        }
        checked_read
    }

    /// A call of `callee` with `arguments` as C++ (FN-5, NATIVE-7);
    /// `whole` is the call.
    pub(super) fn call(
        &mut self,
        scope: &mut Scope,
        callee: &Callee,
        arguments: &[Argument],
        whole: &Expr,
    ) -> String {
        let at = whole.at;
        // The first call a lifted helper writes is the one it lifts: those
        // among its defaults look their instances up.
        let selected = self.selected.take();
        // True for the call that is the whole of a statement.
        let statement = std::mem::take(&mut scope.statement_call);
        let text = match &whole.kind {
            ExprKind::Call { text, .. } => text.as_deref(),
            _ => None,
        };
        if let Some(renderer) = hgl_analyser::formatting::renderer(self.program, callee) {
            return self.format_call(scope, callee, renderer, arguments, text, whole);
        }
        if let Callee::Anonymous(function) = callee {
            if !function.template.value {
                return self.missing_reason(at, &reasons::TEMPORAL_CALL_IN_VALUE_CODE);
            }
            let signature = anonymous_signature(function);
            let Some(name) = self.anonymous_helper(function, &signature, None) else {
                return "0".to_string();
            };
            let Some(arguments) = anonymous_arguments(scope, function, arguments) else {
                return self.missing_reason(function.at, &reasons::ANONYMOUS_CALL_CAPTURE);
            };
            return self.value_call(
                scope,
                &arguments,
                whole,
                statement,
                ValueTarget {
                    name,
                    signature: &signature,
                    instance: None,
                    callee,
                },
            );
        }
        let program = self.program;
        let (module, declaration, generics) = match callee {
            Callee::Function {
                module,
                declaration,
                generics,
                ..
            }
            | Callee::Candidate {
                module,
                declaration,
                generics,
                ..
            } => (*module, *declaration, generics),
            Callee::Required { .. } => {
                return self.missing_reason(at, &reasons::REQUIRED_CALL);
            }
            Callee::Parameter { .. } => {
                return self.missing_reason(at, &reasons::UNRESOLVED_FUNCTION_ARGUMENT);
            }
            Callee::Anonymous(_)
            | Callee::DeferredOperator(_)
            | Callee::DeferredPackCall
            | Callee::DeferredValue
            | Callee::UnreadWithConnection
            | Callee::Unread => {
                return self.missing_reason(at, &reasons::VALUE_CALL);
            }
        };
        let declared = &program.modules[module].declarations[declaration];
        let Some(Detail::Callable(declared_signature)) =
            program.modules[module].details.get(declaration)
        else {
            return self.missing_reason(at, &reasons::VALUE_CALL);
        };
        // OPS-2: core's structural `==` of a value a part of which has an
        // equality the program declares compares that part by it
        // (`equality`): a lambda is called in the native's place.
        let structural = match (declared.kind, generics.as_slice()) {
            (
                DeclarationKind::NativeCandidate(Role::Value, _),
                [GenericArgument::Type(compared)],
            ) if program.structural_equality() == Some((module, declaration)) => {
                match self.structural_equality(compared, callee.test_candidates(), at) {
                    Written::Same => None,
                    Written::Lambda(lambda) => Some(lambda),
                    Written::Refused => return "0".to_string(),
                }
            }
            _ => None,
        };
        // What is called, and the signature its parameters are of: an
        // instance's has the call's generic arguments in place.
        let mut concrete = None;
        let (called, signature): (String, &Signature) =
            match declared.kind {
                DeclarationKind::Function(Role::Value)
                | DeclarationKind::Implementation(Role::Value, _) => {
                    if !self.instances.instanced_call(program, callee) {
                        self.piece.reach.uses.insert((module, declaration, None));
                        (
                            names::function(program, module, declaration, None),
                            declared_signature,
                        )
                    } else {
                        let instances = self.instances;
                        let Some(instance) = instances.called(program, callee, arguments, selected)
                        else {
                            return self.callable_refusal(at, callee, arguments).unwrap_or_else(
                                || self.missing_reason(at, &reasons::VALUE_CALL_INSTANCE),
                            );
                        };
                        self.piece.reach.uses.insert((
                            module,
                            declaration,
                            Some(instance.suffix.clone()),
                        ));
                        concrete = Some(instance);
                        (
                            names::function(program, module, declaration, Some(&instance.suffix)),
                            &instance.signature,
                        )
                    }
                }
                DeclarationKind::NativeCandidate(..) if structural.is_some() => {
                    (structural.unwrap_or_default(), declared_signature)
                }
                DeclarationKind::NativeCandidate(Role::Value, operator) => {
                    let Some(name) = self.native_candidate(
                        module,
                        declaration,
                        declared_signature,
                        operator,
                        generics,
                        at,
                    ) else {
                        return "0".to_string();
                    };
                    (name, declared_signature)
                }
                // NATIVE-7: a native of the program's own is called in its
                // module's provider.
                DeclarationKind::NativeFunction(Role::Value) if Some(module) != program.core() => {
                    match self.natives.function(program, module, declaration) {
                        // A function of the declaring module's converts
                        // what crosses (`natives`).
                        Ok(_) if super::provider::crosses(declared_signature) => {
                            self.piece.reach.uses.insert((module, declaration, None));
                            (
                                names::function(program, module, declaration, None),
                                declared_signature,
                            )
                        }
                        Ok(name) => {
                            self.piece.natives.insert(module);
                            (name, declared_signature)
                        }
                        Err(why) => {
                            return self.missing_reason(
                                at,
                                reasons::with(&reasons::NATIVE_FUNCTION, &[&declared.name, &why]),
                            );
                        }
                    }
                }
                DeclarationKind::NativeFunction(Role::Value) => {
                    let (name, first) = names::native_function(declared);
                    if !(self.provides)(&name) {
                        return self.missing_reason(
                            at,
                            reasons::with(&reasons::NATIVE_FUNCTION, &[&declared.name, &""]),
                        );
                    }
                    let name = names::native(&name);
                    // TIME-9: the adapter deduces its view types from the borrows.
                    let name = if declared_signature
                        .parameters
                        .iter()
                        .any(|p| matches!(p.ty, Type::Endpoint(_)))
                    {
                        name
                    } else {
                        let Some(name) = self.templated(&name, &first, generics, at) else {
                            return "0".to_string();
                        };
                        name
                    };
                    (name, declared_signature)
                }
                _ => return self.missing_reason(at, &reasons::TEMPORAL_CALL_IN_VALUE_CODE),
            };
        self.value_call(
            scope,
            arguments,
            whole,
            statement,
            ValueTarget {
                name: called,
                signature,
                instance: concrete,
                callee,
            },
        )
    }

    /// Writes ordinary argument passing once for named and anonymous
    /// targets, in the written evaluation order (EXPR-2).
    fn value_call(
        &mut self,
        scope: &mut Scope,
        arguments: &[Argument],
        whole: &Expr,
        statement: bool,
        ValueTarget {
            name: called,
            signature,
            instance: concrete,
            callee,
        }: ValueTarget<'_>,
    ) -> String {
        let at = whole.at;
        let program = self.program;
        // True for the call that is a compound assignment's value.
        let updating = std::mem::take(&mut scope.updating);
        // FN-15: a call that assigns places is written with what it
        // assigns where it stands, which only a statement has room for.
        // This also supplies the list place to core's `append` and
        // `extend` (LIST-1, LIST-2, LIST-3).
        let native_pack = hgl_lower::instances::NativePack::of(program, callee, arguments);
        let signature = native_pack
            .as_ref()
            .map_or(signature, |pack| &pack.signature);
        // TIME-8, CAP-6: every store operation checks its key as it is
        // evaluated, but core's recorder, which writes the run's own key.
        // The check is the call's own: it follows every argument, which is
        // evaluated once in the order written (EXPR-2).
        let store_key = program.store_key_argument(callee, arguments).filter(|_| {
            !self
                .temporal
                .as_ref()
                .is_some_and(|context| context.run_recorder)
        });
        let assigns = signature.parameters.iter().any(|parameter| parameter.var);
        if assigns && !statement {
            return self.missing_reason(at, &reasons::ASSIGNING_CALL_EXPRESSION);
        }
        // The places the call gives its `var` parameters: an argument
        // read from one of them is a copy.
        let parameter_for = |argument: &Argument| {
            if let Some(pack) = &native_pack {
                return pack.parameter(argument);
            }
            concrete.map_or_else(
                || argument.parameter.filter(|_| argument.pack.is_none()),
                |instance| instance.parameter(argument),
            )
        };
        let given_places: Vec<usize> = runtime_arguments(arguments)
            .filter(|(_, argument)| {
                parameter_for(argument)
                    .and_then(|index| signature.parameters.get(index))
                    .is_some_and(|parameter| parameter.var)
            })
            .filter_map(|(_, argument)| place_of(&scope.body.locals, &argument.value))
            .collect();
        // FN-15: "a call with several gives each place its value in the
        // order of the parameters"; where two `var` parameters name places
        // under the same root local, each runs on a mutable local copy of
        // its own and writes back in parameter order.
        let shared_place = |argument: &Argument| {
            place_of(&scope.body.locals, &argument.value)
                .is_some_and(|root| given_places.iter().filter(|&&given| given == root).count() > 1)
        };
        // FN-15, TYPE-5: a field of an abstract struct is a place in what
        // the value holds alone, a copy it takes where another value shares
        // it (`hglrt::owned`). C++ may take that place before another
        // argument copies the same local, which would then share what the
        // call changes: such a place runs on a mutable local copy too.
        let shared_abstract = |argument: &Argument| {
            abstract_field(program, &argument.value)
                && place_of(&scope.body.locals, &argument.value).is_some_and(|root| {
                    runtime_arguments(arguments).any(|(_, other)| {
                        !std::ptr::eq(other, argument) && reads_local(&other.value, root)
                    })
                })
        };
        // An argument that runs statements of its own may change what an
        // argument before it reads: then every argument is evaluated in
        // turn, and each that is no place is held as a value of its own,
        // what it read then.
        let changing = arguments.iter().any(|argument| changes(&argument.value));
        // Each parameter's argument: the one written for it, or what
        // `hgl_lower` says one left out is given (UNIT-8), a default read
        // with nothing in scope (UNIT-7). Each is the parameter's
        // position, what is written for it, whether it may fail, and how
        // it is held where it is evaluated before the call.
        let mut written: Vec<(usize, String, bool, Held)> = Vec::new();
        // The store operation's key, which the call checks as it starts.
        let mut checked_key = None;
        for (_, argument) in runtime_arguments(arguments) {
            let Some(index) =
                parameter_for(argument).filter(|&index| index < signature.parameters.len())
            else {
                return self.missing_reason(argument.value.at, &reasons::VALUE_PACK_ARGUMENT);
            };
            let parameter = &signature.parameters[index];
            if let Type::Endpoint(payload) = &parameter.ty {
                if callee.declaration().is_some_and(|(module, declaration)| {
                    matches!(
                        program.modules[module].declarations[declaration].kind,
                        DeclarationKind::NativeFunction(_)
                    )
                }) {
                    let view = self.expression(scope, &argument.value);
                    written.push((
                        index,
                        view,
                        self.may_fail_here(&argument.value),
                        Held::Borrow,
                    ));
                    continue;
                }
                // A hidden FN-14 capture passes the selector itself,
                // without checking its position or reading its payload (ERR-14).
                let value = match argument.value.kind {
                    ExprKind::Local(local) | ExprKind::Narrowed(local) => Some(scope.local(local)),
                    ExprKind::EndpointOf(local) => self.view(&scope.body.locals, local),
                    _ => None,
                };
                let Some(value) = value else {
                    return self
                        .missing_reason(argument.value.at, &reasons::VALUE_CALL_ENDPOINT_CAPTURE);
                };
                let Some(ty) = self.bound_child_type(payload, argument.value.at) else {
                    return "0".to_string();
                };
                // TIME-10, END-8: an observed list, or a row taken from one,
                // is given with the reader's standing to that list.
                let value = match argument.value.kind {
                    ExprKind::Local(local)
                    | ExprKind::Narrowed(local)
                    | ExprKind::EndpointOf(local) => self
                        .taking_for(scope, local)
                        .map_or(value.clone(), |taking| format!("{ty}({value}, {taking})")),
                    _ => value,
                };
                written.push((index, value, false, Held::Value(ty)));
                continue;
            }
            if parameter.var {
                // FN-15: a shared root place (two `var` parameters under the
                // same local), an element of an unsized `list<bool>`
                // (`std::vector<bool>`, whose element is a bit proxy rather
                // than a `bool&`), and a field of an abstract struct beside
                // an argument that reads its local all run on a mutable
                // local copy and write back to the place in parameter order.
                if shared_place(argument)
                    || bool_list_element(&argument.value)
                    || shared_abstract(argument)
                {
                    let Some(ty) = self.named_type(&argument.value.ty) else {
                        return self.missing_reason(
                            argument.value.at,
                            reasons::with(&reasons::VALUE_TYPE, &[&argument.value.ty]),
                        );
                    };
                    let Some((steps, place)) = self.held_place(scope, &argument.value) else {
                        return self
                            .missing_reason(argument.value.at, &reasons::VAR_ARGUMENT_PLACE);
                    };
                    written.push((
                        index,
                        place,
                        self.may_fail_here(&argument.value),
                        Held::CopyOut { steps, ty },
                    ));
                    continue;
                }
                // FN-15: the place is read "once every argument of the
                // call is evaluated", one that replaces or grows its list
                // included. An index that a later argument could change,
                // or that may itself fail, is held in turn, and the place
                // is taken where the call is made
                // (`composites::held_place`).
                if changing || self.indexed_may_fail(&argument.value) {
                    let Some((steps, place)) = self.held_place(scope, &argument.value) else {
                        return self
                            .missing_reason(argument.value.at, &reasons::VAR_ARGUMENT_PLACE);
                    };
                    written.push((
                        index,
                        place,
                        self.may_fail_here(&argument.value),
                        Held::Steps(steps),
                    ));
                    continue;
                }
                let Some(place) = self.place(scope, &argument.value) else {
                    return self.missing_reason(argument.value.at, &reasons::VAR_ARGUMENT_PLACE);
                };
                written.push((
                    index,
                    place,
                    self.may_fail_here(&argument.value),
                    Held::Place,
                ));
                continue;
            }
            let key = store_key.is_some_and(|key| std::ptr::eq(key, &argument.value));
            if key {
                checked_key = Some(index);
            }
            let value = self.expression(scope, &argument.value);
            // TYPE-10: the ordinary unsized parameter takes the fixed
            // list's entries. Read the array once, in argument order.
            match self.entries_list(&parameter.ty, &argument.value.ty) {
                Some(Ok(ty)) => {
                    let list = super::equality::from_entries(&ty, &value);
                    written.push((
                        index,
                        list,
                        self.may_fail_here(&argument.value),
                        Held::Value(ty),
                    ));
                    continue;
                }
                Some(Err(list_type)) => {
                    return self
                        .missing_reason(at, reasons::with(&reasons::VALUE_TYPE, &[&list_type]));
                }
                None => {}
            }
            let Some(ty) = self.named_type(&argument.value.ty) else {
                return self.missing_reason(
                    at,
                    reasons::with(&reasons::VALUE_TYPE, &[&argument.value.ty]),
                );
            };
            let read = scope
                .copies
                .places(program, &scope.body.locals, &argument.value);
            let (value, held) = if read.iter().any(|place| given_places.contains(place)) {
                // A copy, which the call's change of the place leaves as
                // it was (FN-15).
                let Some(ty) = self.named_type(&parameter.ty) else {
                    return self
                        .missing_reason(at, reasons::with(&reasons::VALUE_TYPE, &[&parameter.ty]));
                };
                (format!("{ty}({value})"), Held::Value(ty))
            } else if parameter.constant && constant_argument(program, &argument.value) {
                (in_one_block(&ty, &value), Held::Value(ty))
            } else if self.refers(&argument.value) {
                (value, Held::Reference(ty))
            } else {
                (value, Held::Value(ty))
            };
            // The key counts as one that may fail, so that any other that
            // may is held first, in the order written, and the call's own
            // check comes after them all.
            written.push((
                index,
                value,
                key || self.may_fail_here(&argument.value),
                held,
            ));
        }
        // EXPR-18: a compound assignment evaluates its right operand and
        // then calls the candidate, "which reads the place".
        if updating
            && let Some((.., held)) = written.first_mut()
            && let Held::Reference(ty) | Held::Value(ty) = held
        {
            *held = Held::Last(std::mem::take(ty));
        }
        let mut defaulted: Vec<(usize, String, bool, Held)> = Vec::new();
        for (index, parameter) in signature.parameters.iter().enumerate() {
            if matches!(parameter.ty, Type::Function(_))
                || written.iter().any(|(given, ..)| *given == index)
            {
                continue;
            }
            if parameter.pack.is_some() {
                return self.missing_reason(at, &reasons::VALUE_CALL_PACK);
            }
            let declared = native_pack.as_ref().map_or_else(
                || concrete.map_or(index, |instance| instance.original_parameter(index)),
                |pack| pack.original_parameter(index),
            );
            let default = left_out(program, callee, declared, parameter);
            match default {
                Some(LeftOut::Default(default)) => {
                    // A default that calls its own function with that
                    // same argument left out would be written inside
                    // itself without end.
                    let (module, declaration) = callee.declaration().expect("a named default");
                    let key = (module, declaration, declared);
                    if self.expanding.contains(&key) {
                        return self.missing_reason(default.at, &reasons::RECURSIVE_DEFAULT);
                    }
                    self.expanding.push(key);
                    let value = self.write_default(&default);
                    self.expanding.pop();
                    let Some(value) = value else {
                        return "0".to_string();
                    };
                    // EXPR-5, TYPE-14, UNIT-8: null takes the selected
                    // nullable parameter's type. Its generic source type
                    // need not have a concrete C++ name here.
                    let ty = if matches!(default.kind, ExprKind::Literal(Value::Null))
                        && matches!(parameter.ty, Type::Nullable(_))
                    {
                        &parameter.ty
                    } else {
                        &default.ty
                    };
                    let Some(ty) = self.named_type(ty) else {
                        return self.missing_reason(
                            default.at,
                            reasons::with(&reasons::VALUE_TYPE, &[&ty]),
                        );
                    };
                    let value = if parameter.constant && constant_argument(program, &default) {
                        in_one_block(&ty, &value)
                    } else {
                        value
                    };
                    defaulted.push((index, value, may_fail(&default), Held::Value(ty)));
                }
                // UNIT-8: "A parameter whose type is written `T?` needs no
                // default to be omitted: it is taken to have a default of
                // `null`".
                Some(LeftOut::Null) => {
                    let Some(ty) = self.named_type(&parameter.ty) else {
                        return self.missing_reason(
                            at,
                            reasons::with(&reasons::VALUE_TYPE, &[&parameter.ty]),
                        );
                    };
                    defaulted.push((index, "::std::nullopt".to_string(), false, Held::Value(ty)))
                }
                None => {
                    return self.missing_reason(
                        at,
                        reasons::with(&reasons::MISSING_CALL_ARGUMENT, &[&parameter.name]),
                    );
                }
            }
        }
        scope.acted = true;
        // EXPR-2: the arguments written, in the order written, and then
        // the defaults of those left out. Where more than one of them
        // may fail, C++, which evaluates a call's arguments in no order
        // it promises, is given each as a statement of its own, in that
        // order, before the call; a lambda called where the call is
        // gives them a block to be in.
        let mut given: Vec<String> = vec![String::new(); signature.parameters.len()];
        let native_candidate = callee.declaration().is_some_and(|(module, declaration)| {
            matches!(
                program.modules[module].declarations[declaration].kind,
                DeclarationKind::NativeCandidate(..)
            )
        });
        let joined = |mut given: Vec<String>| {
            // The key, read or held, is checked where the operation is
            // called: after the arguments, before the operation runs.
            if let Some(index) = checked_key {
                given[index] = super::store::checked(&given[index]);
            }
            let argument = |(slot, parameter): (usize, &hgl_analyser::Parameter)| {
                (!matches!(parameter.ty, Type::Function(_))).then(|| given[slot].as_str())
            };
            let ordered: Vec<_> = if native_candidate {
                names::native_candidate_parameters(signature)
                    .filter_map(argument)
                    .collect()
            } else {
                signature
                    .parameters
                    .iter()
                    .enumerate()
                    .filter_map(argument)
                    .collect()
            };
            ordered.join(", ")
        };
        let ordered: Vec<(usize, String, bool, Held)> =
            written.into_iter().chain(defaulted).collect();
        let has_steps = ordered
            .iter()
            .any(|(_, _, _, held)| matches!(held, Held::CopyOut { .. } | Held::Steps(_)));
        if !changing && !has_steps && ordered.iter().filter(|(_, _, fails, _)| *fails).count() <= 1
        {
            for (index, value, _, _) in ordered {
                given[index] = value;
            }
            return format!("{called}({})", joined(given));
        }
        // A place is held by a reference to it, and what something else
        // holds by a `const` reference; any other value as it is, so that
        // nothing it is part of is gone before the call: `[7][0]` is an
        // element of a list that ends with its statement. Each value is
        // held as its own type, never as `auto` of what was read: an
        // element of a `list<bool>` is read as the vector's reference to
        // its bit, which a later argument could change.
        //
        // FN-15: a shared place or a `list<bool>` element is copied into a
        // mutable local of its own, passed to the callee, and written back
        // in parameter order on both normal return and failure. Every place
        // is looked up after the last argument.
        let mut steps = String::new();
        let mut places: Vec<(String, String, String)> = Vec::new();
        let mut writebacks: Vec<(usize, String, String)> = Vec::new();
        for (index, value, _, held) in ordered {
            let declared = match held {
                Held::CopyOut { steps: held, ty } => {
                    steps.push_str(&held);
                    let name = names::temporary("argument", self.temporary());
                    places.push((ty, name.clone(), value.clone()));
                    writebacks.push((index, value, name.clone()));
                    given[index] = name;
                    continue;
                }
                Held::Steps(held) => {
                    // The place's indices, held in turn; the place itself
                    // after the last argument.
                    steps.push_str(&held);
                    let name = names::temporary("argument", self.temporary());
                    places.push(("auto&".to_string(), name.clone(), value));
                    given[index] = name;
                    continue;
                }
                Held::Place => {
                    let name = names::temporary("argument", self.temporary());
                    places.push(("auto&".to_string(), name.clone(), value));
                    given[index] = name;
                    continue;
                }
                Held::Last(ty) => {
                    let name = names::temporary("argument", self.temporary());
                    places.push((format!("const {ty}&"), name.clone(), value));
                    given[index] = name;
                    continue;
                }
                Held::Borrow => "const auto&".to_string(),
                Held::Reference(ty) if !changing => format!("const {ty}&"),
                Held::Reference(ty) | Held::Value(ty) => format!("const {ty}"),
            };
            let name = names::temporary("argument", self.temporary());
            steps.push_str(&format!("{declared} {name} = {value}; "));
            given[index] = name;
        }
        for (ty, name, place) in places {
            steps.push_str(&format!("{ty} {name} = {place}; "));
        }
        let call = format!("{called}({})", joined(given));
        if writebacks.is_empty() {
            return format!("[&] {{ {steps}return {call}; }}()");
        }
        // FN-15: "a call with several gives each place its value in the
        // order of the parameters", and a failure leaves each place holding
        // what its parameter held when it failed.
        writebacks.sort_by_key(|(index, ..)| *index);
        let writeback = names::temporary("writeback", self.temporary());
        let mut commit = String::new();
        for (_, place, name) in writebacks {
            commit.push_str(&format!("{place} = ::std::move({name}); "));
        }
        if signature.result.is_none() {
            format!(
                "[&] {{ {steps}auto {writeback} = [&] {{ {commit}}}; try {{ {call}; }} catch (...) {{ {writeback}(); throw; }} {writeback}(); }}()"
            )
        } else {
            let run = names::temporary("call", self.temporary());
            let result = names::temporary("result", self.temporary());
            format!(
                "[&] {{ {steps}auto {writeback} = [&] {{ {commit}}}; auto {run} = [&] {{ try {{ return {call}; }} catch (...) {{ {writeback}(); throw; }} }}; auto {result} = {run}(); {writeback}(); return {result}; }}()"
            )
        }
    }

    /// The runtime library's function for the native candidate
    /// `declaration` of `module`, a candidate of `operator`, called with
    /// `generics` (NATIVE-7): its name, with the arguments of its
    /// template. `None` where the library has none, or one of the
    /// arguments is not written yet, which is reported at `at`.
    fn native_candidate(
        &mut self,
        module: usize,
        declaration: usize,
        signature: &Signature,
        operator: Option<OperatorRef>,
        generics: &[GenericArgument],
        at: Location,
    ) -> Option<String> {
        let program = self.program;
        let declared = &program.modules[module].declarations[declaration];
        let name = names::native_candidate(&declared.name, signature);
        // ERR-6 and CAP-6: the native returns the whole result.
        // A recorded HIR read applies the form independently of the lookup.
        let name = match (name.as_str(), &signature.result) {
            ("get_GlobalState_str", Some(Type::Result { .. })) => "get_store_result",
            ("get_dict_K__T__K", Some(Type::Result { .. })) => "get_dict_result",
            (name, _) => name,
        };
        let types: Vec<String> = signature
            .parameters
            .iter()
            .map(|parameter| parameter.ty.to_string())
            .collect();
        let shown = format!("{}({})", declared.name, types.join(", "));
        if Some(module) != program.core() || !(self.provides)(name) {
            self.refuse(at, reasons::with(&reasons::NATIVE_CANDIDATE, &[&shown]));
            return None;
        }
        // OPS-4: candidates told apart by what they give take it first,
        // where they take the value alone.
        let mut first = Vec::new();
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
        self.templated(&names::native(name), &first, generics, at)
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
                    if let ConstantValue::Member(member) = &constant.value
                        && let Some(of) = &member.of
                    {
                        self.note_enum(of.declared.0, of.declared.1);
                    }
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

/// How an argument evaluated before its call (EXPR-2) is held until the
/// call is made, with the C++ type of the value it holds.
#[derive(Clone)]
enum Held {
    /// A native endpoint view, borrowed until return even if another argument writes.
    Borrow,
    /// A place given to a `var` parameter: a reference to it.
    Place,
    /// A place given to a `var` parameter whose index may fail, or beside
    /// an argument that runs statements: the steps that hold its indices,
    /// in order, and the place taken where the call is made.
    Steps(String),
    /// A place given to a `var` parameter that runs on a mutable local copy
    /// and writes back in parameter order (FN-15): a place whose root local
    /// is given to more than one `var` parameter, or an element of an
    /// unsized `list<bool>` (`std::vector<bool>`, whose element is a bit
    /// proxy rather than a `bool&`).
    CopyOut { steps: String, ty: String },
    /// What a local, a constant or a part of one holds, which outlives
    /// the call: a `const` reference to it.
    Reference(String),
    /// What the place of a compound assignment holds, read after every
    /// other argument (EXPR-18): a `const` reference to it.
    Last(String),
    /// Any other value: a value of its own.
    Value(String),
}

/// Whether `value`, given to a `const` parameter, is evaluated as a constant
/// is, with each `bytes` in one block (TYPE-24, condition 5; FN-1).
fn constant_argument(program: &Program, value: &Expr) -> bool {
    constant_with_bytes(program, value) && reads_no_parameter(value)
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
        ExprKind::Index { base, .. } => abstract_field(program, base),
        _ => false,
    }
}

/// True where `value` reads the local `local` anywhere inside it.
fn reads_local(value: &Expr, local: usize) -> bool {
    let mut found = false;
    value.walk(&mut |expression| {
        found |= matches!(expression.kind, ExprKind::Local(read) | ExprKind::Narrowed(read) if read == local);
    });
    found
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
        let body = default.body();
        let mut scope = Scope::cold(self.program, &body);
        // A default's local IDs do not index the caller's temporal readers.
        let temporal = self.temporal.take();
        let value = self.expression(&mut scope, default);
        self.temporal = temporal;
        if !scope.before.is_empty() {
            self.refuse(default.at, &reasons::DEFAULT_FAILURE);
            return None;
        }
        Some(value)
    }
}

impl Emitter<'_> {
    /// TYPE-10: where `parameter` is an unsized list, or a nullable of one
    /// (GEN-5d, TYPE-14), and `argument` a fixed-size one, the parameter
    /// takes the argument's entries: the C++ type of the unsized list of
    /// the argument's element, or that list's type where the target does
    /// not name it. `None` for any other pair. A generic native declaration can still name its type
    /// parameter in `parameter`; the argument has its concrete element.
    pub(super) fn entries_list(
        &mut self,
        parameter: &Type,
        argument: &Type,
    ) -> Option<Result<String, Type>> {
        let (
            Type::List { size: None, .. },
            Type::List {
                element,
                size: Some(_),
            },
        ) = (unwidened(parameter), argument)
        else {
            return None;
        };
        let list_type = Type::List {
            element: element.clone(),
            size: None,
        };
        Some(self.named_type(&list_type).ok_or(list_type))
    }
}
