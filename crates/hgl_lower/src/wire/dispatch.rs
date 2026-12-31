//! Lower a call of a dispatch to a switch over the number of the
//! implementation that the selector's value takes: GEN-39 (GEN-39e), CTRL-2.
//!
//! ```text
//! worth(what, spot) --[choices of each program]--> Call { inputs, dispatch: arms }
//! ```
//!
//! The call's inputs are lowered once, against the dispatch's own signature
//! (GEN-39a.4). Each [`Arm`] says which of its parameters takes each of them.
//! Which structs there are, and which implementation each takes, depends on
//! the program that is run (GEN-39d.1), so a call holds a [`Plan`] for each
//! set of programs that choose alike.

use std::collections::BTreeSet;

use hgl_analyser::hir::{Argument, Callee, Expr};
use hgl_analyser::{
    Detail, DispatchArm, Program, ServiceInstances, Signature, Type, dispatch_choices,
    dispatch_selector, dispatch_signature,
};
use hgl_diagnostics::Location;

use super::calls::Placed;
use super::{Builder, Call, Held, Input, Operand, Step, Unwritten, Wire, Wired};
use crate::packs::{Captures, Slot, expanded};
use crate::reasons;

/// A program that is run: the application or the tested module and, for a
/// named test, its position there ([`hgl_analyser::DispatchTable::program`]).
pub type ProgramId = (usize, Option<usize>);

/// The programs that call a dispatch, each once.
pub(crate) fn programs(program: &Program) -> BTreeSet<ProgramId> {
    let tables = program.dispatch_tables.iter();
    tables.map(|table| table.program).collect()
}

/// GEN-39g.6: the most layouts that wiring makes for one call that leads into
/// a round. A target gives it to its table of layouts, which in the engine is
/// `hgl_engine::Layouts`. That fails with
/// [`codes::GRAPH_INSTANCE_LIMIT`](crate::codes::GRAPH_INSTANCE_LIMIT) at the
/// call that asks for one more. The engine wires a layout inside the one that
/// refers to it first, so this bounds the depth of its wiring too. The hgraph
/// target gives it to `hglrt::Round`, which wires them one after another.
pub const LAYOUTS: usize = 256;

/// What a call of a dispatch chooses. The call's own inputs are those of the
/// dispatch, and its callee has the public signature.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Dispatched {
    /// The dispatch with this call's generic arguments, as a failure names it
    /// (GEN-39f.2).
    pub name: String,
    /// GEN-39a.4: the public result after substitution, before any contextual read.
    pub result: Option<Type>,
    /// GEN-39a.4: expanded input types in call order, even with no arms.
    pub inputs: Vec<Type>,
    /// The place of the selector among the call's inputs.
    pub selector: usize,
    /// The struct S of the `atomic<S>` that the selector's connection has.
    pub given: Type,
    /// The struct S that the dispatch declares its selector as the `atomic`
    /// of. The calls on one round can each give another struct below it, and
    /// share their layouts (GEN-39g.6).
    pub declared: Type,
    /// What the programs that make this call choose. Empty where none does:
    /// the graph is then wired in no run.
    pub plans: Vec<Plan>,
}

impl Dispatched {
    /// What `program` chooses. `None` where it does not make this call.
    pub fn plan(&self, program: ProgramId) -> Option<&Plan> {
        self.plans
            .iter()
            .find(|plan| plan.programs.contains(&program))
    }
}

/// What some programs choose at one call.
///
/// Where [`Plan::plain`] gives an arm, the call is a plain call of it.
/// Otherwise it is a temporal `switch` (CTRL-2, CTRL-13) over the number of
/// the arm that the struct of the selector's value takes ([`Plan::structs`],
/// then [`Plan::otherwise`]):
///
/// * the graph goes on while the number stays, also when the struct changes
///   (GEN-39e.1), and another number starts its own fresh in that cycle
///   (GEN-39e.2);
/// * without a value no graph runs, and the result is not valid (GEN-39e.3).
///
/// Wiring evaluates the graph of each arm once, before the run (FN-3).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Plan {
    /// The programs that choose so.
    pub programs: Vec<ProgramId>,
    /// The implementations, each once. The place of one is its number.
    pub arms: Vec<Arm>,
    /// The number that each concrete struct of these programs takes.
    pub structs: Vec<(Type, usize)>,
    /// GEN-39f: the number of the block, for a struct the program does not
    /// know. With `None` the call fails in that cycle, with
    /// [`codes::IMPL_UNMATCHED`](crate::codes::IMPL_UNMATCHED), and names
    /// [`Dispatched::name`] and the struct.
    pub otherwise: Option<usize>,
    /// Whether the selector is the `atomic` of an abstract struct.
    pub chooses: bool,
    /// GEN-39g.3: those of [`Plan::programs`] in which this call leads back
    /// to where it stands. It refers to a layout in the table of the call that
    /// led into the round ([`Plan::enters`]), and makes it there if it is the
    /// first to ask for it.
    pub rounds: Vec<ProgramId>,
    /// GEN-39g.6: those in which this call leads into a round from outside it.
    /// Each time it is wired it opens a table of layouts of its own, so two
    /// such calls share none. A layout is told by the arm's [`Arm::callee`] and
    /// [`Arm::instance`], which hold the generic arguments and the functions,
    /// and by the [`Call::layout_values`] at the call.
    pub enters: Vec<ProgramId>,
}

impl Plan {
    /// GEN-39e.5: the implementation that the call is a plain call of in
    /// `program`: of the one that a concrete struct takes, unless the call is
    /// on a round, where it is a `switch` all the same (GEN-39g.4).
    pub fn plain(&self, program: ProgramId) -> Option<&Arm> {
        match self.arms.as_slice() {
            [only] if !self.chooses && !self.rounds.contains(&program) => Some(only),
            _ => None,
        }
    }
}

/// One implementation that a dispatch call can choose.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Arm {
    /// The candidate, or the dispatch itself for its default block.
    pub callee: Callee,
    /// The concrete position in Instances (GEN-2).
    pub instance: Option<usize>,
    /// Where each of the call's inputs goes, in the order of the inputs.
    /// The selector's is the same connection seen as the type that the
    /// implementation writes, with no copy (GEN-39e.4).
    pub inputs: Vec<ArmInput>,
    /// The type it gives, which the call gives as the dispatch's (GEN-39a.4).
    pub result: Option<Type>,
}

impl Call {
    /// GEN-39g.6: the ordinary values that this call gives, in the order of
    /// its inputs. With the arm they tell one layout of a round from another.
    pub fn layout_values(&self) -> impl Iterator<Item = &Input> {
        self.inputs.iter().filter(|input| input.constant.is_some())
    }
}

/// The parameter of an implementation that takes one input of the call.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ArmInput {
    /// Its position in the implementation's expanded signature.
    pub parameter: usize,
    /// The type it has there.
    pub ty: Type,
}

/// The dispatch's signature as one call takes it: the generic arguments in
/// place and each entry of a pack a parameter of its own (FN-8, FN-17). A
/// dispatch with no block has no instance to give it.
pub(super) struct Public {
    pub(super) signature: Signature,
    slots: Option<Vec<Slot>>,
}

impl Public {
    /// `None` where `callee` is no dispatch.
    pub(super) fn of(program: &Program, callee: &Callee, arguments: &[Argument]) -> Option<Self> {
        let id = callee.declaration()?;
        let applied = dispatch_signature(program, id, callee.generics(), callee.type_packs())?;
        let Detail::Callable(declared) = program.modules[id.0].details.get(id.1)? else {
            return None;
        };
        let captures = Captures::of(program, callee, declared, arguments);
        let (signature, slots) = expanded(applied, captures);
        Some(Self { signature, slots })
    }

    /// Where the call's arguments stand among its parameters.
    pub(super) fn placed(&self) -> Placed<'_> {
        match &self.slots {
            Some(slots) => Placed::Expanded(slots),
            None => Placed::Declared,
        }
    }

    /// The declared parameter that the runtime parameter `index` is of.
    fn slot(&self, index: usize) -> Slot {
        match &self.slots {
            Some(slots) => slots[index].clone(),
            None => Slot::fixed(index),
        }
    }
}

impl Builder<'_, '_> {
    /// Lowers `expr`, a call of the dispatch `callee` with `arguments`.
    pub(super) fn dispatch(
        &mut self,
        expr: &Expr,
        held: Held,
        callee: &Callee,
        arguments: &[Argument],
    ) -> Result<Operand, Unwritten> {
        let at = held.named.unwrap_or(expr.at);
        let program = self.site.program;
        let unknown = || Unwritten::new(at, &reasons::WIRE_CALL);
        let id = callee.declaration().ok_or_else(unknown)?;
        let mut public = Public::of(program, callee, arguments).ok_or_else(unknown)?;
        let (declared, known) =
            dispatch_selector(program, callee, arguments).ok_or_else(unknown)?;
        let count = public.signature.parameters.len();
        let selector = (0..count)
            .find(|&index| public.slot(index) == Slot::fixed(declared))
            .ok_or_else(unknown)?;
        // GEN-39e.4: the connection keeps the type that it is given with. A
        // view of it as the declared parent would be a copy.
        let parameter = &mut public.signature.parameters[selector];
        let Type::Atomic(struct_declared) = &parameter.ty else {
            return Err(unknown());
        };
        let struct_declared = struct_declared.as_ref().clone();
        if let Some(known) = known {
            parameter.ty = Type::Atomic(Box::new(known));
        }
        let Type::Atomic(given) = &parameter.ty else {
            return Err(unknown());
        };
        let given = given.as_ref().clone();
        let mut plans = Vec::new();
        for choice in dispatch_choices(program, callee, arguments) {
            let arms = choice
                .arms
                .iter()
                .map(|arm| self.arm(at, arm, &public, arguments))
                .collect::<Result<Vec<_>, _>>()?;
            plans.push(Plan {
                programs: choice.programs,
                arms,
                structs: choice.structs,
                otherwise: choice.otherwise,
                chooses: choice.chooses,
                rounds: Vec::new(),
                enters: Vec::new(),
            });
        }
        let made = self.call_with(
            expr,
            held,
            callee,
            &public.signature.parameters,
            arguments,
            public.placed(),
        )?;
        if let Some(Step::Wire(Wire {
            what: Wired::Call { call },
            ..
        })) = self.steps.last_mut()
        {
            call.dispatch = Some(Box::new(Dispatched {
                name: program.instance_text(id, callee.generics(), callee.type_packs()),
                result: public.signature.result,
                inputs: public
                    .signature
                    .parameters
                    .into_iter()
                    .map(|p| p.ty)
                    .collect(),
                selector,
                given,
                declared: struct_declared,
                plans,
            }));
        }
        Ok(made)
    }

    /// The implementation `found` as this call would run it.
    fn arm(
        &self,
        at: Location,
        found: &DispatchArm,
        public: &Public,
        arguments: &[Argument],
    ) -> Result<Arm, Unwritten> {
        let program = self.site.program;
        let instances = self.site.instances;
        let unknown = || Unwritten::new(at, &reasons::WIRE_CALL);
        let arguments = found.arguments(arguments);
        let instance = if instances.instanced_call(program, &found.callee) {
            let made = instances.find_call(program, &found.callee, &arguments);
            Some(made.ok_or_else(|| Unwritten {
                instance: Some(Box::new((found.callee.clone(), arguments.clone()))),
                ..Unwritten::new(at, &reasons::WIRE_INSTANCE)
            })?)
        } else {
            None
        };
        let (module, declaration) = found.callee.declaration().ok_or_else(unknown)?;
        let details = program.modules[module].details.get(declaration);
        let signature = match (instance, details) {
            (Some(instance), _) => &instance.signature,
            (None, Some(Detail::Callable(signature))) => signature,
            _ => return Err(unknown()),
        };
        let inputs = (0..public.signature.parameters.len())
            .map(|index| {
                let slot = public.slot(index);
                let taken = found.parameters.get(slot.parameter).copied().flatten()?;
                let slot = slot.moved(taken);
                let parameter = match instance {
                    Some(instance) => instance.slot(&slot)?,
                    None => slot.is_fixed().then_some(slot.parameter)?,
                };
                let ty = signature.parameters.get(parameter)?.ty.clone();
                Some(ArmInput { parameter, ty })
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(unknown)?;
        Ok(Arm {
            callee: found.callee.clone(),
            instance: instance.map(|item| item.position),
            inputs,
            result: signature.result.clone(),
        })
    }
}
