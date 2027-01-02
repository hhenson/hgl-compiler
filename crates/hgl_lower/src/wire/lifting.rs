//! Turn a value helper over connections into a graph step (FN-6).
//! Lowering settles the parameters, admission and the ordinary call
//! evaluated by the node. The target supplies the physical ports.

use super::calls::{Order, default_operand, held_defaults};
use super::reads::{null_test, reader_chain};
use super::{
    Builder, Call, Input, Operand, Read, ReadKind, Run, Unwritten, Wired, anonymous_arguments,
    anonymous_signature, reader_inner, reader_operand,
};
use crate::calls::{LeftOut, left_out_with_parameter, may_fail};
use crate::instances::{Instances, NativePack};
use crate::reasons;
use crate::selection::{Site, bind_expression};
use crate::types::{fixed_list_size, may_hold_back, unwidened};
use hgl_analyser::hir::{
    Argument, BinaryOperator, Body, Callee, Expr, ExprKind, Form, IfInference, Local, LocalId,
    Node, Stmt, UnaryOperator, Value, ValueCategory,
};
use hgl_analyser::{Detail, EndpointShapes, LocalKind, Program, Type, omission_removed};
use hgl_diagnostics::Location;
use std::collections::{BTreeMap, HashMap};

/// FN-11: how a lifted connection supplies its argument.
#[derive(Debug, Clone)]
pub struct Admits {
    /// The physical connection type before any read or fallback.
    pub input: Type,
    /// TIME-9a.2–3: if no whole value exists, this call can fall back
    /// to the valid entries or the list length.
    pub structure_only: bool,
    /// The ordinary default or null when invalid, absent for required inputs.
    pub fallback: Option<Operand>,
    /// Whether the input is, or holds at some depth, a form that keeps the
    /// call from being made while it is valid and not all valid.
    pub holds_back: bool,
    /// TYPE-10: a fixed list and its fallback share this unsized type.
    pub entries: Option<Type>,
}

/// FN-6: one lifted helper, including the ordinary code evaluated per tick.
#[derive(Debug, Clone)]
pub struct Lifted {
    /// ERR-17.3, ERR-17.5: where the operation fails, distinct from the
    /// whole expression on the wire.
    pub at: Location,
    /// Runtime parameters and their inputs.
    pub call: Call,
    /// FN-11: one entry per evaluation local, absent for configuration.
    pub admits: Vec<Option<Admits>>,
    /// The ordinary helper invocation on the admitted payloads.
    pub body: Body,
    /// FN-7: absent for a sink. FN-3: a call taken as a nullable keeps the
    /// whole result here, as one that takes it whole does, and
    /// [`Call::publishes`] says which form it takes.
    pub result: Option<Type>,
}

impl Lifted {
    /// FN-3, FN-6, FN-17: the selected body, including static functions and
    /// ordered packs. Lowering positions and analyser IDs are different.
    ///
    /// `apart` holds the parameters whose reads the target wires ahead of the
    /// node. The node is then the one given what such a read gives, so they
    /// are no part of what it is (ERR-15).
    pub fn identity(&self, program: &Program, instances: &Instances, apart: &[usize]) -> String {
        let call = &self.call;
        let mut key = match call.instance.and_then(|index| instances.at(index)) {
            Some(instance) => format!("instance {}", instance.id.index()),
            None => match &call.callee {
                Callee::Anonymous(function) => {
                    // FN-17: include the static targets closed over by the
                    // function. An open adapter still has a local identity.
                    hgl_analyser::instance_set::FunctionKey::of(program, &call.callee)
                        .text(program)
                        .map(|(text, _)| text)
                        .unwrap_or_else(|| {
                            format!("anonymous {:?} {:?}", function.at, function.specialization)
                        })
                }
                callee => {
                    let declaration = callee.declaration().expect("a named lift");
                    hgl_analyser::instance_set::bounded_instance_key(
                        &program.limits,
                        declaration,
                        callee.generics(),
                        callee.type_packs(),
                        callee.requirements(),
                    )
                    .unwrap_or_else(|| format!("{callee:?}"))
                }
            },
        };
        // GEN-21h: brackets and a named slice can have the same arguments
        // but disagree on whether a missing end or step holds the call back.
        let mut fallbacks = Vec::new();
        for ((_, input), admit) in call.evaluation_order().iter().zip(&self.admits) {
            if admit.as_ref().is_some_and(|a| a.fallback.is_some()) {
                fallbacks.push(input.parameter);
            }
        }
        fallbacks.sort_unstable();
        key.push_str(&format!(" fallback {fallbacks:?}"));
        // FN-3, UNIT-8: a compact binding vector can skip nullable
        // parameters. Keep the expanded slots, including scalar arguments.
        for input in &call.inputs {
            key.push_str(&format!(" slot {}", input.parameter));
            if apart.contains(&input.parameter) {
                continue;
            }
            for read in &input.reads {
                key.push_str(&format!(" read {} {:?}", input.parameter, read.kind));
            }
        }
        key
    }
}

/// FN-3, TYPE-14: bind a scalar payload and its nullable spelling alike.
/// A literal null can still carry the generic declaration's type.
fn scalar_type(parameter: &Type, value: &Expr) -> Type {
    if let Type::Nullable(payload) = parameter
        && (**payload == value.ty || matches!(value.kind, ExprKind::Literal(Value::Null)))
    {
        return parameter.clone();
    }
    value.ty.clone()
}

/// FN-6, TST-8: lift a call with replayed or child inputs. Positions
/// refer to written arguments, and a missing type denotes configuration.
pub(crate) fn lifted(
    site: &Site,
    value: &Expr,
    given: &[(usize, Option<Type>)],
    defaults: &[usize],
    result: Option<&Type>,
) -> Result<Run, Unwritten> {
    let mut builder = Builder::new(site);
    let run = builder
        .lift(value, value.at, given, defaults, result, None)
        .map(|result| Run {
            steps: builder.steps,
            result,
        });
    crate::check::debug_run(&run, site, given.len() + defaults.len());
    run
}

/// What [`Builder::lift`] is given.
struct Lifting<'e> {
    value: &'e Expr,
    at: Location,
    given: &'e [(usize, Option<Type>)],
    defaults: &'e [usize],
    result: Option<&'e Type>,
    publication: Option<&'e Expr>,
    /// The values of the first arguments, where the call has a stand-in for
    /// each.
    parts: &'e [&'e Expr],
}

impl Builder<'_, '_> {
    /// Lifts the call `value`, which is `at`: where its expression is, but
    /// for a captured call, which is where its callable is named (ERR-17.3).
    pub(super) fn lift(
        &mut self,
        value: &Expr,
        at: Location,
        given: &[(usize, Option<Type>)],
        defaults: &[usize],
        result: Option<&Type>,
        publication: Option<&Expr>,
    ) -> Result<Operand, Unwritten> {
        self.lifted_call(Lifting {
            value,
            at,
            given,
            defaults,
            result,
            publication,
            parts: &[],
        })
    }

    /// Lifts the call `value`, made for a form that is written as none. Each
    /// of its arguments stands in for the one of `parts` at its place, so that
    /// no part is copied: it may hold any number of such forms.
    pub(super) fn lift_parts(
        &mut self,
        value: &Expr,
        parts: &[&Expr],
    ) -> Result<Operand, Unwritten> {
        self.lifted_call(Lifting {
            value,
            at: value.at,
            given: &[],
            defaults: &[],
            result: Some(&value.ty),
            publication: None,
            parts,
        })
    }

    fn lifted_call(&mut self, lifting: Lifting<'_>) -> Result<Operand, Unwritten> {
        let Lifting {
            value,
            at,
            given,
            defaults,
            result,
            publication,
            parts,
        } = lifting;
        let program = self.site.program;
        let unknown = || Unwritten::ruled_out(at, "FN-6");
        let ExprKind::Call {
            callee,
            arguments,
            form,
            text,
            ..
        } = &value.kind
        else {
            return Err(unknown());
        };
        let anonymous_declared;
        let anonymous_args;
        let (declared, arguments) = if let Callee::Anonymous(function) = callee {
            anonymous_declared = anonymous_signature(function);
            anonymous_args = anonymous_arguments(self.site.locals, function, arguments)
                .ok_or_else(|| Unwritten::ruled_out(function.at, "FN-17"))?;
            (&anonymous_declared, anonymous_args.as_slice())
        } else {
            let (module, index) = callee.declaration().ok_or_else(unknown)?;
            let Some(Detail::Callable(declared)) = program.modules[module].details.get(index)
            else {
                return Err(unknown());
            };
            (declared, arguments.as_slice())
        };
        let native_pack = NativePack::of(program, callee, arguments);
        // GEN-2: name the selected instance even when admission uses the
        // declared parameters. Only expanded or test signatures replace them.
        let selected = self.site.instances.find_call(program, callee, arguments);
        let concrete = if callee.declaration().is_some()
            && native_pack.is_none()
            && (callee.test_candidates().is_some()
                && self.site.instances.instanced_call(program, callee)
                || declared
                    .parameters
                    .iter()
                    .any(|p| p.pack.is_some() || matches!(p.ty, Type::Function(_))))
        {
            Some(selected.ok_or_else(|| Unwritten {
                instance: Some(Box::new((callee.clone(), arguments.to_vec()))),
                ..Unwritten::new(at, &reasons::LIFT_INSTANCE)
            })?)
        } else {
            None
        };
        let parameter_for = |arg: &Argument| {
            if let Some(pack) = &native_pack {
                return pack.parameter(arg);
            }
            concrete.map_or_else(
                || arg.parameter.filter(|_| arg.pack.is_none()),
                |item| item.parameter(arg),
            )
        };
        let original = |index| {
            native_pack.as_ref().map_or_else(
                || concrete.map_or(index, |item| item.original_parameter(index)),
                |pack| pack.original_parameter(index),
            )
        };
        let signature = native_pack.as_ref().map_or_else(
            || concrete.map_or(declared, |item| &item.signature),
            |pack| &pack.signature,
        );
        let mut inputs = vec![None; signature.parameters.len()];
        let mut order = Order::default();
        let mut locals: Vec<Local> = Vec::new();
        let mut admits = Vec::new();
        // FN-17: static arguments still select the instance in the ordinary body.
        let mut synthetic: Vec<_> = arguments
            .iter()
            .filter(|arg| matches!(arg.value.kind, ExprKind::StaticCallable(_)))
            .cloned()
            .collect();
        for (position, argument) in arguments.iter().enumerate() {
            let arg = parts.get(position).copied().unwrap_or(&argument.value);
            let supplied = given.iter().position(|(pos, _)| *pos == position);
            // EXPR-2, FN-17: count even a static callback in the conservative
            // failure tally, though it supplies no runtime slot.
            let changing = supplied.is_none() && order.include(self.site, arg);
            if matches!(arg.kind, ExprKind::StaticCallable(_)) {
                continue;
            }
            let at = arg.at;
            let index = parameter_for(argument)
                .filter(|&index| index < inputs.len())
                .ok_or_else(|| Unwritten::ruled_out(at, "GEN-10"))?;
            let parameter = &signature.parameters[index];
            // One argument to a parameter. Two parameters may share a name:
            // an anonymous function takes on the captures of one it calls
            // (FN-14, #3053), and a target tells them apart by their place.
            if inputs[index].is_some() {
                return Err(Unwritten::ruled_out(at, "FN-6"));
            }
            let raw = reader_operand(arg);
            let input_ty = match supplied {
                Some(i) => given[i].1.as_ref(),
                None => raw.is_connection().then_some(&raw.ty),
            };
            let from = match supplied {
                Some(index) => Ok(Operand::Input { index }),
                None if input_ty.is_some() => self.port(raw),
                None => Ok(self.ordinary(arg)),
            };
            if changing && from.is_ok() {
                bind_expression(&mut self.bound, arg);
            }
            let mut input = Input::new(index, parameter, from, Some(position));
            let (taken, omitted) =
                left_out_with_parameter(program, callee, original(index), parameter);
            let mut read_local = false;
            let (ty, read) = if let Some(ty) = input_ty {
                if *ty == raw.ty {
                    input.reads = reader_chain(arg);
                }
                // FN-12, TYPE-9, TYPE-11: the ordinary view of a window is
                // a list, and that of an atomic connection is its whole value.
                // An omission mark is not part of either view (TYPE-14).
                let published = omission_removed(program, ty);
                let mut read = hgl_analyser::held_type(program, published);
                // FN-11: "whose value contract admits null" is asked of the
                // type this call gives the parameter: `T` is an `i64?` in
                // `gen<i64?>`, though nothing may leave it out (UNIT-8).
                // GEN-21h, condition 4: brackets wait for an end and a step of
                // a type with no `?`. Neither a default nor a null stands in.
                // What is sliced, the first ordinary parameter, follows FN-11.
                let ordinary =
                    (signature.parameters.iter()).position(|parameter| !parameter.configuration);
                // FN-3, ERR-15: a saved result taken as its nullable is asked
                // as the nullable that the call gives.
                let asked = if input.reads.is_empty() { ty } else { &arg.ty };
                let waits = *form == Form::Slice
                    && ordinary != Some(index)
                    && !matches!(asked.omission_removed(), Type::Nullable(_));
                let omitted = omitted.filter(|_| !waits);
                let fallback = omitted.map(|omitted| match omitted {
                    LeftOut::Default(default) => {
                        default_operand(original(index), default, self.steps.len())
                    }
                    LeftOut::Null => Operand::Null {},
                });
                let mut entries = None;
                let local = if fallback.is_some() {
                    if !input.reads.is_empty() {
                        read = arg.ty.clone();
                    }
                    if let (
                        Type::List { size: None, .. },
                        Type::List {
                            element,
                            size: Some(size),
                        },
                    ) = (unwidened(&taken.ty), &read)
                        && fixed_list_size(Some(size)).is_some()
                    {
                        read = Type::List {
                            element: element.clone(),
                            size: None,
                        };
                        entries = Some(read.clone());
                    }
                    if matches!(taken.ty.omission_removed(), Type::Nullable(_))
                        && !matches!(read, Type::Nullable(_))
                    {
                        read = Type::Nullable(Box::new(read));
                    }
                    read.clone()
                } else {
                    read_local = !input.reads.is_empty();
                    ty.clone()
                };
                admits.push(Some(Admits {
                    input: ty.clone(),
                    structure_only: ty.structure_only(program, callee),
                    fallback,
                    holds_back: may_hold_back(program, ty),
                    entries,
                }));
                input.constant = None;
                (local, read)
            } else {
                admits.push(None);
                input.note_held(arg);
                let ty = scalar_type(&taken.ty, arg);
                (ty.clone(), ty)
            };
            inputs[index] = Some(input);
            let local = Expr {
                kind: ExprKind::Local(locals.len()),
                ty: read,
                at,
                category: ValueCategory::Value,
                widened: false,
            };
            synthetic.push(Argument {
                parameter: argument.parameter,
                pack: argument.pack.clone(),
                value: if read_local {
                    with_reader_chain(arg, local)
                } else {
                    local
                },
            });
            locals.push(Local {
                name: parameter.name.clone(),
                at,
                kind: LocalKind::Parameter,
                ty,
                category: ValueCategory::Value,
                holds: None,
            });
        }
        // FN-3, FN-6: a nullable default, even a literal null, is
        // configuration just like the same value supplied explicitly.
        let held = held_defaults(defaults);
        for (index, parameter) in signature.parameters.iter().enumerate() {
            if inputs[index].is_some() || matches!(parameter.ty, Type::Function(_)) {
                continue;
            }
            if parameter.pack.is_some() {
                return Err(Unwritten::ruled_out(at, "FN-8"));
            }
            let declared = original(index);
            let (taken, omitted) = left_out_with_parameter(program, callee, declared, parameter);
            let configuration = |from| Input::new(index, &taken, Ok(from), None);
            let (ty, input) = match omitted {
                Some(LeftOut::Null) => (taken.ty.clone(), configuration(Operand::Null {})),
                Some(LeftOut::Default(default)) => {
                    let ty = scalar_type(&taken.ty, &default);
                    let input = if let Some(&slot) = held.get(&declared) {
                        let mut input = configuration(Operand::Input {
                            index: given.len() + slot,
                        });
                        // FN-6: a held default may still need widening to the selected type.
                        input.note_held(&default);
                        input
                    } else {
                        order.failing += usize::from(may_fail(&default));
                        configuration(default_operand(declared, default, self.steps.len()))
                    };
                    (ty, input)
                }
                None => {
                    return Err(Unwritten::ruled_out(at, "UNIT-8"));
                }
            };
            inputs[index] = Some(input);
            admits.push(None);
            synthetic.push(Argument {
                parameter: Some(declared),
                pack: None,
                value: Expr {
                    kind: ExprKind::Local(locals.len()),
                    ty: ty.clone(),
                    at,
                    category: ValueCategory::Value,
                    widened: false,
                },
            });
            locals.push(Local {
                name: parameter.name.clone(),
                at,
                kind: LocalKind::Parameter,
                ty,
                category: ValueCategory::Value,
                holds: None,
            });
        }
        // FMT-9: retain the checked native formatting plan in value code.
        let operation = binary_symbol(program, value).unwrap_or(at);
        let eval = Expr {
            kind: ExprKind::Call {
                callee: callee.clone(),
                arguments: synthetic,
                form: *form,
                text: text.clone(),
                braced: Vec::new(),
                lifted: false,
            },
            ty: value.ty.clone(),
            at: operation,
            category: ValueCategory::Value,
            widened: false,
        };
        let mut publishes = Vec::new();
        let (eval, result) = match publication {
            Some(form) => match form.kind {
                ExprKind::Raised { raise, .. } => {
                    publishes.push(Read::new(form, value, ReadKind::Raised(raise)));
                    (form_on(form, eval), result)
                }
                // FN-3: "A result taken whole in one place and as a nullable
                // in another (ERR-15) is one call's". The node evaluates the
                // whole result, and the target gives the nullable beside it.
                _ => {
                    publishes.push(Read::new(form, value, ReadKind::OrNull));
                    (eval, Some(&value.ty))
                }
            },
            None => (eval, result),
        };
        let result = result.filter(|_| signature.result.is_some()).cloned();
        let stmt = if result.is_some() {
            Stmt::Return {
                value: Some(eval),
                at,
            }
        } else {
            Stmt::Expr(eval)
        };
        let call = Call {
            callee: callee.clone(),
            site: value.at,
            operation,
            inputs: inputs.into_iter().flatten().collect(),
            variant: None,
            instance: selected.map(|i| i.position),
            publishes,
            path: None,
            received: None,
            graph: None,
            dispatch: None,
            fold: None,
            positions: None,
        };
        let lifted = Box::new(Lifted {
            at: operation,
            call,
            admits,
            body: Body {
                locals,
                statements: vec![stmt],
            },
            result,
        });
        let ty = publication.map_or(&value.ty, |form| &form.ty);
        Ok(self.push(at, Wired::Lifted { lifted }, ty, order.sequenced()))
    }
}

/// ERR-17.3, RUN-5: a named or prefix call already starts at its operation.
/// For an infix call the typed tree gives the symbol and the two operand
/// spans. Locate that symbol between them, before any configuration (EXPR-10).
pub fn binary_symbol(program: &Program, value: &Expr) -> Option<Location> {
    let (operator, left, right) = value.kind.binary()?;
    let mut at = value.at;
    if left.at.file != at.file || right.at.file != at.file {
        return None;
    }
    let start = left.at.span.end;
    let end = right.at.span.start;
    let source = program.source_text(at.file)?;
    let mut gap = source.get(start as usize..end as usize)?;
    // EXPR-1 drops grouping parentheses. LEX-3, LEX-21, LEX-26: a
    // symbol in a comment is not the operation.
    loop {
        gap = gap.trim_start_matches([' ', '\t', '\r', '\n', '\\', ')']);
        if let Some(comment) = gap.strip_prefix("/*") {
            gap = comment.split_once("*/")?.1;
        } else if let Some(comment) = gap.strip_prefix('#') {
            gap = comment.split_once(['\r', '\n'])?.1;
        } else {
            break;
        }
    }
    let symbol = operator.symbol();
    gap.strip_prefix(symbol)?;
    at.span.start = end - gap.len() as u32;
    at.span.end = at.span.start + symbol.len() as u32;
    Some(at)
}

/// Apply a read recorded by the analyser to the value the node
/// evaluates or receives from an input (ERR-12 and ERR-15).
fn form_on(form: &Expr, operand: Expr) -> Expr {
    let kind = match form.kind {
        ExprKind::Raised { raise, .. } => ExprKind::Raised {
            result: Box::new(operand),
            raise,
        },
        ExprKind::OrNull { reader, .. } => ExprKind::OrNull {
            result: Box::new(operand),
            reader,
        },
        ExprKind::NullRead { raise, code, .. } => ExprKind::NullRead {
            value: Box::new(operand),
            raise,
            code,
        },
        _ => unreachable!("form_on requires a recorded result or nullable read"),
    };
    Expr {
        kind,
        ty: form.ty.clone(),
        at: form.at,
        category: ValueCategory::Value,
        widened: false,
    }
}

/// The null tests that guard a read, by the position of their operand.
type GuardTests<'a> = BTreeMap<usize, &'a Expr>;

/// EXPR-3, ERR-12: the tests that together prove `local` present. A `let`
/// needs those of every connection its value can come from, and has none
/// (`None`) when one of its sources is not tested. `traced` keeps each
/// answer, so a chain of lets is followed once.
fn tests_of<'a>(
    local: LocalId,
    tests: &HashMap<LocalId, (usize, &'a Expr)>,
    lets: &HashMap<LocalId, &'a Expr>,
    traced: &mut HashMap<LocalId, Option<GuardTests<'a>>>,
) -> Option<GuardTests<'a>> {
    if let Some(&(position, test)) = tests.get(&local) {
        return Some(GuardTests::from([(position, test)]));
    }
    if let Some(known) = traced.get(&local) {
        return known.clone();
    }
    let value = lets.get(&local)?;
    let mut found = Some(GuardTests::new());
    nullable_sources(value, &mut |source| {
        let part = source.and_then(|source| tests_of(source, tests, lets, traced));
        // `zip` gives `None` when either side is `None`.
        found = found.take().zip(part).map(|(mut all, part)| {
            all.extend(part);
            all
        });
    });
    traced.insert(local, found.clone());
    found
}

/// EXPR-6, ERR-12: wire the continuation of a composed null guard as
/// a branch (CTRL-2, CTRL-13). The other branch supplies the connective's
/// short-circuit value.
pub(super) fn guarded_logic(site: &Site, value: &Expr) -> Result<Option<Expr>, Unwritten> {
    let Some((operator, _)) = logic_arguments(site.program, value) else {
        return Ok(None);
    };
    let mut operands = Vec::new();
    logic_operands(site.program, value, operator, &mut operands);

    let stop = operator == BinaryOperator::Or;
    let mut tests = HashMap::new();
    let mut guards = Vec::new();
    let mut assigns = false;
    for (position, &operand) in operands.iter().enumerate() {
        let mut reads: Vec<LocalId> = Vec::new();
        let mut lets = HashMap::new();
        let mut writes = false;
        operand.walk_nodes(&mut |node| match node {
            Node::Expression(expr) => {
                // FN-15: a call can write a place through a var parameter.
                writes |= crate::copies::call_assigns(site.program, site.locals, expr, |_| true);
                payload_locals(expr, &mut |source| reads.extend(source));
            }
            // EXPR-3, ERR-12: trace a let back to the tested connections.
            // Local IDs are unique in this body, including nested blocks.
            Node::Statement(Stmt::Declare {
                local,
                value: Some(value),
            }) if site.locals[*local].kind == LocalKind::Let => {
                lets.insert(*local, value);
            }
            Node::Statement(Stmt::Assign { .. } | Stmt::AssignPlace { .. }) => writes = true,
            _ => {}
        });
        // Resolve the reads after the walk, which visits a projection
        // before the lets of the block it reads.
        // Deduplicate repeated reads and preserve the order of the tests.
        let mut needed = GuardTests::new();
        let mut traced = HashMap::new();
        for local in reads {
            needed.extend(tests_of(local, &tests, &lets, &mut traced).unwrap_or_default());
        }
        if writes && !needed.is_empty() {
            // CTRL-14: selecting this operand would also select its assignment.
            return Err(Unwritten::new(operand.at, &reasons::GUARDED_ASSIGNMENT));
        }
        guards.push(needed.into_values().collect::<Vec<_>>());
        assigns |= writes;
        if let Some((tested, equal)) = logic_null_test(site.program, operand)
            && equal == stop
            && let Some(local) = nullable_connection_local(tested)
            && site.locals[local].kind != LocalKind::Var
        {
            // ERR-12: only immutable bindings carry a fact across operands.
            tests.insert(local, (position, operand));
        }
    }
    if guards.iter().all(Vec::is_empty) {
        return Ok(None);
    }

    // EXPR-6: leave assignments in the original call, in source order.
    // Only duplicate tests of immutable locals, which cannot change.
    if assigns {
        let mut call = value.clone();
        guard_inputs(site.program, &mut call, operator, &mut guards.into_iter());
        return Ok(Some(call));
    }

    let (last, prefix) = operands
        .split_last()
        .expect("a guarded read has an operand");
    let mut continuation = (*last).clone();
    for &condition in prefix.iter().rev() {
        continuation = selected_logic(value, condition, continuation, stop);
    }
    Ok(Some(continuation))
}

/// Visit the same leaves as logic_operands, preserving grouping and call arity.
fn guard_inputs<'a>(
    program: &Program,
    value: &mut Expr,
    operator: BinaryOperator,
    guards: &mut impl Iterator<Item = Vec<&'a Expr>>,
) {
    if logic_arguments(program, value).is_some_and(|(op, _)| op == operator)
        && let ExprKind::Call { arguments, .. } = &mut value.kind
    {
        for argument in arguments {
            guard_inputs(program, &mut argument.value, operator, guards);
        }
        return;
    }
    for condition in guards
        .next()
        .expect("one guard list per operand")
        .into_iter()
        .rev()
    {
        *value = selected_logic(
            value,
            condition,
            value.clone(),
            operator == BinaryOperator::Or,
        );
    }
}

fn selected_logic(value: &Expr, condition: &Expr, continuation: Expr, stop: bool) -> Expr {
    let category = if condition.is_connection() || continuation.is_connection() {
        ValueCategory::Connection
    } else {
        ValueCategory::Value
    };
    let constant = Expr {
        kind: ExprKind::Literal(Value::Bool(stop)),
        ty: value.ty.clone(),
        at: condition.at,
        category: ValueCategory::Value,
        widened: false,
    };
    let (then, otherwise) = if stop {
        (constant, continuation)
    } else {
        (continuation, constant)
    };
    Expr {
        kind: ExprKind::If {
            condition: Box::new(condition.clone()),
            then: Box::new(then),
            otherwise: Some(Box::new(otherwise)),
            inference: IfInference::Both,
        },
        ty: value.ty.clone(),
        at: value.at,
        category,
        widened: false,
    }
}

/// Grouping with the same connective preserves the order and polarity
/// of its guards. A configured link remains a call (EXPR-20).
fn logic_operands<'a>(
    program: &Program,
    value: &'a Expr,
    operator: BinaryOperator,
    operands: &mut Vec<&'a Expr>,
) {
    if let Some((grouped, arguments)) = logic_arguments(program, value)
        && grouped == operator
    {
        for argument in arguments {
            logic_operands(program, &argument.value, operator, operands);
        }
    } else {
        operands.push(value);
    }
}

fn logic_arguments<'a>(
    program: &Program,
    value: &'a Expr,
) -> Option<(BinaryOperator, &'a [Argument])> {
    match &value.kind {
        ExprKind::Call {
            callee: Callee::Candidate { module, .. },
            form: Form::Binary(operator @ (BinaryOperator::And | BinaryOperator::Or)),
            arguments,
            braced,
            lifted: true,
            ..
        } if Some(*module) == program.core() && braced.is_empty() => Some((*operator, arguments)),
        _ => None,
    }
}

/// EXPR-6, EXPR-20: only an unconfigured core negation reverses a guard.
fn logic_null_test<'a>(program: &Program, mut expr: &'a Expr) -> Option<(&'a Expr, bool)> {
    let mut negated = false;
    while let ExprKind::Call {
        callee: Callee::Candidate { module, .. },
        form: Form::Unary(UnaryOperator::Not),
        arguments,
        braced,
        lifted: true,
        ..
    } = &expr.kind
        && Some(*module) == program.core()
        && braced.is_empty()
        && let [argument] = arguments.as_slice()
    {
        negated = !negated;
        expr = &argument.value;
    }
    let (tested, equal) = null_test(expr)?;
    Some((tested, equal != negated))
}

/// ERR-12: the analyser can record a contextual read or a refined local.
fn payload_locals(expr: &Expr, visit: &mut impl FnMut(Option<LocalId>)) {
    match &expr.kind {
        ExprKind::NullRead { value, .. } => nullable_sources(value, visit),
        ExprKind::Narrowed(local) if expr.is_connection() => visit(Some(*local)),
        _ => {}
    }
}

/// CTRL-10, CTRL-13: a projection may read the whole block or conditional.
/// Only the tail or the selected arm supplies that read. The outer walk
/// visits statements and selectors for their own reads and writes.
/// `None` is a source that can be null and is no local, such as a missing
/// `else`. A source of the payload type is never null and is left out.
fn nullable_sources(value: &Expr, visit: &mut impl FnMut(Option<LocalId>)) {
    match &value.kind {
        ExprKind::Block {
            value: Some(tail), ..
        }
        | ExprKind::Widen(tail) => {
            nullable_sources(tail, visit);
        }
        ExprKind::If {
            then, otherwise, ..
        } => {
            nullable_sources(then, visit);
            match otherwise {
                Some(other) => nullable_sources(other, visit),
                None => visit(None),
            }
        }
        ExprKind::Block { value: None, .. } => visit(None),
        _ => {
            let null = matches!(value.kind.placed_literal(), Some(Value::Null));
            if null || can_be_null(&value.ty) {
                visit(nullable_connection_local(value));
            }
        }
    }
}

/// A `T?`, or an `atomic` that holds one, whose null test proves its payload
/// (ERR-12, TYPE-9).
fn can_be_null(ty: &Type) -> bool {
    match ty {
        Type::Atomic(held) => matches!(**held, Type::Nullable(_)),
        ty => matches!(ty, Type::Nullable(_)),
    }
}

fn nullable_connection_local(value: &Expr) -> Option<LocalId> {
    if let ExprKind::Local(local) | ExprKind::Narrowed(local) = value.kind
        && value.is_connection()
        && can_be_null(&value.ty)
    {
        Some(local)
    } else {
        None
    }
}

/// The reads required once the consumer has acquired `input`.
fn with_reader_chain(value: &Expr, input: Expr) -> Expr {
    match reader_inner(value) {
        Some(inner) => form_on(value, with_reader_chain(inner, input)),
        None => input,
    }
}
