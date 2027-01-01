//! The walk over calls: of services and channels, of graphs and nodes,
//! and of what composes a temporal child.

use hgl_analyser::hir::{AnonymousFunction, Argument, Callee, Expr, ExprKind, Form, ValueCategory};
use hgl_analyser::{
    DeclarationKind, Detail, DispatchChoice, DispatchRound, InterfaceKind, Phase, Type,
    dispatch_choices, dispatch_round, dispatch_selector,
};
use hgl_diagnostics::Location;

use super::super::{bodies::Named, omitted_null};
use super::generics::Generics;
use super::shape::{Certainty, Child, Construct, Flow, Join, Shape, Source};
use super::state::{Exit, Path};
use super::walk::{Arm, node, read, root, source};
use super::{BodyId, CallId, Flows, Given, Id, ServiceCall};
use crate::calls::{
    KeyedMap, KeyedMapInput, LeftOut, OrderedReduction, keyed_map_call, left_out,
    ordered_list_reduction,
};
use crate::work::Work;

impl<'a> Flows<'a> {
    /// The call `value`: its arguments in written order, then what it calls.
    pub(super) fn invoke(&mut self, value: &Expr, path: &mut Path) -> Shape {
        let given = self.arguments(value, path);
        let result = self.called(value, given, path);
        self.changed(value, path);
        result
    }

    /// FN-15: the call `value` has assigned each place it gives a `var`
    /// parameter, and what the place holds is not known. Read after the
    /// call, and only of one that is written: the arguments of one that the
    /// walk makes are no locals of the body it is in.
    fn changed(&self, value: &Expr, path: &mut Path) {
        let ExprKind::Call {
            callee, arguments, ..
        } = &value.kind
        else {
            return;
        };
        // What has no signature is given no place: a function type marks
        // no parameter `var`.
        let Some((module, declaration)) = callee.declaration() else {
            return;
        };
        let Some(Detail::Callable(signature)) =
            self.program.modules[module].details.get(declaration)
        else {
            return;
        };
        let Some(state) = &mut path.state else {
            return;
        };
        for argument in arguments {
            let parameter = argument.parameter;
            let parameter = parameter.and_then(|index| signature.parameters.get(index));
            if parameter.is_some_and(|parameter| parameter.var)
                && let Some(local) = root(&argument.value)
            {
                state.forget(local);
            }
        }
    }

    /// What `value`'s call gives each of its arguments.
    fn arguments(&mut self, value: &Expr, path: &mut Path) -> Vec<Given> {
        let ExprKind::Call { arguments, .. } = &value.kind else {
            return Vec::new();
        };
        let given = arguments.iter().map(|argument| Given {
            known: self.known(&argument.value, path.state.as_ref()),
            shape: self.expression(&argument.value, path),
        });
        given.collect()
    }

    /// What the call `value` gives, with its arguments `given`.
    fn called(&mut self, value: &Expr, given: Vec<Given>, path: &mut Path) -> Shape {
        let ExprKind::Call {
            callee,
            arguments,
            lifted,
            ..
        } = &value.kind
        else {
            return Shape::default();
        };
        if path.state.is_none() {
            return Shape::default();
        }
        let program = self.program;
        match keyed_map_call(program, value) {
            Some(Ok(map)) => return self.map(&map, &given, value.at, path),
            Some(Err(_)) => return Shape::Leaf(all(&given).possible()),
            None => {}
        }
        if let Some(fold) = ordered_list_reduction(program, value) {
            return self.reduce(&fold, &given, value.at, path);
        }
        self.apply(callee, arguments, given, (*lifted, value.at), path)
    }

    /// The interface that `callee` is, with its kind.
    fn interface(&self, callee: &Callee) -> Option<(Id, InterfaceKind)> {
        let (module, declaration) = callee.declaration()?;
        let kind = self.program.modules[module].declarations[declaration].kind;
        Some(((module, declaration), kind.interface()?))
    }

    /// `callee` applied to `arguments`, which are `given`.
    fn apply(
        &mut self,
        callee: &Callee,
        arguments: &[Argument],
        given: Vec<Given>,
        (lifted, at): (bool, Location),
        path: &mut Path,
    ) -> Shape {
        if let Callee::Anonymous(function) = callee {
            return self.anonymous(function, arguments, given, lifted, path);
        }
        if lifted {
            return node(all(&given), path);
        }
        if let Some((interface, kind)) = self.interface(callee) {
            return self.service((interface, kind, at), callee, (arguments, given), path);
        }
        let Some((module, declaration)) = callee.declaration() else {
            // GEN-7, FN-17: only a body that no graph composes calls one
            // that is not known.
            return Shape::Leaf(all(&given).possible());
        };
        let owner = &self.program.modules[module];
        // MESH-8, SVC-23 item 1: an outside ask behaves like a subscribe
        // even if the implementation ignores the key. Connections cuts the
        // send at its feedback and reads the host directly (MESH-3).
        if owner.declarations[declaration].kind == DeclarationKind::Mesh {
            return self.service(
                ((module, declaration), InterfaceKind::Subscribe, at),
                callee,
                (arguments, given),
                path,
            );
        }
        if owner.declarations[declaration].kind == DeclarationKind::Dispatch {
            let choices = dispatch_choices(self.program, callee, arguments);
            if let Some(view) = self.view {
                let choice = choices.iter().find(|one| one.programs.contains(&view));
                return match choice {
                    Some(choice) => self.dispatch(choice, (callee, at), arguments, &given, path),
                    None => Shape::Leaf(all(&given).possible()),
                };
            }
            // GEN-39g: programs with identical arms can differ on rounds.
            let given = &given;
            let mut arms: Vec<Arm<'_, 'a>> = Vec::new();
            for choice in &choices {
                for &view in &choice.programs {
                    arms.push(Box::new(move |flows, path| {
                        flows.view = Some(view);
                        let result = flows.dispatch(choice, (callee, at), arguments, given, path);
                        flows.view = None;
                        result
                    }));
                }
            }
            return match arms.len() {
                0 => Shape::Leaf(all(given).possible()),
                1 => arms[0](self, path),
                // A program's arm declares nothing in the body around the call.
                _ => self.choose(path, arms, true),
            };
        }
        self.implementation(callee, arguments, given, false, path)
    }

    /// GEN-39e, GEN-39g.4: abstract selectors and calls on a round gate
    /// every reachable implementation. Entering a round alone does not.
    fn dispatch(
        &mut self,
        choice: &DispatchChoice,
        (callee, at): (&Callee, Location),
        arguments: &[Argument],
        given: &[Given],
        path: &mut Path,
    ) -> Shape {
        let body = self
            .base
            .active
            .last()
            .copied()
            .or_else(|| self.active.last().map(|frame| frame.key.visit.call.body));
        let caller = body.and_then(|id| crate::rounds::caller(self.program, self.instances, id));
        let view = self.view.expect("dispatch program");
        let on_round = dispatch_round(self.program, view, callee, caller.as_ref(), at)
            == Some(DispatchRound::On);
        if let [only] = choice.arms.as_slice()
            && !choice.chooses
            && !on_round
        {
            let inputs = only.arguments(arguments);
            return self.implementation(&only.callee, &inputs, given.to_vec(), false, path);
        }
        let (slot, _) = dispatch_selector(self.program, callee, arguments).expect("dispatch");
        let selector = arguments
            .iter()
            .zip(given)
            .find(|(argument, _)| argument.parameter == Some(slot))
            .map(|(_, input)| input.shape.whole())
            .unwrap_or_default();
        // GEN-39f: an unmatched value fails at runtime. With no known
        // arms, wiring still continues after the call.
        if choice.arms.is_empty() {
            return node(selector, path);
        }
        let arms = choice.arms.iter().map(|arm| -> Arm<'_, 'a> {
            Box::new(move |flows, path| {
                let inputs = arm.arguments(arguments);
                flows.implementation(&arm.callee, &inputs, given.to_vec(), on_round, path)
            })
        });
        let child = Child {
            construct: Construct::Dispatch,
            at,
        };
        self.select(child, &selector, &all(given), path, arms.collect())
    }

    /// Enter a resolved call directly. A selected default has the dispatch's
    /// own declaration and must not start selection again (GEN-39e.5).
    fn implementation(
        &mut self,
        callee: &Callee,
        arguments: &[Argument],
        given: Vec<Given>,
        on_round: bool,
        path: &mut Path,
    ) -> Shape {
        let (module, declaration) = callee.declaration().expect("resolved call");
        let (program, instances) = (self.program, self.instances);
        let owner = &program.modules[module];
        let graph = owner.phases.get(declaration).copied().flatten() == Some(Phase::Graph);
        if !graph {
            return self.native(arguments, &given, path);
        }
        let instanced = instances.instanced_call(program, callee);
        let instance = instanced
            .then(|| instances.find_call(program, callee, arguments))
            .flatten();
        let (key, body, signature) = match instance {
            Some(instance) => (
                BodyId::Instance(instance.position),
                Some(&instance.body),
                &instance.signature,
            ),
            None => {
                let Some(Detail::Callable(signature)) = owner.details.get(declaration) else {
                    return node(all(&given), path);
                };
                // An unmade instanced graph whose declared signature holds a
                // parameter pack cannot map packed arguments to declared locals,
                // so keep the conservative fallback there (FN-8, FN-17, SVC-39).
                if instanced
                    && signature
                        .parameters
                        .iter()
                        .any(|parameter| parameter.pack.is_some())
                {
                    return Shape::Leaf(all(&given).possible());
                }
                let body = owner.bodies.get(declaration).and_then(Option::as_ref);
                (BodyId::Declared((module, declaration)), body, signature)
            }
        };
        let Some(body) = body else {
            return node(all(&given), path);
        };
        let generics = match instance {
            Some(_) => Generics::default(),
            None if instanced => Generics::of(
                program,
                (module, declaration),
                callee.generics(),
                &self.generics,
            ),
            None => Generics::default(),
        };
        let mut slots: Vec<Option<Given>> = vec![None; signature.parameters.len()];
        for (argument, mut given) in arguments.iter().zip(given) {
            let parameter = match instance {
                Some(instance) => instance.parameter(argument),
                None => argument.parameter.filter(|_| argument.pack.is_none()),
            };
            let Some(index) = parameter.filter(|&index| index < slots.len()) else {
                continue;
            };
            // FN-3: a temporal parameter given an ordinary value is a
            // connection inside.
            given.known = given.known.filter(|_| signature.parameters[index].constant);
            slots[index] = Some(given);
        }
        let slots = slots.into_iter().enumerate().map(|(index, slot)| {
            slot.unwrap_or_else(|| {
                let parameter = &signature.parameters[index];
                let declared = instance.map_or(index, |one| one.original_parameter(index));
                let omitted = parameter.constant && !matches!(parameter.ty, Type::Function(_));
                let default = omitted.then(|| left_out(program, callee, declared, parameter));
                let known = match default.flatten() {
                    Some(LeftOut::Default(default)) => self.known_with(&default, None, &generics),
                    Some(LeftOut::Null) => {
                        self.known_with(&omitted_null(parameter), None, &generics)
                    }
                    None => None,
                };
                Given {
                    known,
                    ..Given::default()
                }
            })
        });
        let slots = slots.collect();
        let exit = self.body(key, body, slots, generics, on_round);
        enter(exit, self, path)
    }

    /// An anonymous function called where it is written, or given to what
    /// calls it. Its captures are locals of the body around it (FN-14).
    fn anonymous(
        &mut self,
        function: &AnonymousFunction,
        arguments: &[Argument],
        given: Vec<Given>,
        lifted: bool,
        path: &mut Path,
    ) -> Shape {
        let inputs = function.template.parameters.len();
        let mut slots: Vec<Option<Given>> = vec![None; inputs + function.captures.len()];
        for (argument, given) in arguments.iter().zip(given) {
            if let Some(slot) = argument.parameter.and_then(|index| slots.get_mut(index)) {
                *slot = Some(given);
            }
        }
        for (slot, &capture) in slots[inputs..].iter_mut().zip(&function.captures) {
            if slot.is_none() {
                let shape = read(capture, path);
                let known = path.state.as_ref();
                let known = known.and_then(|state| state.known.get(&capture).cloned());
                *slot = Some(Given { shape, known });
            }
        }
        let slots: Vec<Given> = slots.into_iter().map(Option::unwrap_or_default).collect();
        if lifted || function.template.value {
            return node(all(&slots), path);
        }
        let exit = self.compose(&function.body, slots);
        enter(exit, self, path)
    }

    /// The call of the service or the channel `interface`, at `at`.
    fn service(
        &mut self,
        (interface, kind, at): (Id, InterfaceKind, Location),
        callee: &Callee,
        (arguments, given): (&[Argument], Vec<Given>),
        path: &mut Path,
    ) -> Shape {
        let program = self.program;
        let Some(Detail::Callable(signature)) =
            program.modules[interface.0].details.get(interface.1)
        else {
            return Shape::Leaf(all(&given).possible());
        };
        let mut sent: Option<Flow> = None;
        for (argument, given) in arguments.iter().zip(&given) {
            let Some(parameter) = argument
                .parameter
                .and_then(|index| signature.parameters.get(index))
            else {
                continue;
            };
            // `timeout` is a value, and `reset` starts a provider again
            // (SVC-47): neither is what the call sends.
            if !parameter.configuration {
                sent = Some(given.shape.whole());
            }
        }
        // A run that reaches a path that is not known fails admission.
        let named = Named::of(program, callee, arguments);
        let call = self.numbered(ServiceCall {
            interface,
            generics: callee.generics().to_vec(),
            type_packs: callee.type_packs().to_vec(),
            path: named.and_then(|named| named.path.known().ok()?),
            at,
        });
        let channel = kind == InterfaceKind::Channel;
        let Some(state) = &mut path.state else {
            return Shape::default();
        };
        let record = &mut state.record;
        let composed = record.calls.entry(call).or_insert(Certainty::Certain);
        *composed = Certainty::Certain;
        let mut through = Flow::default();
        if let Some(sent) = sent {
            record.taken.add(&sent);
            // SVC-40 item 6: what a call in a child sends, the child sends,
            // wherever the argument is made.
            let sends = record.sends.entry(call).or_default();
            sends.add(&sent.clone().with(&state.gate));
            through = sent.dependence_only();
        }
        // SVC-25: what a channel gives is an arrival, which comes from
        // nothing in this cycle.
        if channel || signature.result.is_none() {
            return Shape::default();
        }
        let given = source(Source::Given(call), path);
        given.gated(&through)
    }

    fn numbered(&mut self, call: ServiceCall) -> CallId {
        CallId(self.calls.number(call.at, call, Work::CallCompared))
    }

    /// A temporal function that HGL has no graph of. One that is given a
    /// function may compose it, in a child for each member or none.
    fn native(&mut self, arguments: &[Argument], given: &[Given], path: &mut Path) -> Shape {
        let taken = all(given);
        let mut result = node(taken.clone(), path);
        for argument in arguments {
            let (ExprKind::StaticCallable(target), Type::Function(function)) =
                (&argument.value.kind, &argument.value.ty)
            else {
                continue;
            };
            let inputs = function.parameters.iter().enumerate();
            let inputs: Vec<Argument> = inputs
                .map(|(index, input)| Argument {
                    parameter: Some(index),
                    pack: None,
                    value: Expr {
                        kind: ExprKind::Local(index),
                        ty: input.ty().clone(),
                        at: argument.value.at,
                        category: ValueCategory::Connection,
                        widened: false,
                    },
                })
                .collect();
            let call = Expr {
                kind: ExprKind::Call {
                    callee: (**target).clone(),
                    arguments: inputs,
                    form: Form::Named,
                    text: None,
                    braced: Vec::new(),
                    lifted: function.value,
                },
                ty: argument.value.ty.clone(),
                at: argument.value.at,
                category: ValueCategory::Connection,
                widened: false,
            };
            let each = Given {
                shape: Shape::Leaf(taken.clone()),
                known: None,
            };
            let each = vec![each; function.parameters.len()];
            let child = Child {
                construct: Construct::Given,
                at: argument.value.at,
            };
            let one = self.select(
                child,
                &taken,
                &Flow::default(),
                path,
                vec![Box::new(|flows, path| {
                    flows.called(&call, each.clone(), path)
                })],
            );
            result = Join::Both.shape(result, one);
        }
        Shape::Leaf(result.whole())
    }

    /// MAP-1: one child for each member of the split collections, whose
    /// keys decide which children there are.
    fn map(&mut self, map: &KeyedMap<'_>, given: &[Given], at: Location, path: &mut Path) -> Shape {
        let whole = |position: usize| given[position].shape.whole();
        let mut members = Flow::default();
        for input in &map.inputs {
            if let KeyedMapInput::Split(position) = input {
                members.add(&whole(*position));
            }
        }
        for position in map.keys.iter().chain(&map.join) {
            members.add(&whole(*position));
        }
        let inputs = map.inputs.iter().map(|input| match input {
            KeyedMapInput::Key => Given {
                shape: Shape::Leaf(members.clone()),
                known: None,
            },
            KeyedMapInput::Split(position) => Given {
                shape: Shape::Leaf(whole(*position)),
                known: None,
            },
            KeyedMapInput::Whole(position) | KeyedMapInput::Configuration(position) => {
                given[*position].clone()
            }
        });
        let inputs: Vec<Given> = inputs.collect();
        node(members.clone(), path);
        let child = Child {
            construct: Construct::Map,
            at,
        };
        let entry = self.select(
            child,
            &members,
            &all(given),
            path,
            vec![Box::new(|flows, path| {
                flows.called(&map.callback, inputs.clone(), path)
            })],
        );
        Shape::Leaf(entry.whole())
    }

    /// RED-5: a fold over a growing list, whose accumulator is what the
    /// combiner gave the member before.
    fn reduce(
        &mut self,
        fold: &OrderedReduction,
        given: &[Given],
        at: Location,
        path: &mut Path,
    ) -> Shape {
        let list = given[fold.items].shape.whole();
        let seed = fold
            .zero
            .map(|position| given[position].shape.whole())
            .unwrap_or_default();
        node(list.clone(), path);
        let child = Child {
            construct: Construct::Reduce,
            at,
        };
        let mut folded = seed.clone().with(&list);
        loop {
            let inputs = [&folded, &list].map(|flow| Given {
                shape: Shape::Leaf(flow.clone()),
                known: None,
            });
            let before = path.clone();
            let one = self.select(
                child,
                &list,
                &all(given),
                path,
                vec![Box::new(|flows, path| {
                    flows.called(&fold.combiner, inputs.to_vec(), path)
                })],
            );
            let next = folded.clone().with(&one.whole());
            if next == folded || path.state.is_none() {
                return Shape::Leaf(folded);
            }
            folded = next;
            *path = before;
        }
    }

    /// ERR-7: a boundary around a call, read as what the call gives and
    /// its failures, which can come of whatever a node inside it takes.
    /// The arguments are made outside it. It is written at `at`.
    pub(super) fn capture(&mut self, call: &Expr, at: Location, path: &mut Path) -> Shape {
        let given = self.arguments(call, path);
        let reads = all(&given);
        let child = Child {
            construct: Construct::Capture,
            at,
        };
        self.select(
            child,
            &Flow::default(),
            &reads,
            path,
            vec![Box::new(|flows, path| {
                let outside = match &mut path.state {
                    Some(state) => std::mem::take(&mut state.record.taken),
                    None => return Shape::default(),
                };
                let value = flows.called(call, given.clone(), path);
                let Some(state) = &mut path.state else {
                    return Shape::default();
                };
                let failures = state.record.taken.clone();
                state.record.taken.add(&outside);
                Shape::parts(vec![value, Shape::Leaf(failures)])
            })],
        )
    }
}

/// Goes on in the graph that called a body, with what that body does.
fn enter(exit: Option<Exit>, flows: &Flows<'_>, path: &mut Path) -> Shape {
    let Some(exit) = exit else {
        path.state = None;
        return Shape::default();
    };
    let Some(state) = &mut path.state else {
        return Shape::default();
    };
    for (&call, &certainty) in &exit.record.calls {
        let composed = state.record.calls.entry(call).or_insert(certainty);
        *composed = certainty.max(*composed);
        // What a service called in it gives comes from outside the child.
        let (module, declaration) = flows.call(call).interface;
        let kind = flows.program.modules[module].declarations[declaration].kind;
        if kind == DeclarationKind::Mesh
            || matches!(
                kind.interface(),
                Some(InterfaceKind::Feed | InterfaceKind::Subscribe | InterfaceKind::Request)
            )
        {
            state.read(&Flow::of(Source::Given(call)));
        }
    }
    for (call, sent) in exit.record.sends {
        let sent = sent.with(&state.gate);
        state.record.sends.entry(call).or_default().add(&sent);
    }
    state.record.taken.add(&exit.record.taken);
    exit.result
}

/// What reaches any of `given`.
fn all(given: &[Given]) -> Flow {
    let mut all = Flow::default();
    given.iter().for_each(|given| all.add(&given.shape.whole()));
    all
}
