//! Writes a `reduce` (RED-1 to RED-6, RED-9). Part of the hgl-rust transpiler.
//!
//! ```text
//! Reduction --[Writer]--> wiring.reduce::<Combine0, _>(items, zero)
//!                     or  wiring.reduce_graph(.., items, zero, |wiring, left, right| { .. })
//! FixedFold --[Writer]--> wiring.reduce_fixed(.., items, zero, |wiring, left, right| { .. })
//! ```
//!
//! Over a dictionary the engine has one node, which keeps a tree of the results. Where
//! the function is one of ordinary values a step is a call in that node and needs no
//! memory but that of its result. Any other function is a graph, which the closure wires
//! once and the engine starts for each step.
//!
//! Over a list of a fixed size each step is a selection in the graph around (RED-9), so
//! the closure wires the function once for each position. Lowering says what core's own
//! fold combines ([`FixedFold`]), and whether from the first valid member or from the
//! seed.
//!
//! Members and results are scalars. In a closure an input has its name again, as in that
//! of a `map`.

use std::fmt::Write as _;

use hgl_analyser::{Detail, Type};
use hgl_diagnostics::Location;
use hgl_lower::operations::Form as OperationForm;
use hgl_lower::selection::{Graph, Output};
use hgl_lower::wire::{Binding, Call, FixedFold, Lifted, Operand, Reduction, Wired};

use super::{STR, Writer, indent, scalar_type};
use crate::collections::Keyed;
use crate::names;
use crate::natives;
use crate::program::place;
use crate::windows::Window;

/// What a function of two values of one type is as Rust.
struct Combined {
    /// The names of its two parameters.
    names: [String; 2],
    /// Its value, over these. It can leave with a `Fault`.
    value: String,
}

impl Writer<'_> {
    /// RED-3, RED-4: the tree form over the values of a dictionary. `ends` as for the
    /// statements around it.
    pub(super) fn reduction(&mut self, fold: &Reduction, depth: usize, ends: bool) -> String {
        let value = match self.written_reduction(fold) {
            Ok(value) => value,
            Err(what) => {
                self.decline(fold.at, what);
                return String::new();
            }
        };
        let desc = self.reduce_desc(fold.at);
        // EXPR-2: in the order written, and what the function captures after them.
        let (items, zero) = (self.input_name(), self.input_name());
        let mut given = vec![(fold.list.position, items.as_str(), &fold.list.binding)];
        given.extend(
            fold.seed
                .iter()
                .map(|seed| (seed.position, zero.as_str(), &seed.binding)),
        );
        given.sort_by_key(|(position, ..)| *position);
        let mut before = String::new();
        for (_, name, binding) in given {
            let from = self.supplied(binding);
            let from = match &binding.ty {
                Type::Nullable(_) => format!("wiring.present({from})"),
                _ => from,
            };
            let _ = writeln!(before, "{}let {name} = {from};", indent(depth));
        }
        let zero = match &fold.seed {
            Some(_) => format!("::std::option::Option::Some({zero})"),
            None => "::std::option::Option::None".to_owned(),
        };
        let made = match self.combined(&fold.child, value) {
            Some(combined) => {
                let step = self.combining(&combined, value, &desc);
                format!("wiring.reduce::<{step}, _>({items}, {zero})")
            }
            None => {
                let captures = self.captured(&fold.captures, &mut before, depth);
                let step = self.step_graph(&fold.child, &fold.captures, &captures, value, depth);
                format!("wiring.reduce_graph({desc}, {items}, {zero}, {step})")
            }
        };
        let mut text = self.noted(depth);
        text.push_str(&before);
        text.push_str(&self.placed(Some(&fold.gives), false, &made, depth, ends));
        if !matches!(fold.gives, Output::Returned(_)) {
            text.push_str(&self.checked(depth));
        }
        text
    }

    /// RED-3, RED-5: the fold over a list of a fixed size that `call` is of. `None` where
    /// the members or the result are no scalars: core's own body then says what is not
    /// written.
    pub(super) fn fixed_fold(
        &mut self,
        fold: &FixedFold,
        call: &Call,
        at: Location,
    ) -> Option<String> {
        let (_, result) = (scalar_type(&fold.member)?, scalar_type(&fold.accumulator)?);
        if self.uncarried(&fold.child, &fold.captures).is_some() {
            return None;
        }
        let input = |written: Option<usize>| {
            let mut inputs = call.inputs.iter();
            inputs.find(|input| input.written == written)
        };
        let (list, seed) = (input(Some(fold.items))?, input(fold.zero)?);
        let list_type = self.list_type(call, fold)?;
        let (items, zero) = (self.input_name(), self.input_name());
        let desc = self.reduce_desc(at);
        let wires = self.wire_type(&list_type, at);
        let mut before = String::from("{ ");
        // EXPR-2: each is a name or a literal, so the order here changes nothing.
        let from = match &list.from {
            Ok(from) => match self.borrowed_name(from) {
                Some(name) => name,
                None => format!("&{}", self.operand(from, at)),
            },
            Err(unwritten) => {
                self.refuse(unwritten);
                return Some(String::new());
            }
        };
        let _ = write!(before, "let {items}: &{wires} = {from}; ");
        let mut from = match &seed.from {
            Ok(from) => self.operand(from, at),
            Err(unwritten) => {
                self.refuse(unwritten);
                return Some(String::new());
            }
        };
        // RED-8: the identity of a tree is a `V?`.
        if fold.tree {
            from = format!("wiring.present({from})");
        }
        let _ = writeln!(before, "let {zero} = {from};");
        let captures = self.captured(&fold.captures, &mut before, 1);
        let step = self.step_graph(&fold.child, &fold.captures, &captures, result, 1);
        let method = if fold.tree {
            "reduce_fixed"
        } else {
            "reduce_fixed_ordered"
        };
        Some(format!(
            "{before}    wiring.{method}({desc}, {items}, {zero}, {step}) }}"
        ))
    }

    /// The type of the list that `call` folds: of as many members as it has.
    fn list_type(&self, call: &Call, fold: &FixedFold) -> Option<Type> {
        let instance = self.lowered.instances.at(call.instance?)?;
        let list = call
            .inputs
            .iter()
            .find(|input| input.written == Some(fold.items))?;
        let parameter = instance.signature.parameters.get(list.parameter)?;
        matches!(parameter.ty, Type::List { size: Some(_), .. }).then(|| parameter.ty.clone())
    }

    /// The Rust type of a member of `fold`, or what of it is not written.
    fn written_reduction(&self, fold: &Reduction) -> Result<&'static str, String> {
        let ty = &fold.list.binding.ty;
        let value = match (ty, Keyed::of(ty)) {
            (_, Some(Keyed::Dict(_, value))) if scalar_type(&fold.member) == Some(value) => value,
            (Type::Set(_), _) => return Err("a `reduce` over a set".into()),
            (Type::List { .. }, _) => return Err("a `reduce` over a list that grows".into()),
            _ => return Err(format!("a `reduce` over a connection of `{ty}`")),
        };
        if let Some(seed) = &fold.seed {
            let ty = &seed.binding.ty;
            let payload = match ty {
                Type::Nullable(payload) => payload,
                ty => ty,
            };
            if scalar_type(payload) != Some(value) {
                return Err(format!("a `reduce` whose `zero` is a `{ty}`"));
            }
        }
        if let Some(binding) = self.uncarried(&fold.child, &fold.captures) {
            let ty = &binding.ty;
            return Err(format!(
                "a `reduce` whose function reads a `{ty}` around it"
            ));
        }
        Ok(value)
    }

    /// The first of the `captures` of `child` that a step cannot take from the graph
    /// around: it takes an ordinary scalar, and a connection of one or of a window.
    fn uncarried<'b>(&self, child: &Graph, captures: &'b [Binding]) -> Option<&'b Binding> {
        let mut slots = captures.iter().enumerate();
        let found = slots.find(|(slot, binding)| {
            let configured = child.captures.configured.contains(&(slot + 2));
            let window = || Window::of(self.lowered.program, &binding.ty).is_some();
            scalar_type(&binding.ty).is_none() && (configured || !window())
        });
        found.map(|(_, binding)| binding)
    }

    /// What the engine reports of the `reduce` at `at`.
    fn reduce_desc(&mut self, at: Location) -> String {
        self.piece.engine.insert("Place");
        let at = place(self.lowered, self.module, at);
        format!("const {{ &::hgl_engine::NodeDesc {{ name: \"reduce\", at: {at} }} }}")
    }

    /// The name of one more input of a closure of this function.
    fn input_name(&mut self) -> String {
        self.member_count += 1;
        names::member(self.member_count - 1)
    }

    /// What the graph around gives for `binding`.
    fn supplied(&mut self, binding: &Binding) -> String {
        match &binding.from {
            Ok(from) => self.operand(from, binding.at),
            Err(unwritten) => {
                self.refuse(unwritten);
                String::new()
            }
        }
    }

    /// FN-14: names what the function captures, in `before`, and gives these names.
    fn captured(&mut self, captures: &[Binding], before: &mut String, depth: usize) -> Vec<String> {
        let mut names = Vec::with_capacity(captures.len());
        for binding in captures {
            let (name, from) = (self.input_name(), self.supplied(binding));
            let _ = writeln!(before, "{}let {name} = {from};", indent(depth));
            names.push(name);
        }
        names
    }

    /// The closure that wires the graph of a step for its two sides, whose result is a
    /// `result`. `names` are those of its `captures`.
    fn step_graph(
        &mut self,
        child: &Graph,
        captures: &[Binding],
        names: &[String],
        result: &str,
        depth: usize,
    ) -> String {
        let tab = indent(depth + 1);
        let (left, right) = (self.input_name(), self.input_name());
        let mut text = format!("|wiring, {left}, {right}| {{\n");
        let mut inputs = vec![left, right];
        for (slot, (name, binding)) in names.iter().zip(captures).enumerate() {
            if child.captures.configured.contains(&(slot + 2)) {
                // A text is no `Copy`, and the function can take it more than once.
                let text = scalar_type(&binding.ty) == Some(STR);
                inputs.push(if text {
                    format!("{name}.clone()")
                } else {
                    name.clone()
                });
            } else {
                let _ = writeln!(text, "{tab}let {name} = wiring.outer({name});");
                inputs.push(name.clone());
            }
        }
        // A failure in a step leaves its closure (ERR-17).
        let left = format!("return wiring.replay::<{result}>(vec![]);");
        let abort = std::mem::replace(&mut self.abort, left);
        let around = std::mem::replace(&mut self.inputs, inputs);
        // The steps of the function number their connections from zero again.
        let temps = self.borrowed_temps.clone();
        let (producers, call) = child.call();
        for step in producers {
            text.push_str(&self.step(step, call.at, depth + 1, false));
        }
        let made = self.wired(call);
        self.borrowed_temps = temps;
        self.inputs = around;
        self.abort = abort;
        let _ = write!(text, "{tab}{made}\n{}}}", indent(depth));
        text
    }

    /// FN-6, NUM-3: what `child` is as a function of two ordinary values of the Rust type
    /// `ty`, where it is no more than that. `None` for any other, which is a graph.
    fn combined(&mut self, child: &Graph, ty: &str) -> Option<Combined> {
        let (producers, call) = child.call();
        let Wired::Lifted { lifted, .. } = &call.what else {
            return None;
        };
        if !producers.is_empty() || !takes_both_sides(lifted, ty) {
            return None;
        }
        let id = lifted.call.callee.declaration()?;
        let program = self.lowered.program;
        let (unit, operation) = (
            &program.modules[id.0],
            self.lowered.operations.get(id.0, id.1),
        );
        let operation = operation.filter(|id| id.get().form == OperationForm::Candidate);
        if let Some(operation) = operation {
            let Detail::Callable(signature) = &unit.details[id.1] else {
                return None;
            };
            let [left, right] = signature.parameters.as_slice() else {
                return None;
            };
            let scalar = |ty: &Type| scalar_type(ty);
            let result = signature.result.as_ref().and_then(scalar);
            if [scalar(&left.ty), scalar(&right.ty), result] != [Some(ty); 3] {
                return None;
            }
            let generics = lifted.call.callee.generics();
            let (_, native) = natives::resolve(operation, signature, generics).ok()?;
            self.piece.rules |= native.uses_rules();
            self.piece.fails |= native.fails;
            let mut value = native.rust.to_owned();
            if native.fails {
                // ERR-17.3, ERR-17.5: the native fails at the function given.
                let at = place(self.lowered, self.module, lifted.at);
                value = format!(
                    "{{ let result = {value}; result.map_err(|fault| crate::failed(fault, {at}))? }}"
                );
            }
            if native.result == "str" {
                value = format!("{STR}::from({value})");
            }
            return Some(Combined {
                names: [left.name.clone(), right.name.clone()],
                value,
            });
        }
        let position = lifted.call.instance;
        let instance = position.and_then(|position| self.lowered.instances.at(position));
        let suffix = instance.map(|instance| instance.suffix.as_str());
        let function = self.lowered.functions.get(id, suffix)?;
        let parameters = function.locals.iter().take(function.parameters);
        let same = |of: &Type| scalar_type(of) == Some(ty);
        if function.parameters != 2
            || !parameters.map(|local| &local.ty).all(same)
            || !function.result.as_ref().is_some_and(same)
        {
            return None;
        }
        let used = (id.0, id.1, function.of.instance.clone());
        self.piece.uses(used, lifted.at, self.names.core);
        let path = self.names.path(self.module, id, instance);
        Some(Combined {
            names: ["left".to_owned(), "right".to_owned()],
            value: format!("{path}(left, right)?"),
        })
    }

    /// Writes the type of a step that is `combined`, and gives its name.
    fn combining(&mut self, combined: &Combined, ty: &str, desc: &str) -> String {
        let name = format!("Combine{}", self.node_count);
        self.node_count += 1;
        let Combined {
            names: [left, right],
            value,
        } = combined;
        let _ = writeln!(
            self.nodes,
            "    #[derive(Default)]
    struct {name};
    impl ::hgl_engine::ReduceStep for {name} {{
        type Member = {ty};
        type Acc = {ty};
        const DESC: &'static ::hgl_engine::NodeDesc = {desc};
        fn combine(&mut self, {left}: {ty}, {right}: &{ty}) -> ::std::result::Result<::hgl_engine::Reduction<{ty}>, ::hgl_engine::Fault> {{
            let {right} = {right}.clone();
            Ok(::hgl_engine::Reduction::Value({value}))
        }}
    }}"
        );
        name
    }
}

/// Whether `lifted` takes the two sides as they are, each a `ty`, and nothing else.
fn takes_both_sides(lifted: &Lifted, ty: &str) -> bool {
    let inputs = &lifted.call.inputs;
    inputs.len() == 2
        && lifted.call.publishes.is_empty()
        && inputs.iter().enumerate().all(|(slot, input)| {
            let side = matches!(&input.from, Ok(Operand::Input { index, .. }) if *index == slot);
            let admits = input
                .written
                .and_then(|written| lifted.admits.get(written))
                .and_then(Option::as_ref);
            side && input.reads.is_empty()
                && admits.is_some_and(|admits| {
                    scalar_type(&admits.input) == Some(ty)
                        && !admits.holds_back
                        && admits.fallback.is_none()
                        && admits.entries.is_none()
                })
        })
}
