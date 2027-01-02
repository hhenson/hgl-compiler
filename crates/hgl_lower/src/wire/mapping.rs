//! MAP-1, RED-3, RED-5: turn the analyser's selected callback into a child graph.
//! Written arguments belong to the parent. The child sees only its boundary
//! positions, including the enclosing values an anonymous function captures.

use std::rc::Rc;

use hgl_analyser::hir::{Argument, Callee, Expr, ExprKind, ValueCategory};
use hgl_analyser::{ConstantValue, DeclarationKind, Detail, INTERFACE_PATH, Program, Type};
use hgl_diagnostics::Location;

use super::readers::Collector;
use super::{Builder, Held, Operand, Unwritten, Wired, anonymous_arguments};
use crate::calls::{
    self, KeyedMapInput, KeyedMapProblem, fixed_list_reduction, fixed_map_call, keyed_map_call,
    ordered_list_reduction,
};
use crate::reasons;
use crate::selection::{Captures, Graph, Output, Site, Step, bind_expression};
use crate::statement::Statement;
use crate::types::fixed_list_size;

/// A value or connection supplied by the enclosing graph (FN-3, FN-14).
#[derive(Clone, Debug)]
pub struct Binding {
    /// Where the input is supplied.
    pub at: Location,
    /// Its type at the boundary.
    pub ty: Type,
    /// A refusal stays beside its siblings in evaluation order (EXPR-2).
    pub from: Result<Operand, Unwritten>,
}

/// A written map or reduction argument (EXPR-2).
#[derive(Clone, Debug)]
pub struct Parent {
    /// Position in the source argument list, including static arguments.
    pub position: usize,
    /// The parent's operand.
    pub binding: Binding,
}

/// How one child obtains its argument (MAP-5, MAP-9, FN-14).
#[derive(Clone, Debug)]
pub enum MapSource {
    /// The current key or position.
    Key,
    /// One entry of this connection, or one member of it where it is a set.
    Split(Parent),
    /// The entire connection.
    Whole(Parent),
    /// A written ordinary argument.
    Configured(Parent),
    /// A local captured by an anonymous callback.
    Captured(Result<Operand, Unwritten>),
}

/// The input of one map child after splitting (MAP-5, MAP-6).
#[derive(Clone, Debug)]
pub struct MapInput {
    /// Its parent operand or injected key.
    pub source: MapSource,
    /// Where the callback takes this input.
    pub at: Location,
    /// The type the child sees.
    pub ty: Type,
}

/// A map and its one graph per member (MAP-1, MAP-2).
#[derive(Clone, Debug)]
pub struct KeyedMap {
    /// The map call.
    pub at: Location,
    /// Whether the children correspond to list positions (MAP-6).
    pub positional: bool,
    /// The supplied lifecycle keys, if any (MAP-5).
    pub keys: Option<Parent>,
    /// A written join, even where only its evaluation matters (EXPR-2, MAP-5).
    pub join: Option<Parent>,
    /// Callback slots, in parameter order (MAP-9).
    pub inputs: Vec<MapInput>,
    /// The graph applied to each member. It gives nothing where its
    /// function does, and then nor does the map (MAP-10).
    pub child: Graph,
    /// The resulting list or dictionary. None for a map standing alone,
    /// one of a function that gives no result.
    pub gives: Option<Output>,
}

/// Which keys of the split arguments have a member (MAP-5), in the order that core
/// declares them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    /// Those that every one has.
    Inner,
    /// Those that any has.
    Outer,
    /// Those of the first.
    Left,
}

impl Join {
    /// The one that the option `value` is, where it is a literal. The analyser gave it its
    /// type, core's `Join`.
    fn literal(value: &Expr) -> Option<Self> {
        let ExprKind::EnumMember { member, .. } = &value.kind else {
            return None;
        };
        [Self::Inner, Self::Outer, Self::Left].get(*member).copied()
    }
}

/// Which children a map has (MAP-5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Membership {
    /// One for each of the explicit `keys`, whatever the split arguments have.
    Given,
    /// One for each key or position of the only split argument, whatever the join.
    Only,
    /// Those that the join of several takes.
    Joined(Join),
}

/// What the graph around evaluates for a map (EXPR-2).
#[derive(Clone, Copy, Debug)]
pub enum MapOperand<'a> {
    /// The explicit `keys`.
    Keys(&'a Parent),
    /// The input at this position of [`KeyedMap::inputs`].
    Input(usize),
}

impl KeyedMap {
    /// MAP-5: which children there are. Explicit `keys` take precedence over the join.
    /// `None` where only wiring knows the join, which is evaluated all the same.
    pub fn membership(&self) -> Option<Membership> {
        let join = self.written_join()?;
        let split = |input: &&MapInput| matches!(input.source, MapSource::Split(_));
        Some(if self.keys.is_some() {
            Membership::Given
        } else if self.inputs.iter().filter(split).count() == 1 {
            Membership::Only
        } else {
            Membership::Joined(join)
        })
    }

    /// EXPR-2: the operands of the map in the order in which the graph around evaluates
    /// them, `keys` among them where they are written. The join is none: where it is
    /// known, it is a literal.
    pub fn operands(&self) -> Vec<MapOperand<'_>> {
        let inputs = self.evaluation_order().into_iter();
        let mut operands: Vec<_> = inputs.map(MapOperand::Input).collect();
        if let Some(keys) = &self.keys {
            let before = |operand: &MapOperand<'_>| match operand {
                MapOperand::Input(slot) => match &self.inputs[*slot].source {
                    MapSource::Split(from)
                    | MapSource::Whole(from)
                    | MapSource::Configured(from) => from.position < keys.position,
                    MapSource::Captured(_) | MapSource::Key => false,
                },
                MapOperand::Keys(_) => true,
            };
            let at = operands.partition_point(before);
            operands.insert(at, MapOperand::Keys(keys));
        }
        operands
    }

    /// MAP-5: the join, where the source says it. `None` where `keys` are given, and
    /// where only wiring knows the option's value.
    pub fn known_join(&self) -> Option<Join> {
        self.keys.is_none().then(|| self.written_join())?
    }

    /// MAP-5: the same where `keys` are given too. They take precedence, and the option
    /// is still evaluated (EXPR-2).
    fn written_join(&self) -> Option<Join> {
        let Some(join) = &self.join else {
            return Some(Join::Inner);
        };
        let Ok(Operand::Value { value }) = &join.binding.from else {
            return None;
        };
        Join::literal(&value.value)
    }

    /// EXPR-2, MAP-9: the positions of the inputs in the order in which the graph
    /// around evaluates them: the written arguments, then what the callback
    /// captures. The key is no input of that graph.
    pub fn evaluation_order(&self) -> Vec<usize> {
        let written = |input: &MapInput| match &input.source {
            MapSource::Split(from) | MapSource::Whole(from) | MapSource::Configured(from) => {
                Some(from.position)
            }
            MapSource::Captured(_) => Some(usize::MAX),
            MapSource::Key => None,
        };
        let inputs = self.inputs.iter().enumerate();
        let mut order: Vec<_> = inputs
            .filter_map(|(slot, input)| Some((written(input)?, slot)))
            .collect();
        order.sort_unstable();
        order.into_iter().map(|(_, slot)| slot).collect()
    }
}

/// A fold over a child graph (RED-3, RED-4, RED-5). It is grouped from the left over a
/// list or a set, and in any way over the values of a dictionary.
#[derive(Clone, Debug)]
pub struct Reduction {
    /// The reduction call.
    pub at: Location,
    /// The list, set or dictionary to visit.
    pub list: Parent,
    /// The initial accumulator, including any TYPE-14 view.
    pub seed: Option<Parent>,
    /// RED-3, RED-4: start from the first member of a nonempty collection.
    pub tree: bool,
    /// RED-2: publish gaps as null before applying the step guard.
    pub gaps_as_null: bool,
    /// The type of one member.
    pub member: Type,
    /// Enclosing inputs after the accumulator and member (FN-14).
    pub captures: Vec<Binding>,
    /// The graph combining the accumulator and member.
    pub child: Graph,
    /// The final accumulator.
    pub gives: Output,
}

/// What core's own fold over a list of a fixed size combines its members with (RED-3,
/// RED-5). Core writes that fold in HGL, and the call that has this names its instance. A
/// target that does not write all of the body folds with this instead: from the first
/// valid member or the seed, in the order of the positions.
#[derive(Clone, Debug)]
pub struct FixedFold {
    /// The source position of the list among the call's arguments ([`Input::written`]).
    ///
    /// [`Input::written`]: super::Input::written
    pub items: usize,
    /// That of the seed or the identity, which a tree can leave out.
    pub zero: Option<usize>,
    /// RED-3: start from the first valid member. The ordered form starts from its seed.
    pub tree: bool,
    /// The type of one member.
    pub member: Type,
    /// What is accumulated, and the type of the result.
    pub accumulator: Type,
    /// Enclosing inputs after the accumulator and member (FN-14).
    pub captures: Vec<Binding>,
    /// The graph combining the accumulator and member.
    pub child: Graph,
}

/// What core's own map over lists of a fixed size does at each position (MAP-7): a call of
/// the function in the graph of the map's caller. Core writes that map in HGL, and the
/// call that has this names its instance. A target that does not write all of the body
/// wires these calls instead, one for each position in turn.
#[derive(Clone, Debug)]
pub struct FixedMap {
    /// How many positions there are.
    pub count: usize,
    /// The join, which changes nothing here. `None` where the source does not say it: it is
    /// then no input of a position, and the graph around still evaluates it once (EXPR-2,
    /// MAP-5).
    pub join: Option<Join>,
    /// Callback slots, in parameter order (MAP-9), and then what it captures (FN-14).
    pub inputs: Vec<FixedInput>,
    /// The call of the function at one position. It gives nothing where that does.
    pub child: Graph,
    /// The type of the result at one position, if there is one.
    pub gives: Option<Type>,
}

/// One input of the call at a position.
#[derive(Clone, Debug)]
pub struct FixedInput {
    /// Where it comes from.
    pub source: FixedSource,
    /// The type that the function sees.
    pub ty: Type,
}

/// How a position of a [`FixedMap`] obtains an input (MAP-2). An argument is named by its
/// source position among those of the call ([`Input::written`](super::Input::written)).
#[derive(Clone, Debug)]
pub enum FixedSource {
    /// The position itself, as a connection (MAP-9).
    Key,
    /// The element of this argument at the position.
    Split(usize),
    /// This argument as it is, a connection.
    Whole(usize),
    /// This argument, an ordinary value.
    Configured(usize),
    /// What a function written in place captures.
    Captured(Box<Binding>),
}

/// The refusal of a map that is one of core's, and cannot be bound.
pub(super) fn problem(issue: KeyedMapProblem) -> Unwritten {
    match issue {
        KeyedMapProblem::ConstantKey(at) => Unwritten::ruled_out(at, "MAP-9"),
        // FN-17a, item 4: a child written in place can declare no parameter that
        // takes a function.
        KeyedMapProblem::FunctionArgument(at) => Unwritten::ruled_out(at, "FN-17"),
        KeyedMapProblem::DeferredFunction(at) => Unwritten::new(at, &reasons::MAP_DEFERRED),
    }
}

/// True where `callee` is a mesh.
pub(super) fn asks(program: &Program, callee: &Callee) -> bool {
    callee.declaration().is_some_and(|(module, declaration)| {
        program.modules[module].declarations[declaration].kind == DeclarationKind::Mesh
    })
}

/// True where `argument` of a call of `callee`, a mesh, is its `path`.
pub(super) fn names_path(program: &Program, callee: &Callee, argument: &Argument) -> bool {
    let parameter = || {
        let (module, declaration) = callee.declaration()?;
        let Detail::Callable(signature) = &program.modules[module].details[declaration] else {
            return None;
        };
        signature.parameters.get(argument.parameter?)
    };
    parameter().is_some_and(|item| item.configuration && item.name == INTERFACE_PATH)
}

impl MapSource {
    /// What the graph around gives for this input. `None` for the key, which is no operand
    /// of that graph.
    pub fn operand(&self) -> Option<&Result<Operand, Unwritten>> {
        match self {
            Self::Split(parent) | Self::Whole(parent) | Self::Configured(parent) => {
                Some(&parent.binding.from)
            }
            Self::Captured(from) => Some(from),
            Self::Key => None,
        }
    }

    /// The member type of the set that this splits. MAP-2: it "reads as the
    /// dictionary that has each member as the entry of its own key". That
    /// dictionary is the map's own, so no child designates a part of the set.
    pub fn split_set(&self) -> Option<&Type> {
        match self {
            Self::Split(parent) => split_set(&parent.binding.ty),
            _ => None,
        }
    }
}

/// The member type of `ty`, the type of a split argument, where it is a set.
pub(crate) fn split_set(ty: &Type) -> Option<&Type> {
    match ty {
        Type::Set(member) => Some(member),
        _ => None,
    }
}

impl Builder<'_, '_> {
    pub(super) fn mapping(
        &mut self,
        value: &Expr,
        held: &Held,
    ) -> Option<Result<Operand, Unwritten>> {
        let ExprKind::Call {
            callee, arguments, ..
        } = &value.kind
        else {
            return None;
        };
        let program = self.site.program;
        if let Some(map) = keyed_map_call(program, value) {
            return Some(match map {
                Ok(map) => self.keyed_map(value, arguments, map, held),
                Err(issue) => Ok(self.refused(value, problem(issue))),
            });
        }
        if matches!(callee, Callee::DeferredOperator(_)) {
            let issue = arguments
                .iter()
                .find_map(|arg| keyed_map_call(program, &arg.value)?.err())?;
            return Some(Ok(self.refused(value, problem(issue))));
        }
        ordered_list_reduction(program, value)
            .map(|fold| self.reduction(value, arguments, fold, held))
    }

    // EXPR-2: held positions apply only to this call, never to its operands.
    fn parent(
        &mut self,
        position: usize,
        value: &Expr,
        port: Option<&Type>,
        held: &Held,
        // TYPE-14: the value is a `T` where the port is a `T?`.
        widened: bool,
    ) -> Parent {
        let ty = port.unwrap_or(&value.ty);
        let from = if let Some(index) = held.given.iter().position(|&p| p == position) {
            let input = Operand::Input { index };
            if widened {
                Ok(self.push(
                    value.at,
                    Wired::View {
                        of: Ok(input),
                        ty: ty.clone(),
                    },
                    ty,
                    false,
                ))
            } else {
                Ok(input)
            }
        } else {
            // The reduction's seed is a `T` where its accumulator is a `T?`,
            // a fact the analyser records on the reduction, not the seed.
            let from = if widened && !value.widened {
                let marked = Expr {
                    widened: true,
                    ..value.clone()
                };
                self.binding(&marked, port)
            } else {
                self.binding(value, port)
            };
            if from.is_ok() {
                bind_expression(&mut self.bound, value);
            }
            from
        };
        Parent {
            position,
            binding: Binding {
                at: value.at,
                ty: ty.clone(),
                from,
            },
        }
    }

    fn binding(&mut self, value: &Expr, port: Option<&Type>) -> Result<Operand, Unwritten> {
        match port {
            Some(ty) => self.connection(value, ty),
            None => Ok(self.ordinary(value)),
        }
    }

    fn keyed_map(
        &mut self,
        value: &Expr,
        arguments: &[Argument],
        map: calls::KeyedMap<'_>,
        held: &Held,
    ) -> Result<Operand, Unwritten> {
        if let Some(keys) = map.keys
            && !matches!(arguments[keys].value.ty, Type::Set(_))
        {
            let error = Unwritten::new(arguments[keys].value.at, &reasons::MAP_KEYS);
            return Ok(self.refused(value, error));
        }
        let ExprKind::Call {
            arguments: bound, ..
        } = &map.callback.kind
        else {
            unreachable!("MAP-1 binds a call")
        };
        let mut ports = vec![None; arguments.len()];
        for &source in &map.inputs {
            match source {
                KeyedMapInput::Key => {}
                KeyedMapInput::Split(i) | KeyedMapInput::Whole(i) => ports[i] = Some(true),
                KeyedMapInput::Configuration(i) => ports[i] = Some(false),
            }
        }
        // EXPR-2: lower before reordering. Each supplied slot takes its
        // operand once, including when the key is in the middle (MAP-9).
        let mut keys = None;
        let mut join = None;
        let mut parents = vec![None; arguments.len()];
        for (i, arg) in arguments.iter().enumerate() {
            let v = &arg.value;
            if Some(i) == map.keys {
                keys = Some(self.parent(i, v, Some(&v.ty), held, false));
            } else if Some(i) == map.join {
                join = Some(self.parent(i, v, None, held, false));
            } else if let Some(port) = ports[i] {
                parents[i] = Some(self.parent(i, v, port.then_some(&v.ty), held, false));
            }
        }
        let mut take = |i: usize| parents[i].take().expect("one argument per map slot");
        let mut inputs = Vec::new();
        let mut given = Vec::new();
        for (position, (source, arg)) in map.inputs.into_iter().zip(bound).enumerate() {
            let source = match source {
                KeyedMapInput::Key => MapSource::Key,
                KeyedMapInput::Split(i) => MapSource::Split(take(i)),
                KeyedMapInput::Whole(i) => MapSource::Whole(take(i)),
                KeyedMapInput::Configuration(i) => MapSource::Configured(take(i)),
            };
            let ty = &arg.value.ty;
            given.push((
                position,
                (!matches!(source, MapSource::Configured(_))).then(|| ty.clone()),
            ));
            inputs.push(MapInput {
                source,
                at: arg.value.at,
                ty: ty.clone(),
            });
        }
        let (child, captures) = self.callback(map.callback, given, false, map.has_result)?;
        inputs.extend(captures.into_iter().map(|binding| MapInput {
            at: binding.at,
            ty: binding.ty,
            source: MapSource::Captured(binding.from),
        }));
        let name = self.next();
        self.steps.push(Step::KeyedMap(Box::new(KeyedMap {
            at: value.at,
            positional: map.positional,
            keys,
            join,
            inputs,
            child,
            gives: Some(Output::Value {
                name,
                ty: value.ty.clone(),
            }),
        })));
        Ok(Operand::Temp { name })
    }

    fn reduction(
        &mut self,
        value: &Expr,
        arguments: &[Argument],
        fold: calls::OrderedReduction,
        held: &Held,
    ) -> Result<Operand, Unwritten> {
        let ExprKind::Call {
            arguments: bound, ..
        } = &fold.combiner.kind
        else {
            unreachable!("RED-5 binds a call")
        };
        let accumulator = &bound[0].value.ty;
        let member = bound[1].value.ty.clone();
        let items = fold.items;
        // RED-6: the identity of a set or of a dictionary's values can be nullable even
        // when the member is not.
        let set = matches!(
            arguments[items].value.ty.omission_removed(),
            Type::Set(_) | Type::Dict { .. }
        );
        let mut supply = |i: usize| {
            let v = &arguments[i].value;
            self.parent(
                i,
                v,
                Some(if i == items || set {
                    &v.ty
                } else {
                    accumulator
                }),
                held,
                i != items && fold.seed_widened,
            )
        };
        let (list, seed) = match fold.zero {
            Some(zero) if zero < items => {
                let seed = supply(zero);
                (supply(items), Some(seed))
            }
            zero => (supply(items), zero.map(supply)),
        };
        let given = vec![(0, Some(accumulator.clone())), (1, Some(member.clone()))];
        let (child, captures) = self.callback(fold.combiner, given, true, true)?;
        let name = self.next();
        self.steps.push(Step::Reduction(Box::new(Reduction {
            at: value.at,
            list,
            seed,
            tree: fold.tree,
            gaps_as_null: fold.gaps_as_null,
            member,
            captures,
            child,
            gives: Output::Value {
                name,
                ty: value.ty.clone(),
            },
        })));
        Ok(Operand::Temp { name })
    }

    /// The combiner of `value`, where that calls core's own fold over a list of a fixed
    /// size. `None` for any other call, and where the combiner has no lowered form: the
    /// fold's own body says so.
    pub(super) fn fixed_fold(&self, value: &Expr) -> Option<Box<FixedFold>> {
        let fold = fixed_list_reduction(self.site.program, value)?;
        let ExprKind::Call { arguments, .. } = &fold.combiner.kind else {
            unreachable!("RED-5 binds a call")
        };
        let [accumulator, member] = [0, 1].map(|slot| arguments[slot].value.ty.clone());
        let given = vec![(0, Some(accumulator.clone())), (1, Some(member.clone()))];
        let (child, captures) = self.apart(fold.combiner, given, true, true)?;
        Some(Box::new(FixedFold {
            items: fold.items,
            zero: fold.zero,
            tree: fold.tree,
            member,
            accumulator,
            captures,
            child,
        }))
    }

    /// What the call `value` does at each position, where it calls core's own map over
    /// lists of a fixed size. `None` for any other call, and where the function has no
    /// lowered form: the map's own body says so.
    pub(super) fn fixed_map(&self, value: &Expr) -> Option<Box<FixedMap>> {
        let map = fixed_map_call(self.site.program, value)?;
        let ExprKind::Call { arguments, .. } = &value.kind else {
            unreachable!("MAP-1 binds a call")
        };
        let ExprKind::Call {
            arguments: bound, ..
        } = &map.callback.kind
        else {
            unreachable!("MAP-1 binds a call")
        };
        let count = map.inputs.iter().find_map(|input| match input {
            KeyedMapInput::Split(source) => match &arguments[*source].value.ty {
                Type::List { size, .. } => fixed_list_size(size.as_ref()),
                _ => None,
            },
            _ => None,
        })?;
        let ConstantValue::Int(count) = count.value else {
            return None;
        };
        let join = match map.join {
            Some(join) => Join::literal(&arguments[join].value),
            None => Some(Join::Inner),
        };
        let (mut inputs, mut given) = (Vec::new(), Vec::new());
        for (position, (source, argument)) in map.inputs.iter().zip(bound).enumerate() {
            let ty = argument.value.ty.clone();
            let (source, port) = match *source {
                KeyedMapInput::Key => (FixedSource::Key, true),
                KeyedMapInput::Split(source) => (FixedSource::Split(source), true),
                KeyedMapInput::Whole(source) => (FixedSource::Whole(source), true),
                KeyedMapInput::Configuration(source) => (FixedSource::Configured(source), false),
            };
            given.push((position, port.then(|| ty.clone())));
            inputs.push(FixedInput { source, ty });
        }
        let gives = map.has_result.then(|| map.callback.ty.clone());
        let (child, captures) = self.apart(map.callback, given, false, map.has_result)?;
        inputs.extend(captures.into_iter().map(|binding| FixedInput {
            ty: binding.ty.clone(),
            source: FixedSource::Captured(Box::new(binding)),
        }));
        Some(Box::new(FixedMap {
            count: usize::try_from(count).ok()?,
            join,
            inputs,
            child,
            gives,
        }))
    }

    /// The child graph of a function that core's own body calls too, which the instance of
    /// that body has. So this one numbers no input variant of a node (ERR-12), which would
    /// show in every target. `None` where a part of it has no lowered form.
    fn apart(
        &self,
        callback: Expr,
        given: Vec<(usize, Option<Type>)>,
        reduction: bool,
        has_result: bool,
    ) -> Option<(Graph, Vec<Binding>)> {
        let readers = Collector::default();
        let site = Site {
            readers: &readers,
            ..*self.site
        };
        let mut apart = Builder::new(&site);
        let (child, captures) = apart
            .callback(callback, given, reduction, has_result)
            .ok()?;
        let captured = captures.iter().all(|capture| capture.from.is_ok());
        let (_, call) = child.call();
        let written = !matches!(call.what, Wired::Alias { of: Err(_) });
        let whole = apart.steps.is_empty() && captured && written && readers.is_empty();
        whole.then_some((child, captures))
    }

    // FN-14: close over the enclosing locals before entering the child's
    // independent run. A temporal combiner takes its declared capture types.
    fn callback(
        &mut self,
        mut call: Expr,
        mut given: Vec<(usize, Option<Type>)>,
        reduction: bool,
        has_result: bool,
    ) -> Result<(Graph, Vec<Binding>), Unwritten> {
        let site = self.site;
        let mut captures = Vec::new();
        let lifted = call.is_lifted();
        let ExprKind::Call {
            callee, arguments, ..
        } = &mut call.kind
        else {
            unreachable!("bound callback")
        };
        if let Callee::Anonymous(function) = callee {
            let bound = anonymous_arguments(site.locals, function, arguments)
                .ok_or_else(|| Unwritten::ruled_out(function.at, "FN-14"))?;
            for (position, argument) in bound.iter().enumerate().skip(arguments.len()) {
                let value = &argument.value;
                let (ty, port) = if reduction && !lifted {
                    let local = &function.body.locals[position];
                    (&local.ty, local.category != ValueCategory::Value)
                } else {
                    (&value.ty, value.is_connection())
                };
                let from = self.binding(value, port.then_some(ty));
                captures.push(Binding {
                    at: value.at,
                    ty: ty.clone(),
                    from,
                });
                given.push((position, port.then(|| ty.clone())));
            }
            *arguments = bound;
        } else if asks(site.program, callee) {
            // MESH-1.5: the options that a mesh is given with follow what the
            // map supplies, and are values of the graph around it. The `path`
            // is last, and is no input.
            let first = given.len();
            for (position, argument) in arguments.iter().enumerate().skip(first) {
                if names_path(site.program, callee, argument)
                    || matches!(argument.value.kind, ExprKind::StaticCallable(_))
                {
                    continue;
                }
                let value = &argument.value;
                captures.push(Binding {
                    at: value.at,
                    ty: value.ty.clone(),
                    from: self.binding(value, None),
                });
                given.push((position, None));
            }
        }
        let (inputs, configured): (Vec<_>, Vec<_>) =
            (0..given.len()).partition(|&i| given[i].1.is_some());
        let mut child = Builder::new(site);
        let result = has_result.then_some(&call.ty);
        let target = if lifted {
            child.lift(&call, call.at, &given, &[], result, None)
        } else {
            let positions: Vec<_> = (0..given.len()).collect();
            // MAP-2, TYPE-14: a member or a whole of T given for a `T?`.
            let widened: Vec<_> = match &call.kind {
                // A `path` follows what is given, and is no input.
                ExprKind::Call { arguments, .. } => (0..given.len())
                    .filter(|&i| arguments[i].value.widened && given[i].1.is_some())
                    .collect(),
                _ => Vec::new(),
            };
            child.call(
                &call,
                Held {
                    given: &positions,
                    widened: &widened,
                    ..Held::default()
                },
            )
        };
        let returned = result.cloned().map(Output::Returned);
        // NATIVE-7, EXPR-2: a refused callback has no producer. Keep its
        // refusal on the child return so the parent still visits its inputs.
        if let Ok(Operand::Temp { name }) = target {
            let Step::Wire(last) = &mut child.steps[name.0 as usize] else {
                unreachable!("callback ends in a wire")
            };
            last.gives = returned.clone();
        } else {
            let error = target
                .err()
                .unwrap_or_else(|| Unwritten::ruled_out(call.at, "MAP-1"));
            child.steps = vec![Step::Wire(super::Wire {
                at: call.at,
                what: Wired::Alias { of: Err(error) },
                gives: returned.clone(),
                sequenced: false,
                declares: None,
                assignment: None,
                discarded: false,
            })];
        }
        Ok((
            Graph {
                captures: Rc::new(Captures {
                    inputs,
                    configured,
                    stores: vec![],
                }),
                body: vec![Statement {
                    at: call.at,
                    steps: child.steps,
                    ends: false,
                    discarded_call: false,
                }],
                gives: returned.into_iter().collect(),
                holds_sink: false,
                holds_sink_in: Vec::new(),
            },
            captures,
        ))
    }
}
