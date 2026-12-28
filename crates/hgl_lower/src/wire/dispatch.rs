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

use hgl_analyser::hir::{Argument, Body, Callee, Expr, Local, ValueCategory};
use hgl_analyser::{
    Detail, DispatchArm, INSTANCES, LocalKind, Program, ServiceInstances, Signature, Type,
    dispatch_choices, dispatch_selector, dispatch_signature,
};
use hgl_diagnostics::Location;

use super::calls::Placed;
use super::{Builder, Held, Operand, Step, Unwritten, Wire, Wired};
use crate::graphs::implementation_built;
use crate::packs::{Captures, Slot};
use crate::reasons;
use crate::selection::Built;

/// A program that is run: the application or the tested module and, for a
/// named test, its position there ([`hgl_analyser::DispatchTable::program`]).
pub type ProgramId = (usize, Option<usize>);

/// GEN-39g.6: the most layouts that wiring makes for the calls on one round.
/// It fails with [`codes::GRAPH_INSTANCE_LIMIT`](crate::codes::GRAPH_INSTANCE_LIMIT)
/// at the call that asks for one more.
pub const LAYOUTS: usize = INSTANCES;

/// What a call of a dispatch chooses. The call's own inputs are those of the
/// dispatch, and its callee has the public signature.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Dispatched {
    /// The dispatch with this call's generic arguments, as a failure names it
    /// (GEN-39f.2).
    pub name: String,
    /// The place of the selector among the call's inputs.
    pub selector: usize,
    /// The struct S of the `atomic<S>` that the selector's connection has.
    pub given: Type,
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

    /// Each implementation that some program can choose here.
    pub(crate) fn arms(&self) -> impl Iterator<Item = &Arm> {
        self.plans.iter().flat_map(|plan| &plan.arms)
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
    /// to where it stands. The calls on a round and the one that leads into
    /// it share one layout for each arm's [`Arm::callee`] and
    /// [`Arm::instance`] and the values given to its `const` parameters
    /// (GEN-39g.6). A layout is made once and referred to again, and
    /// [`LAYOUTS`] bounds how many there are.
    pub rounds: Vec<ProgramId>,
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
    /// GEN-39e.7: what happens when its graph is built, as for a branch of a
    /// `switch` ([`Branch::built`](crate::selection::Branch::built)).
    pub built: Built,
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
/// place and each entry of a pack a parameter of its own (FN-8, FN-17).
struct Public {
    signature: Signature,
    slots: Option<Vec<Slot>>,
}

impl Public {
    fn of(program: &Program, callee: &Callee, arguments: &[Argument]) -> Option<Self> {
        let id = callee.declaration()?;
        let Detail::Callable(declared) = program.modules[id.0].details.get(id.1)? else {
            return None;
        };
        let captures = Captures::of(program, callee, declared, arguments);
        let mut signature =
            dispatch_signature(program, id, callee.generics(), callee.type_packs())?;
        // A dispatch may have no body. Expansion needs only its parameters.
        let mut body = Body {
            locals: signature
                .parameters
                .iter()
                .map(|parameter| Local {
                    at: parameter.at,
                    name: parameter.name.clone(),
                    kind: LocalKind::Parameter,
                    ty: parameter.ty.clone(),
                    category: ValueCategory::Value,
                })
                .collect(),
            statements: Vec::new(),
        };
        let (slots, _) = captures.expand(&mut signature, &mut body);
        Some(Self { signature, slots })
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
                .map(|arm| self.arm(expr, at, arm, &public, arguments))
                .collect::<Result<Vec<_>, _>>()?;
            plans.push(Plan {
                programs: choice.programs,
                arms,
                structs: choice.structs,
                otherwise: choice.otherwise,
                chooses: choice.chooses,
                rounds: Vec::new(),
            });
        }
        let placed = match &public.slots {
            Some(slots) => Placed::Expanded(slots),
            None => Placed::Declared,
        };
        let made = self.call_with(
            expr,
            held,
            callee,
            &public.signature.parameters,
            arguments,
            placed,
        )?;
        if let Some(Step::Wire(Wire {
            what: Wired::Call { call },
            ..
        })) = self.steps.last_mut()
        {
            call.dispatch = Some(Box::new(Dispatched {
                name: program.instance_text(id, callee.generics(), callee.type_packs()),
                selector,
                given,
                plans,
            }));
        }
        Ok(made)
    }

    /// The implementation `found` as this call would run it.
    fn arm(
        &self,
        expr: &Expr,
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
            built: implementation_built(program, instances, &found.callee, &arguments, expr.at),
        })
    }
}
