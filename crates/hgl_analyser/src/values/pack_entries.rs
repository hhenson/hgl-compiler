//! The entries of a pack that a call passes on, read one by one in an
//! instance (FN-19): a call's spreads expanded into typed arguments, and
//! each entry read or borrowed. `arguments` and `operators` place them.

use super::constants::bound_constant_type;
use super::pack_lengths::{normalize_pack_members, pack_member_at};
use super::read_state::BoundPack;
use super::tables::BareReaders;
use super::type_queries::holds_type_query;
use super::unification::type_pack;
use super::{DeclarationOperands, InheritedDefault, OperatorDefaultReads, Typer};
use crate::body::{
    Term, TokenSite,
    terms::{Binder, CoreName, Head, NameKey, Operand, Predicate, Primitive, Role},
};
use crate::constant::{Fault, Scope};
use crate::hir::{
    Answer, Callee, Expr, ExprKind, Hook, LocalId, PackInput, PackKey, TypePackArgument,
    ValueCategory,
};
use crate::instance_set::whole_generics;
use crate::key_types::UnstableFloats;
use crate::known_constants::{Outcome, Reader, ValueCalls, constant_argument, null_value};
use crate::layout_queries::LayoutChecks;
use crate::program::{Binding, LocalKind, Program};
use crate::types::{Argument, Constant, ConstantValue, GenericKind, Pack, Scalar, Type};
use crate::values::SourceUse;
use crate::values::operands::SourceOperands;
use crate::values::operands::ungrouped;
use crate::{codes, error};
use hgl_diagnostics::{Category, Diagnostics, Location};
use std::cell::RefCell;

/// UNIT-8, FN-19a.3: guards run during typing, before the walk of
/// completed instances. Use the defaults already checked at declaration.
pub(super) struct GuardCalls<'a>(pub(super) &'a Program);

impl ValueCalls for GuardCalls<'_> {
    // TYPE-1, TYPE-4: a collection in a guard uses the same concrete
    // key stability and field types as an expect condition.
    fn stable_key(&self, ty: &Type) -> Option<bool> {
        self.0.holds_unstable_float(ty).ok().map(|holds| !holds)
    }

    fn key_fields(&self, ty: &Type) -> Option<Vec<Type>> {
        self.0.field_types(ty)
    }

    fn omitted(&self, callee: &Callee, slot: usize, parameter: &crate::Parameter) -> Option<Expr> {
        let (module, declaration) = callee.declaration()?;
        let own = self.0.modules[module]
            .defaults
            .get(declaration)
            .and_then(|defaults| defaults.get(slot))
            .and_then(Option::as_ref);
        if let Some(own) = own {
            return Some(own.value.clone());
        }
        // UNIT-8: a comparison of constants is worked out before the module's
        // defaults are read. One written is then not null: what it is stays
        // open.
        if parameter.has_default {
            return None;
        }
        match self.0.callee_default(callee, slot, false) {
            InheritedDefault::Given(_, default) => Some(default.value.clone()),
            InheritedDefault::Pending => None,
            InheritedDefault::Absent => matches!(parameter.ty, Type::Nullable(_))
                .then(|| null_value(parameter.ty.clone(), parameter.at)),
        }
    }

    fn member_answers(&self, callee: &Callee) -> Option<Vec<Answer>> {
        member_answers(self.0, callee)
    }
}

/// UNIT-13, GEN-8c: the value of an expression of constants, run with the
/// bodies that typing has given the program. `None` where it is none, or is
/// not worked out.
pub(crate) fn closed_value(program: &Program, value: &Expr) -> Option<std::rc::Rc<Expr>> {
    match constant_argument(program, &GuardCalls(program), value, None) {
        Outcome::Value(value) => Some(value),
        _ => None,
    }
}

/// GEN-10, GEN-16: what answers each requirement that the callee of a call
/// states of every member of its type packs, in the view the call was read
/// in. `None` where an instance still gives a pack some of its types.
pub(super) fn member_answers(program: &Program, callee: &Callee) -> Option<Vec<Answer>> {
    let Some(id) = callee
        .declaration()
        .filter(|_| !callee.type_packs().is_empty())
    else {
        return Some(Vec::new());
    };
    if !whole_generics(program, callee) {
        return None;
    }
    // No reading of the program asked for what this one records.
    let _apart = program.read_apart();
    let unit = &program.modules[id.0];
    let readers = BareReaders::new(program, unit);
    let mut silent = Diagnostics::new();
    let mut typer = readers.scoped_reader(
        &unit.declarations[id.1],
        callee.test_candidates(),
        &mut silent,
    );
    Some(typer.member_answers(id, callee.generics(), callee.type_packs()))
}

/// FN-1, FN-19a.3: a deferred comprehension has no typed guard yet.
/// Find the parameters it needs from their lexical bindings instead.
pub(crate) fn pack_guard_inputs(
    program: &crate::Program,
    declaration: &crate::Declaration,
    mut input: impl FnMut(Location),
) {
    let Some(root) = declaration.source_root(program, crate::body::Slot::Body) else {
        return;
    };
    for spread in root.operations().filter(SourceUse::pack_comprehension) {
        let mut entry = spread.iteration_body().map(ungrouped);
        while let Some(branch) = entry.filter(SourceUse::conditional) {
            if let Some(condition) = branch.guard() {
                for part in condition.operations() {
                    if let Some(Binding::Local {
                        at,
                        kind: LocalKind::Parameter,
                    }) = program.binding_of(part.owner, part.used)
                    {
                        input(*at);
                    }
                }
            }
            entry = branch.branch(false).map(ungrouped);
        }
    }
}

/// The temporal input behind a forwarded entry, carried from the spread's
/// loop so a read or a borrow needs no search of the inputs (TYPE-9).
#[derive(Clone)]
pub(super) struct ForwardedInput {
    /// The node's input pack parameter.
    pub(super) pack: LocalId,
    /// The entry's key there. A slice of the pack gives it another (FN-19d).
    pub(super) key: PackKey,
    /// The entry's input type before a hook projects it to its payload.
    pub(super) raw: Type,
}

/// The operand of each spread, in the order it is written.
pub(super) fn spread_operands(list: &SourceUse) -> impl Iterator<Item = SourceUse> + '_ {
    list.spreads()
}

/// The expression that one pass of a comprehension selects, none where it omits
/// its key, or the guard that has no value and why (CTRL-16).
type SelectedEntry = Result<Option<SourceUse>, (SourceUse, Fault)>;

/// An integer position or a name read from the pass in which it is bound.
pub(super) fn pack_key_argument(key: &PackKey) -> Option<Argument> {
    let value = match key {
        PackKey::Name(name) => ConstantValue::Str(name.clone()),
        PackKey::Position(position) => ConstantValue::Int(i64::try_from(*position).ok()?),
    };
    Some(Argument::Constant(Constant {
        text: value.key().unwrap_or_default(),
        value,
    }))
}

/// MAP-2, FN-17: a function that a pass's branch gives, `{ args[arg] }`, is
/// known at the call, so nothing is left of the branch's block. Any other
/// value is as it was read.
fn given_whole(value: Expr) -> Expr {
    match value.kind {
        ExprKind::Block {
            statements,
            value: Some(inner),
            returns: false,
        } if statements.is_empty() && matches!(value.ty, Type::Function(_)) => given_whole(*inner),
        kind => Expr { kind, ..value },
    }
}

/// GEN-17: the sole pack name supplied to the type or key view.
pub(super) fn pack_operand(iterable: &SourceUse) -> Option<SourceUse> {
    let iterable = iterable.ungrouped();
    let callee = iterable.callee()?;
    if !callee.is_name()
        || callee.qualified()
        || !matches!(callee.name()?.text.as_ref(), "types" | "arg_keys")
        || iterable.spreads().next().is_some()
    {
        return None;
    }
    let mut args = iterable.view().arguments();
    let pack = args.next()?.1.ungrouped().retain();
    (args.next().is_none() && pack.is_name() && !pack.qualified()).then_some(pack)
}

/// A concrete entry supplied by one spread in the original call.
pub(super) struct ForwardedArgument {
    /// The source pack key before binding to the destination.
    pub(super) key: PackKey,
    /// The node's temporal input pack and this entry's own input type,
    /// when forwarding its entries wholesale.
    pub(super) input: Option<ForwardedInput>,
    /// Where the spread's pack expression is written.
    pub(super) source: SourceUse,
    /// The typed read of the entry in the enclosing instance.
    pub(super) value: Expr,
}

impl Typer<'_> {
    /// The type of the entry that `source` reads of a parameter pack at a
    /// constant key. `None` for one of a slice, or of a pack that the body
    /// makes, which the pass that gives it says.
    pub(super) fn type_pack_member(&self, source: &SourceUse) -> Option<Type> {
        let node = source.view().ungrouped();
        let root = node.operand(Operand::Base)?.ungrouped();
        let index = node.operand(Operand::Key)?;
        if root.slices() || self.sliced_pack(root).is_some() {
            return None;
        }
        let pack = self.pack_origin(self.pack_named(root)?);
        if self.flow.bound_packs().contains_key(&pack) {
            return None;
        }
        let signature = self.env.signature;
        let parameter = self.parameter_pack(pack)?;
        let slot = type_pack(parameter, &signature.generics)?;
        let mut member = self.fixed_pack_member(slot, index)?;
        // GEN-17a, conditions 2 and 5: an entry of a positional value pack is
        // at its position, also where a callback names the type pack's keys.
        if parameter.pack == Some(Pack::Positional)
            && let Type::PackMember {
                key, by_position, ..
            } = &mut member
            && matches!(key.value, ConstantValue::Int(_))
        {
            *by_position = true;
            normalize_pack_members(self.env.program, &mut member);
        }
        Some(member)
    }

    /// The type of `value`, read from `source`, where it is an entry of a
    /// parameter pack whose type only an instance gives (FN-19). What proves
    /// a forwarded tail needs to know which entry it is (GEN-7a.1).
    pub(super) fn deferred_entry_type(&self, source: &SourceUse, value: &Expr) -> Option<Type> {
        (matches!(value.kind, ExprKind::DeferredPackRead) && value.ty.is_untold())
            .then(|| self.type_pack_member(source))
            .flatten()
    }

    /// GEN-17: a constant index keeps its own key even in a symbolic pass.
    pub(super) fn fixed_pack_member(&self, slot: usize, index: super::Written<'_>) -> Option<Type> {
        let signature = self.env.signature;
        let value = self.in_this_pass(&self.read_value(index, None).ok()?);
        if !matches!(value, ConstantValue::Str(_) | ConstantValue::Int(_)) {
            return None;
        }
        let of = &signature.generics[slot];
        let mut member = pack_member_at((of.at, &of.name), index.text().trim(), value);
        normalize_pack_members(self.env.program, &mut member);
        Some(member)
    }
}

impl<'a> Typer<'a> {
    /// FN-19, TIME-4, TYPE-9: an ordinary parameter reads a forwarded
    /// entry's matched payload, all valid as the input's own type needs,
    /// with the same lifecycle and guard checks as an index of it, and
    /// is named as one: `items[1]` of `...items`. `key` is the entry's in
    /// what is spread, a pack or a slice of one.
    pub(super) fn read_forwarded_entry(
        &mut self,
        input: &ForwardedInput,
        key: &PackKey,
        entry: &Expr,
        source: &SourceUse,
    ) {
        let whole = super::children::read_whole_all_valid(&input.raw);
        let pack = source.ungrouped();
        let written = match key {
            PackKey::Position(position) => format!("{}[{position}]", pack.text()),
            PackKey::Name(name) => format!("{}[\"{name}\"]", pack.text()),
        };
        self.signal_read(input.pack, entry.at, Some((&entry.ty, &written)));
        self.input_payload_read(
            input.pack,
            source.at(),
            whole,
            Some((Some(input.key.clone()), written)),
        );
    }

    /// GEN-7: the pack's keys exist only in the instance that supplies it.
    fn computed_pack(&self, comprehension: &SourceUse) -> Option<&'a TypePackArgument> {
        self.iterable_pack(&ungrouped(comprehension.iteration_domain()?))
    }

    /// GEN-7, GEN-17: the type pack an `arg_keys(Ps)` iterable names,
    /// with its keys in order, only where the instance supplies it. A
    /// comprehension over the same iterable reads the same pack.
    pub(super) fn iterable_pack(&self, iterable: &SourceUse) -> Option<&'a TypePackArgument> {
        let inputs = self.env.inputs.pack_inputs?;
        let pack = pack_operand(iterable)?;
        let Binding::Local { at, .. } = self.binding(&pack)? else {
            return None;
        };
        inputs
            .types
            .bindings()
            .iter()
            .find(|(declared, pack)| {
                declared == at && !pack.infer_from_arguments && pack.forwarded_from.is_none()
            })
            .map(|(_, pack)| *pack)
    }

    /// Follow value operands, including fields, indices, call arguments, the
    /// entries of a literal, each statement of a block, the value a statement
    /// stores, a loop, a `switch` and the body of an anonymous function. An
    /// `if` whose condition has no value here counts when its condition or
    /// both of its arms do. A constant expression reads no runtime
    /// binding in any of them (FN-1, FN-19a.3).
    /// `keys` are the names a pass and a called anonymous function's
    /// arguments bind to constants, which can select an arm.
    /// Type inputs and the symbolic key of a pack pass can stay unresolved.
    pub(super) fn reads_runtime_binding(
        &self,
        expression: &SourceUse,
        keys: &[(Location, &Argument)],
    ) -> bool {
        let expression = expression.ungrouped();
        if expression.type_input() || self.is_pack_member_type_argument(&expression) {
            return false;
        }
        match expression.term() {
            Term::Ref(_) => self.is_runtime_guard_name(&expression),
            Term::Apply {
                head: Head::Identity(CoreName::Binary(_)),
                ..
            } => [Operand::Left, Operand::Right].into_iter().any(|slot| {
                expression
                    .operand(slot)
                    .is_some_and(|operand| self.reads_runtime_binding(&operand, keys))
            }),
            Term::Apply {
                head: Head::Identity(CoreName::Unary(_)),
                ..
            } => expression
                .operand(Operand::Sole)
                .is_some_and(|operand| self.reads_runtime_binding(&operand, keys)),
            Term::Apply {
                head: Head::Identity(CoreName::GetItem | CoreName::GetAttr | CoreName::Slice),
                ..
            } => expression
                .parts()
                .any(|part| self.reads_runtime_binding(&part, keys)),
            Term::Apply {
                head: Head::Callable(_),
                ..
            } => {
                expression
                    .view()
                    .arguments()
                    .any(|(_, argument)| self.reads_runtime_binding(&argument.retain(), keys))
                    || expression.callee().is_some_and(|callee| {
                        let Term::Lambda { params, .. } = callee.term() else {
                            return false;
                        };
                        let given = self.guard_arguments((&expression, &callee), params, keys);
                        let given = given.iter().map(|(at, value)| (*at, value));
                        let keys: Vec<_> = keys.iter().copied().chain(given).collect();
                        self.reads_runtime_binding(&callee, &keys)
                    })
            }
            Term::Select { .. } if expression.conditional() => {
                let Some(guard) = expression.guard() else {
                    return false;
                };
                match self.read_pack_condition(&guard, keys.iter().copied()) {
                    Ok(selected) => expression
                        .branch(selected)
                        .is_some_and(|arm| self.reads_runtime_binding(&arm, keys)),
                    Err(_) => {
                        self.reads_runtime_binding(&guard, keys)
                            || [true, false].into_iter().all(|yes| {
                                expression
                                    .branch(yes)
                                    .is_some_and(|arm| self.reads_runtime_binding(&arm, keys))
                            })
                    }
                }
            }
            Term::Apply {
                head: Head::Primitive(Primitive::Store),
                ..
            } => {
                expression
                    .operand(Operand::Value)
                    .is_some_and(|value| self.reads_runtime_binding(&value, keys))
                    || expression
                        .operand(Operand::Place)
                        .is_some_and(|place| self.place_reads_runtime_binding(&place, keys))
            }
            Term::Region { .. }
            | Term::Bind { .. }
            | Term::Iterate { .. }
            | Term::Lambda { .. }
            | Term::Leave { .. }
            | Term::Select {
                subject: Some(_), ..
            }
            | Term::Apply {
                head:
                    Head::Primitive(
                        Primitive::Aggregate(_)
                        | Primitive::Range
                        | Primitive::Assert
                        | Primitive::Predicate(Predicate::Is | Predicate::Cast),
                    ),
                ..
            } => expression
                .parts()
                .any(|part| self.reads_runtime_binding(&part, keys)),
            // A cold type query reads no value (TYPE-18). A runtime key of
            // `key in arg_keys(Ps)` is reported by `pack_key_membership`.
            _ => false,
        }
    }

    /// EXPR-3: whether what selects the `place` of a store reads a runtime
    /// binding, as the `c` of `q[c] = 1` does. The name at its root is
    /// written, not read.
    fn place_reads_runtime_binding(
        &self,
        place: &SourceUse,
        keys: &[(Location, &Argument)],
    ) -> bool {
        let place = place.ungrouped();
        match place.term() {
            Term::Ref(_) => false,
            Term::Apply {
                head: Head::Identity(CoreName::GetItem | CoreName::GetAttr | CoreName::Slice),
                ..
            } => {
                let base = place.operand(Operand::Base);
                base.as_ref()
                    .is_some_and(|base| self.place_reads_runtime_binding(base, keys))
                    || place
                        .parts()
                        .filter(|part| base.as_ref().is_none_or(|base| base.used != part.used))
                        .any(|part| self.reads_runtime_binding(&part, keys))
            }
            _ => self.reads_runtime_binding(&place, keys),
        }
    }

    /// FN-17: the constants that `call` gives the parameters `params` of the
    /// anonymous function `callee`, each under its binding. One whose
    /// argument is no constant is left out.
    fn guard_arguments(
        &self,
        (call, callee): (&SourceUse, &SourceUse),
        params: &[Binder],
        keys: &[(Location, &Argument)],
    ) -> Vec<(Location, Argument)> {
        let given: Vec<_> = call.view().arguments().collect();
        let mut positional = given.iter().filter(|(label, _)| label.is_none());
        params
            .iter()
            .filter_map(|param| {
                let name = param.name.as_ref()?;
                let argument = given
                    .iter()
                    .find(|(label, _)| label.is_some_and(|label| label.text == name.text))
                    .or_else(|| positional.next())
                    .map(|(_, argument)| argument.retain())
                    .or_else(|| callee.child(param.default?))?;
                let scalar = param
                    .annotation
                    .and_then(|written| match callee.to(written).term() {
                        Term::Ref(NameKey::Builtin(word)) => Scalar::from_word(word),
                        _ => None,
                    });
                let expected = scalar.map_or(Type::Unknown, Type::Scalar);
                let value = self
                    .pack_pass_constant(&argument, &expected, keys.iter().copied())
                    .ok()?;
                let constant = Constant {
                    text: value.key().unwrap_or_default(),
                    value,
                };
                Some((
                    Location::new(self.env.file, name.span),
                    Argument::Constant(constant),
                ))
            })
            .collect()
    }

    fn is_runtime_guard_name(&self, expression: &SourceUse) -> bool {
        let Some(Binding::Local { kind, .. }) = self.binding(expression) else {
            return false;
        };
        let local = self.source_local(expression);
        match kind {
            // One of an anonymous function in the guard is no local here:
            // what its call gives it is judged as an argument.
            LocalKind::Parameter => local.is_some_and(|local| {
                !(self.env.signature.parameters.get(local))
                    .is_some_and(|parameter| parameter.constant)
            }),
            // A loop without a known iterable is judged where it is
            // written. Its iteration binding does not settle a guard.
            LocalKind::Iteration => local.is_some_and(|local| {
                !self.flow.locals()[local].ty.is_untold()
                    && !self.flow.unrolled_range_bindings().contains(&local)
            }),
            LocalKind::Let
            | LocalKind::Var
            | LocalKind::State
            | LocalKind::Cache
            | LocalKind::Inject(_) => true,
            _ => false,
        }
    }

    /// GEN-17: the parser keeps a bare projection in generic arguments
    /// as an index until the base's binding tells whether it names a type.
    pub(super) fn is_pack_member_type_argument(&self, node: &SourceUse) -> bool {
        let bare = |slot| {
            node.operand(slot)
                .filter(|part| part.is_name() && !part.qualified())
        };
        node.parent().is_some_and(|parent| {
            parent
                .view()
                .inputs()
                .iter()
                .any(|input| input.role == Role::Generic && input.value == node.used)
        }) && bare(Operand::Key).is_some()
            && bare(Operand::Base)
                .and_then(|base| self.binding(&base))
                .is_some_and(|binding| self.is_type_pack(binding))
    }

    /// GEN-17: whether the binding names a type pack of this callable.
    pub(super) fn is_type_pack(&self, binding: &Binding) -> bool {
        matches!(binding, Binding::Local { at, kind: LocalKind::GenericParameter }
            if self.env.signature.generics.iter().any(|generic| generic.at == *at
                && matches!(generic.kind, GenericKind::Pack { .. })))
    }

    /// Whether a written computed spread must wait for its own keys.
    pub(super) fn deferred_computed_spread(&self, list: &SourceUse) -> bool {
        spread_operands(list).map(ungrouped).any(|spread| {
            if spread.pack_comprehension() {
                !self.computed_spread_ready(&spread)
            } else if let Some(slice) = self.sliced_pack(spread.view()) {
                // Without its pack's entries, the whole call waits anyway.
                slice.taken.is_none() && self.env.inputs.pack_inputs.is_some()
            } else {
                self.source_local(&spread).is_some_and(|local| {
                    matches!(
                        self.flow.bound_packs().get(&self.pack_origin(local)),
                        Some(BoundPack::Deferred(_))
                    )
                })
            }
        })
    }

    /// FN-19a.3: an incomplete branch trial can still lack inputs. In
    /// a complete pass the guard must resolve or receive a diagnostic.
    pub(super) fn computed_spread_ready(&self, comprehension: &SourceUse) -> bool {
        let (Some(pack), Some(name), Some(entry)) = (
            self.computed_pack(comprehension),
            comprehension.name(),
            comprehension.iteration_body(),
        ) else {
            return false;
        };
        let binding = Location::new(self.env.file, name.span);
        // UNIT-12: a nested duplicate has already been reported by the
        // resolver. Its body still names the outer key, so don't expand it.
        if self
            .flow
            .pack_passes()
            .iter()
            .any(|(active, _)| active == name.text.as_ref())
        {
            return false;
        }
        pack.keys.iter().all(|key| {
            let Some(argument) = pack_key_argument(key) else {
                return false;
            };
            let (selected, runtime_read) =
                self.probe_pack_entry(&entry, (&name, binding), (key, &argument));
            match selected {
                Ok(_) | Err((_, Fault::Mismatch(_) | Fault::NoMember(..) | Fault::NoEnum)) => true,
                // TYPE-18: replay a query to publish its diagnostics. Other
                // reported guards go through the declaration checks instead.
                Err((condition, Fault::Reported)) => holds_type_query(&condition),
                Err((condition, Fault::NotConstant)) => {
                    runtime_read.unwrap_or_else(|| {
                        self.reads_runtime_binding(&condition, &[(binding, &argument)])
                    }) || (!self.env.inputs.partial_pack_entries
                        && !self.guard_waits_for_input(&condition))
                }
                Err(_) => false,
            }
        })
    }

    /// The expression that the pass of `key` in a comprehension selects from
    /// its body `entry`, or none where it omits the key (CTRL-16). Its guards
    /// are probed, and no value is read. Gives also whether the last guard
    /// without a value reads a runtime binding, where only the probe can tell.
    fn probe_pack_entry(
        &self,
        entry: &SourceUse,
        (name, binding): (&TokenSite, Location),
        (key, argument): (&PackKey, &Argument),
    ) -> (SelectedEntry, Option<bool>) {
        let mut runtime_read = None;
        let selected = Self::selected_pack_entry(entry.ungrouped(), |condition| {
            let queries_type = holds_type_query(condition);
            if !queries_type {
                match self.read_pack_condition(condition, Some((binding, argument))) {
                    Err(Fault::NotConstant) => {}
                    result => return result,
                }
            }
            // TYPE-18: probe in the same lexical pass as the eventual read.
            // A readiness check must leave no queries or diagnostics behind.
            self.report_probe(|reader| {
                reader.flow.enter_pack_pass(
                    (binding, argument.clone()),
                    name.text.as_ref().to_string(),
                    key.clone(),
                );
                if !queries_type {
                    return reader.typed_pack_guard(condition);
                }
                let result = reader.queried_pack_guard(condition);
                if matches!(result, Err(Fault::NotConstant)) {
                    // FN-19: an inner query can select the only runtime read.
                    // Its answer is available only inside this probe.
                    runtime_read = Some(reader.reads_runtime_binding(condition, &[]));
                }
                result
            })
        });
        (selected, runtime_read)
    }

    /// FN-1, GEN-7: a forwarding trial can know the keys before it
    /// knows the enclosing function's const arguments.
    fn guard_waits_for_input(&self, guard: &SourceUse) -> bool {
        guard.operations().any(|part| {
            let Some(Binding::Local {
                at,
                kind: LocalKind::Parameter,
            }) = self.binding(&part)
            else {
                return false;
            };
            self.env
                .signature
                .parameters
                .iter()
                .any(|p| p.at == *at && p.constant)
                && !self
                    .env
                    .inputs
                    .const_inputs
                    .iter()
                    .any(|(given, _)| given == at)
        })
    }

    /// CTRL-16, TYPE-18: ordinary expression dispatch selects nested branches
    /// before typing their cold operands. Only the chosen arm supplies queries.
    fn queried_pack_guard(&mut self, condition: &SourceUse) -> Result<bool, Fault> {
        let before = self.results.diagnostics.len();
        let guard = self.read_source(condition, Some(&Type::Scalar(Scalar::Bool)));
        if self.results.diagnostics.as_slice()[before..]
            .iter()
            .any(|report| report.severity == hgl_diagnostics::Severity::Error)
        {
            return Err(Fault::Reported);
        }
        // FN-19a.3: the query may select a call that needs the typed
        // const inputs. Keep the selected expression and its query facts.
        match self.read_pack_condition(condition, None) {
            Err(Fault::NotConstant) if !self.reads_runtime_binding(condition, &[]) => {
                self.evaluate_pack_guard(&guard)
            }
            result => result,
        }
    }

    /// Find the selected expression of an `if` chain, or omit this key.
    fn selected_pack_entry(
        mut entry: SourceUse,
        mut select: impl FnMut(&SourceUse) -> Result<bool, Fault>,
    ) -> SelectedEntry {
        while entry.conditional() {
            let (Some(condition), Some(then)) = (entry.guard(), entry.branch(true)) else {
                return Ok(None);
            };
            if select(&condition).map_err(|fault| (condition, fault))? {
                return Ok(Some(then));
            }
            let Some(otherwise) = entry.branch(false) else {
                return Ok(None);
            };
            entry = ungrouped(otherwise);
        }
        Ok(Some(entry))
    }

    /// FN-19a.3, CTRL-16: the pass key and const inputs are already
    /// substituted in the typed guard. Evaluate blocks, projections and
    /// calls with the same reader as an expect condition (FN-20).
    fn typed_pack_guard(&mut self, condition: &SourceUse) -> Result<bool, Fault> {
        if self.reads_runtime_binding(condition, &[]) {
            return Err(Fault::NotConstant);
        }
        let guard = self.read_source(condition, Some(&Type::Scalar(Scalar::Bool)));
        if self.results.diagnostics.has_errors() {
            // CTRL-16: check_pack_entry reports invalid membership at its key.
            if matches!(
                condition.ungrouped().term(),
                Term::Apply {
                    head: Head::Primitive(Primitive::Predicate(Predicate::Membership)),
                    ..
                }
            ) {
                return Err(Fault::Reported);
            }
            return Err(Fault::NotConstant);
        }
        self.evaluate_pack_guard(&guard)
    }

    /// FN-19a, CTRL-16: evaluate the guard after substituting this pass's
    /// inputs, including the arm selected by a type query.
    fn evaluate_pack_guard(&self, guard: &Expr) -> Result<bool, Fault> {
        let generics: Vec<_> = self
            .env
            .instance()
            .iter()
            .map(|(at, value)| (*at, value))
            .collect();
        let program = self.env.program;
        Reader::new(program)
            .condition_value(&GuardCalls(program), guard, &generics, Vec::new())
            .map_err(|_| Fault::NotConstant)
    }

    /// The value of a guard that can read pack keys (CTRL-16, FN-19).
    pub(super) fn read_pack_condition<'k>(
        &self,
        condition: &SourceUse,
        keys: impl IntoIterator<Item = (Location, &'k Argument)>,
    ) -> Result<bool, Fault> {
        let expected = Type::Scalar(Scalar::Bool);
        match self.pack_pass_constant(condition, &expected, keys)? {
            ConstantValue::Bool(value) => Ok(value),
            _ => Err(Fault::NotConstant),
        }
    }

    /// A constant read with concrete packs and the active loop bindings
    /// (CTRL-16, GEN-7j). A comprehension can also supply the key of its
    /// next pass (FN-19).
    pub(super) fn pack_pass_constant<'k>(
        &self,
        node: &SourceUse,
        expected: &Type,
        keys: impl IntoIterator<Item = (Location, &'k Argument)>,
    ) -> Result<ConstantValue, Fault> {
        // GEN-17c needs only the type pack's keys. A body reread for a
        // generic struct layout can supply them without value entries.
        let packs = self
            .env
            .inputs
            .pack_inputs
            .map(|inputs| inputs.types)
            .or(self.env.inputs.type_packs)
            .ok_or(Fault::NotConstant)?;
        let mut arguments: Vec<(Location, &Argument)> = self
            .env
            .instance()
            .iter()
            .chain(self.flow.bound())
            .chain(self.flow.field_passes())
            .map(|(at, value)| (*at, value))
            .collect();
        // The keys can live for less than the instance: a push shortens
        // the lifetime of each one, which a chain of iterators does not.
        let outer = arguments.len();
        for (at, value) in keys {
            arguments.push((at, value));
        }
        let scope = Scope {
            program: self.env.program,
            file: self.env.file,
            // EXPR-7: an index such as `STEPS[k]` needs the type of the
            // bound key even when its own use supplies no expected type.
            parameter: &|at| {
                self.value_parameter(at).or_else(|| {
                    bound_constant_type(self.env.program, at, arguments.iter().copied())
                })
            },
            arguments: &arguments,
            type_packs: packs.bindings(),
            present: &[],
            constants: &self.constants,
        };
        // FN-1, FN-19a.3: follow value calls after the ordinary reader
        // has had a chance to select a conditional with an unread arm.
        let used = (node.owner, node.used);
        let read = match crate::constant::typed(used, Some(expected), &scope) {
            Err(Fault::NotConstant)
                if arguments.len() > outer || !self.flow.pack_passes().is_empty() =>
            {
                crate::constant::computed(used, Some(expected), &scope)?
            }
            other => other?,
        };
        crate::constant::fit(read, Some(expected), self.env.program)
    }

    /// A concrete membership condition selects this arm's source reports.
    pub(super) fn report_pack_branch(&mut self, branch: &SourceUse) {
        let file = self.env.file;
        self.results.record_pack_branches(
            std::iter::successors(Some(branch.clone()), SourceUse::parent).filter_map(|arm| {
                let parent = arm.parent()?;
                (super::tables::defers_branch_reports(
                    self.env.program,
                    parent.owner,
                    parent.guard()?.used,
                ) && [true, false]
                    .into_iter()
                    .filter_map(|yes| parent.branch(yes))
                    .any(|child| child.used.term == arm.used.term))
                .then(|| Location::new(file, arm.span()))
            }),
        );
        if let Some(reports) = self
            .env
            .program
            .pack_branch_reports_of(branch.owner, branch.used)
        {
            for report in reports {
                self.results.diagnostics.emit(report.clone());
            }
        }
    }

    /// FN-12, FN-20: a hook, and a node's condition, read each entry of an
    /// input pack they spread as its payload, as an index of it does
    /// (TYPE-9, TYPE-11).
    fn spreads_payloads(&self, pack: LocalId) -> bool {
        (self.node_condition() || self.modes.hook().is_some()) && self.is_temporal_input(pack)
    }

    /// The type an entry declared `ty` has where `pack` is spread (FN-19).
    pub(super) fn spread_type(&self, pack: LocalId, ty: &Type) -> Type {
        if self.spreads_payloads(pack) {
            super::held::held_type(self.env.program, ty.omission_removed())
        } else {
            ty.clone()
        }
    }

    /// The entries the instance gives to this call. Bind names before
    /// positions, preserving spread and capture order within each group.
    pub(super) fn forwarded_arguments(&mut self, list: &SourceUse) -> Vec<ForwardedArgument> {
        let Some(inputs) = self.env.inputs.pack_inputs else {
            return Vec::new();
        };
        let mut forwarded = Vec::new();
        for source in spread_operands(list) {
            let operand = source.ungrouped();
            if operand.pack_comprehension() {
                self.computed_arguments(&operand, &mut forwarded);
                continue;
            }
            let slice = self.sliced_pack(operand.view());
            let Some(local) = self.pack_entries_of(operand.view()) else {
                continue;
            };
            if let Some(BoundPack::Entries(entries)) = self.flow.bound_packs().get(&local) {
                let at = source.at();
                forwarded.extend(entries.iter().map(|(key, entry, _)| ForwardedArgument {
                    key: key.clone(),
                    input: None,
                    source: source.clone(),
                    value: Expr {
                        kind: ExprKind::Local(*entry),
                        ty: self.flow.locals()[*entry].ty.clone(),
                        at,
                        category: self.flow.locals()[*entry].category,
                        widened: false,
                    },
                }));
                continue;
            }
            let category = self.flow.locals()[local].category;
            let temporal = self.spreads_payloads(local).then_some(local);
            let own = |input: &&PackInput| input.parameter == local;
            let entries: Vec<(PackKey, &PackInput)> = match &slice {
                // FN-19d, condition 1: the slice's keys count from 0.
                Some(slice) => slice.entries(inputs.values).collect(),
                None => (inputs.values.iter().filter(own))
                    .map(|input| (input.key.clone(), input))
                    .collect(),
            };
            for (key, input) in entries {
                let ty = self.spread_type(local, &input.ty);
                let carried = temporal.map(|pack| ForwardedInput {
                    pack,
                    key: input.key.clone(),
                    raw: input.ty.clone(),
                });
                let value = Expr {
                    kind: input.read(local),
                    ty,
                    at: source.at(),
                    category,
                    widened: false,
                };
                forwarded.push(ForwardedArgument {
                    key,
                    input: carried,
                    source: source.clone(),
                    value,
                });
            }
        }
        forwarded.sort_by_key(|entry| matches!(entry.key, PackKey::Position(_)));
        forwarded
    }

    /// The names that the spreads of `list` give. No entry is read, and nothing
    /// is reported. A key that a comprehension omits is not among them
    /// (CTRL-16). `None` where the names are not known.
    pub(super) fn forwarded_names(&self, list: &SourceUse) -> Option<Vec<String>> {
        let mut names = Vec::new();
        let mut note = |key: &PackKey| {
            if let PackKey::Name(name) = key {
                names.push(name.clone());
            }
        };
        for source in spread_operands(list) {
            let operand = source.ungrouped();
            if operand.pack_comprehension() {
                self.computed_keys(&operand)?
                    .into_iter()
                    .for_each(&mut note);
                continue;
            }
            // A slice is of a pack by position (FN-19d).
            if self.sliced_pack(operand.view()).is_some() {
                continue;
            }
            let local = self.pack_entries_of(operand.view())?;
            match self.flow.bound_packs().get(&local) {
                Some(BoundPack::Entries(entries)) => entries.iter().for_each(|(key, ..)| note(key)),
                Some(_) => return None,
                None => match self.env.inputs.pack_inputs {
                    Some(inputs) => (inputs.values.iter())
                        .filter(|input| input.parameter == local)
                        .for_each(|input| note(&input.key)),
                    None => {
                        let parameter = self.parameter_pack(local)?;
                        if parameter.pack != Some(Pack::Positional) {
                            return None;
                        }
                    }
                },
            }
        }
        Some(names)
    }

    /// The keys for which `comprehension` gives an entry (CTRL-16). `None`
    /// where the pack is not known, or a guard has no value yet.
    fn computed_keys(&self, comprehension: &SourceUse) -> Option<Vec<&'a PackKey>> {
        let pack = self.computed_pack(comprehension)?;
        let name = comprehension.name()?;
        let entry = comprehension.iteration_body()?;
        // UNIT-12: see `computed_spread_ready`.
        let mut passes = self.flow.pack_passes().iter();
        if passes.any(|(active, _)| active == name.text.as_ref()) {
            return None;
        }
        let binding = Location::new(self.env.file, name.span);
        let mut keys = Vec::new();
        for key in &pack.keys {
            let argument = pack_key_argument(key)?;
            let (selected, _) = self.probe_pack_entry(&entry, (&name, binding), (key, &argument));
            if selected.ok()?.is_some() {
                keys.push(key);
            }
        }
        Some(keys)
    }

    /// FN-19 and CTRL-16: each pass reads its key as a constant and
    /// contributes only the branch it selects, if any.
    pub(super) fn computed_arguments(
        &mut self,
        comprehension: &SourceUse,
        forwarded: &mut Vec<ForwardedArgument>,
    ) {
        let (Some(pack), Some(name), Some(entry)) = (
            self.computed_pack(comprehension),
            comprehension.name(),
            comprehension.iteration_body(),
        ) else {
            return;
        };
        let key_binding = Location::new(self.env.file, name.span);
        let type_queries = self.type_query_locations.len();
        for key in pack.keys.iter().cloned() {
            let Some(argument) = pack_key_argument(&key) else {
                continue;
            };
            let outer = self.flow.enter_pack_pass(
                (key_binding, argument),
                name.text.as_ref().to_string(),
                key.clone(),
            );
            let selected = Self::selected_pack_entry(entry.ungrouped(), |condition| {
                if holds_type_query(condition) {
                    self.queried_pack_guard(condition)
                } else {
                    match self.read_pack_condition(condition, None) {
                        Err(Fault::NotConstant) => {
                            self.report_probe(|reader| reader.typed_pack_guard(condition))
                        }
                        result => result,
                    }
                }
            });
            match selected {
                Ok(Some(source)) => {
                    self.report_pack_branch(&source);
                    let value = given_whole(self.read_source(&source, None));
                    forwarded.push(ForwardedArgument {
                        key,
                        input: None,
                        source,
                        value,
                    });
                }
                Ok(None) | Err((_, Fault::Reported)) => {}
                Err((condition, _)) => {
                    self.results.diagnostics.emit(error(
                        Category::Type,
                        codes::TYPE_MISMATCH,
                        condition.at(),
                        "a pack loop condition must be a constant bool".to_string(),
                        "FN-19",
                    ));
                }
            }
            // TYPE-18: even an omitted entry can have queried this key.
            self.flow.leave_pack_pass(outer);
            self.restore_type_queries(type_queries);
        }
    }

    /// GEN-17: an annotation in a computed pass sees its key's concrete
    /// type, which was still unknown when the function body was entered.
    pub(super) fn project_pack_pass_type(&mut self, ty: &Type, at: Location) -> Type {
        if self.modes.admitting_branch() {
            let lookups = RefCell::new(Vec::new());
            ty.any_part(
                &|part| {
                    if matches!(part, Type::PackMember { .. }) {
                        lookups.borrow_mut().push(part.clone());
                    }
                    false
                },
                &|_| false,
            );
            self.flow.record_arm_pack_lookups(lookups.into_inner());
        }
        let Some(inputs) = self
            .env
            .inputs
            .pack_inputs
            .filter(|_| !self.flow.pack_passes().is_empty())
        else {
            return ty.clone();
        };
        if !ty.any_part(
            &|part| matches!(part, Type::PackMember { .. }),
            &|constant| constant.value.key().is_none(),
        ) {
            return ty.clone();
        }
        let bound: Vec<_> = self
            .flow
            .bound()
            .iter()
            .map(|(at, value)| (*at, value))
            .collect();
        match inputs.types.project(ty, &bound) {
            Ok(ty) => ty,
            Err(fault) => {
                self.pack_member_fault(at, &fault);
                Type::Unknown
            }
        }
    }

    /// FN-19, TIME-9: forwarding a node input pack to a borrowed slot
    /// takes its concrete entry’s endpoint without reading the payload.
    pub(super) fn borrow_forwarded_entry(
        &mut self,
        entry: Expr,
        input: Option<&ForwardedInput>,
    ) -> Expr {
        let at = entry.at;
        // TIME-9: only a hook borrows an input's endpoint; a node's
        // `expect` condition is no hook (FN-20), and borrows none.
        if let Some(input) = input.filter(|_| self.modes.hook().is_some()) {
            if self.modes.hook() == Some(Hook::Start) {
                let name = self.flow.locals()[input.pack].name.clone();
                self.input_lifecycle(at, &name);
            }
            // The endpoint is of the input's own type, not of the payload
            // a hook's ordinary read of the entry gives (FN-12).
            let entry = Expr {
                ty: input.raw.clone(),
                ..entry
            };
            return Expr {
                ty: Type::Endpoint(Box::new(entry.ty.clone())),
                kind: ExprKind::ChildEndpointOf(Box::new(entry)),
                at,
                category: ValueCategory::Unsettled,
                widened: false,
            };
        }
        self.results.diagnostics.emit(error(
            Category::Phase,
            codes::ENDPOINT_ARGUMENT,
            at,
            "this forwarded value has no node input endpoint to borrow".to_string(),
            "TIME-9",
        ));
        Expr {
            kind: ExprKind::Unread,
            ty: Type::Unknown,
            category: ValueCategory::Unsettled,
            at,
            widened: false,
        }
    }
}
